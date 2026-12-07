//! Reading-order layout for one PDF page.
//!
//! `pdf-extract` writes text in content-stream order and decides spaces from its own width
//! guess, which breaks on pages whose producer paints lines across columns, on fonts
//! whose space glyph decodes to a control character (Chrome's Type3 fonts) or whose
//! widths it misreads, and on tables, whose cells come out as one run of words. Here we keep its glyph decoding but take each
//! glyph's position, then rebuild the page:
//!
//! 1. glyphs → words, splitting on space glyphs and on gaps wider than a fraction of the
//!    font size;
//! 2. words → fragments: runs of words on one baseline closer than about one em;
//! 3. columns first: margin line numbers (review copies) are dropped, and gutters that
//!    long prose lines never cross split the page into bands, so a table inside one
//!    column of a two-column paper never takes in the other column's lines;
//! 4. inside each band, rows of short fragments that line up → a table, rendered
//!    `cell | cell | cell`, unless a figure caption follows them (labels of a diagram);
//! 5. everything else is cut recursively (XY-cut): a vertical gutter that runs the full
//!    height of a region splits it into columns read left to right, otherwise the widest
//!    horizontal gap splits it top to bottom.

use pdf_extract::{MediaBox, OutputDev, OutputError, Transform};
use tracing::{debug, trace};

/// A gap wider than this many font sizes between two glyphs starts a new word.
const WORD_GAP: f64 = 0.16;
/// A gap wider than this many font sizes between two words starts a new fragment.
const FRAGMENT_GAP: f64 = 1.0;
/// A vertical gutter must be at least this many median font sizes wide.
const GUTTER: f64 = 0.9;
/// Tables have short cells: at most this many words per cell on average.
const TABLE_WORDS_PER_CELL: f64 = 3.0;
/// Inside a table, a gap wider than this many font sizes separates two cells.
const TABLE_CELL_GAP: f64 = 0.5;
/// A table has a header and at least two body rows.
const MIN_TABLE_ROWS: usize = 3;
/// A line of running text is at least this many font sizes wide.
const PROSE_WIDTH: f64 = 8.0;
/// A column runs on while its lines are no more than this many font sizes apart.
const COLUMN_BREAK: f64 = 4.0;
/// A stack of margin numbers needs this many lines to count as line numbering.
const MIN_LINE_NUMBERS: usize = 5;
/// Fewer vertical glyphs than this on a horizontal page are a stamp, read as rotated text.
const MIN_VERTICAL_GLYPHS: usize = 4;

#[derive(Debug, Clone)]
struct Glyph {
    x: f64,
    y: f64,
    w: f64,
    size: f64,
    text: String,
}

/// Collects positioned glyphs for one page through `pdf-extract`'s output device.
#[derive(Default)]
pub(crate) struct Collector {
    flip_y: f64,
    glyphs: Vec<Glyph>,
    right: f64,
    /// Vertical writing (`pdf_vertical` turns each glyph a quarter clockwise), on the
    /// page turned back: x runs down a column, y runs from the rightmost column leftwards.
    vertical: Vec<Glyph>,
    /// Text not running left to right (margin stamps, rotated labels), in stream order.
    rotated: String,
}

impl OutputDev for Collector {
    fn begin_page(
        &mut self,
        _n: u32,
        media_box: &MediaBox,
        _art: Option<(f64, f64, f64, f64)>,
    ) -> Result<(), OutputError> {
        self.flip_y = media_box.ury;
        self.right = media_box.urx;
        Ok(())
    }
    fn end_page(&mut self) -> Result<(), OutputError> {
        Ok(())
    }
    fn output_character(
        &mut self,
        trm: &Transform,
        width: f64,
        _spacing: f64,
        font_size: f64,
        ch: &str,
    ) -> Result<(), OutputError> {
        let scale = (trm.m11 * trm.m22 - trm.m12 * trm.m21).abs().sqrt();
        let size = (font_size * scale).abs();
        if !size.is_finite() || size <= 0.0 || ch.is_empty() {
            return Ok(());
        }
        // Some producers leave widths out of the font (Chrome subsets, Quartz `W` ranges
        // that `pdf-extract` skips); half an em is closer than zero for those glyphs.
        let w = if width > 0.0 {
            width * size
        } else {
            0.5 * size
        };
        let turned = trm.m11.abs() < 0.1 * scale
            && trm.m22.abs() < 0.1 * scale
            && trm.m12 < 0.0
            && trm.m21 > 0.0;
        if turned {
            // The origin is the top centre of the glyph; a column advances one em down.
            self.vertical.push(Glyph {
                x: self.flip_y - trm.m32,
                y: self.right - trm.m31 + 0.5 * size,
                w: size,
                size,
                text: normalize(ch),
            });
            return Ok(());
        }
        let upright = trm.m11 > 0.0
            && trm.m22 > 0.0
            && trm.m12.abs() < 0.1 * trm.m11
            && trm.m21.abs() < 0.1 * trm.m22;
        if !upright {
            let t = normalize(ch);
            if t.trim().is_empty() {
                if !self.rotated.ends_with(' ') {
                    self.rotated.push(' ');
                }
            } else {
                self.rotated.push_str(&t);
            }
            return Ok(());
        }
        self.glyphs.push(Glyph {
            x: trm.m31,
            y: self.flip_y - trm.m32,
            w,
            size,
            text: normalize(ch),
        });
        Ok(())
    }
    fn begin_word(&mut self) -> Result<(), OutputError> {
        Ok(())
    }
    fn end_word(&mut self) -> Result<(), OutputError> {
        Ok(())
    }
    fn end_line(&mut self) -> Result<(), OutputError> {
        Ok(())
    }
}

