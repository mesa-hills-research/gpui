// Modified by Mesa Hills Research, as docs/upstream.md in mesa-hills-research/gpui describes.
//! Lists with queued moves ([`ListState::with_queued_moves`]) let the app decide whether to
//! follow the end. For example, a chat app can remember that a reader scrolled up to read
//! earlier messages while the list handles line positions.
//!
//! During layout the list applies moves to the rows it measures for the frame. Each move uses
//! whole device pixels. The list reports how far each move shifted the lines and whether the
//! end is visible. The app uses that report to decide whether to follow the end in this frame.
//!
//! Estimated heights affect only the scrollbar thumb. Lines never move down on their own. When
//! the content gets shorter, the gap below it stays until new content fills it. Scrolling down
//! stops when the end reaches the bottom edge.

use std::collections::{BTreeMap, HashMap};
use std::ops::Range;

use scheduler::Instant;
use sum_tree::{Bias, SumTree};

use super::{
    Count, ItemLayout, LayoutItemsResponse, ListItem, ListOffset, ListState, PendingScroll,
    RenderItemFn, StateInner,
};
use crate::{
    AnyElement, App, AvailableSpace, Edges, Pixels, ScrollDelta, ScrollWheelEvent, Size,
    TouchPhase, Window, px, size,
};

/// The timeout after the last event if the platform doesn't signal the end of a gesture.
const GESTURE_GAP: std::time::Duration = std::time::Duration::from_millis(100);

/// A move to apply during the next layout of a list with queued moves.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub enum ListMove {
    /// A scroll by `delta` from a wheel, touchpad, finger, or key. A positive delta scrolls down
    /// the list and moves the lines up. The list carries fractional device pixels over to the
    /// next delta in the same gesture.
    Scroll {
        /// The scroll distance. Positive values scroll down the list.
        delta: Pixels,
        /// The gesture that includes this scroll.
        gesture: ScrollGesture,
    },
    /// A drag of the scrollbar thumb to `to` or to the end of the track (`None`).
    Thumb {
        /// The list position calculated from estimated row heights.
        to: Option<ListOffset>,
    },
    /// Aligns the end with the bottom edge and closes any gap below it. If the items don't fill
    /// the view, aligns the start with the top edge instead.
    ToEnd,
    /// Aligns the start with the top edge.
    ToStart,
    /// Aligns the top edge with `offset_in_item` inside row `item_ix`.
    To(ListOffset),
    /// Scrolls just enough to reveal the row. If it's taller than the view, shows its top.
    Reveal(usize),
    /// Aligns the end with the bottom edge if a gap appears below the end and rows are hidden
    /// above the view. This can happen after rebuilding the rows for another view.
    CloseBlank,
    /// Moves the row's top by `by` from its position in the last frame. Rows above move with
    /// it. Use this to keep a line in place when the reader expands or collapses a row.
    KeepTop {
        /// The row.
        ix: usize,
        /// The change in the row's top position. Positive values move it down and negative
        /// values move it up.
        by: Pixels,
    },
}

impl ListMove {
    /// Converts a wheel or touchpad event at time `at` on the app's clock to a move. One wheel
    /// line corresponds to `line_height`.
    pub fn scroll_wheel(event: &ScrollWheelEvent, line_height: Pixels, at: Instant) -> Self {
        let delta = match event.delta {
            ScrollDelta::Pixels(delta) => delta.y,
            ScrollDelta::Lines(delta) => line_height * delta.y,
        };
        ListMove::Scroll {
            delta: -delta,
            gesture: ScrollGesture::of(event, at),
        }
    }

    /// Returns whether the move sets the view's position and ends any current coast.
    fn places(&self) -> bool {
        matches!(
            self,
            ListMove::ToEnd
                | ListMove::ToStart
                | ListMove::To(_)
                | ListMove::Reveal(_)
                | ListMove::CloseBlank
        )
    }
}

/// The maximum number of rows to sum individually when computing the distance of a move. Longer
/// jumps use the list's sum of measured and estimated heights without measuring intermediate
/// rows.
const COUNTED_ONE_BY_ONE: usize = 256;

/// The gesture associated with a scroll event.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct ScrollGesture {
    /// Whether the event starts the gesture (fingers down).
    pub starts: bool,
    /// Whether the event ends the gesture (fingers lifted or coasting ended).
    pub ends: bool,
    /// Whether motion continues under inertia after the reader lifts their fingers.
    pub coasting: bool,
    /// The event time on the app's clock. If the platform doesn't signal the end of a gesture,
    /// a tenth of a second without an event ends it.
    pub at: Option<Instant>,
}

