//! PDF files, with hayro: safe Rust from end to end. No script of a PDF is
//! ever run, nothing it points to is ever fetched.

use anyhow::bail;
use hayro_interpret::font::GlyphRun;
use hayro_interpret::hayro_syntax::object::Dict;
use hayro_interpret::hayro_syntax::{LoadPdfError, Pdf};
use hayro_interpret::util::TransformExt;
use hayro_interpret::{
    BlendMode, ClipPath, Context, Device, DrawMode, DrawProps, Image, ImageDrawProps,
    InterpreterCache, InterpreterSettings, SoftMask, interpret_page,
};
use kurbo::{BezPath, Rect};

#[cfg(feature = "draw")]
use crate::apart::{self, Job};
use crate::cut;
#[cfg(feature = "draw")]
use crate::guarded;

/// Pages read for their text.
const MAX_PAGES: usize = 2_000;

fn open(bytes: Vec<u8>) -> anyhow::Result<Pdf> {
    match Pdf::new(bytes) {
        Ok(pdf) => Ok(pdf),
        Err(LoadPdfError::Decryption(_)) => bail!("this PDF is locked with a password"),
        Err(LoadPdfError::Invalid) => bail!("this PDF can't be read"),
    }
}

/// How large each page is, in points, as it is shown.
#[cfg(feature = "draw")]
pub fn pages(bytes: Vec<u8>) -> anyhow::Result<Vec<(f32, f32)>> {
    let sizes = apart::run(Job::Pages, bytes)?;
    std::str::from_utf8(&sizes)?
        .lines()
        .map(|l| {
            let (w, h) = l.split_once(' ').unwrap_or_default();
            Ok((w.parse()?, h.parse()?))
        })
        .collect()
}

#[cfg(feature = "draw")]
pub(crate) fn read_pages(bytes: Vec<u8>) -> anyhow::Result<Vec<(f32, f32)>> {
    guarded(|| {
        Ok(open(bytes)?
            .pages()
            .iter()
            .map(|p| p.render_dimensions())
            .collect())
    })
}

/// The words of every page, in the order the PDF draws them.
pub(crate) fn text(bytes: Vec<u8>, max: usize) -> anyhow::Result<String> {
    let pdf = open(bytes)?;
    let cache = InterpreterCache::new();
    let several = pdf.pages().len() > 1;
    let mut out = String::new();
    for (i, page) in pdf.pages().iter().take(MAX_PAGES).enumerate() {
        let (w, h) = page.render_dimensions();
        let mut context = Context::new(
            page.initial_transform(true).to_kurbo(),
            Rect::new(0.0, 0.0, w.into(), h.into()),
            &cache,
            page.xref(),
            InterpreterSettings::default(),
        );
        let mut words = Words::new(max.saturating_sub(out.len()));
        interpret_page(page, &mut context, &mut words);
        let found = words.out.trim();
        if several && !found.is_empty() {
            out.push_str(&format!("--- Page {} ---\n", i + 1));
        }
        out.push_str(found);
        out.push_str("\n\n");
        if out.len() >= max {
            break;
        }
    }
    cut(&mut out, max);
    Ok(out.trim_end().to_owned())
}

/// Takes the letters a page draws, and where, to write words and lines.
struct Words {
    out: String,
    max: usize,
    /// Where the last letter began, and how large it was.
    last: Option<(f64, f64, f64)>,
}

impl Words {
    fn new(max: usize) -> Self {
        Self {
            out: String::new(),
            max,
            last: None,
        }
    }

    fn letter(&mut self, text: &str, x: f64, y: f64, size: f64) {
        if let Some((lx, ly, lsize)) = self.last {
            let em = size.max(lsize).max(1.0);
            let blank = self.out.ends_with([' ', '\n']) || self.out.is_empty();
            if (y - ly).abs() > em * 0.5 {
                // The next line, or a new paragraph when it is far below.
                while self.out.ends_with(' ') {
                    self.out.pop();
                }
                self.out.push_str(if (y - ly).abs() > em * 1.9 {
                    "\n\n"
                } else {
                    "\n"
                });
            } else if !blank && text != " " && (x - lx > advance(&self.out, lsize) || x < lx - em) {
                self.out.push(' ');
            }
        }
        self.out.push_str(text);
        self.last = Some((x, y, size));
    }
}

