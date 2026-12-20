use super::*;
use crate::{
    app::{Maps, Msg, Panel},
    data::{Item, Kind, Query, now},
    geo::{Coord, LONDON, Tile, View},
    net::{self, Error},
};
use iced::{
    Point, Size,
    advanced::widget::Id,
    keyboard::{Key, key::Named},
};
use std::{
    path::{Path, PathBuf},
    sync::atomic::AtomicBool,
    time::{Duration, Instant},
};
fn init(dark: bool, path: Option<PathBuf>) -> Maps {
    Maps::init(
        enzui_widgets::single_instance::SingleInstance::standalone(),
        Some(dark),
        false,
        false,
        path,
    )
    .0
}
fn london_map(a: &mut Maps) {
    a.view.center = LONDON;
    a.view.z = 16;
    a.anchor = Some(LONDON);
    send(a, Msg::Tiles(true));
}
fn send(a: &mut Maps, m: Msg) {
    let _ = a.update(m);
}
fn click(a: &mut Maps, id: &str) {
    let mut ui = iced_test::Simulator::with_size(Default::default(), a.view.size, view::root(a));
    ui.draw(&a.theme());
    ui.click(Id::from(id.to_owned()))
        .unwrap_or_else(|e| panic!("{id}: {e:?}"));
    let messages: Vec<_> = ui.into_messages().collect();
    assert!(!messages.is_empty(), "no event from {id}");
    for m in messages {
        send(a, m)
    }
}
fn visible(a: &Maps, ids: &[&str]) {
    let mut ui = iced_test::Simulator::with_size(Default::default(), a.view.size, view::root(a));
    ui.draw(&a.theme());
    for id in ids {
        let target = ui
            .find(Id::from(id.to_string()))
            .unwrap_or_else(|e| panic!("{id}: {e:?}"));
        let v = target
            .visible_bounds()
            .unwrap_or_else(|| panic!("{id} {:?}: {:?}", a.view.size, target));
        let r = target.bounds();
        assert!(
            v.height >= r.height - 1.1
                && v.width >= r.width - 1.1
                && v.height > 2.
                && v.width > 2.
                && v.x + v.width <= a.view.size.width + 1.
                && v.y + v.height <= a.view.size.height + 1.,
            "Clipped {id}: {target:?} at {:?}",
            a.view.size
        )
    }
}
fn queries() -> Vec<(&'static str, Query)> {
    let mut find = Query::at(Kind::Search, LONDON);
    find.input = "Trafalgar Square, London".into();
    let mut arrival = Query::at(Kind::Arrivals, LONDON);
    arrival.input = "940GZZLUCHX".into();
    let mut trip = Query::at(
        Kind::Journey,
        Coord {
            lat: 51.5010,
            lon: -0.1246,
        },
    );
    trip.from = Some(Coord {
        lat: 51.5085,
        lon: -0.1284,
    });
    vec![
        ("search", find),
        ("shops", Query::at(Kind::Shops, LONDON)),
        ("food", Query::at(Kind::Food, LONDON)),
        ("services", Query::at(Kind::Services, LONDON)),
        ("culture", Query::at(Kind::Leisure, LONDON)),
        ("transit", Query::at(Kind::Transit, LONDON)),
        ("stops", Query::at(Kind::Stops, LONDON)),
        ("arrivals", arrival),
        ("lines", Query::at(Kind::Lines, LONDON)),
        ("bikes", Query::at(Kind::Bikes, LONDON)),
        ("route", trip),
    ]
}
#[test]
fn mercator_roundtrip_dateline_and_poles() {
    for z in [1, 8, 15, 19] {
        for c in [
            LONDON,
            Coord {
                lat: geo::EDGE,
                lon: 179.999,
            },
            Coord {
                lat: -geo::EDGE,
                lon: -178.,
            },
            Coord { lat: 0., lon: 0. },
        ] {
            let (x, y) = c.pixel(z);
            assert!(c.distance(Coord::unproject(x, y, z)) < 0.001)
        }
    }
    assert_eq!(Coord::unproject(0., 0., 2).lon, -180.);
    assert!(Coord::checked(f64::INFINITY, 1.).is_none());
    let mut v = View::new(app::SIZE);
    v.center = Coord {
        lat: 0.,
        lon: 179.999,
    };
    v.pan(-200., 0.);
    assert!(v.center.lon < 0.);
    v.pan(0., 1.0e9f32);
    assert!((v.center.lat - geo::EDGE).abs() < 1e-9)
}
#[test]
fn focal_point_and_zoom_limits() {
    let mut v = View::new(app::SIZE);
    let p = Point::new(80., 118.);
    let geo = v.here(p);
    v.zoom(2, p);
    assert!(v.here(p).distance(geo) < 0.001);
    v.zoom(-1, p);
    assert!(v.here(p).distance(geo) < 0.001);
    v.zoom(100, p);
    assert_eq!(v.z, 19);
    v.zoom(-100, p);
    assert_eq!(v.z, 1);
    let before = v.center;
    v.pan(f32::NAN, 0.);
    assert_eq!(v.center, before)
}
#[test]
fn visible_only_wrap_dedupe_and_caps() {
    let v = View {
        center: LONDON,
        z: 16,
        size: app::SIZE,
    };
    assert_eq!(v.needed().len(), 12);
    for (_, p) in v.layout() {
        assert!(p.x + 256. > 0. && p.y + 256. > 0. && p.x < v.size.width && p.y < v.size.height)
    }
    let mut v = View::new(Size::new(3900., 2100.));
    v.z = 1;
    assert_eq!(v.needed().len(), 4);
    v.z = 18;
    assert!(v.needed().len() <= 160);
    v.size = Size::new(1_000_000., 1_000_000.);
    assert!(v.needed().is_empty())
}
#[test]
fn vector_route_fits_bounds() {
    let pts = [
        LONDON,
        Coord {
            lat: 51.501,
            lon: -0.1246,
        },
    ];
    for size in [app::MIN, app::SIZE] {
        let mut v = View::new(size);
        geo::RouteFrame::new(pts).unwrap().fit(&mut v, 17, None);
        for p in pts {
            let q = v.screen(p);
            assert!(
                q.x >= 27. && q.x <= size.width - 79. && q.y >= 121. && q.y <= size.height - 131.
            )
        }
    }
}
#[test]
fn endpoints_and_rejected_inputs() {
    assert_eq!(
        net::tile_url(Tile { z: 3, x: 2, y: 4 }).unwrap(),
        "https://tile.openstreetmap.org/3/2/4.png"
    );
    assert!(net::tile_url(Tile { z: 60, x: 2, y: 1 }).is_none());
    let mut q = Query::at(Kind::Search, LONDON);
    q.input = "Évreux & \"hello\"/=?".into();
    assert!(
        q.url()
            .unwrap()
            .contains("%C3%89vreux%20%26%20%22hello%22%2F%3D%3F")
    );
    for invalid in ["a", "  ", "a\nurl=bad", "x\u{202e}y"] {
        q.input = invalid.into();
        assert!(q.url().is_none())
    }
    q.kind = Kind::Arrivals;
    q.input = "../../host?key=x".into();
    assert!(q.url().is_none());
    q = Query::at(Kind::Stops, Coord { lat: 35., lon: 12. });
    assert!(q.url().is_none());
    q.kind = Kind::Shops;
    assert!(q.url().unwrap().starts_with(data::GEOCODER));
    for (_, q) in queries() {
        let url = q.url().unwrap();
        assert!(
            url.starts_with("https://photon.komoot.io/")
                || url.starts_with("https://api.tfl.gov.uk/")
        );
        assert!(!url.contains("key="))
    }
}
#[test]
fn timestamp_and_http_errors() {
    assert_eq!(net::body(b"{}\n200", 8), Ok(b"{}".as_slice()));
    assert!(matches!(net::body(b"foo\n302", 8), Err(Error::Service)));
    assert!(matches!(net::body(b"foo\n429", 8), Err(Error::RateLimited)));
    assert!(net::body(b"foo\n200", 2).is_err());
    let q = Query::at(Kind::Shops, LONDON);
    assert!(matches!(
        net::layer(q, &AtomicBool::new(true)),
        Err(Error::Cancelled)
    ));
    assert_eq!(data::local(1797141784), "06:03");
}
#[test]
fn png_validation() {
    assert!(net::decode(b"html").is_err());
    assert!(net::decode(&vec![0; 262145]).is_err());
    let mut b = Vec::new();
    let image = image::RgbaImage::from_pixel(256, 256, image::Rgba([92, 183, 160, 255]));
    image
        .write_to(&mut std::io::Cursor::new(&mut b), image::ImageFormat::Png)
        .unwrap();
    assert!(net::decode(&b).is_ok());
    b[16] = 1;
    assert!(net::decode(&b).is_err())
}
#[test]
fn private_cache_ttl_and_nofollow() {
    use std::os::unix::fs::symlink;
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("osm");
    assert_eq!(net::prepare(&dir).unwrap(), 0);
    let t = Tile { z: 5, x: 1, y: 5 };
    let path = dir.join(t.filename());
    let image = image::RgbaImage::from_pixel(256, 256, image::Rgba([34, 99, 198, 255]));
    image.save(&path).unwrap();
    assert!(net::cached(&dir, t).unwrap().is_some());
    assert_eq!(net::prepare(&dir).unwrap(), 1);
    std::fs::File::open(&path)
        .unwrap()
        .set_modified(std::time::SystemTime::now() - Duration::from_secs(7 * 86400 + 1))
        .unwrap();
    assert!(net::cached(&dir, t).unwrap().is_none());
    assert_eq!(net::prepare(&dir).unwrap(), 0);
    let outside = tmp.path().join("other");
    image
        .save_with_format(&outside, image::ImageFormat::Png)
        .unwrap();
    symlink(&outside, &path).unwrap();
    assert!(net::cached(&dir, t).is_err());
    assert!(outside.exists());
}
#[test]
fn malformed_layers_are_not_interactive() {
    let q = Query::at(Kind::Shops, LONDON);
    for b in [
        r#"{"type":"FeatureCollection","features":[{"properties":{"name":"X"},"geometry":{"type":"Point","coordinates":[900,900]}}]}"#,
        r#"{"type":"FeatureCollection","features":[{}]}"#,
        r#"{"data":[]}"#,
    ] {
        assert!(data::parse(q.clone(), b.as_bytes(), 0).is_none())
    }
    assert!(data::parse(q.clone(), &vec![0; data::MAX_BODY + 1], 0).is_none());
    let empty = data::parse(q, br#"{"type":"FeatureCollection","features":[]}"#, 0).unwrap();
    assert!(empty.items.is_empty())
}
#[test]
fn nearby_and_transit_filtering() {
    let q = Query::at(Kind::Food, LONDON);
    let places=data::parse(q,br#"{"type":"FeatureCollection","features":[{"properties":{"name":"Test coffee","osm_value":"cafe"},"geometry":{"type":"Point","coordinates":[-0.128,51.508]}},{"properties":{"name":"Wrong city"},"geometry":{"type":"Point","coordinates":[4,44]}}]}"#,0).unwrap();
    assert_eq!(places.items.len(), 1);
    assert!(places.items[0].brief.contains("Cafe"));
    let q = Query::at(Kind::Stops, LONDON);
    assert!(data::parse(q,br#"{"stopPoints":[{"commonName":"Test","lat":51.508,"lon":-0.128,"naptanId":"untrusted/..","lines":[]}]}"#,0).is_none())
}
#[test]
fn station_arrival_identity_and_expiry() {
    let mut q = Query::at(Kind::Arrivals, LONDON);
    q.input = "AB1234".into();
    let b=br#"[{"naptanId":"AB1234","lineName":"A","towards":"North","expectedArrival":"2026-12-13T05:02:00Z"},{"naptanId":"CD1234","lineName":"B","towards":"Elsewhere","expectedArrival":"2026-12-13T05:04:00Z"}]"#;
    let t = "2026-12-13T05:00:00Z"
        .parse::<jiff::Timestamp>()
        .unwrap()
        .as_second();
    let good = data::parse(q.clone(), b, t).unwrap();
    assert_eq!(good.items.len(), 1);
    assert!(!good.expired(t + 29) && good.expired(t + 30));
    assert!(data::parse(q, b, t + 200).unwrap().items.is_empty())
}
#[test]
fn route_geometry() {
    let q = queries().pop().unwrap().1;
    let raw=br#"{"journeys":[{"duration":12,"startDateTime":"2026-12-13T05:55:00","arrivalDateTime":"2026-12-13T06:07:00","legs":[{"instruction":{"summary":"Walk"},"mode":{"id":"walking"},"path":{"lineString":"[[51.508,-0.128],[51.501,-0.125]]"}}]}]}"#;
    let trip = data::parse(q.clone(), raw, 0).unwrap();
    assert_eq!(trip.items[0].points().count(), 2);
    let mut invalid = q.clone();
    invalid.from = Some(q.center);
    assert!(invalid.url().is_none());
    let bad = std::str::from_utf8(raw).unwrap().replace("51.508", "151.5");
    assert!(data::parse(q, bad.as_bytes(), 0).is_none())
}
#[test]
fn throttle_backoff_and_cancellation() {
    let mut r = net::Rate::default();
    let t = Instant::now();
    assert!(r.take(t));
    assert!(!r.take(t + Duration::from_millis(1200)));
    assert!(r.take(t + Duration::from_millis(1400)));
    r.backoff();
    assert!(!r.take(t + Duration::from_secs(3)));
    let done = std::sync::Arc::new(AtomicBool::new(false));
    let copy = done.clone();
    let j = net::Job::start(move |flag| {
        while !flag.load(std::sync::atomic::Ordering::Acquire) {
            std::thread::sleep(Duration::from_millis(1))
        }
        copy.store(true, std::sync::atomic::Ordering::Release);
        Ok(())
    })
    .unwrap();
    drop(j);
    let deadline = Instant::now() + Duration::from_secs(2);
    while !done.load(std::sync::atomic::Ordering::Acquire) {
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(1));
    }
}
#[test]
fn startup_submit_cancel_never_types_a_request() {
    let mut a = init(false, None);
    assert!(a.request.is_none() && !a.tiles.busy());
    click(&mut a, "find");
    let mut ui = iced_test::Simulator::with_size(Default::default(), a.view.size, view::root(&a));
    ui.draw(&a.theme());
    ui.click(Id::new("query")).unwrap();
    ui.typewrite("London");
    ui.tap_key(Named::Enter);
    for m in ui.into_messages().collect::<Vec<_>>() {
        assert!(a.request.is_none());
        send(&mut a, m)
    }
    assert_eq!(a.query, "London");
    let old = a.request.clone().unwrap();
    send(&mut a, Msg::Query("Another".into()));
    assert!(a.request.is_none());
    a.finish(Ok(data::List {
        query: old,
        at: 0,
        items: vec![],
    }));
    assert!(a.list.is_none());
}
#[test]
fn active_layer_and_cache_reuse() {
    let mut a = init(false, None);
    london_map(&mut a);
    click(&mut a, "layers");
    click(&mut a, "shops");
    let q = a.request.clone().unwrap();
    a.finish(Ok(data::List {
        query: q,
        at: now(),
        items: vec![Item::pin(LONDON)],
    }));
    assert_eq!(a.panel, Panel::Results);
    click(&mut a, "item-0");
    assert!(a.selected.is_some());
    click(&mut a, "hide");
    click(&mut a, "layers");
    click(&mut a, "shops");
    assert!(a.request.is_none() && a.list.is_some());
    send(&mut a, Msg::Pause);
    send(&mut a, Msg::Layers);
    send(&mut a, Msg::Layer(Kind::Stops));
    assert!(a.request.is_none() && a.notice.is_some())
}
#[test]
fn mouse_keyboard_and_fullscreen() {
    let mut a = init(false, None);
    london_map(&mut a);
    let before = a.view.center;
    click(&mut a, "plus");
    assert_eq!(a.view.z, 17);
    click(&mut a, "minus");
    assert_eq!(a.view.z, 16);
    send(&mut a, Msg::Key(Key::Named(Named::ArrowRight), false));
    assert_ne!(a.view.center, before);
    click(&mut a, "recenter");
    assert_eq!(a.view.center, before);
    click(&mut a, "pin");
    assert_eq!(a.selected.as_ref().unwrap().pos, Some(before));
    click(&mut a, "start");
    assert_eq!(a.start, Some(before));
    send(&mut a, Msg::Key(Key::Named(Named::F11), false));
    assert!(a.fullscreen);
    send(&mut a, Msg::Key(Key::Named(Named::Escape), false));
    assert!(!a.fullscreen)
}
#[test]
fn controls_and_credits_never_leave_the_window() {
    for d in [false, true] {
        for size in [
            app::MIN,
            app::SIZE,
            Size::new(1024., 650.),
            Size::new(1920., 1080.),
        ] {
            let mut a = init(d, None);
            send(&mut a, Msg::Resize(size));
            visible(&a, &["load", "earth"]);
            london_map(&mut a);
            seed_one(&mut a);
            visible(
                &a,
                &["plus", "minus", "pin", "layers", "recenter", "find", "osm"],
            );
            let mut ui = iced_test::Simulator::with_size(Default::default(), size, view::root(&a));
            let start = Instant::now();
            ui.simulate([0, 2100, 3200].map(|ms| {
                iced::Event::Window(iced::window::Event::RedrawRequested(
                    start + Duration::from_millis(ms),
                ))
            }));
            let idle = ui
                .into_messages()
                .filter(|m| matches!(m, Msg::Idle))
                .count();
            assert_eq!(idle, 1);
            send(&mut a, Msg::Idle);
            assert!(!a.shown() || a.themes.theme().motion.reduced_motion);
            visible(&a, &["plus", "minus", "find", "layers", "osm"]);
            click(&mut a, "plus");
            seed_one(&mut a);
            assert_eq!(a.view.z, 17);
            assert!(a.chrome, "a pointer press must restore visible chrome");
            visible(&a, &["maps-overflow", "plus", "osm"]);
            click(&mut a, "maps-overflow");
            assert!(a.menu);
            send(&mut a, Msg::Dismiss);
            a.reduced = true;
            send(&mut a, Msg::Idle);
            assert!(a.shown());
            visible(&a, &["maps-overflow", "osm"]);
            a.reduced = false;
            send(&mut a, Msg::Layers);
            visible(&a, &["shops", "food", "transit", "osm"]);
            a.list = Some(data::List {
                query: Query::at(Kind::Lines, LONDON),
                at: now(),
                items: vec![],
            });
            visible(&a, &["osm", "tfl"]);
        }
    }
}

#[test]
fn native_drag_click_and_wheel() {
    use iced::{
        Event,
        mouse::{Button, Event as Mouse, ScrollDelta},
    };
    let mut a = init(false, None);
    london_map(&mut a);
    mock_results(&mut a);
    click(&mut a, "item-1");
    assert_eq!(a.panel, Panel::Map);
    let origin = a.view.center;
    let p = Point::new(199., 217.);
    let end = Point::new(282., 261.);
    let mut ui = iced_test::Simulator::with_size(Default::default(), a.view.size, view::root(&a));
    ui.draw(&a.theme());
    ui.point_at(p);
    ui.simulate([Event::Mouse(Mouse::ButtonPressed(Button::Left))]);
    ui.point_at(end);
    ui.simulate([
        Event::Mouse(Mouse::CursorMoved { position: end }),
        Event::Mouse(Mouse::ButtonReleased(Button::Left)),
    ]);
    for m in ui.into_messages().collect::<Vec<_>>() {
        send(&mut a, m)
    }
    assert_ne!(a.view.center, origin);
    assert!(a.selected.as_ref().is_some_and(|p| p.pos == Some(origin)));
    assert_eq!(a.panel, Panel::Map);
    assert!(a.view.center.lon < origin.lon);
    let prior = a.view.here(p);
    let mut ui = iced_test::Simulator::with_size(Default::default(), a.view.size, view::root(&a));
    ui.draw(&a.theme());
    ui.point_at(p);
    ui.scroll(ScrollDelta::Lines { x: 0., y: 1. });
    for m in ui.into_messages().collect::<Vec<_>>() {
        send(&mut a, m)
    }
    assert_eq!(a.z(), 17);
    assert!(a.view.here(p).distance(prior) < 2.);
    let mut ui = iced_test::Simulator::with_size(Default::default(), a.view.size, view::root(&a));
    ui.draw(&a.theme());
    ui.point_at(p);
    ui.simulate([
        Event::Mouse(Mouse::ButtonPressed(Button::Left)),
        Event::Mouse(Mouse::ButtonReleased(Button::Left)),
    ]);
    for m in ui.into_messages().collect::<Vec<_>>() {
        send(&mut a, m)
    }
    assert_eq!(a.panel, Panel::Detail);
    assert!(a.selected.unwrap().pos.unwrap().distance(prior) < 2.)
}
#[test]
fn london_journey_requires_second_action() {
    let mut a = init(false, None);
    london_map(&mut a);
    click(&mut a, "pin");
    click(&mut a, "start");
    send(&mut a, Msg::Pan(0., 140.));
    click(&mut a, "pin");
    click(&mut a, "route");
    assert!(a.request.is_none());
    assert_eq!(a.panel, Panel::Route);
    click(&mut a, "plan");
    let q = a.request.clone().unwrap();
    assert_eq!(q.kind, Kind::Journey);
    assert_eq!(q.from, Some(LONDON));
    assert!(
        q.url()
            .unwrap()
            .starts_with("https://api.tfl.gov.uk/Journey/JourneyResults/")
    );
    click(&mut a, "cancel");
    assert!(a.request.is_none())
}
#[test]
fn chosen_search_result_keeps_its_name() {
    let mut a = init(false, None);
    london_map(&mut a);
    let place = Coord {
        lat: 51.5138,
        lon: -0.0984,
    };
    a.list = Some(data::List {
        query: Query::at(Kind::Search, LONDON),
        items: vec![data::Item {
            name: "St Paul's Cathedral".into(),
            brief: "Place of worship".into(),
            pos: Some(place),
            ..Default::default()
        }],
        at: now(),
    });
    send(&mut a, Msg::Choose(0));
    assert_eq!(a.panel, Panel::Map);
    assert_eq!(a.view.center, place);
    let pin = a.view.screen(place);
    send(&mut a, Msg::Tap(Point::new(pin.x, pin.y - 16.)));
    assert_eq!(a.panel, Panel::Detail);
    let chosen = a.selected.as_ref().unwrap();
    assert_eq!(chosen.name, "St Paul's Cathedral");
    assert_eq!(chosen.brief, "Place of worship");
}
#[test]
fn journey_fits_clear_of_the_details_sheet() {
    let a = Coord {
        lat: 51.5138,
        lon: -0.0984,
    };
    let b = Coord {
        lat: 51.5076,
        lon: -0.0994,
    };
    for size in [app::MIN, app::SIZE, Size::new(1200., 800.)] {
        let mut v = View::new(size);
        let (width, covered) = (344_f32.min(size.width - 24.), size.height * 0.5);
        geo::RouteFrame::new([a, b])
            .unwrap()
            .fit(&mut v, 17, Some((width, covered)));
        for p in [a, b] {
            let q = v.screen(p);
            let beside = q.x >= 12. + width;
            let above = q.y <= size.height - covered;
            assert!(q.y >= 121. && (beside || above), "{size:?}: {q:?}");
        }
    }
    // A wide window leaves room beside the sheet, so the route keeps its zoom.
    let size = Size::new(1200., 800.);
    let (mut open, mut closed) = (View::new(size), View::new(size));
    let frame = geo::RouteFrame::new([a, b]).unwrap();
    frame.fit(&mut open, 17, Some((344., 400.)));
    frame.fit(&mut closed, 17, None);
    assert_eq!(open.z, closed.z);
    // A fit that ignores the sheet leaves the destination under it.
    let sheet = (344., app::SIZE.height * 0.5);
    let (mut clear, mut hidden) = (View::new(app::SIZE), View::new(app::SIZE));
    frame.fit(&mut clear, 17, Some(sheet));
    frame.fit(&mut hidden, 17, None);
    assert!(!frame.under(&clear, sheet));
    assert!(frame.under(&hidden, sheet));
}
#[test]
fn expired_arrivals_offer_explicit_reload() {
    let mut a = init(false, None);
    london_map(&mut a);
    let mut q = Query::at(Kind::Arrivals, LONDON);
    q.input = "940GZZLUCHX".into();
    a.list = Some(data::List {
        query: q,
        items: vec![],
        at: now() - 90,
    });
    send(&mut a, Msg::Results);
    assert!(a.request.is_none());
    click(&mut a, "reload");
    assert_eq!(a.request.unwrap().kind, Kind::Arrivals)
}

#[test]
fn overlay_pixels_above_raster() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("frame");
    let mut a = init(false, None);
    london_map(&mut a);
    let image = iced::widget::image::Handle::from_rgba(256, 256, vec![253u8; 256 * 256 * 4]);
    for t in a.view.needed() {
        a.tiles.images.insert(t, image.clone());
    }
    a.list = Some(data::List {
        query: Query::at(Kind::Shops, LONDON),
        items: vec![],
        at: now(),
    });
    let matches = |app: &Maps| {
        let mut ui =
            iced_test::Simulator::with_size(Default::default(), app.view.size, view::root(app));
        ui.draw(&app.theme());
        ui.snapshot(&app.theme())
            .unwrap()
            .matches_hash(&path)
            .unwrap()
    };
    assert!(matches(&a));
    a.selected = Some(Item::pin(a.view.here(Point::new(179., 180.))));
    assert!(!matches(&a), "Map pin must paint above tiles");
    a.selected = Some(Item {
        legs: vec![data::Leg {
            text: "Walk".into(),
            walking: true,
            line: vec![LONDON, a.view.here(Point::new(95., 100.))],
        }],
        ..Item::default()
    });
    assert!(!matches(&a), "Route must paint above tiles")
}

fn probe(
    ui: &mut iced_test::Simulator<'_, Msg>,
    id: &'static str,
) -> enzui_widgets::scroll_view::ScrollGeometry {
    let mut op = enzui_widgets::scroll_view::QueryScrollGeometry::new(Id::new(id));
    ui.operate(&mut op);
    op.result().unwrap_or_else(|| panic!("missing {id}"))
}

#[test]
fn search_action_occupies_trailing_slot_and_activates_once() {
    use iced::advanced::widget::{
        Operation,
        operation::{Outcome, TextInput},
    };
    #[derive(Default)]
    struct Editor(Option<iced::Rectangle>);
    impl Operation for Editor {
        fn text_input(&mut self, _: Option<&Id>, rect: iced::Rectangle, _: &mut dyn TextInput) {
            self.0 = Some(rect)
        }
        fn traverse(&mut self, f: &mut dyn FnMut(&mut dyn Operation)) {
            f(self)
        }
    }
    for dark in [false, true] {
        for size in [app::MIN, app::SIZE, Size::new(980., 620.)] {
            for method in ["Click", "Enter", "Tab-Tab-Space", "Clear"] {
                let mut a = init(dark, None);
                send(&mut a, Msg::Find);
                a.view.size = size;
                send(&mut a, Msg::Query("Trafalgar Square, London".into()));
                let mut before = None;
                for active in [false, true] {
                    let mut ui = iced_test::Simulator::with_size(
                        Default::default(),
                        a.view.size,
                        view::root(&a),
                    );
                    ui.draw(&a.theme());
                    let id = Id::new(if active { "cancel" } else { "submit" });
                    let button = ui.find(id.clone()).unwrap().bounds();
                    let frame = ui.find(Id::new("search-frame")).unwrap().bounds();
                    let mut op = Editor::default();
                    ui.operate(&mut op);
                    let edit = op.0.unwrap();
                    assert!(edit.width > 100. && button.x >= edit.x + edit.width);
                    assert!(
                        button.x + button.width <= frame.x + frame.width
                            && button.x >= frame.x + frame.width * 0.6
                    );
                    assert!(
                        button.height >= 28.
                            && button.width >= 28.
                            && (button.width - button.height).abs() < 1.
                            && button.y >= frame.y
                            && button.y + button.height <= frame.y + frame.height
                    );
                    // First submission must not make the field jump as Search becomes Cancel.
                    if let Some(r) = before {
                        assert_eq!(frame, r)
                    }
                    before = Some(frame);
                    match method {
                        "Click" => {
                            ui.click(id).unwrap();
                        }
                        "Enter" => {
                            ui.click(Id::new("query")).unwrap();
                            ui.tap_key(Named::Enter);
                        }
                        _ => {
                            ui.click(Id::new("query")).unwrap();
                            let steps = if method == "Clear" { 1 } else { 2 };
                            for _ in 0..steps {
                                let mut focus: Box<dyn Operation> =
                                    Box::new(enzui_core::focus::focus_next_wrapping::<()>());
                                loop {
                                    ui.operate(&mut *focus);
                                    match focus.finish() {
                                        Outcome::Chain(op) => focus = op,
                                        _ => break,
                                    }
                                }
                            }
                            ui.tap_key(Named::Space);
                        }
                    }
                    let messages: Vec<_> = ui.into_messages().collect();
                    if method == "Clear" {
                        assert_eq!(
                            messages
                                .iter()
                                .filter(|m| matches!(m, Msg::Query(q) if q.is_empty()))
                                .count(),
                            1
                        );
                        assert!(
                            !messages
                                .iter()
                                .any(|m| matches!(m, Msg::Submit | Msg::Cancel))
                        );
                        break;
                    }
                    assert_eq!(
                        messages
                            .iter()
                            .filter(|m| if active {
                                matches!(m, Msg::Cancel)
                            } else {
                                matches!(m, Msg::Submit)
                            })
                            .count(),
                        1,
                        "{method} at {size:?}: {messages:?}"
                    );
                    for m in messages {
                        send(&mut a, m)
                    }
                    assert_eq!(a.request.is_some(), !active);
                }
            }
        }
    }
}

#[test]
fn supported_requests_are_exactly_the_local_client_catalogue() {
    let mut found = std::collections::BTreeSet::new();
    let mut photon = 0;
    for (key, q) in queries() {
        let url = q.url().unwrap();
        let endpoint = url.split('?').next().unwrap();
        let actual = match q.kind {
            Kind::Search => "https://photon.komoot.io/api/",
            Kind::Shops | Kind::Food | Kind::Services | Kind::Leisure | Kind::Transit => {
                "https://photon.komoot.io/reverse"
            }
            Kind::Stops => "https://api.tfl.gov.uk/StopPoint",
            Kind::Arrivals => "https://api.tfl.gov.uk/StopPoint/940GZZLUCHX/Arrivals",
            Kind::Bikes => "https://api.tfl.gov.uk/BikePoint",
            Kind::Lines => "https://api.tfl.gov.uk/Line/Mode/tube/Status",
            Kind::Journey => {
                "https://api.tfl.gov.uk/Journey/JourneyResults/51.5085,-0.1284/to/51.5010,-0.1246"
            }
        };
        assert_eq!(endpoint, actual);
        assert!(found.insert(key));
        if q.kind.tfl() {
            let mut outside = q.clone();
            outside.center = Coord {
                lat: 47.5,
                lon: 19.04,
            };
            assert!(outside.url().is_none())
        } else {
            photon += 1
        }
    }
    assert_eq!((found.len(), photon), (11, 6));
    let mut a = init(true, None);
    london_map(&mut a);
    a.view.center = Coord {
        lat: 47.5,
        lon: 19.04,
    };
    send(&mut a, Msg::Layers);
    let mut ui = iced_test::Simulator::with_size(Default::default(), a.view.size, view::root(&a));
    ui.draw(&a.theme());
    for id in ["stops", "lines", "bikes"] {
        assert!(ui.find(Id::new(id)).is_err())
    }
    assert!(ui.find(Id::new("transit")).is_ok());
    drop(ui);
    for kind in [Kind::Stops, Kind::Lines, Kind::Bikes] {
        send(&mut a, Msg::Layer(kind));
        assert!(a.request.is_none());
    }
}
#[test]
fn each_native_action_maps_to_the_reviewed_public_query() {
    for (name, q) in queries() {
        let mut a = init(false, None);
        london_map(&mut a);
        match q.kind {
            Kind::Search => {
                send(&mut a, Msg::Find);
                send(&mut a, Msg::Query(q.input.clone()));
                click(&mut a, "submit");
            }
            Kind::Journey => {
                a.start = q.from;
                a.selected = Some(Item::pin(q.center));
                send(&mut a, Msg::End);
                assert!(a.request.is_none());
                click(&mut a, "plan");
            }
            Kind::Arrivals => {
                a.panel = Panel::Detail;
                let mut p = Item::pin(q.center);
                p.stop = Some(q.input.clone());
                a.selected = Some(p);
                click(&mut a, "arrivals");
            }
            _ => {
                send(&mut a, Msg::Layers);
                click(&mut a, name);
            }
        }
        assert_eq!(a.request, Some(q), "{name}");
        assert!(a.job.is_none());
        send(&mut a, Msg::Key(Key::Named(Named::Escape), false));
        assert!(a.request.is_none())
    }
}
#[test]
fn occasional_lookup_budget_never_blocks_regular_london_status() {
    let start = Instant::now();
    let mut r = net::Rate::default();
    for i in 0..24 {
        assert!(r.lookup(start + Duration::from_secs(i * 12), true).is_ok());
        assert!(
            r.lookup(start + Duration::from_secs(i * 12 + 3), true)
                .is_err()
        );
    }
    assert!(r.lookup(start + Duration::from_secs(300), true).is_err());
    assert!(r.lookup(start + Duration::from_secs(300), false).is_ok());
    assert!(r.lookup(start + Duration::from_secs(3601), true).is_ok());
}
fn scroll_check(a: &Maps) {
    use enzui_core::desktop_settings::{DesktopSettings, with_settings};
    let _scope = enzui_core::widget_runtime::WidgetRuntimeScope::new();
    let mut ui = iced_test::Simulator::with_size(Default::default(), a.view.size, view::root(a));
    ui.draw(&a.theme());
    let g = probe(&mut ui, "place-sheet");
    assert!(g.is_overflowing_y() && !g.is_overflowing_x());
    let osm = ui.find(Id::new("osm")).unwrap().bounds();
    let tfl = ui.find(Id::new("tfl")).unwrap().bounds();
    assert!(g.bounds.y + g.bounds.height < osm.y && osm.y + osm.height <= tfl.y + 1.);
    let tmp = tempfile::tempdir().unwrap();
    let mut frame = |overlay: bool, x: f32| {
        with_settings(
            DesktopSettings {
                overlay_scrolling: Some(overlay),
                ..Default::default()
            },
            || {
                let pos = Point::new(g.bounds.x + g.bounds.width - x, g.bounds.y + 16.);
                ui.point_at(pos);
                ui.simulate([iced::Event::Mouse(iced::mouse::Event::CursorMoved {
                    position: pos,
                })]);
                let im = ui.snapshot(&a.theme()).unwrap();
                im.matches_image(tmp.path().join("rest")).unwrap()
            },
        )
    };
    assert!(frame(true, 100.));
    assert!(!frame(true, 6.));
    assert!(frame(true, 100.));
    assert!(!frame(false, 100.));
    ui.point_at(g.bounds.center());
    ui.tap_key(Named::End);
    ui.draw(&a.theme());
    assert!(probe(&mut ui, "place-sheet").translation.y > 0.);
    assert_eq!(ui.find(Id::new("osm")).unwrap().bounds(), osm);
    assert_eq!(ui.find(Id::new("tfl")).unwrap().bounds(), tfl);
    ui.tap_key(Named::Home);
    ui.draw(&a.theme());
    assert_eq!(probe(&mut ui, "place-sheet").translation.y, 0.);
    ui.scroll(iced::mouse::ScrollDelta::Pixels { x: 0., y: -95. });
    ui.draw(&a.theme());
    assert!(probe(&mut ui, "place-sheet").translation.y > 0.);
    // Sheet input must not reach the map.
    let out = ui.into_messages().collect::<Vec<_>>();
    assert!(
        out.iter().all(|m| matches!(m, Msg::Activity)),
        "unexpected map or sheet action: {out:?}"
    );
}
#[test]
fn scroll_credits_activation_and_pause_at_minimum_size() {
    for dark in [false, true] {
        let mut a = init(dark, None);
        london_map(&mut a);
        a.view.size = app::MIN;
        seed_one(&mut a);
        a.list = Some(data::List {
            query: Query::at(Kind::Stops, LONDON),
            items: (1..=21)
                .map(|i| Item {
                    name: format!("Station {i}"),
                    brief: "Bus · 150 m".into(),
                    ..Item::default()
                })
                .collect(),
            // Stabilize the visible checked-at timestamp.
            at: 1_797_165_765,
        });
        let _ = a.dispatch(Msg::Results, 1_797_165_765);
        scroll_check(&a);
        for page in [
            Panel::Layers,
            Panel::Results,
            Panel::About,
            Panel::Detail,
            Panel::Map,
        ] {
            a.panel = page;
            for online in [true, false] {
                a.online = online;
                visible(&a, &["osm", "tfl"]);
            }
        }
        send(&mut a, Msg::Idle);
        assert!(!a.shown() || a.themes.theme().motion.reduced_motion);
        visible(&a, &["osm", "tfl"]);
        a.reduced = true;
        assert!(a.shown());
    }
}

include!("route_tests.rs");

#[test]
fn label_wakes_target_only_the_next_visible_change() {
    let mut a = init(false, None);
    let n = now();
    a.at = n;
    a.panel = Panel::Results;
    a.list = Some(data::List {
        query: Query::at(Kind::Arrivals, LONDON),
        at: n,
        items: vec![
            Item {
                expiry: Some(n + 15),
                ..Item::default()
            },
            Item {
                expiry: Some(n + 2),
                ..Item::default()
            },
        ],
    });
    assert_eq!(a.next_age(), Some(n + 2));
    let _ = a.dispatch(Msg::Age, n + 2);
    assert_eq!(a.next_age(), Some(n + 15));
    let _ = a.dispatch(Msg::Age, n + 15);
    assert_eq!(a.next_age(), Some(n + 30));
    a.panel = Panel::About;
    assert_eq!(a.next_age(), None);
    a.panel = Panel::Map;
    a.focused = false;
    assert_eq!(a.next_age(), Some(n + 30));
    let _ = a.dispatch(Msg::Age, n + 30);
    assert!(a.next_age().is_none());
    assert!(a.request.is_none() && !a.tiles.busy());
}
#[test]
fn job_finished_before_subscription_notifies_once() {
    use iced::{
        advanced::subscription::into_recipes,
        futures::{StreamExt, stream},
    };
    let j = net::Job::start(|_| Ok(42)).unwrap();
    let mut wake = into_recipes(j.wake())
        .pop()
        .unwrap()
        .stream(Box::pin(stream::empty()));
    let event = iced::futures::executor::block_on(wake.next());
    assert!(matches!(event, Some(Msg::Tick)));
    assert_eq!(j.poll(), Some(Ok(42)));
    assert!(iced::futures::executor::block_on(wake.next()).is_none());
}
#[test]
fn cancelled_completion_cannot_replace_new_query_or_reopen_menu() {
    use iced::{
        advanced::subscription::into_recipes,
        futures::{StreamExt, stream},
    };
    let mut a = init(false, None);
    let old = net::Job::start(|_| Err(Error::Network)).unwrap();
    let mut wake = into_recipes(old.wake())
        .pop()
        .unwrap()
        .stream(Box::pin(stream::empty()));
    a.job = Some(old);
    a.request = Some(Query::at(Kind::Food, LONDON));
    send(&mut a, Msg::Cancel);
    let next = Query::at(Kind::Shops, LONDON);
    a.request = Some(next.clone());
    a.menu = true;
    let m = iced::futures::executor::block_on(wake.next()).unwrap();
    send(&mut a, m);
    assert!(a.menu && a.list.is_none() && a.notice.is_none());
    assert_eq!(a.request, Some(next));
}

fn public_pin() -> Coord {
    let launch =
        enzui_core::activation::launch_request(["--", "geo:51.50070,-0.12460"], Path::new("/"));
    handoff::point(&launch.intent).unwrap()
}

#[test]
fn handoff_only_one_plain_uri() {
    use enzui_core::activation::{ApplicationIntent::*, launch_request};
    let p = |s: &str| handoff::point(&Open(vec![s.to_owned()]));
    assert_eq!(p("GEO:51.500701,-0.1246001"), Some(public_pin()));
    assert_eq!(p("geo:0,-180"), Coord::checked(0., -180.));
    assert_eq!(p("geo:-85,180"), Coord::checked(-85., 180.));
    for s in [
        "",
        "geo:1",
        "geo:1,",
        "geo:91,0",
        "geo:0,181",
        "geo:-86,0",
        "geo:-85.0511287,0",
        "geo:1,2,3",
        "geo:0,0?q=address",
        "geo:1,2;u=1",
        "geo:0,0;crs=wgs84",
        "geo:+1,-2",
        "geo:-,2",
        "geo:NaN,0",
        "geo:1e2,0",
        "geo:1.00000001,0",
        "geo:1.,0",
        "geo:1,.5",
        "geo:000,1",
        "geo: 1,2",
        "geo:1,\n2",
        "geo:1,２",
        "geo:1,2%20",
        "geo:1,2#<title>",
        "file:///tmp/x",
        "https://example.org",
    ] {
        assert!(p(s).is_none(), "unexpected parse of {s}")
    }
    for intent in [
        Activate,
        ActivateAction {
            name: "Open".into(),
        },
        Open(vec![]),
        Open(vec!["geo:0,0".into(), "geo:0,1".into()]),
    ] {
        assert!(handoff::point(&intent).is_none());
    }
    let cwd = Path::new("/");
    assert_eq!(launch_request(["--"], cwd).intent, Activate);
    let blocked = launch_request(["--", "--check"], cwd);
    assert!(blocked.options.is_empty() && handoff::point(&blocked.intent).is_none());
    assert!(handoff::point(&launch_request(["map.osm"], cwd).intent).is_none());
}

#[test]
fn handoff_requires_review_before_any_tile_plan() {
    let mut a = init(false, None);
    assert!(!a.tiles.ready()); // No cache: exercise scheduling without real transport.
    a.live = true;
    let old = a.view.center;
    let _ = a.review(Some(public_pin()));
    for m in [
        Msg::Tick,
        Msg::Find,
        Msg::Pan(21., 12.),
        Msg::Zoom(1, None),
        Msg::Tiles(true),
        Msg::Pause,
        Msg::Focused(false),
        Msg::Focused(true),
        Msg::Resize(app::MIN),
        Msg::Idle,
        Msg::Activate,
    ] {
        send(&mut a, m);
    }
    assert!(!a.opened && a.online && a.shown());
    assert_eq!(a.view.center, old);
    assert!(a.request.is_none() && a.job.is_none() && !a.tiles.busy());
    assert_eq!((a.tiles.downloads, a.tiles.requested), (0, 0));
    visible(&a, &["decline", "accept-pin", "earth"]);
    click(&mut a, "accept-pin");
    assert!(a.opened && a.pending.is_none() && a.tiles.requested > 0);
    assert_eq!((a.view.center, a.z()), (public_pin(), 16));
    assert_eq!(a.selected.as_ref().and_then(|v| v.pos), Some(public_pin()));
    assert_eq!(a.panel, Panel::Map);
    assert!(a.request.is_none() && a.job.is_none() && !a.tiles.busy() && a.tiles.downloads == 0);
}

#[test]
fn handoff_cancel_escape_and_stale_decisions_keep_work() {
    let mut a = init(true, None);
    london_map(&mut a);
    draw_route(&mut a, 60);
    let (old, zoom, start, end) = (
        a.view.center,
        a.z(),
        a.start,
        a.selected.as_ref().unwrap().pos,
    );
    let _ = a.review(Some(public_pin()));
    let id = a.pending.unwrap().id;
    let _ = a.review(Some(LONDON));
    assert_eq!(a.pending.unwrap().point, public_pin());
    click(&mut a, "decline");
    assert!(a.pending.is_none());
    let _ = a.review(Some(LONDON));
    send(&mut a, Msg::Decide(id, true));
    assert!(a.pending.is_some());
    send(&mut a, Msg::Key(Key::Named(Named::Escape), false));
    assert!(a.pending.is_none());
    assert_eq!(
        (
            a.view.center,
            a.z(),
            a.start,
            a.selected.as_ref().unwrap().pos
        ),
        (old, zoom, start, end)
    );
    send(&mut a, Msg::Find);
    send(&mut a, Msg::Query("London".into()));
    send(&mut a, Msg::Submit);
    assert!(a.request.is_some());
    let _ = a.review(Some(public_pin()));
    assert!(a.pending.is_none() && a.request.is_some());
}

#[test]
fn handoff_cannot_reenable_paused_or_disabled_downloads() {
    for no_tiles in [false, true] {
        let mut a = init(no_tiles, None);
        a.disabled = no_tiles;
        a.live = true;
        if !no_tiles {
            send(&mut a, Msg::Pause)
        }
        london_map(&mut a);
        let _ = a.review(Some(public_pin()));
        send(&mut a, Msg::Resize(app::MIN));
        seed_one(&mut a);
        visible(&a, &["decline", "accept-pin", "osm"]);
        click(&mut a, "accept-pin");
        assert_eq!((a.disabled, a.online), (no_tiles, no_tiles));
        assert_eq!(a.view.center, public_pin());
        assert_eq!((a.tiles.downloads, a.tiles.requested), (0, 0));
        assert!(a.request.is_none() && !a.tiles.busy());
    }
}

#[test]
fn handoff_keyboard_starts_on_cancel_then_open() {
    use iced::advanced::widget::{Operation, operation::Outcome};
    for accept in [false, true] {
        let mut a = init(accept, None);
        a.view.size = app::MIN;
        let _ = a.review(Some(public_pin()));
        let id = a.pending.unwrap().id;
        let mut ui =
            iced_test::Simulator::with_size(Default::default(), a.view.size, view::root(&a));
        ui.draw(&a.theme());
        let mut apply = |mut focus: Box<dyn Operation>| loop {
            ui.operate(&mut *focus);
            match focus.finish() {
                Outcome::Chain(op) => focus = op,
                _ => break,
            }
        };
        apply(enzui_core::focus::focus_and_reveal_id::<()>(Id::new(
            "decline",
        )));
        if accept {
            apply(Box::new(enzui_core::focus::focus_next_wrapping::<()>()));
        }
        ui.tap_key(Named::Space);
        let decisions: Vec<_> = ui
            .into_messages()
            .filter_map(|m| {
                if let Msg::Decide(i, v) = m {
                    Some((i, v))
                } else {
                    None
                }
            })
            .collect();
        assert_eq!(decisions, vec![(id, accept)]);
    }
}
include!("render_tests.rs");

#[test]
fn activate_search_row_anywhere_and_by_keyboard() {
    use iced::{
        Event,
        advanced::widget::{Operation, operation::Outcome},
        mouse::{Button, Event as Mouse},
    };
    for hit in 0..4 {
        let mut a = init(hit % 2 == 1, None);
        london_map(&mut a);
        a.view.size = app::MIN;
        a.fullscreen = true;
        a.start = Some(LONDON);
        mock_results(&mut a);
        let pos = a.list.as_ref().unwrap().items[0].pos.unwrap();
        let mut ui =
            iced_test::Simulator::with_size(Default::default(), a.view.size, view::root(&a));
        ui.draw(&a.theme());
        let entry = Id::new("item-0");
        let b = ui.find(entry.clone()).unwrap().bounds();
        assert!(b.width > 235. && b.height >= 44.);
        if hit < 2 {
            ui.point_at(Point::new(
                if hit == 0 {
                    b.x + 9.
                } else {
                    b.x + b.width - 9.
                },
                b.center().y,
            ));
            ui.simulate([
                Event::Mouse(Mouse::ButtonPressed(Button::Left)),
                Event::Mouse(Mouse::ButtonReleased(Button::Left)),
            ]);
        } else {
            let mut op: Box<dyn Operation> = enzui_core::focus::focus_and_reveal_id::<()>(entry);
            loop {
                ui.operate(&mut *op);
                match op.finish() {
                    Outcome::Chain(next) => op = next,
                    _ => break,
                }
            }
            ui.tap_key(if hit == 2 { Named::Enter } else { Named::Space });
        }
        let msg: Vec<_> = ui.into_messages().collect();
        assert_eq!(
            msg.iter().filter(|m| matches!(m, Msg::Choose(0))).count(),
            1,
            "activation {hit}"
        );
        for m in msg {
            send(&mut a, m)
        }
        assert_eq!(
            (a.panel, a.z(), a.view.center, a.start, a.anchor),
            (Panel::Map, 16, pos, Some(LONDON), Some(pos))
        );
        assert!(
            a.fullscreen
                && a.opened
                && a.online
                && a.query.is_empty()
                && a.list.is_none()
                && a.selected.as_ref().is_some_and(|p| p.pos == Some(pos))
        );
        send(&mut a, Msg::Key(Key::Named(Named::ArrowRight), false));
        assert_ne!(a.view.center, pos);
        send(&mut a, Msg::Key(Key::Character("0".into()), false));
        assert_eq!(a.view.center, pos);
    }
}
#[test]
fn compact_shortcuts_scroll_and_restore_navigation() {
    use iced::advanced::widget::{Operation, operation::Outcome};
    for dark in [false, true] {
        let _scope = enzui_core::widget_runtime::WidgetRuntimeScope::new();
        let mut a = init(dark, None);
        london_map(&mut a);
        a.view.size = app::MIN;
        seed_one(&mut a);
        send(&mut a, Msg::Key(Key::Named(Named::F1), false));
        assert_eq!(a.panel, Panel::Shortcuts);
        let mut ui =
            iced_test::Simulator::with_size(Default::default(), a.view.size, view::root(&a));
        ui.draw(&a.theme());
        let sheet = probe(&mut ui, "place-sheet");
        assert!(sheet.is_overflowing_y() && !sheet.is_overflowing_x());
        let credit = ui.find(Id::new("osm")).unwrap().bounds();
        let close = ui.find(Id::new("hide")).unwrap().bounds();
        let mut op: Box<dyn Operation> =
            enzui_core::focus::focus_and_reveal_id::<()>(Id::new("hide"));
        loop {
            ui.operate(&mut *op);
            match op.finish() {
                Outcome::Chain(next) => op = next,
                _ => break,
            }
        }
        ui.point_at(sheet.bounds.center());
        ui.tap_key(Named::End);
        ui.draw(&a.theme());
        assert!(probe(&mut ui, "place-sheet").translation.y > 0.);
        assert_eq!(ui.find(Id::new("osm")).unwrap().bounds(), credit);
        assert_eq!(ui.find(Id::new("hide")).unwrap().bounds(), close);
        ui.tap_key(Named::Home);
        ui.draw(&a.theme());
        assert_eq!(probe(&mut ui, "place-sheet").translation.y, 0.);
        drop(ui);
        send(&mut a, Msg::Key(Key::Named(Named::Escape), false));
        assert_eq!(a.panel, Panel::Map);
        send(&mut a, Msg::Key(Key::Character("f".into()), true));
        assert_eq!(a.panel, Panel::Find);
        send(&mut a, Msg::Key(Key::Character("l".into()), true));
        assert_eq!(a.panel, Panel::Layers);
    }
}
#[test]
fn preview_crop_quadrants_share_a_single_source_origin() {
    for d in 1..=net::PARENT_DEPTH {
        for x in 0..(1 << d) {
            for y in 0..(1 << d) {
                let k = Tile { x, y, z: d + 1 };
                let p = Point::new((x * 256) as f32 - 79., (y * 256) as f32 + 111.);
                let rect = map::parent_rect(k, p, d);
                assert_eq!(rect.position(), Point::new(-79., 111.));
                assert_eq!(rect.width, 256. * (1 << d) as f32);
                assert_eq!(rect.width, rect.height);
            }
        }
    }
}
#[test]
fn startup_permissions_restore_without_implicit_consent() {
    for (online, tiles, disabled) in [
        (false, true, false),
        (true, false, false),
        (true, true, true),
        (true, true, false),
    ] {
        let tmp = tempfile::tempdir().unwrap();
        let mut a = init(false, None);
        a.live = true;
        a.restoring = true;
        a.disabled = disabled;
        send(&mut a, Msg::Tiles(true));
        assert!(!a.opened);
        let mut prefs = crate::prefs::Journal::missing();
        prefs.latest = crate::prefs::State {
            center: LONDON,
            zoom: 15,
            online,
            tiles,
        };
        send(
            &mut a,
            Msg::CacheReady(
                prefs,
                Some(net::Disk::open(&tmp.path().join("tiles")).unwrap()),
            ),
        );
        assert_eq!(
            (a.online, a.opened, a.view.z, a.disabled, a.anchor),
            (online, tiles, 15, disabled, Some(LONDON))
        );
        assert_eq!(a.tiles.busy(), tiles && !disabled);
        assert_eq!(a.tiles.downloads, 0);
        send(&mut a, Msg::Focused(false));
        assert!(!a.tiles.busy());
    }
}
fn write_view(a: &mut Maps, force_close: bool) {
    use iced::futures::StreamExt;
    use iced_test::runtime::{Action, task};
    let command = if force_close {
        a.update(Msg::Close)
    } else {
        a.journal.flush(Some(1))
    };
    let mut events = task::into_stream(command).expect("persistence task");
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build()
        .unwrap();
    runtime.block_on(async {
        let event = events.next().await.unwrap();
        if force_close {
            assert!(matches!(event, Action::Exit))
        } else {
            assert!(matches!(event, Action::Output(Msg::Saved(1, true))))
        }
    });
}
fn reopen(a: &mut Maps, dir: PathBuf, first: crate::prefs::State) {
    a.restoring = true;
    let prefs = crate::prefs::Journal::open(dir, first).unwrap();
    send(a, Msg::CacheReady(prefs, None));
    assert!(!a.restoring && !a.journal.failed)
}
#[test]
fn native_persistence_tasks_flush_on_idle_and_immediate_close() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("app-state");
    let fallback = crate::prefs::State::first([None, None, Some("hu_HU".into())]);
    let world = crate::prefs::State::first([None, None, None]);
    let mut a = init(false, None);
    reopen(&mut a, dir.clone(), fallback);
    assert_eq!(a.view.center, fallback.center);
    send(&mut a, Msg::Zoom(1, None));
    write_view(&mut a, false);
    let at = a.view.center;
    let z = a.z();
    drop(a);
    let mut a = init(true, None);
    reopen(&mut a, dir.clone(), world);
    assert_eq!((a.view.center, a.z()), (at, z));
    send(&mut a, Msg::Tiles(true));
    send(&mut a, Msg::Pause);
    for _ in 0..25 {
        send(&mut a, Msg::Pan(3., -1.));
    }
    let at = a.view.center;
    write_view(&mut a, true);
    drop(a);
    let mut b = init(true, None);
    reopen(&mut b, dir, world);
    assert!(b.view.center.distance(at) < 0.001);
    assert_eq!(b.z(), z);
    assert!(b.opened && !b.online);
    assert!(b.tiles.downloads == 0 && !b.tiles.busy());
}

fn seed_one(a: &mut Maps) {
    let t = a.view.needed()[0];
    a.tiles.qa_seed(
        t,
        iced::widget::image::Handle::from_rgba(256, 256, vec![240; 256 * 256 * 4]),
    );
}
include!("sheet_gallery.rs");

#[test]
fn sheets_share_insets_and_the_corner_target() {
    for (size, dark) in [
        (app::MIN, false),
        (app::MIN, true),
        (app::SIZE, false),
        (Size::new(955., 600.), true),
    ] {
        let mut a = init(dark, None);
        a.view.size = size;
        london_map(&mut a);
        seed_one(&mut a);
        mock_results(&mut a);
        a.selected = Some(a.list.as_ref().unwrap().items[0].clone());
        a.start = Some(LONDON);
        for sheet in [
            Panel::Find,
            Panel::Layers,
            Panel::Results,
            Panel::Detail,
            Panel::Route,
            Panel::About,
            Panel::Shortcuts,
        ] {
            a.panel = sheet;
            let mut ui = iced_test::Simulator::with_size(Default::default(), size, view::root(&a));
            let shell = ui.find(Id::new("sheet-shell")).unwrap().bounds();
            let body = ui.find(Id::new("sheet-body")).unwrap().bounds();
            let b = ui.find(Id::new("hide")).unwrap().bounds();
            let x = shell.x + shell.width;
            assert!(
                ((body.x - shell.x) - (x - body.x - body.width)).abs() < 0.2,
                "{sheet:?}"
            );
            assert_eq!(b.center(), Point::new(x - 18., shell.y + 18.));
            assert!(b.width >= 30. && b.height >= 30. && b.y + b.height < body.y);
            if sheet == Panel::Find {
                for field in ["search-frame", "item-0"] {
                    let rect = ui.find(Id::new(field)).unwrap().bounds();
                    assert_eq!((rect.x, rect.width), (body.x, body.width));
                }
            }
            assert!(shell.y + shell.height < ui.find(Id::new("osm")).unwrap().bounds().y);
            ui.click(Id::new("hide")).unwrap();
            let messages = ui.into_messages().collect::<Vec<_>>();
            assert_eq!(
                messages.iter().filter(|m| matches!(m, Msg::Hide)).count(),
                1
            );
            for m in messages {
                send(&mut a, m)
            }
            assert_eq!(a.panel, Panel::Map);
        }
    }
}
#[test]
fn source_follows_coverage_not_download_permission() {
    let mut a = init(false, None);
    assert!(!credit::osm_visible(&a));
    click(&mut a, "earth");
    assert_eq!(a.panel, Panel::About);
    click(&mut a, "hide");
    seed_one(&mut a);
    assert!(credit::osm_visible(&a)); // mixed with local overview
    london_map(&mut a);
    assert!(!credit::osm_visible(&a));
    mock_results(&mut a);
    assert!(credit::osm_visible(&a));
    a.list = None;
    seed_one(&mut a);
    for step in [1, -2] {
        a.view.zoom(step, a.view.middle());
        assert!(
            a.view
                .needed()
                .iter()
                .all(|k| !a.tiles.images.contains_key(k))
        );
        assert!(credit::osm_visible(&a)); // parent crop, then child preview
    }
    send(&mut a, Msg::Pause);
    click(&mut a, "osm");
    assert!(a.panel == Panel::About && !a.online && !a.tiles.busy());
    a.view.center.lon = 90.;
    assert!(!credit::osm_visible(&a));
}
#[test]
fn expiry_does_not_restart_stopped_or_unfocused_tile_work() {
    for stop in [true, false] {
        let tmp = tempfile::tempdir().unwrap();
        let mut a = init(false, Some(tmp.path().join("tiles")));
        a.live = true;
        london_map(&mut a);
        let expiry = std::time::SystemTime::now() + Duration::from_millis(30);
        for k in a.view.needed() {
            a.tiles.qa_expiry(k, expiry);
        }
        if stop {
            send(&mut a, Msg::Tiles(false));
            assert!(!a.opened);
        } else {
            send(&mut a, Msg::Focused(false));
        }
        assert!(!a.tiles.busy());
        std::thread::sleep(Duration::from_millis(45));
        send(&mut a, Msg::Tick);
        assert!(
            !a.tiles.busy(),
            "expiry restarted work after {}",
            if stop {
                "Stop map downloads"
            } else {
                "losing focus"
            }
        );
        assert_eq!(a.tiles.downloads, 0);
        if stop {
            send(&mut a, Msg::Tiles(true));
        } else {
            send(&mut a, Msg::Focused(true));
        }
        assert!(a.tiles.busy(), "resuming must revalidate expired tiles");
    }
}

#[test]
fn keyboard_close_and_text_link_activation() {
    use iced::{
        Event,
        mouse::{Button, Event as Mouse},
    };
    for (id, key) in [
        ("hide", Some(Named::Space)),
        ("osm", Some(Named::Enter)),
        ("osm", None),
    ] {
        let mut a = init(key.is_some(), None);
        a.view.size = app::MIN;
        london_map(&mut a);
        seed_one(&mut a);
        send(&mut a, Msg::Shortcuts);
        let mut ui =
            iced_test::Simulator::with_size(Default::default(), a.view.size, view::root(&a));
        ui.draw(&a.theme());
        let bounds = ui.find(Id::new(id)).unwrap().bounds();
        assert!(bounds.height >= 24.);
        if let Some(key) = key {
            let mut apply = |mut op: Box<dyn Operation>| loop {
                ui.operate(&mut *op);
                match op.finish() {
                    Outcome::Chain(next) => op = next,
                    _ => break,
                }
            };
            apply(enzui_core::focus::focus_and_reveal_id::<()>(Id::new(
                "hide",
            )));
            if id == "osm" {
                apply(Box::new(enzui_core::focus::focus_next_wrapping::<()>()));
            }
            ui.tap_key(key);
        } else {
            ui.point_at(Point::new(bounds.center().x, bounds.y + 1.));
            ui.simulate([
                Event::Mouse(Mouse::ButtonPressed(Button::Left)),
                Event::Mouse(Mouse::ButtonReleased(Button::Left)),
            ]);
        }
        let m = ui.into_messages().collect::<Vec<_>>();
        assert_eq!(
            m.iter()
                .filter(|m| match m {
                    Msg::Hide => id == "hide",
                    Msg::Source(true) => id == "osm",
                    _ => false,
                })
                .count(),
            1,
            "{id} {key:?}"
        );
        assert!(
            !m.iter()
                .any(|m| matches!(m, Msg::Tap(_) | Msg::Zoom(..) | Msg::Pan(..)))
        );
    }
}
