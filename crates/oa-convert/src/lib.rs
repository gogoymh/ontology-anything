//! `oa-convert` turns documents into **located segments**: text (or a page image) plus
//! where it came from, such as a PDF page number, a DOCX paragraph, a PPTX slide, an
//! XLSX sheet and cell range, an HWP or HWPX paragraph, an EPUB chapter or an e-mail
//! header block.
//!
//! It is pure Rust with no system libraries, and it never flattens a document into one
//! Markdown blob, so every fact extracted downstream can point back at its source.
//!
//! ```no_run
//! let bytes = std::fs::read("report.pdf").unwrap();
//! let doc = oa_convert::convert(&bytes, None).unwrap();
//! for seg in &doc.segments {
//!     println!("{} => {:?}", seg.locator.describe(), seg.as_text());
//! }
//! ```

pub mod archive;
mod cfb;
mod chat;
mod cid_tables;
mod code;
mod eml;
mod epub;
mod geo;
pub mod graph;
mod html;
mod hwp;
mod notebook;
mod odt;
mod ooxml;
mod pdf;
mod pdf_cjk;
mod pdf_layout;
mod pdf_vertical;
mod pim;
mod rtf;
pub mod structured;
mod xml;
mod zipx;

use serde::Serialize;
use tracing::info;

pub use graph::{Cite, Edge, Graph, Node};
pub use html::{html_to_blocks, html_to_markdown};
#[doc(hidden)]
pub use pdf::baseline_pages as pdf_baseline_pages;
pub use structured::{Kind, Lang};

/// Document formats this crate reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Format {
    Pdf,
    Docx,
    Pptx,
    Xlsx,
    Epub,
    Eml,
    /// Hancom HWP 5.0, the binary word-processor format.
    Hwp,
    /// Hancom HWPX (OWPML), the XML word-processor format.
    Hwpx,
    /// OpenDocument text (LibreOffice Writer).
    Odt,
    /// Rich Text Format.
    Rtf,
}

impl Format {
    pub const ALL: [Format; 10] = [
        Format::Pdf,
        Format::Docx,
        Format::Pptx,
        Format::Xlsx,
        Format::Epub,
        Format::Eml,
        Format::Hwp,
        Format::Hwpx,
        Format::Odt,
        Format::Rtf,
    ];

    pub fn mime(&self) -> &'static str {
        match self {
            Format::Pdf => "application/pdf",
            Format::Docx => {
                "application/vnd.openxmlformats-officedocument.wordprocessingml.document"
            }
            Format::Pptx => {
                "application/vnd.openxmlformats-officedocument.presentationml.presentation"
            }
            Format::Xlsx => "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
            Format::Epub => "application/epub+zip",
            Format::Eml => "message/rfc822",
            Format::Hwp => "application/x-hwp",
            Format::Hwpx => hwp::HWPX_MIMETYPE,
            Format::Odt => odt::ODT_MIMETYPE,
            Format::Rtf => "application/rtf",
        }
    }

    pub fn extension(&self) -> &'static str {
        match self {
            Format::Pdf => "pdf",
            Format::Docx => "docx",
            Format::Pptx => "pptx",
            Format::Xlsx => "xlsx",
            Format::Epub => "epub",
            Format::Eml => "eml",
            Format::Hwp => "hwp",
            Format::Hwpx => "hwpx",
            Format::Odt => "odt",
            Format::Rtf => "rtf",
        }
    }

    pub fn from_mime(mime: &str) -> Option<Format> {
        let base = mime
            .split(';')
            .next()
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase();
        match base.as_str() {
            "application/haansofthwp" | "application/vnd.hancom.hwp" | "application/hwp" => {
                Some(Format::Hwp)
            }
            "application/haansofthwpx" | "application/vnd.hancom.hwpx" => Some(Format::Hwpx),
            "text/rtf" | "application/x-rtf" => Some(Format::Rtf),
            _ => Format::ALL.into_iter().find(|f| f.mime() == base),
        }
    }

    pub fn from_extension(ext: &str) -> Option<Format> {
        let ext = ext.trim_start_matches('.').to_ascii_lowercase();
        Format::ALL.into_iter().find(|f| f.extension() == ext)
    }
}

