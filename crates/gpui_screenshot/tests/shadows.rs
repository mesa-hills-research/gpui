//! Shadows and backgrounds at the edge of an element, as CSS draws them.
#![cfg(target_os = "linux")]

use gpui::{
    BoxShadow, Div, Hsla, IntoElement, ParentElement as _, Styled as _, black, div, px, rgb, rgba,
    size,
};
use gpui_screenshot::{Screenshot, ScreenshotApp, goldens};

fn square() -> Div {
    div().size(px(40.)).flex_none()
}

fn ring(spread: f32, color: Hsla) -> Vec<BoxShadow> {
    vec![BoxShadow::new(px(0.), px(0.), color).spread_radius(px(spread))]
}

fn shadows() -> impl IntoElement {
    let blue = rgb(0x2563eb).into();
    let soft = || {
        vec![
            BoxShadow::new(px(0.), px(4.), black().opacity(0.6))
                .blur_radius(px(4.))
                .spread_radius(px(-2.)),
        ]
    };
    div()
        .size_full()
        .bg(rgb(0xffffff))
        .p_4()
        .flex()
        .flex_wrap()
        .gap_6()
        // A ring follows round corners, nearly sharp ones, and sharp ones.
        .children([12., 2., 0.].map(|radius| {
            square()
                .rounded(px(radius))
                .bg(rgb(0xf3f4f6))
                .shadow(ring(6., blue))
        }))
        // Nothing of a shadow shows through an element with no fill or a translucent one.
        .child(square().rounded(px(12.)).shadow(ring(6., blue)))
        .child(
            square()
                .rounded(px(12.))
                .bg(rgba(0xe11d4840))
                .shadow(soft()),
        )
        .child(
            square()
                .rounded(px(12.))
                .bg(rgb(0xe11d48))
                .opacity(0.4)
                .shadow(soft()),
        )
        .child(square().rounded(px(12.)).bg(rgb(0xffffff)).shadow(soft()))
}

#[test]
fn shadows_render_to_their_golden() {
    let mut app = ScreenshotApp::new().unwrap();
    for (scale, name) in [(1., "shadows@1x"), (2., "shadows@2x")] {
        let shot = app
            .render_element(size(px(288.), px(136.)), scale, |_, _| shadows())
            .unwrap();
        goldens!().assert(name, &shot);
    }
}

fn render(app: &mut ScreenshotApp, scale: f32, element: impl Fn() -> Div + 'static) -> Screenshot {
    app.render_element(size(px(60.), px(60.)), scale, move |_, _| {
        div()
            .size_full()
            .bg(rgb(0xffffff))
            .p(px(10.))
            .child(element())
    })
    .unwrap()
}

/// Where the edge of an opaque border covers part of a pixel, the background doesn't show through
/// the rest of it.
#[test]
fn a_background_stays_inside_an_opaque_border() {
    let mut app = ScreenshotApp::new().unwrap();
    for scale in [1., 1.5, 2.] {
        for border in [2., 3.] {
            // The border has the color of the page, so only the background can color a pixel.
            let element = move || {
                square()
                    .rounded_full()
                    .border(px(border))
                    .border_color(rgb(0xffffff))
                    .bg(rgb(0xe11d48))
            };
            let image = render(&mut app, scale, element).image;
            let (center, radius) = (30. * scale, 20. * scale);
            for (x, y, pixel) in image.enumerate_pixels() {
                let distance = (x as f32 + 0.5 - center).hypot(y as f32 + 0.5 - center);
                if distance > radius - 1. {
                    assert_eq!(pixel.0, [255; 4], "{x}, {y} at {scale} with {border} px");
                }
            }
        }
    }
}

/// A translucent or dashed border shows the background under it, up to the outer edge.
#[test]
fn a_background_reaches_under_other_borders() {
    let mut app = ScreenshotApp::new().unwrap();
    let plain = || square().rounded(px(10.)).bg(rgb(0xe11d48));
    let expected = render(&mut app, 2., plain).image;
    let clear = move || plain().border_4().border_color(rgba(0xffffff01));
    let image = render(&mut app, 2., clear).image;
    let differs = image
        .pixels()
        .zip(expected.pixels())
        .any(|(a, b)| a.0.iter().zip(b.0).any(|(a, b)| a.abs_diff(b) > 2));
    assert!(!differs);
    let dashed = render(&mut app, 2., move || {
        plain()
            .border_4()
            .border_dashed()
            .border_color(rgb(0xffffff))
    });
    let gap = dashed
        .image
        .enumerate_pixels()
        .any(|(_, y, pixel)| y == 21 && pixel.0[1] < 200);
    assert!(gap, "the background shows between the dashes");
}