impl ScrollGesture {
    /// Returns the gesture for a wheel or touchpad event received at `at`.
    pub fn of(event: &ScrollWheelEvent, at: Instant) -> Self {
        Self {
            starts: event.touch_phase == TouchPhase::Started,
            ends: matches!(event.touch_phase, TouchPhase::Ended | TouchPhase::Cancelled),
            coasting: event.coasting,
            at: Some(at),
        }
    }

    /// Creates a single-step gesture for input like a key press.
    pub fn step() -> Self {
        Self {
            starts: true,
            ends: true,
            coasting: false,
            at: None,
        }
    }
}

/// The result of applying one move.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct MoveEffect {
    /// The move.
    pub what: ListMove,
    /// The distance the lines moved in device pixels. Positive values indicate downward
    /// movement.
    pub moved: i32,
    /// Whether the end is visible after the move.
    pub end_shows: bool,
}

/// The information the app uses to decide whether to follow the end in this frame.
#[derive(Clone, Copy, Debug)]
#[non_exhaustive]
pub struct ListFrame<'a> {
    /// The frame's moves and their effects in the order they arrived.
    pub moves: &'a [MoveEffect],
    /// Whether the end was visible in the last frame as drawn.
    pub end_showed: bool,
    /// Whether the end is visible after applying the moves. This uses the heights measured in
    /// the current frame and includes output received since the last frame.
    pub end_shows: bool,
    /// Whether the list width changed since the last frame and the rows need to wrap again.
    pub width_changed: bool,
}

/// The app's choice of how to handle the end of the list in this frame.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum Follow {
    /// Leaves the lines where the moves put them and appends new content below them.
    #[default]
    No,
    /// Keeps lines in place until new content fills the gap below the end. Further content
    /// pushes the lines up to keep the end at the bottom edge. Shrinking the view also uses the
    /// gap first and then shifts lines up. When the view grows back, the lines move back down
    /// by the same amount.
    Yes,
    /// Resumes following as in [`Follow::Yes`]. Since the reader wasn't following before,
    /// growing the view doesn't undo shifts from earlier reductions in height.
    Again,
    /// Aligns the end with the bottom edge to close a gap, for example after a width change. If
    /// the view shrinks in this frame, growing it back reverses the shift as in
    /// [`Follow::Yes`].
    ToEnd,
}

/// The results of the last layout of a list with queued moves.
#[derive(Clone, Debug, Default, PartialEq)]
#[non_exhaustive]
pub struct ListReport {
    /// The moves and their effects in order.
    pub moves: Vec<MoveEffect>,
    /// The app's decision for this frame.
    pub follow: Follow,
    /// Whether the end is visible. No device pixel row of the content or its bottom padding may
    /// fall below the view's bottom edge.
    pub end_shows: bool,
    /// The distance in logical pixels from the bottom edge of the view to the end of the
    /// content including bottom padding. The list uses measured row heights where available and
    /// estimates elsewhere. A gap below the end gives a negative distance equal in magnitude to
    /// the gap's height.
    pub below: Pixels,
}

/// The state of a list laid out by queued moves.
#[derive(Default)]
pub(super) struct Moves {
    pub(super) queue: Vec<ListMove>,
    pub(super) report: ListReport,
    /// The fractional device pixel left over from the gesture, the direction of travel, and the
    /// time of the last delta.
    carry: f64,
    carry_down: bool,
    last_scroll: Option<Instant>,
    /// Whether a move set the view's position after coasting began.
    coast_ended: bool,
    /// The distance in device pixels that shrinking the view shifted the lines up while
    /// following. The lines move back down by this amount when the view grows back.
    give_back: f64,
    /// Rows drawn in the last layout and their top positions relative to the view's top.
    drawn: Vec<(usize, Pixels)>,
    /// Rows to measure in the next layout even if they're off screen.
    measure: Vec<Range<usize>>,
    /// The view's height in the last layout.
    height: Option<Pixels>,
}

impl Moves {
    /// Updates the record of drawn rows after replacing `old_range` with `count` rows. The
    /// first replacement starts at the top of the first replaced row.
    pub(super) fn splice(&mut self, old_range: &Range<usize>, count: usize) {
        self.drawn.retain_mut(|(ix, _)| {
            if old_range.contains(ix) {
                *ix == old_range.start && count > 0
            } else {
                if *ix >= old_range.end {
                    *ix = *ix - old_range.len() + count;
                }
                true
            }
        });
    }
}

