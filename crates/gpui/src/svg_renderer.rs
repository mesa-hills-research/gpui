// Modified by Mesa Hills Research, as docs/upstream.md in mesa-hills-research/gpui describes.
use crate::{
    AssetSource, DevicePixels, IsZero, RenderImage, Result, SharedString, Size,
    image_decoder::{DEFAULT_MAX_IMAGE_BYTES, catch_panic},
    svg_limits, swap_rgba_pa_to_bgra,
};
use image::Frame;
use resvg::tiny_skia::Pixmap;
use smallvec::SmallVec;
use std::{
    hash::Hash,
    sync::{
        Arc, LazyLock, OnceLock,
        atomic::{AtomicUsize, Ordering},
    },
};
use usvg::roxmltree;

#[cfg(target_os = "macos")]
const EMOJI_FONT_FAMILIES: &[&str] = &["Apple Color Emoji", ".AppleColorEmojiUI"];

#[cfg(target_os = "windows")]
const EMOJI_FONT_FAMILIES: &[&str] = &["Segoe UI Emoji", "Segoe UI Symbol"];

#[cfg(any(target_os = "linux", target_os = "freebsd"))]
const EMOJI_FONT_FAMILIES: &[&str] = &[
    "Noto Color Emoji",
    "Emoji One",
    "Twitter Color Emoji",
    "JoyPixels",
];

#[cfg(not(any(
    target_os = "macos",
    target_os = "windows",
    target_os = "linux",
    target_os = "freebsd",
)))]
const EMOJI_FONT_FAMILIES: &[&str] = &[];

fn is_emoji_presentation(c: char) -> bool {
    static EMOJI_PRESENTATION_REGEX: LazyLock<regex::Regex> =
        LazyLock::new(|| regex::Regex::new("\\p{Emoji_Presentation}").unwrap());
    let mut buf = [0u8; 4];
    EMOJI_PRESENTATION_REGEX.is_match(c.encode_utf8(&mut buf))
}

fn font_has_char(db: &usvg::fontdb::Database, id: usvg::fontdb::ID, ch: char) -> bool {
    db.with_face_data(id, |font_data, face_index| {
        ttf_parser::Face::parse(font_data, face_index)
            .ok()
            .and_then(|face| face.glyph_index(ch))
            .is_some()
    })
    .unwrap_or(false)
}

fn select_emoji_font(
    ch: char,
    fonts: &[usvg::fontdb::ID],
    db: &usvg::fontdb::Database,
    families: &[&str],
) -> Option<usvg::fontdb::ID> {
    for family_name in families {
        let query = usvg::fontdb::Query {
            families: &[usvg::fontdb::Family::Name(family_name)],
            weight: usvg::fontdb::Weight(400),
            stretch: usvg::fontdb::Stretch::Normal,
            style: usvg::fontdb::Style::Normal,
        };

        let Some(id) = db.query(&query) else {
            continue;
        };

        if fonts.contains(&id) || !font_has_char(db, id, ch) {
            continue;
        }

        return Some(id);
    }

    None
}

/// When rendering SVGs, we render them at twice the size to get a higher-quality result.
pub const SMOOTH_SVG_SCALE_FACTOR: f32 = 2.;

#[derive(Clone, PartialEq, Hash, Eq)]
#[expect(missing_docs)]
pub struct RenderSvgParams {
    pub path: SharedString,
    pub size: Size<DevicePixels>,
}

#[derive(Clone)]
/// A struct holding everything necessary to render SVGs.
pub struct SvgRenderer {
    asset_source: Arc<dyn AssetSource>,
    fonts: Arc<SvgFonts>,
    /// Shared by the clones, so a change of the application's limit reaches those that wait to
    /// decode.
    max_image_bytes: Arc<AtomicUsize>,
}

/// A parsed SVG document that can be rasterized at any scale.
///
/// Produced by [`SvgRenderer::parse_svg`] and rasterized by
/// [`SvgRenderer::render_parsed`]. Parsing resolves fonts and converts text
/// to paths, so callers that need to rasterize the same SVG at multiple
/// scales should retain this value to avoid re-paying the parse cost.
pub struct ParsedSvg {
    tree: usvg::Tree,
    /// How deep the elements and what they refer to go.
    levels: usize,
    max_bytes: usize,
}

