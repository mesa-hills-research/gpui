# Using the fork

The packages on crates.io use the `mhr-` prefix. Use each library's original name as the
dependency name to keep your imports unchanged:

```toml
[dependencies]
gpui = { package = "mhr-gpui", version = "0.2" }
gpui_platform = { package = "mhr-gpui-platform", version = "0.2", features = ["font-kit", "wayland", "x11"] }
# For HTTP requests through `App::set_http_client`
reqwest_client = { package = "mhr-reqwest-client", version = "0.1" }
```

Each release pins exact versions of the other crates in the fork to keep the set consistent.
On macOS, `gpui_platform` needs `font-kit` to draw text. On Linux, enable `wayland`, `x11`, or
both. Windows and the web need no features.

## Moving from gpui-pre

Replace each `gpui-pre` package with its `mhr-` equivalent. For example, change
`gpui = { package = "gpui-pre", version = "=0.3.8" }` to
`gpui = { package = "mhr-gpui", version = "0.2" }`. Keeping the dependency name `gpui` saves you
from changing the code.

The two sets of crates define incompatible `gpui` types. Remove all `gpui-pre` crates from the
app's `Cargo.lock`, including those pulled in by other dependencies like the upstream `gpui-kit`
package on crates.io. The one exception is `gpui-pre-reqwest`. Keep it because `mhr-reqwest-client`
also uses GPUI Kit's build of reqwest.

After the switch, `cargo tree -i gpui-pre` should find nothing and `cargo tree -i mhr-gpui` should
show a single `mhr-gpui`.

| Package | Replaces | Directory |
|---|---|---|
| `mhr-gpui` | `gpui-pre` | `crates/gpui` |
| `mhr-gpui-apple` | `gpui-pre-apple` | `crates/gpui_apple` |
| `mhr-bench-metrics` | `gpui-pre-bench-metrics` | `crates/bench_metrics` |
| `mhr-collections` | `gpui-pre-collections` | `crates/collections` |
| `mhr-derive-refineable` | `gpui-pre-derive-refineable` | `crates/refineable/derive_refineable` |
| `mhr-http-client` | `gpui-pre-http-client` | `crates/http_client` |
| `mhr-http-client-tls` | `gpui-pre-http-client-tls` | `crates/http_client_tls` |
| `mhr-gpui-linux` | `gpui-pre-linux` | `crates/gpui_linux` |
| `mhr-gpui-macos` | `gpui-pre-macos` | `crates/gpui_macos` |
| `mhr-gpui-macros` | `gpui-pre-macros` | `crates/gpui_macros` |
| `mhr-perf` | `gpui-pre-perf` | `tooling/perf` |
| `mhr-gpui-platform` | `gpui-pre-platform` | `crates/gpui_platform` |
| `mhr-refineable` | `gpui-pre-refineable` | `crates/refineable` |
| `mhr-reqwest-client` | `gpui-pre-reqwest-client` | `crates/reqwest_client` |
| `mhr-scheduler` | `gpui-pre-scheduler` | `crates/scheduler` |
| `mhr-gpui-shared-string` | `gpui-pre-shared-string` | `crates/gpui_shared_string` |
| `mhr-sum-tree` | `gpui-pre-sum-tree` | `crates/sum_tree` |
| `mhr-gpui-util` | `gpui-pre-util` | `crates/gpui_util` |
| `mhr-util-macros` | `gpui-pre-util-macros` | `crates/util_macros` |
| `mhr-gpui-web` | `gpui-pre-web` | `crates/gpui_web` |
| `mhr-gpui-wgpu` | `gpui-pre-wgpu` | `crates/gpui_wgpu` |
| `mhr-gpui-windows` | `gpui-pre-windows` | `crates/gpui_windows` |
| `mhr-zlog` | `gpui-pre-zlog` | `crates/zlog` |
| `mhr-ztracing` | `gpui-pre-ztracing` | `crates/ztracing` |
| `mhr-ztracing-macro` | `gpui-pre-ztracing-macro` | `crates/ztracing_macro` |

`mhr-gpui-mobile` (`crates/gpui_mobile`) and `mhr-gpui-scroll-harness`
(`crates/gpui_scroll_harness`) are unpublished. Use Git dependencies for both.
`mhr-gpui-screenshot` (`crates/gpui_screenshot`) is published and has no gpui-pre counterpart.

## From git or a local checkout

For a Git dependency, specify the package and commit:

```toml
gpui = { git = "https://github.com/mesa-hills-research/gpui", rev = "<commit>", package = "mhr-gpui" }
```

To try local changes, add `[patch.crates-io]` to the app's root `Cargo.toml`. Check the app's
`Cargo.lock` for `mhr-` crates from this repository. Point each one at the checkout to avoid
mixing local and published copies:

```toml
[patch.crates-io]
mhr-gpui          = { path = "../gpui/crates/gpui" }
mhr-gpui-platform = { path = "../gpui/crates/gpui_platform" }
mhr-gpui-macros   = { path = "../gpui/crates/gpui_macros" }
# Add each remaining mhr- crate from Cargo.lock using the directories above.
```

Use crates.io or Git dependencies in CI. Cargo caps lints for those dependencies but treats path
dependencies like the app's own code. By default `actions-rust-lang/setup-rust-toolchain` sets
`RUSTFLAGS="-D warnings"`, so warnings in a local copy of GPUI fail the build.
