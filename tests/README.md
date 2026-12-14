Run `cargo test --locked` from the repository root. Tests alongside the source exercise private state transitions and native widget behavior. Tests use local map and transit data without sending provider requests.

To render the real widgets offscreen with generated, non-geographic street tiles and local public-place fixtures, set `MAPS_CAPTURES` to an absolute, empty, private output directory, then:

```sh
ICED_TEST_BACKEND=tiny-skia cargo test --locked tests::gallery -- --exact --ignored --nocapture
```

The renderer never contacts a tile, search or transport provider. Its PNGs do not exercise a desktop compositor, a live geocoder or live provider response timing.

To inspect dialog geometry and credit rendering with the same settings, point MAPS_CAPTURES at another empty directory. The output contains measured widget bounds and native frames, including an artificial high-contrast pattern.

    ICED_TEST_BACKEND=tiny-skia cargo test --locked tests::sheet_gallery -- --exact --ignored --nocapture
