//! GET-only fixed hosts. No search while typing and no offscreen prefetch.
use crate::{
    data::{List, MAX_BODY, Query, now, parse},
    geo::{Grid, Tile, View},
};
use enzui_core::atomic_state::{open_state_file_nofollow, save_atomic_raw};
use iced::widget::image::Handle;
#[path = "tile_http.rs"]
mod tile_http;
use std::{
    collections::{HashMap, HashSet, VecDeque},
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant, SystemTime},
};
use tile_http::Policy;
const LIMIT: Duration = Duration::from_secs(25);
const TILE_MAX: usize = 256 * 1024;
const WEEK: u64 = 7 * 86400;
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    Cancelled,
    Format,
    Service,
    RateLimited,
    Timeout,
    Network,
    Tool,
    Cache,
}
impl Error {
    pub fn message(self) -> String {
        crate::i18n::tr(match self {
            Self::Network => "No connection. Try again when online.",
            Self::RateLimited => "Service limit reached. Please wait.",
            Self::Service => "Service unavailable. Try again later.",
            Self::Timeout => "Request timed out. Try again.",
            Self::Format => "Unexpected data. Try another area.",
            Self::Tool => "HTTPS requires curl at /usr/bin/curl.",
            Self::Cache => "Private tile cache unavailable or full.",
            Self::Cancelled => "Request cancelled.",
        })
    }
}
pub fn available() -> bool {
    Command::new("/usr/bin/curl")
        .args(["--disable", "--version"])
        .output()
        .is_ok_and(|o| o.status.success() && String::from_utf8_lossy(&o.stdout).contains("https"))
}
pub fn body(raw: &[u8], max: usize) -> Result<&[u8], Error> {
    let len = raw.len().checked_sub(4).ok_or(Error::Format)?;
    if len > max {
        return Err(Error::Format);
    }
    match &raw[len..] {
        b"\n200" => Ok(&raw[..len]),
        b"\n429" => Err(Error::RateLimited),
        _ => Err(Error::Service),
    }
}
fn fetch(
    url: String,
    max: usize,
    abort: &AtomicBool,
    tile: bool,
    validator: Option<&str>,
) -> Result<Vec<u8>, Error> {
    if abort.load(Ordering::Acquire) {
        return Err(Error::Cancelled);
    }
    let start = Instant::now();
    // The generated URL, including encoded search text, is not exposed via argv.
    let mut curl = Command::new("/usr/bin/curl");
    curl.arg("--disable");
    if let Some(v) = validator {
        curl.args(["--header", v]);
    }
    let mut child = curl
        .args([
            "--silent",
            "--proto",
            "=https",
            "--user-agent",
            concat!(
                "EnzMaps/",
                env!("CARGO_PKG_VERSION"),
                " (org.enzimos.Maps; https://github.com/enz1m/maps)"
            ),
            "--connect-timeout",
            "14",
            "--max-time",
            "23",
            "--max-filesize",
            &max.to_string(),
            "--write-out",
            if tile {
                tile_http::TRAILER
            } else {
                "\\n%{http_code}"
            },
            "--config",
            "-",
        ])
        .env_remove("SSLKEYLOGFILE")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| Error::Tool)?;
    let mut read = None;
    let result = (|| {
        let mut stdin = child.stdin.take().ok_or(Error::Tool)?;
        writeln!(stdin, "url = \"{url}\"").map_err(|_| Error::Tool)?;
        drop(stdin);
        let out = child.stdout.take().ok_or(Error::Tool)?;
        let waiter = thread::current();
        read = Some(
            thread::Builder::new()
                .name("maps-response".into())
                .spawn(move || {
                    let mut bytes = Vec::new();
                    let result = out
                        .take((max + if tile { 1029 } else { 5 }) as u64)
                        .read_to_end(&mut bytes)
                        .map(|_| bytes);
                    waiter.unpark();
                    result
                })
                .map_err(|_| Error::Tool)?,
        );
        let mut draining = false;
        loop {
            if abort.load(Ordering::Acquire) {
                break Err(Error::Cancelled);
            }
            if start.elapsed() > LIMIT {
                break Err(Error::Timeout);
            }
            if let Some(status) = child.try_wait().map_err(|_| Error::Network)? {
                break match status.code() {
                    Some(0) => Ok(()),
                    Some(28) => Err(Error::Timeout),
                    Some(63 | 23) => Err(Error::Format),
                    _ => Err(Error::Network),
                };
            }
            let left = LIMIT.saturating_sub(start.elapsed());
            thread::park_timeout(if draining {
                left.min(Duration::from_millis(10))
            } else {
                left
            });
            draining = true;
        }
    })();
    if result.is_err() {
        let _ = child.kill();
    }
    let _ = child.wait();
    let raw = read.and_then(|t| t.join().ok()).and_then(Result::ok);
    result?;
    if abort.load(Ordering::Acquire) {
        return Err(Error::Cancelled);
    }
    raw.ok_or(Error::Network)
}