/// Unfolds typographic ligatures (ﬁ → fi) so words match what a reader typed.
fn normalize(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '\u{FB00}' => out.push_str("ff"),
            '\u{FB01}' => out.push_str("fi"),
            '\u{FB02}' => out.push_str("fl"),
            '\u{FB03}' => out.push_str("ffi"),
            '\u{FB04}' => out.push_str("ffl"),
            '\u{FB05}' | '\u{FB06}' => out.push_str("st"),
            // Chrome maps the space glyph of CID fonts to U+0001 in its ToUnicode.
            c if c == '\u{00A0}' || c.is_control() => out.push(' '),
            c => out.push(c),
        }
    }
    out
}

#[derive(Debug, Clone)]
struct Word {
    x0: f64,
    x1: f64,
    y: f64,
    size: f64,
    text: String,
}

#[derive(Debug, Clone)]
struct Frag {
    x0: f64,
    x1: f64,
    /// Top and bottom of the text box (y grows downwards).
    top: f64,
    bottom: f64,
    y: f64,
    size: f64,
    words: usize,
    text: String,
    /// Word boxes (x0, x1, text), kept so table cells can be split on narrower gaps.
    spans: Vec<(f64, f64, String)>,
}

/// A block placed on the page: plain text lines or a table, with its bounding box.
#[derive(Debug, Clone)]
struct Block {
    x0: f64,
    x1: f64,
    top: f64,
    bottom: f64,
    size: f64,
    lines: Vec<(f64, String)>,
    table: bool,
}

impl Collector {
    pub(crate) fn has_text(&self) -> bool {
        self.glyphs
            .iter()
            .chain(&self.vertical)
            .any(|g| !g.text.trim().is_empty())
            || !self.rotated.trim().is_empty()
    }

    /// Lays the page out in reading order. Paragraphs are separated by a blank line and
    /// table rows are written as `cell | cell`.
    ///
    /// Vertical writing is read column by column from the right, even when the page holds
    /// more horizontal text; horizontal text goes before it when it stands above the
    /// columns (a title), after it otherwise. A few vertical glyphs (a stamp) join the
    /// rotated text.
    pub(crate) fn text(self) -> String {
        if tracing::enabled!(tracing::Level::TRACE) {
            for g in self.glyphs.iter().chain(&self.vertical) {
                trace!(x = g.x, y = g.y, w = g.w, size = g.size, text = %g.text, "glyph");
            }
        }
        let mut rotated = self.rotated;
        let inked = self
            .vertical
            .iter()
            .filter(|g| !g.text.trim().is_empty())
            .count();
        let parts = if inked >= MIN_VERTICAL_GLYPHS || self.vertical.len() > self.glyphs.len() {
            let mut vertical = self.vertical;
            widen_to_pitch(&mut vertical);
            let top = vertical.iter().map(|g| g.x).fold(f64::INFINITY, f64::min);
            let (above, below): (Vec<Glyph>, Vec<Glyph>) =
                self.glyphs.into_iter().partition(|g| g.y < top);
            debug!(
                vertical = vertical.len(),
                above = above.len(),
                below = below.len(),
                "pdf page in vertical writing"
            );
            vec![lay_out(above), lay_out(vertical), lay_out(below)]
        } else {
            for g in &self.vertical {
                rotated.push_str(if g.text.trim().is_empty() {
                    " "
                } else {
                    &g.text
                });
            }
            vec![lay_out(self.glyphs)]
        };
        let rotated = rotated.split_whitespace().collect::<Vec<_>>().join(" ");
        parts
            .into_iter()
            .chain([rotated])
            .filter(|p| !p.is_empty())
            .collect::<Vec<_>>()
            .join("\n\n")
    }
}

