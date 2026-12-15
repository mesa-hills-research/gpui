# mhr-gpui-macos

GPUI's macOS backend uses AppKit for windows, Metal for rendering, and CoreText for text.

[GPUI](https://www.gpui.rs) is the GPU-accelerated UI framework behind the [Zed](https://zed.dev)
editor. Mesa Hills Research publishes this crate as part of its GPUI fork
[mhr-gpui](https://crates.io/crates/mhr-gpui).

Apps normally get this crate through `mhr-gpui-platform`. To use it directly, keep the library name `gpui_macos`:

```toml
[dependencies]
gpui_macos = { package = "mhr-gpui-macos", version = "0.2" }
```

The source is in [mesa-hills-research/gpui](https://github.com/mesa-hills-research/gpui). The crate uses the same Apache-2.0 license as Zed's GPUI.
