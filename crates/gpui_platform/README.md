# mhr-gpui-platform

This crate selects the GPUI backend for the target platform and creates the `Application`. Add it to your app alongside `mhr-gpui`.

[GPUI](https://www.gpui.rs) is the GPU-accelerated UI framework behind the [Zed](https://zed.dev)
editor. Mesa Hills Research publishes this crate as part of its GPUI fork
[mhr-gpui](https://crates.io/crates/mhr-gpui).

```toml
[dependencies]
gpui = { package = "mhr-gpui", version = "0.2" }
gpui_platform = { package = "mhr-gpui-platform", version = "0.2", features = ["font-kit", "wayland", "x11"] }
```

```rust,ignore
fn main() {
    gpui_platform::application().run(|cx: &mut gpui::App| {
        // Open windows here.
    });
}
```

macOS needs `font-kit` to draw text, and Linux needs `wayland`, `x11`, or both. Windows and the
web need no features. [mhr-gpui's README](https://crates.io/crates/mhr-gpui) has more.

The source is in [mesa-hills-research/gpui](https://github.com/mesa-hills-research/gpui). The crate uses the same Apache-2.0 license as Zed's GPUI.
