//! EPSG:3857 local screen transforms and XYZ indices. Only visible tiles are enumerated.
use iced::{Point, Size};
use std::{
    collections::HashSet,
    f64::consts::{PI, TAU},
};
pub const MIN_Z: u8 = 1;
pub const MAX_Z: u8 = 19;
pub const EDGE: f64 = 85.0511287798066;
pub const SIDE: f64 = 256.;
#[cfg(test)]
pub const LONDON: Coord = Coord {
    lat: 51.50845,
    lon: -0.12845,
};
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Coord {
    pub lat: f64,
    pub lon: f64,
}
impl Coord {
    pub fn checked(lat: f64, lon: f64) -> Option<Self> {
        ((-EDGE..=EDGE).contains(&lat) && (-180.0..=180.0).contains(&lon))
            .then_some(Self { lat, lon })
    }
    pub fn london(self) -> bool {
        (51.23..=51.73).contains(&self.lat) && (-0.56..=0.34).contains(&self.lon)
    }
    pub fn name(self) -> String {
        format!("{:.5}, {:.5}", self.lat, self.lon)
    }
    pub fn pixel(self, z: u8) -> (f64, f64) {
        let s = world(z);
        (
            (self.lon + 180.).rem_euclid(360.) / 360. * s,
            ((1. - self.lat.clamp(-EDGE, EDGE).to_radians().tan().asinh() / PI) * s / 2.)
                .clamp(0., s),
        )
    }
    pub fn unproject(x: f64, y: f64, z: u8) -> Self {
        let s = world(z);
        Self {
            lon: x.rem_euclid(s) / s * 360. - 180.,
            lat: ((1. - 2. * (y / s).clamp(0., 1.)) * PI)
                .sinh()
                .atan()
                .to_degrees()
                .clamp(-EDGE, EDGE),
        }
    }
    pub fn distance(self, b: Self) -> f64 {
        let h = ((self.lat - b.lat).to_radians() / 2.).sin().powi(2)
            + self.lat.to_radians().cos()
                * b.lat.to_radians().cos()
                * ((self.lon - b.lon).to_radians() / 2.).sin().powi(2);
        2. * 6371008.8 * h.sqrt().min(1.).asin()
    }
}
pub fn metres(d: f64) -> String {
    if d >= 1000. {
        format!("{:.1} km", d / 1000.)
    } else {
        format!("{d:.0} m")
    }
}
fn world(z: u8) -> f64 {
    SIDE * 2f64.powi(z.into())
}
#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub struct Tile {
    pub z: u8,
    pub x: u32,
    pub y: u32,
}
impl Tile {
    pub fn valid(self) -> bool {
        (MIN_Z..=MAX_Z).contains(&self.z) && self.x < (1 << self.z) && self.y < (1 << self.z)
    }
    pub fn filename(self) -> String {
        format!("osm-{}-{}-{}.png", self.z, self.x, self.y)
    }
}
#[derive(Clone, Copy, Debug)]
pub struct View {
    pub center: Coord,
    pub z: u8,
    pub size: Size,
}
/// A change in origin moves pixels; only a change in coverage needs a new work list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Grid {
    z: u8,
    x0: i64,
    x1: i64,
    y0: i64,
    y1: i64,
}
impl Grid {
    pub fn capped(self) -> bool {
        self.x1
            .saturating_sub(self.x0)
            .saturating_mul(self.y1.saturating_sub(self.y0))
            > 160
    }
}
impl View {
    pub fn new(size: Size) -> Self {
        Self {
            center: Coord { lat: 0., lon: 0. },
            z: MIN_Z,
            size,
        }
    }
    pub fn middle(self) -> Point {
        Point::new(self.size.width / 2., self.size.height / 2.)
    }
    fn origin(self) -> (f64, f64) {
        let (x, y) = self.center.pixel(self.z);
        (
            x - self.size.width as f64 / 2.,
            y - self.size.height as f64 / 2.,
        )
    }
    pub fn here(self, p: Point) -> Coord {
        let (x, y) = self.origin();
        Coord::unproject(x + p.x as f64, y + p.y as f64, self.z)
    }
    pub fn screen(self, c: Coord) -> Point {
        self.projector()(c)
    }
    pub fn projector(self) -> impl Fn(Coord) -> Point {
        let (cx, cy) = self.center.pixel(self.z);
        let w = world(self.z);
        let mid = self.middle();
        move |c| {
            let (x, y) = c.pixel(self.z);
            Point::new(
                mid.x + ((x - cx + w / 2.).rem_euclid(w) - w / 2.) as f32,
                mid.y + (y - cy) as f32,
            )
        }
    }
    pub fn pan(&mut self, dx: f32, dy: f32) {
        if !dx.is_finite() || !dy.is_finite() {
            return;
        }
        let (x, y) = self.center.pixel(self.z);
        self.center = Coord::unproject(x - dx as f64, y - dy as f64, self.z);
    }
    pub fn zoom(&mut self, step: i8, p: Point) {
        if !p.x.is_finite() || !p.y.is_finite() {
            return;
        }
        let z = self
            .z
            .saturating_add_signed(step)
            .clamp(self.min_z(), MAX_Z);
        if z == self.z {
            return;
        }
        let c = self.here(p);
        let m = self.middle();
        self.z = z;
        let (x, y) = c.pixel(z);
        self.center = Coord::unproject(x + (m.x - p.x) as f64, y + (m.y - p.y) as f64, z)
    }
    /// The lowest zoom at which the world still covers the view's height.
    pub fn min_z(self) -> u8 {
        (MIN_Z..MAX_Z)
            .find(|z| world(*z) >= f64::from(self.size.height))
            .unwrap_or(MAX_Z)
    }
    /// Keeps the edges of the world out of the view.
    pub fn settle(&mut self) {
        self.z = self.z.max(self.min_z());
        let (x, y) = self.center.pixel(self.z);
        let half = f64::from(self.size.height) / 2.;
        let inside = y.clamp(half, (world(self.z) - half).max(half));
        if inside != y {
            self.center = Coord::unproject(x, inside, self.z);
        }
    }
    fn bounds(self, ox: f64, oy: f64) -> Grid {
        Grid {
            z: self.z,
            x0: (ox / SIDE).floor() as i64,
            y0: (oy / SIDE).floor() as i64,
            x1: ((ox + self.size.width as f64) / SIDE).ceil() as i64,
            y1: ((oy + self.size.height as f64) / SIDE).ceil() as i64,
        }
    }
    pub fn grid(self) -> Grid {
        let (x, y) = self.origin();
        self.bounds(x, y)
    }
    pub fn layout(self) -> Vec<(Tile, Point)> {
        let mut result = Vec::new();
        let (ox, oy) = self.origin();
        let n = 1i64 << self.z;
        let Grid { x0, y0, x1, y1, .. } = self.bounds(ox, oy);
        if x1.saturating_sub(x0) > 128 || y1.saturating_sub(y0) > 128 {
            return result;
        }
        result.reserve(((x1 - x0).max(0) * (y1.min(n) - y0.max(0)).max(0)) as usize);
        for y in y0.max(0)..y1.min(n) {
            for x in x0..x1 {
                result.push((
                    Tile {
                        z: self.z,
                        x: x.rem_euclid(n) as u32,
                        y: y as u32,
                    },
                    Point::new(
                        (x as f64 * SIDE - ox).round() as f32,
                        (y as f64 * SIDE - oy).round() as f32,
                    ),
                ))
            }
        }
        result
    }
    pub fn needed(self) -> Vec<Tile> {
        let mut cells = self.layout();
        let m = self.middle();
        cells.sort_by(|(_, a), (_, b)| {
            let d = |p: &Point| (p.x + 128. - m.x).powi(2) + (p.y + 128. - m.y).powi(2);
            d(a).total_cmp(&d(b))
        });
        let mut seen = HashSet::with_capacity(cells.len().min(160));
        cells
            .into_iter()
            .filter_map(|(k, _)| seen.insert(k).then_some(k))
            .take(160)
            .collect()
    }
    pub fn scale(self) -> (f32, String) {
        let px = TAU * 6378137. * self.center.lat.to_radians().cos() / world(self.z);
        let m = px * 92.;
        let base = 10f64.powf(m.log10().floor());
        let d = base
            * if m >= 5. * base {
                5.
            } else if m >= 2. * base {
                2.
            } else {
                1.
            };
        // The bar only ever stands for a round distance.
        let label = if d >= 1000. {
            format!("{:.0} km", d / 1000.)
        } else {
            metres(d)
        };
        ((d / px) as f32, label)
    }
}

