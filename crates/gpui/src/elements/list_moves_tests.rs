//! Tests for queued moves in a list that follows the end of a chat transcript. Lines never
//! move down on their own. If a gap opens below the end, it stays until new content fills it.
//! Scrolling down stops when the end reaches the bottom edge.
//!
//! Each move covers a whole number of device pixels. The tests use deltas in device pixels
//! and run at pixel ratios of 1, 1.25, 1.5, and 2.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::Duration,
};

use crate::{
    self as gpui, AnyWindowHandle, App, AppContext as _, Context, Follow, IntoElement as _,
    ListFrame, ListMove, ListOffset, ListState, Render, ScrollDelta, ScrollGesture,
    ScrollWheelEvent, Styled, TestAppContext, TouchPhase, VisualContext as _, VisualTestContext,
    Window, div, list, point, px, size,
};

use super::ListAlignment;

const SCALES: [f32; 4] = [1., 1.25, 1.5, 2.];
const WIDTH: f32 = 400.;
/// The view height in logical pixels. At every scale it spans a whole number of device
/// pixels.
const HEIGHT: f32 = 400.;

/// Returns a callback that uses each move's effect to track whether the reader wants to
/// follow the end or read earlier lines.
fn follower(choice: Rc<Cell<bool>>) -> impl FnMut(&ListFrame<'_>, &mut Window, &mut App) -> Follow {
    move |frame, _, _| {
        let was = choice.get();
        for effect in frame.moves {
            match effect.what {
                ListMove::Scroll { delta, .. } => {
                    if effect.moved > 0 {
                        choice.set(false);
                    } else if delta > px(0.) && effect.end_shows {
                        choice.set(true);
                    }
                }
                ListMove::Thumb { .. } => {
                    if effect.moved > 0 {
                        choice.set(false);
                    } else if effect.end_shows {
                        choice.set(true);
                    }
                }
                ListMove::ToEnd => choice.set(true),
                ListMove::ToStart | ListMove::To(_) | ListMove::Reveal(_) => {
                    if effect.moved != 0 {
                        choice.set(false);
                    }
                }
                _ => {}
            }
        }
        // If a move shifted the lines down or set their position, only the current end
        // counts. Otherwise, count the end as visible if it was in view before new output
        // arrived this frame.
        let placed = frame.moves.iter().any(|effect| {
            effect.moved > 0
                || matches!(
                    effect.what,
                    ListMove::KeepTop { .. }
                        | ListMove::To(_)
                        | ListMove::ToStart
                        | ListMove::Reveal(_)
                )
        });
        let shows = if placed {
            frame.end_shows
        } else {
            frame.end_showed || frame.end_shows
        };
        match (choice.get(), was) {
            (true, _) if frame.width_changed => Follow::ToEnd,
            (true, false) if shows => Follow::Again,
            (true, true) if shows => Follow::Yes,
            _ => Follow::No,
        }
    }
}

/// The view that draws the list.
struct TestList {
    state: ListState,
    heights: Rc<RefCell<Vec<f32>>>,
    choice: Rc<Cell<bool>>,
    padding: f32,
}

impl Render for TestList {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl crate::IntoElement {
        let heights = self.heights.clone();
        list(self.state.clone(), move |ix, _, _| {
            let height = heights.borrow().get(ix).copied().unwrap_or(0.);
            div().h(px(height)).w_full().into_any_element()
        })
        .follow_end(follower(self.choice.clone()))
        .w_full()
        .h_full()
        .pt(px(self.padding))
        .pb(px(self.padding))
    }
}

/// A list of rows with the given `heights` in a view of height `HEIGHT` at the test's pixel
/// ratio.
struct Rows {
    cx: VisualTestContext,
    state: ListState,
    heights: Rc<RefCell<Vec<f32>>>,
    choice: Rc<Cell<bool>>,
    scale: f32,
    width: f32,
    height: f32,
    padding: f32,
}