pub fn body_for(q: &Query, stop: &AtomicBool) -> Result<Vec<u8>, Error> {
    let raw = fetch(q.url().ok_or(Error::Format)?, MAX_BODY, stop, false, None)?;
    Ok(body(&raw, MAX_BODY)?.to_vec())
}
pub fn layer(q: Query, stop: &AtomicBool) -> Result<List, Error> {
    let bytes = body_for(&q, stop)?;
    parse(q, &bytes, now()).ok_or(Error::Format)
}
/// The worker publishes into its own result slot before sending this cheap
/// notification. A stale tick can never carry a previous view’s result.
#[derive(Clone)]
struct Ready {
    id: u64,
    signal: iced::futures::future::Shared<iced::futures::future::BoxFuture<'static, ()>>,
}
impl std::hash::Hash for Ready {
    fn hash<H: std::hash::Hasher>(&self, h: &mut H) {
        h.write_u64(self.id)
    }
}
pub struct Job<T> {
    ready: Ready,
    token: Arc<AtomicBool>,
    handle: Option<thread::JoinHandle<()>>,
    rx: mpsc::Receiver<Result<T, Error>>,
}
impl<T: Send + 'static> Job<T> {
    pub fn start(
        f: impl FnOnce(&AtomicBool) -> Result<T, Error> + Send + 'static,
    ) -> Result<Self, Error> {
        use iced::futures::FutureExt;
        use std::sync::atomic::AtomicU64;
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let (ping, ring) = iced::futures::channel::oneshot::channel::<()>();
        let ready = Ready {
            id: NEXT.fetch_add(1, Ordering::Relaxed),
            signal: async move {
                let _ = ring.await;
            }
            .boxed()
            .shared(),
        };
        let token = Arc::new(AtomicBool::new(false));
        let flag = token.clone();
        let (tx, rx) = mpsc::channel();
        let worker_localizer =
            enzui_core::localization::scoped().unwrap_or_else(crate::i18n::from_environment);
        let handle = thread::Builder::new()
            .name("maps-read".into())
            .spawn(move || {
                worker_localizer.scope(|| {
                    let _ = tx.send(f(&flag));
                });
                let _ = ping.send(());
            })
            .map_err(|_| Error::Tool)?;
        Ok(Self {
            ready,
            token,
            rx,
            handle: Some(handle),
        })
    }
    pub fn wake(&self) -> iced::Subscription<crate::app::Msg> {
        iced::Subscription::run_with(self.ready.clone(), |r| {
            let signal = r.signal.clone();
            iced::futures::stream::once(async move {
                signal.await;
                crate::app::Msg::Tick
            })
        })
    }
    pub fn poll(&self) -> Option<Result<T, Error>> {
        match self.rx.try_recv() {
            Ok(r) => Some(r),
            Err(mpsc::TryRecvError::Empty) => None,
            Err(_) => Some(Err(Error::Network)),
        }
    }
}
impl<T> Drop for Job<T> {
    fn drop(&mut self) {
        self.token.store(true, Ordering::Release);
        if let Some(h) = self.handle.take() {
            h.thread().unpark();
        }
    }
}
pub fn tile_url(t: Tile) -> Option<String> {
    t.valid()
        .then(|| format!("https://tile.openstreetmap.org/{}/{}/{}.png", t.z, t.x, t.y))
}
pub fn decode(bytes: &[u8]) -> Result<Handle, Error> {
    if bytes.len() > TILE_MAX
        || bytes.len() < 33
        || !bytes.starts_with(b"\x89PNG\r\n\x1a\n")
        || &bytes[12..16] != b"IHDR"
        || bytes[16..24] != [0, 0, 1, 0, 0, 0, 1, 0]
    {
        return Err(Error::Format);
    }
    let image = image::load_from_memory_with_format(bytes, image::ImageFormat::Png)
        .map_err(|_| Error::Format)?
        .into_rgba8();
    if image.dimensions() != (256, 256) {
        return Err(Error::Format);
    }
    Ok(Handle::from_rgba(256, 256, image.into_raw()))
}
fn ours(name: &str) -> bool {
    let Some(body) = name
        .strip_prefix("osm-")
        .and_then(|s| s.strip_suffix(".png"))
    else {
        return false;
    };
    let a: Vec<_> = body.split('-').collect();
    a.len() == 3
        && a.iter()
            .all(|s| !s.is_empty() && s.bytes().all(|c| c.is_ascii_digit()))
}
const BYTES: u64 = 25 * 1024 * 1024;

