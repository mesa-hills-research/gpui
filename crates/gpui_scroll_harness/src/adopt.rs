//! Supplies row data to the list.
//!
//! [`element`] calls `List::estimate_item_heights` with estimates a chat
//! app could make without laying out a row. Fixed layouts give exact
//! heights. For wrapped text, multiply the estimated line count by the
//! line height. The line count depends on the character count and the
//! font's average character width measured once from a sample sentence.
//!
//! Set `ESTIMATE` to try another method:
//!
//! - `model` uses the same rules but calibrates each font's average
//! character width once. It chooses the value that best predicts actual
//! row heights at the first list width. An app would use rows it has
//! already drawn.
//! - `exact` uses actual heights to establish a bound, as if the app had
//! cached them in an earlier session.
//! - `exact-25` varies actual heights by up to 25% in either direction.
//! - `none` supplies no estimates.

use std::{cell::RefCell, collections::HashMap, rc::Rc};

use gpui::{App, Font, FontWeight, List, ListState, Pixels, TextRun, Window, font, hsla, px};
use gpui_screenshot::SANS_FAMILY;

use crate::transcript::{COLUMN, Kind, Rng, Row, SHOWN_LINES, SIDE_PADDING};

/// Row data available to the list's caller.
#[allow(dead_code, reason = "for candidates that need them")]
pub struct Facts<'a> {
    pub rows: &'a [Row],
    /// The width at which rows wrap.
    pub width: Pixels,
    /// The drawn height of each row at this width. An app doesn't know
    /// these heights before drawing. Use them only for bounds and for
    /// estimates with a known error via [`Facts::hint`].
    pub exact: &'a [f32],
}

#[allow(dead_code, reason = "for candidates that need it")]
impl Facts<'_> {
    /// Returns the actual height of row `ix` adjusted by up to `error` in
    /// either direction (0.25 for 25%). Each run gives the same result.
    pub fn hint(&self, ix: usize, error: f32) -> f32 {
        self.exact[ix] * (1. + off(ix, error))
    }
}

/// Returns the fractional error for row `ix`. It stays the same at every
/// width.
fn off(ix: usize, error: f32) -> f32 {
    let mut rng = Rng::new(ix as u64 ^ 0x5EED);
    (rng.unit() * 2. - 1.) * error
}

thread_local! {
    /// Actual row heights at each list width for computing bounds.
    static EXACT: RefCell<HashMap<u32, Rc<Vec<f32>>>> = RefCell::default();
    /// The estimation mode. Defaults to `ESTIMATE`.
    static MODE: RefCell<Option<String>> = const { RefCell::new(None) };
    /// The average character widths calibrated for `model`.
    static CALIBRATED: RefCell<Option<CharWidths>> = const { RefCell::new(None) };
}

/// Returns the current estimation mode.
pub fn mode() -> String {
    MODE.with(|mode| {
        mode.borrow_mut()
            .get_or_insert_with(|| std::env::var("ESTIMATE").unwrap_or_default())
            .clone()
    })
}

/// Overrides the estimation mode set by `ESTIMATE`.
pub fn set_mode(estimates: &str) {
    MODE.with(|mode| *mode.borrow_mut() = Some(estimates.to_string()));
}

/// Stores row data after creating the list state and after each width
/// change. The caller supplies the data available at that point.
pub fn adopt(_state: &ListState, facts: &Facts) {
    if mode() == "model" && CALIBRATED.with(|widths| widths.borrow().is_none()) {
        let widths = calibrate(facts);
        CALIBRATED.with(|cell| *cell.borrow_mut() = Some(widths));
    }
    EXACT.with(|exact| {
        exact.borrow_mut().insert(
            f32::from(facts.width).to_bits(),
            Rc::new(facts.exact.to_vec()),
        )
    });
}

/// Configures the list element each frame for APIs on the element rather
/// than on its state.
pub fn element(list: List, rows: &Rc<Vec<Row>>) -> List {
    let rows = rows.clone();
    let mode = mode();
    match mode.as_str() {
        "none" => list,
        "model" => list.estimate_item_heights(move |ix, width, _, _| {
            let widths = CALIBRATED
                .with(|widths| *widths.borrow())
                .unwrap_or_else(widths);
            px(estimate(&rows[ix], f32::from(width), &widths))
        }),
        "exact" | "exact-25" => {
            let error = if mode == "exact" { 0. } else { 0.25 };
            list.estimate_item_heights(move |ix, width, _, _| {
                let exact =
                    EXACT.with(|exact| exact.borrow().get(&f32::from(width).to_bits()).cloned());
                match exact {
                    Some(exact) => px(exact[ix] * (1. + off(ix, error))),
                    None => px(estimate(&rows[ix], f32::from(width), &widths())),
                }
            })
        }
        _ => list.estimate_item_heights(move |ix, width, window, cx| {
            px(estimate(
                &rows[ix],
                f32::from(width),
                &char_widths(window, cx),
            ))
        }),
    }
}