impl ListState {
    /// Enables queued moves. The next layout applies moves from [`Self::queue_move`] in whole
    /// device pixels and records their effects in [`Self::report`]. The app decides whether to
    /// follow the end based on those effects through [`super::List::follow_end`]. The list's
    /// own follow mode has no effect.
    ///
    /// Lines never move down on their own. When the content gets shorter, the gap below it
    /// stays until new content fills it. Scrolling down stops when the end reaches the bottom
    /// edge.
    ///
    /// Estimated heights affect only the scrollbar thumb. After remeasurement or a width
    /// change, the list preserves the offset within the top row as a fraction of its height.
    pub fn with_queued_moves(self) -> Self {
        self.0.borrow_mut().moves = Some(Moves::default());
        self
    }

    /// Returns whether the list uses queued moves.
    pub fn has_queued_moves(&self) -> bool {
        self.0.borrow().moves.is_some()
    }

    /// Returns whether any moves are waiting for the next layout.
    pub fn moves_waiting(&self) -> bool {
        self.0
            .borrow()
            .moves
            .as_ref()
            .is_some_and(|moves| !moves.queue.is_empty())
    }

    /// Appends `what` to the queue for the next layout. Without queued moves the list applies
    /// supported moves immediately and ignores `CloseBlank` and `KeepTop`.
    pub fn queue_move(&self, what: ListMove) {
        let mut state = self.0.borrow_mut();
        if let Some(moves) = state.moves.as_mut() {
            moves.queue.push(what);
            return;
        }
        drop(state);
        match what {
            ListMove::Scroll { delta, .. } => self.scroll_by(delta),
            ListMove::Thumb { to: Some(to) } | ListMove::To(to) => self.scroll_to(to),
            ListMove::Thumb { to: None } | ListMove::ToEnd => self.scroll_to_end(),
            ListMove::CloseBlank => {}
            ListMove::ToStart => self.scroll_to(ListOffset::default()),
            ListMove::Reveal(ix) => self.scroll_to_reveal_item(ix),
            ListMove::KeepTop { .. } => {}
        }
    }

    /// Returns the effects of queued moves in the last layout.
    pub fn report(&self) -> ListReport {
        let state = self.0.borrow();
        state
            .moves
            .as_ref()
            .map(|moves| moves.report.clone())
            .unwrap_or_default()
    }

    /// Requests measurement of every row in `range` during the next layout, including offscreen
    /// rows. Use [`Self::item_height`] to read the heights of rows the reader hasn't seen.
    pub fn measure_items(&self, range: Range<usize>) {
        if let Some(moves) = self.0.borrow_mut().moves.as_mut()
            && !range.is_empty()
        {
            moves.measure.push(range);
        }
    }

    /// Returns the last measured height of row `ix` if it has been measured since its last
    /// change.
    pub fn item_height(&self, ix: usize) -> Option<Pixels> {
        let state = self.0.borrow();
        let mut cursor = state.items.cursor::<Count>(());
        cursor.seek(&Count(ix), Bias::Right);
        cursor
            .item()
            .and_then(|item| item.size())
            .map(|size| size.height)
    }
}

/// Rows measured on demand during one layout pass.
struct Rows<'a> {
    items: &'a SumTree<ListItem>,
    count: usize,
    /// The sizes measured in this layout.
    sizes: BTreeMap<usize, Size<Pixels>>,
    /// Elements created for measurement and reused for drawing.
    elements: HashMap<usize, AnyElement>,
    space: Size<AvailableSpace>,
    scale: f64,
}