impl Rows {
    fn new(cx: &mut TestAppContext, heights: Vec<f32>, scale: f32) -> Self {
        let window: AnyWindowHandle = cx.add_empty_window().window_handle();
        cx.simulate_window_scale_factor_change(window, scale);
        let cx = VisualTestContext::from_window(window, cx);
        let state = ListState::new(heights.len(), ListAlignment::Top, px(100.)).with_queued_moves();
        state.queue_move(ListMove::ToEnd);
        let mut rows = Self {
            cx,
            state,
            heights: Rc::new(RefCell::new(heights)),
            choice: Rc::new(Cell::new(true)),
            scale,
            width: WIDTH,
            height: HEIGHT,
            padding: 0.,
        };
        rows.draw();
        rows
    }

    fn draw(&mut self) {
        let view = TestList {
            state: self.state.clone(),
            heights: self.heights.clone(),
            choice: self.choice.clone(),
            padding: self.padding,
        };
        let view = self.cx.update(|_, cx| cx.new(|_| view));
        self.cx.draw(
            point(px(0.), px(0.)),
            size(px(self.width), px(self.height)),
            |_, _| view.into_any_element(),
        );
    }

    /// Returns the screen position of each row's top in device pixels, starting with the
    /// first row drawn.
    fn tops(&self) -> Vec<(usize, f64)> {
        let mut tops = Vec::new();
        let mut ix = self.state.logical_scroll_top().item_ix;
        while let Some(bounds) = self.state.bounds_for_item(ix) {
            let top = f32::from(bounds.top()) as f64 * self.scale as f64;
            assert!(
                (top - top.round()).abs() < 0.01,
                "at {}: row {ix} at {top}, between device pixels",
                self.scale
            );
            tops.push((ix, top.round()));
            if f32::from(bounds.top()) > self.height {
                break;
            }
            ix += 1;
        }
        tops
    }

    /// Returns the screen position of the top of row `ix` in device pixels.
    fn top(&self, ix: usize) -> f64 {
        self.tops()
            .into_iter()
            .find(|(row, _)| *row == ix)
            .map(|(_, top)| top)
            .unwrap_or_else(|| panic!("row {ix} isn't drawn"))
    }

    /// Returns the height of the gap below the end in device pixels.
    fn blank(&self) -> f64 {
        let last = self.heights.borrow().len() - 1;
        let bottom = self.top(last) + (self.heights.borrow()[last] * self.scale) as f64;
        ((self.height - self.padding) * self.scale) as f64 - bottom
    }

    /// Scrolls by `delta` device pixels as part of `gesture`. A positive delta scrolls down.
    fn scroll(&mut self, delta: f64, gesture: ScrollGesture) {
        self.state.queue_move(ListMove::Scroll {
            delta: px((delta / self.scale as f64) as f32),
            gesture,
        });
    }

    /// Calls [`Self::tops`] to check that each row starts on a whole device pixel.
    fn assert_whole(&self) {
        self.tops();
    }
}

thread_local! {
    /// The start time for the test. All event times are relative to it.
    static START: scheduler::Instant = scheduler::Instant::now();
}

/// Returns a gesture event `ms` milliseconds after the test started.
fn moving(ms: u64) -> ScrollGesture {
    ScrollGesture {
        starts: false,
        ends: false,
        coasting: false,
        at: Some(START.with(|start| *start + Duration::from_millis(ms))),
    }
}

fn turns(count: usize) -> Vec<f32> {
    // Heights that are whole device pixels at 1.25 and 1.5 (multiples of 4).
    (0..count).map(|ix| [24., 48., 72., 36.][ix % 4]).collect()
}

