<h1 align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/mesa-hills-research/gpui/main/assets/readme-header-dark.svg">
    <img src="https://raw.githubusercontent.com/mesa-hills-research/gpui/main/assets/readme-header-light.svg" alt="gpui" width="238">
  </picture>
</h1>

[GPUI](https://www.gpui.rs) is the GPU-accelerated UI framework behind the
[Zed](https://github.com/zed-industries/zed) editor. Mesa Hills Research's fork combines fixes to
GPUI with support for iOS and Android.
[Our fork of GPUI Kit](https://github.com/mesa-hills-research/gpui_kit) builds on it.

You can get [`mhr-gpui`](https://crates.io/crates/mhr-gpui) and the related crates on crates.io.
See [CHANGELOG.md](CHANGELOG.md) for changes in each release.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/mesa-hills-research/gpui/main/docs/images/font-weights-dark.png">
  <img src="https://raw.githubusercontent.com/mesa-hills-research/gpui/main/docs/images/font-weights-light.png" alt="Figtree at weights 300 to 900, drawn Light at every weight by upstream GPUI on Linux and at each weight by this fork." width="580">
</picture>

The fork is based on **gpui-pre 0.3.8** from Zed
at [`279fe070`](https://github.com/zed-industries/zed/commit/279fe070bb389b79652e52065b2f001edcc0b11b).
GPUI Kit 0.7.1 uses the same snapshot. The fork doesn't import later snapshots.

| Crates | Source | State |
|---|---|---|
| `mhr-gpui` and 24 related crates (`crates/`, `tooling/perf`) | gpui-pre 0.3.8 | Published |
| `mhr-gpui-mobile` (`crates/gpui_mobile`) | [longbridge/gpui-mobile](https://github.com/longbridge/gpui-mobile) `9075e3a` updated from gpui-pre 0.3.7 to 0.3.8 | Experimental and unpublished. See [Mobile](#mobile) |
| `mhr-gpui-screenshot` (`crates/gpui_screenshot`) | This fork | Published. See [Screenshot tests](#screenshot-tests) |
| `mhr-gpui-scroll-harness` (`crates/gpui_scroll_harness`) | This fork | Unpublished. It measures and records how smoothly a list's scrollbar moves. See the [README](crates/gpui_scroll_harness/README.md) |

The 25 crates differ from the snapshot only in their package names and the
[changes to the GPUI crates](docs/upstream.md#changes-to-the-gpui-crates). For example:

- Linux and Android render variable fonts at the requested weight and cache the layout of long
  lines in segments.
- List scrollbars stay steady even when some rows haven't been drawn yet. Cached views inside
  other cached views stay cached and keep their accessibility nodes.
- Throttled animations share frames. Paint animations run without redrawing the enclosing view.
- Key bindings that combine Shift with a symbol key work across platforms.
- Windows jump lists can show recent files.

## Using it

The package names use the `mhr-` prefix. The library names haven't changed, so you can still
import `gpui` and `gpui_platform`:

```toml
[dependencies]
gpui = { package = "mhr-gpui", version = "0.2" }
gpui_platform = { package = "mhr-gpui-platform", version = "0.2", features = ["font-kit", "wayland", "x11"] }
```

```rust
fn main() {
    gpui_platform::application().run(|cx: &mut gpui::App| {
        // Open windows here.
    });
}
```

To switch from `gpui-pre`, replace each package with its `mhr-` equivalent and keep the dependency
name. [docs/using.md](docs/using.md) lists the packages and explains how to use Git dependencies
and local checkouts.

## Mobile

`mhr-gpui-mobile` builds against GPUI in this workspace. On iOS it renders through wgpu on Metal
and uses CoreText for text. On Android it uses wgpu on Vulkan or GLES and lays out text with
cosmic-text. Upstream considers the platform experimental because IME composition,
accessibility, and app lifecycle support are incomplete.

The crate passed type checks for Android (`aarch64-linux-android` and `x86_64-linux-android`)
and iOS (`aarch64-apple-ios` and `aarch64-apple-ios-sim`) on the original snapshot. These checks
haven't run against `mhr-gpui` 0.2.1 yet. You can type-check for iOS on Linux but need a Mac
to link and run the app.

See [docs/mobile.md](docs/mobile.md) for build instructions, known gaps, and upstream changes.
[docs/testing.md](docs/testing.md) covers the tests, including headless screenshots on Linux.

## Screenshot tests

`mhr-gpui-screenshot` renders GPUI views headlessly on Linux using Mesa's software Vulkan driver
and bundled fonts. It compares the results with golden PNGs. Android uses the same renderer and
text system, so these tests also cover rendering and text on Android. The GPUI Kit fork includes
goldens for buttons, inputs, a list, and a menu.

```rust
let mut app = gpui_screenshot::ScreenshotApp::new()?;
let shot = app.render_view(size(px(120.), px(40.)), 2.625, |_, cx| cx.new(|_| Badge))?;
gpui_screenshot::goldens!().assert("badge", &shot); // tests/screenshots/badge.png
```

`UPDATE_GOLDENS=1 cargo test` rewrites goldens after an intended change.
See [docs/screenshots.md](docs/screenshots.md) for test examples, help reviewing failures, and
instructions for running tests on a remote machine. It also explains when the pixels match exactly.

## License

The GPUI crates use Apache-2.0 like Zed's GPUI. Each includes `LICENSE-APACHE`. The `LICENSE-GPL`
file at the repository root comes from Zed and doesn't apply to any of the GPUI crates.

`mhr-gpui-mobile` keeps upstream's choice of GPL-3.0-or-later, AGPL-3.0-or-later, or Apache-2.0.

Some tests use IBM Plex Sans and Lilex from `assets/fonts`. The SIL Open Font License 1.1 files
are next to the fonts. No published crate includes them. `mhr-gpui-screenshot` bundles Roboto
under the same license and DejaVu Sans Mono under the Bitstream Vera license. Both licenses are
in `crates/gpui_screenshot/fonts`.
