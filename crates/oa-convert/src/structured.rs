//! Structured text inputs whose facts are read without a model: source code, Jupyter
//! notebooks, chat exports (Slack, Discord, KakaoTalk, WhatsApp), iCalendar, vCard,
//! GeoJSON and GPX. [`sniff_text`] tells them apart by content (code by its MIME type
//! or extension), and [`extract`] reads one into a [`Graph`].

use tracing::{debug, info};

use crate::graph::Graph;
use crate::{Locator, Segment};

/// Programming languages the code reader understands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Lang {
    Python,
    JavaScript,
    TypeScript,
    Rust,
    Go,
    Java,
}

impl Lang {
    pub fn name(self) -> &'static str {
        match self {
            Lang::Python => "python",
            Lang::JavaScript => "javascript",
            Lang::TypeScript => "typescript",
            Lang::Rust => "rust",
            Lang::Go => "go",
            Lang::Java => "java",
        }
    }

    /// From a notebook kernel or language name (`python3`, `typescript`, `rust`).
    pub fn from_name(s: &str) -> Option<Lang> {
        let s = s.to_ascii_lowercase();
        Some(match s.as_str() {
            _ if s.starts_with("python") => Lang::Python,
            "javascript" | "js" | "node" | "nodejs" => Lang::JavaScript,
            "typescript" | "ts" | "deno" => Lang::TypeScript,
            "rust" => Lang::Rust,
            "go" | "golang" => Lang::Go,
            "java" => Lang::Java,
            _ => return None,
        })
    }
}

/// A structured input kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Kind {
    Code(Lang),
    Ipynb,
    Ics,
    Vcard,
    GeoJson,
    Gpx,
    Slack,
    Discord,
    KakaoTalk,
    WhatsApp,
}

/// File extensions of each kind, with the MIME type the engine uses for it.
pub const EXTENSIONS: &[(&str, &str)] = &[
    ("py", "text/x-python"),
    ("pyi", "text/x-python"),
    ("js", "text/javascript"),
    ("mjs", "text/javascript"),
    ("cjs", "text/javascript"),
    ("jsx", "text/javascript"),
    ("ts", "text/x-typescript"),
    ("tsx", "text/x-typescript"),
    ("mts", "text/x-typescript"),
    ("cts", "text/x-typescript"),
    ("rs", "text/x-rust"),
    ("go", "text/x-go"),
    ("java", "text/x-java"),
    ("ipynb", "application/x-ipynb+json"),
    ("ics", "text/calendar"),
    ("ical", "text/calendar"),
    ("vcf", "text/vcard"),
    ("vcard", "text/vcard"),
    ("geojson", "application/geo+json"),
    ("gpx", "application/gpx+xml"),
];

impl Kind {
    pub fn mime(self) -> &'static str {
        match self {
            Kind::Code(Lang::Python) => "text/x-python",
            Kind::Code(Lang::JavaScript) => "text/javascript",
            Kind::Code(Lang::TypeScript) => "text/x-typescript",
            Kind::Code(Lang::Rust) => "text/x-rust",
            Kind::Code(Lang::Go) => "text/x-go",
            Kind::Code(Lang::Java) => "text/x-java",
            Kind::Ipynb => "application/x-ipynb+json",
            Kind::Ics => "text/calendar",
            Kind::Vcard => "text/vcard",
            Kind::GeoJson => "application/geo+json",
            Kind::Gpx => "application/gpx+xml",
            Kind::Slack => "application/x-slack-export+json",
            Kind::Discord => "application/x-discord-export+json",
            Kind::KakaoTalk => "text/x-kakaotalk",
            Kind::WhatsApp => "text/x-whatsapp",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Kind::Code(l) => l.name(),
            Kind::Ipynb => "ipynb",
            Kind::Ics => "ics",
            Kind::Vcard => "vcard",
            Kind::GeoJson => "geojson",
            Kind::Gpx => "gpx",
            Kind::Slack => "slack",
            Kind::Discord => "discord",
            Kind::KakaoTalk => "kakaotalk",
            Kind::WhatsApp => "whatsapp",
        }
    }

    pub fn from_mime(mime: &str) -> Option<Kind> {
        let base = mime
            .split(';')
            .next()
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase();
        Some(match base.as_str() {
            "text/x-python" | "text/x-script.python" | "application/x-python" => {
                Kind::Code(Lang::Python)
            }
            "text/javascript" | "application/javascript" | "application/x-javascript" => {
                Kind::Code(Lang::JavaScript)
            }
            "text/x-typescript" | "application/typescript" | "application/x-typescript" => {
                Kind::Code(Lang::TypeScript)
            }
            "text/x-rust" | "text/rust" => Kind::Code(Lang::Rust),
            "text/x-go" => Kind::Code(Lang::Go),
            "text/x-java" | "text/x-java-source" => Kind::Code(Lang::Java),
            "application/x-ipynb+json" => Kind::Ipynb,
            "text/calendar" => Kind::Ics,
            "text/vcard" | "text/x-vcard" | "text/directory" => Kind::Vcard,
            "application/geo+json" | "application/vnd.geo+json" => Kind::GeoJson,
            "application/gpx+xml" => Kind::Gpx,
            "application/x-slack-export+json" => Kind::Slack,
            "application/x-discord-export+json" => Kind::Discord,
            "text/x-kakaotalk" => Kind::KakaoTalk,
            "text/x-whatsapp" => Kind::WhatsApp,
            _ => return None,
        })
    }

    pub fn from_extension(ext: &str) -> Option<Kind> {
        let ext = ext.trim_start_matches('.');
        EXTENSIONS
            .iter()
            .find(|(e, _)| e.eq_ignore_ascii_case(ext))
            .and_then(|(_, m)| Kind::from_mime(m))
    }
}