#[gpui::test]
fn a_shorter_end_leaves_blank_and_moves_no_line(cx: &mut TestAppContext) {
    for scale in SCALES {
        let mut rows = Rows::new(cx, turns(40), scale);
        assert!(rows.choice.get());
        let before = rows.tops();
        let thumb = rows.state.scroll_px_offset_for_scrollbar();
        // The end gets 24 px shorter.
        let last = rows.heights.borrow().len() - 1;
        rows.heights.borrow_mut()[last] -= 24.;
        rows.state.remeasure_items(last..last + 1);
        rows.draw();
        assert_eq!(rows.tops(), before, "at {scale}");
        assert_eq!(rows.blank(), (24. * scale) as f64, "at {scale}");
        assert!(rows.state.report().end_shows);
        assert_eq!(
            rows.state.scroll_px_offset_for_scrollbar(),
            thumb,
            "the thumb moved at {scale}"
        );
        // New content fills the gap before pushing the lines up.
        rows.heights.borrow_mut()[last] += 12.;
        rows.state.remeasure_items(last..last + 1);
        rows.draw();
        assert_eq!(rows.tops(), before, "at {scale}");
        rows.heights.borrow_mut().push(36.);
        rows.state.splice(last + 1..last + 1, 1);
        rows.draw();
        let moved: Vec<f64> = rows
            .tops()
            .iter()
            .filter_map(|(ix, top)| {
                before
                    .iter()
                    .find(|(b, _)| b == ix)
                    .map(|(_, was)| top - was)
            })
            .collect();
        assert!(
            moved.iter().all(|up| *up == -(24. * scale) as f64),
            "at {scale}: {moved:?}"
        );
        assert_eq!(rows.blank(), 0., "at {scale}");
        rows.assert_whole();
    }
}

#[gpui::test]
fn a_scroll_down_with_blank_below_the_end_moves_nothing_and_follows(cx: &mut TestAppContext) {
    for scale in SCALES {
        let mut rows = Rows::new(cx, turns(40), scale);
        let last = rows.heights.borrow().len() - 1;
        rows.heights.borrow_mut()[last] -= 32.;
        rows.state.remeasure_items(last..last + 1);
        rows.draw();
        let before = rows.tops();
        // Scrolling up 10 pixels stops following and leaves part of the gap. Scrolling down
        // half a pixel resumes following from that position.
        rows.scroll(-10., ScrollGesture::step());
        rows.draw();
        assert!(!rows.choice.get(), "at {scale}");
        assert_eq!(rows.blank(), (32. * scale) as f64 - 10., "at {scale}");
        let read = rows.tops();
        rows.scroll(0.5, ScrollGesture::step());
        rows.draw();
        assert_eq!(rows.tops(), read, "at {scale}");
        assert!(
            rows.choice.get(),
            "a scroll down that leaves the end in sight follows, at {scale}"
        );
        // Further scrolling down leaves the lines in place.
        for _ in 0..5 {
            rows.scroll(40., ScrollGesture::step());
            rows.draw();
        }
        assert_eq!(rows.tops(), read, "at {scale}");
        let _ = before;
    }
}

#[gpui::test]
fn scrolls_below_a_device_pixel_wait_for_the_rest_of_their_gesture(cx: &mut TestAppContext) {
    for scale in SCALES {
        let mut rows = Rows::new(cx, turns(40), scale);
        let before = rows.tops();
        // Scroll up by 0.4 pixels three times in one gesture. Only the third step moves the
        // lines down one pixel.
        for (step, ms) in [(1, 0), (2, 16), (3, 32)] {
            rows.scroll(-0.4, moving(ms));
            rows.draw();
            let moved = rows.tops()[0].1 - before[0].1;
            if step < 3 {
                assert_eq!(moved, 0., "at {scale}, step {step}");
                assert!(rows.choice.get(), "at {scale}, step {step}");
            } else {
                assert_eq!(moved, 1., "at {scale}");
                assert!(!rows.choice.get(), "at {scale}");
            }
        }
        rows.assert_whole();
        // Alternating 0.4 pixels up and down leaves the lines in place.
        let mut rows = Rows::new(cx, turns(40), scale);
        let before = rows.tops();
        for ms in 0..10 {
            rows.scroll(-0.4, moving(ms * 32));
            rows.draw();
            rows.scroll(0.4, moving(ms * 32 + 16));
            rows.draw();
        }
        assert_eq!(rows.tops(), before, "at {scale}");
        assert!(rows.choice.get(), "at {scale}");
    }
}