/// Vertical glyphs are one em tall, but a font's `DW2` may advance them further (1.25 em
/// is common); without the extra room every glyph would stand apart as its own word.
/// The usual pitch between neighbours in a column becomes each glyph's box.
fn widen_to_pitch(glyphs: &mut [Glyph]) {
    let pitches: Vec<f64> = glyphs
        .windows(2)
        .filter_map(|p| {
            let (a, b) = (&p[0], &p[1]);
            let d = (b.x - a.x) / a.size;
            ((a.y - b.y).abs() < 0.35 * a.size && (0.5..3.0).contains(&d)).then_some(d)
        })
        .collect();
    let pitch = median(pitches);
    if pitch > 1.0 {
        debug!(pitch, "vertical glyphs advance more than an em");
        for g in glyphs {
            g.w = g.size * pitch;
        }
    }
}

/// Lays glyphs out in reading order: columns, tables, then XY-cut.
fn lay_out(glyphs: Vec<Glyph>) -> String {
    let n = glyphs.len();
    let words = words(glyphs);
    if words.is_empty() {
        return String::new();
    }
    let frags = drop_line_numbers(fragments(words));
    let blocks = column_blocks(frags);
    debug!(
        glyphs = n,
        blocks = blocks.len(),
        tables = blocks.iter().filter(|b| b.table).count(),
        "pdf page laid out"
    );
    let mut out = String::new();
    let mut order = Vec::new();
    cut(blocks, &mut order);
    let mut prev: Option<&Block> = None;
    for b in &order {
        if let Some(p) = prev {
            // A block that starts higher than the last one began a new column.
            let para =
                p.table || b.table || b.top < p.top || b.top - p.bottom > 0.6 * p.size.max(b.size);
            out.push_str(if para { "\n\n" } else { "\n" });
        }
        let mut last_y: Option<f64> = None;
        let mut last_size = b.size;
        for (i, (y, line)) in b.lines.iter().enumerate() {
            if i > 0 {
                // A taller gap than the usual leading inside a block marks a paragraph.
                let gap = last_y.map(|ly| y - ly).unwrap_or(0.0);
                out.push_str(if !b.table && gap > 1.75 * last_size {
                    "\n\n"
                } else {
                    "\n"
                });
            }
            out.push_str(line);
            last_y = Some(*y);
            last_size = b.size;
        }
        prev = Some(b);
    }
    out
}

fn median(mut v: Vec<f64>) -> f64 {
    if v.is_empty() {
        return 0.0;
    }
    v.sort_by(|a, b| a.total_cmp(b));
    v[v.len() / 2]
}

/// Glyphs to words, in stream order. Overprinted duplicates (fake bold) are dropped.
fn words(glyphs: Vec<Glyph>) -> Vec<Word> {
    let mut out: Vec<Word> = Vec::new();
    let mut cur: Option<Word> = None;
    let mut last: Option<Glyph> = None;
    for g in glyphs {
        let blank = g.text.trim().is_empty();
        if let Some(l) = &last {
            if !blank
                && l.text == g.text
                && (l.x - g.x).abs() < 0.05 * g.size
                && (l.y - g.y).abs() < 0.05 * g.size
            {
                continue;
            }
        }
        let joins = match (&cur, &last) {
            (Some(w), Some(l)) if !blank => {
                let same_line = (g.y - w.y).abs() < 0.35 * g.size.max(w.size);
                let gap = g.x - (l.x + l.w);
                same_line && gap < WORD_GAP * g.size.max(l.size) && gap > -g.size
            }
            _ => false,
        };
        if blank {
            if let Some(w) = cur.take() {
                out.push(w);
            }
        } else if joins {
            let w = cur.as_mut().expect("joins implies a word");
            w.text.push_str(&g.text);
            w.x1 = w.x1.max(g.x + g.w);
            w.size = w.size.max(g.size);
        } else {
            if let Some(w) = cur.take() {
                out.push(w);
            }
            cur = Some(Word {
                x0: g.x,
                x1: g.x + g.w,
                y: g.y,
                size: g.size,
                text: g.text.clone(),
            });
        }
        last = Some(g);
    }
    if let Some(w) = cur {
        out.push(w);
    }
    out
}

