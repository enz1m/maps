//! Public-domain Natural Earth 1:110m. The bundled overview never contacts a provider.
use crate::geo::{Coord, View};
use iced::{
    Color, Point,
    widget::canvas::{Frame, Path, Stroke, Text},
};
use std::sync::OnceLock;

pub fn region(input: &str) -> Option<(Coord, u8)> {
    let input = input.trim();
    if !input.is_ascii()
        || input.len() > 64
        || input
            .bytes()
            .any(|b| !b.is_ascii_alphanumeric() && !b"-_@.".contains(&b))
    {
        return None;
    }
    let (locale, modifier) = input
        .split_once('@')
        .map_or((input, None), |(a, b)| (a, Some(b)));
    let (tag, encoding) = locale
        .split_once('.')
        .map_or((locale, None), |(a, b)| (a, Some(b)));
    if [encoding, modifier].into_iter().flatten().any(|part| {
        part.is_empty() || !part.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
    }) {
        return None;
    }
    let mut chunks = tag.split(['-', '_']);
    let lang = chunks.next()?;
    if !(2..=3).contains(&lang.len()) || !lang.bytes().all(|b| b.is_ascii_alphabetic()) {
        return None;
    }
    let mut iso = chunks.next()?;
    if iso.len() == 4 && iso.bytes().all(|b| b.is_ascii_alphabetic()) {
        iso = chunks.next()?;
    }
    if iso.len() != 2 || chunks.next().is_some() {
        return None;
    }
    let (_, lat, lon, z, _) = regions().iter().find(|r| r.0.eq_ignore_ascii_case(iso))?;
    Some((Coord::checked(*lat, *lon)?, *z))
}
type Region = (&'static str, f64, f64, u8, &'static str);
fn regions() -> &'static [Region] {
    static LIST: OnceLock<Vec<Region>> = OnceLock::new();
    LIST.get_or_init(|| {
        include_str!("../assets/regions.txt")
            .lines()
            .filter_map(|s| {
                let mut parts = s.splitn(5, ' ');
                Some((
                    parts.next()?,
                    parts.next()?.parse().ok()?,
                    parts.next()?.parse().ok()?,
                    parts.next()?.parse().ok()?,
                    parts.next()?,
                ))
            })
            .collect()
    })
}
struct Ring {
    borders: bool,
    left: f32,
    right: f32,
    top: f32,
    bottom: f32,
    points: Vec<(f32, f32)>,
}
fn rings() -> &'static [Ring] {
    static RINGS: OnceLock<Vec<Ring>> = OnceLock::new();
    RINGS.get_or_init(|| {
        let mut list = Vec::new();
        let mut words = include_bytes!("../assets/overview.bin")
            .chunks_exact(2)
            .map(|b| u16::from_be_bytes([b[0], b[1]]));
        for borders in [false, true] {
            while let Some(n) = words.next().filter(|n| *n > 0) {
                let mut r = Ring {
                    borders,
                    left: 1.,
                    right: 0.,
                    top: 1.,
                    bottom: 0.,
                    points: Vec::with_capacity(n.into()),
                };
                for _ in 0..n {
                    if let (Some(x), Some(y)) = (words.next(), words.next()) {
                        let (x, y) = (x as f32 / 65535., y as f32 / 65535.);
                        r.left = r.left.min(x);
                        r.right = r.right.max(x);
                        r.top = r.top.min(y);
                        r.bottom = r.bottom.max(y);
                        r.points.push((x, y));
                    }
                }
                list.push(r)
            }
        }
        list
    })
}