#[gpui::test]
fn a_flick_past_the_end_stops_at_it_and_its_coast_moves_nothing(cx: &mut TestAppContext) {
    for scale in SCALES {
        for past in [0.3, 300.] {
            let mut rows = Rows::new(cx, turns(40), scale);
            rows.scroll(-200., ScrollGesture::step());
            rows.draw();
            assert!(!rows.choice.get());
            rows.scroll(200. + past, ScrollGesture::step());
            rows.draw();
            assert!(rows.choice.get(), "at {scale}, {past} past");
            assert_eq!(rows.blank(), 0., "at {scale}, {past} past");
            let end = rows.tops();
            for ms in 0..30 {
                rows.scroll(
                    5.,
                    ScrollGesture {
                        coasting: true,
                        ..moving(ms * 16)
                    },
                );
                rows.draw();
            }
            assert_eq!(rows.tops(), end, "at {scale}, {past} past");
        }
    }
}

#[gpui::test]
fn the_end_asked_for_drops_the_rest_of_a_coast(cx: &mut TestAppContext) {
    for scale in SCALES {
        let mut rows = Rows::new(cx, turns(60), scale);
        // Flick up and click to jump to the end while the list is still coasting.
        rows.scroll(-300., moving(0));
        rows.draw();
        rows.scroll(
            -40.,
            ScrollGesture {
                coasting: true,
                ..moving(16)
            },
        );
        rows.draw();
        assert!(!rows.choice.get());
        rows.state.queue_move(ListMove::ToEnd);
        rows.draw();
        let end = rows.tops();
        for ms in 0..30 {
            rows.scroll(
                -20.,
                ScrollGesture {
                    coasting: true,
                    ..moving(32 + ms * 16)
                },
            );
            rows.draw();
        }
        assert_eq!(rows.tops(), end, "at {scale}");
        assert!(rows.choice.get(), "at {scale}");
        // Fingers on the touchpad move the lines again.
        rows.scroll(-20., moving(600));
        rows.draw();
        assert_ne!(rows.tops(), end, "at {scale}");
        assert!(!rows.choice.get(), "at {scale}");
    }
}

#[gpui::test]
fn a_shorter_view_and_the_same_taller_one_put_every_line_back(cx: &mut TestAppContext) {
    for scale in SCALES {
        for blank in [0., 24., 120., 200.] {
            let mut rows = Rows::new(cx, turns(40), scale);
            let last = rows.heights.borrow().len() - 1;
            rows.heights.borrow_mut()[last] += 200.;
            rows.state.remeasure_items(last..last + 1);
            rows.draw();
            rows.heights.borrow_mut()[last] -= blank;
            rows.state.remeasure_items(last..last + 1);
            rows.draw();
            let before = rows.tops();
            // The last three cases shrink the view by more than half its height.
            for shorter in [72., 24., 260., 352., 400.] {
                rows.height = HEIGHT - shorter;
                rows.draw();
                rows.height = HEIGHT;
                rows.draw();
                assert_eq!(
                    rows.tops(),
                    before,
                    "at {scale}, {blank} blank, {shorter} shorter"
                );
            }
        }
    }
}

#[gpui::test]
fn a_readers_lines_stay_as_the_view_gets_shorter_and_taller_again(cx: &mut TestAppContext) {
    for scale in SCALES {
        for shorter in [72., 260., 400.] {
            let mut rows = Rows::new(cx, turns(40), scale);
            rows.scroll(-120., ScrollGesture::step());
            rows.draw();
            let (before, top) = (rows.tops(), rows.state.logical_scroll_top());
            rows.height = HEIGHT - shorter;
            rows.draw();
            assert_eq!(
                rows.state.logical_scroll_top(),
                top,
                "at {scale}, {shorter} shorter"
            );
            rows.height = HEIGHT;
            rows.draw();
            assert_eq!(rows.tops(), before, "at {scale}, {shorter} shorter");
            assert!(!rows.choice.get(), "at {scale}, {shorter} shorter");
        }
    }
}

#[gpui::test]
fn a_followers_scroll_down_as_the_view_gets_shorter_is_given_back(cx: &mut TestAppContext) {
    for scale in SCALES {
        for shorter in [72., 260.] {
            let mut rows = Rows::new(cx, turns(40), scale);
            let before = rows.tops();
            rows.scroll(40., ScrollGesture::step());
            rows.height = HEIGHT - shorter;
            rows.draw();
            assert_eq!(rows.state.report().follow, Follow::Yes, "at {scale}");
            rows.height = HEIGHT;
            rows.draw();
            assert_eq!(rows.tops(), before, "at {scale}, {shorter} shorter");
        }
    }
}