/// The size in which to rasterize the SVG.
#[derive(Clone, Copy)]
pub enum SvgSize {
    /// A width in device pixels. The SVG retains its aspect ratio.
    Size(Size<DevicePixels>),
    /// An exact width and height in device pixels.
    ExactSize(Size<DevicePixels>),
    /// A logical scaling factor to apply to the size provided by the SVG.
    ScaleFactor(f32),
}

impl From<f32> for SvgSize {
    fn from(scale_factor: f32) -> Self {
        Self::ScaleFactor(scale_factor)
    }
}

impl SvgRenderer {
    /// Creates a new SVG renderer with the provided asset source.
    pub fn new(asset_source: Arc<dyn AssetSource>) -> Self {
        Self {
            fonts: Arc::new(SvgFonts {
                asset_source: asset_source.clone(),
                faces: OnceLock::new(),
            }),
            asset_source,
            max_image_bytes: Arc::new(AtomicUsize::new(DEFAULT_MAX_IMAGE_BYTES)),
        }
    }

    /// Returns the most memory that a picture decoded with this renderer may take. See
    /// [`crate::App::max_image_bytes`].
    pub fn max_image_bytes(&self) -> usize {
        self.max_image_bytes.load(Ordering::Relaxed)
    }

    /// Returns this renderer with a limit of its own for [`Self::max_image_bytes`], such as for a
    /// cache with a budget.
    pub fn with_max_image_bytes(mut self, max_bytes: usize) -> Self {
        self.max_image_bytes = Arc::new(AtomicUsize::new(max_bytes));
        self
    }

    pub(crate) fn set_max_image_bytes(&self, max_bytes: usize) {
        self.max_image_bytes.store(max_bytes, Ordering::Relaxed);
    }

    /// Parses SVG data into a [`ParsedSvg`] that can be rasterized at any scale.
    ///
    /// Returns [`usvg::Error::ElementsLimitReached`] for a document that would take too much memory
    /// or time. See [`Self::max_image_bytes`].
    pub fn parse_svg(&self, bytes: &[u8]) -> Result<ParsedSvg, usvg::Error> {
        let budget = svg_limits::Budget::new(self.max_image_bytes());
        let (tree, levels) = catch_panic(|| parse_within(&budget, bytes, &self.fonts, 0))
            .unwrap_or(Err(svg_limits::TOO_LARGE))?;
        Ok(ParsedSvg {
            tree,
            levels,
            max_bytes: budget.max_bytes,
        })
    }

    /// Rasterizes a previously parsed SVG into an image buffer.
    pub fn render_parsed(
        &self,
        svg: &ParsedSvg,
        size: impl Into<SvgSize>,
    ) -> Result<Arc<RenderImage>, usvg::Error> {
        let (size, image_scale_factor) = match size.into() {
            SvgSize::Size(size) => (SvgSize::Size(size), 1.0),
            SvgSize::ExactSize(size) => (SvgSize::ExactSize(size), 1.0),
            SvgSize::ScaleFactor(scale_factor) => (
                SvgSize::ScaleFactor(scale_factor * SMOOTH_SVG_SCALE_FACTOR),
                SMOOTH_SVG_SCALE_FACTOR,
            ),
        };
        let pixmap = rasterize(svg, size, true)?;
        let mut buffer =
            image::ImageBuffer::from_raw(pixmap.width(), pixmap.height(), pixmap.take()).unwrap();

        for pixel in buffer.chunks_exact_mut(4) {
            swap_rgba_pa_to_bgra(pixel);
        }

        let mut image = RenderImage::new(SmallVec::from_const([Frame::new(buffer)]));
        image.scale_factor = image_scale_factor;
        Ok(Arc::new(image))
    }

    /// Renders the given bytes into an image buffer.
    pub fn render_single_frame(
        &self,
        bytes: &[u8],
        scale_factor: f32,
    ) -> Result<Arc<RenderImage>, usvg::Error> {
        let svg = self.parse_svg(bytes)?;
        self.render_parsed(&svg, scale_factor)
    }