fn key(name: &str) -> Option<Tile> {
    let stem = name.strip_prefix("osm-")?.strip_suffix(".png")?;
    let mut parts = stem.split('-');
    let tile = Tile {
        z: parts.next()?.parse().ok()?,
        x: parts.next()?.parse().ok()?,
        y: parts.next()?.parse().ok()?,
    };
    (tile.valid() && parts.next().is_none() && tile.filename() == name).then_some(tile)
}
#[derive(Clone)]
struct Entry {
    image: Handle,
    until: SystemTime,
}
#[derive(Debug, Clone)]
pub struct Disk(Arc<std::sync::Mutex<Index>>);
#[derive(Debug)]
struct Index {
    dir: PathBuf,
    bytes: u64,
    stamps: HashMap<Tile, (SystemTime, u64)>,
    budget: u64,
}
impl Index {
    fn forget(&mut self, t: Tile) {
        if let Some((_, n)) = self.stamps.remove(&t) {
            self.bytes -= n;
        }
    }
    fn record(&mut self, t: Tile, stamp: SystemTime, n: u64) {
        self.forget(t);
        self.bytes += n;
        self.stamps.insert(t, (stamp, n));
    }
    fn remove(&mut self, t: Tile) -> std::io::Result<()> {
        let p = self.dir.join(t.filename());
        if let Ok(m) = fs::symlink_metadata(&p)
            && m.is_file()
        {
            fs::remove_file(&p)?;
        }
        self.forget(t);
        Ok(())
    }
    fn fit(&mut self, extra: u64) -> std::io::Result<()> {
        if self.bytes + extra <= self.budget {
            return Ok(());
        }
        let mut victims = self
            .stamps
            .iter()
            .map(|(k, (age, _))| (*age, *k))
            .collect::<Vec<_>>();
        victims.sort_unstable_by_key(|(age, t)| (*age, t.z, t.x, t.y));
        for (_, k) in victims {
            if self.bytes + extra <= self.budget {
                break;
            }
            self.remove(k)?;
        }
        Ok(())
    }
}
fn fetched(m: &fs::Metadata, now: SystemTime) -> Option<SystemTime> {
    let time = m.modified().ok()?;
    if !(33..=TILE_MAX as u64).contains(&m.len()) || time > now + Duration::from_secs(60) {
        return None;
    }
    (time + Duration::from_secs(2 * WEEK) > now).then_some(time.min(now))
}
fn reusable(p: &Path, m: &fs::Metadata, now: SystemTime) -> bool {
    let Some(stamp) = fetched(m, now) else {
        return false;
    };
    stamp + Duration::from_secs(WEEK) > now
        || open_state_file_nofollow(p).is_ok_and(|f| Policy::load(&f).validator.is_some())
}
enum Local {
    Hit(Entry),
    Validate(Vec<u8>, Policy),
    Miss,
}
impl Disk {
    pub fn open(dir: &Path) -> std::io::Result<Self> {
        Self::with_budget(dir, BYTES)
    }
    fn with_budget(dir: &Path, budget: u64) -> std::io::Result<Self> {
        use std::os::unix::fs::{DirBuilderExt, MetadataExt};
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(dir)?;
        let m = fs::symlink_metadata(dir)?;
        if !m.is_dir() || m.mode() & 0o077 != 0 || m.uid() != rustix::process::geteuid().as_raw() {
            return Err(std::io::Error::other("cache privacy"));
        }
        let mut idx = Index {
            dir: dir.to_owned(),
            bytes: 0,
            stamps: HashMap::new(),
            budget,
        };
        let now = SystemTime::now();
        for item in fs::read_dir(dir)? {
            let p = item?;
            let name = p.file_name();
            let name = name.to_string_lossy();
            if !ours(&name) {
                continue;
            }
            let m = fs::symlink_metadata(p.path())?;
            if !m.is_file() || m.nlink() != 1 {
                continue;
            }
            if let Some(t) = key(&name)
                && reusable(&p.path(), &m, now)
            {
                idx.record(t, m.accessed().unwrap_or(m.modified()?).min(now), m.len())
            } else {
                fs::remove_file(p.path())?
            }
        }
        idx.fit(0)?;
        Ok(Self(Arc::new(std::sync::Mutex::new(idx))))
    }
    fn index(&self) -> Result<std::sync::MutexGuard<'_, Index>, Error> {
        self.0.lock().map_err(|_| Error::Cache)
    }
    fn contains(&self, t: Tile) -> bool {
        self.index()
            .is_ok_and(|index| index.stamps.contains_key(&t))
    }
    fn read(&self, t: Tile) -> Result<Option<Entry>, Error> {
        match self.lookup(t, false)? {
            Local::Hit(e) => Ok(Some(e)),
            _ => Ok(None),
        }
    }
    fn lookup(&self, t: Tile, recheck: bool) -> Result<Local, Error> {
        use std::os::unix::fs::MetadataExt;
        if !t.valid() {
            return Err(Error::Format);
        }
        let mut idx = self.index()?;
        let p = idx.dir.join(t.filename());
        let now = SystemTime::now();
        let m = match fs::symlink_metadata(&p) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                idx.forget(t);
                return Ok(Local::Miss);
            }
            Ok(m) if m.is_file() && m.nlink() == 1 => m,
            _ => return Err(Error::Cache),
        };
        let Some(stamp) = fetched(&m, now) else {
            idx.remove(t).map_err(|_| Error::Cache)?;
            return Ok(Local::Miss);
        };
        let f = open_state_file_nofollow(&p).map_err(|_| Error::Cache)?;
        let policy = Policy::load(&f);
        let until = policy.until(stamp);
        if until <= now {
            if policy.validator.is_none() {
                idx.remove(t).map_err(|_| Error::Cache)?;
                return Ok(Local::Miss);
            }
            if !recheck {
                return Ok(Local::Miss);
            }
        }
        let mut buf = Vec::with_capacity(m.len() as usize);
        (&f).take((TILE_MAX + 1) as u64)
            .read_to_end(&mut buf)
            .map_err(|_| Error::Cache)?;
        let Ok(image) = decode(&buf) else {
            idx.remove(t).map_err(|_| Error::Cache)?;
            return Ok(Local::Miss);
        };
        if until <= now {
            return Ok(Local::Validate(buf, policy));
        }
        // Recency and fetch time are independent. Never prolong the mtime-based TTL.
        let _ = f.set_times(fs::FileTimes::new().set_accessed(now));
        idx.record(t, now, m.len());
        Ok(Local::Hit(Entry { image, until }))
    }
    #[cfg(test)]
    fn store(&self, t: Tile, b: &[u8], stop: &AtomicBool) -> Result<(), Error> {
        self.store_response(t, b, stop, &Policy::default())
    }
    fn store_response(
        &self,
        t: Tile,
        b: &[u8],
        stop: &AtomicBool,
        policy: &Policy,
    ) -> Result<(), Error> {
        if !t.valid() {
            return Err(Error::Format);
        }
        let mut idx = self.index()?;
        let size = b.len() as u64;
        if size > idx.budget || size > TILE_MAX as u64 {
            return Err(Error::Cache);
        }
        if stop.load(Ordering::Acquire) {
            return Err(Error::Cancelled);
        }
        let p = idx.dir.join(t.filename());
        if fs::symlink_metadata(&p).is_ok_and(|m| !m.is_file()) {
            return Err(Error::Cache);
        }
        if idx.stamps.contains_key(&t) {
            idx.remove(t).map_err(|_| Error::Cache)?;
        }
        if policy.seconds == 0 {
            return Ok(());
        }
        idx.fit(size).map_err(|_| Error::Cache)?;
        save_atomic_raw(&p, b).map_err(|_| Error::Cache)?;
        if (policy.validator.is_some() || policy.seconds < WEEK)
            && !open_state_file_nofollow(&p).is_ok_and(|f| policy.save(&f))
            && policy.seconds < WEEK
        {
            idx.remove(t).map_err(|_| Error::Cache)?;
            return Ok(());
        }
        idx.record(t, SystemTime::now(), size);
        Ok(())
    }
}
#[cfg(test)]
pub fn prepare(path: &Path) -> std::io::Result<usize> {
    Ok(Disk::open(path)?
        .0
        .lock()
        .map_err(|_| std::io::Error::other("cache busy"))?
        .stamps
        .len())
}
#[cfg(test)]
pub fn cached(dir: &Path, t: Tile) -> Result<Option<Handle>, Error> {
    Disk::open(dir)
        .map_err(|_| Error::Cache)?
        .read(t)
        .map(|h| h.map(|e| e.image))
}
fn obtain(disk: &Disk, t: Tile, stop: &AtomicBool) -> Result<(Entry, bool), Error> {
    let prior = match disk.lookup(t, true)? {
        Local::Hit(h) => return Ok((h, false)),
        Local::Validate(b, p) => Some((b, p)),
        Local::Miss => None,
    };
    let request = prior.as_ref().and_then(|(_, p)| p.validator.as_deref());
    let raw = fetch(
        tile_url(t).ok_or(Error::Format)?,
        TILE_MAX,
        stop,
        true,
        request,
    )?;
    let (b, policy, downloaded) = tile_http::unpack(&raw, prior)?;
    let image = decode(&b)?;
    disk.store_response(t, &b, stop, &policy)?;
    Ok((
        Entry {
            image,
            until: policy.until(SystemTime::now()),
        },
        downloaded,
    ))
}
const PREVIEW: usize = 48;
pub const PARENT_DEPTH: u8 = 4;
pub fn ancestor(k: Tile, d: u8) -> Option<Tile> {
    (d > 0 && d < k.z).then(|| Tile {
        z: k.z - d,
        x: k.x >> d,
        y: k.y >> d,
    })
}
pub fn children(k: Tile) -> [Tile; 4] {
    std::array::from_fn(|i| Tile {
        z: k.z + 1,
        x: k.x * 2 + (i as u32 % 2),
        y: k.y * 2 + (i as u32 / 2),
    })
}