#[gpui::test]
fn the_end_asked_for_as_the_view_gets_shorter_stays_on_the_edge_as_it_grows_back(
    cx: &mut TestAppContext,
) {
    for scale in SCALES {
        for shorter in [72., 260.] {
            let mut rows = Rows::new(cx, turns(40), scale);
            let end = rows.tops();
            rows.scroll(-120., ScrollGesture::step());
            rows.draw();
            rows.state.queue_move(ListMove::ToEnd);
            rows.height = HEIGHT - shorter;
            rows.draw();
            assert_eq!(rows.state.report().follow, Follow::Again, "at {scale}");
            rows.height = HEIGHT;
            rows.draw();
            assert_eq!(rows.tops(), end, "at {scale}, {shorter} shorter");
        }
    }
}

#[gpui::test]
fn the_end_asked_for_as_the_view_gets_shorter_closes_the_blank_for_good(cx: &mut TestAppContext) {
    for scale in SCALES {
        for shorter in [24., 48., 260.] {
            let mut rows = Rows::new(cx, turns(40), scale);
            let last = rows.heights.borrow().len() - 1;
            rows.heights.borrow_mut()[last] += 200.;
            rows.state.remeasure_items(last..last + 1);
            rows.draw();
            rows.heights.borrow_mut()[last] -= 40.;
            rows.state.remeasure_items(last..last + 1);
            rows.draw();
            assert_eq!(rows.blank(), (40. * scale) as f64, "at {scale}");
            rows.state.queue_move(ListMove::ToEnd);
            rows.height = HEIGHT - shorter;
            rows.draw();
            assert_eq!(rows.state.report().follow, Follow::Yes, "at {scale}");
            assert_eq!(rows.blank(), 0., "at {scale}, {shorter} shorter");
            rows.height = HEIGHT;
            rows.draw();
            assert_eq!(rows.blank(), 0., "at {scale}, {shorter} shorter");
        }
    }
}

#[gpui::test]
fn a_row_kept_on_its_place_as_the_view_gets_shorter_stays_as_it_grows_back(
    cx: &mut TestAppContext,
) {
    for scale in SCALES {
        // Reducing the space above the row by 24 px adds 24 px to the gap below the end. The
        // view shrinks by less than the resulting gap.
        for (blank, shorter) in [(120., 72.), (40., 48.)] {
            let mut rows = Rows::new(cx, turns(40), scale);
            let last = rows.heights.borrow().len() - 1;
            rows.heights.borrow_mut()[last] += 200.;
            rows.state.remeasure_items(last..last + 1);
            rows.draw();
            rows.heights.borrow_mut()[last] -= blank;
            rows.state.remeasure_items(last..last + 1);
            rows.draw();
            let row = rows.tops()[4].0;
            let top = rows.top(row);
            rows.state.queue_move(ListMove::KeepTop {
                ix: row,
                by: px(-24.),
            });
            rows.height = HEIGHT - shorter;
            rows.draw();
            assert_eq!(rows.state.report().follow, Follow::Yes, "at {scale}");
            assert_eq!(rows.top(row), top - (24. * scale) as f64, "at {scale}");
            let kept = rows.tops();
            rows.height = HEIGHT;
            rows.draw();
            assert_eq!(
                rows.tops()[..kept.len()],
                kept[..],
                "at {scale}, {blank} blank, {shorter} shorter"
            );
        }
    }
}

#[gpui::test]
fn a_view_of_another_width_and_height_gives_back_what_it_took(cx: &mut TestAppContext) {
    for scale in SCALES {
        for shorter in [72., 260.] {
            // At the new width the rows wrap to the same heights or shrink by 12 px.
            for wrapped in [0., 12.] {
                let mut rows = Rows::new(cx, turns(40), scale);
                rows.width = WIDTH - 40.;
                rows.height = HEIGHT - shorter;
                for height in rows.heights.borrow_mut().iter_mut() {
                    *height -= wrapped;
                }
                rows.draw();
                assert_eq!(rows.state.report().follow, Follow::ToEnd, "at {scale}");
                rows.height = HEIGHT;
                rows.draw();
                assert_eq!(
                    rows.blank(),
                    0.,
                    "at {scale}, {shorter} shorter, {wrapped} shorter rows"
                );
                rows.assert_whole();
            }
        }
    }
}