// London journeys do not cross the dateline. Measure once at z1, not on every resize.
#[derive(Debug, Clone, Copy)]
pub struct RouteFrame {
    center: Coord,
    width: f64,
    height: f64,
}
impl RouteFrame {
    pub fn new(points: impl IntoIterator<Item = Coord>) -> Option<Self> {
        let mut points = points.into_iter();
        let (mut x0, mut y0) = points.next()?.pixel(1);
        let (mut x1, mut y1) = (x0, y0);
        for c in points {
            let (x, y) = c.pixel(1);
            x0 = x0.min(x);
            y0 = y0.min(y);
            x1 = x1.max(x);
            y1 = y1.max(y);
        }
        Some(Self {
            center: Coord::unproject((x0 + x1) / 2., (y0 + y1) / 2., 1),
            width: x1 - x0,
            height: y1 - y0,
        })
    }
    /// Fit the route into the map left uncovered by a bottom-left `sheet`,
    /// given as its width and the height it hides above the bottom edge.
    /// The route goes above the sheet or beside it, whichever allows the
    /// closer zoom.
    pub fn fit(self, view: &mut View, max_zoom: u8, sheet: Option<(f32, f32)>) {
        // Keep marker heads below the titlebar and clear the right rail and bottom shortcuts.
        let (left, right, top, bottom) = (28., 80., 122., 132.);
        let max_zoom = max_zoom.min(17);
        let mut options = vec![(left, bottom)];
        if let Some((width, covered)) = sheet.filter(|(w, h)| w.is_finite() && h.is_finite()) {
            options = vec![
                (left, (covered + 16.).max(bottom)),
                ((12. + width + 16.).max(left), bottom),
            ];
        }
        let (z, (left, bottom)) = options
            .into_iter()
            .map(|(left, bottom)| {
                (
                    self.zoom(view, max_zoom, left, right, top, bottom),
                    (left, bottom),
                )
            })
            .fold(None, |best: Option<(u8, (f32, f32))>, next| match best {
                Some(b) if b.0 >= next.0 => Some(b),
                _ => Some(next),
            })
            .unwrap_or((MIN_Z, (left, bottom)));
        view.center = self.center;
        view.z = z;
        view.pan((left - right) / 2., (top - bottom) / 2.);
    }
    /// The closest zoom that shows all of it with `middle` in the middle.
    pub fn level(self, view: &View, middle: Coord) -> u8 {
        let ((x, y), (cx, cy)) = (middle.pixel(1), self.center.pixel(1));
        Self {
            width: self.width + 2. * (x - cx).abs(),
            height: self.height + 2. * (y - cy).abs(),
            ..self
        }
        .zoom(view, MAX_Z, 40., 40., 64., 64.)
    }
    /// Whether the route, with room for its markers, runs under a bottom-left
    /// `sheet` of the given width and covered height.
    pub fn under(self, view: &View, (width, covered): (f32, f32)) -> bool {
        let scale = 2f64.powi(i32::from(view.z) - 1);
        let middle = view.screen(self.center);
        let (half_w, half_h) = (
            (self.width * scale / 2.) as f32 + 16.,
            (self.height * scale / 2.) as f32 + 16.,
        );
        middle.x - half_w < 12. + width && middle.y + half_h > view.size.height - covered
    }
    fn zoom(self, view: &View, max_zoom: u8, left: f32, right: f32, top: f32, bottom: f32) -> u8 {
        let width = (view.size.width - left - right).max(1.) as f64;
        let height = (view.size.height - top - bottom).max(1.) as f64;
        let mut z = max_zoom.clamp(MIN_Z, MAX_Z);
        while z > MIN_Z {
            let scale = 2f64.powi(i32::from(z) - 1);
            if self.width * scale <= width && self.height * scale <= height {
                break;
            }
            z -= 1;
        }
        z
    }
}
