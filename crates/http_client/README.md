# mhr-http-client

Zed's `http_client` crate defines the interface for HTTP clients in GPUI apps.

[GPUI](https://www.gpui.rs) is the GPU-accelerated UI framework behind the [Zed](https://zed.dev)
editor. Mesa Hills Research publishes this crate as part of its GPUI fork
[mhr-gpui](https://crates.io/crates/mhr-gpui).

Apps normally get this crate through `mhr-gpui`. To use it directly, keep the library name `http_client`:

```toml
[dependencies]
http_client = { package = "mhr-http-client", version = "0.1" }
```

The source is in [mesa-hills-research/gpui](https://github.com/mesa-hills-research/gpui). The crate uses the same Apache-2.0 license as Zed's GPUI.
