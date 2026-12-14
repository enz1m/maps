use iced::advanced::widget::{Operation, operation::Outcome};

fn probe_sheet(a: &Maps, name: &str, mode: &str) {
    let _scope = enzui_core::widget_runtime::WidgetRuntimeScope::new();
    let mut ui = iced_test::Simulator::with_size(Default::default(), a.view.size, view::root(a));
    let theme = a.theme();
    ui.simulate([iced::Event::Window(iced::window::Event::RedrawRequested(
        Instant::now() - Duration::from_secs(1),
    ))]);
    ui.draw(&theme);
    let now = Instant::now();
    let red = |delta| {
        iced::Event::Window(iced::window::Event::RedrawRequested(
            now + Duration::from_millis(delta),
        ))
    };
    let mut metrics = serde_json::Map::new();
    for id in [
        "place-sheet",
        "sheet-body",
        "sheet-shell",
        "query",
        "search-frame",
        "submit",
        "hide",
        "back",
        "item-0",
        "osm",
        "tfl",
        "earth",
        "transit",
        "shops",
        "food",
        "route",
        "plan",
        "start",
        "clear-start",
        "accept-pin",
        "decline",
    ] {
        if let Ok(m) = ui.find(Id::from(id.to_owned())) {
            let r = m.bounds();
            metrics.insert(
                id.to_string(),
                serde_json::json!([r.x, r.y, r.width, r.height]),
            );
        }
    }
    println!("geometry {name} {}", serde_json::Value::Object(metrics));
    if let Some(id) = mode.strip_prefix("hover:") {
        let ctr = ui.find(Id::from(id.to_owned())).unwrap().bounds().center();
        ui.point_at(ctr);
        ui.simulate([
            iced::Event::Mouse(iced::mouse::Event::CursorMoved { position: ctr }),
            red(10),
            red(420),
        ]);
    }
    if let Some(id) = mode.strip_prefix("focus:") {
        let mut op: Box<dyn Operation> =
            enzui_core::focus::focus_and_reveal_id::<()>(Id::from(id.to_owned()));
        loop {
            ui.operate(&mut *op);
            match op.finish() {
                Outcome::Chain(next) => op = next,
                _ => break,
            }
        }
        ui.simulate([red(10), red(410)]);
    }
    if mode == "scroll" {
        let r = ui.find(Id::new("place-sheet")).unwrap().bounds();
        let p = Point::new(r.x + r.width - 4., r.center().y);
        ui.point_at(p);
        ui.simulate([
            iced::Event::Mouse(iced::mouse::Event::CursorMoved { position: p }),
            red(10),
            red(380),
        ]);
        ui.tap_key(Named::End);
        ui.simulate([red(430)]);
    }
    let p = PathBuf::from(std::env::var_os("MAPS_CAPTURES").unwrap());
    assert!(p.is_absolute() && p.is_dir());
    assert!(
        ui.snapshot(&theme)
            .unwrap()
            .matches_image(p.join(name))
            .unwrap()
    );
}
fn noisy(a: &mut Maps) {
    for k in a.view.needed() {
        let mut pix = Vec::with_capacity(256 * 256 * 4);
        for y in 0..256 {
            for x in 0..256 {
                let b = if ((x / 12 + y / 6) % 2) == 1 {
                    [30, 36, 44, 255]
                } else {
                    [243, 246, 248, 255]
                };
                pix.extend_from_slice(&b);
            }
        }
        a.tiles
            .qa_seed(k, iced::widget::image::Handle::from_rgba(256, 256, pix))
    }
}
#[test]
#[ignore = "native sheet comparison"]
fn sheet_gallery() {
    let t = tempfile::tempdir().unwrap();
    for (dark, size, title) in [
        (false, app::SIZE, "search"),
        (true, app::MIN, "narrow"),
        (false, Size::new(955., 600.), "wide"),
    ] {
        let mut a = init(dark, None);
        a.view.size = size;
        london_map(&mut a);
        fill(&mut a);
        mock_results(&mut a);
        probe_sheet(&a, title, "");
        if title == "search" {
            probe_sheet(&a, "x-hover", "hover:hide");
            send(&mut a, Msg::Layers);
            probe_sheet(&a, "layers", "");
            send(&mut a, Msg::Hide);
            probe_sheet(&a, "credit-hover", "hover:osm");
            noisy(&mut a);
            probe_sheet(&a, "pattern", "");
            for k in a.view.needed() {
                a.tiles.qa_seed(
                    k,
                    iced::widget::image::Handle::from_rgba(
                        256,
                        256,
                        [27, 34, 40, 255].repeat(256 * 256),
                    ),
                );
            }
            probe_sheet(&a, "ink", "");
        } else if dark {
            probe_sheet(&a, "x-focus", "focus:hide");
            send(&mut a, Msg::Hide);
            probe_sheet(&a, "credit-focus", "focus:osm");
            send(&mut a, Msg::Shortcuts);
            probe_sheet(&a, "help", "");
            probe_sheet(&a, "help-end", "scroll");
            send(&mut a, Msg::Hide);
            a.selected = Some(Item {
                name: "Long example station near the riverside entrance".into(),
                brief: "Accessible entrance, connections and local services".into(),
                detail: concat!(
                    "An intentionally long description for checking text ",
                    "wrapping, the close target and the right edge of a narrow sheet."
                )
                .into(),
                pos: Some(LONDON),
                ..Default::default()
            });
            a.panel = Panel::Detail;
            probe_sheet(&a, "detail", "");
            a.start = Some(Coord {
                lat: 51.5000,
                lon: -0.1310,
            });
            a.panel = Panel::Route;
            probe_sheet(&a, "route", "");
            a.selected = None;
            a.start = None;
            a.list = Some(data::List {
                query: Query::at(Kind::Stops, LONDON),
                at: 1797165765,
                items: (1..=12)
                    .map(|i| Item {
                        name: format!("Station {i}"),
                        brief: "Bus · 150 m".into(),
                        ..Default::default()
                    })
                    .collect(),
            });
            a.at = 1797165765;
            a.panel = Panel::Results;
            probe_sheet(&a, "transit", "");
            a.online = false;
            probe_sheet(&a, "paused", "");
            send(&mut a, Msg::About);
            probe_sheet(&a, "paused-sources", "");
        }
    }
    let mut a = init(false, None);
    reopen(
        &mut a,
        t.path().join("settings"),
        crate::prefs::State::first([None, None, None]),
    );
    probe_sheet(&a, "world", "");
    send(&mut a, Msg::About);
    probe_sheet(&a, "sources", "");
    send(&mut a, Msg::Hide);
    a.opened = true;
    let k = a.view.needed()[0];
    a.tiles.qa_seed(k, paint(a.view, k));
    probe_sheet(&a, "mixed", "");
}
