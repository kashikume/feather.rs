//! Decoding images from memory into 8-bit RGBA pixels: PNG and JPEG, told apart by their content.
//!
//! Atlases are loaded through it (`Atlas::new_from_image`); an app can use it for the pixels
//! themselves, e.g. to scale a picture before making an atlas of it (`Atlas::from_rgba`).

use anyhow::{anyhow, bail, Context, Result};
use zune_core::bytestream::ZCursor;
use zune_core::colorspace::ColorSpace as JpegColorSpace;
use zune_core::options::DecoderOptions;
use zune_jpeg::JpegDecoder;

/// The largest width and height of an image that is decoded. A damaged header can't ask for more
/// memory than such an image takes, 1 GiB.
pub const MAX_IMAGE_SIZE: u32 = 16384;

const PNG_MAGIC: &[u8] = b"\x89PNG\r\n\x1a\n";
const JPEG_MAGIC: &[u8] = b"\xff\xd8\xff";

/// A format `decode_rgba` reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImageFormat {
    Png,
    Jpeg,
}

impl std::fmt::Display for ImageFormat {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(match self {
            ImageFormat::Png => "PNG",
            ImageFormat::Jpeg => "JPEG",
        })
    }
}

/// A decoded image: 8-bit RGBA pixels, row by row from the top, `width * height * 4` bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RgbaImage {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

/// The format of the image in `bytes`, by its first bytes; `None` if it is neither.
pub fn detect_format(bytes: &[u8]) -> Option<ImageFormat> {
    if bytes.starts_with(PNG_MAGIC) {
        Some(ImageFormat::Png)
    } else if bytes.starts_with(JPEG_MAGIC) {
        Some(ImageFormat::Jpeg)
    } else {
        None
    }
}

/// Decodes a PNG or a JPEG, whichever `bytes` hold, into 8-bit RGBA pixels.
///
/// - PNG: any colour type and bit depth.
/// - JPEG: baseline and progressive; colour, grey and CMYK. Every pixel is opaque. The missing
///   part of a file that ends too early comes out grey, without an error. The orientation and the
///   colour profile a camera or an editor may have written are ignored: pixels come as stored.
///
/// Fails for other formats, damaged files and images larger than `MAX_IMAGE_SIZE`.
pub fn decode_rgba(bytes: &[u8]) -> Result<RgbaImage> {
    let format = detect_format(bytes).context("neither a PNG nor a JPEG")?;
    match format {
        ImageFormat::Png => decode_png(bytes),
        ImageFormat::Jpeg => decode_jpeg(bytes),
    }
    .with_context(|| format!("invalid or unsupported {format}"))
}

fn check_size(width: u32, height: u32) -> Result<()> {
    if width > MAX_IMAGE_SIZE || height > MAX_IMAGE_SIZE {
        bail!("{width}x{height} is over the limit of {MAX_IMAGE_SIZE}x{MAX_IMAGE_SIZE}");
    }
    Ok(())
}

fn decode_png(bytes: &[u8]) -> Result<RgbaImage> {
    let mut decoder = png::Decoder::new(bytes);
    // Palette and low bit depths expand to 8 bits, 16-bit channels are cut down to 8.
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = decoder.read_info()?;
    check_size(reader.info().width, reader.info().height)?;

    let mut buffer = vec![0; reader.output_buffer_size()];
    let info = reader.next_frame(&mut buffer)?;
    buffer.truncate(info.buffer_size());

    let pixels = match info.color_type {
        png::ColorType::Rgba => buffer,
        png::ColorType::Rgb => buffer
            .chunks_exact(3)
            .flat_map(|p| [p[0], p[1], p[2], 255])
            .collect(),
        png::ColorType::Grayscale => buffer.iter().flat_map(|&g| [g, g, g, 255]).collect(),
        png::ColorType::GrayscaleAlpha => buffer
            .chunks_exact(2)
            .flat_map(|p| [p[0], p[0], p[0], p[1]])
            .collect(),
        png::ColorType::Indexed => bail!("Indexed PNG was not expanded"),
    };

    Ok(RgbaImage {
        width: info.width,
        height: info.height,
        pixels,
    })
}