// Reuse up to 12 unexpired, previously visible handles within the 160-tile cap.
const RECENT: usize = 12;
const BATCH: usize = 12;
const MAX_VISIBLE: usize = 160;
const MAX_EXPIRY_AGE: Duration = Duration::from_secs(2 * WEEK);
const SETTLE: Duration = Duration::from_millis(290);
const SPACING: Duration = Duration::from_millis(360);
type Checked = Vec<(Tile, Result<Option<Entry>, Error>)>;
pub struct Tiles {
    pub images: HashMap<Tile, Handle>,
    pub failed: HashSet<Tile>,
    pub message: Option<Error>,
    pub requested: usize,
    pub downloads: usize,
    pub hits: usize,
    allow_network: bool,
    enabled: bool,
    dir: Option<Disk>,
    fallback: HashMap<Tile, Entry>,
    wanted: HashSet<Tile>,
    grid: Option<Grid>,
    queue: VecDeque<Tile>,
    misses: VecDeque<Tile>,
    check: Option<Job<Checked>>,
    running: Vec<(Tile, Job<(Entry, bool)>)>,
    settle: Instant,
    network: Instant,
    blocked: Option<Instant>,
    budget: VecDeque<Instant>,
    valid: HashMap<Tile, SystemTime>,
    recent: VecDeque<(Tile, Entry)>,
}
impl Tiles {
    pub fn new(dir: Option<PathBuf>) -> Self {
        let path = dir.and_then(|d| Disk::open(&d).ok());
        Self::prepared(path)
    }
    pub fn prepared(path: Option<Disk>) -> Self {
        let t = Instant::now();
        Self {
            images: HashMap::new(),
            failed: HashSet::new(),
            message: None,
            requested: 0,
            downloads: 0,
            hits: 0,
            allow_network: true,
            enabled: true,
            dir: path,
            fallback: HashMap::new(),
            wanted: HashSet::new(),
            grid: None,
            queue: VecDeque::new(),
            misses: VecDeque::new(),
            check: None,
            running: vec![],
            settle: t,
            network: t,
            blocked: None,
            budget: VecDeque::new(),
            valid: HashMap::new(),
            recent: VecDeque::new(),
        }
    }
    pub fn ready(&self) -> bool {
        self.dir.is_some()
    }
    pub fn busy(&self) -> bool {
        !self.queue.is_empty()
            || !self.misses.is_empty()
            || self.check.is_some()
            || !self.running.is_empty()
    }
    fn discard_pending(&mut self) {
        self.queue.clear();
        self.misses.clear();
        self.check = None;
    }
    pub fn pause(&mut self) {
        self.discard_pending();
        self.running.clear();
        self.recent.clear();
        self.grid = None;
    }
    pub fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
        if !enabled {
            self.pause();
        }
    }
    fn wake_at(&self) -> Option<Instant> {
        let work = if !self.queue.is_empty() && self.check.is_none() {
            Some(self.settle - Duration::from_millis(250))
        } else if !self.misses.is_empty() && self.running.len() < 2 {
            let work = self.settle.max(self.network);
            Some(self.blocked.map_or(work, |blocked| work.max(blocked)))
        } else {
            None
        };
        let expiry = self
            .valid
            .values()
            .chain(self.fallback.values().map(|entry| &entry.until))
            .filter_map(|until| {
                let now = SystemTime::now();
                match until.duration_since(now) {
                    Ok(remaining) => Instant::now().checked_add(remaining),
                    Err(expired) => (expired.duration() < MAX_EXPIRY_AGE)
                        .then(|| Instant::now().checked_sub(expired.duration()))
                        .flatten(),
                }
            })
            .min();
        let blocked = (!self.misses.is_empty()).then_some(self.blocked).flatten();
        [work, expiry, blocked].into_iter().flatten().min()
    }
    pub fn subscriptions(&self, streams: &mut Vec<iced::Subscription<crate::app::Msg>>) {
        if !self.enabled {
            return;
        }
        if let Some(when) = self.wake_at() {
            streams.push(crate::deadline::work(when));
        }
        if let Some(check) = &self.check {
            streams.push(check.wake());
        }
        for (_, task) in &self.running {
            streams.push(task.wake());
        }
    }
    fn accept(&mut self, k: Tile, h: Entry) {
        if h.until <= SystemTime::now() {
            return;
        }
        self.images.insert(k, h.image);
        self.valid.insert(k, h.until);
        if self.images.len() >= self.requested {
            self.fallback.clear()
        }
    }

    fn old_image(&self, key: Tile, now: SystemTime) -> Option<Entry> {
        if let Some(image) = self.images.get(&key)
            && let Some(until) = self.valid.get(&key).copied().filter(|t| *t > now)
        {
            return Some(Entry {
                image: image.clone(),
                until,
            });
        }
        self.fallback
            .get(&key)
            .filter(|v| v.until > now)
            .or_else(|| {
                self.recent
                    .iter()
                    .find(|(k, e)| *k == key && e.until > now)
                    .map(|(_, e)| e)
            })
            .cloned()
    }
    fn preserve(&mut self, wanted: &[Tile]) {
        let now = SystemTime::now();
        let mut kept = HashMap::new();
        for tile in wanted {
            if let Some(v) = self.fallback.remove(tile).filter(|v| v.until > now) {
                self.images.insert(*tile, v.image);
                self.valid.insert(*tile, v.until);
            }
        }
        for &tile in wanted {
            if kept.len() >= PREVIEW {
                break;
            }
            if self.old_image(tile, now).is_some() {
                continue;
            }
            for d in 1..=PARENT_DEPTH {
                let Some(parent) = ancestor(tile, d) else {
                    break;
                };
                if let Some(v) = self.old_image(parent, now) {
                    kept.insert(parent, v);
                    break;
                }
            }
        }
        for &tile in wanted {
            if kept.len() >= PREVIEW {
                break;
            }
            if tile.z < crate::geo::MAX_Z && self.old_image(tile, now).is_none() {
                for child in children(tile) {
                    if kept.len() < PREVIEW
                        && let Some(v) = self.old_image(child, now)
                    {
                        kept.insert(child, v);
                    }
                }
            }
        }
        self.fallback = kept;
    }
    pub fn image(&self, k: Tile) -> Option<&Handle> {
        self.images.get(&k).filter(|_| {
            self.valid
                .get(&k)
                .is_some_and(|until| *until > SystemTime::now())
        })
    }
    pub fn preview(&self, k: Tile) -> Option<&Handle> {
        self.fallback
            .get(&k)
            .filter(|entry| entry.until > SystemTime::now())
            .map(|entry| &entry.image)
            .or_else(|| self.image(k))
    }
    pub fn has_raster(&self) -> bool {
        !self.images.is_empty() || !self.fallback.is_empty()
    }
    fn have_parent(&self, k: Tile) -> bool {
        (1..=PARENT_DEPTH)
            .filter_map(|d| ancestor(k, d))
            .any(|a| self.preview(a).is_some())
    }

    fn retain_visible(&mut self, keys: &HashSet<Tile>) {
        let now = SystemTime::now();
        // Restore reversals before evicting departed keys. Evict oldest first.
        let mut restore = Vec::new();
        self.recent.retain(|(k, v)| {
            if v.until <= now {
                return false;
            }
            if keys.contains(k) {
                restore.push((*k, v.image.clone(), v.until));
                false
            } else {
                true
            }
        });
        let limit = RECENT.min(MAX_VISIBLE.saturating_sub(keys.len()));
        self.recent.truncate(limit);
        let valid = &mut self.valid;
        let recent = &mut self.recent;
        self.images.retain(|k, h| {
            if keys.contains(k) && valid.get(k).is_some_and(|until| *until > now) {
                return true;
            }
            if let Some(t) = valid.remove(k).filter(|end| *end > now && limit != 0) {
                if recent.len() == limit {
                    recent.pop_back();
                }
                recent.push_front((
                    *k,
                    Entry {
                        image: h.clone(),
                        until: t,
                    },
                ));
            }
            false
        });
        for (k, image, until) in restore {
            if until > SystemTime::now() {
                self.accept(k, Entry { image, until });
            }
        }
    }
    pub fn set(&mut self, view: View) {
        self.plan(view, true)
    }
    pub fn plan(&mut self, view: View, allow_network: bool) {
        self.enabled = true;
        if self.allow_network != allow_network {
            self.pause();
            self.allow_network = allow_network;
            self.failed.clear();
        }
        let t = Instant::now();
        self.settle = t + SETTLE;
        let grid = view.grid();
        // Beyond the cap a sub-tile drag can change the nearest 160 cells.
        if self.grid == Some(grid) && !grid.capped() {
            return;
        }
        self.grid = Some(grid);
        let wanted = view.needed();
        let keys: HashSet<_> = wanted.iter().copied().collect();
        self.running.retain(|(k, _)| keys.contains(k));
        self.check = None;
        self.requested = wanted.len();
        self.preserve(&wanted);
        self.retain_visible(&keys);
        self.wanted = keys.clone();
        self.failed.retain(|k| keys.contains(k));
        if self.failed.is_empty() {
            self.message = None;
        }
        if !self.ready() {
            self.message = Some(Error::Cache);
            self.discard_pending();
            return;
        }
        if self.allow_network && self.blocked.is_some_and(|until| until > t) {
            self.message = Some(Error::RateLimited);
            self.discard_pending();
            return;
        }
        let checked: HashSet<_> = self.misses.drain(..).collect();
        self.queue.clear();
        for k in wanted {
            if self.images.contains_key(&k)
                || self.running.iter().any(|(x, _)| *x == k)
                || self.failed.contains(&k)
            {
                continue;
            }
            if checked.contains(&k) {
                self.misses.push_back(k)
            } else {
                self.queue.push_back(k)
            }
        }
    }
    pub fn retry(&mut self, view: View) {
        self.failed.clear();
        self.grid = None;
        self.set(view)
    }
    fn failed_tile(&mut self, k: Tile, e: Error, t: Instant) -> bool {
        self.message = Some(e);
        self.failed.insert(k);
        if e == Error::RateLimited {
            self.blocked = Some(t + Duration::from_secs(300));
            self.pause();
            return true;
        }
        let halt = matches!(
            e,
            Error::Service | Error::Cache | Error::Network | Error::Tool | Error::Timeout
        ) || self.failed.len() >= 3;
        if halt {
            self.discard_pending();
        }
        halt
    }
    fn take_checked(&mut self, t: Instant) {
        let Some(result) = self.check.as_ref().and_then(Job::poll) else {
            return;
        };
        self.check = None;
        match result {
            Ok(group) => {
                for (k, v) in group {
                    if !self.wanted.contains(&k) {
                        if self.fallback.len() < PREVIEW
                            && let Ok(Some(h)) = v
                            && self.wanted.iter().any(|&target| {
                                !self.images.contains_key(&target)
                                    && (1..=PARENT_DEPTH).any(|d| ancestor(target, d) == Some(k))
                            })
                        {
                            self.fallback.insert(k, h);
                        }
                        continue;
                    }
                    match v {
                        Ok(Some(h)) => {
                            self.hits += 1;
                            self.accept(k, h)
                        }
                        Ok(None) if self.allow_network => self.misses.push_back(k),
                        Ok(None) => {}
                        Err(e) => {
                            if self.failed_tile(k, e, t) {
                                break;
                            }
                        }
                    }
                }
            }
            Err(e) => {
                self.message = Some(e);
                self.discard_pending()
            }
        }
    }
    fn read_batch(&mut self, dir: Disk) {
        let n = BATCH.min(self.queue.len());
        let part: Vec<_> = self.queue.drain(..n).collect();
        let need_preview: HashSet<_> = part
            .iter()
            .filter(|k| !self.have_parent(**k))
            .copied()
            .collect();
        match Job::start(move |stop| {
            let mut found = Vec::with_capacity(part.len());
            for k in part {
                if stop.load(Ordering::Acquire) {
                    return Err(Error::Cancelled);
                }
                let exact = dir.read(k);
                if matches!(exact, Ok(None)) && need_preview.contains(&k) {
                    // Disk-only ancestor lookup. Never put an ancestor into the miss queue.
                    for d in 1..=PARENT_DEPTH {
                        let Some(parent) = ancestor(k, d) else { break };
                        if found.iter().any(|(t, _)| *t == parent) {
                            break;
                        }
                        if dir.contains(parent)
                            && let Ok(Some(hit)) = dir.read(parent)
                        {
                            found.push((parent, Ok(Some(hit))));
                            break;
                        }
                    }
                }
                found.push((k, exact));
            }
            Ok(found)
        }) {
            Ok(job) => {
                self.check = Some(job);
            }
            Err(e) => {
                self.message = Some(e);
                self.discard_pending();
            }
        }
    }
    pub fn tick(&mut self) {
        if !self.enabled {
            return;
        }
        let t = Instant::now();
        let now = SystemTime::now();
        if self.valid.values().any(|until| *until <= now)
            || self.fallback.values().any(|entry| entry.until <= now)
            || self.recent.iter().any(|(_, entry)| entry.until <= now)
            || self.images.keys().any(|k| !self.valid.contains_key(k))
        {
            // Expiry changes coverage without pointer or navigation input.
            let wanted: Vec<_> = self.wanted.iter().copied().collect();
            let keys: HashSet<_> = wanted.iter().copied().collect();
            self.preserve(&wanted);
            self.retain_visible(&keys);
            for k in wanted {
                if self.images.contains_key(&k)
                    || self.running.iter().any(|(running, _)| *running == k)
                    || self.failed.contains(&k)
                {
                    continue;
                }
                self.queue.push_back(k);
            }
        }
        let mut i = 0;
        while i < self.running.len() {
            let Some(r) = self.running[i].1.poll() else {
                i += 1;
                continue;
            };
            let (k, _) = self.running.swap_remove(i);
            match r {
                Ok((h, new)) => {
                    self.accept(k, h);
                    if new {
                        self.downloads += 1
                    } else {
                        self.hits += 1
                    }
                }
                Err(e) => {
                    self.failed_tile(k, e, t);
                }
            }
        }
        self.take_checked(t);
        let Some(dir) = self.dir.as_ref() else { return };
        // A bounded local check and a rate-limited miss can progress on the
        // same tick. Neither waits on the foreground search or route worker.
        if self.check.is_none()
            && !self.queue.is_empty()
            && t + Duration::from_millis(250) >= self.settle
        {
            self.read_batch(dir.clone());
        }
        if self.blocked.is_some_and(|until| until <= t) {
            self.queue.append(&mut self.misses);
        }
        if !self.allow_network
            || self.blocked.is_some_and(|until| until > t)
            || self.running.len() >= 2
            || t < self.network
            || t < self.settle
        {
            return;
        }
        let Some(tile) = self.misses.pop_front() else {
            return;
        };
        self.budget
            .retain(|old| t.saturating_duration_since(*old) < Duration::from_secs(3600));
        if self.budget.len() >= 400 {
            self.misses.clear();
            self.message = Some(Error::RateLimited);
            return;
        }
        let Some(dir) = self.dir.clone() else { return };
        match Job::start(move |stop| obtain(&dir, tile, stop)) {
            Ok(job) => {
                self.running.push((tile, job));
                self.budget.push_back(t);
                self.network = t + SPACING;
            }
            Err(e) => {
                self.message = Some(e);
                self.discard_pending();
            }
        }
    }
}