    pub(crate) fn render_alpha_mask(
        &self,
        params: &RenderSvgParams,
        bytes: Option<&[u8]>,
    ) -> Result<Option<(Size<DevicePixels>, Vec<u8>)>> {
        anyhow::ensure!(!params.size.is_zero(), "can't render at a zero size");

        let render_pixmap = |bytes| {
            let pixmap = self.render_pixmap(bytes, SvgSize::Size(params.size))?;

            // Convert the pixmap's pixels into an alpha mask.
            let size = Size::new(
                DevicePixels(pixmap.width() as i32),
                DevicePixels(pixmap.height() as i32),
            );
            let alpha_mask = pixmap
                .pixels()
                .iter()
                .map(|p| p.alpha())
                .collect::<Vec<_>>();

            Ok(Some((size, alpha_mask)))
        };

        if let Some(bytes) = bytes {
            render_pixmap(bytes)
        } else if let Some(bytes) = self.asset_source.load(&params.path)? {
            render_pixmap(&bytes)
        } else {
            Ok(None)
        }
    }

    fn render_pixmap(&self, bytes: &[u8], size: SvgSize) -> Result<Pixmap, usvg::Error> {
        // The caller lays the drawing out by its size, so it isn't drawn smaller to save memory.
        rasterize(&self.parse_svg(bytes)?, size, false)
    }
}

/// Parses an SVG that's inside `levels_around` levels of another one. Returns it with the number of
/// levels down to its deepest element, those around it included.
fn parse_within(
    budget: &svg_limits::Budget,
    bytes: &[u8],
    fonts: &SvgFonts,
    levels_around: usize,
) -> Result<(usvg::Tree, usize), usvg::Error> {
    let text = svg_limits::read(bytes, budget)?;
    let levels = svg_limits::check_text(&text, budget)?;
    with_stack_for(levels, || {
        let options = roxmltree::ParsingOptions {
            allow_dtd: true,
            ..Default::default()
        };
        let document = roxmltree::Document::parse_with_options(&text, options)
            .map_err(usvg::Error::ParsingFailed)?;
        let levels = levels_around + svg_limits::check_references(&document, levels, budget)?;
        if levels > svg_limits::MAX_LEVELS {
            return Err(svg_limits::TOO_LARGE);
        }

        let deepest = AtomicUsize::new(levels);
        let resolvers = usvg::Resolvers {
            image_href: usvg::ImageHrefResolver {
                // An SVG draws without reading files, so only the pictures it holds are drawn.
                resolve_string: Box::new(|_, _, _| {
                    log::debug!("Skipped a picture that an SVG names by its path");
                    None
                }),
                resolve_data: Box::new(|mime, data, _, _| {
                    resolve_picture(mime, data, budget.max_bytes, |svg| {
                        let (tree, levels) = parse_within(budget, svg, fonts, levels).ok()?;
                        deepest.fetch_max(levels, Ordering::Relaxed);
                        Some(tree)
                    })
                }),
            },
            font: fonts,
        };
        let options = usvg::Options {
            max_depth: svg_limits::MAX_LEVELS as u32,
            ..Default::default()
        };
        let tree = with_stack_for(levels, || {
            usvg::Tree::from_xmltree(&document, &options, &resolvers)
        })?;
        Ok((tree, deepest.load(Ordering::Relaxed)))
    })
}

/// Returns the picture in a `data:` URL of an SVG.
fn resolve_picture(
    mime: &str,
    data: Arc<Vec<u8>>,
    max_bytes: usize,
    parse_svg: impl FnOnce(&[u8]) -> Option<usvg::Tree>,
) -> Option<usvg::ImageKind> {
    use image::ImageFormat;
    use usvg::ImageKind;

    let format = match mime {
        "image/jpg" | "image/jpeg" => Some(ImageFormat::Jpeg),
        "image/png" => Some(ImageFormat::Png),
        "image/gif" => Some(ImageFormat::Gif),
        "image/webp" => Some(ImageFormat::WebP),
        "image/svg+xml" => None,
        // The URL doesn't say.
        "text/plain" => image::guess_format(&data).ok(),
        _ => return None,
    };
    let picture = match format {
        Some(ImageFormat::Jpeg) => ImageKind::JPEG(data),
        Some(ImageFormat::Png) => ImageKind::PNG(data),
        Some(ImageFormat::Gif) => ImageKind::GIF(data),
        Some(ImageFormat::WebP) => ImageKind::WEBP(data),
        Some(_) => return None,
        None => return parse_svg(&data).map(ImageKind::SVG),
    };
    let (width, height) = svg_limits::raster_size(&picture)?;
    if width as u64 * height as u64 > max_bytes as u64 / 4 {
        log::warn!("Skipped a picture of {width} x {height} px in an SVG, which is too large");
        return None;
    }
    Some(picture)
}

