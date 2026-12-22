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

