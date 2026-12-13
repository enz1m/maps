//! GET-only fixed hosts. No search while typing and no offscreen prefetch.
use crate::{
    data::{List, MAX_BODY, Query, now, parse},
    geo::{Grid, Tile, View},
};
use enzui_core::atomic_state::{open_state_file_nofollow, save_atomic_raw};
use iced::widget::image::Handle;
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
    pub fn message(self) -> &'static str {
        match self {
            Self::Network => "No connection. Try again when online.",
            Self::RateLimited => "Service limit reached. Please wait.",
            Self::Service => "Service unavailable. Try again later.",
            Self::Timeout => "Request timed out. Try again.",
            Self::Format => "Unexpected data. Try another area.",
            Self::Tool => "HTTPS requires curl at /usr/bin/curl.",
            Self::Cache => "Private tile cache unavailable or full.",
            Self::Cancelled => "Request cancelled.",
        }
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
fn fetch(url: String, max: usize, abort: &AtomicBool) -> Result<Vec<u8>, Error> {
    if abort.load(Ordering::Acquire) {
        return Err(Error::Cancelled);
    }
    let start = Instant::now();
    // The generated URL, including encoded search text, is not exposed via argv.
    let mut child = Command::new("/usr/bin/curl")
        .args([
            "--disable",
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
            "\\n%{http_code}",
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
                        .take((max + 5) as u64)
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
    Ok(body(&raw.ok_or(Error::Network)?, max)?.to_vec())
}

pub fn body_for(q: &Query, stop: &AtomicBool) -> Result<Vec<u8>, Error> {
    fetch(q.url().ok_or(Error::Format)?, MAX_BODY, stop)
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
        let handle = thread::Builder::new()
            .name("maps-read".into())
            .spawn(move || {
                let _ = tx.send(f(&flag));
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
// Only per-viewport requests are cached. The body-only transport uses the policy’s
// ≥7-day fallback for clients without header processing. Never evict a fresh tile.
pub fn prepare(path: &Path) -> std::io::Result<usize> {
    use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(path)?;
    let m = fs::symlink_metadata(path)?;
    if !m.is_dir() || m.permissions().mode() & 0o077 != 0 {
        return Err(std::io::Error::other("cache privacy"));
    }
    let mut count = 0;
    for entry in fs::read_dir(path)?.take(4097) {
        let p = entry?;
        if !ours(&p.file_name().to_string_lossy()) {
            continue;
        }
        let m = fs::symlink_metadata(p.path())?;
        if !m.is_file() {
            continue;
        }
        if m.modified()?.elapsed().is_ok_and(|d| d.as_secs() >= WEEK) {
            fs::remove_file(p.path())?
        } else {
            count += 1
        }
    }
    Ok(count)
}
#[cfg(test)]
pub fn cached(dir: &Path, t: Tile) -> Result<Option<Handle>, Error> {
    cache_entry(dir, t).map(|x| x.map(|v| v.image))
}
struct Entry {
    image: Handle,
    until: SystemTime,
}
fn cache_entry(dir: &Path, t: Tile) -> Result<Option<Entry>, Error> {
    if !t.valid() {
        return Err(Error::Format);
    }
    let path = dir.join(t.filename());
    let until = match fs::symlink_metadata(&path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Ok(m) if m.is_file() && m.len() <= TILE_MAX as u64 => {
            let now = SystemTime::now();
            let mtime = m.modified().map_err(|_| Error::Cache)?;
            let end = mtime
                .min(now)
                .checked_add(Duration::from_secs(WEEK))
                .ok_or(Error::Cache)?;
            if end <= now {
                return Ok(None);
            }
            end
        }
        _ => return Err(Error::Cache),
    };
    let mut data = Vec::new();
    open_state_file_nofollow(&path)
        .map_err(|_| Error::Cache)?
        .take((TILE_MAX + 1) as u64)
        .read_to_end(&mut data)
        .map_err(|_| Error::Cache)?;
    decode(&data).map(|image| Some(Entry { image, until }))
}
fn obtain(dir: &Path, t: Tile, permit: bool, stop: &AtomicBool) -> Result<(Entry, bool), Error> {
    if let Some(h) = cache_entry(dir, t)? {
        return Ok((h, false));
    }
    if !permit {
        return Err(Error::Cache);
    }
    let b = fetch(tile_url(t).ok_or(Error::Format)?, TILE_MAX, stop)?;
    let image = decode(&b)?;
    if stop.load(Ordering::Acquire) {
        return Err(Error::Cancelled);
    }
    let path = dir.join(t.filename());
    save_atomic_raw(&path, &b).map_err(|_| Error::Cache)?;
    Ok((
        Entry {
            image,
            until: SystemTime::now() + Duration::from_secs(WEEK),
        },
        true,
    ))
}
// Reuse up to 12 unexpired, previously visible handles within the 160-tile cap.
const RECENT: usize = 12;
const BATCH: usize = 12;
const MAX_VISIBLE: usize = 160;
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
    dir: Option<PathBuf>,
    used: usize,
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
        let path = dir.and_then(|d| prepare(&d).ok().map(|n| (d, n)));
        Self::prepared(path)
    }
    pub fn prepared(path: Option<(PathBuf, usize)>) -> Self {
        let used = path.as_ref().map_or(0, |x| x.1);
        let t = Instant::now();
        Self {
            images: HashMap::new(),
            failed: HashSet::new(),
            message: None,
            requested: 0,
            downloads: 0,
            hits: 0,
            dir: path.map(|x| x.0),
            used,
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
    fn wake_at(&self) -> Option<Instant> {
        if !self.queue.is_empty() && self.check.is_none() {
            Some(self.settle)
        } else if !self.misses.is_empty() && self.running.len() < 2 {
            Some(self.settle.max(self.network))
        } else {
            None
        }
    }
    pub fn subscriptions(&self, streams: &mut Vec<iced::Subscription<crate::app::Msg>>) {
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
        self.images.insert(k, h.image);
        self.valid.insert(k, h.until);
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
            if keys.contains(k) {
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
            self.accept(k, Entry { image, until });
        }
    }
    pub fn set(&mut self, view: View) {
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
        self.retain_visible(&keys);
        self.failed.retain(|k| keys.contains(k));
        self.requested = wanted.len();
        if self.failed.is_empty() {
            self.message = None;
        }
        if !self.ready() {
            self.message = Some(Error::Cache);
            self.discard_pending();
            return;
        }
        if self.blocked.is_some_and(|until| until > t) {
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
                    match v {
                        Ok(Some(h)) => {
                            self.hits += 1;
                            self.accept(k, h)
                        }
                        Ok(None) => self.misses.push_back(k),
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
    fn read_batch(&mut self, t: Instant, dir: PathBuf) {
        self.budget
            .retain(|old| t.saturating_duration_since(*old) < Duration::from_secs(3600));
        let n = BATCH
            .min(self.queue.len())
            .min(400usize.saturating_sub(self.budget.len()));
        if n == 0 {
            self.message = Some(Error::RateLimited);
            self.queue.clear();
            return;
        }
        let part: Vec<_> = self.queue.drain(..n).collect();
        match Job::start(move |stop| {
            let mut found = Vec::with_capacity(part.len());
            for k in part {
                if stop.load(Ordering::Acquire) {
                    return Err(Error::Cancelled);
                }
                found.push((k, cache_entry(&dir, k)));
            }
            Ok(found)
        }) {
            Ok(job) => {
                self.check = Some(job);
                self.budget.extend(std::iter::repeat_n(t, n));
            }
            Err(e) => {
                self.message = Some(e);
                self.discard_pending();
            }
        }
    }
    pub fn tick(&mut self) {
        let t = Instant::now();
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
                        self.used += 1;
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
        if t < self.settle {
            return;
        }
        // A bounded local check and a rate-limited miss can progress on the
        // same tick. Neither waits on the foreground search or route worker.
        if self.check.is_none() && !self.queue.is_empty() {
            self.read_batch(t, dir.clone());
        }
        if self.running.len() >= 2 || t < self.network {
            return;
        }
        let Some(tile) = self.misses.pop_front() else {
            return;
        };
        let Some(dir) = self.dir.clone() else { return };
        let allowed = self.used + self.running.len() < 1024;
        match Job::start(move |stop| obtain(&dir, tile, allowed, stop)) {
            Ok(job) => {
                self.running.push((tile, job));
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
    pub fn lookup(&mut self, t: Instant, photon: bool) -> Result<(), &'static str> {
        if photon {
            self.occasional
                .retain(|s| t.saturating_duration_since(*s) < Duration::from_secs(3600));
            if self.occasional.len() >= 24 {
                return Err("Photon demo limit for this app. Try again in an hour.");
            }
            if self
                .occasional
                .back()
                .is_some_and(|prev| t.saturating_duration_since(*prev) < Duration::from_secs(5))
            {
                return Err("Wait five seconds between place lookups.");
            }
        }
        if !self.take(t) {
            return Err("Please wait before the next lookup.");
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
mod tile_checks {
    use super::*;
    use iced::Size;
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
            let mut v = View::new(Size::new(width, 592.));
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
        let v = View::new(Size::new(554., 592.));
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
        let mut v = View::new(Size::new(1024., 768.));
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
        let mut v = View::new(Size::new(550., 670.));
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
    fn local_quota_and_rate_error_cannot_bypass_backoff() {
        let tmp = tempfile::tempdir().unwrap();
        let mut t = Tiles::new(Some(tmp.path().join("cache")));
        let v = View::new(Size::new(520., 620.));
        let now = Instant::now();
        t.budget.extend(std::iter::repeat_n(now, 400));
        t.set(v);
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
        let v = View::new(Size::new(900., 720.));
        t.set(v);
        let keys = v.needed();
        t.misses.push_back(t.queue.pop_front().unwrap());
        t.network = t.settle + Duration::from_millis(360);
        // Every worker represented here is a local stand-in. No transfer is started.
        assert_eq!(t.wake_at(), Some(t.settle));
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
}
