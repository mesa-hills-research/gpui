# mhr-gpui-scroll-harness

The harness measures and films how smoothly the scrollbar moves as you scroll a `gpui::list` with
the mouse wheel. Row heights vary widely and the list hasn't measured most of them yet.

```sh
cargo run -p mhr-gpui-scroll-harness -- --out target/scroll-harness --film tail
```

The harness uses `mhr-gpui-screenshot` to render headlessly with Mesa's software Vulkan driver.
Text wraps using real fonts. See [docs/screenshots.md](../../docs/screenshots.md).

## What it measures

The harness generates a conversation with a coding agent from a fixed seed (7 unless you set
`--seed`). The transcript includes notices, collapsed tool calls, wrapped prose, bullet lists,
code blocks, open tool output, and image thumbnails. The list measures 800 by 600 pixels and draws
400 pixels ahead. The harness positions the scrollbar thumb the same way GPUI Kit does.

Each wheel step scrolls 60 pixels through GPUI Kit's `ScrollableMask` or the list's own handler.
At every step until the list reaches the other end, the harness compares the thumb's position
with the position it would have if the list knew every row's height.

| Scenario | What scrolls |
|---|---|
| `tail` | A long transcript from the end to the start and back down |
| `head` | A long transcript from the start to the end and back up |
| `medium` | Same as `tail` on a medium transcript. The thumb moves farther per step. |
| `tail-list` | Same as `medium` with the list's own wheel handler |
| `resize` | Same as `medium` on the way up. The list narrows before scrolling down with heights measured at the old width. |
| `short` | Same as `tail` on a transcript short enough to show changes in thumb length |

Each leg of a scenario scrolls from one end of the list to the other at a given width.
`report.txt` gives these measurements for each leg:

- Thumb travel per step (mean, spread, largest spike, and largest change between consecutive steps)
- Distance from the exact position and changes in thumb length
- Steps where the content moved more or less than requested
- Cost of the frame after each step and the rows measured in that frame
- Memory used by the list state

`trace-<scenario>.tsv` records every step and `chart-<scenario>.png` plots them. Use `--film` to
add a contact sheet (`film-<scenario>.png`) and a GIF of the frames around the largest step.

Use `--frames N` to allow time for thumb animations or for measuring rows ahead. The N frames
include the frame after each step and the idle frames that follow. The harness draws an idle
frame only on request (for example, from `Window::request_animation_frame`). Use `--refresh-idle`
to redraw every idle frame or `--settle N` to allow N idle frames between opening the window and
the first step. Compare frame costs only between builds with the same profile.

## Trying a change to the list

If a change to `ListState` needs data from the app, supply it in `src/adopt.rs`. For example, you
can estimate row heights from each row's kind, text, and line count. Use the actual heights to
establish bounds or generate hints with a specified error. For changes to the element API, use
`adopt::element`. It receives the `List` element on every frame.