/// Words to fragments: same baseline, sorted by x, gaps under about one em.
fn fragments(mut words: Vec<Word>) -> Vec<Frag> {
    words.sort_by(|a, b| a.y.total_cmp(&b.y).then(a.x0.total_cmp(&b.x0)));
    // Group words into baselines first.
    let mut lines: Vec<Vec<Word>> = Vec::new();
    for w in words {
        match lines.last_mut() {
            Some(line) if (w.y - line[0].y).abs() < 0.35 * w.size.max(line[0].size) => line.push(w),
            _ => lines.push(vec![w]),
        }
    }
    let mut out = Vec::new();
    for mut line in lines {
        line.sort_by(|a, b| a.x0.total_cmp(&b.x0));
        let mut frag: Option<Frag> = None;
        for w in line {
            if let Some(f) = frag.as_mut() {
                if w.x0 - f.x1 < FRAGMENT_GAP * w.size.max(f.size) {
                    f.text.push(' ');
                    f.text.push_str(&w.text);
                    f.x1 = f.x1.max(w.x1);
                    f.size = f.size.max(w.size);
                    f.top = f.top.min(w.y - w.size * 0.8);
                    f.bottom = f.bottom.max(w.y + w.size * 0.2);
                    f.words += 1;
                    f.spans.push((w.x0, w.x1, w.text.clone()));
                    continue;
                }
                out.push(frag.take().expect("checked above"));
            }
            frag = Some(Frag {
                x0: w.x0,
                x1: w.x1,
                top: w.y - w.size * 0.8,
                bottom: w.y + w.size * 0.2,
                y: w.y,
                size: w.size,
                words: 1,
                spans: vec![(w.x0, w.x1, w.text.clone())],
                text: w.text,
            });
        }
        out.extend(frag);
    }
    out
}

/// Fragments grouped by baseline, top to bottom, each row sorted left to right.
fn rows(frags: Vec<Frag>) -> Vec<Vec<Frag>> {
    let mut rows: Vec<Vec<Frag>> = Vec::new();
    for f in frags {
        match rows.last_mut() {
            Some(r) if (f.y - r[0].y).abs() < 0.35 * f.size.max(r[0].size) => r.push(f),
            _ => rows.push(vec![f]),
        }
    }
    for r in &mut rows {
        r.sort_by(|a, b| a.x0.total_cmp(&b.x0));
    }
    rows
}

/// A line of running text: wide, with enough characters (CJK lines have few spaces).
fn is_prose_line(f: &Frag) -> bool {
    f.x1 - f.x0 >= PROSE_WIDTH * f.size
        && f.text.chars().filter(|c| !c.is_whitespace()).count() >= 12
}

/// Removes the line numbering of review copies (ACL, NeurIPS): stacks of bare numbers in
/// the margins, outside every line of running text, counting up the page.
fn drop_line_numbers(frags: Vec<Frag>) -> Vec<Frag> {
    let prose: Vec<&Frag> = frags.iter().filter(|f| is_prose_line(f)).collect();
    if prose.is_empty() {
        return frags;
    }
    let lo = prose.iter().map(|f| f.x0).fold(f64::INFINITY, f64::min);
    let hi = prose.iter().map(|f| f.x1).fold(f64::NEG_INFINITY, f64::max);
    let number =
        |f: &Frag| (1..=4).contains(&f.text.len()) && f.text.bytes().all(|b| b.is_ascii_digit());
    let margin = |f: &Frag| number(f) && (f.x1 <= lo || f.x0 >= hi);
    // Stacks: margin numbers sharing a left or a right edge.
    let mut stacks: Vec<Vec<usize>> = Vec::new();
    for (i, f) in frags.iter().enumerate().filter(|(_, f)| margin(f)) {
        let near = |j: &usize| {
            let g = &frags[*j];
            (g.x0 - f.x0).abs() < 0.5 * f.size || (g.x1 - f.x1).abs() < 0.5 * f.size
        };
        match stacks.iter_mut().find(|s| near(&s[0])) {
            Some(s) => s.push(i),
            None => stacks.push(vec![i]),
        }
    }
    let mut drop = vec![false; frags.len()];
    for mut s in stacks {
        if s.len() < MIN_LINE_NUMBERS {
            continue;
        }
        s.sort_by(|a, b| frags[*a].y.total_cmp(&frags[*b].y));
        let value = |i: usize| frags[i].text.parse::<u32>().unwrap_or(0);
        let up = s.windows(2).filter(|w| value(w[1]) > value(w[0])).count();
        if up * 5 >= (s.len() - 1) * 4 {
            for i in s {
                drop[i] = true;
            }
        }
    }
    let dropped = drop.iter().filter(|d| **d).count();
    if dropped > 0 {
        debug!(dropped, "dropped margin line numbers");
    }
    frags
        .into_iter()
        .zip(drop)
        .filter(|(_, d)| !d)
        .map(|(f, _)| f)
        .collect()
}

