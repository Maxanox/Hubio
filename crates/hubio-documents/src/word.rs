//! A Markdown document written as a Word file (.docx), to send to someone.
//!
//! The words, headings, lists, tables, links of the Web and pictures go in,
//! with Word's own styles: whoever gets it can change the look of the whole
//! document in one place. Links to other files of the user keep their words
//! only: they lead nowhere on another computer.

use std::fmt::Write as _;
use std::io::{Cursor, Write as _};

use pulldown_cmark::{
    Alignment, CodeBlockKind, Event, HeadingLevel, Options, Parser, Tag, TagEnd, TextMergeStream,
};
use zip::write::SimpleFileOptions;

/// The width of the text of an A4 page with 2.5 cm margins, in Word's units
/// (twentieths of a point), and in those of its pictures.
const WIDTH: i64 = 9070;
const WIDTH_EMU: i64 = WIDTH * 635;
/// A picture is never higher than this.
const HEIGHT_EMU: i64 = 18 * 360_000;
/// Pictures of a screen or a camera: 96 points per inch.
const EMU_PER_PIXEL: i64 = 9525;
const MAX_PICTURES: usize = 100;
const MAX_PICTURE_BYTES: usize = 40 * 1024 * 1024;

/// A Word file.
#[derive(Debug)]
pub struct Word {
    pub bytes: Vec<u8>,
    /// Pictures of the document that could not be put in.
    pub left_out: usize,
}

struct Media {
    bytes: Vec<u8>,
    ext: &'static str,
}

/// How the words being written look.
#[derive(Default)]
struct Look {
    bold: usize,
    italic: usize,
    strike: usize,
    link: Option<usize>,
}

/// A list being written: its numbers in `numbering.xml`.
struct List {
    num: usize,
}

struct Writer<'a> {
    body: String,
    /// The paragraph being written: its properties, then its words.
    open: bool,
    look: Look,
    lists: Vec<List>,
    /// The first paragraph of an item carries its mark, the others don't.
    item_mark: bool,
    /// One entry per numbered list: where it starts.
    ordered: Vec<u64>,
    quotes: usize,
    heading: Option<String>,
    first: bool,
    code: Option<String>,
    links: Vec<String>,
    media: Vec<Media>,
    picture: &'a mut dyn FnMut(&str) -> Option<Vec<u8>>,
    picture_bytes: usize,
    /// Inside a picture: its description, which Word keeps for who can't see.
    alt: Vec<(String, String)>,
    left_out: usize,
    columns: Vec<Alignment>,
    cell: Option<usize>,
    header: bool,
}

/// Text in XML: what XML can't hold is left out.
fn xml(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\u{0}'..='\u{8}'
            | '\u{b}'
            | '\u{c}'
            | '\u{e}'..='\u{1f}'
            | '\u{fffe}'
            | '\u{ffff}' => {}
            c => out.push(c),
        }
    }
    out
}