/// Runs `f`, which goes through `levels` of elements by recursion. usvg and resvg take a few KB of
/// stack for each, and the threads that load pictures may have only 512 KB.
fn with_stack_for<R: Send>(levels: usize, f: impl FnOnce() -> R + Send) -> R {
    const LEVELS_ON_ANY_STACK: usize = 16;
    #[cfg(not(target_family = "wasm"))]
    if levels > LEVELS_ON_ANY_STACK {
        return std::thread::scope(|scope| {
            std::thread::Builder::new()
                .name("svg".into())
                .stack_size(svg_limits::MAX_LEVELS * 256 * 1024)
                .spawn_scoped(scope, f)
                .expect("a thread can be started")
                .join()
                .unwrap_or_else(|panic| std::panic::resume_unwind(panic))
        });
    }
    f()
}

/// The system's fonts and those bundled with the application. They're loaded when an SVG first
/// has text, since cloning the system's database takes a while and most SVGs have none.
struct SvgFonts {
    asset_source: Arc<dyn AssetSource>,
    faces: OnceLock<SvgFaces>,
}

struct SvgFaces {
    db: usvg::fontdb::Database,
    /// The face for each `usvg::FontKey`, which is an index into this list.
    ids: Vec<usvg::fontdb::ID>,
}

impl SvgFaces {
    fn new(db: usvg::fontdb::Database) -> Self {
        let ids = db.faces().map(|face| face.id).collect();
        Self { db, ids }
    }

    fn key(&self, id: usvg::fontdb::ID) -> Option<usvg::FontKey> {
        let index = self.ids.iter().position(|other| *other == id)?;
        Some(usvg::FontKey(index as u64))
    }

    fn id(&self, key: usvg::FontKey) -> Option<usvg::fontdb::ID> {
        self.ids.get(usize::try_from(key.0).ok()?).copied()
    }

    fn select(&self, font: &usvg::Font) -> Option<usvg::fontdb::ID> {
        use usvg::fontdb::Family;

        let families = font
            .families()
            .iter()
            .map(|family| match family {
                usvg::FontFamily::Serif => Family::Serif,
                usvg::FontFamily::SansSerif => Family::SansSerif,
                usvg::FontFamily::Cursive => Family::Cursive,
                usvg::FontFamily::Fantasy => Family::Fantasy,
                usvg::FontFamily::Monospace => Family::Monospace,
                usvg::FontFamily::Named(name) => Family::Name(name),
            })
            .chain([Family::Serif])
            .collect::<Vec<_>>();
        self.db
            .query(&usvg::fontdb::Query {
                families: &families,
                weight: usvg::fontdb::Weight(font.weight()),
                stretch: font.stretch().into(),
                style: font.style().into(),
            })
            .or_else(|| {
                // fontdb doesn't recognize CSS system font keywords like "system-ui"
                // or "ui-sans-serif", so fall back to sans-serif before any face.
                self.db.query(&usvg::fontdb::Query {
                    families: &[Family::SansSerif],
                    ..Default::default()
                })
            })
            .or_else(|| self.ids.first().copied())
    }

    fn select_fallback(&self, ch: char, used: &[usvg::fontdb::ID]) -> Option<usvg::fontdb::ID> {
        if is_emoji_presentation(ch)
            && let Some(id) = select_emoji_font(ch, used, &self.db, EMOJI_FONT_FAMILIES)
        {
            return Some(id);
        }

        let base = self.db.face(*used.first()?)?;
        let face = self.db.faces().find(|face| {
            !used.contains(&face.id)
                && (base.style == face.style
                    || base.weight == face.weight
                    || base.stretch == face.stretch)
                && font_has_char(&self.db, face.id, ch)
        })?;
        Some(face.id)
    }
}

impl SvgFonts {
    fn faces(&self) -> &SvgFaces {
        static SYSTEM_FONT_DB: LazyLock<usvg::fontdb::Database> = LazyLock::new(|| {
            let mut db = usvg::fontdb::Database::new();
            db.load_system_fonts();
            db
        });

        self.faces.get_or_init(|| {
            let mut db = SYSTEM_FONT_DB.clone();
            load_bundled_fonts(&*self.asset_source, &mut db);
            fix_generic_font_families(&mut db);
            SvgFaces::new(db)
        })
    }
}