/// The furthest the letter after the last one can begin without a space
/// between: the widths of letters are not given, so by their shapes.
fn advance(out: &str, size: f64) -> f64 {
    let wide = match out.chars().last() {
        Some('m' | 'w' | 'M' | 'W' | '@' | '—' | '…' | '%') => 1.15,
        Some(
            'i' | 'l' | 'j' | 't' | 'f' | 'r' | 'I' | '.' | ',' | ';' | ':' | '\'' | '’' | '!',
        ) => 0.55,
        Some(c) if c.is_uppercase() => 0.95,
        Some(c) if !c.is_ascii() && !c.is_lowercase() => 1.2,
        _ => 0.78,
    };
    wide * size
}

impl<'a> Device<'a> for Words {
    fn draw_glyph_run(&mut self, run: &GlyphRun<'_, 'a>, props: DrawProps<'a>, _: &DrawMode) {
        if self.out.len() >= self.max {
            return;
        }
        for glyph in run.glyphs() {
            let Some(text) = glyph.as_unicode() else {
                continue;
            };
            let place = (props.transform * glyph.transform()).as_coeffs();
            // A letter is drawn in thousandths of its size.
            let size = place[2].hypot(place[3]) * 1000.0;
            let mut one = [0u8; 4];
            let text: &str = match &text {
                hayro_interpret::hayro_cmap::BfString::Char(c) => c.encode_utf8(&mut one),
                hayro_interpret::hayro_cmap::BfString::String(s) => s,
            };
            if text.chars().all(|c| c.is_control()) {
                continue;
            }
            self.letter(text, place[4], place[5], size);
        }
    }
    fn draw_path(&mut self, _: &BezPath, _: DrawProps<'a>, _: &DrawMode) {}
    fn push_clip_path(&mut self, _: &ClipPath) {}
    fn push_transparency_group(
        &mut self,
        _: f32,
        _: Option<SoftMask<'a>>,
        _: BlendMode,
        _: bool,
        _: bool,
    ) {
    }
    fn draw_image(&mut self, _: Image<'a, '_>, _: ImageDrawProps<'a>) {}
    fn pop_clip(&mut self) {}
    fn pop_transparency_group(&mut self) {}
    fn begin_marked_content(&mut self, _: &[u8], _: Option<&Dict<'_>>) {}
}

/// The widest a page is drawn, in pixels.
#[cfg(feature = "draw")]
const MAX_WIDTH: u32 = 3_000;
/// The most pixels one page takes.
#[cfg(feature = "draw")]
const MAX_PIXELS: f32 = 24_000_000.0;

/// A page (from 0) drawn `width` pixels wide on white, as a PNG.
#[cfg(feature = "draw")]
pub fn draw(bytes: Vec<u8>, page: usize, width: u32) -> anyhow::Result<Vec<u8>> {
    apart::run(Job::Draw(page, width), bytes)
}

#[cfg(feature = "draw")]
pub(crate) fn read_draw(bytes: Vec<u8>, page: usize, width: u32) -> anyhow::Result<Vec<u8>> {
    use hayro::vello_cpu::color::palette::css::WHITE;
    use hayro::{PixmapSettings, RenderCache, RenderSettings, render};
    guarded(|| {
        let pdf = open(bytes)?;
        let Some(page) = pdf.pages().get(page) else {
            bail!("no such page");
        };
        let (w, h) = page.render_dimensions();
        if !(w >= 1.0 && h >= 1.0) {
            bail!("an empty page");
        }
        let scale = (width.clamp(16, MAX_WIDTH) as f32 / w)
            .min((MAX_PIXELS / (w * h)).sqrt())
            .min(f32::from(u16::MAX) / h);
        let pixmap = render(
            page,
            &RenderCache::new(),
            &InterpreterSettings::default(),
            &RenderSettings::default(),
            &PixmapSettings {
                x_scale: scale,
                y_scale: scale,
                bg_color: WHITE,
            },
        );
        let (w, h) = (u32::from(pixmap.width()), u32::from(pixmap.height()));
        // On white, nothing is left to see through.
        let rgb: Vec<u8> = pixmap.data().iter().flat_map(|p| [p.r, p.g, p.b]).collect();
        let mut out = std::io::Cursor::new(Vec::new());
        image::RgbImage::from_raw(w, h, rgb)
            .ok_or_else(|| anyhow::anyhow!("this page can't be drawn"))?
            .write_to(&mut out, image::ImageFormat::Png)?;
        Ok(out.into_inner())
    })
}