#[gpui::test]
fn a_view_made_taller_at_another_width_uses_up_what_it_would_give_back(cx: &mut TestAppContext) {
    for scale in SCALES {
        let mut rows = Rows::new(cx, turns(40), scale);
        rows.width = WIDTH - 40.;
        rows.height = HEIGHT - 72.;
        rows.draw();
        rows.width = WIDTH;
        rows.height = HEIGHT;
        rows.draw();
        assert_eq!(rows.state.report().follow, Follow::ToEnd, "at {scale}");
        let before = rows.tops();
        rows.height = HEIGHT + 48.;
        rows.draw();
        assert_eq!(rows.tops(), before, "at {scale}");
        assert_eq!(rows.blank(), (48. * scale) as f64, "at {scale}");
    }
}

#[gpui::test]
fn a_taller_view_with_nothing_to_give_back_shows_blank(cx: &mut TestAppContext) {
    for scale in SCALES {
        let mut rows = Rows::new(cx, turns(40), scale);
        let before = rows.tops();
        rows.height = HEIGHT + 48.;
        rows.draw();
        assert_eq!(rows.tops(), before, "at {scale}");
        assert_eq!(rows.blank(), (48. * scale) as f64, "at {scale}");
        rows.state.queue_move(ListMove::ToEnd);
        rows.draw();
        assert_eq!(rows.blank(), 0., "at {scale}");
    }
}

#[gpui::test]
fn a_row_kept_on_its_place_keeps_its_top_and_moves_the_rows_above(cx: &mut TestAppContext) {
    for scale in SCALES {
        for reading in [false, true] {
            let mut rows = Rows::new(cx, turns(40), scale);
            if reading {
                rows.scroll(-120., ScrollGesture::step());
                rows.draw();
            }
            let row = rows.tops()[4].0;
            let (top, above) = (rows.top(row), rows.top(row - 1));
            // Opening the row adds 8 px of space above it.
            rows.heights.borrow_mut()[row] += 100.;
            rows.state.remeasure_items(row..row + 1);
            rows.state.queue_move(ListMove::KeepTop {
                ix: row,
                by: px(-8.),
            });
            rows.draw();
            assert_eq!(rows.top(row), top - (8. * scale) as f64, "at {scale}");
            assert_eq!(rows.top(row - 1), above - (8. * scale) as f64, "at {scale}");
            assert_eq!(rows.choice.get(), !reading, "at {scale}");
            rows.assert_whole();
        }
    }
}

#[gpui::test]
fn a_row_above_the_screen_that_grows_moves_no_line(cx: &mut TestAppContext) {
    for scale in SCALES {
        let mut rows = Rows::new(cx, turns(60), scale);
        rows.scroll(-400., ScrollGesture::step());
        rows.draw();
        let before = rows.tops();
        let above = before[0].0 - 3;
        rows.heights.borrow_mut()[above] += 37.;
        rows.state.remeasure_items(above..above + 1);
        rows.draw();
        assert_eq!(rows.tops(), before, "at {scale}");
    }
}

#[gpui::test]
fn a_row_on_the_screen_counts_at_the_height_it_draws_at(cx: &mut TestAppContext) {
    for scale in SCALES {
        // The last row grows by 24 px without a request to remeasure it. The list aligns the
        // new end with the bottom edge in the same frame.
        let mut rows = Rows::new(cx, turns(40), scale);
        let before = rows.tops();
        let last = rows.heights.borrow().len() - 1;
        let above = rows.top(last - 1);
        rows.heights.borrow_mut()[last] += 24.;
        rows.draw();
        assert_eq!(rows.blank(), 0., "at {scale}");
        assert_eq!(
            rows.top(last - 1),
            above - (24. * scale) as f64,
            "at {scale}"
        );
        // When the row shrinks by 24 px, `ToEnd` brings the end back to the bottom edge.
        rows.heights.borrow_mut()[last] -= 24.;
        rows.state.queue_move(ListMove::ToEnd);
        rows.draw();
        assert_eq!(rows.blank(), 0., "at {scale}");
        assert_eq!(rows.tops(), before, "at {scale}");
        rows.assert_whole();
    }
}

