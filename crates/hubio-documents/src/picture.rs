//! A picture made small enough for a model to look at.

use std::io::Cursor;

use anyhow::bail;
use image::codecs::jpeg::JpegEncoder;
use image::{DynamicImage, ImageDecoder, ImageReader, Limits, RgbImage};

/// The longest side given to a model: more is cut down on their side.
pub const SIDE: u32 = 1568;
const MAX_ALLOC: u64 = 512 * 1024 * 1024;

/// A file a model can look at, by its name.
pub fn is_picture(path: &str) -> bool {
    path.rsplit_once('.').is_some_and(|(_, ext)| {
        ["png", "jpg", "jpeg", "gif", "webp", "bmp"].contains(&ext.to_ascii_lowercase().as_str())
    })
}

/// `bytes` as a JPEG, the right way up, at most `side` pixels wide and high.
pub(crate) fn read_small(bytes: Vec<u8>, side: u32) -> anyhow::Result<Vec<u8>> {
    let mut reader = ImageReader::new(Cursor::new(bytes)).with_guessed_format()?;
    let mut limits = Limits::default();
    limits.max_alloc = Some(MAX_ALLOC);
    reader.limits(limits);
    let mut decoder = reader.into_decoder()?;
    let (width, height) = decoder.dimensions();
    if width == 0 || height == 0 {
        bail!("an empty picture");
    }
    let orientation = decoder
        .orientation()
        .unwrap_or(image::metadata::Orientation::NoTransforms);
    let mut picture = DynamicImage::from_decoder(decoder)?;
    if width > side || height > side {
        picture = picture.resize(side, side, image::imageops::FilterType::Triangle);
    }
    picture.apply_orientation(orientation);
    // What is transparent is seen on white.
    let rgb = if picture.color().has_alpha() {
        let from = picture.to_rgba8();
        let mut to = RgbImage::new(from.width(), from.height());
        for (to, from) in to.pixels_mut().zip(from.pixels()) {
            let [r, g, b, a] = from.0.map(u32::from);
            to.0 = [r, g, b].map(|c| ((c * a + 255 * (255 - a)) / 255) as u8);
        }
        to
    } else {
        picture.to_rgb8()
    };
    let mut out = Vec::new();
    rgb.write_with_encoder(JpegEncoder::new_with_quality(&mut out, 88))?;
    Ok(out)
}

/// A picture ready to go in a document: as it is when any program can show it
/// (a PNG, a JPEG the right way up) and it isn't heavy, else as [`SIDE`] says.
/// With its extension, and its width and height.
pub(crate) fn ready(bytes: Vec<u8>) -> anyhow::Result<(Vec<u8>, &'static str, (u32, u32))> {
    const LIGHT: usize = 2 * 1024 * 1024;
    /// Beyond, a header that lies, or a picture no page can hold.
    const SIDE_MAX: u32 = 30_000;
    let reader = ImageReader::new(Cursor::new(&bytes)).with_guessed_format()?;
    let ext = match reader.format() {
        Some(image::ImageFormat::Png) => Some("png"),
        Some(image::ImageFormat::Jpeg) => Some("jpeg"),
        _ => None,
    };
    let mut decoder = reader.into_decoder()?;
    let size = decoder.dimensions();
    let upright = matches!(
        decoder.orientation(),
        Ok(image::metadata::Orientation::NoTransforms)
    );
    drop(decoder);
    if let Some(ext) = ext
        && upright
        && bytes.len() <= LIGHT
        && (1..=SIDE_MAX).contains(&size.0)
        && (1..=SIDE_MAX).contains(&size.1)
    {
        return Ok((bytes, ext, size));
    }
    let small = crate::picture(bytes)?;
    let size = ImageReader::new(Cursor::new(&small))
        .with_guessed_format()?
        .into_dimensions()?;
    Ok((small, "jpeg", size))
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{ImageFormat, Rgba, RgbaImage};

    fn png(width: u32, height: u32, pixel: Rgba<u8>) -> Vec<u8> {
        let mut out = Cursor::new(Vec::new());
        RgbaImage::from_pixel(width, height, pixel)
            .write_to(&mut out, ImageFormat::Png)
            .unwrap();
        out.into_inner()
    }

    #[test]
    fn a_picture_is_made_small_and_opaque() {
        let small = read_small(png(3000, 1000, Rgba([0, 0, 0, 0])), 600).unwrap();
        let read = image::load_from_memory(&small).unwrap().to_rgb8();
        assert_eq!(read.dimensions(), (600, 200));
        assert!(read.get_pixel(10, 10).0.iter().all(|c| *c > 250));
        // One that is small enough stays its size.
        let small = read_small(png(40, 30, Rgba([200, 0, 0, 255])), 600).unwrap();
        assert_eq!(
            image::load_from_memory(&small)
                .unwrap()
                .to_rgb8()
                .dimensions(),
            (40, 30)
        );
    }

    #[test]
    fn what_is_not_a_picture_is_refused() {
        assert!(read_small(b"not a picture".to_vec(), 600).is_err());
        let half = png(300, 300, Rgba([1, 2, 3, 255]));
        assert!(read_small(half[..60].to_vec(), 600).is_err());
        assert!(is_picture("~/Pictures/a b.JPG") && !is_picture("~/a.pdf") && !is_picture("png"));
    }
}
