# Maps

Search for public places, browse nearby services and check London transport, arrivals and journey options.

[Maps guide](https://enzim.dev/docs/apps/maps)

<table>
  <tr>
    <td align="center"><a href="docs/screenshots/window-light.png"><img src="docs/screenshots/window-light.png" width="390" alt="Maps showing search results over the street map, light"></a><br><sub>Light</sub></td>
    <td align="center"><a href="docs/screenshots/window-dark.png"><img src="docs/screenshots/window-dark.png" width="390" alt="Maps showing search results over the street map, dark"></a><br><sub>Dark</sub></td>
  </tr>
  <tr>
    <td colspan="2" align="center"><a href="docs/screenshots/place.png"><img src="docs/screenshots/place.png" width="390" alt="Maps: Edinburgh Castle on the map"></a><br><sub>Edinburgh Castle on the map</sub></td>
  </tr>
</table>

Click a screenshot to enlarge. The screenshots show example data. Map data © OpenStreetMap contributors.

## Install

For the published release, with the [enzim Apps remote](https://flatpak.enzim.dev/) configured, run `flatpak install enzim dev.enzim.Maps`.

## Privacy and permissions

The first launch shows a bundled offline overview. Choose **Load street map** to send visible tile coordinates to OpenStreetMap. Once enabled this also applies on subsequent launches. Choose **Stop map downloads** in the menu to revoke that consent, or use **Pause requests** to temporarily suspend all provider requests. Search sends public place names and nearby requests send a rounded map center to Photon. London transport queries send the chosen stops or rounded journey points to TfL. Providers also see your IP address.

Use public places only. No GPS, IP geolocation or timezone inference runs. The first valid saved view overrides the process locale. With no saved view, the first nonempty value of `LC_ALL`, `LC_ADDRESS`, then `LANG` provides an optional territory (for example, `hu_HU.UTF-8`). A recognized code selects an approximate country overview, **not** an estimate of the user's position. C/POSIX, missing, malformed and unmapped regions show the world. [Shell Language](https://github.com/enz1m/enzimos-shell/blob/f4787ba3716441b6a7abe241bb293bf507134356/docs/localization.md) is a translation preference, not a location setting.

Maps saves one plaintext `$XDG_STATE_HOME/enzim-maps/view.json` (normally `~/.local/state/enzim-maps/view.json`) containing center, zoom, tile permission and pause state. Writes coalesce for 480 ms and flush at normal close. It does not save search history. Tiles may reveal places previously viewed. In the private `$XDG_CACHE_HOME/enzim-maps/osm` folder, retain up to 25 MiB of encoded PNGs, evicting the least recently accessed first. To reset, quit Maps and remove **only** the indicated view file and/or the app's OSM cache folder. Flatpak uses its private XDG directories.

Freshness uses up to seven days (seven if no explicit cache lifetime). Cache-Control can shorten or prevent caching. On supporting filesystems, an ETag or Last-Modified validator is stored with the tile; expired pixels are withheld and may remain for conditional revalidation until cleanup, at most 14 days from the last validation at next startup. Entries evicted for space cannot be revalidated. On filesystems without extended attributes, responses with shortened lifetimes are not persisted. Only exact visible keys are requested, with two transfer slots, a 290 ms settle, 50 ms spacing, 2000 attempts per rolling hour per process, and rate-limit backoff. Neither preview parents nor children are fetched to fill gaps. A paused view may still use fresh local tiles; `--no-tiles` disables tile planning for this launch without changing permission. No offline-region downloads.

Search runs on submit, never while typing. Activate a result anywhere, with Enter or Space. The map moves to the place and zooms in or out to show it whole, and stays as close as it is when the place already fits. Press 0 to return to the latest anchor after panning. F1 shows keyboard shortcuts; Escape closes the current layer. London-only TfL tools appear in Explore when the map center is in the supported area.

The offline 1:110m overview uses [Natural Earth](https://www.naturalearthdata.com/about/terms-of-use/) public-domain land and country outlines. Borders are generalized and may be disputed. It is not a navigational or legal reference. To rebuild the two bundled files, save `ne_110m_land.geojson` and `ne_110m_admin_0_countries.geojson` from [this exact snapshot](https://github.com/nvkelso/natural-earth-vector/tree/ca96624a56bd078437bca8184e78163e5039ad19/geojson) in a separate folder and run `python3 tools/overview.py /path/to/folder`. The tool checks both SHA-256 values. No runtime data download is needed for this overview.

The map’s small gray credit is a link. Raster tiles (including locally cached or zoom previews) and Photon results show the [OpenStreetMap credit](https://osmfoundation.org/wiki/Licence/Attribution_Guidelines). With requests paused it opens **Map sources** in the app, not an external URL. The local overview alone says Natural Earth. TfL results keep their own line.

Map data © [OpenStreetMap contributors](https://www.openstreetmap.org/copyright), ODbL. [Tile policy](https://operations.osmfoundation.org/policies/tiles/). [Photon by komoot](https://github.com/komoot/photon) is a shared demo for occasional lookups. [Powered by TfL Open Data](https://tfl.gov.uk/corporate/terms-and-conditions/transport-data-service). Contains OS data © Crown copyright and database rights 2016. Geomni UK Map data © and database rights [2019]. Transport results are snapshots.

## Build and run

Install Rust through rustup, a C compiler, pkg-config, Wayland development libraries, libxkbcommon and fonts. Public services require /usr/bin/curl with HTTPS support (7.84 or later for tile response headers).

```sh
cargo run --locked
cargo run --locked -- --check
```

See [Contributing](CONTRIBUTING.md) for checks and [the changelog](CHANGELOG.md) for releases.

## Community

Questions, ideas or something to show? Join the [enzimOS forum](https://forum.enzim.dev).

## License

[MIT](LICENSE)
