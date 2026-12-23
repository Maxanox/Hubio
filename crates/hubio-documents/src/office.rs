//! Word, PowerPoint and LibreOffice files: a zip of XML, read for its words.
//! Styles, pictures and what was deleted under "track changes" are left out.

use std::io::{Cursor, Read};

use anyhow::Context as _;
use quick_xml::Reader;
use quick_xml::events::Event;

use crate::{Kind, cut};

/// The largest XML read in a document, once unpacked.
const MAX_XML: u64 = 64 * 1024 * 1024;

pub fn text(kind: Kind, bytes: Vec<u8>, max: usize) -> anyhow::Result<String> {
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).context("not a document")?;
    let parts: Vec<String> = match kind {
        Kind::Docx => vec!["word/document.xml".into()],
        Kind::Odf => vec!["content.xml".into()],
        _ => {
            let mut slides: Vec<(u32, String)> = zip
                .file_names()
                .filter_map(|n| {
                    let n = n.ok()?.into_owned();
                    let number = n.strip_prefix("ppt/slides/slide")?.strip_suffix(".xml")?;
                    Some((number.parse().ok()?, n))
                })
                .collect();
            slides.sort();
            slides.into_iter().map(|(_, n)| n).collect()
        }
    };
    let mut out = String::new();
    let mut left = MAX_XML;
    for (i, part) in parts.iter().enumerate() {
        let mut xml = Vec::new();
        zip.by_name(part)
            .context("not a document")?
            .take(left)
            .read_to_end(&mut xml)?;
        left -= xml.len() as u64;
        if kind == Kind::Pptx {
            out.push_str(&format!("--- Slide {} ---\n", i + 1));
        }
        words(&xml, &mut out, max)?;
        if out.len() >= max || left == 0 {
            break;
        }
    }
    cut(&mut out, max);
    Ok(out.trim_end().to_owned())
}

/// The words of one XML part, a line per paragraph.
fn words(xml: &[u8], out: &mut String, max: usize) -> anyhow::Result<()> {
    let mut reader = Reader::from_reader(xml);
    // Inside a word (`w:t`, `a:t`), or a LibreOffice paragraph: elsewhere,
    // the text is not the document's.
    let mut inside = 0usize;
    // Inside what is not to be read (a deleted passage, a note's mark).
    let mut skipped = 0usize;
    let mut buf = Vec::new();
    loop {
        if out.len() >= max {
            return Ok(());
        }
        match reader.read_event_into(&mut buf)? {
            Event::Eof => return Ok(()),
            Event::Start(e) => match e.name().as_ref() {
                b"w:del" | b"text:tracked-changes" | b"office:annotation" => skipped += 1,
                b"w:t" | b"a:t" | b"text:p" | b"text:h" => inside += 1,
                _ => {}
            },
            Event::End(e) => match e.name().as_ref() {
                b"w:del" | b"text:tracked-changes" | b"office:annotation" => {
                    skipped = skipped.saturating_sub(1);
                }
                b"w:t" | b"a:t" => inside = inside.saturating_sub(1),
                b"text:p" | b"text:h" => {
                    inside = inside.saturating_sub(1);
                    end_line(out, skipped);
                }
                b"w:p" | b"a:p" => end_line(out, skipped),
                // Cells of a table stay on their line.
                b"w:tc" | b"a:tc" | b"table:table-cell" if skipped == 0 => {
                    if out.ends_with('\n') {
                        out.pop();
                    }
                    out.push('\t');
                }
                b"w:tr" | b"a:tr" | b"table:table-row" => {
                    out.truncate(out.trim_end_matches('\t').len());
                    end_line(out, skipped);
                }
                _ => {}
            },
            Event::Empty(e) if skipped == 0 => match e.name().as_ref() {
                b"w:tab" | b"text:tab" => out.push('\t'),
                b"w:br" | b"a:br" | b"text:line-break" => out.push('\n'),
                b"text:s" => out.push(' '),
                _ => {}
            },
            Event::Text(t) if inside > 0 && skipped == 0 => {
                out.push_str(&t.decode()?);
            }
            // `&amp;`, `&#233;`: given apart from the text around them.
            Event::GeneralRef(r) if inside > 0 && skipped == 0 => {
                if let Some(c) = r.resolve_char_ref()? {
                    out.push(c);
                } else {
                    out.push_str(match r.decode()?.as_ref() {
                        "amp" => "&",
                        "lt" => "<",
                        "gt" => ">",
                        "quot" => "\"",
                        "apos" => "'",
                        _ => "",
                    });
                }
            }
            _ => {}
        }
        buf.clear();
    }
}

fn end_line(out: &mut String, skipped: usize) {
    if skipped == 0 && !out.is_empty() && !out.ends_with("\n\n") {
        out.push('\n');
    }
}
