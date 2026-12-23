//! Children clipped to round corners with `clip_rounded`.
#![cfg(target_os = "linux")]

use std::sync::Arc;

use gpui::{
    AnyView, App, AppContext as _, BoxShadow, Context, Div, Entity, FontWeight, Image, ImageFormat,
    IntoElement, ListAlignment, ListState, ParentElement as _, PathBuilder, Render,
    StyleRefinement, Styled as _, UnderlineStyle, Window, black, canvas, div, img, list, point, px,
    rgb, rgba, size,
};
use gpui_screenshot::{ScreenshotApp, goldens};

fn card(side: f32) -> Div {
    div()
        .size(px(side))
        .flex_none()
        .relative()
        .rounded(px(side / 4.))
        .overflow_hidden()
        .clip_rounded()
}

/// A bar of three segments that are clipped as one.
fn segments() -> impl IntoElement {
    div()
        .flex()
        .w(px(120.))
        .h(px(10.))
        .rounded_full()
        .overflow_hidden()
        .clip_rounded()
        .child(div().h_full().w(px(50.)).bg(rgb(0x2563eb)))
        .child(div().h_full().w(px(4.)).bg(rgb(0xf59e0b)))
        .child(div().h_full().flex_1().bg(rgb(0x16a34a)))
}

fn picture() -> Arc<Image> {
    Arc::new(Image::from_bytes(
        ImageFormat::Svg,
        br##"<svg xmlns="http://www.w3.org/2000/svg" width="40" height="40"><rect width="40" height="40" fill="#e11d48"/><circle cx="20" cy="20" r="14" fill="#fde047"/></svg>"##.to_vec(),
    ))
}

fn every_kind(picture: Arc<Image>) -> impl IntoElement {
    let fill = || div().absolute().inset_0();
    div()
        .size_full()
        .bg(rgb(0xffffff))
        .text_color(rgb(0x111827))
        .p_2()
        .flex()
        .flex_wrap()
        .gap_2()
        .child(card(40.).child(fill().bg(rgb(0x2563eb))))
        .child(card(40.).child(img(picture).size_full()))
        .child(
            card(40.)
                .text_size(px(20.))
                .line_height(px(20.))
                .font_weight(FontWeight::BOLD)
                .child("MMMMMM MMMMMM"),
        )
        .child(
            card(40.).child(
                canvas(
                    |_, _, _| (),
                    |bounds, _, window, _| {
                        let mut builder = PathBuilder::fill();
                        builder.move_to(bounds.origin);
                        builder.line_to(bounds.top_right());
                        builder.line_to(bounds.bottom_left());
                        window.paint_path(builder.build().unwrap(), rgb(0x7c3aed));
                        window.paint_underline(
                            bounds.bottom_left() - point(px(0.), px(6.)),
                            bounds.size.width,
                            &UnderlineStyle {
                                thickness: px(6.),
                                color: Some(rgb(0x16a34a).into()),
                                wavy: false,
                            },
                        );
                    },
                )
                .size_full(),
            ),
        )
        // The shadow of a child, and a border that the child's corner follows.
        .child(
            card(40.).bg(rgb(0xf3f4f6)).child(
                div()
                    .absolute()
                    .bottom_2()
                    .left_0()
                    .right_0()
                    .h_2()
                    .bg(rgb(0xffffff))
                    .shadow(vec![
                        BoxShadow::new(px(0.), px(0.), black()).blur_radius(px(3.)),
                    ]),
            ),
        )
        .child(
            card(40.)
                .border_4()
                .border_color(rgba(0x2563eb80))
                .child(fill().bg(rgb(0xe11d48))),
        )
        // The outer card cuts a corner off the inner one, which scrolls.
        .child(
            card(40.).child(
                card(40.)
                    .absolute()
                    .top_2()
                    .left_2()
                    .child(fill().bg(rgb(0x0d9488))),
            ),
        )
        .child(segments())
}

