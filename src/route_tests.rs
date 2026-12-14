fn draw_route(a: &mut Maps, n: usize) {
    let pts = (0..n)
        .map(|i| {
            let t = i as f32 / (n - 1) as f32;
            a.view.here(Point::new(
                a.view.size.width * (0.14 + 0.63 * t),
                a.view.size.height * (0.71 - 0.47 * t + 0.035 * (t * 29.).sin()),
            ))
        })
        .collect::<Vec<_>>();
    a.start = Some(pts[0]);
    a.selected = Some(Item {
        pos: pts.last().copied(),
        legs: vec![
            data::Leg {
                line: pts[..n / 3 + 1].to_vec(),
                walking: true,
                text: "Walk".into(),
            },
            data::Leg {
                line: pts[n / 3..].to_vec(),
                walking: false,
                text: "Ride".into(),
            },
        ],
        ..Item::default()
    });
    a.list = Some(data::List {
        query: Query::at(Kind::Journey, LONDON),
        at: a.at,
        items: vec![a.selected.clone().unwrap()],
    });
}

#[test]
fn resized_journey_respects_controls_until_manual_navigation() {
    let mut clear = true;
    for dark in [false, true] {
        let mut a = init(dark, None);
        london_map(&mut a);
        send(&mut a, Msg::Resize(Size::new(830., 720.)));
        draw_route(&mut a, 120);
        send(&mut a, Msg::Choose(0));
        send(&mut a, Msg::Hide);
        send(&mut a, Msg::Resize(app::MIN));
        let dest = a.view.screen(a.selected.as_ref().unwrap().pos.unwrap());
        let src = a.view.screen(a.start.unwrap());
        clear &= dest.y - 31. >= 56.
            && dest.x + 15. <= a.view.size.width - 52.
            && src.x >= 12.
            && src.y + 12. < a.view.size.height - 110.;
        seed_one(&mut a);
        visible(&a, &["osm", "tfl", "plus", "find", "results"]);
        for manual in [Msg::Pan(-63., 17.), Msg::Zoom(1, None), Msg::Recenter] {
            send(&mut a, Msg::Choose(0));
            send(&mut a, Msg::Hide);
            send(&mut a, manual);
            let fixed = (a.view.center, a.view.z);
            send(&mut a, Msg::Resize(app::SIZE));
            send(&mut a, Msg::Resize(app::MIN));
            assert_eq!((a.view.center, a.view.z), fixed);
        }
    }
    assert!(
        clear,
        "route endpoints hidden behind the map controls or outside the viewport"
    );
}

#[test]
fn route_pin_reopens_the_visible_alternative_without_reframing() {
    let mut a = init(false, None);
    london_map(&mut a);
    draw_route(&mut a, 30);
    let choices = &mut a.list.as_mut().unwrap().items;
    let mut other = choices[0].clone();
    other.name = "Later journey".into();
    choices.push(other);
    send(&mut a, Msg::Choose(1));
    send(&mut a, Msg::Hide);
    send(&mut a, Msg::Pan(-24., 21.));
    let original = (a.view.center, a.z());
    let p = a.view.screen(a.selected.as_ref().unwrap().pos.unwrap());
    send(&mut a, Msg::Tap(Point::new(p.x, p.y - 16.)));
    assert_eq!(a.panel, Panel::Detail);
    assert_eq!(a.selected.as_ref().unwrap().name, "Later journey");
    assert_eq!((a.view.center, a.z()), original);
    assert!(a.request.is_none());
}