#[derive(Default)]
pub struct Rate {
    occasional: VecDeque<Instant>,
    q: VecDeque<Instant>,
    slow: Option<Instant>,
}
impl Rate {
    // This isn't a provider entitlement. Keep demo lookups occasional even
    // when a user keeps switching categories. Cache hits never reach here.
    pub fn lookup(&mut self, t: Instant, photon: bool) -> Result<(), String> {
        if photon {
            self.occasional
                .retain(|s| t.saturating_duration_since(*s) < Duration::from_secs(3600));
            if self.occasional.len() >= 24 {
                return Err(crate::i18n::tr(
                    "Photon demo limit for this app. Try again in an hour.",
                ));
            }
            if self
                .occasional
                .back()
                .is_some_and(|prev| t.saturating_duration_since(*prev) < Duration::from_secs(5))
            {
                return Err(crate::i18n::tr("Wait five seconds between place lookups."));
            }
        }
        if !self.take(t) {
            return Err(crate::i18n::tr("Please wait before the next lookup."));
        }
        if photon {
            self.occasional.push_back(t);
        }
        Ok(())
    }
    pub fn take(&mut self, t: Instant) -> bool {
        self.q
            .retain(|p| t.saturating_duration_since(*p) < Duration::from_secs(60));
        if self.slow.is_some_and(|until| until > t)
            || self.q.len() >= 12
            || self.q.back().is_some_and(|prev| {
                t.saturating_duration_since(*prev) < Duration::from_millis(1300)
            })
        {
            return false;
        }
        self.q.push_back(t);
        true
    }
    pub fn backoff(&mut self) {
        self.slow = Some(Instant::now() + Duration::from_secs(300))
    }
}

