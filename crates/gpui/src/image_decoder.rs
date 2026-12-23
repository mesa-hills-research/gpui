//! Decodes pictures within the memory that the application gives them. Every frame of an animation
//! has the size of the whole picture.

use image::{
    AnimationDecoder as _, DynamicImage, Frame, Frames, ImageDecoder, ImageError, ImageFormat,
    ImageReader, Limits, Rgba,
    codecs::{gif::GifDecoder, webp::WebPDecoder},
    error::{
        DecodingError, LimitError, LimitErrorKind, ParameterError, ParameterErrorKind,
        UnsupportedError, UnsupportedErrorKind,
    },
    metadata::Orientation,
};
use smallvec::SmallVec;
use std::{io::Cursor, panic::AssertUnwindSafe};
use thiserror::Error;

/// The default for [`crate::App::max_image_bytes`]. It holds a picture of 8192 x 8192, which is
/// about the largest texture that many graphics cards take.
pub(crate) const DEFAULT_MAX_IMAGE_BYTES: usize = 256 * 1024 * 1024;

const MB: f64 = 1024. * 1024.;

/// A picture that wasn't decoded.
#[derive(Debug, Error)]
pub(crate) enum DecodeError {
    #[error(
        "The picture is {width} x {height} px, more than the {} MB a picture may take",
        *max_bytes as f64 / MB
    )]
    TooLarge {
        width: u32,
        height: u32,
        max_bytes: usize,
        #[source]
        source: ImageError,
    },
    #[error(transparent)]
    Image(#[from] ImageError),
}

impl DecodeError {
    fn too_large(width: u32, height: u32, max_bytes: usize) -> Self {
        Self::TooLarge {
            width,
            height,
            max_bytes,
            source: too_much_memory(),
        }
    }

    /// Returns the error of the `image` crate that says the same.
    pub(crate) fn into_image_error(self) -> ImageError {
        match self {
            Self::TooLarge { source, .. } | Self::Image(source) => source,
        }
    }
}

pub(crate) fn too_much_memory() -> ImageError {
    ImageError::Limits(LimitError::from_kind(LimitErrorKind::InsufficientMemory))
}

/// Decodes a picture to BGRA. All its frames together take at most `max_bytes`. An animation
/// that needs more, or that breaks off, keeps the frames before that.
///
/// While it runs, decoding may take twice `max_bytes` on top for the picture as the file has it
/// and for the decoder's own buffers.
pub(crate) fn decode(
    bytes: &[u8],
    format: ImageFormat,
    max_bytes: usize,
) -> Result<SmallVec<[Frame; 1]>, DecodeError> {
    // Whoever waits for the picture gets an error, whatever happens in the decoder.
    catch_panic(|| decode_frames(bytes, format, max_bytes)).unwrap_or_else(|| {
        let error = DecodingError::new(format.into(), "the decoder panicked");
        Err(ImageError::Decoding(error).into())
    })
}

/// Returns the result of `f`, or `None` if it panics.
pub(crate) fn catch_panic<R>(f: impl FnOnce() -> R) -> Option<R> {
    std::panic::catch_unwind(AssertUnwindSafe(f)).ok()
}

fn decode_frames(
    bytes: &[u8],
    format: ImageFormat,
    max_bytes: usize,
) -> Result<SmallVec<[Frame; 1]>, DecodeError> {
    match format {
        ImageFormat::Gif => {
            let mut decoder = GifDecoder::new(Cursor::new(bytes))?;
            let picture = picture_bytes(&decoder, max_bytes)?;
            // The decoder keeps the picture as the last frame left it. For each frame it also
            // allocates the part that changes and, unless that's all of it, a new picture.
            decoder.set_limits(limits((max_bytes as u64).saturating_add(2 * picture)))?;
            decode_animation(decoder.into_frames(), max_bytes)
        }
        ImageFormat::WebP => {
            let mut decoder = WebPDecoder::new(Cursor::new(bytes))?;
            if decoder.has_animation() {
                picture_bytes(&decoder, max_bytes)?;
                let _ = decoder.set_background_color(Rgba([0, 0, 0, 0]));
                decode_animation(decoder.into_frames(), max_bytes)
            } else {
                decode_still(decoder, Some(webp_orientation(bytes)), max_bytes)
            }
        }
        // This decoder takes no limits.
        ImageFormat::OpenExr => {
            let kind = UnsupportedErrorKind::Format(format.into());
            let error = UnsupportedError::from_format_and_kind(format.into(), kind);
            Err(ImageError::Unsupported(error).into())
        }
        _ => {
            let mut reader = ImageReader::with_format(Cursor::new(bytes), format);
            reader.limits(limits(max_bytes as u64));
            decode_still(reader.into_decoder()?, None, max_bytes)
        }
    }
}

