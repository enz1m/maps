use crate::{
    data::{Item, Kind, List, Query, now},
    geo::{Coord, RouteFrame, View},
    net::{self, Job, Rate, Tiles},
};
use enzui_core::theme_file::integration::{ThemeEvent, ThemeIntegration};
use enzui_widgets::{single_instance::SingleInstance, title_bar_gesture::WindowCommand};
use iced::{
    Point, Size, Subscription, Task,
    keyboard::{Key, key::Named},
    window,
};
use std::{collections::VecDeque, path::PathBuf, time::Instant};
pub const SIZE: Size = Size::new(554., 592.);
pub const MIN: Size = Size::new(350., 416.);
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Panel {
    Map,
    Find,
    Layers,
    Results,
    Detail,
    About,
    Shortcuts,
    Route,
}
#[derive(Clone, Debug)]
pub enum Msg {
    AppAbout(enzui_widgets::about_dialog::AboutAction),
    CacheReady(crate::prefs::Journal, Option<net::Disk>),
    Save(u64),
    Saved(u64, bool),
    Tick,
    Age,
    Resize(Size),
    Sheet(Size),
    Focused(bool),
    Window(WindowCommand),
    Close,
    Activate,
    Decide(u64, bool),
    Theme(Box<ThemeEvent>),
    Menu,
    Dismiss,
    Activity,
    Idle,
    Fullscreen,
    Tiles(bool),
    Find,
    Query(String),
    Submit,
    Layer(Kind),
    Layers,
    Results,
    Choose(usize),
    Back,
    Hide,
    About,
    Shortcuts,
    Source(bool),
    Pause,
    Retry,
    Reload,
    Cancel,
    Pin,
    Tap(Point),
    Pan(f32, f32),
    Zoom(i8, Option<Point>),
    Recenter,
    Arrivals,
    SetStart,
    End,
    Plan,
    ClearStart,
    Key(Key, bool),
    #[cfg(feature = "center")]
    Center(enzui_agent::center::ConnectorEvent),
}
pub struct Maps {
    pub themes: ThemeIntegration,
    pub view: View,
    pub tiles: Tiles,
    pub about_open: bool,
    pub menu: bool,
    pub chrome: bool,
    pub fullscreen: bool,
    pub focused: bool,
    pub reduced: bool,
    pub panel: Panel,
    pub query: String,
    pub notice: Option<String>,
    pub online: bool,
    /// Whether the question about the detailed map was answered.
    pub asked: bool,
    pub disabled: bool,
    pub opened: bool,
    pub restoring: bool,
    pub journal: crate::prefs::Journal,
    pub(crate) pending: Option<crate::handoff::Offer>,
    serial: u64,
    pub list: Option<List>,
    pub selected: Option<Item>,
    route_frame: Option<RouteFrame>,
    /// Width and covered map height of the details sheet, as last laid out.
    sheet_cover: Option<(f32, f32)>,
    pub anchor: Option<Coord>,
    pub start: Option<Coord>,
    pub request: Option<Query>,
    pub at: i64,
    pub job: Option<Job<List>>,
    memo: VecDeque<(String, List)>,
    pub(crate) desktop: SingleInstance,
    rate: Rate,
    #[cfg(feature = "center")]
    pub(crate) center: Option<enzui_agent::center::CenterHost<crate::center::CenterCall>>,
    #[cfg(test)]
    pub live: bool,
}
fn focus(id: &'static str) -> Task<Msg> {
    iced::advanced::widget::operate(enzui_core::focus::focus_and_reveal_id(
        iced::advanced::widget::Id::new(id),
    ))
}
impl Maps {
    pub fn new(
        desktop: SingleInstance,
        dark: Option<bool>,
        reduced: bool,
        disabled: bool,
    ) -> (Self, Task<Msg>) {
        let (mut app, boot) = Self::init(desktop, dark, reduced, disabled, None);
        app.restoring = true;
        let prepare = Task::perform(
            async {
                tokio::task::spawn_blocking(|| {
                    let prefs = crate::prefs::Journal::load();
                    let cache = dirs::cache_dir()
                        .and_then(|d| net::Disk::open(&d.join("enzim-maps/osm")).ok());
                    (prefs, cache)
                })
                .await
                .unwrap_or_else(|_| (crate::prefs::Journal::missing(), None))
            },
            |(prefs, cache)| Msg::CacheReady(prefs, cache),
        );
        #[cfg(feature = "center")]
        if !cfg!(test) {
            app.start_center();
        }
        (app, Task::batch([boot, prepare]))
    }
    pub fn init(
        desktop: SingleInstance,
        dark: Option<bool>,
        reduced: bool,
        disabled: bool,
        dir: Option<PathBuf>,
    ) -> (Self, Task<Msg>) {
        let (mut themes, task) = ThemeIntegration::boot();
        if let Some(d) = dark {
            themes.set_mode_override(Some(if d {
                enzui_theme::EnzThemeMode::Dark
            } else {
                enzui_theme::EnzThemeMode::Light
            }));
        }
        (
            Self {
                themes,
                view: View::new(SIZE),
                tiles: Tiles::new(dir),
                about_open: false,
                menu: false,
                chrome: true,
                fullscreen: false,
                focused: true,
                reduced,
                panel: Panel::Map,
                journal: crate::prefs::Journal::missing(),
                restoring: false,
                query: String::new(),
                notice: None,
                online: true,
                asked: false,
                disabled,
                opened: false,
                pending: None,
                serial: 0,
                list: None,
                selected: None,
                route_frame: None,
                sheet_cover: None,
                anchor: None,
                start: None,
                request: None,
                at: now(),
                job: None,
                memo: VecDeque::new(),
                desktop,
                rate: Rate::default(),
                #[cfg(feature = "center")]
                center: None,
                #[cfg(test)]
                live: false,
            },
            task.map(|e| Msg::Theme(Box::new(e))),
        )
    }
    pub fn theme(&self) -> iced::Theme {
        self.themes.iced_theme()
    }
    pub fn shown(&self) -> bool {
        self.pending.is_some()
            || self.menu
            || self.chrome
            || self.panel != Panel::Map
            || self.reduced
            || self.themes.theme().motion.reduced_motion
    }
    pub fn z(&self) -> u8 {
        self.view.z
    }
    pub fn tfl(&self) -> bool {
        self.list.as_ref().is_some_and(|l| l.query.kind.tfl())
    }
    pub fn next_age(&self) -> Option<i64> {
        let l = self.list.as_ref()?;
        if !(matches!(self.panel, Panel::Map | Panel::Results)
            || (self.panel == Panel::Detail && self.tfl()))
        {
            return None;
        }
        let list = (!l.expired(self.at)).then(|| l.at.saturating_add(l.query.kind.ttl()));
        let arrival = if self.panel == Panel::Results {
            l.items
                .iter()
                .filter_map(|i| i.expiry)
                .filter(|t| *t > self.at)
                .min()
        } else {
            None
        };
        list.into_iter().chain(arrival).min()
    }
    pub fn subscription(&self) -> Subscription<Msg> {
        let mut streams = vec![
            self.themes.subscription().map(|e| Msg::Theme(Box::new(e))),
            self.desktop.subscription(|_| Msg::Activate),
            iced::event::listen_with(events),
            self.journal.subscription(),
        ];
        if let Some(job) = &self.job {
            streams.push(job.wake());
        }
        if self.pending.is_none() {
            self.tiles.subscriptions(&mut streams);
        }
        if let Some(t) = self.next_age() {
            streams.push(crate::deadline::labels(t));
        }
        #[cfg(feature = "center")]
        streams.push(self.center_subscription());
        Subscription::batch(streams)
    }
    fn live(&self) -> bool {
        #[cfg(test)]
        {
            self.live
        }
        #[cfg(not(test))]
        {
            true
        }
    }
    pub(crate) fn review(&mut self, p: Option<Coord>) -> Task<Msg> {
        let Some(point) = p else { return Task::none() };
        // Never interrupt a lookup or replace an offer under the pointer.
        if self.request.is_some() || self.job.is_some() || self.pending.is_some() {
            return Task::none();
        }
        self.serial = self.serial.wrapping_add(1);
        self.pending = Some(crate::handoff::Offer {
            id: self.serial,
            point,
        });
        self.menu = false;
        focus("decline")
    }
    fn decide(&mut self, id: u64, allow: bool) {
        let Some(offer) = self.pending.filter(|o| o.id == id) else {
            return;
        };
        self.pending = None;
        if !allow {
            // Re-arm the prior view only, e.g. after a focus or size change.
            self.sync();
            return;
        }
        self.open(Panel::Map);
        self.clear();
        self.start = None;
        self.selected = Some(Item::pin(offer.point));
        self.opened |= self.online && !self.disabled;
        self.place(offer.point, 16)
    }
    fn sync(&mut self) {
        if self.restoring {
            return;
        }
        self.view.settle();
        self.journal.record(crate::prefs::State::current(
            self.view,
            self.online,
            self.opened,
            self.asked,
        ));
        if self.pending.is_some() && self.focused {
            return;
        }
        let enabled = self.opened && self.focused && !self.disabled && self.live();
        self.tiles.set_enabled(enabled);
        if enabled && (self.online || self.tiles.ready()) {
            self.tiles.plan(self.view, self.online)
        }
    }
    fn stop(&mut self) {
        self.job = None;
        self.request = None;
        self.notice = None
    }
    fn open(&mut self, panel: Panel) {
        self.stop();
        self.panel = panel;
        self.chrome = true;
        if panel == Panel::Find {
            self.query.clear()
        }
    }
    /// The details sheet's width and the map height it hides. Before the
    /// sheet has been laid out, assume a journey sheet's typical size.
    fn covered(&self) -> Option<(f32, f32)> {
        if self.panel != Panel::Detail {
            return None;
        }
        Some(self.sheet_cover.unwrap_or((
            344_f32.min(self.view.size.width - 24.),
            self.view.size.height * 0.45,
        )))
    }
    fn clear(&mut self) {
        self.list = None;
        self.route_frame = None;
        self.selected = None
    }
    /// How close to look at a found place: all of it in view, and no further
    /// out than now when it already is.
    fn zoom_for(&self, place: &Item) -> u8 {
        const CLOSEST: u8 = 17;
        // Without the street map there is nothing to see any closer.
        let limit = |zoom: u8| {
            if self.opened && !self.disabled {
                zoom
            } else {
                zoom.min(crate::overview::MAX_ZOOM)
            }
        };
        let whole = match (place.bounds, place.pos) {
            (Some(bounds), Some(middle)) => Some(bounds.level(&self.view, middle)),
            // Cities and larger places have a usual size.
            _ => (place.zoom <= crate::data::CITY_ZOOM).then_some(place.zoom),
        };
        match whole {
            Some(whole) if whole < self.view.z || place.bounds.is_none() => limit(whole),
            Some(whole) => limit(whole.min(CLOSEST)).max(self.view.z),
            None => limit(place.zoom).max(self.view.z),
        }
    }
    fn place(&mut self, c: Coord, z: u8) {
        self.view.center = c;
        self.view.z = z;
        self.anchor = Some(c);
        self.sync()
    }
    fn fetch(&mut self, q: Query) {
        if self.request.as_ref() == Some(&q) {
            return;
        }
        self.stop();
        if !self.online {
            self.notice = Some(crate::i18n::tr("Requests paused. Resume from the menu."));
            return;
        }
        let Some(url) = q.url() else {
            self.notice = Some(match q.kind {
                Kind::Search => crate::i18n::tr("Enter a public place using 2–96 characters."),
                Kind::Journey => crate::i18n::tr("Choose two London points 40 m to 60 km apart."),
                _ => crate::i18n::tr("Choose a place within London."),
            });
            return;
        };
        self.memo.retain(|(_, l)| !l.expired(self.at));
        if let Some((_, l)) = self.memo.iter().find(|(s, _)| s == &url) {
            let saved = l.clone();
            self.apply(saved);
            return;
        }
        if let Err(reason) = self.rate.lookup(Instant::now(), !q.kind.tfl()) {
            self.notice = Some(reason);
            return;
        }
        self.request = Some(q.clone());
        if !self.live() {
            return;
        }
        match Job::start(move |s| net::layer(q, s)) {
            Ok(j) => self.job = Some(j),
            Err(e) => {
                self.request = None;
                self.notice = Some(e.message())
            }
        }
    }
    fn apply(&mut self, l: List) {
        let search = l.query.kind == Kind::Search;
        self.route_frame = None;
        self.selected = None;
        self.list = Some(l);
        self.panel = if search { Panel::Find } else { Panel::Results };
        self.notice = None;
    }
    pub fn finish(&mut self, r: Result<List, net::Error>) {
        if let Ok(l) = &r
            && self.request.as_ref() != Some(&l.query)
        {
            return;
        }
        let Some(q) = self.request.take() else { return };
        self.job = None;
        match r {
            Ok(l) => {
                if let Some(url) = q.url() {
                    self.memo.push_front((url, l.clone()));
                    self.memo.truncate(18)
                }
                self.apply(l)
            }
            Err(e) => {
                if e == net::Error::RateLimited {
                    self.rate.backoff()
                }
                self.notice = Some(e.message())
            }
        }
    }
    pub fn update(&mut self, m: Msg) -> Task<Msg> {
        self.dispatch(m, now())
    }
    pub fn dispatch(&mut self, m: Msg, at: i64) -> Task<Msg> {
        #[cfg(feature = "center")]
        if let Msg::Center(event) = m {
            return self.center_event(event);
        }
        if self.restoring
            && !matches!(
                m,
                Msg::CacheReady(..)
                    | Msg::Resize(_)
                    | Msg::Theme(_)
                    | Msg::Close
                    | Msg::Window(_)
                    | Msg::Focused(_)
                    | Msg::Activate
            )
        {
            return Task::none();
        }
        if let Msg::Decide(id, allow) = &m {
            self.decide(*id, *allow);
            return Task::none();
        }
        if let Some(offer) = self.pending {
            match &m {
                Msg::Key(Key::Named(Named::Escape), _) | Msg::Back => {
                    self.decide(offer.id, false);
                    return Task::none();
                }
                Msg::Key(Key::Character(k), true) if k.eq_ignore_ascii_case("q") => {
                    return self.dispatch(Msg::Close, at);
                }
                Msg::Resize(_)
                | Msg::Sheet(_)
                | Msg::Focused(_)
                | Msg::Theme(_)
                | Msg::Close
                | Msg::Window(_)
                | Msg::Activate
                | Msg::CacheReady(..)
                | Msg::Save(_)
                | Msg::Saved(..)
                | Msg::Age => {}
                _ => return Task::none(),
            }
        }
        self.at = at;
        let mut task = Task::none();
        if !matches!(
            m,
            Msg::CacheReady(..)
                | Msg::Save(_)
                | Msg::Saved(..)
                | Msg::Tick
                | Msg::Age
                | Msg::Resize(_)
                | Msg::Sheet(_)
                | Msg::Focused(_)
                | Msg::Theme(_)
                | Msg::Activity
                | Msg::Idle
                | Msg::Menu
                | Msg::Key(..)
        ) {
            self.menu = false
        }
        match m {
            Msg::Save(seq) => return self.journal.flush(Some(seq)),
            Msg::Saved(n, ok) => self.journal.completed(n, ok),
            Msg::CacheReady(journal, path) => {
                self.restoring = false;
                self.view.center = journal.latest.center;
                self.view.z = journal.latest.zoom;
                self.opened = journal.latest.tiles;
                self.online = journal.latest.online;
                self.asked = journal.latest.asked;
                self.anchor = Some(self.view.center);
                self.journal = journal;
                self.tiles = Tiles::prepared(path);
                self.sync();
                if self.pending.is_some() {
                    task = focus("decline");
                }
            }
            Msg::Age => {}
            Msg::Tick => {
                self.tiles.tick();
                if let Some(r) = self.job.as_ref().and_then(Job::poll) {
                    self.finish(r)
                }
            }
            Msg::Resize(s) => {
                if s.width > 0. && s.height > 0. && s != self.view.size {
                    self.view.size = s;
                    if let Some(frame) = self.route_frame
                        && s.width >= MIN.width
                        && s.height >= MIN.height
                    {
                        let (current, covered) = (self.view.z, self.covered());
                        frame.fit(&mut self.view, current, covered);
                    }
                    self.sync()
                }
            }
            Msg::Sheet(s) if self.panel == Panel::Detail => {
                let sheet = (s.width, s.height);
                self.sheet_cover = Some(sheet);
                // Refit only when the route the first frame showed runs under
                // the sheet, so a close estimate never makes the map jump.
                if let Some(frame) = self.route_frame
                    && self.view.size.width >= MIN.width
                    && self.view.size.height >= MIN.height
                    && frame.under(&self.view, sheet)
                {
                    let current = self.view.z;
                    frame.fit(&mut self.view, current, Some(sheet));
                    self.sync()
                }
            }
            Msg::Focused(f) => {
                self.focused = f;
                self.sync();
                if !f {
                    self.menu = false
                }
            }
            Msg::Theme(e) => task = self.themes.update(*e).map(|e| Msg::Theme(Box::new(e))),
            Msg::Close | Msg::Window(WindowCommand::Close) => {
                self.stop();
                self.tiles.pause();
                return self.journal.flush(None);
            }
            Msg::Window(c) => {
                return window::latest()
                    .then(move |id| id.map_or_else(Task::none, |id| c.into_task(id)));
            }
            Msg::Decide(..) => {}
            Msg::Activate => {
                let (calls, raise) = self.desktop.drain(None);
                let p = calls.iter().find_map(crate::handoff::point);
                task = Task::batch([raise, self.review(p)])
            }
            Msg::AppAbout(event) => {
                self.menu = false;
                return event.update(&mut self.about_open);
            }
            Msg::Menu => self.menu = !self.menu,
            Msg::Dismiss => {}
            Msg::Activity => self.chrome = true,
            Msg::Idle => self.chrome = false,
            Msg::Fullscreen => {
                self.fullscreen = !self.fullscreen;
                self.chrome = true;
                let full = self.fullscreen;
                return window::latest().then(move |id| {
                    id.map_or_else(Task::none, |id| {
                        window::set_mode(
                            id,
                            if full {
                                window::Mode::Fullscreen
                            } else {
                                window::Mode::Windowed
                            },
                        )
                    })
                });
            }
            Msg::Tiles(on) if !self.disabled => {
                self.opened = on;
                self.asked = true;
                // A place found on the overview gets its close look now.
                if let Some(place) = &self.selected
                    && place.pos == Some(self.view.center)
                {
                    self.view.z = self.zoom_for(place).max(self.view.z);
                }
                self.sync();
            }
            Msg::Find => {
                self.open(Panel::Find);
                self.clear();
                task = focus("query")
            }
            Msg::Query(s) if self.panel == Panel::Find => {
                self.stop();
                self.clear();
                self.query = s.chars().take(110).collect()
            }
            Msg::Submit if self.panel == Panel::Find => {
                let mut q = Query::at(Kind::Search, self.view.center);
                q.input = self.query.clone();
                self.fetch(q)
            }
            Msg::Layers => self.open(Panel::Layers),
            Msg::Layer(k)
                if self.panel == Panel::Layers
                    && !matches!(k, Kind::Search | Kind::Arrivals | Kind::Journey) =>
            {
                self.fetch(Query::at(k, self.view.center))
            }
            Msg::Results if self.list.is_some() => self.open(Panel::Results),
            Msg::Choose(idx) => {
                let Some(l) = self.list.as_ref() else {
                    return task;
                };
                let k = l.query.kind;
                let Some(p) = l.items.get(idx).cloned() else {
                    return task;
                };
                if p.expiry.is_some_and(|t| t <= self.at) {
                    self.notice = Some(crate::i18n::tr(
                        "This entry has expired. Refresh the layer.",
                    ));
                    return task;
                }
                if matches!(k, Kind::Journey | Kind::Arrivals) && l.expired(self.at) {
                    self.notice = Some(crate::i18n::tr(
                        "This response is old. Request a fresh one.",
                    ));
                    return task;
                }
                if k == Kind::Search {
                    if let Some(c) = p.pos {
                        self.open(Panel::Map);
                        self.clear();
                        self.query.clear();
                        self.place(c, self.zoom_for(&p));
                        self.selected = Some(p);
                        return focus("find");
                    }
                    return task;
                }
                self.open(Panel::Detail);
                self.route_frame = None;
                if k == Kind::Journey {
                    let points = p.points().chain(self.start).chain(p.pos);
                    self.route_frame = RouteFrame::new(points);
                    if let Some(frame) = self.route_frame {
                        let covered = self.covered();
                        frame.fit(&mut self.view, 17, covered);
                        self.sync()
                    }
                } else if let Some(c) = p.pos
                    && (p.locality
                        || self.view.screen(c).distance(self.view.middle())
                            > self.view.size.width.min(self.view.size.height) * 0.30)
                {
                    self.view.center = c;
                    self.sync()
                }
                self.selected = Some(p)
            }
            Msg::Back => {
                let target = match self.panel {
                    Panel::Detail if self.list.is_some() => Panel::Results,
                    Panel::Route => Panel::Detail,
                    Panel::Results
                        if self
                            .list
                            .as_ref()
                            .is_some_and(|l| l.query.kind == Kind::Search) =>
                    {
                        Panel::Find
                    }
                    _ => Panel::Map,
                };
                self.stop();
                self.panel = target;
                if target == Panel::Map {
                    task = focus("find")
                }
            }
            Msg::Hide => {
                self.open(Panel::Map);
                task = focus("find")
            }
            Msg::Shortcuts => {
                self.open(Panel::Shortcuts);
                task = focus("hide")
            }
            Msg::About => self.open(Panel::About),
            Msg::Pause => {
                self.stop();
                self.online = !self.online;
                self.sync()
            }
            Msg::Retry
                if self.opened && self.online && self.focused && !self.disabled && self.live() =>
            {
                self.tiles.retry(self.view)
            }
            Msg::Reload if matches!(self.panel, Panel::Results | Panel::Detail) => {
                if let Some(l) = &self.list
                    && l.expired(self.at)
                    && l.query.kind.tfl()
                {
                    self.fetch(l.query.clone())
                }
            }
            Msg::Cancel => self.stop(),
            Msg::Source(osm) => {
                if self.online && self.live() {
                    let url = if osm {
                        "https://www.openstreetmap.org/copyright"
                    } else {
                        "https://tfl.gov.uk/corporate/terms-and-conditions/transport-data-service"
                    };
                    let _ = std::thread::Builder::new()
                        .name("maps-credit".into())
                        .spawn(move || {
                            let _ = std::process::Command::new("/usr/bin/xdg-open")
                                .arg(url)
                                .status();
                        });
                }
            }
            Msg::Pan(dx, dy) if self.panel == Panel::Map => {
                self.route_frame = None;
                self.view.pan(dx, dy);
                self.sync()
            }
            Msg::Zoom(d, p) if self.panel == Panel::Map => {
                self.route_frame = None;
                self.view.zoom(d, p.unwrap_or_else(|| self.view.middle()));
                self.sync()
            }
            Msg::Recenter => {
                if let Some(p) = self.anchor {
                    self.route_frame = None;
                    self.view.center = p;
                    self.sync()
                }
            }
            Msg::Tap(p) if self.panel == Panel::Map => {
                let selected_pin = self.selected.as_ref().and_then(|item| item.pos);
                if let Some(pos) = selected_pin {
                    let pin = self.view.screen(pos);
                    if Point::new(pin.x, pin.y - 16.).distance(p) <= 18. {
                        self.open(Panel::Detail);
                        return task;
                    }
                }
                // Journey alternatives share a destination. Only the selected pin is drawn.
                if let Some(l) = self.list.as_ref().filter(|l| l.query.kind != Kind::Journey) {
                    let project = self.view.projector();
                    if let Some((idx, _)) = l
                        .items
                        .iter()
                        .enumerate()
                        .filter_map(|(i, x)| x.pos.map(|c| (i, project(c).distance(p))))
                        .filter(|(_, d)| *d <= 21.)
                        .min_by(|(_, a), (_, b)| a.total_cmp(b))
                    {
                        return self.dispatch(Msg::Choose(idx), at);
                    }
                }
                self.open(Panel::Detail);
                self.clear();
                self.selected = Some(Item::pin(self.view.here(p)))
            }
            Msg::Pin if self.panel == Panel::Map => {
                self.open(Panel::Detail);
                self.clear();
                self.selected = Some(Item::pin(self.view.center))
            }
            Msg::Arrivals if self.panel == Panel::Detail => {
                if let Some(p) = self.selected.as_ref().filter(|p| p.stop.is_some()) {
                    let mut q = Query::at(Kind::Arrivals, p.pos.unwrap_or(self.view.center));
                    q.input = p.stop.clone().unwrap_or_default();
                    self.fetch(q)
                }
            }
            Msg::SetStart => {
                if let Some(c) = self
                    .selected
                    .as_ref()
                    .and_then(|p| p.pos)
                    .filter(|p| p.london())
                {
                    self.start = Some(c);
                    self.open(Panel::Map);
                    self.clear()
                }
            }
            Msg::ClearStart => {
                self.start = None;
                self.open(Panel::Map);
                self.clear()
            }
            Msg::End if self.start.is_some() => self.open(Panel::Route),
            Msg::Plan if self.panel == Panel::Route => {
                if let Some(c) = self.selected.as_ref().and_then(|p| p.pos) {
                    let mut q = Query::at(Kind::Journey, c);
                    q.from = self.start;
                    self.fetch(q)
                }
            }
            Msg::Key(..) if self.about_open => return Task::none(),
            Msg::Key(key, ctrl) => {
                self.chrome = true;
                let act = match key {
                    Key::Named(Named::Escape) if self.menu => Msg::Dismiss,
                    Key::Named(Named::Escape) if self.request.is_some() => Msg::Cancel,
                    Key::Named(Named::Escape) if self.panel != Panel::Map => Msg::Back,
                    Key::Named(Named::Escape) if self.fullscreen => Msg::Fullscreen,
                    Key::Named(Named::Escape) if self.start.is_some() => Msg::ClearStart,
                    Key::Named(Named::Escape) => {
                        self.clear();
                        return task;
                    }
                    Key::Named(Named::F11) => Msg::Fullscreen,
                    Key::Named(Named::F1) => Msg::Shortcuts,
                    Key::Named(Named::ArrowLeft) if self.panel == Panel::Map => Msg::Pan(90., 0.),
                    Key::Named(Named::ArrowRight) if self.panel == Panel::Map => Msg::Pan(-90., 0.),
                    Key::Named(Named::ArrowUp) if self.panel == Panel::Map => Msg::Pan(0., 90.),
                    Key::Named(Named::ArrowDown) if self.panel == Panel::Map => Msg::Pan(0., -90.),
                    Key::Character(k) if ctrl => match k.to_lowercase().as_str() {
                        "q" => Msg::Close,
                        "f" => Msg::Find,
                        "l" => Msg::Layers,
                        _ => return task,
                    },
                    Key::Character(k) if self.panel == Panel::Map => match k.as_str() {
                        "+" | "=" => Msg::Zoom(1, None),
                        "-" => Msg::Zoom(-1, None),
                        "p" | "P" => Msg::Pin,
                        "0" => Msg::Recenter,
                        _ => return task,
                    },
                    _ => return task,
                };
                return self.dispatch(act, at);
            }
            _ => {}
        }
        task
    }
}
fn events(event: iced::Event, status: iced::event::Status, _: iced::window::Id) -> Option<Msg> {
    match event {
        iced::Event::Window(iced::window::Event::Resized(s)) => Some(Msg::Resize(s)),
        iced::Event::Window(iced::window::Event::Focused) => Some(Msg::Focused(true)),
        iced::Event::Window(iced::window::Event::Unfocused) => Some(Msg::Focused(false)),
        iced::Event::Window(iced::window::Event::CloseRequested) => Some(Msg::Close),
        iced::Event::Keyboard(iced::keyboard::Event::KeyPressed {
            key,
            modifiers,
            repeat: false,
            ..
        }) if !modifiers.alt()
            && !modifiers.logo()
            && (status == iced::event::Status::Ignored || modifiers.control()) =>
        {
            Some(Msg::Key(key, modifiers.control()))
        }
        _ => None,
    }
}
