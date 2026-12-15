# mhr-gpui-wgpu

On Linux and the web, GPUI uses this crate to render with wgpu and lay out text with cosmic-text.

[GPUI](https://www.gpui.rs) is the GPU-accelerated UI framework behind the [Zed](https://zed.dev)
editor. Mesa Hills Research publishes this crate as part of its GPUI fork
[mhr-gpui](https://crates.io/crates/mhr-gpui).

Apps normally get this crate through `mhr-gpui-platform`. To use it directly, keep the library name `gpui_wgpu`:

```toml
[dependencies]
gpui_wgpu = { package = "mhr-gpui-wgpu", version = "0.2" }
```

The source is in [mesa-hills-research/gpui](https://github.com/mesa-hills-research/gpui). The crate uses the same Apache-2.0 license as Zed's GPUI.
