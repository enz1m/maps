use enzui_core::localization::{self, Arguments, CatalogBuilder, Localizer};

pub(crate) const CATALOGS: [(&str, &str); 11] = [
    ("en-US", include_str!("../assets/locales/en-US.ftl")),
    ("ar", include_str!("../assets/locales/ar.ftl")),
    ("de", include_str!("../assets/locales/de.ftl")),
    ("es", include_str!("../assets/locales/es.ftl")),
    ("fr", include_str!("../assets/locales/fr.ftl")),
    ("hu", include_str!("../assets/locales/hu.ftl")),
    ("it", include_str!("../assets/locales/it.ftl")),
    ("nl", include_str!("../assets/locales/nl.ftl")),
    ("pl", include_str!("../assets/locales/pl.ftl")),
    ("pt-BR", include_str!("../assets/locales/pt-BR.ftl")),
    ("sv", include_str!("../assets/locales/sv.ftl")),
];

pub(crate) fn for_locales(preferred: Vec<localization::Locale>) -> Localizer {
    let mut catalog = CatalogBuilder::new();
    for (locale, source) in CATALOGS {
        catalog
            .add_resource(locale, source)
            .expect("valid embedded Maps catalog");
    }
    Localizer::new(catalog.build(), preferred, localization::Locale::default())
}

pub(crate) fn from_environment() -> Localizer {
    for_locales(localization::preferred_locales())
}

