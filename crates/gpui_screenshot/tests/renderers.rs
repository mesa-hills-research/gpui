//! Rounded clips, shadows, underlines, and paths look the same in every renderer. On a Mac this
//! draws with Metal, and on Windows with Direct3D.
#![cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]

use std::sync::Arc;

use gpui::{
    AppContext as _, Bounds, BoxShadow, Context, Div, HeadlessAppContext, IntoElement,
    NoopTextSystem, ParentElement as _, PathBuilder, PlatformHeadlessRenderer, Render, Styled as _,
    UnderlineStyle, Window, black, canvas, div, fill, point, px, rgb, rgba, size,
};

const WHITE: [u8; 4] = [255, 255, 255, 255];
const BLACK: [u8; 4] = [0, 0, 0, 255];
const RED: [u8; 4] = [255, 0, 0, 255];
const GREEN: [u8; 4] = [0, 255, 0, 255];
const BLUE: [u8; 4] = [0, 0, 255, 255];
const GRAY: [u8; 4] = [127, 127, 127, 255];

fn renderer() -> anyhow::Result<Option<Box<dyn PlatformHeadlessRenderer>>> {
    #[cfg(target_os = "linux")]
    let renderer = gpui_wgpu::WgpuHeadlessRenderer::new_software()?;
    #[cfg(target_os = "macos")]
    let renderer = gpui_macos::metal_renderer::MetalHeadlessRenderer::new();
    #[cfg(target_os = "windows")]
    let renderer = gpui_windows::DirectXHeadlessRenderer::new()?;
    Ok(Some(Box::new(renderer)))
}

/// Each cell is 40 px wide, and they start 60 px apart.
fn cell(column: usize) -> Div {
    div()
        .absolute()
        .left(px(10. + 60. * column as f32))
        .top(px(10.))
        .size(px(40.))
}

struct Cells;

impl Render for Cells {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let clip = |column| {
            cell(column)
                .rounded(px(20.))
                .overflow_hidden()
                .clip_rounded()
        };
        let ring = || vec![BoxShadow::new(px(0.), px(0.), black()).spread_radius(px(6.))];
        div()
            .size_full()
            .bg(rgb(0xffffff))
            .child(clip(0).child(div().size_full().bg(rgb(0xff0000))))
            .child(
                clip(1).child(
                    canvas(
                        |_, _, _| (),
                        |bounds, _, window, _| {
                            let mut path = PathBuilder::fill();
                            path.move_to(bounds.origin);
                            path.line_to(bounds.top_right());
                            path.line_to(bounds.bottom_right());
                            path.line_to(bounds.bottom_left());
                            path.close();
                            window.paint_path(path.build().unwrap(), rgb(0x00ff00));
                        },
                    )
                    .size_full(),
                ),
            )
            .child(cell(2).rounded(px(8.)).shadow(ring()))
            .child(cell(3).rounded(px(8.)).shadow(ring()).bg(rgb(0x0000ff)))
            .child(cell(4).bg(rgb(0x0000ff)))
            .child(
                cell(5).child(
                    canvas(
                        |_, _, _| (),
                        |bounds, _, window, _| {
                            let color = rgba(0x00000080);
                            let half = size(px(40.), px(20.));
                            window.paint_quad(fill(Bounds::new(bounds.origin, half), color));
                            let style = UnderlineStyle {
                                thickness: px(20.),
                                color: Some(color.into()),
                                wavy: false,
                            };
                            let start = bounds.origin + point(px(0.), px(20.));
                            window.paint_underline(start, px(40.), &style);
                        },
                    )
                    .size_full(),
                ),
            )
    }
}

#[test]
fn every_renderer_draws_the_same_shapes() {
    let mut cx =
        HeadlessAppContext::with_platform(Arc::new(NoopTextSystem::new()), Arc::new(()), renderer);
    let window = cx
        .open_window(size(px(380.), px(60.)), |_, cx| cx.new(|_| Cells))
        .unwrap();
    cx.run_until_parked();
    let picture = cx.capture_screenshot(window.into()).unwrap();
    // The window has a scale factor of 2. Each point is relative to a cell.
    for (what, column, (x, y), expected) in [
        ("a clipped corner", 0, (2, 2), WHITE),
        ("a clipped child", 0, (20, 20), RED),
        ("the straight edge of a clip", 0, (20, 1), RED),
        ("a clipped corner of a path", 1, (2, 2), WHITE),
        ("a clipped path", 1, (20, 20), GREEN),
        ("a shadow", 2, (-3, 20), BLACK),
        ("a shadow under no fill", 2, (20, 20), WHITE),
        ("the edge of a shadow under no fill", 2, (2, 20), WHITE),
        ("a shadow beside a fill", 3, (-3, 20), BLACK),
        ("a fill over a shadow", 3, (20, 20), BLUE),
        ("a corner without a clip", 4, (1, 1), BLUE),
        ("a translucent rectangle", 5, (20, 10), GRAY),
        ("a translucent underline", 5, (20, 30), GRAY),
    ] {
        let x = 2 * (10 + 60 * column + x) as u32;
        let y = 2 * (10 + y) as u32;
        let pixel = picture.get_pixel(x, y).0;
        let is_close = pixel.iter().zip(expected).all(|(a, b)| a.abs_diff(b) <= 3);
        assert!(is_close, "{what} is {pixel:?} instead of {expected:?}");
    }
}