#[gpui::test]
fn a_followers_scroll_down_in_the_frame_the_end_grows_keeps_the_end_on_the_edge(
    cx: &mut TestAppContext,
) {
    for scale in SCALES {
        for down in [0.5, 5., 40.] {
            let mut rows = Rows::new(cx, turns(40), scale);
            let last = rows.heights.borrow().len() - 1;
            rows.heights.borrow_mut()[last] += 24.;
            rows.state.remeasure_items(last..last + 1);
            rows.scroll(down, ScrollGesture::step());
            rows.draw();
            assert!(rows.choice.get(), "at {scale}, {down} down");
            assert_eq!(rows.blank(), 0., "at {scale}, {down} down");
            assert_eq!(rows.state.report().follow, Follow::Yes, "at {scale}");
            rows.assert_whole();
        }
    }
}

#[gpui::test]
fn a_place_past_the_end_stops_where_the_end_meets_the_bottom_edge(cx: &mut TestAppContext) {
    for scale in SCALES {
        let mut rows = Rows::new(cx, turns(40), scale);
        let end = rows.tops();
        let last = rows.heights.borrow().len() - 1;
        rows.state.queue_move(ListMove::To(ListOffset {
            item_ix: last,
            offset_in_item: px(0.),
        }));
        rows.draw();
        assert_eq!(rows.blank(), 0., "at {scale}");
        assert_eq!(rows.tops(), end, "at {scale}");
        // If the shorter row leaves a gap below the end, keep the current position.
        rows.heights.borrow_mut()[last] -= 24.;
        rows.state.remeasure_items(last..last + 1);
        rows.draw();
        let blank = rows.blank();
        assert!(blank > 0., "at {scale}");
        rows.state
            .queue_move(ListMove::To(rows.state.logical_scroll_top()));
        rows.draw();
        assert_eq!(rows.blank(), blank, "at {scale}");
    }
}

/// A view that counts how many of its 2,000 rows it renders.
struct Counted {
    state: ListState,
    renders: Rc<Cell<usize>>,
}

impl Render for Counted {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl crate::IntoElement {
        let renders = self.renders.clone();
        list(self.state.clone(), move |_, _, _| {
            renders.set(renders.get() + 1);
            div().h(px(24.)).w_full().into_any_element()
        })
        .w_full()
        .h_full()
    }
}

#[gpui::test]
fn a_long_list_measures_only_the_rows_near_the_view(cx: &mut TestAppContext) {
    let window: AnyWindowHandle = cx.add_empty_window().window_handle();
    let mut cx = VisualTestContext::from_window(window, cx);
    let state = ListState::new(2000, ListAlignment::Top, px(100.)).with_queued_moves();
    let renders = Rc::new(Cell::new(0));
    let mut frame = |width: f32| {
        let view = Counted {
            state: state.clone(),
            renders: renders.clone(),
        };
        let view = cx.update(|_, cx| cx.new(|_| view));
        renders.set(0);
        cx.draw(
            point(px(0.), px(0.)),
            size(px(width), px(HEIGHT)),
            |_, _| view.into_any_element(),
        );
        renders.get()
    };
    // 400 px of 24 px rows and 100 px past each edge are about 21 rows.
    let most = 30;
    state.queue_move(ListMove::ToStart);
    for (step, width) in [400., 400., 401., 402.].into_iter().enumerate() {
        let rendered = frame(width);
        assert!(rendered <= most, "frame {step}: {rendered} rows rendered");
    }
    // Jump to the end, change the width, and jump back to the start. Each jump remeasures the
    // rows drawn in the last frame and measures the rows at the new position.
    state.queue_move(ListMove::ToEnd);
    assert!(frame(402.) <= 2 * most);
    assert!(frame(403.) <= most);
    state.queue_move(ListMove::ToStart);
    assert!(frame(403.) <= 2 * most);
}