#[cfg(test)]
impl Tiles {
    pub(crate) fn qa_seed(&mut self, k: Tile, h: Handle) {
        self.accept(
            k,
            Entry {
                image: h,
                until: SystemTime::now() + Duration::from_secs(WEEK),
            },
        );
    }
    pub(crate) fn qa_expiry(&mut self, k: Tile, until: SystemTime) {
        self.valid.insert(k, until);
    }
}

#[cfg(test)]
mod tile_checks {
    use super::*;
    use iced::Size;
    fn local_view(size: Size) -> View {
        View {
            size,
            center: crate::geo::LONDON,
            z: 16,
        }
    }
    fn memory(i: u32) -> Entry {
        Entry {
            image: Handle::from_rgba(256, 256, vec![i as u8; 256 * 256 * 4]),
            until: SystemTime::now() + Duration::from_secs(5),
        }
    }
    fn seeded(t: &mut Tiles, v: View) {
        t.set(v);
        let list: Vec<_> = t.queue.drain(..).collect();
        for k in list {
            t.accept(k, memory(k.x));
        }
        assert_eq!(t.images.len(), v.needed().len());
    }
    #[test]
    fn same_cell_shifts_do_not_rebuild_or_drop_coverage() {
        let tmp = tempfile::tempdir().unwrap();
        let mut t = Tiles::new(Some(tmp.path().join("cache")));
        for (z, width) in [(16, 554.), (1, 980.), (18, 2480.), (5, 4600.)] {
            let mut v = local_view(Size::new(width, 592.));
            v.z = z;
            for step in 0..700 {
                v.pan(0.9, 0.23);
                if step == 200 {
                    v.center.lon = 179.99999;
                }
                if step == 400 {
                    v.center.lat = 85.05112;
                }
                t.set(v);
                let mut a = t.queue.clone().into_iter().collect::<HashSet<_>>();
                a.extend(t.images.keys().copied());
                assert_eq!(a, v.needed().into_iter().collect());
            }
        }
    }
    #[test]
    fn reversal_retains_the_same_pixels_then_drops_expired_handles() {
        let tmp = tempfile::tempdir().unwrap();
        let mut t = Tiles::new(Some(tmp.path().join("cache")));
        let v = local_view(Size::new(554., 592.));
        seeded(&mut t, v);
        let before: HashMap<_, _> = t.images.iter().map(|(k, v)| (*k, v.id())).collect();
        let mut shifted = v;
        shifted.pan(256., 0.);
        seeded(&mut t, shifted);
        assert!(!t.recent.is_empty());
        t.set(v);
        assert!(t.queue.is_empty());
        for (k, expected) in before {
            assert_eq!(t.images[&k].id(), expected);
        }
        seeded(&mut t, shifted);
        for (_, v) in &mut t.recent {
            v.until = SystemTime::UNIX_EPOCH;
        }
        t.set(v);
        assert!(!t.queue.is_empty());
        t.pause();
        assert!(t.recent.is_empty() && !t.busy());
    }
    #[test]
    fn retained_tiles_stay_under_a_fixed_pixel_budget() {
        let tmp = tempfile::tempdir().unwrap();
        let mut t = Tiles::new(Some(tmp.path().join("cache")));
        let mut v = local_view(Size::new(1024., 768.));
        for i in 0..48 {
            v.pan(255., 5.);
            if i == 46 {
                v.size = Size::new(4900., 3000.);
            }
            seeded(&mut t, v);
            assert!(t.images.len() + t.recent.len() <= MAX_VISIBLE);
            assert!(t.recent.len() <= RECENT);
            assert_eq!(t.valid.len(), t.images.len());
            assert!(t.recent.iter().all(|(k, _)| !t.images.contains_key(k)));
        }
    }
    #[test]
    fn stale_work_is_cancelled_and_an_offscreen_reply_cannot_arrive() {
        let tmp = tempfile::tempdir().unwrap();
        let mut t = Tiles::new(Some(tmp.path().join("cache")));
        let mut v = local_view(Size::new(550., 670.));
        t.set(v);
        let tile = t.queue.pop_front().unwrap();
        t.check = Some(Job::start(move |_| Ok(vec![(tile, Ok(Some(memory(1))))])).unwrap());
        t.running
            .push((tile, Job::start(move |_| Ok((memory(2), true))).unwrap()));
        v.pan(1208., 0.);
        t.set(v);
        assert!(t.check.is_none() && t.running.is_empty());
        t.tick();
        assert!(t.images.is_empty() && t.downloads == 0);
        t.pause();
        t.tick();
        assert!(!t.busy() && t.wake_at().is_none());
    }
    #[test]
    fn expiry_preserves_backoff_until_it_expires() {
        let tmp = tempfile::tempdir().unwrap();
        let mut t = Tiles::new(Some(tmp.path().join("cache")));
        let k = Tile {
            z: 16,
            x: 32744,
            y: 21790,
        };
        let now = Instant::now();
        t.blocked = Some(now + Duration::from_secs(300));
        t.failed.insert(k);
        t.wanted.insert(k);
        t.requested = 1;
        t.misses.push_back(k);
        t.valid.insert(k, SystemTime::UNIX_EPOCH);
        t.tick();
        assert!(t.failed.contains(&k));
        assert!(t.misses.contains(&k));
        assert!(t.running.is_empty());
        assert_eq!(t.downloads, 0);
        let wake = t.wake_at().expect("backoff expiry must be scheduled");
        assert_eq!(wake, t.blocked.unwrap());
        assert!(wake > Instant::now());
        assert!(t.wake_at().is_some());
    }

