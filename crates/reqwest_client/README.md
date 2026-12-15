# mhr-reqwest-client

Zed's `reqwest_client` crate provides an HTTP client for GPUI built on reqwest. Pass the client to `App::set_http_client`.

[GPUI](https://www.gpui.rs) is the GPU-accelerated UI framework behind the [Zed](https://zed.dev)
editor. Mesa Hills Research publishes this crate as part of its GPUI fork
[mhr-gpui](https://crates.io/crates/mhr-gpui).

```toml
[dependencies]
reqwest_client = { package = "mhr-reqwest-client", version = "0.1" }
```

The source is in [mesa-hills-research/gpui](https://github.com/mesa-hills-research/gpui). The crate uses the same Apache-2.0 license as Zed's GPUI.