fn limits(max_bytes: u64) -> Limits {
    let mut limits = Limits::default();
    limits.max_alloc = Some(max_bytes);
    limits
}

/// Returns what the decoded picture takes at 4 bytes a pixel, or an error if that's more than
/// `max_bytes`.
fn picture_bytes(decoder: &impl ImageDecoder, max_bytes: usize) -> Result<u64, DecodeError> {
    let (width, height) = decoder.dimensions();
    match (width as u64 * height as u64).checked_mul(4) {
        Some(bytes) if bytes <= max_bytes as u64 => Ok(bytes),
        _ => Err(DecodeError::too_large(width, height, max_bytes)),
    }
}

fn decode_still(
    mut decoder: impl ImageDecoder,
    orientation: Option<Orientation>,
    max_bytes: usize,
) -> Result<SmallVec<[Frame; 1]>, DecodeError> {
    picture_bytes(&decoder, max_bytes)?;
    // `Limits` counts what the decoder allocates and not the buffer it decodes into, which takes
    // up to 16 bytes a pixel.
    let decoded = decoder.total_bytes();
    if decoded > (max_bytes as u64).saturating_mul(2) {
        let (width, height) = decoder.dimensions();
        return Err(DecodeError::too_large(width, height, max_bytes));
    }
    decoder.set_limits(limits((max_bytes as u64).saturating_add(decoded)))?;

    let orientation = match orientation {
        Some(orientation) => orientation,
        None => decoder.orientation()?,
    };
    let mut image = DynamicImage::from_decoder(decoder)?;
    image.apply_orientation(orientation);
    let mut frame = Frame::new(image.into_rgba8());
    swap_red_and_blue(&mut frame);
    Ok(SmallVec::from_elem(frame, 1))
}

fn decode_animation(
    frames: Frames<'_>,
    max_bytes: usize,
) -> Result<SmallVec<[Frame; 1]>, DecodeError> {
    let mut decoded = SmallVec::<[Frame; 1]>::new();
    let mut bytes = 0;
    for frame in frames {
        let mut frame = match frame {
            Ok(frame) => frame,
            Err(error) if decoded.is_empty() => return Err(error.into()),
            // The decoder may return the same error for each further frame.
            Err(error) => {
                log::debug!("An animation ends after {} frames: {error}", decoded.len());
                break;
            }
        };
        // A frame of a few pixels still takes a `Frame` and an allocation.
        bytes += frame.buffer().len().max(2 * size_of::<Frame>());
        if bytes > max_bytes && !decoded.is_empty() {
            log::warn!(
                "Only the first {} frames of an animation are shown, because all of them take \
                 more than the {} MB a picture may take",
                decoded.len(),
                max_bytes as f64 / MB
            );
            break;
        }
        swap_red_and_blue(&mut frame);
        decoded.push(frame);
    }
    if decoded.is_empty() {
        let error = ParameterError::from_kind(ParameterErrorKind::NoMoreData);
        return Err(ImageError::Parameter(error).into());
    }
    Ok(decoded)
}

fn swap_red_and_blue(frame: &mut Frame) {
    for pixel in frame.buffer_mut().chunks_exact_mut(4) {
        pixel.swap(0, 2);
    }
}

