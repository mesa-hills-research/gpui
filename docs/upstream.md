# Following upstream

## Where the gpui crates come from

Zed publishes `gpui` to crates.io infrequently. GPUI Kit publishes snapshots as the `gpui-pre-*`
crates. Its "Release GPUI" workflow runs
[`script/bump-gpui.ts`](https://github.com/longbridge/gpui-kit/blob/main/script/bump-gpui.ts)
every Monday and can also run on demand.

For 0.3.8 the script took `gpui`, `gpui_platform`, `gpui_macros`, and `reqwest_client` from Zed
along with the 21 workspace crates they depend on. It made the following changes:

- Renamed the packages to `gpui-pre-*` but kept Zed's names in `[lib]`. All 25 crates got version
  0.3.8 and pinned each other to `=0.3.8`.
- Replaced `zed-reqwest` with `gpui-pre-reqwest` and switched proptest from Git to crates.io.
  It also dropped the `github-download` feature from `http_client` along with the Git-only
  dependency on `async-tar`.
- Replaced exact version requirements for external crates with caret requirements. This affected
  `taffy`, `unicode-properties`, and nine workspace entries.
- Rewrote the 19 procedural macro entry points in `gpui_macros`, the `actions!` macro, and the
  `gpui_apple` build script so GPUI works behind a facade crate like `gpui-kit`. The script copied
  the five GPUI source files needed by the build script into `vendor/gpui`. Each rewritten file
  starts with a "Modified for gpui-pre" line.
- Removed all `[dev-dependencies]` tables. The fork restores some of them (see
  [testing.md](testing.md)).
- Included `LICENSE-APACHE` in every crate and copied Zed's top-level `LICENSE-*` files to the
  workspace root.

## Bringing in a release

The example below uses gpui-pre 0.3.8, Zed `279fe070`, gpui-kit `42fbb97`, and Bun 1.4.2.

1. Find the revisions. The description of each gpui-pre crate on crates.io ends with the short
   Zed revision (for example, "(gpui-pre snapshot of zed@279fe07)"). Look in
   `[package.metadata.gpui-pre]` in the crate's `Cargo.toml` for the full revision.

   Use the script from the head commit of the "Release GPUI" run that published the release.
   The log for that run includes the Bun version and the staging output:

   ```sh
   gh api 'repos/longbridge/gpui-kit/actions/workflows/release-gpui.yml/runs?per_page=10' \
     --jq '.workflow_runs[] | [.id, .head_sha, .created_at, .conclusion] | @tsv'
   gh api repos/longbridge/gpui-kit/actions/runs/<run>/jobs --jq '.jobs[].id'
   gh api repos/longbridge/gpui-kit/actions/jobs/<job>/logs > run.log
   ```

2. Stage the crates with that script and the matching Zed revision:

   ```sh
   git init -q zed && git -C zed fetch -q --depth 1 https://github.com/zed-industries/zed <zed-rev>
   git -C zed checkout -q --detach FETCH_HEAD
   mkdir -p bump/script
   git -C <gpui-kit clone> show <kit-commit>:script/bump-gpui.ts > bump/script/bump-gpui.ts
   (cd bump && bun script/bump-gpui.ts <version> --zed ../zed --stage-only)
   ```

   The staged workspace is in `bump/target/gpui-pre/workspace`. The output should match the log
   except for the "published files changed since" line. The script skips that check when you
   specify a version.

3. Replace the entire tree on `upstream` with the staged workspace and commit it:

   ```sh
   git switch upstream
   git rm -rq .
   (cd bump/target/gpui-pre/workspace && tar --exclude=./target -cf - .) | tar -xf -
   git add -A --force -- . ':!target'
   git commit -m "gpui-pre <version>, as released (Zed <short rev>)"
   ```

   `--force` includes files that a crate's `.gitignore` would hide. `':!target'` excludes local
   build output. Record the revisions and the staging command in the commit message as in the
   0.3.8 commit.

4. From a checkout of `main`, compare a worktree of `upstream` with the crates.io release:

   ```sh
   git worktree add --detach ../gpui-upstream upstream
   script/verify-upstream.sh -C ../gpui-upstream
   ```

   The script packages each gpui-pre crate and compares it with the published one. Every crate
   should match.

5. On `main`, run `git merge upstream`. Conflicts show where both branches changed the same lines.
   See [Changes to the gpui crates](#changes-to-the-gpui-crates) and
   [The fork's names](#the-forks-names).

   In each `Cargo.toml`, keep the package name, version, and crates.io metadata from `main`.
   Take the dependencies and features from upstream. If `Cargo.lock` conflicts, take the upstream
   copy. Run `cargo metadata --format-version 1 > /dev/null` to let Cargo rename the crates and
   restore the dependencies of `mhr-gpui-mobile`.

   After the merge:

   - Update `mhr-gpui-mobile` for any GPUI API changes. Its GPUI dependencies follow the workspace
     version automatically. The checks in [mobile.md](mobile.md) catch breaking changes.
   - Run the GPUI Kit fork's tests against the new `main`.
   - Run `git diff --stat upstream main -- crates tooling` to list the files changed by the fork.

## The fork's names

GPUI Kit owns the `gpui-pre` names on crates.io. This fork publishes the libraries under their
own names with an `mhr-` prefix and versions starting at 0.1.0.

Each crate's `Cargo.toml` specifies its name, version, description, repository, keywords,
categories, and README. The `[package.metadata.gpui-pre]` table records the original Zed crate and
revision. The workspace sets `rust-version` and pins the crates to each other with `=`.

## Publishing

Run `git diff --stat <last release> HEAD -- crates tooling` to see what changed. Bump the version
in `Cargo.toml` for every crate that changed and every crate that pins one of those. Update the
exact pins in `[workspace.dependencies]` to match. Leave the other crates at their current versions.

For example, `mhr-gpui` was the only crate with code changes in 0.2.1. Eight other crates pin
it, so all nine needed a new version. `mhr-gpui-macros` stayed at 0.1.8 because it pins none
of them. The remaining crates are pinned to `=0.1.0`.

The version moved to 0.2 because a new public field in `ScrollWheelEvent` broke code that
initialized every field explicitly.

Publish only the crates in the release. Cargo rejects versions already on crates.io. The example
lists all ten crates. Omit `-p mhr-gpui-macros` for releases like 0.1.9 that leave it unchanged:

```sh
packages="-p mhr-gpui-macros -p mhr-gpui -p mhr-gpui-wgpu -p mhr-gpui-linux -p mhr-gpui-windows \
  -p mhr-gpui-apple -p mhr-gpui-macos -p mhr-gpui-web -p mhr-gpui-platform -p mhr-gpui-screenshot"
cargo publish --dry-run --locked $packages
cargo publish --locked $packages
```

Cargo packages the crates, builds each package against the others, and uploads them in dependency
order. crates.io accepts new versions of existing crates quickly but limits how fast an account
can create new crates. If you hit that limit when adding a crate, wait and retry.
[CHANGELOG.md](../CHANGELOG.md) lists the changes in each release.

## Changes to the gpui crates

The Apache License requires a notice in modified files. Each upstream file changed by this fork
starts with a line saying Mesa Hills Research modified it. Add the same line when you change
another upstream file.

### Variable font weights

In the snapshot from Zed, the text system used on Linux and Android selected the right face for
a requested weight but always drew variable fonts at the default weight. For example, Ubuntu
Sans Mono Bold came out Regular.

In `mhr-gpui-wgpu`, `src/cosmic_text_system.rs` now assigns each weight of a variable face its
own `FontId`. GPUI shapes and rasterizes that face at the requested position on the `wght` axis.
Italic still uses the family's italic face. The other axes (`ital`, `slnt`, and `wdth`) keep their
defaults because cosmic-text shapes along `wght` alone.
See `crates/gpui_screenshot/tests/variable_fonts.rs` for the tests.

### Screenshot test support

The `test-support` feature in `mhr-gpui` and `mhr-gpui-wgpu` enables screenshot tests. See
[screenshots.md](screenshots.md#changes-to-the-gpui-crates) for details.

The same feature lets tests use accessibility. `Window::simulate_a11y_activation`, `a11y_tree`, and
`simulate_a11y_action` in `src/window.rs` do what the platform's adapter does. Only GPUI's own tests
could do so before. See `crates/gpui_screenshot/tests/accessibility.rs`.

### Recent files in Windows jump lists

Zed lists folders, so `App::update_jump_list` still uses the title "Recent Folders" and a folder
icon for each entry. Use `App::update_jump_list_with` to supply a `JumpListRecent`. It sets the
title and icon and controls whether Windows adds its own Recent category below the entries.
Choose a folder icon, the app's icon, or an icon from a file. `Platform::update_jump_list` takes
the `JumpListRecent`.

`App::add_recent_document` now calls `SHAddToRecentDocs` on Windows. It passes the process's
AppUserModelID if available. When the user disables recent items and Windows rejects the recent
entries, the jump list keeps its tasks.

The changes are in `src/platform.rs` and `src/app.rs` in `mhr-gpui` and in `src/destination_list.rs`
and `src/platform.rs` in `mhr-gpui-windows`. The copy of `platform.rs` under `vendor/gpui` in
`mhr-gpui-apple` includes the same changes.

### The golden ratio

In `mhr-gpui`, `phi()` in `src/geometry.rs` returns `f32::consts::GOLDEN_RATIO`. It has the same
`f32` value as the literal `1.618_034` that Clippy rejects in Rust 1.99. The copy under
`vendor/gpui` in `mhr-gpui-apple` uses the constant too.

### Zed's forks on crates.io

Zed's manifests specify both a Git revision and a crates.io version for its forks of font-kit,
xim, scap, and wasm_thread. Published crates use the crates.io release. To use those same sources
for local builds and tests, this fork specifies only crates.io versions in the workspace
`Cargo.toml` and the manifests of `mhr-gpui` and five related crates.

For font-kit, xim, and scap, the releases match the Git revisions. In wasm_thread 0.3.3, web
workers start wasm-bindgen with positional arguments. wasm-bindgen still accepts them but logs a
deprecation warning in the console. A merge from `upstream` restores the Git revisions on lines
that upstream changed.

### Throttled animations

`Animation::with_max_fps` used to set a separate timer for each animation. Animations that
started at different times drew in different frames. Two spinners capped at 30 fps could draw
60 frames a second.

GPUI now schedules frames at intervals of `1 / max_fps` from the app's animation epoch. Throttled
animations in the same window share a timer when they're due at the same time. See
`src/elements/animation.rs` and `src/window.rs` in `mhr-gpui`. The copy of `window.rs` under
`vendor/gpui` in `mhr-gpui-apple` includes the change.

### List scrollbars

`ListState` used to count unmeasured items as 0px tall. The scroll range grew as the list drew
more items. The thumb shrank and jumped back during scrolling. When dragged, it slipped away
from the pointer and could reach the top of the track before the list reached the first item.

An unmeasured item now contributes its size hint or, without a hint, the mean height of items
with known heights. A one-for-one replacement or a width change that invalidates the measurement
leaves the old height in place as an estimate.

The thumb moves in proportion to the distance left to the end of the list in the direction of
travel. New measurements change its speed rather than its position. Both ends of the track
correspond to the ends of the list.

Over one viewport of scrolling, the thumb's speed changes by at most half its value. Corrections
spread over several steps. If the thumb gets too far ahead or behind, it catches up gradually
rather than snapping back. It stays on the track at any speed. During a drag the thumb keeps its
size and stays under the pointer.

Wheel and track scrolling through `set_offset_from_scrollbar` move the list by the requested
distance. The list's own wheel handler scrolls from the current position rather than the last
painted position. See `src/elements/list.rs` in `mhr-gpui` and the tests at the end of that file.

### Height estimates for list items

`List::estimate_item_heights` takes a closure that estimates an item's height at a given width.
For example, multiply the expected line count by the line height. The scrollbar uses estimates
for items the list hasn't drawn yet. This keeps the thumb moving evenly and at a steady size as
new items come into view.

The list requests estimates for new items and for every item after `ListState::remeasure` or a
width change. For an item measured at the old width, the list multiplies the measured height by
the ratio of the new estimate to the old one.

After `ListState::remeasure_items` or a one-for-one `splice`, changed items get new estimates too.
The list keeps the previous height until the next frame supplies an estimate. Using the mean of
the other heights could briefly shrink the scroll range past the reader's position. Once the
estimate arrives, a row that grew off screen contributes its new height. The scrollbar can
compute a thumb position while estimates are pending but doesn't use that position as the
starting point for the next move.

See `mhr-gpui`'s `src/elements/list.rs` and the tests at the end of the file. The tests in
`src/elements/list_smooth_tests.rs` measure how steadily the thumb moves through a transcript of
mixed rows with and without estimates.

### Nested cached views

Redrawing a cached view used to redraw every cached view inside it. GPUI now reuses the nested
view unless it received a notification or its bounds, content mask, or text style changed. When
GPUI reuses the entire parent view, its nested cached views move with it in the frame.

Only views drawn in the previous frame are eligible for reuse. If an element was hidden for a
frame, a cached view inside it redraws when the element reappears.

In `mhr-gpui` the changes are in `src/view.rs`, `src/window.rs`, and
`src/text_system/line_layout.rs`. See the tests at the end of `view.rs`. The copy of `window.rs`
under `vendor/gpui` in `mhr-gpui-apple` includes the changes.

### Natural text width

When asked for its size without a width constraint, a text element used to return the size of its
last wrapped layout. A box sized to fit its text could stay as narrow as an earlier layout.

GPUI now measures the text without wrapping and keeps the previous layout too. If each frame
measures the natural width before laying out the text at a narrower width, GPUI only needs to
lay out the text once at each width. See `src/elements/text.rs` in `mhr-gpui` and the tests at
the end of the file.

### Font family lookup

Use `TextSystem::has_font_family` to check whether a family is installed. Previously this required
listing every family with `all_font_names`. The new method looks up the family the same way GPUI
resolves the family of a `Font`. Platform text systems without a custom lookup search
`all_font_names` by default.

The API is in `src/text_system.rs` and `src/platform.rs` in `mhr-gpui`. The copy of `platform.rs`
under `vendor/gpui` in `mhr-gpui-apple` includes the change. The platform lookups are in:

- `mhr-gpui-wgpu` in `src/cosmic_text_system.rs`
- `mhr-gpui-windows` in `src/direct_write.rs`
- `mhr-gpui-macos` in `src/text_system.rs`

`crates/gpui_screenshot/tests/font_families.rs` tests the lookup on Linux.

### Accessibility nodes in cached views

Reusing a cached view used to omit all its nodes from the tree sent to the screen reader. This
affected both top-level and nested views.

The builder now keeps the previous frame's nodes and their depths. `Window::prepaint_index` and
`Window::paint_index` record the positions of each view's nodes and action listeners. When GPUI
reuses a view, it copies the node range into the new frame under the node being built. The copy
preserves bounds, focus handles, focus, and the active descendant. GPUI moves the action listeners
along with the view just as it does for mouse listeners.

GPUI can't reuse a cached view if the previous frame had no nodes. This happens on the first
frame after accessibility starts. If a list item requests a scroll and the list draws its items
again, `Window::transact` rolls back the nodes from the first pass.

See `src/window.rs`, `src/view.rs`, and `src/window/a11y.rs` in `mhr-gpui`. The copy of `window.rs`
under `vendor/gpui` in `mhr-gpui-apple` includes the changes.

### Paint animations

Animations used to notify the view containing the element. Each frame redrew that view and its
ancestors. `AnimationExt::with_paint_animation` lays out and prepaints the element once. Each
frame it paints the element with a `PaintEffect` derived from the animation value. The effect
controls opacity and sprite rotation.

`Scene` keeps a stack of effects. It applies them to a copy of each primitive for drawing and
stores the original primitive in the paint operations. `Frame::paint_effects` records the range of
operations painted by each element and the animation timing. `PaintIndex` stores a position in
those records.

`Window::reuse_paint` copies a reused view's records and adjusts the operation ranges. It
recomputes the effects at the current frame time and pushes and pops each effect around its own
operations during replay.

After drawing, the window requests the next frame if a recorded animation is still running. For a
throttled animation it sets a timer for the next scheduled frame instead. That frame draws the
root view without notifying any views.

See `src/elements/animation.rs`, `src/scene.rs`, and `src/window.rs` in `mhr-gpui` and the tests at
the end of `animation.rs` and `scene.rs`. The copies of `scene.rs` and `window.rs` under
`vendor/gpui` in `mhr-gpui-apple` include the changes.
`crates/gpui_screenshot/tests/spinner_frames.rs` times a spinner in a pane of rows.

### Translation in paint effects

`PaintEffect::translation` uses logical pixels. `Scene` adds the translations of the effects
around a primitive. It moves the `bounds` of every primitive, the `element_bounds` of shadows, and
the vertices of paths. For a transformed sprite, it applies the translation in the transformation
matrix after rotation. Nested effects then compose exactly. The content mask stays in place.

Culling and draw order use the position where the primitive is drawn. GPUI keeps primitives
hidden by an effect in the paint operations. A cached view can then show them again when it
replays the operations with a different translation. Both callers of `Scene::push_effect` in
`window.rs` pass the window's scale factor to scale the translation.

See `src/scene.rs`, `src/window.rs`, and `src/elements/animation.rs` in `mhr-gpui`. The copies of
`scene.rs` and `window.rs` under `vendor/gpui` in `mhr-gpui-apple` include the changes. Tests at
the end of `scene.rs` and `animation.rs` include a cached view that replays a nested slide over
successive frames.

### Cached list items with measured heights

`Entity::cached_measured` and `AnyView::cached_measured` embed a view at its measured height.
`cached` takes the size from a style instead. `Drawable::layout_as_root` passes the available
space to the view at the root of the layout.

GPUI reuses the measured height if the view is clean, the window isn't refreshing, and the width,
text style, and rem size match the previous measurement. The layout then consists of a leaf at
that height. Otherwise the view renders during layout inside a box with the view's style. Layout
determines the box's height and `ViewElementState` stores the measurement.

See `src/view.rs`, `src/element.rs`, and `src/window.rs` in `mhr-gpui`. The copy of `window.rs`
under `vendor/gpui` in `mhr-gpui-apple` includes the changes. Tests at the end of `view.rs` compare
lists of cached rows with plain lists during notifications, scrolling, resizing, changes to text
style and list width, and following the end.
`crates/gpui_scroll_harness/src/animated_rows.rs` times a list of 1,043 rows with one animated row.

### Shaping long lines in segments

Shaping a long plain paragraph as a single line took time proportional to its length after every
edit. GPUI reshaped a streamed reply in full for every new word.

If `PlatformTextSystem::shapes_words_independently` returns true, GPUI can split lines of 1 KB or
more into segments after spaces. It shapes each segment separately and joins the layouts. A
separate cache stores segments by text, font size, and font runs. Split points depend on nearby
words, so an edit affects only nearby splits. GPUI still shapes the entire line if it has a
forced width or contains right-to-left text, tabs, or control characters.

Only cosmic-text opts in. Linux and Android use it. Other platforms still shape entire lines:

- On macOS, CoreText kerns a letter against the preceding space even in Roboto. At 15px a split
  after a space can move the next word by up to 0.8px.
- On Windows, DirectWrite doesn't kern across a space. It takes the ascent from the first font
  of each line or segment, so the results can differ on lines with several fonts.

The segments produce the same glyphs as the whole line. GPUI uses each segment's reported width
to position the next one. The text system sums word widths for a segment but adds glyph advances
to a running `f32` total for a whole line. Rounding can shift positions by up to about 0.16px at a
split in 2 KB of monospace text. Over 90,000px the whole line drifts farther from the exact sum,
so the segmented result is closer.

Wrapping depends on these positions. Tests laid out 300 random paragraphs of 1 to 10 KB at six
widths. In 23 of the 1,800 layouts (1.3%), a single word wrapped differently. In every case the
line ended within a fraction of a pixel of the wrap width.

`crates/gpui_screenshot/tests/segmented_shaping.rs` compares segmented and whole layouts of ASCII,
accented, Greek, Cyrillic, emoji, CJK, right-to-left, and Indic text. The same test will run on
DirectWrite and CoreText if they opt in. It adds words starting with A, T, V, W, or Y in fonts
including Arial, Times New Roman, and Helvetica. A font may kern a space against those letters.
In the same directory, `long_line_measure.rs` times paragraphs of 2, 20, and 100 KB.

The changes are in the following files:

- `mhr-gpui` uses `src/text_system/line_layout.rs`, `src/text_system/line_layout/segments.rs`, and
  `src/platform.rs`. The copy of `platform.rs` under `vendor/gpui` in `mhr-gpui-apple` includes
  the change.
- `mhr-gpui-wgpu` opts in through `src/cosmic_text_system.rs`.
- Under `test-support`, `src/gpui_windows.rs` in `mhr-gpui-windows` and `src/gpui_macos.rs` in
  `mhr-gpui-macos` expose the platform text systems to the test.

### Shift on symbol keys

On a US keyboard, Windows, Linux, and macOS report `Ctrl+Shift+\` as `ctrl-|`. They drop Shift
for keys other than letters and named keys. The web reports `ctrl-shift-|` instead.

`Keystroke::parse` preserves both Shift and `\` in `ctrl-shift-\`. The exact comparison of key
and modifiers in `should_match` prevented the binding from firing. Only
`WindowsKeyboardMapper::map_key_equivalent` converted the binding to `ctrl-|`, and only for a keymap
loaded through `KeyBinding::load` with the platform's keyboard mapper. `KeyBinding::new` and the
other platforms didn't do that conversion.

For the 21 US keys with two symbols, `should_match` now folds Shift into the symbol on both
keystrokes before comparing them. You can bind or type any of `ctrl-shift-\`, `ctrl-|`, and
`ctrl-shift-|` to match any of the three. Other modifiers must still agree.

A `KeybindingKeystroke` keeps its original spelling. Menus, palettes, and the Windows mapper's
display fields stay the same. Existing matches still work. Binding both spellings of a chord
creates two bindings for one keystroke with the usual ordering. In `src/keymap.rs`, `Unbind`,
`null`, `bindings_for_action`, and the pending-sequence check use the same folding through
`Keystroke::folded`. Either spelling can disable the other.

The symbols follow the US layout. A UK keyboard types `"` with Shift+2 and `~` on the `#` key.
German, French, and Czech layouts put many symbols on other keys or require AltGr. French and
Czech layouts send the digit for Ctrl+Shift+1. An app should bind the symbol the user's layout
sends. Without the keyboard mapper, `ctrl-shift-1` can't match on a French or Czech layout.

In `mhr-gpui`, see `src/platform/keystroke.rs` and the documentation in `src/keymap/binding.rs`.
The tests are at the end of `keystroke.rs`, `keymap.rs`, and `key_dispatch.rs`.

### Linux keyboard mapper

Linux used to return `DummyKeyboardMapper`, so only the US Shift rules above applied.
`DisplayConnection`, the X11 client, and the Wayland connection now implement `keyboard_mapper`.
Each client builds a `LinuxKeyboardMapper` from the xkb state it uses for key events. It uses the
effective layout just as `keyboard_layout` does.

The mapper handles the 21 US symbol keys and the extra ISO key to the left of Z. It maps a key
or its shifted symbol in a binding to the symbol the layout produces, as `WindowsKeyboardMapper`
does. For example, on a German layout `KeyBinding::load` with `cx.keyboard_mapper()` turns
`ctrl-shift-7` into `ctrl-/`. That's what Ctrl+Shift+7 sends on that layout.

The mapper skips keys unless both the unshifted and shifted characters are ASCII symbols or
digits. Letters keep their Shift modifier even on symbol keys (for example, French `m` on the US
`;` key). Keys with non-ASCII symbols also keep Shift and use the US mapping. Examples include
`£` on UK `3`, `§` on German `3`, and `ř` on Czech `5`. On the UK and German layouts, `ctrl-shift-3`
still maps to `ctrl-#`.

If the US Shift rules already give the same result, the binding keeps its spelling. A US layout
therefore changes nothing. Linux has no display fields, so a remapped binding displays the
symbol. The mapper ignores `use_key_equivalents` because Linux sends the US key for layouts
without ASCII keys. `KeyBinding::new` still uses the dummy mapper.

On macOS, `MacKeyboardMapper` still remaps only key equivalents. Reading the active layout there
would require `UCKeyTranslate`.

`KeyBinding::load` maps a binding once. After a layout change the binding keeps its original
mapping, so reload the keymap from `App::on_keyboard_layout_change`. Tests in
`src/linux/keyboard_mapper.rs` in `mhr-gpui-linux` compile keymaps by name for `us`, `de`, and `fr`
without a display.

### Test and example dependencies

The release tooling removes `[dev-dependencies]`, so tests in seven crates didn't build. The
fork restores Zed's test dependencies in the `Cargo.toml` files of `mhr-gpui`, `mhr-gpui-wgpu`,
`mhr-gpui-web`, `mhr-gpui-macos`, `mhr-gpui-macros`, `mhr-sum-tree`, and `mhr-zlog`.

`mhr-gpui-macros` depends on `gpui` by path without a version. Cargo omits that dependency from
the published manifest, so a new `mhr-gpui` release doesn't require a new `mhr-gpui-macros`.

The tests include three fonts from Zed's `assets/fonts` directory (IBM Plex Sans Regular and
Lilex Regular and Bold). The workspace keeps them and their licenses in `assets/fonts` outside
every crate, so Cargo doesn't package them.

The `mhr-gpui` examples build again with Zed's dev-dependencies. They use `env_logger`, `lyon`
with `extra`, `unicode-segmentation`, `mhr-gpui-platform`, and `mhr-reqwest-client`. The last two
are path dependencies without versions, so Cargo omits them from the published manifest.

### Modifier observers

A modifier change goes to the handlers on the focused element's dispatch path. When nothing has
focus, that path includes only the root node and the elements miss the event.

`Window::observe_modifiers_changed` registers a callback for every `ModifiersChanged` event.
`Window::dispatch_event` calls it after the elements have handled the event even if an element
stopped propagation. See the implementation and test in `mhr-gpui`'s `src/window.rs`. The copy
under `vendor/gpui` in `mhr-gpui-apple` includes the change.

### GPUI Kit package names

When an app depends on GPUI Kit, the macros resolve `gpui::` paths through it. They used to look
only for `gpui-kit`. Apps using `mhr-gpui-kit` instead got paths to a missing `gpui` crate.

In `mhr-gpui-macros`, `src/gpui_pre_facade_paths.rs` now tries `sitka-gpui`, `mhr-gpui-kit`, and
`gpui-kit`, the names the kit has been published under, newest first. Without a dependency rename, the app imports `mhr-gpui-kit` by its library name
`gpui_kit`. The macros use that name when proc-macro-crate returns the key `mhr_gpui_kit`.
Removing `test = false` from the crate's `Cargo.toml` enables its unit tests. One reads manifests
for sample apps.

### Animation timing

`with_animation`, `with_animations`, and animated image frames used real time. Springs, paint
animations, and synced animations used the executor's clock. Tests couldn't advance the first
group with `advance_clock` and had to sleep instead.

All now use the time of the frame being drawn. The delay before an image shows its loading
element uses the same clock. The loading element appears in the frame requested by its timer.
A one-shot animation ends in the frame drawn at its duration. The next animation in a sequence
starts in that frame. A zero-duration animation ends immediately like a zero-duration paint
animation.

`VisualTestContext::draw` sets the frame time before drawing. See `src/elements/animation.rs`,
`src/elements/img.rs`, `src/window.rs`, and `src/app/test_context.rs` in `mhr-gpui`. The copy of
`window.rs` under `vendor/gpui` in `mhr-gpui-apple` includes the change. Tests are at the end of
`animation.rs` and `img.rs`.

### Property tests with proptest from crates.io

`#[gpui::property_test]` passed `proptest_path` to the proptest macro as a string to match Zed's
Git revision. The attribute failed to expand with proptest 1.11 and 1.12 from crates.io. Version
1.11 has no `proptest_path` and 1.12 expects a path.

The workspace `Cargo.toml` now requires proptest 1.12. In `mhr-gpui-macros`, `src/property_test.rs`
passes a path and `Cargo.toml` enables `test-support` on `mhr-gpui` for the example tests. The
macro expansion calls helpers from that feature. In `mhr-gpui`,
`randomized_element_tree_matches_full_render` is a property test again as in Zed.

### Glyph colors at paint time

Glyph colors used to come only from text runs. Changing color started a new font run and forced
GPUI to shape the text again each time the color moved. On macOS, a font run boundary breaks
ligatures. Highlighting the current search match could change the glyphs, widths, and wrapping.

`TextLayout::paint_foreground_with_colors` paints laid-out text like `paint_foreground` but sets
glyph colors by byte range. Later ranges take precedence over earlier ones. A glyph spanning
several characters (for example, a ligature) takes the color of the first character. Underlines,
strikethroughs, and backgrounds keep the colors of their runs.

GPUI resolves ranges once per call. It uses sorted, disjoint ranges directly without allocating.
For other inputs, one sweep over the endpoints takes O(H log H) for H ranges. `paint_line` scans
forward through the ranges while glyphs arrive in byte order. For a glyph that precedes the last
one in byte order, it uses binary search. This happens in right-to-left text.

Tests at the end of `src/elements/text.rs` in `mhr-gpui` use a text system that joins "fi" into
one glyph within a font run and lays out Hebrew right to left. Tests at the end of
`src/text_system/line.rs` compare the resolved colors with painting each range in turn for random
sets of ranges.

### Queued list moves

Use `ListState::with_queued_moves` when the app controls whether the reader follows the end of a
list. A chat transcript is one example. `queue_move` schedules a move for the next layout. A move
can scroll, drag the thumb, jump to the end, start, or a given position, reveal a row, hold a row
in place, or close a gap below the end.

Layout applies moves in order using the rows it measures in that pass. Estimated heights affect
only the scrollbar thumb. The first drawn row starts on a whole device pixel. Moves use whole
device pixels and the list carries any fractional remainder over to the next delta. It discards
the remainder when the gesture reverses, ends, or pauses for a tenth of a second.

The app's `List::follow_end` closure receives a report of how far each move shifted the lines and
whether the end is visible. It decides how the frame handles the end. `ListState::report` keeps
the last frame's report.

The scroll range extends to the end of the content or the bottom of the view, whichever is lower.
If the content gets shorter, the gap below it remains and the thumb stays still. If the view
shrinks while following the end, the list uses up that gap before shifting lines up. When the
view grows back, the lines move back down by the amount they shifted up.

After a move sets the view's position, coasting (`ScrollWheelEvent::coasting`) has no effect.
Replacing the top row preserves the offset within it. If the width changes, the list preserves
the offset as a fraction of the row height. A row held in place keeps its drawn top across
splices that recreate it.

In this mode, the list's wheel handler, `scroll_by`, `scroll_to`, `scroll_to_end`,
`scroll_to_reveal_item`, and the scrollbar all queue moves. Other lists retain the previous layout
behavior, including Tail following.

See `src/elements/list.rs` and `src/elements/list_moves.rs` in `mhr-gpui`. The tests in
`src/elements/list_moves_tests.rs` run each case at pixel ratios 1, 1.25, 1.5, and 2.

### Scroll momentum

`ScrollWheelEvent::coasting` is set during the macOS momentum phase, DirectManipulation inertia,
and GPUI's own fling after a finger swipe. See `src/interactive.rs` and `src/gestures.rs` in
`mhr-gpui`, `src/events.rs` in `mhr-gpui-macos`, and `src/direct_manipulation.rs` in
`mhr-gpui-windows`.

### Painted text in tests

With `test-support`, `Window::painted_text` returns each row of text painted in the last frame.
Tests can track lines across frames using the device pixel row and column of the glyphs and the
content mask used when painting. See `src/window.rs` and `src/text_system/line.rs` in `mhr-gpui`.

### Glyph ink bounds

`Window::glyph_ink_bounds` measures where a glyph's ink falls relative to its origin on the
baseline. The result reflects how the platform paints the glyph at that font size in the window,
including hinting and color emoji. GPUI Kit uses these bounds to align text by its ink.

On Linux the text system returns the glyph's advance box for its typographic bounds. Raster
bounds use whole pixels and include even a faint fringe. Instead, GPUI locates each edge to a
fraction of a device pixel by finding the straight edge that would give the same pixel coverage.

GPUI asks the platform to rasterize the glyph once with the origin on a whole pixel and caches
the result. Rasterization runs on the window thread because Windows requires it for color glyphs.
See `src/text_system.rs` and `src/window.rs` in `mhr-gpui`. Tests at the end of `text_system.rs`
use a text system that rasterizes every glyph to a specified mask.

### Trimming text to its ink

`StyledText::text_box_trim` trims a text element's box like CSS `text-box-trim` with
`text-box-edge: cap alphabetic`. The box extends from the cap top of the first line to the
baseline of the last. For a single left-aligned line with wrapping disabled, GPUI also trims the
sides to the ink of the first and last visible glyphs.

If a line uses only fallback fonts (for example, Chinese text or an emoji), the box spans the
full height of the glyphs' ink. This includes marks raised or lowered during shaping. GPUI takes
cap heights and bearings from `glyph_ink_bounds` to account for hinting.

GPUI measures the box after shaping, wrapping, and truncating at the available width. Painting
and hit testing move with the box. If all the ink fits, GPUI shows the entire line even when the
advances and surrounding spaces wouldn't fit. A box as wide as the ink won't truncate the line.
The box height is an even number of device pixels with the last baseline at the bottom edge, so
its center falls on a pixel boundary like that of other even-height boxes.

See `src/elements/text.rs` and `src/text_system.rs` in `mhr-gpui`. The `text_box_trim_tests` use a
text system with a Latin font and taller fallback fonts for Chinese and emoji.

### SVG positioning

In `mhr-gpui`, `paint_svg` in `src/window.rs` centers a drawing on its element. It used to round
the drawing's origin in window coordinates with ties toward zero. A tall drawing in a square can
start above the element's top edge. If that origin also fell above the window, the drawing could
land one pixel lower.

GPUI now rounds the offset from the element's pixel-aligned origin with ties down. Drawings that
started below the top of the window stay where they were. The test at the end of
`src/elements/svg.rs` paints the same drawing at the top edge and farther down.

### Drag distance

A press on an element with `on_drag` became a drag once the pointer moved more than 2 px, and then
the click never came. In recordings of 14 people, 2.1% of quick clicks moved further than that, and
1.0% moved further than 4 px. The limit is now 4 px on an element with a click handler. Others, such as
a slider or a divider, have no click to lose and keep 2 px. `drag_distance` on an element sets the limit
for it.

### Repeats of a key

`KeystrokeEvent` in `src/app.rs` has `is_held`, which `src/window.rs` takes from the `KeyDownEvent`.
Interceptors run before key bindings, so they can keep a held key from running a binding again.
A keystroke that is replayed after a longer binding didn't match counts as a press.

On macOS, keys that type nothing go to the input method first and come back through
`do_command_by_selector` in `src/window.rs` of `mhr-gpui-macos`. That built a new event with `is_held`
set to false. It now passes on the event it got.

### Rounded clips

A content mask is a rectangle, so a child that reached a rounded corner covered it.
`Styled::clip_rounded` and `Window::with_rounded_content_mask` clip to the corners as well.

`Scene::push_rounded_clip` in `src/scene.rs` of `mhr-gpui` keeps a stack of clips. A primitive that a
corner cuts gets the number of its clip in `Scene::rounded_clips`, and each clip has the number of the
next one around it. Any other primitive has 0, because the content mask is enough for it. The number
is in a word that was padding, so no primitive grew. For quads and the vertices of paths that's the
padding of `Background`. A cached view that's replayed gets the clips of its new frame.

The fragment shaders multiply a primitive's alpha by the coverage of its clips
(`rounded_clip_coverage` in `shaders.wgsl`). Where the edges of several shapes coincide, they take the
smallest coverage, so the edge of a child is as dark as its parent's. In `mhr-gpui-wgpu` the clips
are in a storage buffer that grows as needed. WebGL2 has a uniform buffer for 256 of them, and what's
in further clips is clipped to rectangles. The buffer is part of the bind group with the globals and
is written only in frames with a rounded clip. `mhr-gpui-apple` and `mhr-gpui-windows` do
the same with a buffer for every fragment function, and `shaders.metal` and `shaders.hlsl` have the
same function.

See `crates/gpui_screenshot/tests/rounded_clip.rs` for the tests.

### Plain text for screen readers

Only `text!` gave a string an accessibility node. `InteractiveElement::aria_reads_text` turns that on
for every string and `StyledText` inside an element. `A11y::push_text` in `src/window/a11y.rs` of
`mhr-gpui` numbers the strings that a view draws under the same node, and the ID comes from that
number. A reused cached view brings its strings along with their numbers. A deferred draw keeps the
setting of the element that deferred it.

See `crates/gpui_screenshot/tests/accessibility.rs` for the tests.

### Shadows as in CSS

A drop shadow with a spread kept the corner radius of its element. `Window::paint_drop_shadows` in
`src/window.rs` of `mhr-gpui` now adds the spread to it. A radius smaller than the spread grows by
less, as CSS Backgrounds 3 says, and a sharp corner stays sharp.

`Style::paint` leaves the shadow out under an element that isn't opaque. Such a shadow has 2 in
`Shadow::inset`, and the shaders of all three renderers cut it at the edge of the element. Shadows of
opaque elements are drawn as before, because the element hides what's under it. An element that calls
`paint_drop_shadows` itself is expected to paint over them.

See `crates/gpui_screenshot/tests/shadows.rs` for the golden images.

### Fills under an opaque border

`Style::paint` draws the fill of an element, then its children, and then its border. The fill and
the border had the same edge. Where that covers part of a pixel, the border leaves the rest of the
pixel, and the fill showed there. `Window::paint_background` ends the fill up to a device pixel
earlier when an opaque, solid border goes around the whole element and a corner is round. Under any
other border the fill still reaches the edge.

### Limits on pictures

`Image::to_image_data` in `src/platform.rs` and `ImageAssetLoader` in `src/elements/img.rs` each had
a decoder. Both now call `src/image_decoder.rs` in `mhr-gpui`. It checks the size in the header before
it decodes, ends an animation at the first error or when its frames reach the limit, and gives the
decoder limits for its own buffers. The loader reads at most 64 MB more than the limit from a file or
a server.

A decoder that panics returns an error. OpenEXR isn't decoded, because its decoder takes no limits.
`AtlasState` in `src/platform.rs` refuses a picture larger than `AtlasBackend::max_tile_side` before
the renderer makes a texture for it.

The limit is `App::max_image_bytes`. The application's `SvgRenderer` holds it, because
`to_image_data` gets nothing else from the application.

### Dashed lines

`PathBuilder` in `src/path_builder.rs` of `mhr-gpui` adds up the dashes of a line in `f64`, because a
short dash far along a line is too small a step for `f32`. A path holds at most 16,383 dashes, because
its vertices have 16-bit indices. A line that would have more is solid.

### resvg 0.51

The snapshot uses resvg 0.46. Since 0.50, patterns, masks, and markers can refer back to themselves.
In 0.51 fonts come from a `usvg::FontResolver`, so `src/svg_renderer.rs` in `mhr-gpui` has one with
the fallbacks that were closures before.

### SVGs without files

`src/svg_renderer.rs` in `mhr-gpui` gives usvg a resolver that opens no files, so an SVG draws the
pictures in its `data:` URLs. It's the only place that makes usvg options. usvg takes fonts from the
database by family, and skips external XML entities and `@import`.

See `crates/gpui_screenshot/tests/svg_files.rs` for the tests.

### Opacity of underlines

`fs_underline` in `src/shaders.wgsl` of `mhr-gpui-wgpu` multiplied the color of an underline by its
alpha twice. The Metal and Direct3D shaders do so once.

### Letter heights of older fonts

`CosmicTextSystem::font_metrics` in `src/cosmic_text_system.rs` of `mhr-gpui-wgpu` measures the
outlines of "H" and "x" if the font's `OS/2` table is older than version 2, which added the two
heights.

### Limits on SVGs

usvg limits the elements of a document, and resvg the size of a layer. `src/svg_limits.rs` in
`mhr-gpui` also counts the elements that others refer to, once for each of them, and adds up the
layers that are held at a time. It measures the text before roxmltree parses it, the document before
usvg converts it, and the result before resvg draws it. A document with more than 16 levels of
elements is handled on a thread with a larger stack.

`resvg` is used without its `svgz` feature. `src/svg_limits.rs` unpacks compressed documents instead.

### Sizes of pictures

`Img::request_layout` in `src/elements/img.rs` of `mhr-gpui` gave every picture its aspect ratio as a
style. Taffy makes a leaf with an aspect ratio at least as tall as its width asks for, even if it has
a height. A picture with a width and a height now measures itself instead. The ratio still sets its
height if that's a percentage of an element without a height.

### Spaces at the end of a wrapped line

`LineLayout::compute_wrap_boundaries` in `src/text_system/line_layout.rs` of `mhr-gpui` wraps only at
a glyph that isn't a space, so the spaces before it can hang over the edge. `paint_line`,
`paint_line_background`, and `line_paint_bounds` in `src/text_system/line.rs` leave them out of the
line. At the end of the text, spaces still count where they fit, as with `white-space: pre-wrap`.

`LineWrapper::truncate_wrapped_line` follows the same rule, because it has to agree with the layout.
`LineWrapper::wrap_line` still counts the space. Editors use it, and a caret needs room behind the
space.

### Items for screen readers

`list` and `uniform_list` in `src/elements` of `mhr-gpui` draw only the items in view. While
accessibility is active, they add one on each side. The content mask of the list hides them. A
`ListState` also stores their heights, because `scroll_to_reveal_item` needs them. It ignores a
request to scroll from one of them unless the focus is in it.

See `crates/gpui_screenshot/tests/accessibility.rs` for the test.

### Direct3D without a window

`DirectXHeadlessRenderer` in `src/directx_renderer.rs` of `mhr-gpui-windows` draws into a texture
instead of a swap chain. `DirectXResources` therefore holds its swap chain as an `Option`. A window
always has one. Windows lists its software renderer, WARP, as the last graphics adapter, so tests
draw on a machine without a graphics card too.

## The mobile crate

`crates/gpui_mobile` tracks `main` in
[longbridge/gpui-mobile](https://github.com/longbridge/gpui-mobile). The last import was
`9075e3a`. To apply newer commits with their history:

```sh
git -C <gpui-mobile clone> format-patch --stdout 9075e3a..origin/main -- . ':!.github' \
  | git am -3 --directory=crates/gpui_mobile
```

Skip upstream's "Bump gpui-pre" commits because the workspace sets that version.

## Formatting

Format only the files you change. Use `cargo fmt -p mhr-gpui-mobile` or `rustfmt <file>`.
`cargo fmt --all` would reformat files generated by the release tooling, including
`crates/gpui_macros/src/gpui_pre_facade_paths.rs`. Every later import would then conflict with
those changes. CI checks formatting for every crate except `mhr-gpui-macros`.
