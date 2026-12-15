# Screenshot tests

`mhr-gpui-screenshot` renders GPUI views headlessly on Linux and compares them with golden PNGs
committed alongside the tests. It catches problems that state assertions miss. An icon can
disappear, text can match its background color, and a border can shift by one pixel.

The crate lives in `crates/gpui_screenshot`. Its library name is `gpui_screenshot`.

## What it covers

The tests use GPUI's wgpu renderer core, shaders, and sprite atlas. They lay out text with
cosmic-text and rasterize it with swash. Linux and Android share this renderer and text system,
so the goldens cover rendering and text on both platforms.

The tests stop at the renderer. To test touch, IME, surfaces, and the app lifecycle on Android,
you need a device or emulator. The goldens show what GPUI asks Mesa's software Vulkan driver to
draw. A phone's GPU may round pixels differently at anti-aliased edges. The tests don't cover iOS
rendering. iOS uses Metal for drawing and CoreText for layout.

## Writing a test

Add the crate as a dev-dependency under its library name:

```toml
[dev-dependencies]
gpui_screenshot = { package = "mhr-gpui-screenshot", version = "0.2" }
```

`ScreenshotApp` is a headless app with the bundled fonts and a software renderer. Open a window
at a logical size and a scale factor, capture it, and compare the capture with its golden:

```rust
use gpui::{AppContext as _, px, size};
use gpui_screenshot::{ScreenshotApp, goldens};

#[test]
fn badge() {
    let mut app = ScreenshotApp::new().unwrap();
    let shot = app
        .render_view(size(px(120.), px(40.)), 2., |_, cx| cx.new(|_| Badge))
        .unwrap();
    goldens!().assert("badge", &shot);
}
```

`goldens!()` looks in the calling crate's `tests/screenshots` directory. The golden for `badge`
is `tests/screenshots/badge.png`. Names can include subdirectories (`menu/dark`) and suffixes
(`badge@3x`).

- `render_element` takes a closure that returns any element.
- `open_window` keeps the window open between captures. `ScreenshotApp` dereferences to GPUI's
  `HeadlessAppContext` so you can change state and dispatch events before the next capture.
- `open_window_with` lets you use a library's own function to open the window. For example,
  `gpui_kit::open_window` wraps the view in GPUI Kit's `Root`.
- `with_assets` sets the asset source for icons and images.
- `add_fonts` loads additional fonts for text like CJK or emoji.

