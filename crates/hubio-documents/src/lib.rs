//! What is in a document, without ever running anything of it.
//!
//! [`text`] gives the words of a PDF, Word, LibreOffice or PowerPoint file:
//! agents read them (`fs_read`), Super+K finds what is inside, Files shows
//! it. [`picture`] makes a picture small enough for a model to look at. With the `draw` feature, [`pdf::draw`] draws a page of a PDF.
//!
//! Documents come from anywhere. The readers are safe Rust, everything they
//! may produce is bounded, and one that fails on a broken file fails alone:
//! the error comes back, never a panic. The programs of Hubio read them in a
//! process apart, with little memory and little time ([`apart`]).

pub mod apart;
mod office;
pub mod pdf;
pub mod picture;
pub mod word;

use std::panic::{AssertUnwindSafe, catch_unwind};

/// The largest document read.
pub const MAX_BYTES: u64 = 48 * 1024 * 1024;
/// The most text one document gives.
pub const MAX_TEXT: usize = 2 * 1024 * 1024;

/// A document whose text is not simply its bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Pdf,
    /// Word.
    Docx,
    /// PowerPoint.
    Pptx,
    /// LibreOffice's text, slides and spreadsheets.
    Odf,
}

impl Kind {
    fn name(self) -> &'static str {
        match self {
            Kind::Pdf => "pdf",
            Kind::Docx => "docx",
            Kind::Pptx => "pptx",
            Kind::Odf => "odf",
        }
    }

    fn named(name: &str) -> Option<Self> {
        [Kind::Pdf, Kind::Docx, Kind::Pptx, Kind::Odf]
            .into_iter()
            .find(|k| k.name() == name)
    }
}

/// What a file is, by its name.
pub fn kind(path: &str) -> Option<Kind> {
    let ext = path.rsplit_once('.')?.1.to_ascii_lowercase();
    Some(match ext.as_str() {
        "pdf" => Kind::Pdf,
        "docx" | "docm" => Kind::Docx,
        "pptx" | "pptm" => Kind::Pptx,
        "odt" | "odp" | "ods" => Kind::Odf,
        _ => return None,
    })
}

/// The text of a document, at most `max` bytes of it.
pub fn text(kind: Kind, bytes: Vec<u8>, max: usize) -> anyhow::Result<String> {
    let words = apart::run(apart::Job::Text(kind, max.min(MAX_TEXT)), bytes)?;
    Ok(String::from_utf8(words)?)
}

/// A picture for a model to look at: a JPEG, not too large.
pub fn picture(bytes: Vec<u8>) -> anyhow::Result<Vec<u8>> {
    apart::run(apart::Job::Picture(picture::SIDE), bytes)
}

/// [`text`], in this process.
fn read(kind: Kind, bytes: Vec<u8>, max: usize) -> anyhow::Result<String> {
    guarded(|| match kind {
        Kind::Pdf => pdf::text(bytes, max),
        Kind::Docx | Kind::Pptx | Kind::Odf => office::text(kind, bytes, max),
    })
}

/// A reader that panics on a broken file is an error like another.
pub(crate) fn guarded<T>(f: impl FnOnce() -> anyhow::Result<T>) -> anyhow::Result<T> {
    catch_unwind(AssertUnwindSafe(f))
        .unwrap_or_else(|_| Err(anyhow::anyhow!("this document can't be read")))
}

/// Cuts at a character, not in the middle of one.
pub(crate) fn cut(text: &mut String, max: usize) {
    if text.len() > max {
        text.truncate(text.floor_char_boundary(max));
    }
}