impl usvg::FontResolver for SvgFonts {
    fn select_font(&self, font: &usvg::Font) -> Option<usvg::FontKey> {
        let faces = self.faces();
        faces.key(faces.select(font)?)
    }

    fn select_fallback(
        &self,
        ch: char,
        _: &usvg::Font,
        used: &[usvg::FontKey],
    ) -> Option<usvg::FontKey> {
        let faces = self.faces();
        let used = used
            .iter()
            .filter_map(|key| faces.id(*key))
            .collect::<Vec<_>>();
        faces.key(faces.select_fallback(ch, &used)?)
    }

    fn load(&self, key: usvg::FontKey) -> Option<usvg::FontData> {
        let faces = self.faces();
        faces.db.with_face_data(faces.id(key)?, |data, index| {
            usvg::FontData::new(data.to_vec(), index)
        })
    }
}

/// Draws an SVG. With `can_shrink`, one that takes too much memory at `size` is drawn smaller.
fn rasterize(svg: &ParsedSvg, size: SvgSize, can_shrink: bool) -> Result<Pixmap, usvg::Error> {
    // Cap the size of the rendered pixmap to avoid texture allocation panics
    // Related issue: #56466
    const MAX_SIZE: f32 = 8192.0;

    let svg_size = svg.tree.size();
    let (mut width, mut height) = match size {
        SvgSize::Size(size) => {
            let scale = i32::from(size.width) as f32 / svg_size.width();
            (svg_size.width() * scale, svg_size.height() * scale)
        }
        SvgSize::ExactSize(size) => (i32::from(size.width) as f32, i32::from(size.height) as f32),
        SvgSize::ScaleFactor(scale) => (svg_size.width() * scale, svg_size.height() * scale),
    };

    if width > MAX_SIZE {
        log::warn!("Attempted to render pixmap where width ({width}) > MAX_SIZE ({MAX_SIZE})");
    }
    if height > MAX_SIZE {
        log::warn!("Attempted to render pixmap where height ({height}) > MAX_SIZE ({MAX_SIZE})");
    }
    let max_pixels = svg.max_bytes as f32 / 4.;
    let scale = (MAX_SIZE / width)
        .min(MAX_SIZE / height)
        .min((max_pixels / (width * height)).sqrt())
        .min(1.0);
    width *= scale;
    height *= scale;

    let draw = || {
        // Layers may take twice the memory of the largest picture on top.
        let mut excess = None;
        for _ in 0..5 {
            let max_bytes = svg.max_bytes.saturating_mul(2);
            excess = svg_limits::check_drawing(&svg.tree, width, height, max_bytes).err();
            if !can_shrink || excess.is_none() {
                break;
            }
            width /= 1.5;
            height /= 1.5;
        }
        if let Some(excess) = excess {
            log::warn!("Skipped an SVG that takes too much {excess:?} to draw");
            return Err(svg_limits::TOO_LARGE);
        }

        // Render the SVG to a pixmap with the specified width and height.
        let mut pixmap = resvg::tiny_skia::Pixmap::new(width as u32, height as u32)
            .ok_or(usvg::Error::InvalidSize)?;

        let transform = resvg::tiny_skia::Transform::from_scale(
            width / svg_size.width(),
            height / svg_size.height(),
        );

        resvg::render(&svg.tree, transform, &mut pixmap.as_mut());

        Ok(pixmap)
    };
    // resvg panics if it can't make a layer, for one.
    catch_panic(|| with_stack_for(svg.levels, draw)).unwrap_or(Err(svg_limits::TOO_LARGE))
}

fn load_bundled_fonts(asset_source: &dyn AssetSource, db: &mut usvg::fontdb::Database) {
    let font_paths = [
        "fonts/ibm-plex-sans/IBMPlexSans-Regular.ttf",
        "fonts/lilex/Lilex-Regular.ttf",
    ];
    for path in font_paths {
        match asset_source.load(path) {
            Ok(Some(data)) => db.load_font_data(data.into_owned()),
            Ok(None) => log::warn!("Bundled font not found: {path}"),
            Err(error) => log::warn!("Failed to load bundled font {path}: {error}"),
        }
    }
}