/// Where a segment sits in its source document. Only the fields that apply are set.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Locator {
    /// 1-based PDF page.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub page: Option<u32>,
    /// 1-based PPTX slide, in presentation order.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub slide: Option<u32>,
    /// XLSX sheet name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sheet: Option<String>,
    /// XLSX cell range such as `A1:D20`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cell_range: Option<String>,
    /// 1-based DOCX, HWP or HWPX block (paragraph or table row) among the non-empty ones.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub paragraph: Option<u32>,
    /// 1-based EPUB chapter (spine item).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub chapter: Option<u32>,
    /// Free-form part name: the heading a DOCX paragraph sits under, an EPUB chapter
    /// file, `notes` for slide notes, or `headers` / `body` / `attachments` for e-mail.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub section: Option<String>,
    /// Path of the file inside an archive, or the source file name of code and chats.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    /// 1-based line in a source file, calendar, contact card, chat export or GPX file.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line: Option<u32>,
    /// 1-based notebook cell.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cell: Option<u32>,
    /// When a chat message was posted, as written in the export (ISO 8601 when known).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub timestamp: Option<String>,
    /// Chat thread (the parent message's timestamp or id).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub thread: Option<String>,
    /// JSON pointer to the record in a JSON export, such as `/features/3`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pointer: Option<String>,
    /// 1-based picture on a PDF page (chart, diagram, photo) sent to the vision path.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub image: Option<u32>,
    /// The picture's place on the page, `[x, y, w, h]` in PDF points from the
    /// bottom-left corner, when the page's drawing commands tell.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub image_bbox: Option<[u32; 4]>,
}

impl Locator {
    pub fn is_empty(&self) -> bool {
        *self == Locator::default()
    }

    /// Short human form, e.g. `page 3`, `slide 2, notes`, `Sales!A1:D20`.
    pub fn describe(&self) -> String {
        let mut parts: Vec<String> = Vec::new();
        if let Some(p) = self.page {
            parts.push(format!("page {p}"));
        }
        if let Some(i) = self.image {
            parts.push(format!("image {i}"));
        }
        if let Some(s) = self.slide {
            parts.push(format!("slide {s}"));
        }
        match (&self.sheet, &self.cell_range) {
            (Some(s), Some(r)) => parts.push(format!("{s}!{r}")),
            (Some(s), None) => parts.push(format!("sheet {s}")),
            (None, Some(r)) => parts.push(r.clone()),
            (None, None) => {}
        }
        if let Some(c) = self.chapter {
            parts.push(format!("chapter {c}"));
        }
        if let Some(p) = self.paragraph {
            parts.push(format!("paragraph {p}"));
        }
        if let Some(s) = &self.section {
            parts.push(s.clone());
        }
        describe_place(
            &mut parts,
            self.file.as_deref(),
            self.cell,
            self.line,
            self.timestamp.as_deref(),
            self.thread.as_deref(),
            self.pointer.as_deref(),
        );
        parts.join(", ")
    }
}

/// Appends the file, cell, line, message time, thread and JSON pointer parts of a
/// locator description: `src/app.py, line 12`, `cell 3, line 2`, `2024-05-01T09:00:00`.
pub fn describe_place(
    parts: &mut Vec<String>,
    file: Option<&str>,
    cell: Option<u32>,
    line: Option<u32>,
    timestamp: Option<&str>,
    thread: Option<&str>,
    pointer: Option<&str>,
) {
    if let Some(f) = file {
        parts.insert(0, f.to_string());
    }
    if let Some(c) = cell {
        parts.push(format!("cell {c}"));
    }
    if let Some(l) = line {
        parts.push(format!("line {l}"));
    }
    if let Some(t) = timestamp {
        parts.push(t.to_string());
    }
    if let Some(t) = thread {
        parts.push(format!("thread {t}"));
    }
    if let Some(p) = pointer {
        parts.push(p.to_string());
    }
}

/// What a text segment is, so callers can render or weight it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    Body,
    /// A heading; the level (1 = top) is in [`Segment::level`].
    Heading,
    /// Slide speaker notes.
    Notes,
    /// Rows of a table rendered as CSV.
    Table,
    /// E-mail header block.
    Headers,
    /// List of e-mail attachment names.
    Attachments,
    /// A page image (scanned PDF page or embedded picture).
    Image,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Content {
    Text {
        text: String,
    },
    Image {
        mime: String,
        #[serde(serialize_with = "ser_b64")]
        data: Vec<u8>,
    },
}

