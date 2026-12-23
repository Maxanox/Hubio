//! Word, PowerPoint and LibreOffice files: a zip of XML, read for its words.
//! Titles, lists and tables come out as Markdown; the rest of the styles, the
//! pictures and what was deleted under "track changes" are left out.

use std::io::{Cursor, Read};

use anyhow::Context as _;
use quick_xml::Reader;
use quick_xml::events::{BytesStart, Event};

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
            if !out.is_empty() && !out.ends_with("\n\n") {
                out.push('\n');
            }
            out.push_str(&format!("--- Slide {} ---\n\n", i + 1));
        }
        words(&xml, &mut out, max)?;
        if out.len() >= max || left == 0 {
            break;
        }
    }
    cut(&mut out, max);
    Ok(out.trim_end().to_owned())
}

/// What is being read, and what is written of it.
#[derive(Default)]
struct Page {
    /// The paragraph under way.
    line: String,
    /// It is a title of this level.
    heading: Option<usize>,
    /// It is in a list, this deep.
    list: usize,
    item: bool,
    /// The table under way: its rows of cells.
    table: Vec<Vec<String>>,
    /// Tables one inside the other: the inner ones are words of a cell.
    tables: usize,
    last_was_item: bool,
}

impl Page {
    fn end_paragraph(&mut self, out: &mut String) {
        let line = std::mem::take(&mut self.line);
        let (heading, item) = (self.heading.take(), std::mem::take(&mut self.item));
        let line = line.trim();
        if line.is_empty() {
            return;
        }
        if self.tables > 0 {
            if let Some(cell) = self.table.last_mut().and_then(|r| r.last_mut()) {
                if !cell.is_empty() {
                    cell.push(' ');
                }
                cell.push_str(&line.replace("  \n", " ").replace('|', "\\|"));
            }
            return;
        }
        let item = item || self.list > 0;
        if self.last_was_item && !item {
            out.push('\n');
        }
        self.last_was_item = item && heading.is_none();
        match heading {
            Some(level) => {
                out.push_str(&"#".repeat(level.clamp(1, 6)));
                out.push(' ');
            }
            None if item => {
                out.push_str(&"  ".repeat(self.list.saturating_sub(1).min(8)));
                out.push_str("- ");
            }
            None => {}
        }
        out.push_str(line);
        out.push_str(if self.last_was_item { "\n" } else { "\n\n" });
    }

    /// As wide as its widest row: Markdown forgets what goes past the first.
    fn end_table(&mut self, out: &mut String) {
        let mut rows = std::mem::take(&mut self.table);
        for row in &mut rows {
            let full = row.iter().rposition(|c| !c.is_empty()).map_or(0, |i| i + 1);
            row.truncate(full);
        }
        rows.retain(|r| !r.is_empty());
        let width = rows.iter().map(Vec::len).max().unwrap_or(0);
        if std::mem::take(&mut self.last_was_item) {
            out.push('\n');
        }
        for (i, row) in rows.iter().enumerate() {
            out.push('|');
            for at in 0..width {
                out.push(' ');
                out.push_str(row.get(at).map_or("", String::as_str));
                out.push_str(" |");
            }
            out.push('\n');
            if i == 0 {
                out.push('|');
                out.push_str(&" --- |".repeat(width));
                out.push('\n');
            }
        }
        if !rows.is_empty() {
            out.push('\n');
        }
    }
}

/// The level of the style of a paragraph of Word, if it is a title. The names
/// are those of the file, in the language of who wrote it.
fn title_level(style: &str) -> Option<usize> {
    let style = style.to_lowercase();
    let name = style.trim_end_matches(|c: char| c.is_ascii_digit());
    match name.trim() {
        "title" | "titre" if name.len() == style.len() => Some(1),
        "heading" | "titre" | "berschrift" | "überschrift" | "ttulo" | "titolo" | "kop" => {
            style[name.len()..].parse().ok()
        }
        _ => None,
    }
}

fn attribute(e: &BytesStart<'_>, name: &str) -> Option<String> {
    let a = e.try_get_attribute(name).ok()??;
    Some(String::from_utf8_lossy(&a.value).into_owned())
}