impl Rows<'_> {
    /// Returns the height of row `ix` in device pixels. Measures the row if necessary.
    fn height(
        &mut self,
        ix: usize,
        render: &mut RenderItemFn,
        window: &mut Window,
        cx: &mut App,
    ) -> f64 {
        self.size(ix, render, window, cx)
            .map_or(0., |size| self.device(size.height))
    }

    fn size(
        &mut self,
        ix: usize,
        render: &mut RenderItemFn,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<Size<Pixels>> {
        if ix >= self.count {
            return None;
        }
        if let Some(size) = self.sizes.get(&ix) {
            return Some(*size);
        }
        let mut cursor = self.items.cursor::<Count>(());
        cursor.seek(&Count(ix), Bias::Right);
        if let Some(size) = cursor.item().and_then(|item| item.size()) {
            return Some(size);
        }
        Some(self.render(ix, render, window, cx))
    }

    /// Makes row `ix`'s element and measures it.
    fn render(
        &mut self,
        ix: usize,
        render: &mut RenderItemFn,
        window: &mut Window,
        cx: &mut App,
    ) -> Size<Pixels> {
        let mut element = render(ix, window, cx);
        let size = element.layout_as_root(self.space, window, cx);
        self.sizes.insert(ix, size);
        self.elements.insert(ix, element);
        size
    }

    /// Returns the height of row `ix` in device pixels without measuring it. Uses a measurement
    /// from this or a previous layout when available and an estimate otherwise.
    fn counted(&self, ix: usize) -> f64 {
        if let Some(size) = self.sizes.get(&ix) {
            return self.device(size.height);
        }
        let mut cursor = self.items.cursor::<Count>(());
        cursor.seek(&Count(ix), Bias::Right);
        cursor
            .item()
            .and_then(|item| item.size().or_else(|| item.size_hint()))
            .map_or(0., |size| self.device(size.height))
    }

    /// Returns the height the scrollbar uses for an unmeasured row.
    fn estimate(&self, range: Range<usize>) -> f64 {
        let mut cursor = self.items.cursor::<super::ListItemSummary>(());
        cursor.seek(&Count(range.start), Bias::Right);
        let summary: super::ListItemSummary = cursor.summary(&Count(range.end), Bias::Right);
        let mut height = self.device(summary.height);
        for (ix, size) in self.sizes.range(range) {
            let mut cursor = self.items.cursor::<Count>(());
            cursor.seek(&Count(*ix), Bias::Right);
            let counted = cursor
                .item()
                .and_then(|item| item.size_hint())
                .map_or(px(0.), |size| size.height);
            height += self.device(size.height) - self.device(counted);
        }
        height
    }

    fn device(&self, pixels: Pixels) -> f64 {
        (pixels.0 as f64 * self.scale).round()
    }
}

/// A list position specified by a row and the offset of the view's top edge into that row. The
/// offset uses device pixels and excludes the padding above the rows.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Place {
    ix: usize,
    offset: f64,
}