For examples, see `crates/kit/tests/screenshots.rs` in the
[GPUI Kit fork](https://github.com/mesa-hills-research/gpui_kit). The tests show how to initialize
GPUI Kit, use light and dark themes, type into an input with `gpui_kit::test::TestWindowExt`, and
navigate a list and a menu with the keyboard.

Windows open active, so focused inputs draw their caret. The harness rounds window dimensions to
whole device pixels to match a device's surface. At scale 2.625, 108 logical pixels round to 284
device pixels.

## Reviewing and updating goldens

`cargo test` compares every screenshot with its golden. A missing golden or a mismatch fails the
test. The harness writes `<name>.actual.png` to `failures/` alongside the goldens. Git ignores
this directory.

If the golden exists and has the same dimensions as the screenshot, the harness also writes
`<name>.diff.png`. It fades the golden to gray and marks changed pixels in red. Changes within
the channel tolerance appear in amber.

```text
screenshot `buttons` differs from its golden …/crates/kit/tests/screenshots/buttons.png
  11017 of 190080 pixels changed, the largest channel difference is 245
  golden drawn by: llvmpipe (LLVM 20.1.2, 256 bits) on Vulkan, Mesa 25.2.8-0ubuntu0.24.04.4 (LLVM 20.1.2)
  this run:        llvmpipe (LLVM 20.1.2, 256 bits) on Vulkan, Mesa 25.2.8-0ubuntu0.24.04.4 (LLVM 20.1.2)
  actual: …/crates/kit/tests/screenshots/failures/buttons.actual.png
  diff:   …/crates/kit/tests/screenshots/failures/buttons.diff.png (red: over the tolerance, amber: within it)
```

Each golden stores the adapter and driver in a PNG text chunk. The failure message shows them
alongside the adapter and driver from the current run.

If you intended the change, rerun with `UPDATE_GOLDENS=1`. The harness writes only missing or
mismatched goldens, so the commit shows only what changed. Review the new images before you
commit them.

## On a remote build machine

If you can retrieve logs but not files from a CI runner or remote build machine, set
`PRINT_SCREENSHOTS=1`. The harness also prints each golden or failure image it writes on a
single line of standard output:

```text
GPUI-SCREENSHOT <sha256> crates/kit/tests/screenshots/buttons.png <base64 PNG>
```

Paths are relative to the workspace root (the nearest directory containing `Cargo.lock`).
`script/screenshots-from-log` checks each file against its hash and restores it in a local
checkout. If you can pass arguments to Cargo, use `--config 'env.NAME="value"'` to set the
test environment variables:

```sh
# Run in the remote GPUI Kit checkout. Save standard output to run.log.
cargo test -p mhr-gpui-kit --features test-support --test screenshots \
  --config 'env.UPDATE_GOLDENS="1"' --config 'env.PRINT_SCREENSHOTS="1"'
# Run in the local GPUI checkout.
script/screenshots-from-log -C ../gpui_kit run.log
```

## Why every run gives the same pixels

| Source of variation | What the harness does |
|---|---|
| GPU and driver | `WgpuHeadlessRenderer::new_software` uses Mesa's lavapipe CPU adapter even when a GPU is available |
| Fonts | The text system starts empty and loads only DejaVu Sans Mono and Roboto (Regular, Medium, and Bold). `.SystemUIFont` is Roboto as on Android |
| Scale | Every window has an explicit scale factor and covers whole device pixels |
| Time | GPUI's test scheduler runs the app. Timers for events like caret blinks fire only when a test advances the clock |
| Animations | `App::set_reduce_motion(true)` holds one-shot animations at the end and repeating animations at the start |
| Task order | The scheduler's seed is fixed. Setting `SEED` changes it |
| Layout feedback | Two frames are drawn before each capture, so a list scrolled to its selection has settled |
| Text rendering | Text uses grayscale anti-aliasing. `ZED_FONTS_GAMMA` and the two `ZED_FONTS_*_ENHANCED_CONTRAST` variables affect rendering. Failure messages list them when set |

The images then depend on the Mesa and LLVM versions and on the CPU features llvmpipe compiles
for (the "256 bits" in the adapter name is AVX2).

## Tolerance

The default comparison requires an exact match. This works when you run tests with the same
Mesa version and CPU class used to generate the goldens. On other machines, channel values at
anti-aliased edges and glyphs may vary by a few levels. Use `Tolerance` if your tests must also
pass on a CI image with an older Mesa version or a CPU without AVX2:

```rust
use gpui_screenshot::Tolerance;

goldens!()
    .tolerance(Tolerance::channel(3).pixels(10))
    .assert("buttons", &shot);
```

`channel(3)` allows a difference of up to 3 out of 255 in each channel of every pixel.
`pixels(10)` lets up to 10 pixels exceed that limit. Keep both tolerances small. A one-pixel
shift changes channel values by far more than 3, and a misplaced element changes far more than
10 pixels. It's usually better to regenerate the goldens on the machine that checks them.

## Requirements

On Linux, install Mesa's lavapipe and the Vulkan loader (`mesa-vulkan-drivers` and `libvulkan1`
on Debian and Ubuntu). You don't need a display or GPU. If a software adapter is missing,
`ScreenshotApp::new` returns an error that says what to install.

## The fonts

`crates/gpui_screenshot/fonts` contains two fonts and their licenses:

- Roboto 3.016 from the Android build of
  [googlefonts/roboto-3-classic](https://github.com/googlefonts/roboto-3-classic) uses the SIL
  Open Font License 1.1.
- DejaVu Sans Mono 2.37 uses the Bitstream Vera license. The DejaVu changes are in the public
  domain.

An intermediate weight resolves to the nearest bundled weight, so semibold (600) text appears
in Bold. GPUI panics if the requested font family isn't loaded.

The variable-font tests also use Figtree 2.002 from
[google/fonts](https://github.com/google/fonts/tree/main/ofl/figtree). The upright and italic
files and the SIL Open Font License 1.1 are in `crates/gpui_screenshot/tests/fonts`.

## Changes to the gpui crates

The harness needs two additions behind the `test-support` feature:

- Headless windows open at scale 2. In `mhr-gpui`, `HeadlessAppContext` now supports
  `simulate_window_scale_factor_change` just as `TestAppContext` does.
- In `mhr-gpui-wgpu`, `WgpuHeadlessRenderer` provides `new_software` and `adapter_info`.
  Software renderers share one device per process. That device is separate from the one shared
  by renderers created with `new`.