    #[test]
    fn blocked_miss_wakes_only_at_backoff_end() {
        let tmp = tempfile::tempdir().unwrap();
        let mut t = Tiles::new(Some(tmp.path().join("cache")));
        let tile = Tile {
            z: 16,
            x: 32744,
            y: 21790,
        };
        let blocked = Instant::now() + Duration::from_secs(300);
        t.blocked = Some(blocked);
        t.misses.push_back(tile);
        for _ in 0..2 {
            assert_eq!(t.wake_at(), Some(blocked));
            assert!(t.wake_at().unwrap() > Instant::now());
            t.tick();
            assert!(t.running.is_empty());
            assert_eq!(t.downloads, 0);
            assert!(t.misses.contains(&tile));
        }
    }

    #[test]
    fn future_exact_fallback_and_backoff_deadlines_stay_in_the_future() {
        let tmp = tempfile::tempdir().unwrap();
        let mut t = Tiles::new(Some(tmp.path().join("cache")));
        assert_eq!(t.wake_at(), None);
        let exact = Tile {
            z: 16,
            x: 32744,
            y: 21790,
        };
        let fallback = Tile {
            z: 15,
            x: 16372,
            y: 10895,
        };
        let exact_until = SystemTime::now() + Duration::from_secs(3600);
        let fallback_until = SystemTime::now() + Duration::from_secs(1800);
        t.images
            .insert(exact, Handle::from_rgba(256, 256, vec![1; 256 * 256 * 4]));
        t.valid.insert(exact, exact_until);
        t.fallback.insert(
            fallback,
            Entry {
                image: Handle::from_rgba(256, 256, vec![0; 256 * 256 * 4]),
                until: fallback_until,
            },
        );
        t.blocked = Some(Instant::now() + Duration::from_secs(900));
        t.settle = Instant::now() + Duration::from_secs(2700);
        t.network = t.settle;
        t.misses.clear();
        let wake = t.wake_at().expect("future expiry must be scheduled");
        assert!(t.image(exact).is_some());
        assert!(t.preview(fallback).is_some());
        assert!(wake > Instant::now() + Duration::from_secs(1500));
        assert!(wake < Instant::now() + Duration::from_secs(1900));
        t.tick();
        t.misses.push_back(exact);
        t.settle = t.blocked.unwrap();
        let wake = t.wake_at().expect("backoff expiry must be scheduled");
        assert!(wake >= t.blocked.unwrap());
        assert!(wake < Instant::now() + Duration::from_secs(1000));
        assert_eq!(t.downloads, 0);
    }

