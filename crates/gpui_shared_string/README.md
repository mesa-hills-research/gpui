# mhr-gpui-shared-string

GPUI uses `SharedString` for strings that are cheap to clone.

[GPUI](https://www.gpui.rs) is the GPU-accelerated UI framework behind the [Zed](https://zed.dev)
editor. Mesa Hills Research publishes this crate as part of its GPUI fork
[mhr-gpui](https://crates.io/crates/mhr-gpui).

Apps normally get this crate through `mhr-gpui`. To use it directly, keep the library name `gpui_shared_string`:

```toml
[dependencies]
gpui_shared_string = { package = "mhr-gpui-shared-string", version = "0.1" }
```

The source is in [mesa-hills-research/gpui](https://github.com/mesa-hills-research/gpui). The crate uses the same Apache-2.0 license as Zed's GPUI.