impl StateInner {
    /// Applies queued moves to the rows measured during layout and reports the effects. The app
    /// chooses how to handle the end through `decide`.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn layout_by_moves(
        &mut self,
        width: Pixels,
        height: Pixels,
        padding: &Edges<Pixels>,
        width_changed: bool,
        render: &mut RenderItemFn,
        decide: &mut dyn FnMut(&ListFrame<'_>, &mut Window, &mut App) -> Follow,
        window: &mut Window,
        cx: &mut App,
    ) -> LayoutItemsResponse {
        let scale = window.scale_factor() as f64;
        let device = |pixels: Pixels| (pixels.0 as f64 * scale).round();
        let logical = |device: f64| px((device / scale) as f32);
        let mut moves = self.moves.take().unwrap_or_default();
        let items = self.items.clone();
        let count = items.summary().count;
        let mut rows = Rows {
            items: &items,
            count,
            sizes: BTreeMap::new(),
            elements: HashMap::new(),
            space: size(AvailableSpace::Definite(width), AvailableSpace::MinContent),
            scale,
        };
        // Subtract the top and bottom padding to get the space available for rows.
        let (top_pad, bottom_pad) = (device(padding.top), device(padding.bottom));
        let view = device(height);
        let room = (view - top_pad - bottom_pad).max(0.);

        // Use the heights at which this frame draws the visible rows even if nobody requested
        // remeasurement.
        for &(ix, _) in &moves.drawn {
            if ix < count {
                rows.render(ix, render, window, cx);
            }
        }

        // Keep the offset within the top row when remeasuring it.
        let anchor = self.logical_scroll_top();
        let mut place = Place {
            ix: anchor.item_ix.min(count),
            offset: device(anchor.offset_in_item),
        };
        if let Some(pending) = self.pending_scroll.take() {
            let row = rows.height(place.ix, render, window, cx);
            match pending {
                PendingScroll::Absolute { item_ix, offset } if item_ix == place.ix => {
                    place.offset = device(offset).min(row);
                }
                PendingScroll::Proportional(pending) if pending.item_ix == place.ix => {
                    place.offset = (pending.fraction as f64 * row).round();
                }
                _ => {}
            }
        }
        for range in std::mem::take(&mut moves.measure) {
            for ix in range.start..range.end.min(count) {
                rows.size(ix, render, window, cx);
            }
        }
        let end_showed = moves.report.end_shows;
        let start = place;

        // Apply moves in order and record the whole device pixels scrolled by each.
        let queue = std::mem::take(&mut moves.queue);
        let mut effects = Vec::with_capacity(queue.len());
        let mut applied = Vec::with_capacity(queue.len());
        for what in queue {
            if what.places() {
                moves.coast_ended = true;
            }
            // Ignore the rest of a coast after a move sets the view's position.
            let mut whole = 0.;
            if let ListMove::Scroll { delta, gesture } = what
                && !(gesture.coasting && moves.coast_ended)
            {
                if !gesture.coasting {
                    moves.coast_ended = false;
                }
                whole = moves.carry_scroll(delta, gesture, scale);
            }
            let before = place;
            place = apply(
                what,
                place,
                whole,
                room,
                top_pad,
                &moves.drawn,
                &mut rows,
                render,
                window,
                cx,
            );
            applied.push((what, whole));
            let moved = position(&rows, before, place);
            let end_shows = end_below(&mut rows, place, room, 0., render, window, cx)
                .is_some_and(|below| below <= 0.);
            effects.push(MoveEffect {
                what,
                moved: moved as i32,
                end_shows,
            });
        }
        let end_shows = end_below(&mut rows, place, room, 0., render, window, cx)
            .is_some_and(|below| below <= 0.);
        let follow = decide(
            &ListFrame {
                moves: &effects,
                end_showed,
                end_shows,
                width_changed,
            },
            window,
            cx,
        );

        // Apply the app's choice for the end and account for changes in view height.
        let grew = moves.height.map_or(0., |old| view - device(old));
        if follow == Follow::Again {
            moves.give_back = 0.;
        }
        if grew > 0. {
            match follow {
                Follow::Yes | Follow::Again => {
                    let give = grew.min(moves.give_back);
                    let given = back(&mut rows, place, give, render, window, cx);
                    moves.give_back -= position(&rows, place, given);
                    place = given;
                }
                Follow::ToEnd | Follow::No => moves.give_back -= grew.min(moves.give_back),
            }
        }
        place = finish(follow, &mut rows, place, room, render, window, cx);
        // Compare this frame with the same moves at the previous height. When the view grows
        // back, undo only the extra shift caused by shrinking it. This restores any gap the
        // frame kept without reopening one it closed.
        let last_room = moves
            .height
            .map(|old| (device(old) - top_pad - bottom_pad).max(0.))
            .filter(|&last_room| last_room > room);
        if let Some(last_room) = last_room
            && follow != Follow::No
        {
            let mut taller = start;
            for &(what, whole) in &applied {
                taller = apply(
                    what,
                    taller,
                    whole,
                    last_room,
                    top_pad,
                    &moves.drawn,
                    &mut rows,
                    render,
                    window,
                    cx,
                );
            }
            let taller = finish(follow, &mut rows, taller, last_room, render, window, cx);
            moves.give_back += position(&rows, place, taller).clamp(0., last_room - room);
        }

        // The rows on the screen, from the place.
        let (layouts, drawn, max_width) = draw(
            &mut rows,
            place,
            top_pad,
            room + bottom_pad,
            self.overdraw,
            render,
            window,
            cx,
        );
        let overdraw = rows.device(self.overdraw);
        let below_end = end_below(&mut rows, place, room, overdraw, render, window, cx);
        let end_shows = below_end.is_some_and(|below| below <= 0.);
        let below = match below_end {
            Some(below) => below,
            None => {
                let shown = draw_extent(&mut rows, place, room, render, window, cx);
                (rows.estimate(shown..count)
                    - remainder(&mut rows, place, room, render, window, cx))
                .max(0.)
            }
        };

        // The sizes measured go into the list.
        let measured = std::mem::take(&mut rows.sizes);
        drop(rows);
        self.store_sizes(&measured);
        self.logical_scroll_top = Some(ListOffset {
            item_ix: place.ix,
            offset_in_item: logical(place.offset),
        });
        moves.drawn = drawn
            .into_iter()
            .map(|(ix, top)| (ix, logical(top)))
            .collect();
        moves.height = Some(height);
        moves.report = ListReport {
            moves: effects,
            follow,
            end_shows,
            below: logical(below),
        };
        self.moves = Some(moves);
        LayoutItemsResponse {
            max_item_width: max_width,
            scroll_top: ListOffset {
                item_ix: place.ix,
                offset_in_item: logical(place.offset),
            },
            item_layouts: layouts,
            height_above: px(0.),
            out_of_view: Default::default(),
        }
    }

