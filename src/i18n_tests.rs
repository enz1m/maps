use crate::i18n::*;
use enzui_core::localization::{Arguments, CatalogBuilder, Localizer};
use std::collections::BTreeSet;
use std::time::{Duration, Instant};

fn keys(source: &str) -> BTreeSet<&str> {
    source
        .lines()
        .filter(|line| line.starts_with("maps-"))
        .filter_map(|line| line.split_once('=').map(|(key, _)| key.trim()))
        .collect()
}

fn arguments(source: &str) -> BTreeSet<&str> {
    source
        .split("$")
        .skip(1)
        .filter_map(|tail| {
            tail.split(|character: char| !(character.is_ascii_alphanumeric() || character == '_'))
                .next()
        })
        .collect()
}

fn german() -> Localizer {
    let localizer = from_environment();
    localizer.select(vec!["de-DE".parse().expect("German locale")]);
    localizer
}

#[test]
fn every_catalog_has_the_complete_english_messages_and_arguments() {
    let expected_keys = keys(CATALOGS[0].1);
    let expected_arguments = arguments(CATALOGS[0].1);
    assert_eq!(expected_keys.len(), 157);
    for (locale, source) in CATALOGS {
        let mut builder = CatalogBuilder::new();
        builder
            .add_resource(locale, source)
            .unwrap_or_else(|error| panic!("{locale}: {error}"));
        let localizer = Localizer::new(
            builder.build(),
            vec![locale.parse().expect("catalog locale")],
            Default::default(),
        );
        assert_eq!(keys(source), expected_keys, "{locale} message coverage");
        assert_eq!(
            arguments(source),
            expected_arguments,
            "{locale} argument coverage"
        );
        for key in &expected_keys {
            let arguments = Arguments::from_iter(arguments(source).into_iter().map(|name| {
                (
                    name.to_owned(),
                    enzui_core::localization::Value::from("sample"),
                )
            }));
            let value = localizer.resolve(key, Some(&arguments));
            assert!(
                value.errors.is_empty(),
                "{locale}/{key}: {:?}",
                value.errors
            );
            assert_ne!(value.value, *key, "{locale}: unresolved {key}");
            assert!(!value.value.is_empty(), "{locale}: empty {key}");
        }
    }
}

#[test]
fn german_scope_resolves_labels_errors_and_parameterized_text() {
    german().scope(|| {
        assert_eq!(tr("Maps"), "Karten");
        assert_eq!(crate::data::Kind::Food.label(), "Essen und Trinken");
        assert_eq!(
            crate::net::Error::Network.message(),
            "Keine Verbindung. Erneut versuchen, wenn du online bist."
        );
        assert!(
            with("maps-nearby-matches", &[("count", 1usize.into())])
                .contains(" Treffer nahe dem angefragten Mittelpunkt · Photon")
        );
        let resolved = with("maps-nearby-matches", &[("count", "3".into())]);
        assert_eq!(
            resolved.replace(['\u{2068}', '\u{2069}'], ""),
            "3 Treffer nahe dem angefragten Mittelpunkt · Photon"
        );
        assert!(with("maps-show-place", &[("name", "Bakery".into())]).ends_with(" anzeigen"));
        assert_eq!(
            tr("Unknown option. Use enzim-maps --help."),
            "Unbekannte Option. Verwende enzim-maps --help."
        );
        assert!(cli_ready("1").contains("keine Anfragen"));
        assert_eq!(tr("Stop map downloads"), "Kartendownloads stoppen");
        assert_eq!(tr("Open offline"), "Offline öffnen");
        assert_eq!(tr("Europe"), "Europa");
        assert_eq!(tr("Australia"), "Australien");
        assert_eq!(
            with("maps-close-header", &[("header", "Kartenquellen".into())]),
            "\u{2068}Kartenquellen\u{2069} schließen"
        );
        assert_eq!(tr("Shortcuts"), "Tastaturkürzel");
        let legal = tr("London: Powered by TfL Open Data. Contains OS data © Crown copyright and database rights 2016. Geomni UK Map data © and database rights [2019].");
        assert!(legal.starts_with("London: Bereitgestellt von TfL Open Data."));
        assert!(legal.contains("OS-Daten © Crown copyright"));
        assert!(legal.contains("Geomni UK Map-Daten"));
        assert_eq!(
            crate::data::Item::pin(crate::geo::LONDON).name,
            "Gesetzte Stecknadel"
        );
    });
}

#[test]
fn german_worker_resolves_parsed_labels_without_network_access() {
    german().scope(|| {
        let job = crate::net::Job::start(|stop| {
            assert!(!stop.load(std::sync::atomic::Ordering::Acquire));
            let mut query = crate::data::Query::at(crate::data::Kind::Journey, crate::geo::LONDON);
            query.from = Some(crate::geo::Coord {
                lat: 51.501,
                lon: -0.1246,
            });
            let raw = br#"{"journeys":[{"duration":12,"startDateTime":"2026-12-13T05:55:00","arrivalDateTime":"2026-12-13T06:07:00","legs":[{"instruction":{"summary":"Walk"},"mode":{"id":"walking"},"path":{"lineString":"[[51.508,-0.128],[51.501,-0.125]]"}}]}]}"#;
            crate::data::parse(query, raw, 0)
                .and_then(|list| list.items.into_iter().next())
                .map(|item| item.name)
                .ok_or(crate::net::Error::Format)
        })
        .expect("worker");
        let deadline = Instant::now() + Duration::from_secs(5);
        let name = loop {
            if let Some(result) = job.poll() {
                break result.expect("parsed worker result");
            }
            assert!(Instant::now() < deadline, "worker did not finish");
            std::thread::yield_now();
        };
        let plain = name.replace(['\u{2068}', '\u{2069}'], "");
        assert!(plain.starts_with("12 Min."), "{name}");
    });
}

#[test]
fn german_parsing_uses_typed_locality_and_preserves_provider_text() {
    german().scope(|| {
        let mut query = crate::data::Query::at(crate::data::Kind::Search, crate::geo::LONDON);
        query.input = "Example".into();
        let raw = br#"{"type":"FeatureCollection","features":[{"properties":{"name":"Example","osm_value":"city"},"geometry":{"type":"Point","coordinates":[-0.128,51.508]}}]}"#;
        let item = crate::data::parse(query, raw, 0)
            .expect("search result")
            .items
            .remove(0);
        assert!(item.locality);
        assert!(item.brief.starts_with("City"));
    });
}

#[test]
fn rate_limit_messages_follow_the_scoped_locale() {
    german().scope(|| {
        let now = Instant::now();
        let mut rate = crate::net::Rate::default();
        assert!(rate.lookup(now, true).is_ok());
        assert_eq!(
            rate.lookup(now + Duration::from_millis(10), true),
            Err("Zwischen Ortssuchen fünf Sekunden warten.".into())
        );
    });
}
