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
    v.pan(0., -1.0e9);
    v.settle();
    let south = Coord {
        lat: -geo::EDGE,
        lon: 0.,
    };
    assert!(v.screen(south).y >= v.size.height - 0.5);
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
include!("route_tests.rs");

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
            asked: tiles,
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
