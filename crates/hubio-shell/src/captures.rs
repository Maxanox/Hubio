//! A picture of the screen (Settings › Shortcuts, "Capture the screen").
//!
//! The engine keeps what it just drew, the home page shows it frozen, and
//! the user chooses a part of it: copied, or also saved in
//! `~/Pictures/Screenshots`. In memory only until then, one at a time, and
//! only the home page can see it: an app or an agent never does.

use std::io::Cursor;
use std::sync::{Arc, Mutex};

use image::{ImageFormat, RgbaImage};

/// A smaller part was a click, not a choice.
const SMALLEST: u32 = 4;

#[derive(Default)]
struct State {
    last: u64,
    picture: Option<(u64, Arc<RgbaImage>)>,
    /// The last part copied, until something else is: what to paste where the
    /// system has no clipboard.
    copied: Option<Arc<RgbaImage>>,
}

#[derive(Default)]
pub struct Captures(Mutex<State>);

/// A part of the picture, each side from 0 to 1: whatever the scale of the
/// screen.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Part {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl Captures {
    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// What is on the screen now, in place of the one before.
    pub fn keep(&self, picture: RgbaImage) -> u64 {
        let mut s = self.lock();
        s.last += 1;
        s.picture = Some((s.last, Arc::new(picture)));
        s.last
    }

    /// The one held: the user is choosing in it.
    pub fn held(&self) -> Option<u64> {
        self.lock().picture.as_ref().map(|(id, _)| *id)
    }

    pub fn forget(&self, id: u64) {
        let mut s = self.lock();
        if s.picture.as_ref().is_some_and(|(i, _)| *i == id) {
            s.picture = None;
        }
    }

    fn get(&self, id: u64) -> Option<Arc<RgbaImage>> {
        let s = self.lock();
        let (i, picture) = s.picture.as_ref()?;
        (*i == id).then(|| picture.clone())
    }

    /// The whole picture, for the home page. Not compressed: it is shown at
    /// once and goes no further.
    pub fn shown(&self, id: u64) -> Option<Vec<u8>> {
        let picture = self.get(id)?;
        let mut out = Cursor::new(Vec::new());
        opaque(&picture).write_to(&mut out, ImageFormat::Bmp).ok()?;
        Some(out.into_inner())
    }

    pub fn copied(&self, picture: Option<Arc<RgbaImage>>) {
        self.lock().copied = picture;
    }

    /// The picture in the clipboard. `None` when it holds text: that is what
    /// is pasted.
    pub fn pasted(&self) -> Option<Arc<RgbaImage>> {
        #[cfg(feature = "servo")]
        if let Ok(mut clipboard) = arboard::Clipboard::new() {
            if clipboard.get_text().is_ok_and(|t| !t.is_empty()) {
                return None;
            }
            if let Ok(i) = clipboard.get_image() {
                let (w, h) = (i.width as u32, i.height as u32);
                return RgbaImage::from_raw(w, h, i.bytes.into_owned()).map(Arc::new);
            }
        }
        self.lock().copied.clone()
    }

    /// The part chosen.
    pub fn part(&self, id: u64, part: Part) -> Option<RgbaImage> {
        let picture = self.get(id)?;
        let (w, h) = picture.dimensions();
        let along = |from: f64, size: f64, all: u32| {
            let at = |v: f64| (v.clamp(0.0, 1.0) * f64::from(all)).round() as u32;
            let start = at(from);
            (start, at(from + size).saturating_sub(start))
        };
        let (x, width) = along(part.x, part.width, w);
        let (y, height) = along(part.y, part.height, h);
        (width >= SMALLEST && height >= SMALLEST)
            .then(|| image::imageops::crop_imm(&*picture, x, y, width, height).to_image())
    }
}

/// The engine leaves some of what it draws half transparent: on the screen,
/// it is not.
fn opaque(picture: &RgbaImage) -> image::RgbImage {
    let mut out = image::RgbImage::new(picture.width(), picture.height());
    for (to, from) in out.pixels_mut().zip(picture.pixels()) {
        to.0.copy_from_slice(&from.0[..3]);
    }
    out
}

/// The file of a picture.
pub fn png(picture: &RgbaImage) -> Result<Vec<u8>, String> {
    let mut out = Cursor::new(Vec::new());
    opaque(picture)
        .write_to(&mut out, ImageFormat::Png)
        .map_err(|e| e.to_string())?;
    Ok(out.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;

    fn screen() -> RgbaImage {
        RgbaImage::from_fn(200, 100, |x, y| Rgba([x as u8, y as u8, 7, 90]))
    }

    fn part(x: f64, y: f64, width: f64, height: f64) -> Part {
        Part {
            x,
            y,
            width,
            height,
        }
    }

    #[test]
    fn a_part_is_cut_where_it_was_chosen() {
        let c = Captures::default();
        let id = c.keep(screen());
        let cut = c.part(id, part(0.5, 0.2, 0.25, 0.5)).unwrap();
        assert_eq!(cut.dimensions(), (50, 50));
        assert_eq!(cut.get_pixel(0, 0).0[..2], [100, 20]);
        // Drawn past the edge: what is on the screen.
        let cut = c.part(id, part(0.9, 0.9, 5.0, 5.0)).unwrap();
        assert_eq!(cut.dimensions(), (20, 10));
        assert!(c.part(id, part(0.5, 0.5, 0.001, 0.5)).is_none());
        // Not a place: nothing is cut.
        assert!(c.part(id, part(f64::NAN, 0.0, 0.5, 0.5)).is_none());
    }

    #[test]
    fn only_the_last_one_is_there_and_not_for_long() {
        let c = Captures::default();
        let first = c.keep(screen());
        let second = c.keep(screen());
        assert!(c.shown(first).is_none());
        c.forget(first);
        assert!(c.shown(second).is_some_and(|b| b.starts_with(b"BM")));
        c.forget(second);
        assert!(c.shown(second).is_none());
    }

    #[test]
    fn the_file_has_no_transparency() {
        let bytes = png(&screen()).unwrap();
        let read = image::load_from_memory(&bytes).unwrap();
        assert!(!read.color().has_alpha());
        assert_eq!(read.to_rgb8().get_pixel(3, 4).0, [3, 4, 7]);
    }
}
