# Maps

Search for public places, browse nearby services and check London transport, arrivals and journey options.

<img src="docs/screenshots/london.png" width="300" alt="Central London with OpenStreetMap tiles"> <img src="docs/screenshots/dark.png" width="300" alt="Place search in dark mode">

## Install

With the [enzimOS remote](https://flatpak.enzim.dev/) configured, run `flatpak install enzimos org.enzimos.Maps`.

## Privacy and permissions

Opening a map sends visible tile coordinates to OpenStreetMap. Search sends public place names and nearby requests send a rounded map center to Photon. London transport queries send the chosen stops or rounded journey points to TfL. Providers also see your IP address.

Use public places only. No GPS lookup runs. Pause tile loading to stop map downloads. Search and transport require a connection. Map tiles stay in a private cache for seven days. The app limits requests and backs off after a service limit.

Map data © [OpenStreetMap contributors](https://www.openstreetmap.org/copyright), ODbL. [Tile policy](https://operations.osmfoundation.org/policies/tiles/). [Photon by komoot](https://github.com/komoot/photon) is a shared demo for occasional lookups. [Powered by TfL Open Data](https://tfl.gov.uk/corporate/terms-and-conditions/transport-data-service). Contains OS data © Crown copyright and database rights 2016. Geomni UK Map data © and database rights [2019]. Transport results are snapshots.

## Build and run

Install Rust through rustup, a C compiler, pkg-config, Wayland development libraries, libxkbcommon and fonts. Public services require curl with HTTPS support.

```sh
cargo run --locked
cargo run --locked -- --check
```

See [Contributing](CONTRIBUTING.md) for checks and [the changelog](CHANGELOG.md) for releases.

## License

[MIT](LICENSE)