fn ser_b64<S: serde::Serializer>(data: &[u8], s: S) -> std::result::Result<S::Ok, S::Error> {
    use base64::Engine;
    s.serialize_str(&base64::engine::general_purpose::STANDARD.encode(data))
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Segment {
    pub role: Role,
    /// Heading level (1 = top), only for [`Role::Heading`].
    #[serde(skip_serializing_if = "Option::is_none")]
    pub level: Option<u8>,
    pub locator: Locator,
    #[serde(flatten)]
    pub content: Content,
}

impl Segment {
    pub fn text(role: Role, locator: Locator, text: impl Into<String>) -> Self {
        Segment {
            role,
            level: None,
            locator,
            content: Content::Text { text: text.into() },
        }
    }

    pub fn image(locator: Locator, mime: impl Into<String>, data: Vec<u8>) -> Self {
        Segment {
            role: Role::Image,
            level: None,
            locator,
            content: Content::Image {
                mime: mime.into(),
                data,
            },
        }
    }

    /// The text, or `None` for an image segment.
    pub fn as_text(&self) -> Option<&str> {
        match &self.content {
            Content::Text { text } => Some(text),
            Content::Image { .. } => None,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Document {
    pub format: Format,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    pub segments: Vec<Segment>,
    /// Things the converter could not read (a blank PDF page, an unreadable sheet).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<String>,
}

impl Document {
    pub(crate) fn new(format: Format) -> Self {
        Document {
            format,
            title: None,
            segments: Vec::new(),
            warnings: Vec::new(),
        }
    }

    pub(crate) fn warn(&mut self, msg: String) {
        tracing::warn!(format = ?self.format, "{msg}");
        self.warnings.push(msg);
    }
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("not a PDF, DOCX, PPTX, XLSX, HWP, HWPX, EPUB, EML, ODT or RTF file")]
    Unsupported,
    #[error("cannot read this {format} file: {reason}")]
    Protected {
        format: &'static str,
        reason: &'static str,
    },
    #[error("malformed {format}: {detail}")]
    Malformed {
        format: &'static str,
        detail: String,
    },
    #[error("{0} has no readable content")]
    Empty(&'static str),
}

pub type Result<T> = std::result::Result<T, Error>;

pub(crate) fn malformed(format: &'static str, detail: impl std::fmt::Display) -> Error {
    Error::Malformed {
        format,
        detail: detail.to_string(),
    }
}

/// Detects a document format from its bytes: `%PDF-`, a ZIP holding OOXML parts, an
/// HWPX or EPUB `mimetype`, a compound file with an HWP 5.0 header, or an RFC 822
/// header block.
pub fn sniff(data: &[u8]) -> Option<Format> {
    if data.len() >= 5 && &data[..5] == b"%PDF-" {
        return Some(Format::Pdf);
    }
    if data.starts_with(b"PK\x03\x04") {
        return zipx::sniff(data);
    }
    if data.starts_with(&cfb::MAGIC) {
        return hwp::is_hwp5(data).then_some(Format::Hwp);
    }
    if data.starts_with(b"{\\rtf") {
        return Some(Format::Rtf);
    }
    if eml::looks_like_email(data) {
        return Some(Format::Eml);
    }
    None
}

/// Converts a document. `hint` (a MIME type or file extension) is used only when the
/// bytes alone do not say what the format is.
pub fn convert(data: &[u8], hint: Option<&str>) -> Result<Document> {
    let format = sniff(data)
        .or_else(|| hint.and_then(|h| Format::from_mime(h).or_else(|| Format::from_extension(h))))
        .ok_or(Error::Unsupported)?;
    convert_as(data, format)
}

/// Converts a document of a known format.
pub fn convert_as(data: &[u8], format: Format) -> Result<Document> {
    let started = std::time::Instant::now();
    let doc = match format {
        Format::Pdf => pdf::convert(data)?,
        Format::Docx => ooxml::docx(data)?,
        Format::Pptx => ooxml::pptx(data)?,
        Format::Xlsx => ooxml::xlsx(data)?,
        Format::Epub => epub::convert(data)?,
        Format::Eml => eml::convert(data)?,
        Format::Hwp => hwp::hwp5(data)?,
        Format::Hwpx => hwp::hwpx(data)?,
        Format::Odt => odt::convert(data)?,
        Format::Rtf => rtf::convert(data)?,
    };
    if doc.segments.is_empty() {
        return Err(Error::Empty(format.extension()));
    }
    info!(
        format = format.extension(),
        bytes = data.len(),
        segments = doc.segments.len(),
        images = doc
            .segments
            .iter()
            .filter(|s| s.role == Role::Image)
            .count(),
        warnings = doc.warnings.len(),
        elapsed_ms = started.elapsed().as_millis() as u64,
        "document converted"
    );
    Ok(doc)
}
