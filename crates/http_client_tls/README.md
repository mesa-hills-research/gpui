# mhr-http-client-tls

`mhr-reqwest-client` uses Zed's `http_client_tls` crate to configure rustls.

[GPUI](https://www.gpui.rs) is the GPU-accelerated UI framework behind the [Zed](https://zed.dev)
editor. Mesa Hills Research publishes this crate as part of its GPUI fork
[mhr-gpui](https://crates.io/crates/mhr-gpui).

Apps normally get this crate through `mhr-reqwest-client` on non-WebAssembly targets. To use it directly, keep the library name `http_client_tls`:

```toml
[dependencies]
http_client_tls = { package = "mhr-http-client-tls", version = "0.1" }
```

The source is in [mesa-hills-research/gpui](https://github.com/mesa-hills-research/gpui). The crate uses the same Apache-2.0 license as Zed's GPUI.