/// Average character widths for the fonts used to wrap text.
#[derive(Clone, Copy, Debug)]
struct CharWidths {
    prose: f32,
    notice: f32,
    heading: f32,
}

thread_local! {
    static WIDTHS: RefCell<Option<CharWidths>> = const { RefCell::new(None) };
}

fn widths() -> CharWidths {
    WIDTHS.with(|widths| {
        widths.borrow().unwrap_or(CharWidths {
            prose: 7.,
            notice: 6.,
            heading: 9.5,
        })
    })
}

/// Measures each font's average character width once using a sample
/// sentence.
fn char_widths(window: &mut Window, _cx: &mut App) -> CharWidths {
    if let Some(widths) = WIDTHS.with(|widths| *widths.borrow()) {
        return widths;
    }
    const SAMPLE: &str = "The list measures a row when it draws it, and estimates the height of every other row from its text.";
    let measure = |font: Font, size: f32| {
        let run = TextRun {
            len: SAMPLE.len(),
            font,
            color: hsla(0., 0., 0., 1.),
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        f32::from(
            window
                .text_system()
                .layout_line(SAMPLE, px(size), &[run], None)
                .width,
        ) / SAMPLE.chars().count() as f32
    };
    let widths = CharWidths {
        prose: measure(font(SANS_FAMILY), 15.),
        notice: measure(font(SANS_FAMILY), 13.),
        heading: measure(
            Font {
                weight: FontWeight::BOLD,
                ..font(SANS_FAMILY)
            },
            18.,
        ),
    };
    WIDTHS.with(|cell| *cell.borrow_mut() = Some(widths));
    widths
}

/// Fits each font's average character width to the measured row heights
/// at the initial list width. Searches between 70% and 130% of the
/// initial guess.
fn calibrate(facts: &Facts) -> CharWidths {
    let fit = |guess: f32, kinds: &[Kind], set: fn(&mut CharWidths, f32)| {
        let mut best = (f32::MAX, guess);
        for step in 0..=120 {
            let width = guess * (0.7 + step as f32 * 0.005);
            let mut widths = CharWidths {
                prose: guess,
                notice: guess,
                heading: guess,
            };
            set(&mut widths, width);
            let error: f32 = facts
                .rows
                .iter()
                .zip(facts.exact)
                .filter(|(row, _)| kinds.contains(&row.kind))
                .map(|(row, exact)| (estimate(row, f32::from(facts.width), &widths) - exact).abs())
                .sum();
            if error < best.0 {
                best = (error, width);
            }
        }
        best.1
    };
    CharWidths {
        prose: fit(7.5, &[Kind::Paragraph, Kind::User], |widths, width| {
            widths.prose = width
        }),
        notice: fit(6.5, &[Kind::Notice], |widths, width| widths.notice = width),
        heading: fit(9., &[Kind::Heading], |widths, width| widths.heading = width),
    }
}

/// Estimates the height of `row` at `width` from the text length, line
/// count, and layout for that kind of row.
fn estimate(row: &Row, width: f32, widths: &CharWidths) -> f32 {
    let column = width.min(COLUMN) - 2. * SIDE_PADDING;
    let lines = |chars: usize, char_width: f32, text_width: f32| {
        (chars as f32 * char_width / text_width.max(1.))
            .ceil()
            .max(1.)
    };
    let body = match row.kind {
        Kind::Separator | Kind::Thinking | Kind::Call | Kind::Group | Kind::Actions => 28.,
        Kind::Refresh | Kind::Turn => 18.,
        Kind::User => lines(row.chars(), widths.prose, column.min(560.) - 28.) * 22. + 16.,
        Kind::CallOpen => 28. + 4. + row.shown_lines() as f32 * 18. + 20.,
        Kind::Notice => lines(row.chars(), widths.notice, column - 20.) * 20. + 8.,
        Kind::Paragraph => lines(row.chars(), widths.prose, column) * 24.,
        Kind::Heading => lines(row.chars(), widths.heading, column) * 28. + 4.,
        Kind::Bullets => {
            row.item_chars()
                .iter()
                .map(|chars| lines(*chars, widths.prose, column - 20.) * 24.)
                .sum::<f32>()
                + 4. * row.items.len().saturating_sub(1) as f32
        }
        Kind::Code => {
            row.shown_lines() as f32 * 20. + 20. + if row.lines > SHOWN_LINES { 24. } else { 0. }
        }
        Kind::Image => 120.,
    };
    body + row.gap * 16.
}
