//! Two explicit place/information services. Input only ever influences a coded parameter.
use crate::geo::{Coord, RouteFrame, metres};
use jiff::{Timestamp, tz::TimeZone};
use serde_json::Value as V;
use std::collections::HashSet;
pub const GEOCODER: &str = "https://photon.komoot.io";
pub const TRANSIT: &str = "https://api.tfl.gov.uk";
pub const MAX_BODY: usize = 2_000_000;
pub fn now() -> i64 {
    Timestamp::now().as_second()
}
pub fn local(at: i64) -> String {
    Timestamp::from_second(at)
        .map(|t| {
            t.to_zoned(TimeZone::get("Europe/London").unwrap_or(TimeZone::UTC))
                .strftime("%H:%M")
                .to_string()
        })
        .unwrap_or_else(|_| "—".into())
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Search,
    Shops,
    Food,
    Services,
    Transit,
    Leisure,
    Stops,
    Bikes,
    Lines,
    Arrivals,
    Journey,
}
impl Kind {
    pub fn label(self) -> String {
        use Kind::*;
        crate::i18n::tr(match self {
            Search => "Search",
            Shops => "Shops",
            Food => "Food & drink",
            Services => "Essentials",
            Transit => "Public transport",
            Leisure => "Culture",
            Stops => "Bus & Tube stops",
            Bikes => "Cycle hire",
            Lines => "Tube status",
            Arrivals => "Arrivals",
            Journey => "Journeys",
        })
    }
    pub fn icon(self) -> &'static str {
        use Kind::*;
        match self {
            Search => "search",
            Shops => "shopping-bag",
            Food => "coffee",
            Services => "hospital",
            Transit => "train-front",
            Leisure => "landmark",
            Stops => "bus",
            Bikes => "bike",
            Lines => "train-front",
            Arrivals => "clock",
            Journey => "route",
        }
    }
    pub fn tfl(self) -> bool {
        matches!(
            self,
            Self::Stops | Self::Bikes | Self::Lines | Self::Arrivals | Self::Journey
        )
    }
    pub fn ttl(self) -> i64 {
        match self {
            Self::Arrivals => 30,
            Self::Bikes | Self::Journey | Self::Lines => 90,
            Self::Stops => 1800,
            _ => 3600,
        }
    }
}
pub fn text_ok(s: &str, max: usize) -> bool {
    !s.trim().is_empty()
        && s.chars().count() <= max
        && !s
            .chars()
            .any(|c| c.is_control() || matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'))
}
pub fn stop_ok(s: &str) -> bool {
    (4..=24).contains(&s.len()) && s.bytes().all(|c| c.is_ascii_alphanumeric())
}
pub fn encode(s: &str) -> String {
    use std::fmt::Write;
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
            out.push(b as char)
        } else {
            let _ = write!(out, "%{b:02X}");
        }
    }
    out
}
#[derive(Debug, Clone, PartialEq)]
pub struct Query {
    pub kind: Kind,
    pub center: Coord,
    pub input: String,
    pub from: Option<Coord>,
}
impl Query {
    pub fn at(kind: Kind, center: Coord) -> Self {
        Self {
            kind,
            center,
            input: String::new(),
            from: None,
        }
    }
    pub fn url(&self) -> Option<String> {
        use Kind::*;
        let q = self.input.trim();
        let p = self.center;
        Coord::checked(p.lat, p.lon)?;
        if self.kind.tfl() && !p.london() {
            return None;
        }
        let c = format!("lat={:.3}&lon={:.3}", p.lat, p.lon);
        let u = match self.kind {
            Search => {
                if !text_ok(&self.input, 96) || q.chars().count() < 2 {
                    return None;
                }
                format!("{GEOCODER}/api/?q={}&lang=en&limit=5", encode(q))
            }
            Stops => format!(
                "{TRANSIT}/StopPoint?stopTypes=NaptanMetroStation,NaptanPublicBusCoachTram&{c}&radius=500&returnLines=true"
            ),
            Bikes => format!("{TRANSIT}/BikePoint?{c}&radius=600"),
            Lines => format!("{TRANSIT}/Line/Mode/tube/Status"),
            Arrivals => {
                if !stop_ok(q) {
                    return None;
                }
                format!("{TRANSIT}/StopPoint/{q}/Arrivals")
            }
            Journey => {
                let a = self.from?;
                if !a.london() || !(40.0..=60_000.).contains(&a.distance(p)) {
                    return None;
                }
                format!(
                    "{TRANSIT}/Journey/JourneyResults/{:.4},{:.4}/to/{:.4},{:.4}?mode=tube,bus,walking&applyHtmlMarkup=false&nationalSearch=false",
                    a.lat, a.lon, p.lat, p.lon
                )
            }
            k => {
                let tags = match k {
                    Shops => "shop",
                    Food => {
                        "amenity:cafe&osm_tag=amenity:restaurant&osm_tag=amenity:pub&osm_tag=amenity:fast_food"
                    }
                    Services => {
                        "amenity:pharmacy&osm_tag=amenity:hospital&osm_tag=amenity:toilets&osm_tag=amenity:atm&osm_tag=amenity:drinking_water"
                    }
                    Leisure => {
                        "tourism:museum&osm_tag=tourism:gallery&osm_tag=tourism:attraction&osm_tag=amenity:theatre"
                    }
                    Transit => {
                        "highway:bus_stop&osm_tag=railway:station&osm_tag=railway:tram_stop&osm_tag=public_transport:platform"
                    }
                    _ => return None,
                };
                format!("{GEOCODER}/reverse?{c}&radius=0.6&lang=en&limit=24&osm_tag={tags}")
            }
        };
        Some(u)
    }
}
#[derive(Debug, Clone)]
pub struct Leg {
    pub text: String,
    pub walking: bool,
    pub line: Vec<Coord>,
}
#[derive(Debug, Clone, Default)]
pub struct Item {
    pub name: String,
    pub brief: String,
    pub detail: String,
    pub pos: Option<Coord>,
    pub locality: bool,
    /// The usual zoom for this kind of place, when its bounds are unknown.
    pub zoom: u8,
    /// How far the place reaches, when the search says so.
    pub bounds: Option<RouteFrame>,
    pub stop: Option<String>,
    pub legs: Vec<Leg>,
    pub expiry: Option<i64>,
}
impl Item {
    pub fn pin(c: Coord) -> Self {
        Self {
            name: crate::i18n::tr("Dropped pin"),
            brief: c.name(),
            pos: Some(c),
            ..Self::default()
        }
    }
    pub fn points(&self) -> impl Iterator<Item = Coord> {
        self.legs.iter().flat_map(|l| l.line.iter().copied())
    }
}
#[derive(Debug, Clone)]
pub struct List {
    pub query: Query,
    pub items: Vec<Item>,
    pub at: i64,
}
impl List {
    pub fn expired(&self, t: i64) -> bool {
        t < self.at || t.saturating_sub(self.at) >= self.query.kind.ttl()
    }
}
fn val(v: &V, k: &str, n: usize) -> Option<String> {
    let s = v.get(k)?.as_str()?;
    let t = s.split_whitespace().collect::<Vec<_>>().join(" ");
    text_ok(&t, n).then_some(t)
}
fn utc(v: &V, k: &str) -> Option<i64> {
    v[k].as_str()?
        .parse::<Timestamp>()
        .ok()
        .map(|t| t.as_second())
}
fn join(parts: impl IntoIterator<Item = Option<String>>, sep: &str) -> String {
    let mut seen = HashSet::new();
    parts
        .into_iter()
        .flatten()
        .filter(|x| !x.is_empty() && seen.insert(x.clone()))
        .collect::<Vec<_>>()
        .join(sep)
}
fn xy(v: &V) -> Option<Coord> {
    Coord::checked(v.get(1)?.as_f64()?, v.get(0)?.as_f64()?)
}
/// The usual zoom for a city.
pub const CITY_ZOOM: u8 = 12;

