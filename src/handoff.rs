//! A small subset of RFC 5870: one unsigned-or-negative WGS84 latitude/longitude.
//! No untrusted label, query, altitude, zoom, URI or parameter reaches the UI.
use crate::geo::Coord;
use enzui_core::activation::ApplicationIntent;

fn decimal(s: &str, width: usize) -> Option<f64> {
    let digits = s.strip_prefix('-').unwrap_or(s);
    let (whole, fraction) = digits.split_once('.').unwrap_or((digits, "0"));
    if !(1..=width).contains(&whole.len())
        || !(1..=7).contains(&fraction.len())
        || !whole
            .bytes()
            .chain(fraction.bytes())
            .all(|b| b.is_ascii_digit())
    {
        return None;
    }
    s.parse().ok()
}
pub(crate) fn point(intent: &ApplicationIntent) -> Option<Coord> {
    let ApplicationIntent::Open(uris) = intent else {
        return None;
    };
    let [uri] = uris.as_slice() else { return None };
    if uri.len() > 32 || !uri.is_ascii() {
        return None;
    }
    let (scheme, body) = uri.split_once(':')?;
    if !scheme.eq_ignore_ascii_case("geo") {
        return None;
    }
    let (lat, lon) = body.split_once(',')?;
    let p = Coord::checked(decimal(lat, 2)?, decimal(lon, 3)?)?;
    // Match the precision the person actually reviewed on screen.
    let round = |x: f64| (x * 100_000.).round() / 100_000.;
    Coord::checked(round(p.lat), round(p.lon))
}

#[derive(Clone, Copy)]
pub(crate) struct Offer {
    pub id: u64,
    pub point: Coord,
}
