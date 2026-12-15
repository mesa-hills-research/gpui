//! Golden-image screenshot tests for GPUI views.
//!
//! [`ScreenshotApp`] renders windows headlessly with Mesa's lavapipe software Vulkan driver and
//! bundled fonts. Repeated runs on machines with the same Mesa version and CPU class give the
//! same pixels. [`Goldens`] compares each image with a PNG committed alongside the tests. On
//! failure it saves the actual image and, if the golden exists and the sizes match, a diff.
//!
//! ```ignore
//! use gpui::{px, size};
//!
//! let mut app = gpui_screenshot::ScreenshotApp::new()?;
//! let shot = app.render_view(size(px(240.), px(80.)), 2., |_, cx| cx.new(|_| MyView))?;
//! gpui_screenshot::goldens!().assert("my_view", &shot);
//! ```
//!
//! Set `UPDATE_GOLDENS=1` to write missing or mismatched goldens. If you can retrieve logs but
//! not files, set `PRINT_SCREENSHOTS=1` to print each image the harness writes as a line of
//! base64. See `docs/screenshots.md` in this repository for details.

mod app;
mod compare;
mod fonts;
mod golden;
mod output;

pub use app::*;
pub use compare::*;
pub use fonts::*;
pub use golden::*;
pub use output::{PRINT_MARKER, PRINT_VAR, UPDATE_VAR};
