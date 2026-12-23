//! `hubio://file/<path>`: a file of the user, for the interface to draw
//! (docs/files.md).
//!
//! Only the interface has it: an app reads files through its tools, with its
//! rights. The bytes come from the core, like everything about files. Only
//! what a page can draw without running anything is given with its real
//! type; the rest is refused, so that no file ever becomes a page.
//!
//! `?thumb=<pixels>` gives a small picture instead: a folder of photos stays
//! light, the engine never decodes them whole.

use std::io::Cursor;

use base64::Engine as _;
use image::{DynamicImage, ImageDecoder, ImageFormat, ImageReader};

/// The largest side of a small picture.
const MAX_THUMB: u32 = 1024;
/// Memory one picture may take once decoded.
const MAX_ALLOC: u64 = 256 * 1024 * 1024;

/// The type of a file the interface can draw, by its name.
pub fn drawable(path: &str) -> Option<&'static str> {
    let ext = path.rsplit_once('.')?.1.to_ascii_lowercase();
    Some(match ext.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "bmp" => "image/bmp",
        "ico" => "image/x-icon",
        "svg" => "image/svg+xml",
        // Read by the interface's own reader, never shown as a page.
        "pdf" => "application/octet-stream",
        _ => return None,
    })
}

/// The bytes the core gave (`file_data`).
pub fn decode(result: &serde_json::Value) -> anyhow::Result<Vec<u8>> {
    let data = result["data"]
        .as_str()
        .ok_or_else(|| anyhow::anyhow!("no data"))?;
    Ok(base64::engine::general_purpose::STANDARD.decode(data)?)
}

/// `bytes` drawn at most `side` pixels wide and high, the right way up. The
/// original when there is nothing to gain (small, or drawn from lines).
pub fn thumbnail(
    bytes: Vec<u8>,
    content_type: &'static str,
    side: u32,
) -> anyhow::Result<(Vec<u8>, &'static str)> {
    if content_type == "image/svg+xml" || bytes.len() < 24 * 1024 {
        return Ok((bytes, content_type));
    }
    let side = side.clamp(16, MAX_THUMB);
    let mut reader = ImageReader::new(Cursor::new(&bytes)).with_guessed_format()?;
    let mut limits = image::Limits::default();
    limits.max_alloc = Some(MAX_ALLOC);
    reader.limits(limits);
    let mut decoder = reader.into_decoder()?;
    let orientation = decoder
        .orientation()
        .unwrap_or(image::metadata::Orientation::NoTransforms);
    let mut picture = DynamicImage::from_decoder(decoder)?.thumbnail(side, side);
    picture.apply_orientation(orientation);
    let mut out = Cursor::new(Vec::new());
    if picture.color().has_alpha() {
        picture.write_to(&mut out, ImageFormat::Png)?;
        Ok((out.into_inner(), "image/png"))
    } else {
        picture.to_rgb8().write_to(&mut out, ImageFormat::Jpeg)?;
        Ok((out.into_inner(), "image/jpeg"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_large_picture_gets_small_and_a_page_is_never_drawn() {
        let noise = image::RgbImage::from_fn(600, 300, |x, y| {
            image::Rgb([
                (x * 7 % 251) as u8,
                (y * 13 % 241) as u8,
                (x * y % 239) as u8,
            ])
        });
        let mut png = Cursor::new(Vec::new());
        DynamicImage::ImageRgb8(noise)
            .write_to(&mut png, ImageFormat::Png)
            .unwrap();
        let (small, kind) = thumbnail(png.into_inner(), "image/png", 120).unwrap();
        assert_eq!(kind, "image/jpeg");
        let small = image::load_from_memory(&small).unwrap();
        assert_eq!((small.width(), small.height()), (120, 60));
        assert!(thumbnail(vec![0; 50_000], "image/png", 120).is_err());
        assert_eq!(drawable("~/a.JPG"), Some("image/jpeg"));
        for page in ["~/a.html", "~/a.xhtml", "~/a.js", "~/a"] {
            assert_eq!(drawable(page), None);
        }
    }
}