    /// Applies queued moves and places rows in `bounds`. Ignores requests from rows to scroll
    /// themselves into view because all moves must go through the queue.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn prepaint_by_moves(
        &mut self,
        bounds: crate::Bounds<Pixels>,
        padding: Edges<Pixels>,
        width_changed: bool,
        render: &mut RenderItemFn,
        decide: Option<&mut super::FollowEndFn>,
        window: &mut Window,
        cx: &mut App,
    ) -> LayoutItemsResponse {
        let mut stay = |_: &ListFrame<'_>, _: &mut Window, _: &mut App| Follow::No;
        let decide: &mut dyn FnMut(&ListFrame<'_>, &mut Window, &mut App) -> Follow = match decide {
            Some(decide) => decide,
            None => &mut stay,
        };
        let mut layout = self.layout_by_moves(
            bounds.size.width,
            bounds.size.height,
            &padding,
            width_changed,
            render,
            decide,
            window,
            cx,
        );
        self.add_items_for_screen_reader(
            &mut layout,
            size(bounds.size.width.into(), AvailableSpace::MinContent),
            render,
            window,
            cx,
        );
        window.take_autoscroll();
        if bounds.size.height > padding.top + padding.bottom {
            let mut origin = bounds.origin + crate::Point::new(px(0.), padding.top);
            origin.y -= layout.height_above + layout.scroll_top.offset_in_item;
            for item in &mut layout.item_layouts {
                window.with_content_mask(Some(crate::ContentMask { bounds }), |window| {
                    item.element.prepaint_at(origin, window, cx);
                });
                window.take_autoscroll();
                origin.y += item.size.height;
            }
        } else {
            layout.item_layouts.clear();
        }
        layout
    }

    /// Writes the sizes measured in a layout into the list.
    pub(super) fn store_sizes(&mut self, sizes: &BTreeMap<usize, Size<Pixels>>) {
        if sizes.is_empty() {
            return;
        }
        let mut cursor = self.items.cursor::<Count>(());
        let mut items = SumTree::default();
        for (&ix, &size) in sizes {
            items.append(cursor.slice(&Count(ix), Bias::Right), ());
            if let Some(item) = cursor.item() {
                items.push(
                    ListItem::Measured {
                        size,
                        focus_handle: item.focus_handle(),
                    },
                    (),
                );
                cursor.next();
            }
        }
        items.append(cursor.suffix(), ());
        drop(cursor);
        self.items = items;
    }
}

impl Moves {
    /// Adds the gesture's fractional remainder to `delta` and returns the whole device pixels
    /// to scroll. Saves the new remainder for the next delta in the gesture.
    fn carry_scroll(&mut self, delta: Pixels, gesture: ScrollGesture, scale: f64) -> f64 {
        // Rounding error can put a logical delta just below a whole number of device pixels.
        let asked = (delta.0 as f64 * scale * 1024.).round() / 1024.;
        let gap = match (gesture.at, self.last_scroll) {
            (Some(at), Some(last)) => at.saturating_duration_since(last) > GESTURE_GAP,
            _ => false,
        };
        let turned = asked != 0. && (asked > 0.) != self.carry_down;
        if gesture.starts || gap || turned {
            self.carry = 0.;
        }
        if asked != 0. {
            self.carry_down = asked > 0.;
        }
        self.last_scroll = gesture.at.or(self.last_scroll);
        let total = self.carry + asked;
        let whole = total.trunc();
        self.carry = total - whole;
        if gesture.ends {
            self.carry = 0.;
        }
        whole
    }
}

