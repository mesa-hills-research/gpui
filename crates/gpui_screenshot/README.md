# mhr-gpui-screenshot

The screenshot harness compares GPUI views with golden PNGs committed alongside your tests. It
renders windows headlessly on Linux using bundled fonts and Mesa's lavapipe software Vulkan
driver. On Debian and Ubuntu, install `mesa-vulkan-drivers`.

[GPUI](https://www.gpui.rs) is the GPU-accelerated UI framework behind the [Zed](https://zed.dev)
editor. Mesa Hills Research publishes its fork as [mhr-gpui](https://crates.io/crates/mhr-gpui).
The screenshot harness pins the matching version of `mhr-gpui`. Add the harness as a
dev-dependency under its library name `gpui_screenshot`:

```toml
[dev-dependencies]
gpui_screenshot = { package = "mhr-gpui-screenshot", version = "0.2" }
```

```rust
use gpui::{AppContext as _, px, size};

#[test]
fn badge() {
    let mut app = gpui_screenshot::ScreenshotApp::new().unwrap();
    let shot = app
        .render_view(size(px(120.), px(40.)), 2., |_, cx| cx.new(|_| Badge))
        .unwrap();
    gpui_screenshot::goldens!().assert("badge", &shot); // tests/screenshots/badge.png
}
```

`UPDATE_GOLDENS=1 cargo test` writes the goldens that are missing or changed.
[docs/screenshots.md](https://github.com/mesa-hills-research/gpui/blob/main/docs/screenshots.md)
covers writing the tests, reviewing failures, and running them on a remote machine.

The [source](https://github.com/mesa-hills-research/gpui) uses the Apache-2.0 license. The `fonts/`
directory includes the SIL Open Font License for Roboto and the Bitstream Vera license for
DejaVu Sans Mono.