/// The usual zoom for a place whose size is unknown.
fn kind_zoom(kind: &str) -> u8 {
    match kind {
        "country" => 5,
        "state" => 7,
        "county" => 9,
        "city" => CITY_ZOOM,
        "district" => 14,
        "street" => 16,
        "house" => 17,
        _ => 15,
    }
}
/// Photon gives bounds as west, north, east, south. A country with land on
/// both sides of the dateline reports nearly the whole world, which says
/// nothing about where to look.
fn bounds(v: &V) -> Option<RouteFrame> {
    let side = |i: usize| v.get(i)?.as_f64();
    let (west, north, east, south) = (side(0)?, side(1)?, side(2)?, side(3)?);
    ((0. ..180.).contains(&(east - west)) && north >= south).then_some(())?;
    RouteFrame::new([Coord::checked(north, west)?, Coord::checked(south, east)?])
}
fn caption(s: &str) -> String {
    let mut it = s.chars();
    it.next()
        .map(|c| c.to_uppercase().to_string() + it.as_str())
        .unwrap_or_default()
        .replace('_', " ")
}
fn osm(v: &V, q: &Query) -> Option<Item> {
    let p = &v["properties"];
    if v["geometry"]["type"] != "Point" {
        return None;
    }
    let c = xy(&v["geometry"]["coordinates"])?;
    let raw = val(p, "osm_value", 60);
    let cat = raw
        .as_deref()
        .filter(|value| !value.eq_ignore_ascii_case("yes"))
        .map_or_else(|| crate::i18n::tr("Place"), caption);
    let locality = q.kind == Kind::Search
        && raw
            .as_deref()
            .is_some_and(|value| matches!(value, "city" | "town"));
    let name = val(p, "name", 130)
        .or_else(|| val(p, "street", 100))
        .unwrap_or_else(|| cat.clone());
    let address = join([val(p, "housenumber", 25), val(p, "street", 100)], " ");
    let area = join(
        [
            val(p, "city", 80),
            val(p, "state", 80),
            val(p, "country", 80),
        ],
        ", ",
    );
    let detail = join(
        [
            Some(address),
            val(p, "district", 80),
            val(p, "postcode", 20),
            Some(area.clone()),
        ],
        ", ",
    );
    let d = q.center.distance(c);
    let brief = if q.kind == Kind::Search {
        join([Some(cat), Some(area)], " · ")
    } else {
        if d > 750. {
            return None;
        }
        format!("{} · {}", cat, metres(d))
    };
    Some(Item {
        name,
        brief,
        detail,
        pos: Some(c),
        locality,
        zoom: p["type"].as_str().map_or(15, kind_zoom),
        bounds: bounds(&p["extent"]),
        ..Item::default()
    })
}
fn stop(v: &V, q: &Query) -> Option<Item> {
    let c = Coord::checked(v["lat"].as_f64()?, v["lon"].as_f64()?)?;
    let distance = q.center.distance(c);
    if !c.london() || distance > 780. {
        return None;
    }
    let name = val(v, "commonName", 150)?;
    if q.kind == Kind::Bikes {
        let props = v["additionalProperties"].as_array()?;
        let prop = |key: &str| props.iter().find(|p| p["key"] == key);
        let unavailable = prop("Locked").is_some_and(|p| p["value"] == "true")
            || prop("Installed").is_some_and(|p| p["value"] == "false");
        let reported = prop("NbBikes")
            .and_then(|p| utc(p, "modified"))
            .map(|t| crate::i18n::with("maps-bikes-reported", &[("time", local(t).into())]))
            .unwrap_or_default();
        let count_value = |key: &str| {
            prop(key)
                .and_then(|p| p["value"].as_str()?.parse::<u16>().ok())
                .map(|value| value.to_string())
        };
        let count = |value: Option<String>| value.unwrap_or_else(|| "—".into());
        let bikes = count_value("NbBikes");
        let spaces = count_value("NbEmptyDocks");
        let electric = count_value("NbEBikes");
        return Some(Item {
            name,
            brief: if unavailable {
                crate::i18n::tr("Station unavailable")
            } else {
                crate::i18n::with(
                    "maps-bikes-available",
                    &[
                        ("bikes", count(bikes).into()),
                        ("spaces", count(spaces).into()),
                    ],
                )
            },
            detail: format!(
                "{} · {}{}",
                metres(distance),
                crate::i18n::with("maps-ebikes-count", &[("count", count(electric).into())],),
                reported
            ),
            pos: Some(c),
            ..Item::default()
        });
    }
    let code = val(v, "naptanId", 24)?;
    if !stop_ok(&code) {
        return None;
    }
    let kind = if v["stopType"] == "NaptanMetroStation" {
        crate::i18n::tr("Tube")
    } else {
        crate::i18n::tr("Bus")
    };
    let lines = join(
        v["lines"]
            .as_array()?
            .iter()
            .take(22)
            .map(|v| val(v, "name", 40)),
        " · ",
    );
    let which = val(v, "indicator", 30)
        .filter(|x| x != "->")
        .unwrap_or_default();
    Some(Item {
        name,
        brief: join([Some(kind), Some(which), Some(metres(distance))], " · "),
        detail: lines,
        pos: Some(c),
        stop: Some(code),
        ..Item::default()
    })
}
fn arrival(v: &V, q: &Query, at: i64) -> Option<Item> {
    if !v["naptanId"].as_str()?.eq_ignore_ascii_case(&q.input) {
        return None;
    }
    let t = utc(v, "expectedArrival")?;
    if t < at || t > at.saturating_add(4 * 3600) {
        return None;
    }
    let s = val(v, "towards", 120)
        .or_else(|| val(v, "destinationName", 120))
        .unwrap_or_else(|| crate::i18n::tr("Destination unknown"));
    let l = val(v, "lineName", 50)?;
    Some(Item {
        name: format!("{}   {l}", local(t)),
        brief: s,
        detail: join(
            [val(v, "stationName", 150), val(v, "platformName", 100)],
            " · ",
        ),
        expiry: Some(t),
        ..Item::default()
    })
}
fn status(v: &V) -> Option<Item> {
    let lines = v["lineStatuses"].as_array()?;
    Some(Item {
        name: val(v, "name", 60)?,
        brief: join(
            lines
                .iter()
                .take(3)
                .map(|x| val(x, "statusSeverityDescription", 80)),
            " · ",
        ),
        detail: join(lines.iter().take(2).map(|x| val(x, "reason", 760)), "\n"),
        ..Item::default()
    })
}
fn timeofday(v: &V, k: &str) -> Option<String> {
    let s = v[k].as_str()?;
    let t = s.parse::<jiff::civil::DateTime>().ok()?;
    Some(t.strftime("%H:%M").to_string())
}
fn trip(v: &V, q: &Query) -> Option<Item> {
    let legs = v["legs"].as_array()?;
    if legs.is_empty() || legs.len() > 18 {
        return None;
    }
    let mut route = vec![];
    let mut total = 0;
    for leg in legs {
        let text = val(&leg["instruction"], "summary", 200)?;
        let walking = leg["mode"]["id"] == "walking";
        let mut line = vec![];
        if let Some(s) = leg["path"]["lineString"].as_str() {
            let pts: Vec<[f64; 2]> = serde_json::from_str(s).ok()?;
            total += pts.len();
            if total > 6000 {
                return None;
            }
            for [a, b] in pts {
                let c = Coord::checked(a, b)?;
                if !(50.8..=52.2).contains(&a) || !(-1.1..=0.85).contains(&b) {
                    return None;
                }
                line.push(c)
            }
        }
        route.push(Leg {
            text,
            walking,
            line,
        })
    }
    let length = v["duration"].as_u64()?;
    if length > 1440 {
        return None;
    }
    let names = route
        .iter()
        .filter(|l| !l.walking)
        .map(|l| l.text.as_str())
        .collect::<Vec<_>>();
    let title = format!(
        "{}  ·  {} → {}",
        crate::i18n::count_with("maps-trip-minutes", length),
        timeofday(v, "startDateTime")?,
        timeofday(v, "arrivalDateTime")?
    );
    let brief = if names.is_empty() {
        crate::i18n::tr("Walk")
    } else {
        names.join(" · ")
    };
    Some(Item {
        name: title,
        brief,
        detail: crate::i18n::tr("London local time · planned, not turn-by-turn"),
        pos: Some(q.center),
        legs: route,
        ..Item::default()
    })
}
pub fn parse(query: Query, bytes: &[u8], at: i64) -> Option<List> {
    use Kind::*;
    if bytes.len() > MAX_BODY || query.url().is_none() {
        return None;
    }
    let root: V = serde_json::from_slice(bytes).ok()?;
    let k = query.kind;
    let arr = match k {
        Stops => &root["stopPoints"],
        Bikes => &root["places"],
        Journey => &root["journeys"],
        Arrivals | Lines => &root,
        _ => {
            if root["type"] != "FeatureCollection" {
                return None;
            }
            &root["features"]
        }
    }
    .as_array()?;
    if arr.len() > 500 {
        return None;
    }
    let mut ids = HashSet::new();
    let mut items = Vec::new();
    for v in arr {
        let item = match k {
            Stops | Bikes => stop(v, &query),
            Journey => trip(v, &query),
            Lines => status(v),
            Arrivals => arrival(v, &query, at),
            _ => osm(v, &query),
        };
        if let Some(i) = item {
            if !ids.insert((i.name.clone(), i.brief.clone(), i.pos.map(Coord::name))) {
                continue;
            }
            items.push(i);
        }
    }
    if !arr.is_empty() && items.is_empty() && !matches!(k, Arrivals) {
        return None;
    }
    if matches!(k, Arrivals) {
        items.sort_by_key(|i| i.expiry)
    } else if !matches!(k, Search | Lines | Journey) {
        items.sort_by(|a, b| {
            let d = |i: &Item| {
                i.pos
                    .map(|x| query.center.distance(x))
                    .unwrap_or(f64::INFINITY)
            };
            d(a).total_cmp(&d(b))
        })
    }
    items.truncate(if k == Search {
        5
    } else if k == Journey {
        6
    } else {
        64
    });
    Some(List { query, items, at })
}