/// Applies `what` from `place` with `room` available for rows. A scroll moves `whole` device
/// pixels. The rows drawn in the previous layout are in `drawn`.
#[allow(clippy::too_many_arguments)]
fn apply(
    what: ListMove,
    place: Place,
    whole: f64,
    room: f64,
    top_pad: f64,
    drawn: &[(usize, Pixels)],
    rows: &mut Rows,
    render: &mut RenderItemFn,
    window: &mut Window,
    cx: &mut App,
) -> Place {
    let count = rows.count;
    match what {
        ListMove::Scroll { .. } if whole > 0. => {
            let below = end_below(rows, place, room, whole, render, window, cx);
            let down = match below {
                Some(below) => whole.min(below.max(0.)),
                None => whole,
            };
            forward(rows, place, down, render, window, cx)
        }
        ListMove::Scroll { .. } => back(rows, place, -whole, render, window, cx),
        ListMove::Thumb { to: Some(to) } | ListMove::To(to) => {
            let blank_before = end_below(rows, place, room, 0., render, window, cx)
                .is_some_and(|below| below < 0.);
            let place = Place {
                ix: to.item_ix.min(count),
                offset: rows.device(to.offset_in_item).max(0.),
            };
            // Overestimated heights can put the target past the end. Stop when the end reaches
            // the bottom edge unless the view already showed a gap.
            if !blank_before
                && end_below(rows, place, room, 0., render, window, cx)
                    .is_some_and(|below| below < 0.)
            {
                return end_place(rows, room, render, window, cx);
            }
            place
        }
        ListMove::Thumb { to: None } => {
            if end_below(rows, place, room, 0., render, window, cx).is_none_or(|below| below > 0.) {
                return end_place(rows, room, render, window, cx);
            }
            place
        }
        ListMove::ToEnd => end_place(rows, room, render, window, cx),
        ListMove::CloseBlank => {
            let blank = end_below(rows, place, room, 0., render, window, cx)
                .is_some_and(|below| below < 0.);
            if blank && place != (Place { ix: 0, offset: 0. }) {
                return end_place(rows, room, render, window, cx);
            }
            place
        }
        ListMove::ToStart => Place { ix: 0, offset: 0. },
        ListMove::Reveal(ix) if ix < count => {
            let top = top_of(rows, place, ix, room, render, window, cx);
            let row = rows.height(ix, render, window, cx);
            match top {
                Some(top) if top < 0. => Place { ix, offset: 0. },
                Some(top) if top + row > room => {
                    let down = (top + row - room).min(top);
                    forward(rows, place, down, render, window, cx)
                }
                Some(_) => place,
                None => Place { ix, offset: 0. },
            }
        }
        ListMove::Reveal(_) => place,
        ListMove::KeepTop { ix, by } => {
            let Some(&(_, drawn)) = drawn.iter().find(|(drawn, _)| *drawn == ix) else {
                return place;
            };
            // The target position of the row's top relative to the top of the row area.
            let target = rows.device(drawn) + rows.device(by) - top_pad;
            let row = Place { ix, offset: 0. };
            if target >= 0. {
                back(rows, row, target, render, window, cx)
            } else {
                forward(rows, row, -target, render, window, cx)
            }
        }
    }
}

/// Returns the final position after applying the app's follow decision at `place` with `room`
/// available for rows.
fn finish(
    follow: Follow,
    rows: &mut Rows,
    place: Place,
    room: f64,
    render: &mut RenderItemFn,
    window: &mut Window,
    cx: &mut App,
) -> Place {
    match follow {
        Follow::Yes | Follow::Again => {
            // New content fills the gap before pushing lines up. If the gap would fill the
            // whole view, bring the end back down.
            let below = end_below(rows, place, room, room, render, window, cx);
            if below.is_none_or(|below| below > 0. || (-below >= room && room > 0.)) {
                return end_place(rows, room, render, window, cx);
            }
            place
        }
        Follow::ToEnd => end_place(rows, room, render, window, cx),
        Follow::No => place,
    }
}

/// Returns the position `by` device pixels down the list from `place`.
fn forward(
    rows: &mut Rows,
    mut place: Place,
    by: f64,
    render: &mut RenderItemFn,
    window: &mut Window,
    cx: &mut App,
) -> Place {
    let mut left = place.offset + by;
    loop {
        if place.ix >= rows.count {
            return Place {
                ix: rows.count,
                offset: 0.,
            };
        }
        let row = rows.height(place.ix, render, window, cx);
        if left < row {
            return Place {
                ix: place.ix,
                offset: left,
            };
        }
        left -= row;
        place = Place {
            ix: place.ix + 1,
            offset: 0.,
        };
    }
}

/// Returns the position `by` device pixels up the list from `place`, stopping at the start.
fn back(
    rows: &mut Rows,
    place: Place,
    by: f64,
    render: &mut RenderItemFn,
    window: &mut Window,
    cx: &mut App,
) -> Place {
    let mut ix = place.ix;
    let mut offset = place.offset - by;
    while offset < 0. {
        if ix == 0 {
            return Place { ix: 0, offset: 0. };
        }
        ix -= 1;
        offset += rows.height(ix, render, window, cx);
    }
    Place { ix, offset }
}

/// Returns the distance the lines moved from `from` to `to` in device pixels. Positive values
/// indicate downward movement.
fn position(rows: &Rows, from: Place, to: Place) -> f64 {
    if from == to {
        return 0.;
    }
    let (first, last, sign) = if (from.ix, from.offset) <= (to.ix, to.offset) {
        (from, to, -1.)
    } else {
        (to, from, 1.)
    };
    let mut distance = last.offset - first.offset;
    if last.ix - first.ix > COUNTED_ONE_BY_ONE {
        distance += rows.estimate(first.ix..last.ix);
    } else {
        for ix in first.ix..last.ix {
            distance += rows.counted(ix);
        }
    }
    sign * distance
}

