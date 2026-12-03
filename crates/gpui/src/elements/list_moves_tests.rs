//! A list laid out by queued moves, as a chat transcript lays out the end it follows. The lines
//! never move down by themselves, blank space below the end stays until what comes fills it, a
//! scroll down stops where the end meets the bottom edge, and every move is a whole number of
//! device pixels. Each case runs at pixel ratios 1, 1.25, 1.5 and 2, with deltas in device
//! pixels.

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
/// The view's height, a whole number of device pixels at every ratio.
const HEIGHT: f32 = 400.;

/// The reader's choice, follow or read, as an app keeps it, set by what each move did.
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
        // Where the frame's moves left the lines, or moved them up, the end that showed still
        // shows, though output grew it in this frame. Where they moved the lines down or put
        // them somewhere, it shows only where it shows now.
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

/// A list of rows of `heights`, drawn `HEIGHT` tall at a pixel ratio.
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

    /// Each row's top on the screen, in device pixels, from the first drawn.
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

    /// The top of row `ix` on the screen, in device pixels.
    fn top(&self, ix: usize) -> f64 {
        self.tops()
            .into_iter()
            .find(|(row, _)| *row == ix)
            .map(|(_, top)| top)
            .unwrap_or_else(|| panic!("row {ix} isn't drawn"))
    }

    /// The blank below the end, in device pixels.
    fn blank(&self) -> f64 {
        let last = self.heights.borrow().len() - 1;
        let bottom = self.top(last) + (self.heights.borrow()[last] * self.scale) as f64;
        ((self.height - self.padding) * self.scale) as f64 - bottom
    }

    /// Scrolls by `delta` device pixels, down the list when positive, in `gesture`.
    fn scroll(&mut self, delta: f64, gesture: ScrollGesture) {
        self.state.queue_move(ListMove::Scroll {
            delta: px((delta / self.scale as f64) as f32),
            gesture,
        });
    }

    /// Every row drawn starts on a whole device pixel, which [`Self::tops`] checks.
    fn assert_whole(&self) {
        self.tops();
    }
}

thread_local! {
    /// The instant a test's clock starts at, which its events step from.
    static START: scheduler::Instant = scheduler::Instant::now();
}

/// A gesture's event, `ms` after the test's clock started.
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
        // What comes fills the blank first, then moves the lines up.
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
        // Up 10 reads and leaves part of the blank. Down 0.5 then follows from there.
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
        // Down from there moves nothing.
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
        // Three scrolls up of 0.4 in one gesture, of which the third moves the lines down 1.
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
        // Up 0.4 and down 0.4 again and again moves nothing.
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
        // A flick up, and the end clicked as it coasts.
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
            // From 260 shorter on, the view loses more than it keeps.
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
        // The space above a row shrinks by 24, which adds to the blank, as the view gets
        // shorter by less than that blank.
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
            // The rows wrap again at the new width, to the same heights or 12 shorter.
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
            // The row opens, and the space above it grows by 8.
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
        // The last row draws 24 taller, with no remeasure asked for. The end it grew comes up
        // to the bottom edge in the same frame.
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
        // It draws 24 shorter again, and the end asked for comes to the bottom edge with it.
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
        // With blank below a shorter end, the place the view has stays.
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

/// A view of 2,000 rows that counts the rows it renders.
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
    // The end, then another width, then the start. A jump measures the rows drawn in the last
    // frame again, and those at its new place.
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
        // The last row grows by 24 as the reader scrolls down by the 60 they went up.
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
