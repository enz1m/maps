//! One private map view, never a history. Coordinates are local plaintext.
use crate::{
    app::Msg,
    geo::{Coord, MAX_Z, MIN_Z, View},
    overview,
};
use enzui_core::atomic_state::{StateLock, open_state_file_nofollow, save_atomic_raw};
use iced::{Subscription, Task};
use std::{
    fs,
    io::{self, Read},
    os::unix::fs::{DirBuilderExt, MetadataExt},
    path::PathBuf,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

#[derive(Debug, Copy, Clone, PartialEq)]
pub struct State {
    pub center: Coord,
    pub zoom: u8,
    pub online: bool,
    pub tiles: bool,
}
impl State {
    pub fn current(view: View, online: bool, tiles: bool) -> Self {
        Self {
            center: view.center,
            zoom: view.z,
            online,
            tiles,
        }
    }
    pub fn first(locales: [Option<String>; 3]) -> Self {
        let (center, zoom) = locales
            .into_iter()
            .flatten()
            .find(|s| !s.is_empty())
            .and_then(|s| overview::region(&s))
            .unwrap_or((Coord { lat: 0., lon: 0. }, 1));
        Self {
            center,
            zoom,
            online: true,
            tiles: false,
        }
    }
    fn decode(raw: &[u8], mut fallback: Self) -> Self {
        if raw.len() > 1024 {
            return fallback;
        }
        let Ok(v) = serde_json::from_slice::<serde_json::Value>(raw) else {
            return fallback;
        };
        if v["online"] == false {
            fallback.online = false;
        }
        let read = || {
            if v["schema"] != 1 {
                return None;
            }
            let center = Coord::checked(v["lat"].as_f64()?, v["lon"].as_f64()?)?;
            let zoom = u8::try_from(v["z"].as_u64()?)
                .ok()
                .filter(|z| (MIN_Z..=MAX_Z).contains(z))?;
            Some(Self {
                center,
                zoom,
                online: v["online"].as_bool()?,
                tiles: v["tiles"].as_bool()?,
            })
        };
        read().unwrap_or(fallback)
    }
    fn bytes(self) -> Vec<u8> {
        serde_json::json!({"schema":1,"lat":self.center.lat,"lon":self.center.lon,"z":self.zoom,"online":self.online,"tiles":self.tiles}).to_string().into_bytes()
    }
}
struct Writer {
    path: PathBuf,
    _lock: StateLock,
    last: Mutex<u64>,
}
impl Writer {
    fn save(&self, seq: u64, state: State) -> io::Result<()> {
        let mut last = self
            .last
            .lock()
            .map_err(|_| io::Error::other("view lock"))?;
        if *last >= seq {
            return Ok(());
        }
        save_atomic_raw(&self.path, &state.bytes())?;
        *last = seq;
        Ok(())
    }
}
#[derive(Clone)]
pub struct Journal {
    pub latest: State,
    write: Option<Arc<Writer>>,
    seq: u64,
    due: Option<Instant>,
    pub failed: bool,
}
impl std::fmt::Debug for Journal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Map preferences")
    }
}
impl Journal {
    pub fn missing() -> Self {
        Self::from_state(State::first([None, None, None]), None)
    }
    fn from_state(latest: State, write: Option<Arc<Writer>>) -> Self {
        Self {
            latest,
            failed: write.is_none(),
            write,
            seq: 0,
            due: None,
        }
    }
    pub fn load() -> Self {
        let state =
            State::first(["LC_ALL", "LC_ADDRESS", "LANG"].map(|key| std::env::var(key).ok()));
        dirs::state_dir()
            .or_else(dirs::data_local_dir)
            .and_then(|dir| Self::open(dir.join("enzim-maps"), state).ok())
            .unwrap_or_else(|| Self::from_state(state, None))
    }
    pub(crate) fn open(dir: PathBuf, fallback: State) -> io::Result<Self> {
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&dir)?;
        let m = fs::symlink_metadata(&dir)?;
        if !m.is_dir() || m.mode() & 0o077 != 0 || m.uid() != rustix::process::geteuid().as_raw() {
            return Err(io::Error::other("private directory required"));
        }
        let path = dir.join("view.json");
        let lock = StateLock::try_acquire(&path)?.ok_or_else(|| io::Error::other("busy"))?;
        let state = match fs::symlink_metadata(&path) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => fallback,
            Err(e) => return Err(e),
            Ok(m) if m.is_file() && m.nlink() == 1 => {
                let mut b = Vec::new();
                open_state_file_nofollow(&path)?
                    .take(1025)
                    .read_to_end(&mut b)?;
                State::decode(&b, fallback)
            }
            _ => return Err(io::Error::other("unsafe state")),
        };
        Ok(Self::from_state(
            state,
            Some(Arc::new(Writer {
                path,
                _lock: lock,
                last: Mutex::new(0),
            })),
        ))
    }
    pub fn record(&mut self, s: State) {
        if self.latest == s {
            return;
        }
        self.latest = s;
        if self.write.is_none() {
            return;
        }
        self.seq += 1;
        self.due = Some(Instant::now() + Duration::from_millis(480))
    }
    pub fn subscription(&self) -> Subscription<Msg> {
        if let Some(t) = self.due {
            Subscription::run_with((t, self.seq), |&(t, seq)| {
                iced::futures::stream::once(async move {
                    tokio::time::sleep_until(t.into()).await;
                    Msg::Save(seq)
                })
            })
        } else {
            Subscription::none()
        }
    }
    pub fn flush(&mut self, due: Option<u64>) -> Task<Msg> {
        let closing = due.is_none();
        if due.is_some_and(|n| n != self.seq || self.due.is_none()) {
            return Task::none();
        }
        self.due = None;
        let Some(write) = self.write.clone().filter(|_| self.seq > 0) else {
            return if closing { iced::exit() } else { Task::none() };
        };
        let (seq, state) = (self.seq, self.latest);
        let task = Task::perform(
            async move {
                tokio::task::spawn_blocking(move || write.save(seq, state))
                    .await
                    .is_ok_and(|r| r.is_ok())
            },
            move |ok| Msg::Saved(seq, ok),
        );
        if closing {
            task.then(|_| iced::exit())
        } else {
            task
        }
    }
    pub fn completed(&mut self, n: u64, ok: bool) {
        if n == self.seq {
            self.failed = !ok
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn cold() -> State {
        State::first([None, None, None])
    }
    #[test]
    fn region_precedence_and_country_not_city() {
        for bad in [
            "",
            "C.UTF-8",
            "POSIX",
            "DE",
            "xy_XX",
            "en_US/xx",
            "en_US.",
            "en_US@@",
            "fr_FR.utf8@bad@data",
            "en-GB-nonsense",
            "../en_US",
        ] {
            assert!(overview::region(bad).is_none())
        }
        let gb = State::first([Some("en_GB.UTF-8".into()), Some("fr_FR".into()), None]);
        assert!(!gb.center.london() && gb.center.lat > 53. && gb.zoom < 8 && !gb.tiles);
        let addr = State::first([None, Some("hu_HU".into()), Some("de_DE".into())]);
        assert!((18.0..20.0).contains(&addr.center.lon));
        assert_eq!(
            State::first([Some("C".into()), None, Some("fr_FR".into())]),
            cold()
        );
        assert!(overview::region("zh-Hant-TW").is_some());
        assert_eq!(cold().zoom, 1);
    }
    #[test]
    fn reject_bad_view_without_authorizing_downloads() {
        for (lat, lon, z) in [
            (86., 10., 2),
            (-86., 0., 3),
            (0., 181., 1),
            (0., 0., 0),
            (0., 0., 20),
        ] {
            let raw=serde_json::json!({"lat":lat,"lon":lon,"z":z,"schema":1,"online":false,"tiles":true}).to_string();
            let data = State::decode(raw.as_bytes(), cold());
            assert_eq!(data.center, cold().center);
            assert!(!data.tiles && !data.online);
        }
        for input in [&b"broken"[..], &[32; 1025], br#"{"schema":2,"tiles":true}"#] {
            assert_eq!(State::decode(input, cold()), cold())
        }
    }
    #[test]
    fn save_last_only_and_restore_across_reopen() {
        let tmp = tempfile::tempdir().unwrap();
        let p = tmp.path().join("private");
        let mut journal = Journal::open(p.clone(), cold()).unwrap();
        let mut latest = cold();
        for i in 1..=100 {
            latest.center.lon = f64::from(i);
            latest.zoom = 14;
            latest.online = false;
            latest.tiles = true;
            journal.record(latest);
        }
        assert_eq!(journal.subscription().units(), 1);
        assert_eq!(journal.flush(Some(99)).units(), 0);
        assert!(!p.join("view.json").exists());
        let w = journal.write.as_ref().unwrap();
        w.save(100, latest).unwrap();
        w.save(99, cold()).unwrap();
        assert_eq!(*w.last.lock().unwrap(), 100);
        drop(journal);
        let r = Journal::open(p.clone(), State::first([None, None, Some("en_GB".into())])).unwrap();
        assert_eq!(r.latest, latest);
        assert_eq!(r.subscription().units(), 0);
        drop(r);
        let other = tmp.path().join("other");
        fs::write(&other, latest.bytes()).unwrap();
        fs::remove_file(p.join("view.json")).unwrap();
        std::os::unix::fs::symlink(&other, p.join("view.json")).unwrap();
        assert!(Journal::open(p, cold()).is_err());
    }
}