/// Returns the distance in device pixels from the view's bottom edge at `place` to the end
/// including bottom padding. A gap gives a negative value. Stops measuring and returns `None`
/// if the end is more than `beyond` below the edge.
fn end_below(
    rows: &mut Rows,
    place: Place,
    room: f64,
    beyond: f64,
    render: &mut RenderItemFn,
    window: &mut Window,
    cx: &mut App,
) -> Option<f64> {
    let mut bottom = -place.offset;
    let mut ix = place.ix;
    while ix < rows.count {
        bottom += rows.height(ix, render, window, cx);
        if bottom - room > beyond {
            return None;
        }
        ix += 1;
    }
    Some(bottom - room)
}

/// Returns the top of row `ix` relative to the top of the row area at `place`. Stops
/// searching in either direction once the distance exceeds twice the height available for
/// rows.
fn top_of(
    rows: &mut Rows,
    place: Place,
    ix: usize,
    room: f64,
    render: &mut RenderItemFn,
    window: &mut Window,
    cx: &mut App,
) -> Option<f64> {
    if ix < place.ix {
        let mut top = -place.offset;
        for row in (ix..place.ix).rev() {
            top -= rows.height(row, render, window, cx);
            if top < -room * 2. {
                return None;
            }
        }
        return Some(top);
    }
    let mut top = -place.offset;
    for row in place.ix..ix {
        top += rows.height(row, render, window, cx);
        if top > room * 2. {
            return None;
        }
    }
    Some(top)
}

/// Returns the position that aligns the end with the bottom edge. If the rows don't fill the
/// view, aligns the start with the top edge instead.
fn end_place(
    rows: &mut Rows,
    room: f64,
    render: &mut RenderItemFn,
    window: &mut Window,
    cx: &mut App,
) -> Place {
    let end = Place {
        ix: rows.count,
        offset: 0.,
    };
    back(rows, end, room, render, window, cx)
}

/// Lays out rows from `place` and returns their elements, their top positions relative to the
/// view, and the maximum width.
#[allow(clippy::too_many_arguments)]
fn draw(
    rows: &mut Rows,
    place: Place,
    top_pad: f64,
    view_bottom: f64,
    overdraw: Pixels,
    render: &mut RenderItemFn,
    window: &mut Window,
    cx: &mut App,
) -> (
    std::collections::VecDeque<ItemLayout>,
    Vec<(usize, f64)>,
    Pixels,
) {
    let mut layouts = std::collections::VecDeque::new();
    let mut drawn = Vec::new();
    let mut max_width = px(0.);
    let mut top = top_pad - place.offset;
    let mut ix = place.ix;
    while ix < rows.count && top < view_bottom + top_pad {
        let size = match rows.elements.contains_key(&ix) {
            true => rows.sizes[&ix],
            false => rows.render(ix, render, window, cx),
        };
        let element = rows.elements.remove(&ix).expect("the row was just made");
        layouts.push_back(ItemLayout {
            index: ix,
            element,
            size,
        });
        drawn.push((ix, top));
        max_width = max_width.max(size.width);
        top += rows.device(size.height);
        ix += 1;
    }
    // The rows past the edges are measured, so a scroll onto them moves by their heights.
    let overdraw = rows.device(overdraw);
    let mut below = top;
    while ix < rows.count && below < view_bottom + overdraw {
        below += rows.height(ix, render, window, cx);
        ix += 1;
    }
    let mut above = place.offset;
    let mut ix = place.ix;
    while ix > 0 && above < overdraw {
        ix -= 1;
        above += rows.height(ix, render, window, cx);
    }
    (layouts, drawn, max_width)
}

/// The first row past the view's bottom edge with the view at `place`.
fn draw_extent(
    rows: &mut Rows,
    place: Place,
    room: f64,
    render: &mut RenderItemFn,
    window: &mut Window,
    cx: &mut App,
) -> usize {
    let mut bottom = -place.offset;
    let mut ix = place.ix;
    while ix < rows.count && bottom < room {
        bottom += rows.height(ix, render, window, cx);
        ix += 1;
    }
    ix
}

/// How far the rows the view shows from `place` reach past its bottom edge.
fn remainder(
    rows: &mut Rows,
    place: Place,
    room: f64,
    render: &mut RenderItemFn,
    window: &mut Window,
    cx: &mut App,
) -> f64 {
    let mut bottom = -place.offset;
    let mut ix = place.ix;
    while ix < rows.count && bottom < room {
        bottom += rows.height(ix, render, window, cx);
        ix += 1;
    }
    (room - bottom).min(0.)
}