#[test]
fn everything_is_clipped_to_round_corners() {
    let mut app = ScreenshotApp::new().unwrap();
    let picture = picture();
    for (scale, name) in [(1., "rounded_clip@1x"), (2., "rounded_clip@2x")] {
        let picture = picture.clone();
        let shot = app
            .render_element(size(px(208.), px(134.)), scale, move |_, _| {
                every_kind(picture.clone())
            })
            .unwrap();
        goldens!().assert(name, &shot);
    }
}

fn render(
    app: &mut ScreenshotApp,
    scale: f32,
    element: fn() -> Div,
) -> gpui_screenshot::Screenshot {
    app.render_element(size(px(60.), px(60.)), scale, move |_, _| {
        div()
            .size_full()
            .bg(rgb(0xffffff))
            .p(px(10.))
            .child(element())
    })
    .unwrap()
}

#[test]
fn a_child_that_fills_a_clip_looks_like_a_rounded_child() {
    let mut app = ScreenshotApp::new().unwrap();
    let rounded = || div().size(px(40.)).rounded(px(10.)).bg(rgb(0x2563eb));
    let square = || card(40.).child(div().size_full().bg(rgb(0x2563eb)));
    // The same corners again, on the child and on a clip inside, take nothing more off the edge.
    let twice =
        || card(40.).child(card(40.).child(div().size_full().rounded(px(10.)).bg(rgb(0x2563eb))));
    let items = || {
        let state = ListState::new(2, ListAlignment::Top, px(0.));
        let item = |_, _: &mut Window, _: &mut App| {
            let item = div().h(px(30.)).w_full().bg(rgb(0x2563eb));
            item.into_any_element()
        };
        let list = list(state, item)
            .size_full()
            .rounded(px(10.))
            .overflow_hidden()
            .clip_rounded();
        div().size(px(40.)).child(list)
    };
    for scale in [1., 1.5, 2., 3.] {
        let expected = render(&mut app, scale, rounded).image;
        assert!(
            render(&mut app, scale, items).image == expected,
            "a list at {scale}"
        );
        assert!(
            render(&mut app, scale, square).image == expected,
            "at {scale}"
        );
        assert!(
            render(&mut app, scale, twice).image == expected,
            "twice at {scale}"
        );
    }
}

struct Inner;

impl Render for Inner {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().bg(rgb(0x2563eb))
    }
}

struct Outer {
    inner: Entity<Inner>,
    radius: f32,
    clips_before: usize,
}

impl Render for Outer {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let inner =
            AnyView::from(self.inner.clone()).cached(StyleRefinement::default().size_full());
        div()
            .size_full()
            .bg(rgb(0xffffff))
            .p(px(10.))
            .children((0..self.clips_before).map(|_| {
                card(8.)
                    .absolute()
                    .top_0()
                    .child(div().size_full().bg(rgb(0xffffff)))
            }))
            .child(card(40.).rounded(px(self.radius)).child(inner))
    }
}

/// The view inside is replayed from the frame before, where its clip had another number and
/// other corners.
#[test]
fn a_cached_view_follows_the_clip_around_it() {
    let mut app = ScreenshotApp::new().unwrap();
    let window = app
        .open_window(size(px(60.), px(60.)), 2., |_, cx| {
            let inner = cx.new(|_| Inner);
            cx.new(|_| Outer {
                inner,
                radius: 10.,
                clips_before: 0,
            })
        })
        .unwrap();
    let first = app.capture(window).unwrap().image;
    let rounded = || div().size(px(40.)).rounded(px(10.)).bg(rgb(0x2563eb));
    assert!(first == render(&mut app, 2., rounded).image);

    window
        .update(&mut *app, |outer, _, cx| {
            outer.radius = 20.;
            outer.clips_before = 3;
            cx.notify();
        })
        .unwrap();
    let second = app.capture(window).unwrap().image;
    let circle = || div().size(px(40.)).rounded(px(20.)).bg(rgb(0x2563eb));
    assert!(second == render(&mut app, 2., circle).image);
}
