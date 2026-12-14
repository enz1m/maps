fn frame(a: &Maps, name: &str) {
    let Some(folder) = std::env::var_os("MAPS_CAPTURES") else {
        return;
    };
    let path = PathBuf::from(folder);
    assert!(path.is_absolute() && path.is_dir());
    let _scope = enzui_core::widget_runtime::WidgetRuntimeScope::new();
    let mut ui = iced_test::Simulator::with_size(Default::default(), a.view.size, view::root(a));
    ui.simulate([iced::Event::Window(iced::window::Event::RedrawRequested(
        Instant::now() - Duration::from_secs(4),
    ))]);
    assert!(
        ui.snapshot(&a.theme())
            .unwrap()
            .matches_image(path.join(name))
            .unwrap()
    );
}
fn paint(v: View, t: Tile) -> iced::widget::image::Handle {
    let (xc, yc) = v.center.pixel(v.z);
    let mut pix = Vec::new();
    for sy in 0..256 {
        for sx in 0..256 {
            let scale = 2_f64.powi(i32::from(v.z) - 16);
            let x = ((f64::from(t.x * 256 + sx) - xc) / scale).floor() as i32;
            let y = ((f64::from(t.y * 256 + sy) - yc) / scale).floor() as i32;
            let u = x + ((y as f32 * 0.271) as i32);
            let w = y - ((x as f32 * 0.271) as i32);
            let (i, j) = (u.div_euclid(72), w.div_euclid(55));
            let (dx, dy) = (u.rem_euclid(72), w.rem_euclid(55));
            let d = (y as f32 - 104. * (x as f32 * 0.0092).sin() + 35.).abs();
            let road = (y as f32 + 0.39 * x as f32 - 115.).abs();
            let mut rgb = if (i * 3 - j * 2).rem_euclid(7) == 0 {
                [178, 218, 169]
            } else if dx > 11 && dy > 11 && dx < 65 && dy < 47 && dx % 24 > 4 && dy % 26 > 3 {
                [218, 208, 197]
            } else {
                [239, 235, 225]
            };
            if dx < 8 || dy < 7 {
                rgb = [255, 255, 255]
            }
            if d < 32. {
                rgb = [174, 212, 179]
            }
            if d < 26. {
                rgb = [146, 201, 223]
            }
            if (u - 143).abs() < 6 || (u + 144).abs() < 6 {
                rgb = [255, 255, 255]
            }
            if road < 8. {
                rgb = [252, 250, 231]
            }
            if road < 5. {
                rgb = [247, 198, 122]
            }
            if v.z == 17 && rgb == [218, 208, 197] && (sx % 15 == 1 || sy % 21 == 1) {
                rgb = [202, 193, 182]
            }
            pix.extend_from_slice(&rgb);
            pix.push(255);
        }
    }
    iced::widget::image::Handle::from_rgba(256, 256, pix)
}
fn fill(a: &mut Maps) {
    for k in a.view.needed() {
        let h = paint(a.view, k);
        a.tiles.qa_seed(k, h);
    }
}
fn mock_results(a: &mut Maps) {
    send(a, Msg::Find);
    send(a, Msg::Query("Oslo".into()));
    let mut q = Query::at(Kind::Search, a.view.center);
    q.input = "Oslo".into();
    a.list = Some(data::List {
        query: q,
        at: now(),
        items: vec![
            Item {
                name: "Oslo".into(),
                brief: "City · Norway".into(),
                pos: Some(Coord {
                    lat: 59.9139,
                    lon: 10.7522,
                }),
                ..Item::default()
            },
            Item {
                name: "Oslo Central Station".into(),
                brief: "Station · Oslo, Norway".into(),
                pos: Some(Coord {
                    lat: 59.91,
                    lon: 10.75,
                }),
                ..Item::default()
            },
            Item {
                name: "Oslo Opera House".into(),
                brief: "Theatre · Oslo, Norway".into(),
                pos: Some(Coord {
                    lat: 59.90,
                    lon: 10.74,
                }),
                ..Item::default()
            },
        ],
    });
}
#[test]
#[ignore = "uses MAPS_CAPTURES, offscreen only"]
fn gallery() {
    if std::env::var_os("MAPS_CAPTURES").is_none() {
        return;
    }
    let t = tempfile::tempdir().unwrap();
    for (dark, theme) in [(false, "light"), (true, "dark")] {
        let mut a = init(dark, Some(t.path().join("tiles")));
        let dir = t.path().join(theme);
        let empty = crate::prefs::State::first([None, None, None]);
        reopen(&mut a, dir.clone(), empty);
        frame(&a, &format!("first-{theme}"));
        if !dark {
            send(&mut a, Msg::About);
            frame(&a, "sources");
            send(&mut a, Msg::Hide);
        }
        let saved = a.view;
        let sample = crate::prefs::State::first([None, None, Some("hu_HU.UTF-8".into())]);
        a.view.center = sample.center;
        a.view.z = sample.zoom;
        frame(&a, &format!("region-{theme}"));
        a.view = saved;
        london_map(&mut a);
        fill(&mut a);
        frame(&a, &format!("board-{theme}"));
        send(&mut a, Msg::Menu);
        frame(&a, &format!("menu-{theme}"));
        send(&mut a, Msg::Dismiss);
        mock_results(&mut a);
        frame(&a, &format!("results-{theme}"));
        if !dark {
            let folder = PathBuf::from(std::env::var_os("MAPS_CAPTURES").unwrap());
            let mut ui =
                iced_test::Simulator::with_size(Default::default(), a.view.size, view::root(&a));
            ui.draw(&a.theme());
            let ctr = ui.find(Id::new("submit")).unwrap().bounds().center();
            ui.point_at(ctr);
            ui.simulate([iced::Event::Mouse(iced::mouse::Event::CursorMoved {
                position: ctr,
            })]);
            ui.simulate([iced::Event::Window(iced::window::Event::RedrawRequested(
                Instant::now() + Duration::from_millis(300),
            ))]);
            assert!(
                ui.snapshot(&a.theme())
                    .unwrap()
                    .matches_image(folder.join("hover"))
                    .unwrap()
            );
        }
        click(&mut a, "item-0");
        println!(
            "{theme} after selection: {:?} zoom {} map controls {}",
            a.panel,
            a.z(),
            a.panel == Panel::Map
        );
        a.tiles = net::Tiles::new(Some(t.path().join("tiles")));
        fill(&mut a);
        frame(&a, &format!("jump-{theme}"));
        send(&mut a, Msg::Hide);
        send(&mut a, Msg::Shortcuts);
        frame(&a, &format!("help-{theme}"));
        send(&mut a, Msg::Resize(app::MIN));
        frame(&a, &format!("help-small-{theme}"));
        send(&mut a, Msg::Hide);
        frame(&a, &format!("small-{theme}"));
        send(&mut a, Msg::Resize(app::SIZE));
        a.live = true;
        a.tiles.set(a.view);
        send(&mut a, Msg::Zoom(1, None));
        assert_eq!(a.tiles.downloads, 0);
        println!(
            "{theme} zoom: {} exact / {} needed",
            a.tiles.images.len(),
            a.view.needed().len()
        );
        let all = a.view.needed();
        let ready = all
            .iter()
            .filter(|k| {
                net::ancestor(**k, 1).is_some_and(|parent| a.tiles.preview(parent).is_some())
            })
            .count();
        println!("parent coverage: {ready}/{}", all.len());
        assert_eq!(ready, all.len());
        frame(&a, &format!("zoom-{theme}"));
        if !dark {
            for &k in all.iter().take(all.len() / 2) {
                a.tiles.qa_seed(k, paint(a.view, k));
            }
            frame(&a, "refining");
            fill(&mut a);
            a.tiles.pause();
            a.tiles.set(a.view);
            frame(&a, "refined");
            send(&mut a, Msg::Resize(Size::new(955., 600.)));
            fill(&mut a);
            frame(&a, "wide");
            send(&mut a, Msg::Pause);
            frame(&a, "paused");
            let saved = a.view.center;
            write_view(&mut a, true);
            drop(a);
            a = init(false, None);
            reopen(&mut a, dir, empty);
            assert!(a.view.center.distance(saved) < 0.001 && !a.online);
            fill(&mut a);
            frame(&a, "restored");
        }
        a.live = false;
    }
}