#[gpui::test]
fn deltas_in_one_frame_or_in_many_end_on_the_same_lines(cx: &mut TestAppContext) {
    for scale in SCALES {
        let mut once = Rows::new(cx, turns(80), scale);
        let mut apart = Rows::new(cx, turns(80), scale);
        for ix in 0..6 {
            once.scroll(-130., moving(ix * 16));
            apart.scroll(-130., moving(ix * 16));
            apart.draw();
        }
        once.draw();
        assert_eq!(once.tops(), apart.tops(), "at {scale}");
        assert_eq!(once.choice.get(), apart.choice.get());
    }
}

#[gpui::test]
fn a_scroll_down_in_the_frame_the_end_grows_stops_at_the_new_end(cx: &mut TestAppContext) {
    for scale in SCALES {
        let mut rows = Rows::new(cx, turns(40), scale);
        rows.scroll(-60., ScrollGesture::step());
        rows.draw();
        let before = rows.tops();
        // The last row grows by 24 px as the reader scrolls back down the 60 pixels they
        // scrolled up.
        let last = rows.heights.borrow().len() - 1;
        rows.heights.borrow_mut()[last] += 24.;
        rows.state.remeasure_items(last..last + 1);
        rows.scroll(60., ScrollGesture::step());
        rows.draw();
        let up = before[0].1 - rows.tops()[0].1;
        assert_eq!(up, 60., "the lines move by the delta, at {scale}");
        assert!(!rows.choice.get(), "the new end doesn't show, at {scale}");
        rows.scroll(60., ScrollGesture::step());
        rows.draw();
        assert!(rows.choice.get(), "at {scale}");
        assert_eq!(rows.blank(), 0., "at {scale}");
    }
}

#[gpui::test]
fn the_thumb_dragged_up_reads_and_at_the_bottom_follows(cx: &mut TestAppContext) {
    for scale in SCALES {
        let mut rows = Rows::new(cx, turns(40), scale);
        let last = rows.heights.borrow().len() - 1;
        rows.heights.borrow_mut()[last] -= 40.;
        rows.state.remeasure_items(last..last + 1);
        rows.draw();
        let max = rows.state.max_offset_for_scrollbar().y;
        assert_eq!(
            rows.state.scroll_px_offset_for_scrollbar().y,
            -max,
            "the thumb sits at the bottom with blank, at {scale}"
        );
        rows.state.scrollbar_drag_started();
        rows.state
            .set_offset_from_scrollbar(point(px(0.), -(max - px(80.))));
        rows.draw();
        assert!(!rows.choice.get(), "at {scale}");
        rows.state.set_offset_from_scrollbar(point(px(0.), -max));
        rows.draw();
        rows.state.scrollbar_drag_ended();
        assert!(rows.choice.get(), "at {scale}");
    }
}

#[gpui::test]
fn moves_wait_for_the_next_layout(cx: &mut TestAppContext) {
    let mut rows = Rows::new(cx, turns(40), 1.);
    assert!(!rows.state.moves_waiting());
    rows.state.queue_move(ListMove::ToStart);
    assert!(rows.state.moves_waiting());
    rows.draw();
    assert!(!rows.state.moves_waiting());
    assert_eq!(rows.state.logical_scroll_top().item_ix, 0);
}

#[gpui::test]
fn a_wheel_event_reaches_the_list_as_a_move(cx: &mut TestAppContext) {
    let mut rows = Rows::new(cx, turns(40), 2.);
    let before = rows.tops();
    rows.cx.simulate_event(ScrollWheelEvent {
        position: point(px(100.), px(100.)),
        delta: ScrollDelta::Pixels(point(px(0.), px(30.))),
        touch_phase: TouchPhase::Moved,
        ..Default::default()
    });
    rows.draw();
    assert_eq!(
        rows.tops()[0].1 - before[0].1,
        60.,
        "30 logical pixels up at 2"
    );
    assert!(!rows.choice.get());
}
