//! An SVG draws the pictures it holds, without reading files.
#![cfg(target_os = "linux")]

use std::{fmt::Write as _, fs, io::Cursor, path::PathBuf, sync::Arc};

use base64::{Engine as _, engine::general_purpose::STANDARD};
use gpui::{
    AnyElement, Image, ImageFormat, IntoElement as _, ParentElement as _, Styled as _, div, img,
    px, red, rgb, size, svg,
};
use gpui_screenshot::ScreenshotApp;
use image::{Rgba, RgbaImage};

const SIDE: u32 = 20;

/// Makes an empty folder for the test `name`.
fn folder(name: &str) -> PathBuf {
    let folder = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("svg-files-{name}"));
    fs::create_dir_all(&folder).unwrap();
    folder
}

fn red_png() -> Vec<u8> {
    let mut png = Cursor::new(Vec::new());
    RgbaImage::from_pixel(8, 8, Rgba([255, 0, 0, 255]))
        .write_to(&mut png, image::ImageFormat::Png)
        .unwrap();
    png.into_inner()
}

fn red_svg() -> Vec<u8> {
    document(r#"<rect width="20" height="20" fill="red"/>"#)
}

fn document(content: &str) -> Vec<u8> {
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="{SIDE}" height="{SIDE}">{content}</svg>"#
    )
    .into_bytes()
}

fn data_url(mime: &str, bytes: &[u8]) -> String {
    format!("data:{mime};base64,{}", STANDARD.encode(bytes))
}

/// Returns a document for each way an SVG can name the picture `href`.
fn documents(href: &str) -> Vec<(String, Vec<u8>)> {
    let image = document(&format!(
        r#"<image width="{SIDE}" height="{SIDE}" href="{href}"/>"#
    ));
    let mut documents = vec![
        (
            "an xlink:href".into(),
            document(&format!(
                r#"<image width="{SIDE}" height="{SIDE}" xlink:href="{href}"/>"#
            )),
        ),
        (
            "a filter".into(),
            document(&format!(
                r#"<filter id="f"><feImage href="{href}"/></filter><rect width="{SIDE}" height="{SIDE}" filter="url(#f)"/>"#
            )),
        ),
        (
            "a pattern".into(),
            document(&format!(
                r#"<pattern id="p" width="1" height="1"><image width="{SIDE}" height="{SIDE}" href="{href}"/></pattern><rect width="{SIDE}" height="{SIDE}" fill="url(#p)"/>"#
            )),
        ),
        ("an image".into(), image.clone()),
    ];
    let mut nested = image;
    let mut name = String::from("an image");
    for mime in ["image/svg+xml", "text/plain"] {
        nested = document(&format!(
            r#"<image width="{SIDE}" height="{SIDE}" href="{}"/>"#,
            data_url(mime, &nested)
        ));
        write!(name, " in {mime}").unwrap();
        documents.push((name.clone(), nested.clone()));
    }
    documents
}

/// Draws `document` every way GPUI can, and returns the ways that show something red. GPUI caches
/// files by their path, so each document needs its own `path`.
fn ways_that_draw(app: &mut ScreenshotApp, path: PathBuf, document: &[u8]) -> Vec<&'static str> {
    fs::write(&path, document).unwrap();
    let image = Arc::new(Image::from_bytes(ImageFormat::Svg, document.to_vec()));
    let mask = document.to_vec();
    let external = path.display().to_string();
    let side = px(SIDE as f32);
    let ways: [(&str, Box<dyn Fn() -> AnyElement>); 4] = [
        (
            "img with bytes",
            Box::new(move || img(image.clone()).size(side).into_any_element()),
        ),
        (
            "img with a path",
            Box::new(move || img(path.clone()).size(side).into_any_element()),
        ),
        (
            "svg with bytes",
            Box::new(move || {
                svg()
                    .data(&mask)
                    .size(side)
                    .text_color(red())
                    .into_any_element()
            }),
        ),
        (
            "svg with a path",
            Box::new(move || {
                svg()
                    .external_path(external.clone())
                    .size(side)
                    .text_color(red())
                    .into_any_element()
            }),
        ),
    ];
    ways.into_iter()
        .filter_map(|(way, element)| {
            let shot = app
                .render_element(size(side, side), 1., move |_, _| {
                    div().size_full().bg(rgb(0xffffff)).child(element())
                })
                .unwrap();
            let red = shot
                .image
                .pixels()
                .any(|pixel| pixel.0[0] > 200 && pixel.0[1] < 100);
            red.then_some(way)
        })
        .collect()
}

#[test]
fn an_svg_draws_without_reading_files() {
    let folder = folder("named");
    fs::write(folder.join("red.png"), red_png()).unwrap();
    fs::write(folder.join("red.svg"), red_svg()).unwrap();
    let absolute = |name: &str| folder.join(name).display().to_string();
    let relative = format!("{}{}", "../".repeat(30), &absolute("red.png")[1..]);

    let mut app = ScreenshotApp::new().unwrap();
    let mut drawn = Vec::new();
    let mut count = 0;
    for href in [
        absolute("red.png"),
        absolute("red.svg"),
        relative,
        format!("file://{}", absolute("red.png")),
    ] {
        for (name, document) in documents(&href) {
            count += 1;
            let path = folder.join(format!("document-{count}.svg"));
            for way in ways_that_draw(&mut app, path, &document) {
                drawn.push(format!("{name} naming {href}, {way}"));
            }
        }
    }
    assert!(drawn.is_empty(), "these drew a file:\n{}", drawn.join("\n"));
}

#[test]
fn an_svg_draws_the_pictures_it_holds() {
    let folder = folder("held");
    let mut app = ScreenshotApp::new().unwrap();
    let mut count = 0;
    for href in [
        data_url("image/png", &red_png()),
        data_url("image/svg+xml", &red_svg()),
    ] {
        for (name, document) in documents(&href) {
            count += 1;
            let path = folder.join(format!("document-{count}.svg"));
            assert_eq!(
                ways_that_draw(&mut app, path, &document).len(),
                4,
                "{name}, {}",
                &href[..20]
            );
        }
    }
}