/// The kind of a decoded text input, from its claimed MIME type and its content. Code is
/// known only by its MIME type; the others are sniffed (a Slack export claimed as plain
/// JSON is still a Slack export). `None` keeps the input on the normal text path.
pub fn sniff_text(text: &str, claimed: Option<&str>) -> Option<Kind> {
    let claimed_base = claimed.map(|c| {
        c.split(';')
            .next()
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase()
    });
    if let Some(k) = claimed_base.as_deref().and_then(Kind::from_mime) {
        return Some(k);
    }
    let c = claimed_base.as_deref().unwrap_or("");
    // Tables and markup keep their own readers.
    if c.contains("csv")
        || c.contains("tab-separated")
        || c.contains("yaml")
        || c.contains("html")
        || c.contains("markdown")
        || c.contains("ndjson")
    {
        return None;
    }
    let head = text.trim_start_matches('\u{feff}').trim_start();
    let plain = c.is_empty() || c == "text/plain";
    let kind = if head.starts_with('{') || head.starts_with('[') {
        crate::chat::sniff_json(head)
            .or_else(|| crate::geo::sniff_geojson(head).then_some(Kind::GeoJson))
            .or_else(|| crate::notebook::sniff(head).then_some(Kind::Ipynb))
            // An iOS WhatsApp export starts with `[date, time]`.
            .or_else(|| plain.then(|| crate::chat::sniff_text(head)).flatten())
    } else if starts_with_ci(head, "BEGIN:VCALENDAR") {
        Some(Kind::Ics)
    } else if starts_with_ci(head, "BEGIN:VCARD") {
        Some(Kind::Vcard)
    } else if head.starts_with('<') {
        crate::geo::sniff_gpx(head).then_some(Kind::Gpx)
    } else if plain {
        crate::chat::sniff_text(head)
    } else {
        None
    };
    if let Some(k) = kind {
        debug!(kind = k.name(), claimed = c, "structured input sniffed");
    }
    kind
}

fn starts_with_ci(s: &str, prefix: &str) -> bool {
    s.get(..prefix.len())
        .is_some_and(|h| h.eq_ignore_ascii_case(prefix))
}

/// A structured input read: its facts, plus prose for a model (notebook Markdown cells).
#[derive(Debug, Clone, Default)]
pub struct Extracted {
    pub graph: Graph,
    pub prose: Vec<Segment>,
    pub title: Option<String>,
}

/// Reads a structured input. `file` names it in every locator (the archive path or the
/// uploaded file name) and names its module, when known.
pub fn extract(text: &str, kind: Kind, file: Option<&str>) -> crate::Result<Extracted> {
    let started = std::time::Instant::now();
    let text = text.trim_start_matches('\u{feff}');
    let mut out = match kind {
        Kind::Code(lang) => {
            let mut g = Graph::default();
            crate::code::parse_into(&mut g, text, lang, file, &|l| Locator {
                line: Some(l),
                ..Locator::default()
            });
            Extracted {
                graph: g,
                ..Extracted::default()
            }
        }
        Kind::Ipynb => crate::notebook::convert(text, file)?,
        Kind::Ics => crate::pim::ics(text)?,
        Kind::Vcard => crate::pim::vcard(text)?,
        Kind::GeoJson => crate::geo::geojson(text, file)?,
        Kind::Gpx => crate::geo::gpx(text, file)?,
        Kind::Slack => crate::chat::slack(text, file)?,
        Kind::Discord => crate::chat::discord(text, file)?,
        Kind::KakaoTalk => crate::chat::kakaotalk(text, file)?,
        Kind::WhatsApp => crate::chat::whatsapp(text, file)?,
    };
    if let Some(f) = file.filter(|f| !f.is_empty()) {
        out.graph.set_file(f);
        for s in &mut out.prose {
            if s.locator.file.is_none() {
                s.locator.file = Some(f.to_string());
            }
        }
    }
    if out.graph.is_empty() && out.prose.is_empty() {
        return Err(crate::Error::Empty(kind.name()));
    }
    info!(
        kind = kind.name(),
        nodes = out.graph.nodes.len(),
        edges = out.graph.edges.len(),
        prose = out.prose.len(),
        warnings = out.graph.warnings.len(),
        elapsed_ms = started.elapsed().as_millis() as u64,
        "structured input read"
    );
    Ok(out)
}