pub(crate) fn tr(source: &str) -> String {
    let key = match source {
        "Maps" => "maps-app-title",
        "Find a place" => "maps-find-place",
        "Explore layers" => "maps-explore-layers",
        "Fullscreen" => "maps-fullscreen",
        "Leave fullscreen" => "maps-leave-fullscreen",
        "Trafalgar Square" => "maps-trafalgar-square",
        "Pause requests" => "maps-pause-requests",
        "Resume requests" => "maps-resume-requests",
        "Sources & controls" => "maps-sources-controls",
        "© OpenStreetMap contributors" => "maps-osm-credit",
        "Powered by TfL Open Data" => "maps-tfl-credit",
        "Open & load tiles" => "maps-open-load-tiles",
        "Only open public places. Tile requests can reveal this area to OpenStreetMap. Tiles are cached here." => {
            "maps-open-pin-online-detail"
        }
        "Open without tiles" => "maps-open-without-tiles",
        "Network tiles are off. Opening this pin won't send a request or resume downloads." => {
            "maps-open-pin-offline-detail"
        }
        "Cancel" => "maps-cancel",
        "Open this pin?" => "maps-open-pin-title",
        "Zoom in" => "maps-zoom-in",
        "Zoom out" => "maps-zoom-out",
        "Return to searched place" => "maps-return-searched-place",
        "Drop a pin at center" => "maps-drop-pin-center",
        "Places & layers" => "maps-places-layers",
        "Older results" => "maps-older-results",
        "Clear start" => "maps-clear-start",
        "Requests paused · Resume" => "maps-requests-paused-resume",
        "Map tiles disabled" => "maps-tiles-disabled",
        "Retry map" => "maps-retry-map",
        "Choose a London destination" => "maps-choose-london-destination",
        "Open London" => "maps-open-london",
        "Explore a place" => "maps-explore-place",
        "Open London or search for a public place. Only the map area you view is requested from OpenStreetMap." => {
            "maps-welcome-detail"
        }
        "Find another place" => "maps-find-another-place",
        "Explore this area" => "maps-explore-area",
        "Results" => "maps-results",
        "Journey details" => "maps-journey-details",
        "Details" => "maps-details",
        "Place details" => "maps-place-details",
        "Plan a trip" => "maps-plan-trip",
        "Back" => "maps-back",
        "Close" => "maps-close",
        "Request this trip again" => "maps-request-trip-again",
        "Refresh TfL results" => "maps-refresh-tfl-results",
        "Checking the source…" => "maps-checking-source",
        "Cancel place search" => "maps-cancel-place-search",
        "Search" => "maps-search",
        "Search for this public place" => "maps-search-public-place",
        "City or landmark" => "maps-city-landmark",
        "Public place name" => "maps-public-place-name",
        "Looking up places…" => "maps-looking-up-places",
        "Enter a public place, not a private address. Search uses the shared Photon demo. Selecting a result loads its OpenStreetMap tiles." => {
            "maps-search-privacy"
        }
        "Nearby uses the map center, rounded to three decimals. Pick a category to request results from Photon." => {
            "maps-nearby-privacy"
        }
        "London only · TfL" => "maps-london-only-tfl",
        "Stops and cycle docks near the rounded center. Tube status covers London." => {
            "maps-london-layers-detail"
        }
        "TfL arrivals, journeys and cycle hire are only available in London." => {
            "maps-tfl-london-only"
        }
        "Arrivals" => "maps-kind-arrivals",
        "Route here" => "maps-route-here",
        "Set as start" => "maps-set-as-start",
        "London · Bus, Tube or walking" => "maps-london-route-modes",
        "Check journeys" => "maps-check-journeys",
        "Places & public transport" => "maps-places-public-transport",
        "OpenStreetMap tiles and Photon search use OSM data, ODbL. No automatic GPS or IP location. Search and layers run only when requested. Photon is a shared demo for occasional use. Visible tiles are cached privately for seven days." => {
            "maps-about-sources"
        }
        "London: Powered by TfL Open Data. Contains OS data © Crown copyright and database rights 2016. Geomni UK Map data © and database rights [2019]." => {
            "maps-about-tfl-legal"
        }
        "Nearby lists are samples. TfL times are local to London. Status, arrivals, cycle counts and journeys are snapshots, not live navigation." => {
            "maps-about-snapshots"
        }
        "TfL licence terms" => "maps-tfl-licence-terms",
        "Keyboard" => "maps-keyboard",
        "No results yet." => "maps-no-results-yet",
        "No matching results were returned." => "maps-no-matching-results",
        "Expired" => "maps-expired",
        "Show details" => "maps-show-details",
        "Shops" => "maps-kind-shops",
        "Food & drink" => "maps-kind-food",
        "Essentials" => "maps-kind-services",
        "Public transport" => "maps-kind-transit",
        "Culture" => "maps-kind-culture",
        "Bus & Tube stops" => "maps-kind-stops",
        "Cycle hire" => "maps-kind-bikes",
        "Tube status" => "maps-kind-lines",
        "Journeys" => "maps-kind-journeys",
        "Dropped pin" => "maps-dropped-pin",
        "Place" => "maps-place-fallback",
        "Station unavailable" => "maps-station-unavailable",
        "Destination unknown" => "maps-destination-unknown",
        "Walk" => "maps-walk",
        "London local time · planned, not turn-by-turn" => "maps-trip-local-time",
        "Tube" => "maps-tube",
        "Bus" => "maps-bus",
        "No connection. Try again when online." => "maps-error-network",
        "Service limit reached. Please wait." => "maps-error-rate-limited",
        "Service unavailable. Try again later." => "maps-error-service",
        "Request timed out. Try again." => "maps-error-timeout",
        "Unexpected data. Try another area." => "maps-error-format",
        "HTTPS requires curl at /usr/bin/curl." => "maps-error-tool",
        "Private tile cache unavailable or full." => "maps-error-cache",
        "Request cancelled." => "maps-error-cancelled",
        "Photon demo limit for this app. Try again in an hour." => "maps-rate-photon-hour",
        "Wait five seconds between place lookups." => "maps-rate-five-seconds",
        "Please wait before the next lookup." => "maps-rate-next-lookup",
        "Requests paused. Resume from the menu." => "maps-requests-paused-menu",
        "Enter a public place using 2–96 characters." => "maps-invalid-search",
        "Choose two London points 40 m to 60 km apart." => "maps-invalid-journey",
        "Choose a place within London." => "maps-invalid-london-place",
        "This entry has expired. Refresh the layer." => "maps-entry-expired-refresh",
        "This response is old. Request a fresh one." => "maps-response-old",
        "· old data" => "maps-old-data-suffix",
        "Ctrl+F   Search      Ctrl+L   Layers" => "maps-shortcut-search-layers",
        "Arrows   Pan          + / −   Zoom" => "maps-shortcut-pan-zoom",
        "P   Pin center         0   Return to search" => "maps-shortcut-pin-return",
        "F11   Fullscreen     Esc   Close or clear" => "maps-shortcut-fullscreen-close",
        "North America" => "maps-continent-north-america",
        "South America" => "maps-continent-south-america",
        "Africa" => "maps-continent-africa",
        "Europe" => "maps-continent-europe",
        "Asia" => "maps-continent-asia",
        "Australia" => "maps-continent-australia",
        "Ctrl+Q   Quit" => "maps-shortcut-quit",
        "Stop map downloads" => "maps-stop-downloads",
        "Load OSM tiles" => "maps-load-osm-tiles",
        "Map downloads disabled" => "maps-downloads-disabled",
        "Sends visible area · remembers choice" => "maps-download-consent-detail",
        "Only open public places. This sends the visible area to OpenStreetMap and keeps map downloads enabled." => {
            "maps-open-pin-online-consent"
        }
        "Open offline" => "maps-open-offline",
        "Search public places with Photon. Selecting a result keeps your zoom and tile settings." => {
            "maps-search-pr-privacy"
        }
        "Tiles and Photon: © OpenStreetMap contributors, ODbL.\nopenstreetmap.org/copyright" => {
            "maps-about-osm-legal"
        }
        "No automatic GPS or IP location. Search and layers run only when requested. Photon is a shared demo for occasional use. 25 MiB private tile cache. Reuse: up to 7 days. Older files may remain for revalidation. Maps saves your last center, zoom and request preferences on this computer. Offline overview: Natural Earth 1:110m (public domain). Country borders are approximate and may be disputed." => {
            "maps-about-privacy-overview"
        }
        "The last view cannot be saved in this session." => "maps-journal-save-failed",
        "Navigate" => "maps-shortcut-navigate",
        "Pan" => "maps-shortcut-pan",
        "Zoom in / out" => "maps-shortcut-zoom",
        "Drop center pin" => "maps-shortcut-drop-pin",
        "Return to anchor" => "maps-shortcut-return-anchor",
        "Find & explore" => "maps-shortcut-find-explore",
        "Move focus" => "maps-shortcut-move-focus",
        "Activate row" => "maps-shortcut-activate-row",
        "Window" => "maps-shortcut-window",
        "Shortcuts" => "maps-shortcut-shortcuts",
        "Cancel / back" => "maps-shortcut-cancel-back",
        "Quit" => "maps-shortcut-quit-action",
        "Expected one plain geo:latitude,longitude link. No files, parameters or search terms." => {
            "maps-cli-geo-link"
        }
        "Check curl HTTPS support and timezone data." => "maps-cli-check-failed",
        "Maps {} · HTTPS and timezone support ready · no requests made" => "maps-cli-check-ready",
        "Usage: enzim-maps [--no-tiles] [--light | --dark] [--reduce-motion] [--check | --version] [-- geo:latitude,longitude]" => {
            "maps-cli-usage"
        }
        "Unknown option. Use enzim-maps --help." => "maps-cli-unknown-option",
        "Start Maps with --no-tiles first, then open the link in that session." => {
            "maps-cli-no-tiles-first"
        }
        "Maps needs a graphical session. Use enzim-maps --check for a headless self-check." => {
            "maps-cli-graphical-session"
        }
        other => return other.to_owned(),
    };
    let translated = localization::text(key);
    if translated == key {
        source.to_owned()
    } else {
        translated
    }
}

pub(crate) fn text_with(key: &str, arguments: &Arguments<'_>) -> String {
    localization::text_with(key, arguments)
}

pub(crate) fn count_with(key: &str, count: impl ToString) -> String {
    with(key, &[("count", count.to_string().into())])
}

pub(crate) fn with(key: &str, pairs: &[(&str, enzui_core::localization::Value<'_>)]) -> String {
    let mut arguments = Arguments::new();
    for (name, value) in pairs {
        arguments.set(*name, value.clone());
    }
    text_with(key, &arguments)
}

pub(crate) fn cli_ready(version: &str) -> String {
    with("maps-cli-check-ready", &[("version", version.into())])
}