/// A column gutter: an x that running text does not cross, and the stretches of the page
/// (top, bottom) where text runs on both sides of it.
#[derive(Debug)]
struct Gutter {
    x: f64,
    spans: Vec<(f64, f64)>,
}

impl Gutter {
    fn active(&self, f: &Frag) -> bool {
        let y = (f.top + f.bottom) / 2.0;
        (f.x1 <= self.x || f.x0 >= self.x) && self.spans.iter().any(|(a, b)| *a <= y && y <= *b)
    }
}

/// Finds column gutters from where lines of running text start and end: an interval
/// inside the text area that only a few lines (title, authors, a wide footnote) cross,
/// with running text on both sides.
fn gutters(frags: &[Frag]) -> Vec<Gutter> {
    let prose: Vec<&Frag> = frags.iter().filter(|f| is_prose_line(f)).collect();
    if prose.len() < 4 {
        return Vec::new();
    }
    let size = median(prose.iter().map(|f| f.size).collect());
    let lo = prose.iter().map(|f| f.x0).fold(f64::INFINITY, f64::min);
    let hi = prose.iter().map(|f| f.x1).fold(f64::NEG_INFINITY, f64::max);
    let mut edges: Vec<(f64, i32)> = prose.iter().flat_map(|f| [(f.x0, 1), (f.x1, -1)]).collect();
    edges.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    let crossing = (prose.len() / 8).max(3) as i32;
    let mut out = Vec::new();
    let (mut depth, mut open): (i32, Option<f64>) = (0, None);
    for (x, d) in edges {
        depth += d;
        if depth <= crossing && open.is_none() && x > lo && x < hi {
            open = Some(x);
        } else if depth > crossing {
            if let Some(a) = open.take() {
                let g = (a + x) / 2.0;
                let left = prose.iter().filter(|f| f.x1 <= g).count();
                let right = prose.iter().filter(|f| f.x0 >= g).count();
                if x - a >= GUTTER * size && left >= 3 && right >= 3 {
                    out.push(Gutter {
                        x: g,
                        spans: Vec::new(),
                    });
                }
            }
        }
    }
    // A gutter splits only the stretches where running text sits beside it: a table or
    // figure across the full width above or below the columns stays whole.
    for g in &mut out {
        let mut ys: Vec<(f64, f64)> = prose
            .iter()
            .filter(|f| f.x1 <= g.x || f.x0 >= g.x)
            .map(|f| (f.top, f.bottom))
            .collect();
        ys.sort_by(|a, b| a.0.total_cmp(&b.0));
        for (top, bottom) in ys {
            match g.spans.last_mut() {
                Some(s) if top - s.1 <= COLUMN_BREAK * size => s.1 = s.1.max(bottom),
                _ => g.spans.push((top, bottom)),
            }
        }
    }
    out
}

/// Splits the page into column bands at its gutters, then finds rows and tables inside
/// each band on its own.
fn column_blocks(frags: Vec<Frag>) -> Vec<Block> {
    let gutters = gutters(&frags);
    if gutters.is_empty() {
        return blocks(rows(frags));
    }
    debug!(gutters = ?gutters.iter().map(|g| g.x).collect::<Vec<_>>(), "pdf page has columns");
    // A band is the side of every gutter that is active where the fragment sits.
    let mut bands: Vec<(Vec<u8>, Vec<Frag>)> = Vec::new();
    for f in frags {
        let key: Vec<u8> = gutters
            .iter()
            .map(|g| {
                if !g.active(&f) {
                    2
                } else {
                    u8::from(f.x0 >= g.x)
                }
            })
            .collect();
        match bands.iter_mut().find(|(k, _)| *k == key) {
            Some((_, b)) => b.push(f),
            None => bands.push((key, vec![f])),
        }
    }
    bands
        .into_iter()
        .flat_map(|(_, b)| blocks(rows(b)))
        .collect()
}