/// The words of one XML part, as Markdown.
fn words(xml: &[u8], out: &mut String, max: usize) -> anyhow::Result<()> {
    let mut reader = Reader::from_reader(xml);
    // Every element is opened then closed, the empty ones too.
    reader.config_mut().expand_empty_elements = true;
    // Inside a word (`w:t`, `a:t`), or a LibreOffice paragraph: elsewhere,
    // the text is not the document's.
    let mut inside = 0usize;
    // Inside what is not to be read (a deleted passage, a note's mark).
    let mut skipped = 0usize;
    // Inside the title of a slide.
    let mut slide_title = false;
    // Or in the points under it.
    let mut slide_points = false;
    let mut page = Page::default();
    // What the tables hold is only written at their end.
    let mut taken = 0usize;
    let mut buf = Vec::new();
    loop {
        if out.len() + taken >= max {
            page.end_paragraph(out);
            page.end_table(out);
            return Ok(());
        }
        match reader.read_event_into(&mut buf)? {
            Event::Eof => return Ok(()),
            Event::Start(e) => match e.name().as_ref() {
                b"w:del" | b"text:tracked-changes" | b"office:annotation" => skipped += 1,
                b"w:t" | b"a:t" | b"text:p" => inside += 1,
                b"text:h" => {
                    inside += 1;
                    let level = attribute(&e, "text:outline-level");
                    page.heading = Some(level.and_then(|l| l.parse().ok()).unwrap_or(1));
                }
                b"w:pStyle" => {
                    page.heading = attribute(&e, "w:val").and_then(|s| title_level(&s));
                }
                b"w:numPr" => page.item = true,
                b"text:list" => page.list += 1,
                b"p:sp" => (slide_title, slide_points) = (false, false),
                b"p:ph" => {
                    let part = attribute(&e, "type").unwrap_or_else(|| "body".into());
                    slide_title = matches!(part.as_str(), "title" | "ctrTitle");
                    slide_points = matches!(part.as_str(), "body" | "obj");
                }
                b"w:tbl" | b"a:tbl" | b"table:table" => page.tables += 1,
                b"w:tr" | b"a:tr" | b"table:table-row" if page.tables == 1 => {
                    page.table.push(Vec::new());
                }
                b"w:tc" | b"a:tc" | b"table:table-cell" if page.tables == 1 => {
                    if let Some(row) = page.table.last_mut() {
                        row.push(String::new());
                    }
                }
                b"w:tab" | b"text:tab" if skipped == 0 && inside_text(&page) => {
                    page.line.push('\t');
                }
                b"w:br" | b"a:br" | b"text:line-break" if skipped == 0 => {
                    page.line.push_str("  \n");
                }
                b"text:s" if skipped == 0 => page.line.push(' '),
                _ => {}
            },
            Event::End(e) => match e.name().as_ref() {
                b"w:del" | b"text:tracked-changes" | b"office:annotation" => {
                    skipped = skipped.saturating_sub(1);
                }
                b"w:t" | b"a:t" => inside = inside.saturating_sub(1),
                name @ (b"text:p" | b"text:h" | b"w:p" | b"a:p") => {
                    if name.starts_with(b"text:") {
                        inside = inside.saturating_sub(1);
                    }
                    if slide_title {
                        page.heading = Some(2);
                    }
                    page.item |= slide_points;
                    if skipped == 0 {
                        taken += if page.tables > 0 { page.line.len() } else { 0 };
                        page.end_paragraph(out);
                    }
                }
                b"text:list" => page.list = page.list.saturating_sub(1),
                b"w:tbl" | b"a:tbl" | b"table:table" => {
                    page.tables = page.tables.saturating_sub(1);
                    if page.tables == 0 {
                        page.end_table(out);
                        taken = 0;
                    }
                }
                _ => {}
            },
            Event::Text(t) if inside > 0 && skipped == 0 => page.line.push_str(&t.decode()?),
            // `&amp;`, `&#233;`: given apart from the text around them.
            Event::GeneralRef(r) if inside > 0 && skipped == 0 => {
                if let Some(c) = r.resolve_char_ref()? {
                    page.line.push(c);
                } else {
                    page.line.push_str(match r.decode()?.as_ref() {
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

/// A tab before the first word is only an indent (`w:tab` is also how the
/// stops of a style are written).
fn inside_text(page: &Page) -> bool {
    !page.line.is_empty()
}
