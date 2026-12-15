# mhr-sum-tree

Zed's `sum_tree` crate implements a sum tree. It's a B-tree designed for concurrent use.

[GPUI](https://www.gpui.rs) is the GPU-accelerated UI framework behind the [Zed](https://zed.dev)
editor. Mesa Hills Research publishes this crate as part of its GPUI fork
[mhr-gpui](https://crates.io/crates/mhr-gpui).

Apps normally get this crate through `mhr-gpui`. To use it directly, keep the library name `sum_tree`:

```toml
[dependencies]
sum_tree = { package = "mhr-sum-tree", version = "0.1" }
```

The source is in [mesa-hills-research/gpui](https://github.com/mesa-hills-research/gpui). The crate uses the same Apache-2.0 license as Zed's GPUI.