/// A figure caption ("Figure 2:", "Fig. 3", "그림 1", "図 1", "图 1").
fn is_figure_caption(r: &[Frag]) -> bool {
    let t = r[0].text.trim_start().to_lowercase();
    ["figure", "fig.", "fig", "그림", "図", "图"]
        .iter()
        .filter_map(|p| t.strip_prefix(p))
        .any(|rest| rest.trim_start().starts_with(|c: char| c.is_ascii_digit()))
}

/// Rows after a run of aligned short rows: if the first caption or line of running text
/// below is a figure caption, the run is the labels of that figure, not a table.
fn labels_a_figure(rows: &[Vec<Frag>]) -> bool {
    for r in rows {
        if is_figure_caption(r) {
            return true;
        }
        if r.iter().any(is_prose_line) {
            return false;
        }
    }
    false
}

fn is_table_row(r: &[Frag]) -> bool {
    // Cells hold words, not stray punctuation left between superscripts.
    // A label and its value ("Due | Seven days after the brief") also count, unless the
    // label is a bare number (line numbers in a review copy).
    let short = (r.iter().map(|f| f.words).sum::<usize>() as f64) / (r.len() as f64)
        <= TABLE_WORDS_PER_CELL;
    let labelled =
        r.len() == 2 && r[0].words <= 2 && !r[0].text.chars().all(|c| c.is_ascii_digit());
    // A lone dash is an empty-cell placeholder, not stray punctuation.
    let cell = |f: &Frag| f.text.chars().any(char::is_alphanumeric) || is_placeholder(&f.text);
    r.len() >= 2
        && (short || labelled)
        && r.iter().all(cell)
        && r.iter().any(|f| f.text.chars().any(char::is_alphanumeric))
}

fn is_placeholder(t: &str) -> bool {
    let t = t.trim();
    !t.is_empty()
        && t.chars().count() <= 2
        && t.chars()
            .all(|c| matches!(c, '-' | '\u{2010}'..='\u{2015}' | '\u{2212}'))
}

/// Rows of short fragments that are really narrow columns of running prose: most body
/// cells are several words that continue a sentence (start in lower case).
fn is_prose(rows: &[Vec<Frag>]) -> bool {
    let body: Vec<&Frag> = rows.iter().skip(1).flatten().collect();
    let continues = body
        .iter()
        .filter(|f| f.words >= 2 && f.text.chars().next().is_some_and(char::is_lowercase))
        .count();
    !body.is_empty() && 2 * continues >= body.len()
}

fn row_size(r: &[Frag]) -> f64 {
    r.iter().map(|f| f.size).fold(0.0, f64::max)
}

/// Turns runs of table rows into table blocks; every other fragment becomes its own block.
fn blocks(rows: Vec<Vec<Frag>>) -> Vec<Block> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < rows.len() {
        let mut j = i;
        while j < rows.len() && is_table_row(&rows[j]) {
            // Rows of one table sit close together: no more than about two lines apart.
            // Rows of one table share a type size (superscript lines do not) and sit no
            // more than about three lines apart.
            if j > i {
                let (a, b) = (&rows[j - 1][0], &rows[j][0]);
                let (sa, sb) = (row_size(&rows[i]), row_size(&rows[j]));
                if b.y - a.y > 3.2 * a.size.max(b.size) || (sa - sb).abs() > 0.2 * sa.max(sb) {
                    break;
                }
            }
            j += 1;
        }
        if j - i >= MIN_TABLE_ROWS && is_prose(&rows[i..j]) {
            debug!(
                rows = j - i,
                "aligned rows read as prose columns, not a table"
            );
        } else if j - i >= MIN_TABLE_ROWS && labels_a_figure(&rows[j..]) {
            debug!(
                rows = j - i,
                "aligned rows above a figure caption read as figure labels"
            );
        } else if j - i >= MIN_TABLE_ROWS {
            if let Some(t) = table(&rows[i..j]) {
                out.push(t);
                i = j;
                continue;
            }
        }
        for f in rows[i].iter().cloned() {
            out.push(Block {
                x0: f.x0,
                x1: f.x1,
                top: f.top,
                bottom: f.bottom,
                size: f.size,
                lines: vec![(f.y, f.text)],
                table: false,
            });
        }
        i += 1;
    }
    out
}