/// Reads how a WebP is turned. The decoder can do this too, but it copies the EXIF data first.
fn webp_orientation(bytes: &[u8]) -> Orientation {
    let mut chunks = bytes.get(12..).unwrap_or_default();
    while let Some((header, rest)) = chunks.split_first_chunk::<8>() {
        let [a, b, c, d, size @ ..] = *header;
        let size = u32::from_le_bytes(size) as usize;
        if [a, b, c, d] == *b"EXIF" {
            return rest
                .get(..size)
                .and_then(Orientation::from_exif_chunk)
                .unwrap_or(Orientation::NoTransforms);
        }
        chunks = size
            .checked_next_multiple_of(2)
            .and_then(|size| rest.get(size..))
            .unwrap_or_default();
    }
    Orientation::NoTransforms
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::{Image, SvgRenderer};
    use std::sync::Arc;

    const LIMIT: usize = 1024 * 1024;

    /// A frame of one pixel at the top left of a GIF.
    const GIF_FRAME: &[u8] = &[0x2c, 0, 0, 0, 0, 1, 0, 1, 0, 0, 2, 2, 0x44, 1, 0];

    /// Returns a GIF of `side` x `side` with `frames` frames, and then `end`.
    pub(crate) fn gif(side: u16, frames: usize, end: &[u8]) -> Vec<u8> {
        let [low, high] = side.to_le_bytes();
        let mut gif = b"GIF89a".to_vec();
        gif.extend([low, high, low, high, 0x80, 0, 0]);
        gif.extend([0, 0, 0, 255, 255, 255]);
        gif.extend(GIF_FRAME.repeat(frames));
        gif.extend(end);
        gif
    }

    /// Returns a file with `chunks` in it, each a name and its content.
    fn riff_chunks(chunks: &[(&[u8; 4], &[u8])]) -> Vec<u8> {
        let mut bytes = Vec::new();
        for (name, content) in chunks {
            bytes.extend(*name);
            bytes.extend((content.len() as u32).to_le_bytes());
            bytes.extend(*content);
            bytes.extend(vec![0; content.len() % 2]);
        }
        bytes
    }

    /// Returns a WebP of `side` x `side` whose `frames` frames change one pixel each.
    fn animated_webp(side: u32, frames: usize) -> Vec<u8> {
        let mut still = Cursor::new(Vec::new());
        image::RgbaImage::from_pixel(1, 1, Rgba([255, 0, 0, 255]))
            .write_to(&mut still, ImageFormat::WebP)
            .unwrap();
        let mut frame = vec![0; 16];
        frame[12] = 100;
        frame.extend(&still.into_inner()[12..]);

        let [low, high, ..] = (side - 1).to_le_bytes();
        let header = [0x12, 0, 0, 0, low, high, 0, low, high, 0];
        let mut chunks: Vec<(&[u8; 4], &[u8])> = vec![(b"VP8X", &header), (b"ANIM", &[0; 6])];
        chunks.extend(vec![(b"ANMF", frame.as_slice()); frames]);
        let mut content = b"WEBP".to_vec();
        content.extend(riff_chunks(&chunks));
        riff_chunks(&[(b"RIFF", &content)])
    }

    fn frame_count(bytes: &[u8], format: ImageFormat) -> usize {
        decode(bytes, format, LIMIT).unwrap().len()
    }

    fn refuse(bytes: &[u8], format: ImageFormat) -> DecodeError {
        match decode(bytes, format, LIMIT) {
            Ok(frames) => panic!("decoded {} frames of {format:?}", frames.len()),
            Err(error) => error,
        }
    }

    #[test]
    fn an_animation_that_breaks_off_keeps_the_frames_before() {
        let bad_lzw = [0x2c, 0, 0, 0, 0, 1, 0, 1, 0, 0, 2, 2, 0xff, 0xff, 0, 0x3b];
        let bad_code_size = [0x2c, 0, 0, 0, 0, 1, 0, 1, 0, 0, 99, 2, 0x44, 1, 0, 0x3b];
        for end in [
            &[0x3b][..],
            &[],
            &GIF_FRAME[..7],
            &GIF_FRAME[..12],
            &[0x99; 40],
            &bad_lzw,
            &bad_code_size,
        ] {
            assert_eq!(
                frame_count(&gif(100, 3, end), ImageFormat::Gif),
                3,
                "{end:x?}"
            );
        }

        let webp = animated_webp(100, 3);
        assert_eq!(frame_count(&webp, ImageFormat::WebP), 3);
        assert_eq!(frame_count(&webp[..webp.len() - 9], ImageFormat::WebP), 2);
    }

    #[test]
    fn an_animation_without_a_whole_frame_is_an_error() {
        for end in [&[][..], &[0x3b], &GIF_FRAME[..7], &[0x99; 40]] {
            let error = refuse(&gif(100, 0, end), ImageFormat::Gif);
            assert!(matches!(error, DecodeError::Image(_)), "{end:x?}, {error}");
        }
    }

    #[test]
    fn an_animation_keeps_the_frames_that_fit() {
        // Each frame takes 256 KB.
        for (frames, kept) in [(3, 3), (4, 4), (5, 4), (12_000, 4)] {
            assert_eq!(
                frame_count(&gif(256, frames, &[0x3b]), ImageFormat::Gif),
                kept,
                "{frames} frames"
            );
        }
        assert_eq!(frame_count(&animated_webp(256, 5), ImageFormat::WebP), 4);
        // Frames of a pixel aren't free.
        assert!(frame_count(&gif(1, 100_000, &[0x3b]), ImageFormat::Gif) < 10_000);
    }

    #[test]
    fn a_frame_larger_than_the_limit_ends_the_animation() {
        let huge = [
            0x2c, 0, 0, 0, 0, 0xff, 0xff, 0xff, 0xff, 0, 2, 2, 0x44, 1, 0, 0x3b,
        ];
        assert_eq!(frame_count(&gif(100, 2, &huge), ImageFormat::Gif), 2);
        let error = refuse(&gif(100, 0, &huge), ImageFormat::Gif);
        assert!(matches!(error.into_image_error(), ImageError::Limits(_)));
    }

    #[test]
    fn a_picture_of_exactly_the_limit_is_decoded() {
        for format in [
            ImageFormat::Png,
            ImageFormat::Bmp,
            ImageFormat::WebP,
            ImageFormat::Tiff,
        ] {
            let encode = |width, height| {
                let mut bytes = Cursor::new(Vec::new());
                image::RgbaImage::new(width, height)
                    .write_to(&mut bytes, format)
                    .unwrap();
                bytes.into_inner()
            };
            assert_eq!(frame_count(&encode(512, 512), format), 1, "{format:?}");
            let error = refuse(&encode(513, 512), format);
            assert_eq!(
                error.to_string(),
                "The picture is 513 x 512 px, more than the 1 MB a picture may take",
                "{format:?}"
            );
        }
        // Twice as large before it becomes 8 bits a channel.
        let mut bytes = Cursor::new(Vec::new());
        DynamicImage::new_rgba16(512, 512)
            .write_to(&mut bytes, ImageFormat::Png)
            .unwrap();
        assert_eq!(frame_count(bytes.get_ref(), ImageFormat::Png), 1);
    }

    /// Each file has the header of a picture of 60000 x 60000.
    #[test]
    fn a_picture_over_the_limit_is_an_error_in_every_format() {
        let side = 60_000u32;
        let mut png = Cursor::new(Vec::new());
        image::GrayImage::new(1, 1)
            .write_to(&mut png, ImageFormat::Png)
            .unwrap();
        let mut png = png.into_inner();
        png[16..20].copy_from_slice(&side.to_be_bytes());
        png[20..24].copy_from_slice(&side.to_be_bytes());
        let checksum = crc32(&png[12..29]);
        png[29..33].copy_from_slice(&checksum.to_be_bytes());

        let mut jpeg = Cursor::new(Vec::new());
        image::RgbImage::new(16, 16)
            .write_to(&mut jpeg, ImageFormat::Jpeg)
            .unwrap();
        let mut jpeg = jpeg.into_inner();
        let frame = jpeg
            .windows(2)
            .position(|marker| marker == [0xff, 0xc0])
            .unwrap();
        let [_, _, high, low] = side.to_be_bytes();
        jpeg[frame + 5..frame + 9].copy_from_slice(&[high, low, high, low]);

        let bmp = |bits: u8, compression: u8| {
            let mut bmp = b"BM\0\0\0\0\0\0\0\0\x36\0\0\0\x28\0\0\0".to_vec();
            bmp.extend(side.to_le_bytes());
            bmp.extend(side.to_le_bytes());
            bmp.extend([1, 0, bits, 0, compression]);
            bmp.resize(2000, 0);
            bmp
        };

        let mut farbfeld = b"farbfeld".to_vec();
        farbfeld.extend(side.to_be_bytes());
        farbfeld.extend(side.to_be_bytes());

        for (name, bytes, format) in [
            ("GIF", gif(side as u16, 1, &[0x3b]), ImageFormat::Gif),
            ("WebP", animated_webp(side, 1), ImageFormat::WebP),
            ("PNG", png, ImageFormat::Png),
            ("JPEG", jpeg, ImageFormat::Jpeg),
            ("BMP", bmp(24, 0), ImageFormat::Bmp),
            ("BMP of a bit a pixel", bmp(1, 0), ImageFormat::Bmp),
            ("compressed BMP", bmp(8, 1), ImageFormat::Bmp),
            ("PBM", b"P4 60000 60000\n\0".to_vec(), ImageFormat::Pnm),
            ("PPM", b"P6 60000 60000 255\n\0".to_vec(), ImageFormat::Pnm),
            (
                "PPM as text",
                b"P3 60000 60000 255\n1 1 1".to_vec(),
                ImageFormat::Pnm,
            ),
            (
                "Radiance",
                b"#?RADIANCE\nFORMAT=32-bit_rle_rgbe\n\n-Y 60000 +X 60000\n".to_vec(),
                ImageFormat::Hdr,
            ),
            ("farbfeld", farbfeld, ImageFormat::Farbfeld),
        ] {
            let error = refuse(&bytes, format);
            assert!(
                matches!(error, DecodeError::TooLarge { .. }),
                "{name}, {error}"
            );
        }
    }

    fn crc32(bytes: &[u8]) -> u32 {
        !bytes.iter().fold(!0, |crc, byte| {
            (0..8).fold(crc ^ *byte as u32, |crc, _| {
                if crc & 1 == 1 {
                    0xedb8_8320 ^ (crc >> 1)
                } else {
                    crc >> 1
                }
            })
        })
    }

    #[test]
    fn a_limit_can_be_turned_off() {
        for (bytes, format) in [
            (gif(300, 5, &[0x3b]), ImageFormat::Gif),
            (animated_webp(300, 5), ImageFormat::WebP),
        ] {
            assert_eq!(decode(&bytes, format, usize::MAX).unwrap().len(), 5);
        }
        for format in [ImageFormat::Png, ImageFormat::Tiff, ImageFormat::WebP] {
            let mut bytes = Cursor::new(Vec::new());
            image::RgbaImage::new(600, 600)
                .write_to(&mut bytes, format)
                .unwrap();
            assert_eq!(
                decode(bytes.get_ref(), format, usize::MAX).unwrap().len(),
                1
            );
        }
    }

    /// Returns a PNG of one pixel with a palette of `size` bytes, 3 for each color.
    fn png_with_palette(size: usize) -> Vec<u8> {
        let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
        for (name, content) in [
            (b"IHDR", &[0, 0, 0, 1, 0, 0, 0, 1, 8, 3, 0, 0, 0][..]),
            (b"PLTE", &vec![0; size]),
            // The pixel, stored without compression.
            (b"IDAT", b"\x78\x01\x01\x02\0\xfd\xff\0\0\0\x02\0\x01"),
            (b"IEND", &[]),
        ] {
            let chunk = [name, content].concat();
            png.extend((content.len() as u32).to_be_bytes());
            png.extend(&chunk);
            png.extend(crc32(&chunk).to_be_bytes());
        }
        png
    }

    #[test]
    fn a_decoder_that_panics_returns_an_error() {
        assert_eq!(frame_count(&png_with_palette(3), ImageFormat::Png), 1);
        let error = refuse(&png_with_palette(4), ImageFormat::Png);
        assert!(
            error.to_string().contains("the decoder panicked"),
            "{error}"
        );
    }

    #[test]
    fn an_exr_is_not_decoded() {
        let error = refuse(b"\x76\x2f\x31\x01\x02\0\0\0", ImageFormat::OpenExr);
        assert!(matches!(
            error.into_image_error(),
            ImageError::Unsupported(_)
        ));
    }

    #[test]
    fn a_webp_is_turned_as_its_metadata_says() {
        let mut still = Cursor::new(Vec::new());
        image::RgbaImage::new(3, 2)
            .write_to(&mut still, ImageFormat::WebP)
            .unwrap();
        // Big-endian EXIF data with one entry, an orientation of 6 (a quarter turn).
        let quarter_turn = b"MM\0*\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01\0\x06\0\0\0\0\0\0";
        let with_metadata = |exif_size: u32| {
            let mut content = b"WEBPVP8X\x0a\0\0\0\x18\0\0\0\x02\0\0\x01\0\0".to_vec();
            content.extend(&still.get_ref()[12..]);
            content.extend(b"EXIF");
            content.extend(exif_size.to_le_bytes());
            content.extend(quarter_turn);
            riff_chunks(&[(b"RIFF", &content)])
        };
        let size = |bytes: &[u8]| {
            decode(bytes, ImageFormat::WebP, LIMIT).unwrap()[0]
                .buffer()
                .dimensions()
        };
        assert_eq!(size(still.get_ref()), (3, 2));
        assert_eq!(size(&with_metadata(quarter_turn.len() as u32)), (2, 3));
        // Metadata that isn't in the file is ignored.
        assert_eq!(size(&with_metadata(0xffff_fff0)), (3, 2));
    }

    #[test]
    fn an_image_in_memory_says_why_it_is_not_decoded() {
        let renderer = SvgRenderer::new(Arc::new(())).with_max_image_bytes(LIMIT);
        let image = |bytes| Image::from_bytes(crate::ImageFormat::Gif, bytes);
        let animation = image(gif(256, 5, &[0x99; 9]))
            .to_image_data(renderer.clone())
            .unwrap();
        assert_eq!(animation.frame_count(), 4);

        let error = image(gif(40_000, 1, &[0x3b]))
            .to_image_data(renderer)
            .unwrap_err();
        assert_eq!(
            error.to_string(),
            "The picture is 40000 x 40000 px, more than the 1 MB a picture may take"
        );
        // An application can tell it from a broken picture.
        assert!(error.chain().any(|error| {
            matches!(
                error.downcast_ref::<ImageError>(),
                Some(ImageError::Limits(_))
            )
        }));
    }
}
