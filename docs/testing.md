# Testing

## What runs here

- `cargo check --workspace` checks every library. `cargo clippy --workspace --all-targets` also
  checks the tests and examples.
- `cargo test --workspace --tests` runs tests for every crate, including GPUI and the mobile
  platform. The `mhr-gpui-macos` tests run only on a Mac.
- On Linux, `cargo test -p mhr-gpui-screenshot` runs the screenshot harness tests and compares
  screenshots of plain GPUI elements with golden images.

CI runs Clippy and the workspace tests on Linux, Windows, and macOS. The Linux run includes the
screenshot harness tests. `crates/gpui_screenshot/tests/renderers.rs` draws with Metal on macOS and
with Direct3D on Windows, where a release build also compiles the shaders. See
[`.github/workflows/ci.yml`](../.github/workflows/ci.yml) for the commands.

The [GPUI Kit fork](https://github.com/mesa-hills-research/gpui_kit) also exercises the GPUI
crates through about 2,650 tests. To run them, check out the fork and point its
`[patch.crates-io]` entries at this checkout.

Some tests include IBM Plex Sans and Lilex from `assets/fonts` at the workspace root. The SIL
Open Font License files are next to the fonts. No published crate includes these fonts.

The `mhr-gpui` examples use `mhr-gpui-platform` and `mhr-reqwest-client` as dev-dependencies
with paths but no versions. Cargo omits both from the published `mhr-gpui` manifest.

A web build of the examples would need five more fonts from Zed than `assets/fonts` contains.
The two `mhr-gpui-platform` benchmarks behind `bench-support` still don't build because they
depend on `criterion` and `bench_metrics`.

## Headless screenshots on Linux

GPUI's test platform can render windows and read back the pixels. Pass a renderer factory to
`HeadlessAppContext::with_platform`. The `gpui_platform::current_headless_renderer()` factory
returns a `WgpuHeadlessRenderer` on Linux, a Metal renderer on macOS, and a Direct3D renderer on
Windows.

Enable `test-support` on `mhr-gpui`, `mhr-gpui-platform`, and `mhr-gpui-wgpu`:

```rust
let text_system = Arc::new(gpui_wgpu::CosmicTextSystem::new("DejaVu Sans"));
let mut cx = HeadlessAppContext::with_platform(text_system, Arc::new(()), || {
    gpui_platform::current_headless_renderer()
});
let window = cx.open_window(size(px(240.), px(100.)), |_, cx| cx.new(|_| MyView))?;
cx.run_until_parked();
let image = cx.capture_screenshot(window.into())?; // an image::RgbaImage
image.save("screenshot.png")?;
```

On Linux without a GPU, wgpu uses Mesa's lavapipe CPU Vulkan driver from `mesa-vulkan-drivers`.
The test platform renders at scale 2, so the 240×100 window produces a 480×200 image. Repeated
runs give the same pixels. EGL may log "DRI2: failed to load driver" when wgpu probes its GL
backend. This doesn't affect Vulkan rendering.

Android uses the same wgpu renderer core and cosmic-text system, so these tests also cover
rendering and text on Android. They don't exercise Android's touch, IME, surface, or lifecycle code.

`mhr-gpui-screenshot` uses this API for golden-image tests. It bundles fonts and selects the
software adapter even when a GPU is available. See [screenshots.md](screenshots.md) for how to
write tests and update goldens.