/// Assigns the cells of a run of rows to column slots made from their overlapping x-ranges.
fn table(rows: &[Vec<Frag>]) -> Option<Block> {
    // Inside a table, numeric columns often sit closer than the fragment gap: split cells
    // again on any gap wider than half an em.
    let rows: Vec<Vec<Frag>> = rows
        .iter()
        .map(|r| r.iter().flat_map(split_cell).collect())
        .collect();
    let rows = &rows[..];
    // Column edges come from the rows split into the most cells, so a wide header cell
    // ("Skin Cancer Avg. Score") cannot merge the columns under it.
    let most = rows.iter().map(Vec::len).max().unwrap_or(0);
    let mut spans: Vec<(f64, f64)> = rows
        .iter()
        .filter(|r| r.len() == most)
        .flatten()
        .map(|f| (f.x0, f.x1))
        .collect();
    spans.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut slots: Vec<(f64, f64)> = Vec::new();
    for (a, b) in spans {
        match slots.last_mut() {
            Some(s) if a <= s.1 => s.1 = s.1.max(b),
            _ => slots.push((a, b)),
        }
    }
    if slots.len() < 2 {
        return None;
    }
    let all = || rows.iter().flatten();
    let mut lines = Vec::new();
    for r in rows {
        let mut cells = vec![String::new(); slots.len()];
        let mut put = |x0: f64, x1: f64, t: &str| {
            let k = nearest_slot(&slots, x0, x1);
            if !cells[k].is_empty() {
                cells[k].push(' ');
            }
            cells[k].push_str(t);
        };
        for f in r {
            let covered = slots.iter().filter(|s| s.0 < f.x1 && f.x0 < s.1).count();
            if covered > 1 {
                // A cell spanning several columns: place each word under its own column.
                for (x0, x1, t) in &f.spans {
                    put(*x0, *x1, t);
                }
            } else {
                put(f.x0, f.x1, &f.text);
            }
        }
        lines.push((r[0].y, cells.join(" | ").trim().to_string()));
    }
    Some(Block {
        x0: all().map(|f| f.x0).fold(f64::INFINITY, f64::min),
        x1: all().map(|f| f.x1).fold(f64::NEG_INFINITY, f64::max),
        top: all().map(|f| f.top).fold(f64::INFINITY, f64::min),
        bottom: all().map(|f| f.bottom).fold(f64::NEG_INFINITY, f64::max),
        size: median(all().map(|f| f.size).collect()),
        lines,
        table: true,
    })
}

/// The slot with the largest overlap with `[x0, x1]`, else the one nearest its centre.
fn nearest_slot(slots: &[(f64, f64)], x0: f64, x1: f64) -> usize {
    let c = (x0 + x1) / 2.0;
    let key = |s: &(f64, f64)| {
        let overlap = (x1.min(s.1) - x0.max(s.0)).max(0.0);
        let dist = if c < s.0 {
            s.0 - c
        } else if c > s.1 {
            c - s.1
        } else {
            0.0
        };
        (overlap, -dist)
    };
    (0..slots.len())
        .max_by(|&a, &b| {
            let (ka, kb) = (key(&slots[a]), key(&slots[b]));
            ka.0.total_cmp(&kb.0).then(ka.1.total_cmp(&kb.1))
        })
        .unwrap_or(0)
}

fn split_cell(f: &Frag) -> Vec<Frag> {
    let mut out: Vec<Frag> = Vec::new();
    for (i, (x0, x1, t)) in f.spans.iter().enumerate() {
        let gap = if i == 0 {
            f64::INFINITY
        } else {
            x0 - f.spans[i - 1].1
        };
        match out.last_mut() {
            Some(c) if gap <= TABLE_CELL_GAP * f.size => {
                c.text.push(' ');
                c.text.push_str(t);
                c.x1 = *x1;
                c.words += 1;
                c.spans.push((*x0, *x1, t.clone()));
            }
            _ => out.push(Frag {
                x0: *x0,
                x1: *x1,
                words: 1,
                text: t.clone(),
                spans: vec![(*x0, *x1, t.clone())],
                ..f.clone()
            }),
        }
    }
    out
}

/// The widest x interval no block covers, at least `GUTTER` font sizes wide. Sorts by x0.
fn gutter(blocks: &mut [Block], size: f64) -> Option<(f64, f64)> {
    blocks.sort_by(|a, b| a.x0.total_cmp(&b.x0));
    let mut best: Option<(f64, f64)> = None;
    let mut reach = blocks.first()?.x1;
    for b in &blocks[1..] {
        if b.x0 > reach
            && b.x0 - reach >= GUTTER * size
            && best.is_none_or(|(lo, hi)| b.x0 - reach > hi - lo)
        {
            best = Some((reach, b.x0));
        }
        reach = reach.max(b.x1);
    }
    best
}

