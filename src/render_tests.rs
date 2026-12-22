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