pub fn draw(frame: &mut Frame, v: View, dark: bool, labels: bool) {
    let (land, edge, ink, ocean) = if dark {
        (
            Color::from_rgb8(54, 89, 77),
            Color::from_rgb8(89, 122, 109),
            Color::from_rgb8(219, 231, 220),
            Color::from_rgb8(29, 54, 75),
        )
    } else {
        (
            Color::from_rgb8(216, 226, 198),
            Color::from_rgb8(158, 181, 157),
            Color::from_rgb8(43, 70, 63),
            Color::from_rgb8(173, 211, 226),
        )
    };
    let (cx, cy) = v.center.pixel(v.z);
    let width = (256u32 << v.z) as f32;
    let x0 = v.middle().x - cx as f32;
    let y0 = v.middle().y - cy as f32;
    let h = v.size.height;
    let w = v.size.width;
    frame.fill_rectangle(Point::ORIGIN, v.size, ocean);
    let from = ((-x0 / width).floor() as i32).max(-6);
    let to = (((w - x0) / width).ceil() as i32).min(7);
    for wrap in from..to {
        let ox = x0 + wrap as f32 * width;
        for r in rings() {
            if ox + r.right * width < 0.
                || ox + r.left * width > w
                || y0 + r.top * width > h
                || y0 + r.bottom * width < 0.
                || r.borders && v.z < 2
            {
                continue;
            }
            if !r.borders {
                let path = Path::new(|p| {
                    for (i, &(x, y)) in r.points.iter().enumerate() {
                        let px = ox + x * width + antimeridian_fill_nudge(x);
                        let pt = Point::new(px, y0 + y * width);
                        if i == 0 { p.move_to(pt) } else { p.line_to(pt) }
                    }
                    p.close()
                });
                frame.fill(&path, land);
            } else {
                let path = Path::new(|p| {
                    let n = r.points.len();
                    for i in 0..n {
                        let (x1, y1) = r.points[i];
                        let (x2, y2) = r.points[(i + 1) % n];
                        if is_antimeridian_edge(x1, x2) {
                            continue;
                        }
                        p.move_to(Point::new(ox + x1 * width, y0 + y1 * width));
                        p.line_to(Point::new(ox + x2 * width, y0 + y2 * width));
                    }
                });
                frame.stroke(&path, Stroke::default().with_width(0.65).with_color(edge));
            }
        }
    }
    if !labels {
        return;
    }
    let mut places = Vec::<Point>::new();
    let mut label = |p: Coord, s: &str, font: f32| {
        let at = v.screen(p);
        if at.x < 40.
            || at.x > w - 42.
            || at.y < 45.
            || at.y > h - 36.
            || places
                .iter()
                .any(|k| (k.x - at.x).abs() < 104. && (k.y - at.y).abs() < 23.)
        {
            return;
        }
        places.push(at);
        frame.fill_text(Text {
            content: s.into(),
            position: Point::new(at.x, at.y - 13.),
            color: ink,
            size: font.into(),
            align_x: iced::widget::text::Alignment::Center,
            align_y: iced::alignment::Vertical::Center,
            ..Default::default()
        });
    };
    if v.z <= 2 {
        for (lat, lon, s) in [
            (45., -105., crate::i18n::tr("North America")),
            (-16., -58., crate::i18n::tr("South America")),
            (5., 19., crate::i18n::tr("Africa")),
            (53., 16., crate::i18n::tr("Europe")),
            (47., 91., crate::i18n::tr("Asia")),
            (-26., 134., crate::i18n::tr("Australia")),
        ] {
            label(Coord { lat, lon }, &s, 12.)
        }
    } else {
        for z in 2..=v.z.min(7) {
            for &(_, lat, lon, _, name) in regions().iter().filter(|r| r.3 == z) {
                label(Coord { lat, lon }, name, 13.);
            }
        }
    }
}

const ANTIMERIDIAN_EPS: f32 = 1e-4;

fn is_antimeridian_edge(x1: f32, x2: f32) -> bool {
    (x1 <= ANTIMERIDIAN_EPS && x2 <= ANTIMERIDIAN_EPS)
        || (x1 >= 1.0 - ANTIMERIDIAN_EPS && x2 >= 1.0 - ANTIMERIDIAN_EPS)
}

fn antimeridian_fill_nudge(x: f32) -> f32 {
    if x <= ANTIMERIDIAN_EPS {
        -0.5
    } else if x >= 1.0 - ANTIMERIDIAN_EPS {
        0.5
    } else {
        0.0
    }
}

#[cfg(test)]
mod seam_tests {
    use super::*;

    #[test]
    fn antimeridian_border_edges_are_skipped_and_land_fills_overlap() {
        assert!(is_antimeridian_edge(0.0, 0.0));
        assert!(is_antimeridian_edge(1.0, 1.0));
        assert!(!is_antimeridian_edge(0.0, 0.05));
        assert!(!is_antimeridian_edge(0.5, 0.5));
        assert!(antimeridian_fill_nudge(0.0) < 0.0);
        assert!(antimeridian_fill_nudge(1.0) > 0.0);
        assert_eq!(antimeridian_fill_nudge(0.5), 0.0);
    }
}