/// The first horizontal band of blocks sorted by top: those overlapping in y.
fn band_after(blocks: &[Block]) -> Vec<Block> {
    let mut reach = f64::NEG_INFINITY;
    blocks
        .iter()
        .take_while(|b| {
            let keep = reach == f64::NEG_INFINITY || b.top <= reach;
            reach = reach.max(b.bottom);
            keep
        })
        .cloned()
        .collect()
}

/// Recursive XY-cut: full-height vertical gutters first (columns), else the widest
/// horizontal gap. A region with neither is read top to bottom, left to right.
fn cut(mut blocks: Vec<Block>, out: &mut Vec<Block>) {
    if blocks.len() <= 1 {
        out.extend(blocks);
        return;
    }
    let size = median(blocks.iter().map(|b| b.size).collect());
    // One line of text split by a wide gap (a section number and its heading, a label and
    // its value) stays one line.
    let y0 = blocks[0].lines[0].0;
    if blocks
        .iter()
        .all(|b| !b.table && b.lines.len() == 1 && (b.lines[0].0 - y0).abs() < 0.35 * size)
    {
        blocks.sort_by(|a, b| a.x0.total_cmp(&b.x0));
        let mut merged = blocks[0].clone();
        for b in &blocks[1..] {
            merged.lines[0].1.push(' ');
            merged.lines[0].1.push_str(&b.lines[0].1);
            merged.x1 = merged.x1.max(b.x1);
            merged.top = merged.top.min(b.top);
            merged.bottom = merged.bottom.max(b.bottom);
        }
        out.push(merged);
        return;
    }
    if let Some((lo, hi)) = gutter(&mut blocks, size) {
        let x = (lo + hi) / 2.0;
        let (left, right): (Vec<Block>, Vec<Block>) = blocks.into_iter().partition(|b| b.x1 <= x);
        cut(left, out);
        cut(right, out);
        return;
    }
    // Horizontal: widest uncovered y interval. Under a full-width title the gutter does
    // not run the full height, and a paragraph break aligned across the columns may be
    // the widest gap; never cut where the lines just above and below share a gutter, so
    // the title is cut off first and the columns are read whole.
    blocks.sort_by(|a, b| a.top.total_cmp(&b.top));
    let mut best: Option<(f64, f64)> = None;
    let mut fallback: Option<(f64, f64)> = None;
    let mut band: Vec<Block> = vec![blocks[0].clone()];
    let mut reach = blocks[0].bottom;
    for (k, b) in blocks.iter().enumerate().skip(1) {
        if b.top > reach {
            let h = b.top - reach;
            let y = (reach + b.top) / 2.0;
            let up = gutter(&mut band, size);
            let down = gutter(&mut band_after(&blocks[k..]), size);
            let splits_columns = matches!((up, down), (Some(u), Some(d)) if u.1.min(d.1) - u.0.max(d.0) >= GUTTER * size);
            if fallback.is_none_or(|(fh, _)| h > fh) {
                fallback = Some((h, y));
            }
            if !splits_columns && best.is_none_or(|(bh, _)| h > bh) {
                best = Some((h, y));
            }
            band.clear();
        }
        band.push(b.clone());
        reach = reach.max(b.bottom);
    }
    if best.is_none() {
        best = fallback;
    } else if best != fallback {
        debug!("horizontal cut moved off a gap between column lines");
    }
    if let Some((_, y)) = best {
        let (upper, lower): (Vec<Block>, Vec<Block>) =
            blocks.into_iter().partition(|b| b.bottom <= y);
        cut(upper, out);
        cut(lower, out);
        return;
    }
    // Overlapping blocks with no clean cut: merge them line by line in reading order.
    blocks.sort_by(|a, b| {
        a.lines[0]
            .0
            .total_cmp(&b.lines[0].0)
            .then(a.x0.total_cmp(&b.x0))
    });
    let mut merged = blocks[0].clone();
    for b in &blocks[1..] {
        match merged.lines.last_mut() {
            Some((y, line))
                if (b.lines[0].0 - *y).abs() < 0.35 * size && !b.table && !merged.table =>
            {
                line.push(' ');
                line.push_str(&b.lines[0].1);
                merged.lines.extend(b.lines[1..].iter().cloned());
            }
            _ => merged.lines.extend(b.lines.iter().cloned()),
        }
        merged.x0 = merged.x0.min(b.x0);
        merged.x1 = merged.x1.max(b.x1);
        merged.bottom = merged.bottom.max(b.bottom);
        merged.table |= b.table;
    }
    out.push(merged);
}