/// `[[A doc]]` is that doc's title.
fn without_doc_links(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find("[[") {
        let after = &rest[start + 2..];
        match after.find("]]") {
            Some(end) if end > 0 && !after[..end].contains(['[', ']', '\n']) => {
                out.push_str(&rest[..start]);
                out.push_str(&after[..end]);
                rest = &after[end + 2..];
            }
            _ => {
                out.push_str(&rest[..start + 2]);
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

impl Writer<'_> {
    fn start_paragraph(&mut self) {
        if self.open {
            return;
        }
        self.open = true;
        self.body.push_str("<w:p><w:pPr>");
        let style = match (&self.heading, self.quotes, self.cell) {
            (Some(h), _, _) => Some(h.clone()),
            (None, 1.., _) => Some("Quote".into()),
            (None, _, Some(_)) => Some("TableText".into()),
            _ if !self.lists.is_empty() => Some("ListParagraph".into()),
            _ => None,
        };
        if let Some(style) = style {
            let _ = write!(self.body, r#"<w:pStyle w:val="{style}"/>"#);
        }
        if let Some(list) = self.lists.last() {
            let level = (self.lists.len() - 1).min(8);
            if self.item_mark {
                let _ = write!(
                    self.body,
                    r#"<w:numPr><w:ilvl w:val="{level}"/><w:numId w:val="{}"/></w:numPr>"#,
                    list.num
                );
                self.item_mark = false;
            } else {
                let _ = write!(self.body, r#"<w:ind w:left="{}"/>"#, 720 * (level + 1));
            }
        }
        if let Some(align) = self.cell.and_then(|c| self.columns.get(c)) {
            let align = match align {
                Alignment::Center => Some("center"),
                Alignment::Right => Some("right"),
                Alignment::None | Alignment::Left => None,
            };
            if let Some(align) = align {
                let _ = write!(self.body, r#"<w:jc w:val="{align}"/>"#);
            }
        }
        self.body.push_str("</w:pPr>");
    }

    fn end_paragraph(&mut self) {
        if self.open {
            self.body.push_str("</w:p>");
            self.open = false;
        }
    }

    /// Words with the look of the moment (`more`: other properties).
    fn words(&mut self, text: &str, more: &str) {
        if text.is_empty() {
            return;
        }
        self.start_paragraph();
        let look = &self.look;
        let mut props = String::from(more);
        if look.link.is_some() {
            props.insert_str(0, r#"<w:rStyle w:val="Hyperlink"/>"#);
        }
        if look.bold > 0 || (self.header && self.cell.is_some()) {
            props.push_str("<w:b/>");
        }
        if look.italic > 0 {
            props.push_str("<w:i/>");
        }
        if look.strike > 0 {
            props.push_str("<w:strike/>");
        }
        let run = format!(
            r#"<w:r><w:rPr>{props}</w:rPr><w:t xml:space="preserve">{}</w:t></w:r>"#,
            xml(text)
        );
        match look.link {
            Some(n) => {
                let _ = write!(
                    self.body,
                    r#"<w:hyperlink r:id="link{n}" w:history="1">{run}</w:hyperlink>"#
                );
            }
            None => self.body.push_str(&run),
        }
    }

    fn line_break(&mut self) {
        self.start_paragraph();
        self.body.push_str("<w:r><w:br/></w:r>");
    }

    fn code_block(&mut self, code: &str) {
        self.end_paragraph();
        self.body
            .push_str(r#"<w:p><w:pPr><w:pStyle w:val="Code"/></w:pPr>"#);
        for (n, line) in code.trim_end_matches('\n').split('\n').enumerate() {
            let line = xml(line).replace('\t', "    ");
            let next = if n > 0 { "<w:br/>" } else { "" };
            let _ = write!(
                self.body,
                r#"<w:r>{next}<w:t xml:space="preserve">{line}</w:t></w:r>"#
            );
        }
        self.body.push_str("</w:p>");
    }

    fn put_picture(&mut self, to: &str, alt: &str) {
        let drawn = (self.media.len() < MAX_PICTURES)
            .then(|| (self.picture)(to))
            .flatten()
            .filter(|b| self.picture_bytes + b.len() <= MAX_PICTURE_BYTES)
            .and_then(|b| crate::picture::ready(b).ok());
        let Some((bytes, ext, (width, height))) = drawn else {
            self.left_out += 1;
            // Its description, or its name, says that something was there.
            let name = to.rsplit('/').next().unwrap_or(to);
            let name = if alt.is_empty() { name } else { alt };
            self.look.italic += 1;
            self.words(&format!("[{name}]"), "");
            self.look.italic -= 1;
            return;
        };
        self.picture_bytes += bytes.len();
        self.media.push(Media { bytes, ext });
        let n = self.media.len();
        let room = WIDTH_EMU - 457_200 * self.lists.len().min(8) as i64;
        let (mut w, mut h) = (
            i64::from(width) * EMU_PER_PIXEL,
            i64::from(height) * EMU_PER_PIXEL,
        );
        if w > room {
            (w, h) = (room, h * room / w);
        }
        if h > HEIGHT_EMU {
            (w, h) = (w * HEIGHT_EMU / h, HEIGHT_EMU);
        }
        let (w, h) = (w.max(1), h.max(1));
        self.start_paragraph();
        let _ = write!(
            self.body,
            r#"<w:r><w:drawing><wp:inline distT="0" distB="0" distL="0" distR="0"><wp:extent cx="{w}" cy="{h}"/><wp:docPr id="{n}" name="Picture {n}" descr="{alt}"/><a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/picture"><pic:pic><pic:nvPicPr><pic:cNvPr id="{n}" name="Picture {n}"/><pic:cNvPicPr/></pic:nvPicPr><pic:blipFill><a:blip r:embed="picture{n}"/><a:stretch><a:fillRect/></a:stretch></pic:blipFill><pic:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="{w}" cy="{h}"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></pic:spPr></pic:pic></a:graphicData></a:graphic></wp:inline></w:drawing></w:r>"#,
            alt = xml(alt),
        );
    }

    fn start(&mut self, tag: Tag) {
        match tag {
            Tag::Heading { level, .. } => {
                self.end_paragraph();
                let level = match level {
                    HeadingLevel::H1 => 1,
                    HeadingLevel::H2 => 2,
                    HeadingLevel::H3 => 3,
                    HeadingLevel::H4 => 4,
                    HeadingLevel::H5 => 5,
                    HeadingLevel::H6 => 6,
                };
                // The first one names the document.
                self.heading = Some(if level == 1 && self.first {
                    "Title".into()
                } else {
                    format!("Heading{level}")
                });
            }
            Tag::BlockQuote(_) => {
                self.end_paragraph();
                self.quotes += 1;
            }
            Tag::CodeBlock(kind) => {
                self.end_paragraph();
                let _: CodeBlockKind = kind;
                self.code = Some(String::new());
            }
            Tag::List(start) => {
                self.end_paragraph();
                let num = match start {
                    // 1: the marks. Each numbered list counts on its own.
                    None => 1,
                    Some(from) => {
                        self.ordered.push(from);
                        1 + self.ordered.len()
                    }
                };
                self.lists.push(List { num });
            }
            Tag::Item => {
                self.end_paragraph();
                self.item_mark = true;
            }
            Tag::Table(columns) => {
                self.end_paragraph();
                let n = columns.len().max(1) as i64;
                self.body.push_str(r#"<w:tbl><w:tblPr><w:tblStyle w:val="TableGrid"/><w:tblW w:w="5000" w:type="pct"/></w:tblPr><w:tblGrid>"#);
                for _ in 0..n {
                    let _ = write!(self.body, r#"<w:gridCol w:w="{}"/>"#, WIDTH / n);
                }
                self.body.push_str("</w:tblGrid>");
                self.columns = columns;
            }
            Tag::TableHead => {
                self.header = true;
                self.body.push_str("<w:tr><w:trPr><w:tblHeader/></w:trPr>");
                self.cell = Some(0);
            }
            Tag::TableRow => {
                self.body.push_str("<w:tr>");
                self.cell = Some(0);
            }
            Tag::TableCell => {
                let fill = if self.header {
                    r#"<w:shd w:val="clear" w:color="auto" w:fill="F2F3F7"/>"#
                } else {
                    ""
                };
                let _ = write!(self.body, "<w:tc><w:tcPr>{fill}</w:tcPr>");
            }
            Tag::Emphasis => self.look.italic += 1,
            Tag::Strong => self.look.bold += 1,
            Tag::Strikethrough => self.look.strike += 1,
            Tag::Link { dest_url, .. } => {
                let web = ["https://", "http://", "mailto:"];
                if web.iter().any(|w| dest_url.starts_with(w)) {
                    self.links.push(dest_url.into_string());
                    self.look.link = Some(self.links.len());
                }
            }
            Tag::Image { dest_url, .. } => {
                self.alt.push((dest_url.into_string(), String::new()));
            }
            _ => {}
        }
    }

    fn end(&mut self, tag: TagEnd) {
        match tag {
            TagEnd::Paragraph => self.end_paragraph(),
            TagEnd::Heading(_) => {
                self.start_paragraph();
                self.end_paragraph();
                self.heading = None;
            }
            TagEnd::BlockQuote(_) => {
                self.end_paragraph();
                self.quotes = self.quotes.saturating_sub(1);
            }
            TagEnd::CodeBlock => {
                if let Some(code) = self.code.take() {
                    self.code_block(&code);
                }
            }
            TagEnd::List(_) => {
                self.end_paragraph();
                self.lists.pop();
            }
            TagEnd::Item => {
                // An empty item still shows its mark.
                if self.item_mark {
                    self.start_paragraph();
                }
                self.end_paragraph();
            }
            TagEnd::Table => {
                // Word joins two tables that touch, and wants a paragraph last.
                self.body
                    .push_str(r#"</w:tbl><w:p><w:pPr><w:spacing w:after="0"/></w:pPr></w:p>"#);
                self.columns.clear();
            }
            TagEnd::TableHead => {
                self.body.push_str("</w:tr>");
                self.header = false;
                self.cell = None;
            }
            TagEnd::TableRow => {
                self.body.push_str("</w:tr>");
                self.cell = None;
            }
            TagEnd::TableCell => {
                self.start_paragraph();
                self.end_paragraph();
                self.body.push_str("</w:tc>");
                self.cell = self.cell.map(|c| c + 1);
            }
            TagEnd::Emphasis => self.look.italic = self.look.italic.saturating_sub(1),
            TagEnd::Strong => self.look.bold = self.look.bold.saturating_sub(1),
            TagEnd::Strikethrough => self.look.strike = self.look.strike.saturating_sub(1),
            TagEnd::Link => self.look.link = None,
            TagEnd::Image => {
                if let Some((to, alt)) = self.alt.pop() {
                    self.put_picture(&to, &alt);
                }
            }
            _ => {}
        }
    }

    fn event(&mut self, event: Event) {
        if let Some((_, alt)) = self.alt.last_mut()
            && let Event::Text(t) | Event::Code(t) = &event
        {
            alt.push_str(t);
            return;
        }
        match event {
            Event::Start(tag) => self.start(tag),
            Event::End(tag) => {
                self.end(tag);
                if !self.body.is_empty() && !self.open && self.heading.is_none() {
                    self.first = false;
                }
            }
            Event::Text(t) => match &mut self.code {
                Some(code) => code.push_str(&t),
                None => self.words(&without_doc_links(&t), ""),
            },
            Event::Code(t) => self.words(
                &t,
                r#"<w:rFonts w:ascii="Consolas" w:hAnsi="Consolas" w:cs="Consolas"/>"#,
            ),
            Event::InlineMath(t) | Event::DisplayMath(t) => {
                self.words(
                    &t,
                    r#"<w:rFonts w:ascii="Cambria Math" w:hAnsi="Cambria Math"/>"#,
                );
            }
            // Docs shows each line on its own.
            Event::SoftBreak | Event::HardBreak => self.line_break(),
            Event::Rule => {
                self.end_paragraph();
                self.body.push_str(r#"<w:p><w:pPr><w:pBdr><w:bottom w:val="single" w:sz="6" w:space="1" w:color="C9CCD6"/></w:pBdr></w:pPr></w:p>"#);
            }
            Event::TaskListMarker(done) => {
                // The box is the mark.
                self.item_mark = false;
                self.words(if done { "☑ " } else { "☐ " }, r#"<w:rFonts w:ascii="Segoe UI Symbol" w:hAnsi="Segoe UI Symbol" w:eastAsia="Segoe UI Symbol"/>"#);
            }
            // Never run, nor shown as if it meant something: its text.
            Event::Html(ref t) | Event::InlineHtml(ref t) => {
                if !t.trim_start().starts_with("<!--") {
                    self.words(t.trim_end_matches('\n'), "");
                }
                if matches!(event, Event::Html(_)) {
                    self.end_paragraph();
                }
            }
            Event::FootnoteReference(t) => self.words(&format!("[{t}]"), ""),
        }
    }
}

const NS: &str = r#"xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:pic="http://schemas.openxmlformats.org/drawingml/2006/picture""#;
const HEAD: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>"#;

fn styles() -> String {
    let mut s = format!(
        r#"{HEAD}<w:styles {NS}><w:docDefaults><w:rPrDefault><w:rPr><w:rFonts w:ascii="Calibri" w:hAnsi="Calibri" w:eastAsia="Calibri" w:cs="Calibri"/><w:sz w:val="22"/><w:szCs w:val="22"/></w:rPr></w:rPrDefault><w:pPrDefault><w:pPr><w:spacing w:after="140" w:line="276" w:lineRule="auto"/></w:pPr></w:pPrDefault></w:docDefaults><w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/><w:qFormat/></w:style><w:style w:type="table" w:default="1" w:styleId="TableNormal"><w:name w:val="Normal Table"/><w:tblPr><w:tblCellMar><w:left w:w="108" w:type="dxa"/><w:right w:w="108" w:type="dxa"/></w:tblCellMar></w:tblPr></w:style>"#
    );
    let mut paragraph = |id: &str, name: &str, p: &str, r: &str| {
        let _ = write!(
            s,
            r#"<w:style w:type="paragraph" w:styleId="{id}"><w:name w:val="{name}"/><w:basedOn w:val="Normal"/><w:next w:val="Normal"/><w:qFormat/><w:pPr>{p}</w:pPr><w:rPr>{r}</w:rPr></w:style>"#
        );
    };
    paragraph(
        "Title",
        "Title",
        r#"<w:keepNext/><w:spacing w:after="240" w:line="240" w:lineRule="auto"/>"#,
        r#"<w:b/><w:sz w:val="48"/><w:szCs w:val="48"/>"#,
    );
    for (level, size, before) in [
        (1, 34, 400),
        (2, 28, 360),
        (3, 25, 280),
        (4, 22, 240),
        (5, 22, 200),
        (6, 22, 200),
    ] {
        paragraph(
            &format!("Heading{level}"),
            &format!("heading {level}"),
            &format!(
                r#"<w:keepNext/><w:keepLines/><w:spacing w:before="{before}" w:after="100" w:line="240" w:lineRule="auto"/><w:outlineLvl w:val="{}"/>"#,
                level - 1
            ),
            &format!(r#"<w:b/><w:sz w:val="{size}"/><w:szCs w:val="{size}"/>"#),
        );
    }
    paragraph(
        "Quote",
        "Quote",
        r#"<w:pBdr><w:left w:val="single" w:sz="18" w:space="12" w:color="C9CCD6"/></w:pBdr><w:ind w:left="360"/>"#,
        r#"<w:color w:val="595C68"/>"#,
    );
    paragraph(
        "ListParagraph",
        "List Paragraph",
        r#"<w:spacing w:after="60"/><w:ind w:left="720"/>"#,
        "",
    );
    paragraph(
        "TableText",
        "Table Text",
        r#"<w:spacing w:before="60" w:after="60" w:line="240" w:lineRule="auto"/>"#,
        "",
    );
    paragraph(
        "Code",
        "Code",
        r#"<w:shd w:val="clear" w:color="auto" w:fill="F2F3F7"/><w:spacing w:line="240" w:lineRule="auto"/>"#,
        r#"<w:rFonts w:ascii="Consolas" w:hAnsi="Consolas" w:cs="Consolas"/><w:sz w:val="19"/><w:szCs w:val="19"/>"#,
    );
    s.push_str(r#"<w:style w:type="character" w:styleId="Hyperlink"><w:name w:val="Hyperlink"/><w:rPr><w:color w:val="2F55C8"/><w:u w:val="single"/></w:rPr></w:style><w:style w:type="table" w:styleId="TableGrid"><w:name w:val="Table Grid"/><w:basedOn w:val="TableNormal"/><w:tblPr><w:tblBorders>"#);
    for side in ["top", "left", "bottom", "right", "insideH", "insideV"] {
        let _ = write!(
            s,
            r#"<w:{side} w:val="single" w:sz="4" w:space="0" w:color="C9CCD6"/>"#
        );
    }
    s.push_str("</w:tblBorders></w:tblPr></w:style></w:styles>");
    s
}

fn numbering(ordered: &[u64]) -> String {
    let mut s = format!("{HEAD}<w:numbering {NS}>");
    for (id, marks) in [(0, ["•", "◦", "▪"]), (1, ["decimal"; 3])] {
        let _ = write!(
            s,
            r#"<w:abstractNum w:abstractNumId="{id}"><w:multiLevelType w:val="hybridMultilevel"/>"#
        );
        for level in 0..9 {
            let mark = marks[level % 3];
            let (format, text) = if id == 0 {
                ("bullet", mark.to_owned())
            } else {
                (mark, format!("%{}.", level + 1))
            };
            let _ = write!(
                s,
                r#"<w:lvl w:ilvl="{level}"><w:start w:val="1"/><w:numFmt w:val="{format}"/><w:lvlText w:val="{text}"/><w:lvlJc w:val="left"/><w:pPr><w:ind w:left="{}" w:hanging="360"/></w:pPr></w:lvl>"#,
                720 * (level + 1)
            );
        }
        s.push_str("</w:abstractNum>");
    }
    s.push_str(r#"<w:num w:numId="1"><w:abstractNumId w:val="0"/></w:num>"#);
    for (n, start) in ordered.iter().enumerate() {
        let _ = write!(
            s,
            r#"<w:num w:numId="{}"><w:abstractNumId w:val="1"/>"#,
            n + 2
        );
        for level in 0..9 {
            let _ = write!(
                s,
                r#"<w:lvlOverride w:ilvl="{level}"><w:startOverride w:val="{start}"/></w:lvlOverride>"#
            );
        }
        s.push_str("</w:num>");
    }
    s.push_str("</w:numbering>");
    s
}

/// `markdown` as a Word file named `title`. `picture` gives the bytes of a
/// picture the document names, or nothing.
pub fn write(
    markdown: &str,
    title: &str,
    picture: &mut dyn FnMut(&str) -> Option<Vec<u8>>,
) -> anyhow::Result<Word> {
    crate::guarded(|| write_all(markdown, title, picture))
}

const OPTIONS: Options = Options::ENABLE_TABLES
    .union(Options::ENABLE_STRIKETHROUGH)
    .union(Options::ENABLE_TASKLISTS)
    .union(Options::ENABLE_MATH);

/// Where the pictures of a document are, as it writes them.
pub fn pictures(markdown: &str) -> Vec<String> {
    Parser::new_ext(markdown, OPTIONS)
        .filter_map(|event| match event {
            Event::Start(Tag::Image { dest_url, .. }) => Some(dest_url.into_string()),
            _ => None,
        })
        .collect()
}

fn write_all(
    markdown: &str,
    title: &str,
    picture: &mut dyn FnMut(&str) -> Option<Vec<u8>>,
) -> anyhow::Result<Word> {
    let mut w = Writer {
        body: String::new(),
        open: false,
        look: Look::default(),
        lists: Vec::new(),
        item_mark: false,
        ordered: Vec::new(),
        quotes: 0,
        heading: None,
        first: true,
        code: None,
        links: Vec::new(),
        media: Vec::new(),
        picture,
        picture_bytes: 0,
        alt: Vec::new(),
        left_out: 0,
        columns: Vec::new(),
        cell: None,
        header: false,
    };
    for event in TextMergeStream::new(Parser::new_ext(markdown, OPTIONS)) {
        w.event(event);
    }
    w.end_paragraph();

    let mut rels = format!(
        r#"{HEAD}<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="styles" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/><Relationship Id="numbering" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/numbering" Target="numbering.xml"/>"#
    );
    for (n, link) in w.links.iter().enumerate() {
        let _ = write!(
            rels,
            r#"<Relationship Id="link{}" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/hyperlink" Target="{}" TargetMode="External"/>"#,
            n + 1,
            xml(link)
        );
    }
    for (n, media) in w.media.iter().enumerate() {
        let n = n + 1;
        let _ = write!(
            rels,
            r#"<Relationship Id="picture{n}" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/image" Target="media/picture{n}.{}"/>"#,
            media.ext
        );
    }
    rels.push_str("</Relationships>");
    let document = format!(
        r#"{HEAD}<w:document {NS}><w:body>{}<w:sectPr><w:pgSz w:w="11906" w:h="16838"/><w:pgMar w:top="1418" w:right="1418" w:bottom="1418" w:left="1418" w:header="709" w:footer="709" w:gutter="0"/></w:sectPr></w:body></w:document>"#,
        w.body
    );
    let core = format!(
        r#"{HEAD}<cp:coreProperties xmlns:cp="http://schemas.openxmlformats.org/package/2006/metadata/core-properties" xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:title>{}</dc:title></cp:coreProperties>"#,
        xml(title)
    );
    let types = format!(
        r#"{HEAD}<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Default Extension="png" ContentType="image/png"/><Default Extension="jpeg" ContentType="image/jpeg"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/><Override PartName="/word/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml"/><Override PartName="/word/numbering.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.numbering+xml"/><Override PartName="/docProps/core.xml" ContentType="application/vnd.openxmlformats-package.core-properties+xml"/></Types>"#
    );
    let package = format!(
        r#"{HEAD}<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="document" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/><Relationship Id="core" Type="http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties" Target="docProps/core.xml"/></Relationships>"#
    );
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let packed = SimpleFileOptions::default();
    for (name, text) in [
        ("[Content_Types].xml", types),
        ("_rels/.rels", package),
        ("docProps/core.xml", core),
        ("word/document.xml", document),
        ("word/_rels/document.xml.rels", rels),
        ("word/styles.xml", styles()),
        ("word/numbering.xml", numbering(&w.ordered)),
    ] {
        zip.start_file(name, packed)?;
        zip.write_all(text.as_bytes())?;
    }
    // Pictures are packed already.
    let stored = packed.compression_method(zip::CompressionMethod::Stored);
    for (n, media) in w.media.iter().enumerate() {
        zip.start_file(format!("word/media/picture{}.{}", n + 1, media.ext), stored)?;
        zip.write_all(&media.bytes)?;
    }
    Ok(Word {
        bytes: zip.finish()?.into_inner(),
        left_out: w.left_out,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read as _;

    fn part(word: &Word, name: &str) -> String {
        let mut z = zip::ZipArchive::new(Cursor::new(&word.bytes)).unwrap();
        let mut out = String::new();
        z.by_name(name).unwrap().read_to_string(&mut out).unwrap();
        // Each part is read back whole: nothing is left open.
        let mut reader = quick_xml::Reader::from_str(&out);
        reader.config_mut().check_end_names = true;
        while !matches!(reader.read_event().unwrap(), quick_xml::events::Event::Eof) {}
        out
    }

    #[test]
    fn a_document_keeps_its_words_and_its_shape() {
        let md = "# House <move>\n\nCall *the* **movers** & [their site](https://a.fr/?a=1&b=2), \
            see [the plan](Plan.md) and [[Garden plans]].\n\n## Before\n\n- [x] books\n- [ ] desk\n  1. sell\n  2. or give\n\n\
            | What | Price |\n| --- | ---: |\n| Van | 90 |\n\n> Quiet\n\n```\nlet a = 1;\n\tb < 2 [[ x ]]\n```\n\n5. five\n6. six\n\n---\nEnd\nof it";
        let word = write(md, "House <move>", &mut |_| None).unwrap();
        let doc = part(&word, "word/document.xml");
        for has in [
            r#"<w:pStyle w:val="Title"/>"#,
            "&lt;move&gt;",
            r#"<w:pStyle w:val="Heading2"/>"#,
            r#"<w:hyperlink r:id="link1""#,
            "Garden plans",
            "☑ ",
            r#"<w:ilvl w:val="1"/><w:numId w:val="2"/>"#,
            r#"<w:jc w:val="right"/>"#,
            r#"<w:pStyle w:val="Quote"/>"#,
            "    b &lt; 2 [[ x ]]",
        ] {
            assert!(doc.contains(has), "{has}");
        }
        assert!(!doc.contains("[[Garden"));
        let rels = part(&word, "word/_rels/document.xml.rels");
        assert!(rels.contains("https://a.fr/?a=1&amp;b=2") && !rels.contains("Plan.md"));
        // The second numbered list counts from its own start.
        let numbers = part(&word, "word/numbering.xml");
        assert!(numbers.contains(r#"<w:num w:numId="3"><w:abstractNumId w:val="1"/><w:lvlOverride w:ilvl="0"><w:startOverride w:val="5"/>"#));
        part(&word, "word/styles.xml");
        part(&word, "docProps/core.xml");
        // What Hubio reads of it is what was written.
        let text = crate::text(crate::Kind::Docx, word.bytes, 10_000).unwrap();
        assert!(
            text.contains("House <move>") && text.contains("movers"),
            "{text}"
        );
    }

    #[test]
    fn pictures_go_in_and_the_others_are_said() {
        let mut png = Cursor::new(Vec::new());
        image::RgbaImage::from_pixel(2000, 1000, image::Rgba([1, 2, 3, 255]))
            .write_to(&mut png, image::ImageFormat::Png)
            .unwrap();
        let png = png.into_inner();
        let md = "![Sea](a.png)\n\n![](gone.png)\n\n![x](bad.png)";
        let word = write(md, "t", &mut |to| match to {
            "a.png" => Some(png.clone()),
            "bad.png" => Some(b"no".to_vec()),
            _ => None,
        })
        .unwrap();
        assert_eq!(word.left_out, 2);
        let doc = part(&word, "word/document.xml");
        // As wide as the page, and in proportion.
        let high = WIDTH_EMU / 2;
        assert!(doc.contains(&format!(r#"cx="{WIDTH_EMU}" cy="{high}""#)));
        assert!(doc.contains(r#"descr="Sea""#) && doc.contains("[gone.png]"));
        let mut z = zip::ZipArchive::new(Cursor::new(&word.bytes)).unwrap();
        assert!(z.by_name("word/media/picture1.png").is_ok());
    }
}