// fontdb defaults generic families to Microsoft fonts ("Arial", "Times New Roman")
// which aren't installed on most Linux systems. fontconfig normally overrides these,
// but when it fails the defaults remain and all generic family queries return None.
fn fix_generic_font_families(db: &mut usvg::fontdb::Database) {
    use usvg::fontdb::{Family, Query};

    let families_and_fallbacks: &[(Family<'_>, &str)] = &[
        (Family::SansSerif, "IBM Plex Sans"),
        // No serif font bundled; use sans-serif as best available fallback.
        (Family::Serif, "IBM Plex Sans"),
        (Family::Monospace, "Lilex"),
        (Family::Cursive, "IBM Plex Sans"),
        (Family::Fantasy, "IBM Plex Sans"),
    ];

    for (family, fallback_name) in families_and_fallbacks {
        let query = Query {
            families: &[*family],
            ..Default::default()
        };
        if db.query(&query).is_none() {
            match family {
                Family::SansSerif => db.set_sans_serif_family(*fallback_name),
                Family::Serif => db.set_serif_family(*fallback_name),
                Family::Monospace => db.set_monospace_family(*fallback_name),
                Family::Cursive => db.set_cursive_family(*fallback_name),
                Family::Fantasy => db.set_fantasy_family(*fallback_name),
                _ => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use usvg::fontdb::{Database, Family, Query};

    const IBM_PLEX_REGULAR: &[u8] =
        include_bytes!("../../../assets/fonts/ibm-plex-sans/IBMPlexSans-Regular.ttf");
    const LILEX_REGULAR: &[u8] = include_bytes!("../../../assets/fonts/lilex/Lilex-Regular.ttf");

    #[test]
    fn renders_parsed_svg_at_requested_size() -> Result<()> {
        let renderer = SvgRenderer::new(Arc::new(()));
        let svg = renderer.parse_svg(
            br#"<svg xmlns="http://www.w3.org/2000/svg" width="24pt" height="12pt"></svg>"#,
        )?;
        let requested_size = Size::new(DevicePixels(24), DevicePixels(12));
        let image = renderer.render_parsed(&svg, SvgSize::ExactSize(requested_size))?;

        assert_eq!(image.size(0), requested_size);
        Ok(())
    }

    #[test]
    fn preserves_aspect_ratio_for_width_constrained_size() -> Result<()> {
        let renderer = SvgRenderer::new(Arc::new(()));
        let svg = renderer.parse_svg(
            br#"<svg xmlns="http://www.w3.org/2000/svg" width="24pt" height="12pt"></svg>"#,
        )?;
        let image = renderer.render_parsed(
            &svg,
            SvgSize::Size(Size::new(DevicePixels(24), DevicePixels(24))),
        )?;

        assert_eq!(image.size(0), Size::new(DevicePixels(24), DevicePixels(12)));
        Ok(())
    }

    #[test]
    fn an_svg_that_refers_to_itself_is_drawn() -> Result<()> {
        let renderer = SvgRenderer::new(Arc::new(()));
        let pattern = |id: &str, fill: &str| {
            format!(
                r##"<pattern id="{id}" width="9" height="9" patternUnits="userSpaceOnUse"><rect width="9" height="9" {fill}/></pattern>"##
            )
        };
        let three_patterns = [("a", "b"), ("b", "c"), ("c", "a")]
            .map(|(id, next)| pattern(id, &format!(r##"fill="url(#{next})""##)))
            .concat()
            + r##"<rect width="9" height="9" fill="url(#a)"/>"##;
        let mask_and_pattern = pattern("p", r##"mask="url(#m)""##)
            + r##"<mask id="m"><rect width="9" height="9" fill="url(#p)"/></mask><rect width="9" height="9" mask="url(#m)"/>"##;
        let inherited = format!(
            r##"<g fill="url(#p)">{}<rect width="9" height="9"/></g>"##,
            pattern("p", "")
        );
        for content in [three_patterns, mask_and_pattern, inherited] {
            let svg = format!(
                r#"<svg xmlns="http://www.w3.org/2000/svg" width="9" height="9">{content}</svg>"#
            );
            renderer.render_single_frame(svg.as_bytes(), 1.)?;
        }
        Ok(())
    }

    fn db_with_bundled_fonts() -> Database {
        let mut db = Database::new();
        db.load_font_data(IBM_PLEX_REGULAR.to_vec());
        db.load_font_data(LILEX_REGULAR.to_vec());
        db
    }

    #[test]
    fn text_with_split_glyph_clusters_in_mixed_fonts_does_not_panic() {
        let fonts = SvgFonts {
            asset_source: Arc::new(()),
            faces: OnceLock::from(SvgFaces::new(db_with_bundled_fonts())),
        };
        let resolvers = usvg::Resolvers {
            font: &fonts,
            ..Default::default()
        };

        // A base letter followed by a stack of combining marks. Under HarfBuzz's
        // default cluster merging every mark glyph shares the base's byte index,
        // which is the "glyph splitting" condition that triggered the panic. The
        // chunk must use two different fonts so the buggy merge path runs.
        let zalgo = "e\u{0301}\u{0302}\u{0303}\u{0304}\u{0306}\u{0307}\u{0308}\u{030a}";
        let svg = format!(
            r#"<svg viewBox="0 0 200 200" xmlns="http://www.w3.org/2000/svg"><text font-family="Lilex" font-size="32">{zalgo}<tspan font-family="IBM Plex Sans">{zalgo}</tspan></text></svg>"#
        );

        // Before the fix this aborts via panic with a message like
        // "removal index (is 5) should be < len (is 5)".
        usvg::Tree::from_data(svg.as_bytes(), &usvg::Options::default(), &resolvers)
            .expect("SVG with mixed-font text should parse");
    }

    #[test]
    fn test_is_emoji_presentation() {
        let cases = [
            ("a", false),
            ("Z", false),
            ("1", false),
            ("#", false),
            ("*", false),
            ("漢", false),
            ("中", false),
            ("カ", false),
            ("©", false),
            ("♥", false),
            ("😀", true),
            ("✅", true),
            ("🇺🇸", true),
            // SVG fallback is not cluster-aware yet
            ("©️", false),
            ("♥️", false),
            ("1️⃣", false),
        ];
        for (s, expected) in cases {
            assert_eq!(
                is_emoji_presentation(s.chars().next().unwrap()),
                expected,
                "for char {:?}",
                s
            );
        }
    }

    #[test]
    fn fix_generic_font_families_sets_all_families() {
        let mut db = db_with_bundled_fonts();
        fix_generic_font_families(&mut db);

        let families = [
            Family::SansSerif,
            Family::Serif,
            Family::Monospace,
            Family::Cursive,
            Family::Fantasy,
        ];

        for family in families {
            let query = Query {
                families: &[family],
                ..Default::default()
            };
            assert!(
                db.query(&query).is_some(),
                "Expected generic family {family:?} to resolve after fix_generic_font_families"
            );
        }
    }

    #[test]
    fn test_select_emoji_font_skips_family_without_glyph() {
        let mut db = db_with_bundled_fonts();

        let ibm_plex_sans = db
            .query(&usvg::fontdb::Query {
                families: &[usvg::fontdb::Family::Name("IBM Plex Sans")],
                weight: usvg::fontdb::Weight(400),
                stretch: usvg::fontdb::Stretch::Normal,
                style: usvg::fontdb::Style::Normal,
            })
            .unwrap();
        let lilex = db
            .query(&usvg::fontdb::Query {
                families: &[usvg::fontdb::Family::Name("Lilex")],
                weight: usvg::fontdb::Weight(400),
                stretch: usvg::fontdb::Stretch::Normal,
                style: usvg::fontdb::Style::Normal,
            })
            .unwrap();
        let selected = select_emoji_font('│', &[], &db, &["IBM Plex Sans", "Lilex"]).unwrap();

        assert_eq!(selected, lilex);
        assert!(!font_has_char(&db, ibm_plex_sans, '│'));
        assert!(font_has_char(&db, selected, '│'));
    }

    #[test]
    fn fix_generic_font_families_monospace_resolves_to_lilex() {
        let mut db = db_with_bundled_fonts();
        fix_generic_font_families(&mut db);

        let query = Query {
            families: &[Family::Monospace],
            ..Default::default()
        };
        let id = db.query(&query).expect("Monospace should resolve");
        let face = db.face(id).expect("Face should exist");
        assert!(
            face.families.iter().any(|(name, _)| name.contains("Lilex")),
            "Monospace should map to Lilex, got {:?}",
            face.families
        );
    }
}
