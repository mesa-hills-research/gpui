# mhr-bench-metrics

Zed's `bench_metrics` crate extends Criterion beyond wall time to measure hardware counters, `getrusage` statistics, and heap allocations. The `bench-support` feature of `mhr-gpui` uses it.

[GPUI](https://www.gpui.rs) is the GPU-accelerated UI framework behind the [Zed](https://zed.dev)
editor. Mesa Hills Research publishes this crate as part of its GPUI fork
[mhr-gpui](https://crates.io/crates/mhr-gpui).

Apps normally get this crate through `mhr-gpui`. To use it directly, keep the library name `bench_metrics`:

```toml
[dependencies]
bench_metrics = { package = "mhr-bench-metrics", version = "0.1" }
```

The source is in [mesa-hills-research/gpui](https://github.com/mesa-hills-research/gpui). The crate uses the same Apache-2.0 license as Zed's GPUI.