fn decode_jpeg(bytes: &[u8]) -> Result<RgbaImage> {
    // The size is checked while the headers are read, before memory is taken for the pixels.
    let options = DecoderOptions::default()
        .set_max_width(MAX_IMAGE_SIZE as usize)
        .set_max_height(MAX_IMAGE_SIZE as usize)
        .set_strict_mode(false)
        .jpeg_set_out_colorspace(JpegColorSpace::RGBA);
    let mut decoder = JpegDecoder::new_with_options(ZCursor::new(bytes), options);
    let pixels = decoder.decode().map_err(|e| anyhow!("{e}"))?;
    let (width, height) = decoder.output_dimensions().context("no size")?;
    if pixels.len() != width * height * 4 {
        bail!("{} bytes decoded for {width}x{height}", pixels.len());
    }
    Ok(RgbaImage {
        width: width as u32,
        height: height as u32,
        pixels,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    macro_rules! testdata {
        ($name:literal, $extension:literal) => {
            include_bytes!(concat!("../testdata/jpeg/", $name, ".", $extension)).as_slice()
        };
    }

    const BASELINE: &[u8] = testdata!("baseline_444", "jpg");

    /// Position of the frame header's marker (`FF C0`) in `BASELINE`. After it come the
    /// header's length (2 bytes), the bits per sample (1), the height and the width (2 each).
    fn frame_header() -> usize {
        BASELINE.windows(2).position(|w| w == [0xff, 0xc0]).unwrap()
    }

    /// Checks `jpeg` against the pixels Pillow decoded from it: decoders round differently, so
    /// a channel may be off by up to `tolerance`.
    fn check(name: &str, jpeg: &[u8], expected: &[u8], tolerance: u8) {
        assert_eq!(detect_format(jpeg), Some(ImageFormat::Jpeg), "{name}");
        let image = decode_rgba(jpeg).unwrap();
        let expected = decode_rgba(expected).unwrap();
        assert_eq!((image.width, image.height), (50, 34), "{name}");
        assert_eq!((expected.width, expected.height), (50, 34), "{name}");
        assert_eq!(image.pixels.len(), 50 * 34 * 4, "{name}");
        assert!(image.pixels.chunks_exact(4).all(|p| p[3] == 255), "{name}");
        let worst = image
            .pixels
            .iter()
            .zip(&expected.pixels)
            .map(|(a, b)| a.abs_diff(*b))
            .max()
            .unwrap();
        assert!(worst <= tolerance, "{name}: off by {worst}");
    }

    #[test]
    fn jpegs_match_another_decoder() {
        macro_rules! check_file {
            ($name:literal) => {
                check($name, testdata!($name, "jpg"), testdata!($name, "png"), 3)
            };
        }
        check_file!("baseline_444");
        check_file!("baseline_420");
        check_file!("progressive");
        check_file!("restart");
        check_file!("grey");
        check_file!("cmyk");
    }

    #[test]
    fn grey_jpeg_has_equal_channels() {
        let image = decode_rgba(testdata!("grey", "jpg")).unwrap();
        assert!(image
            .pixels
            .chunks_exact(4)
            .all(|p| p[0] == p[1] && p[1] == p[2]));
    }

    #[test]
    fn format_is_told_by_content() {
        assert_eq!(detect_format(BASELINE), Some(ImageFormat::Jpeg));
        assert_eq!(
            detect_format(testdata!("grey", "png")),
            Some(ImageFormat::Png)
        );
        for other in [
            &b""[..],
            b"\xff\xd8",
            b"\x89PNG",
            b"GIF89a",
            b"not an image",
        ] {
            assert_eq!(detect_format(other), None);
            let err = decode_rgba(other).unwrap_err().to_string();
            assert!(err.contains("neither a PNG nor a JPEG"), "{err}");
        }
    }

    #[test]
    fn truncated_jpeg_keeps_its_first_rows() {
        let whole = decode_rgba(BASELINE).unwrap();
        let image = decode_rgba(&BASELINE[..BASELINE.len() * 3 / 4]).unwrap();
        assert_eq!((image.width, image.height), (50, 34));
        // The first row of blocks is there, the last one isn't.
        let row = 50 * 4;
        assert_eq!(image.pixels[..8 * row], whole.pixels[..8 * row]);
        assert_ne!(image.pixels[33 * row..], whole.pixels[33 * row..]);
    }

    #[test]
    fn jpeg_cut_in_its_headers_fails() {
        for length in [3, 20, frame_header() + 4] {
            let err = decode_rgba(&BASELINE[..length]).unwrap_err().to_string();
            assert!(err.contains("JPEG"), "{err}");
        }
    }

    #[test]
    fn unsupported_jpegs_fail() {
        // Arithmetic coding (the frame header's marker is `FF C9`).
        let mut jpeg = BASELINE.to_vec();
        jpeg[frame_header() + 1] = 0xc9;
        assert!(decode_rgba(&jpeg).is_err());
        // 12 bits per sample.
        let mut jpeg = BASELINE.to_vec();
        jpeg[frame_header() + 4] = 12;
        assert!(decode_rgba(&jpeg).is_err());
    }

    #[test]
    fn too_large_images_fail() {
        let size = (MAX_IMAGE_SIZE as u16 + 1).to_be_bytes();
        for offset in [5, 7] {
            let mut jpeg = BASELINE.to_vec();
            let at = frame_header() + offset;
            jpeg[at..at + 2].copy_from_slice(&size);
            let err = format!("{:#}", decode_rgba(&jpeg).unwrap_err());
            assert!(err.contains("16385"), "{err}");
        }

        for (width, height) in [(MAX_IMAGE_SIZE + 1, 1), (1, MAX_IMAGE_SIZE + 1)] {
            let mut png = Vec::new();
            let mut encoder = png::Encoder::new(&mut png, width, height);
            encoder.set_color(png::ColorType::Grayscale);
            let mut writer = encoder.write_header().unwrap();
            writer
                .write_image_data(&vec![0; (width * height) as usize])
                .unwrap();
            writer.finish().unwrap();
            let err = format!("{:#}", decode_rgba(&png).unwrap_err());
            assert!(err.contains("over the limit"), "{err}");
        }
    }

    /// Not a check, a measurement: decoding the test app's room texture. Run in release with
    /// `cargo test --release -p feather decoding_time -- --ignored --nocapture`, with the paths
    /// of the images in `FEATHER_IMAGES`, separated by `;`.
    #[test]
    #[ignore]
    fn decoding_time() {
        for path in std::env::var("FEATHER_IMAGES").unwrap().split(';') {
            let bytes = std::fs::read(path).unwrap();
            let mut times: Vec<f64> = (0..20)
                .map(|_| {
                    let start = std::time::Instant::now();
                    std::hint::black_box(decode_rgba(&bytes).unwrap());
                    start.elapsed().as_secs_f64() * 1000.0
                })
                .collect();
            times.sort_by(f64::total_cmp);
            println!("{path}: {} bytes, median {:.1} ms", bytes.len(), times[10]);
        }
    }
}
