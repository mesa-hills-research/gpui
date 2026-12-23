# Changelog

Each release lists the crates it publishes. Crates that aren't listed stay at their earlier
version, and a requirement such as `version = "0.1"` picks up the newest 0.1.x of each.
[docs/upstream.md](docs/upstream.md#changes-to-the-gpui-crates) describes each change in more
detail.

## Unreleased

- A click on something that can also be dragged may move up to 4 px before it becomes a drag. The
  limit was 2 px, and hands move more than that in about 2 of 100 clicks. Those clicks did nothing.
  An element without a click handler, such as a slider or a divider, keeps the limit of 2 px.
- `drag_distance` on an element sets the limit for it.
- `KeystrokeEvent::is_held` tells an interceptor or an observer that a key repeats because it's held
  down. Only a key listener could see that before, and it runs after the key bindings. X11 doesn't
  tell a repeat from a press. If you construct a `KeystrokeEvent`, add the field.
- SVGs draw without reading files. An `<image>` or `<feImage>` shows a picture that the SVG holds in a
  `data:` URL.
- `clip_rounded` on an element clips its children to its rounded corners. `overflow_hidden` and
  `overflow_scroll` clip to a rectangle as before, and `clip_rounded` goes beside one of them.
  `Window::with_rounded_content_mask` does the same for an element that paints itself. It clips
  quads, text, pictures, paths, and shadows, and clips inside clips. Elements without it are drawn
  as before, at the same cost.
- Shadows look as in CSS. The corners of a shadow with a spread grow or shrink with it, where they kept
  the radius of the element. A shadow no longer shows through an element with a translucent fill or
  with none, such as a focus ring around a field.
- The fill of an element no longer shows as a thin line outside an opaque border at round corners.
- A decoded picture may take 256 MB with all its frames, which holds one of 8192 x 8192.
  `App::set_max_image_bytes` changes that, for example for an application that shows larger photos.
  `img` shows its fallback for a picture that takes more. An animation that breaks off or takes more
  keeps the frames before that.
- `img` shows its fallback for every picture that can't be decoded, and for one that's wider or taller
  than the largest texture of the graphics card.
- `img` no longer decodes OpenEXR.
- `SvgRenderer::with_max_image_bytes` sets the limit for the pictures decoded with that renderer.
- An animated WebP in an `Image` plays, as it does from a file. It showed its first frame.
- `PathBuilder::dash_array` draws a solid line if the line would have more than 16,383 dashes, or if
  the lengths are all zero or include a negative one. An empty array means a solid line too.
- SVGs are read and drawn by resvg 0.51 instead of 0.46. Patterns, masks, and markers may refer back
  to themselves. Text in an SVG is shaped by HarfRust, and filters take less time and memory. If you
  match on `ImageCacheError::Usvg` with `usvg` as a dependency of your own, update that to 0.51 too.
- `aria_reads_text` on an element lets a screen reader read the plain strings inside it, such as
  `div().child("Hello")`. They were silent, because a string has no accessibility node of its own.
  It's off by default. Text inside a control with a name is left out, so a button isn't read twice.
- `aria_disabled` tells a screen reader that an element can't be used.
- The macros find GPUI through the package `sitka-gpui`, the new name of our fork of GPUI Kit, before
  `mhr-gpui-kit` and `gpui-kit`.
- With `test-support`, a test can act as a screen reader. `Window::simulate_a11y_activation` turns
  accessibility on, `Window::a11y_tree` returns the tree of the last frame, and
  `Window::simulate_a11y_action` performs an action on one of its nodes.
- On macOS, `KeyDownEvent::is_held` is true for a held arrow key, Escape, Backspace, or F key too. It
  was false for every key that types no character.
- A translucent underline or strikethrough has the opacity it was given. On Linux and on the web, the
  opacity counted twice, so a line at 50% was drawn at 25%.
- On Linux and on the web, `TextSystem::cap_height` and `TextSystem::x_height` were 0 for a font that
  doesn't tell them, such as DejaVu Sans Mono. They're the heights of its "H" and "x" now, as in CSS.
- An SVG takes at most as much memory as any other picture, with everything it needs while it's drawn.
  One that would take more at its size is drawn smaller, at up to a fifth of it.
  `SvgRenderer::parse_svg` returns an error for a document with more than a million elements or 256
  levels, and `img` shows its fallback. An element counts once for each one that refers to it.
- An `img` with both a width and a height keeps them. One with `size_full` was taller than its box if
  the picture was, and so was one with a size in pixels.
- Style sheets and `style` attributes count toward the limits of an SVG by their length and their
  declarations.
- The space at the end of a wrapped line doesn't count, as in CSS. A word that fits on the line stays
  there, where it moved to the next one if the space after it didn't fit. Centered and right-aligned
  lines are placed by their words, and an underline, a strikethrough, or a background ends with the
  last word. On the second line of centered text and on those after it, they also began at the left
  edge instead of at the first word.
- `TextLayout::row_offset` and `WrappedLine::row_offset` return how far a line is moved to center or
  right-align it, for an element that draws on top of the text.
- `clip_rounded` works on a `list`.
- While a screen reader runs, `list` and `uniform_list` also draw the item above and the one below
  those in view. A screen reader only finds items that are drawn, so it couldn't move past the edge
  of the view.
- With `test-support`, `mhr-gpui-windows` has a `DirectXHeadlessRenderer`, and
  `gpui_platform::current_headless_renderer` returns it on Windows. A test can draw with Direct3D and
  read the picture, also on a machine without a graphics card.

## 0.2.1

Published as `mhr-gpui`, `mhr-gpui-wgpu`, `mhr-gpui-linux`, `mhr-gpui-windows`,
`mhr-gpui-macos`, `mhr-gpui-apple`, `mhr-gpui-web`, `mhr-gpui-platform` and
`mhr-gpui-screenshot`, the same nine as 0.2.0. They pin each other exactly, so an app that uses
several of them gets them all at 0.2.1. `mhr-gpui-macros` has no change and stays at 0.1.8, and
the other crates stay at 0.1.0.

### Lists

- A list laid out by queued moves that follows its end puts back the lines a shorter view moved up
  when the view grows back, and adds no blank below the end. It added blank after the view got
  shorter by more than its new height, as under a tall panel, after a scroll down or
  `ListMove::ToEnd` in the frame it got shorter, and after any shorter frame that followed with
  `Follow::ToEnd`. A blank that a move in that frame closed stays closed, and a row kept on its
  place stays where its move put it.

### Text

- `StyledText::text_box_trim` trims a text element's box to its ink, as CSS's `text-box-trim`
  does with `text-box-edge: cap alphabetic`, so alignment, gaps and padding measure from what the
  text paints. The box runs from the cap top of the first line to the baseline of the last, and
  across a single start-aligned line from its first glyph's ink to its last's. It's measured from
  the lines as shaped, wrapped and truncated at the width the text is given, and painting and hit
  testing move with it.
- `Window::glyph_ink_bounds` gives where a glyph's ink lands as the window paints it at a font
  size, from the glyph's origin on its baseline, with hinting and color glyphs included and each
  edge to a fraction of a device pixel. Typographic bounds and whole-pixel raster bounds can't
  stand in for it.

### SVG

- An SVG drawing that starts above its element, such as tall art in a square, paints at the same
  place relative to its element wherever the element is. It landed a device pixel lower when it
  started above the window's top edge.

## 0.2.0

Published as `mhr-gpui`, `mhr-gpui-wgpu`, `mhr-gpui-linux`, `mhr-gpui-windows`,
`mhr-gpui-macos`, `mhr-gpui-apple`, `mhr-gpui-web`, `mhr-gpui-platform` and
`mhr-gpui-screenshot`, the same nine as 0.1.9. They pin each other exactly, so an app that uses
several of them gets them all at 0.2.0. `mhr-gpui-macros` has no change and stays at 0.1.8, and
the other crates stay at 0.1.0.

The version moves to 0.2 because `ScrollWheelEvent` has a new public field, which breaks code that
writes one out field by field. An app moves its requirements on the nine crates to
`version = "0.2"`.

### Lists

- `ListState::with_queued_moves` lays a list out by the moves queued for its next frame
  (`ListState::queue_move`), such as the reader's scrolls, the scrollbar's thumb, the end, the
  start, a place, a row revealed, a row kept on its place and the blank below the end closed. The layout
  applies them in order over the rows it measures there, in whole device pixels, and reports what
  each did (`ListState::report`), from which the app decides what each frame does with the end
  (`List::follow_end`). The lines never move down by themselves. A shorter end leaves blank space
  below it until what comes fills it, a scroll down stops where the end meets the bottom edge, a
  coast after a move that placed the view moves nothing, and a view that gets shorter while
  following takes the blank first and gives back what it moved when it gets taller. A chat
  transcript that owns the reader's choice to follow is the list this is for. Lists that don't
  turn it on lay out as before.
- `ListState::measure_items` measures rows wherever they are in the next layout, and
  `ListState::item_height` gives a row's measured height, for an app that counts what came below
  the screen. `ListState::moves_waiting` says whether moves wait for the next layout.

### Input

- `ScrollWheelEvent::coasting` says whether an event is the motion after the fingers lifted,
  which is macOS's momentum phase, DirectManipulation's inertia on Windows and GPUI's own fling. A
  `ScrollWheelEvent` written out field by field needs the new field, which
  `..Default::default()` gives.

### Tests

- `Window::painted_text` gives each row of text the last frame painted, with the device pixel row
  and column its glyphs stand on and the content mask it was painted in.

## 0.1.9

Published as `mhr-gpui`, `mhr-gpui-wgpu`, `mhr-gpui-linux`, `mhr-gpui-windows`,
`mhr-gpui-macos`, `mhr-gpui-apple`, `mhr-gpui-web`, `mhr-gpui-platform` and
`mhr-gpui-screenshot`. They pin each other exactly, so an app that uses several of them gets them
all at 0.1.9. `mhr-gpui-macros` has no change and stays at 0.1.8, and the other crates stay at
0.1.0.

### Text

- `TextLayout::paint_foreground_with_colors` paints laid-out text with the glyphs in given byte
  ranges in their range's color, for a highlight such as the current match of a search. Colors in
  a text's runs split its font runs, which could change its glyphs, widths and wrapping, and
  shaped the text again each time they moved. The new method keeps the layout and changes only the
  color each glyph is painted in. Where ranges overlap, the later one wins. Underlines,
  strikethroughs and run backgrounds keep their runs' colors.

## 0.1.8

Published as `mhr-gpui`, `mhr-gpui-macros`, `mhr-gpui-wgpu`, `mhr-gpui-linux`,
`mhr-gpui-windows`, `mhr-gpui-macos`, `mhr-gpui-apple`, `mhr-gpui-web`, `mhr-gpui-platform` and
`mhr-gpui-screenshot`, the same ten as 0.1.7. They pin each other exactly, so an app that uses
several of them gets them all at 0.1.8. The other crates stay at 0.1.0.

### Animation

- `with_animation`, `with_animations` and the frames of animated images go by the time of the
  frame being drawn, as springs and paint animations do. They read the real clock, so under a test
  executor `advance_clock` didn't move them and a test had to sleep. Every animation in a frame is
  now at the same point, and tests drive them all with `advance_clock`. Synced animations take the
  frame's time too.
- A one-shot animation ends in the frame drawn at its duration, so the next one of a chain starts
  from that frame instead of one frame later.
- An animation of no duration ends in its first frame. A one-shot draws its end and hands over to
  the next one of a chain, and a repeating one draws its start and stops.
- An image's loading element shows in the frame its timer asks for, under a test executor too.

### Macros

- `#[gpui::property_test]` expands with proptest from crates.io. It gave proptest's macro
  `proptest_path` as a string, which neither proptest 1.11 nor 1.12 takes. It now gives a path,
  and `mhr-gpui`'s `test-support` asks for proptest 1.12, the first release whose macro takes one.

### Test support

- `VisualTestContext::draw` sets the frame's time before it draws, so the animations it draws see
  the time `advance_clock` moved to.

## 0.1.7

Published as `mhr-gpui`, `mhr-gpui-macros`, `mhr-gpui-wgpu`, `mhr-gpui-linux`,
`mhr-gpui-windows`, `mhr-gpui-macos`, `mhr-gpui-apple`, `mhr-gpui-web`, `mhr-gpui-platform` and
`mhr-gpui-screenshot`, the same ten as 0.1.6. They pin each other exactly, so an app that uses
several of them gets them all at 0.1.7. The other crates stay at 0.1.0.

### Animation

- `PaintEffect` has a `translation`, in logical pixels, that moves everything an element paints
  (quads, shadows, underlines, paths, sprites and surfaces). A paint animation can now slide an
  element without drawing the view it is in. `PaintEffect::translation` makes one, and
  `with_opacity`, `with_rotation` and `with_translation` combine the three, so an element can
  fade as it moves. A rotation turns sprites about the element's centre first and the translation
  moves them after. The translations of nested elements add up.
- An effect changes what is painted. Hitboxes, bounds and focus stay where the element was laid
  out, and so does the clip it paints under. An element that slides out of its clip is cut by
  it, and shows again when a later frame moves it back.
- `Scene::push_effect` takes the window's scale factor as a third argument. `PaintEffect` has a
  new public field, so a struct literal needs `..PaintEffect::NONE`.
- Springs step by the time of the frame being drawn. They read the real clock when laid out,
  while paint animations and synced animations go by the frame's time. Under a test executor with
  its own clock, a spring stepped by the few microseconds between two draws, which rounds to no
  movement on a fast machine. Every spring in a frame now moves by the same amount, and tests can
  drive springs with `advance_clock`.

### Macros

- The test of the package-name lookup writes each made-up manifest to a folder of its own.
  `proc-macro-crate` caches an answer by the manifest's path and modification time, and on Windows
  a manifest rewritten within one tick of the file clock read as unchanged.

### Test support

- The tests of `mhr-bench-metrics` no longer depend on the machine. The page fault check maps its
  own pages and turns huge pages off for them, because a 4 MiB vector faults in two or three times
  with transparent huge pages on. The context switch check sleeps until it counts five switches,
  because a sleep that ends before the thread is scheduled out is not one. The hardware counter
  tests skip when Linux lists no description of an event, as some virtual machines do.

## 0.1.6

Published as `mhr-gpui`, `mhr-gpui-macros`, `mhr-gpui-wgpu`, `mhr-gpui-linux`,
`mhr-gpui-windows`, `mhr-gpui-macos`, `mhr-gpui-apple`, `mhr-gpui-web`, `mhr-gpui-platform` and
`mhr-gpui-screenshot`. They pin each other exactly, so an app that uses several of them gets them
all at 0.1.6. The other crates stay at 0.1.0.

### Macros

- The macros find GPUI Kit under the name it is published as, `mhr-gpui-kit`. An app that gets
  GPUI through the kit has `#[gpui::test]`, `actions!` and the derives point their `gpui::` paths at
  it, and they looked for the package `gpui-kit` alone. A dependency on `mhr-gpui-kit`, with or
  without a rename, gave paths to a `gpui` the app doesn't have. They try `mhr-gpui-kit` first and
  `gpui-kit` second, so an app that still depends on the old name builds as before.

### Test support

- `mhr-gpui-screenshot` is on crates.io. It renders GPUI views headlessly on Linux and compares
  them with golden PNGs, as [docs/screenshots.md](docs/screenshots.md) describes. It was a git
  dependency before, and its version follows `mhr-gpui`'s from 0.1.6.

## 0.1.5

Published as `mhr-gpui`, `mhr-gpui-wgpu`, `mhr-gpui-linux`, `mhr-gpui-windows`,
`mhr-gpui-macos`, `mhr-gpui-apple`, `mhr-gpui-web` and `mhr-gpui-platform`. They pin each other
exactly, so an app that uses several of them gets them all at 0.1.5. The other crates stay at
0.1.0.

### Key bindings

- `Unbind`, `null`, the shortcut a menu shows and the pending-sequence check now read Shift on a
  symbol key the way matching does. 0.1.4 made `ctrl-shift-\` and `ctrl-|` one chord for a typed
  keystroke, but these compared the spelling, so `Unbind` of `ctrl-|` left a binding written
  `ctrl-shift-\` in place. `bindings_for_action` kept showing a shortcut that `null` or `Unbind`
  had disabled in the other spelling, and a sequence disabled in the other spelling still waited
  for its next key. A chord can be written either way throughout a keymap.
- On Linux, a keymap loaded with `KeyBinding::load` and `cx.keyboard_mapper()` reads Shift on a
  symbol key the way the active layout types it, on X11 and Wayland. The platform returned the dummy
  mapper, so `ctrl-shift-7` meant Ctrl+& on every layout and never fired on a German keyboard, where
  Shift+7 types `/`. The new mapper reads the 21 symbol keys of a US keyboard, and the ISO key left
  of Z, from the xkb layout in use, as the Windows mapper does. A binding that the US reading
  already gets right stays as written, so a US layout and the way a binding shows are unchanged. A
  key that types a non-ASCII symbol, such as `£` on a UK keyboard, keeps the US reading. A binding
  keeps the keys it was loaded with, so an app loads its keymap again when
  `App::on_keyboard_layout_change` fires. `use_key_equivalents` has no effect on Linux. macOS keeps
  its mapper, which only remaps key equivalents.

### Keyboard

- `Window::observe_modifiers_changed` calls back after every change of the modifier keys or of Caps
  Lock in a window, whatever has focus. Element handlers such as `on_modifiers_changed` hear a
  change only along the focused element's path, which is the root alone while nothing has focus, so
  an app that reacts to a held modifier, such as underlining menu access keys while Alt is down, had
  to poll `Window::modifiers`. The callback runs after the elements have seen the change, even when
  one of them stops it, and dropping the returned `Subscription` ends it.

### Test support

- `gpui_windows::text_system` and `gpui_macos::MacTextSystem` give a test the platform's
  text system, with the crate's `test-support` feature (and `font-kit` on macOS).

## 0.1.4

Published as `mhr-gpui`, `mhr-gpui-wgpu`, `mhr-gpui-linux`, `mhr-gpui-windows`,
`mhr-gpui-macos`, `mhr-gpui-apple`, `mhr-gpui-web` and `mhr-gpui-platform`. They pin each other
exactly, so an app that uses several of them gets them all at 0.1.4. The other crates stay at
0.1.0.

### Key bindings

- A binding with Shift on a symbol key, such as `ctrl-shift-\`, matches the symbol the platforms
  send. Windows, Linux and macOS send Ctrl+Shift+\ on a US keyboard as `ctrl-|`, and the web sends
  `ctrl-shift-|`. A binding written with Shift on the key matched neither, so it could not fire,
  except on Windows in a keymap loaded with the platform's keyboard mapper.
  `Keystroke::should_match` now reads Shift on one of the 21 symbol keys of a US keyboard as the
  symbol it types, so `ctrl-shift-\`, `ctrl-|` and `ctrl-shift-|` are one chord whichever is bound
  or typed. A binding shows as written, a keystroke that matched before still matches, and letters
  and named keys keep their Shift. A chord bound in both spellings is two bindings for one
  keystroke, ordered like any two. Where a layout's Shift types another symbol, such as `"` on
  Shift+2 of a UK keyboard, bind the symbol the layout sends. The documentation of
  `KeyBinding::new` says what to write.

## 0.1.3

Published as `mhr-gpui`, `mhr-gpui-wgpu`, `mhr-gpui-linux`, `mhr-gpui-windows`,
`mhr-gpui-macos`, `mhr-gpui-apple`, `mhr-gpui-web` and `mhr-gpui-platform`. They pin each other
exactly, so an app that uses several of them gets them all at 0.1.3. The other crates stay at
0.1.0.

### Lists

- A list given height estimates keeps the height an item had when the item changes, until its
  next frame estimates the item again. An item invalidated by `remeasure_items` or replaced by a
  one-for-one `splice` counted the mean height of the other items in the meantime. A reply that
  streamed in below the reader made the scroll range too short for that moment, and the reader's
  place fell beyond its end. Reading the scrollbar then moved the thumb to the end of its track and
  left it there, and a turn of the wheel through `set_offset_from_scrollbar` could move the list by
  hundreds of pixels. The scrollbar still gives a position while items wait for an estimate, but
  doesn't keep it as the place the thumb moves on from.
- The scrollbar's thumb stays on its track. A thumb that moved down with more speed than the list
  had distance left to the end went past 1, and the offset the scrollbar showed went past the end of
  its range. A wheel turn through `set_offset_from_scrollbar` then moved the list by the turn and
  by the excess as well.
- A turn of the wheel scrolls the list from where it is. The list's wheel handler scrolled from
  where the list was when it last painted, so a turn that came after another scroll in the same
  frame, by `scroll_by`, by `scroll_to` or through the scrollbar's offset, undid that scroll.

## 0.1.2

Published as `mhr-gpui`, `mhr-gpui-wgpu`, `mhr-gpui-linux`, `mhr-gpui-windows`,
`mhr-gpui-macos`, `mhr-gpui-apple`, `mhr-gpui-web` and `mhr-gpui-platform`. They pin each other
exactly, so an app that uses several of them gets them all at 0.1.2. The other crates stay at
0.1.0.

### Views

- A list that draws its items twice in a frame, as it does when an item asks to scroll, reports
  them to the accessibility tree once. Its second drawing pushed the nodes of the first again,
  which panicked in debug builds and left the first drawing's places in the tree in release builds.
- A cached view that is reused keeps its nodes in the accessibility tree. Every frame that
  reused one used to leave out its nodes, its focus and its action handlers, so a screen reader
  found holes where cached views were. The nodes are now copied from the previous frame along
  with the view's drawing. A cached view draws again when accessibility starts, to have nodes to
  copy afterwards. While accessibility is on, the window keeps one more frame of nodes and copies
  the tree once more in each frame. With accessibility off, a frame does no extra work.

### Animation

- `AnimationExt::with_paint_animation` animates how an element paints, its opacity and the
  rotation of its icons, without drawing the view it is in again. An animated element notified its
  view in every frame, so a spinner in a pane drew the whole pane, and every view above it, 60
  times a second. A paint animation makes a `PaintEffect` from the animation's value, and the
  window draws its root view in each frame and replays what the cached views drew with the
  effects applied. On a pane of 30, 120 and 480 rows, a frame in which a spinner turns took 0.26,
  0.32 and 0.65 ms, against 1.3, 4.2 and 17 ms when the spinner redraws the pane. Frames stop when
  the animations end or when `App::reduce_motion` is set, and `Animation::with_max_fps` draws
  them on the grid that throttled animations share. A view that holds a paint animation no longer
  draws in each frame, so code that counts that view's draws to measure the animation's frame rate
  counts fewer.

### Lists

- `Entity::cached_measured` and `AnyView::cached_measured` make a list item a cached view whose
  height is measured from its contents. A cached view took its size from its style alone, so a row
  of a list could not be one. Such a row renders when it is first shown, when it is notified, when
  the width it is laid out at or the text style around it changes, and when the window refreshes.
  Otherwise it reuses what it drew and the height it measured, so a row that animates redraws
  alone and the list's other rows stay as they were. On a list of 1,043 mixed rows, a frame in
  which one row animates took 0.15 ms with 14 rows in view, against 0.29 ms when every row is an
  element of the list's view, and 0.27 ms against 0.76 ms with 20 rows in view. The row has to be
  the item itself, since only the root of a layout knows its width. Anywhere else it renders in
  every frame, as an uncached view does.

### Text

- A long line of text is shaped in segments of a few hundred bytes on Linux and Android, and each
  segment is kept for later frames. A long paragraph that grows or changes by a word shapes the
  segment it touches instead of the whole paragraph. On a paragraph of 20 KB, a frame that adds
  a word takes 1.2 ms instead of 9.6 ms, and one that edits a word in the middle takes 1.0 ms
  instead of 9.0 ms. At 100 KB they take 2.7 and 2.9 ms instead of 51 and 52 ms. A paragraph
  drawn for the first time takes about 10% longer. The glyphs are those of the whole line.
  Positions can differ from the whole line's by float noise, up to about 0.16px at a cut in a line
  of monospace text, because each segment continues at the width the text system reports for it.
  Wrapping follows the positions, so a word can land on the other side of a line end than it did in
  0.1.1 when that line end sits within a fraction of a pixel of the wrap width. In a test of random
  paragraphs of 1 to 10 KB at six widths, 1.3% of the wraps put one word on the other line. Lines
  under 1 KB, lines with right-to-left text, tabs or control characters, and lines on other
  platforms are shaped whole. A text system opts in with
  `PlatformTextSystem::shapes_words_independently`.

## 0.1.1

Published as `mhr-gpui`, `mhr-gpui-wgpu`, `mhr-gpui-linux`, `mhr-gpui-windows`,
`mhr-gpui-macos`, `mhr-gpui-apple`, `mhr-gpui-web` and `mhr-gpui-platform`. They pin each other
exactly, so an app that uses several of them gets them all at 0.1.1. The other crates stay at
0.1.0.

### Lists

- A list's scrollbar thumb holds steady over rows that aren't drawn yet. Scrolling up a long
  list of rows of mixed heights used to shrink the thumb and make it jump back, a dragged thumb
  slid away from the pointer, and a thumb dragged to either end stopped short of it. A row that
  hasn't been measured now counts its size hint, or else the mean height of the rows that have.
  The thumb reaches both ends of the track together with the list, and it changes speed
  gradually when a row turns out taller or shorter than counted.
- `List::estimate_item_heights` takes a closure that estimates a row's height at a width, for
  example from its lines of text. The scrollbar counts the estimates for the rows that haven't
  been drawn, so the thumb keeps its size and moves evenly as the reader scrolls onto new rows.
  The list asks for estimates of new rows, of every row after `ListState::remeasure`, of every
  row when its width changes, and of rows that change through `ListState::remeasure_items` or a
  one-for-one `splice`. On a transcript of 1043 rows of 20 to 900px, the largest step of the
  thumb while scrolling up from the end went from 6.4 times the median step to 1.0 times.

### Views

- A cached view inside another cached view is reused when the view around it redraws. It redraws
  only when it was notified, a view inside it was notified, or its bounds, content mask or text
  style changed. Before, caching a view inside another one saved nothing. On a settings pane of
  8 cached groups of 6 rows of text, a frame in which one group changes now renders 1 group
  instead of 8 and takes 1.0 ms instead of 2.8 ms.
- A cached view under an element that was hidden for a frame no longer replays old paint when
  the element shows again. It draws again instead.

### Text

- Text measured without a width is laid out at its natural width. A box sized by its text, such
  as a chat message at the side of a column, used to stay as narrow as an earlier wrapped layout
  had made it.
- `TextSystem::has_font_family` says whether one font family is available, without listing every
  family with `all_font_names`. On a Linux machine with 231 families it takes 0.15 µs for a
  family that's there, against 38 µs for listing the families and searching them. A custom
  `PlatformTextSystem` gets a default that searches `all_font_names`.

### In the repository

`mhr-gpui-scroll-harness` measures and films how smoothly a list's scrollbar moves over a
transcript of mixed rows. It isn't published. The velocity tracker test in `mhr-gpui-mobile` gives
its samples their own times instead of sleeping between them, which made it fail on busy machines.

## 0.1.0

The first release of the fork, built on gpui-pre 0.3.8 (Zed `279fe070`). It adds a fix for
variable font weights on Linux and Android, test support for screenshot tests, recent files in
Windows jump lists, and throttled animations that share frames. It takes Zed's forks of font-kit,
xim, scap and wasm_thread from crates.io.