    #[test]
    fn local_quota_and_rate_error_cannot_bypass_backoff() {
        let tmp = tempfile::tempdir().unwrap();
        let mut t = Tiles::new(Some(tmp.path().join("cache")));
        let v = local_view(Size::new(520., 620.));
        let now = Instant::now();
        t.budget.extend(std::iter::repeat_n(now, 400));
        t.set(v);
        t.misses.extend(t.queue.drain(..));
        t.settle = now;
        t.tick();
        assert!(!t.busy());
        assert_eq!(t.message, Some(Error::RateLimited));
        t.budget.clear();
        t.retry(v);
        assert!(t.busy());
        assert!(t.failed_tile(v.needed()[0], Error::RateLimited, now));
        t.retry(v);
        assert_eq!(t.message, Some(Error::RateLimited));
        assert!(!t.busy() && t.wake_at().is_none());
    }
    #[test]
    fn two_network_slots_are_separate_from_a_visible_cache_batch() {
        let tmp = tempfile::tempdir().unwrap();
        let mut t = Tiles::new(Some(tmp.path().join("cache")));
        let v = local_view(Size::new(900., 720.));
        t.set(v);
        let keys = v.needed();
        t.misses.push_back(t.queue.pop_front().unwrap());
        t.network = t.settle + Duration::from_millis(360);
        // Every worker represented here is a local stand-in. No transfer is started.
        assert_eq!(t.wake_at(), Some(t.settle - Duration::from_millis(250)));
        t.check = Some(Job::start(|_| Ok(Vec::new())).unwrap());
        assert_eq!(t.wake_at(), Some(t.network));
        for k in &keys[1..3] {
            t.running
                .push((*k, Job::start(|_| Ok((memory(2), false))).unwrap()));
        }
        assert!(t.wake_at().is_none());
        let mut streams = vec![];
        t.subscriptions(&mut streams);
        assert_eq!(streams.len(), 3);
        t.pause();
        assert!(t.wake_at().is_none());
    }
    fn generated_png() -> Vec<u8> {
        let mut x = 0x7357_1dd5u32;
        let pixels = image::RgbImage::from_fn(256, 256, |_, _| {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            image::Rgb([x as u8, (x >> 8) as u8, (x >> 16) as u8])
        });
        let mut out = std::io::Cursor::new(Vec::new());
        pixels.write_to(&mut out, image::ImageFormat::Png).unwrap();
        out.into_inner()
    }
    #[test]
    fn revalidation_requires_a_private_expired_tagged_entry() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("cache");
        let disk = Disk::open(&dir).unwrap();
        let stop = AtomicBool::new(false);
        let t = Tile { x: 3, y: 2, z: 3 };
        let tag = Policy {
            seconds: 300,
            validator: Some("If-None-Match: \"abc123\"".into()),
        };
        let png = generated_png();
        disk.store_response(t, &png, &stop, &tag).unwrap();
        let p = dir.join(t.filename());
        if !p.exists() {
            assert!(disk.read(t).unwrap().is_none());
            return;
        }
        assert!(disk.read(t).unwrap().is_some());
        fs::File::open(&p)
            .unwrap()
            .set_modified(SystemTime::now() - Duration::from_secs(301))
            .unwrap();
        drop(disk);
        let disk = Disk::open(&dir).unwrap();
        assert!(disk.read(t).unwrap().is_none());
        let Local::Validate(old, policy) = disk.lookup(t, true).unwrap() else {
            panic!("expected stale validator")
        };
        assert_eq!(old, png);
        assert_eq!(policy, tag);
        let (bytes, renewed, new) = tile_http::unpack(b"\n\n\n\n304", Some((old, policy))).unwrap();
        assert!(!new);
        disk.store_response(t, &bytes, &stop, &renewed).unwrap();
        assert!(disk.read(t).unwrap().is_some());
        disk.store_response(
            t,
            &png,
            &stop,
            &Policy {
                seconds: 0,
                validator: None,
            },
        )
        .unwrap();
        assert!(!p.exists() && !disk.contains(t));
        println!(
            "Validator retained through reopen, expired pixels withheld until 304; no-store removed disk entry."
        );
    }
    #[test]
    fn payload_lru_survives_restart_and_never_renews_ttl() {
        let tmp = tempfile::tempdir().unwrap();
        let p = tmp.path().join("cache");
        let k = |x| Tile { z: 12, x, y: 1 };
        let path = |x| p.join(k(x).filename());
        let b = generated_png();
        assert!(decode(&b).is_ok());
        let count = (BYTES / b.len() as u64) as u32;
        let stop = AtomicBool::new(false);
        let stamp = SystemTime::now() - Duration::from_secs(3600);
        let disk = Disk::open(&p).unwrap();
        for i in 0..count {
            disk.store(k(i), &b, &stop).unwrap();
            fs::File::open(path(i))
                .unwrap()
                .set_times(fs::FileTimes::new().set_accessed(stamp + Duration::from_secs(i.into())))
                .unwrap();
        }
        let birth = fs::metadata(path(0)).unwrap().modified().unwrap();
        assert!(disk.read(k(0)).unwrap().is_some());
        assert_eq!(fs::metadata(path(0)).unwrap().modified().unwrap(), birth);
        drop(disk);
        let disk = Disk::open(&p).unwrap();
        for i in count..count + 3 {
            disk.store(k(i), &b, &stop).unwrap();
            assert!(disk.index().unwrap().bytes <= BYTES);
        }
        assert!(disk.contains(k(0)));
        assert!((1..4).all(|i| !path(i).exists()));
        let stat = disk.index().unwrap();
        assert_eq!(stat.stamps.len(), count as usize);
        assert_eq!(stat.bytes, u64::from(count) * b.len() as u64);
        let total: u64 = fs::read_dir(&p)
            .unwrap()
            .map(|e| e.unwrap().metadata().unwrap().len())
            .sum();
        assert_eq!(total, stat.bytes);
        println!(
            "25 MiB: offered {} × {}, retained {} files, {} bytes. Three oldest evicted; touched tile retained after reopen.",
            count + 3,
            b.len(),
            count,
            total
        );
        drop(stat);
        drop(disk);
        fs::write(path(5), [5; 88]).unwrap();
        fs::write(path(6), vec![8; TILE_MAX + 1]).unwrap();
        fs::File::open(path(7))
            .unwrap()
            .set_modified(stamp - Duration::from_secs(WEEK))
            .unwrap();
        fs::write(p.join("notes.txt"), "untouched").unwrap();
        let disk = Disk::open(&p).unwrap();
        assert!(disk.read(k(5)).unwrap().is_none());
        assert!((5..8).all(|i| !path(i).exists()));
        assert!(p.join("notes.txt").exists());
        stop.store(true, Ordering::Release);
        assert_eq!(disk.store(k(8), &b, &stop), Err(Error::Cancelled));
    }
    fn settle_disk(t: &mut Tiles) {
        t.settle = Instant::now();
        t.network = Instant::now() + Duration::from_secs(3600);
        let start = Instant::now();
        while !t.queue.is_empty() || t.check.is_some() {
            t.tick();
            assert!(start.elapsed() < Duration::from_secs(6));
            std::thread::sleep(Duration::from_millis(1));
        }
        assert!(t.running.is_empty() && t.downloads == 0);
    }
    #[test]
    fn disk_parents_are_local_only_and_paused_restart_uses_exact_cache() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("cache");
        let parent = local_view(Size::new(554., 592.));
        let mut v = parent;
        v.zoom(1, v.middle());
        let disk = Disk::open(&dir).unwrap();
        let b = generated_png();
        let stop = AtomicBool::new(false);
        for k in parent.needed() {
            disk.store(k, &b, &stop).unwrap();
        }
        drop(disk);
        let mut t = Tiles::new(Some(dir.clone()));
        t.plan(parent, false);
        settle_disk(&mut t);
        assert_eq!(t.hits, parent.needed().len());
        assert!(!t.busy() && t.budget.is_empty());
        t.plan(v, false);
        assert!(v.needed().iter().all(|k| t.have_parent(*k)));
        settle_disk(&mut t);
        assert!(!t.busy() && t.misses.is_empty());
        let mut t = Tiles::new(Some(dir));
        t.set(v);
        settle_disk(&mut t);
        assert!(v.needed().iter().all(|k| t.have_parent(*k)));
        assert_eq!(t.misses.iter().copied().collect::<Vec<_>>(), v.needed());
        println!(
            "{} target cells; {} local parent handles; zero ancestor requests.",
            v.needed().len(),
            t.fallback.len()
        );
        t.set(parent);
        assert!(
            v.needed()
                .iter()
                .all(|k| t.images.contains_key(&ancestor(*k, 1).unwrap()))
        );
        t.plan(v, false);
        settle_disk(&mut t);
        assert!(t.misses.is_empty());
        v.center.lon = 144.953;
        t.plan(v, false);
        assert!(t.fallback.is_empty());
    }
    #[test]
    fn zoom_reversal_restores_children_and_expires_stale_previews() {
        let tmp = tempfile::tempdir().unwrap();
        let mut t = Tiles::new(Some(tmp.path().join("cache")));
        let mut v = local_view(Size::new(1120., 751.));
        v.center.lon = 179.999;
        seeded(&mut t, v);
        let mut coarse = v;
        coarse.zoom(-1, v.middle());
        t.set(coarse);
        for k in v.needed() {
            assert!(t.preview(k).is_some());
        }
        t.set(v);
        assert_eq!(t.images.len(), v.needed().len());
        let mut high = v;
        high.zoom(1, high.middle());
        t.set(high);
        assert!(high.needed().iter().all(|k| t.have_parent(*k)));
        let k = high.needed()[0];
        for entry in t.fallback.values_mut() {
            entry.until = SystemTime::UNIX_EPOCH;
        }
        t.recent.clear();
        high.zoom(1, high.middle());
        t.set(high);
        assert!(t.fallback.is_empty());

        assert!(t.preview(k).is_none());
    }

    #[test]
    fn expiry_deadline_withdraws_exact_and_fallback_without_a_new_plan() {
        let tmp = tempfile::tempdir().unwrap();
        let v = local_view(Size::new(554., 592.));
        let k = v.needed()[0];
        let expiry = SystemTime::now() + Duration::from_millis(35);
        let mut tiles = Tiles::new(Some(tmp.path().join("cache")));
        let entry = Entry {
            image: Handle::from_rgba(256, 256, vec![128; 256 * 256 * 4]),
            until: expiry,
        };
        tiles.wanted.insert(k);
        tiles.requested = 1;
        tiles.accept(k, entry.clone());
        tiles.fallback.insert(k, entry);
        tiles.dir = None;
        assert!(tiles.image(k).is_some());
        assert!(tiles.preview(k).is_some());
        let deadline = tiles.wake_at().expect("tile expiry must schedule a redraw");
        assert!(deadline <= Instant::now() + Duration::from_millis(100));
        std::thread::sleep(Duration::from_millis(50));
        assert!(tiles.image(k).is_none());
        assert!(tiles.preview(k).is_none());
        tiles.tick();
        assert!(tiles.image(k).is_none());
        assert!(tiles.preview(k).is_none());
        assert!(tiles.queue.contains(&k));

        let mut paused = Tiles::new(Some(tmp.path().join("paused")));
        paused.wanted.insert(k);
        paused.requested = 1;
        paused.accept(
            k,
            Entry {
                image: Handle::from_rgba(256, 256, vec![128; 256 * 256 * 4]),
                until: SystemTime::UNIX_EPOCH,
            },
        );
        paused.plan(v, false);
        assert!(paused.image(k).is_none());
        assert!(paused.running.is_empty() && paused.misses.is_empty());
        assert_eq!(paused.downloads, 0);
    }
}
