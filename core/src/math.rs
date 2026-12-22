//! The formulas of a book (MathML in EPUB and HTML), through our own crate `peekel-math` (math/ARCHITECTURE.md): the markup of a
//! `math` element sent to its reader as events, laid out in the math font (`math_font`) as glyphs and rules the page draws
//! (`page::Page::formula`). A formula the layout cannot lay out yet (an element of a later step: `munder`, `mover`,
//! `menclose`; a character the font lacks; a limit), or any formula when there is no math font, is its linear text: tokens in
//! order, scripts raised and lowered, `a/b`, `√(…)`, a table row by row.
//!
//! A formula the reader refuses (one of its limits: elements, depth, text, table cells) is shown as its `alttext` when that is
//! a real description, else as its text, white space collapsed, at most as much as the reader takes of a formula; never as
//! nothing, never a crash.

use std::sync::Arc;

use peekel_math::limits::MAX_TEXT_CHARS;
use peekel_math::output::linear;
use peekel_math::read::tree::real_alttext;
use peekel_math::{Drawing, LayoutError, Look, Math, Piece, Position, ReadError, Reader};
use roxmltree::Node;

use crate::xml::attr;

/// MathML's namespace.
const MATHML: &str = "http://www.w3.org/1998/Math/MathML";

/// The size formulas are laid out at, in CSS pixels: what lengths in pixels or points and the pixel of `mfrac`'s padding are
/// measured against (the rest is in em, drawn at the size of the text round the formula). The book's own size of text.
pub const LAYOUT_SIZE: f32 = crate::book::SIZE;

/// The smallest a formula wider than its line is made to fit it, of its own size (the author's floor, 11 December 2026). One still wider is drawn at this size and cut at the
/// column's edge, and the app may open it whole (`reading::formula_picture`). `math/docs/wide.md`.
pub const MIN_FIT_SCALE: f32 = 2.0 / 3.0;

/// The most pixels of a formula drawn alone (`reading::formula_picture`), and of either of its sides: a larger zoom is made
/// smaller to fit (32 MB of RGBA; a page's picture is capped at 8 192 a side too). The widest formula of the test books, 99.6
/// em, is still 82 pixels an em at 8 192.
pub const MAX_PICTURE_PIXELS: u64 = 8 * 1024 * 1024;
pub const MAX_PICTURE_SIDE: u32 = 8192;

/// A formula laid out, with the font its glyphs are of.
#[derive(Debug, Clone)]
pub struct Laid {
    pub drawing: Drawing,
    pub font: Arc<crate::math_font::Font>,
    /// Its text for the words of a page (the search, the text read aloud): its plain linear text, white space taken out, so
    /// that it is one word with what touches it, as it is one piece of the line.
    pub text: String,
    /// The right edge of its ink, in em from its left edge, at most its width (its width when it draws nothing): a table's box
    /// may end in room no glyph or rule takes (a space after its last cell), which a formula made to fit its line need not keep
    /// (`book::fit_formulas`, math/docs/wide.md).
    pub ink_right: f32,
}

impl PartialEq for Laid {
    fn eq(&self, other: &Self) -> bool {
        self.drawing == other.drawing && Arc::ptr_eq(&self.font, &other.font) && self.text == other.text
    }
}

/// A formula as text to set.
#[derive(Debug, Clone, PartialEq)]
pub struct Formula {
    /// The pieces of its text; none when it is laid out (`laid`), which is drawn instead.
    pub pieces: Vec<Piece>,
    /// A block of its own (`display="block"`, or MathML 3's `mode="display"`), not in the line.
    pub block: bool,
    /// The formula laid out, to draw instead of `pieces`; `None` when it is not (see the module).
    pub laid: Option<Arc<Laid>>,
}

/// `math` laid out in the math font, or why not (`None` for the font: there is none).
pub fn lay_out(math: &Math) -> Result<Drawing, Option<LayoutError>> {
    let font = crate::math_font::font().ok_or(None)?;
    let face = font.face().ok_or(None)?;
    peekel_math::layout(math, &face, LAYOUT_SIZE).map_err(Some)
}

/// `math` laid out, with its font and its text, when it can be (see [`Laid`]).
fn laid(math: &Math) -> Option<Arc<Laid>> {
    let font = crate::math_font::font()?;
    let face = font.face()?;
    let drawing = peekel_math::layout(math, &face, LAYOUT_SIZE).ok()?;
    let text: String = linear::plain(math).chars().filter(|c| !c.is_whitespace()).collect();
    if text.is_empty() {
        return None;
    }
    let ink_right = ink_right(&drawing, &face, &|key| font.fallback(key));
    Some(Arc::new(Laid {
        drawing,
        font: Arc::clone(&font),
        text,
        ink_right,
    }))
}

/// The right edge of the ink of `drawing` (see [`Laid::ink_right`]), its glyphs' ink boxes read from `face`, or from the font
/// of text `fallback` gives for a glyph of another font.
fn ink_right(
    drawing: &Drawing,
    face: &impl peekel_math::font::MathFont,
    fallback: &dyn Fn(u16) -> Option<Arc<crate::math_font::Font>>,
) -> f32 {
    use peekel_math::font::MathFont;
    use peekel_math::output::drawing::Item;
    let upem = f32::from(face.units_per_em().max(1));
    let right = drawing
        .items
        .iter()
        .filter_map(|item| match item {
            Item::Glyph(g) if g.font != 0 => fallback(g.font)
                .and_then(|f| Some((f.face()?.bounds(g.id)?, f.units_per_em())))
                .map(|(b, upem)| g.x + b.x_max / upem * g.scale),
            Item::Glyph(g) => face.bounds(g.id).map(|b| g.x + b.x_max / upem * g.scale),
            other => other.right(),
        })
        .fold(f32::NEG_INFINITY, f32::max);
    if right.is_finite() {
        right.clamp(0.0, drawing.width)
    } else {
        drawing.width
    }
}

/// Reads the `math` element `node` into a tree. Its descendants are in MathML when they are in MathML's namespace or in the one
/// `node` is in (a book that forgot `xmlns` has its formulas in XHTML's). The walk is roxmltree's own, without recursion, and
/// stops at the first limit the reader meets.
pub fn read(node: Node<'_, '_>) -> Result<Math, ReadError> {
    let home = node.tag_name().namespace();
    let mut reader = Reader::new();
    for edge in walk(node) {
        match edge {
            Edge::Open(n) if n.is_element() => {
                let namespace = n.tag_name().namespace();
                let mathml = namespace == Some(MATHML) || namespace == home;
                reader.start(
                    n.tag_name().name(),
                    mathml,
                    n.attributes().map(|a| (a.name(), a.value())),
                )?;
            }
            Edge::Open(n) if n.is_text() => reader.text(n.text().unwrap_or(""))?,
            Edge::Close(n) if n.is_element() => reader.end()?,
            _ => {}
        }
    }
    reader.finish()
}

/// The formula of the `math` element `node` as text to set (see the module).
pub fn formula(node: Node<'_, '_>) -> Formula {
    let block = attr(node, "display").is_some_and(|d| d.trim().eq_ignore_ascii_case("block"))
        || attr(node, "mode").is_some_and(|m| m.trim().eq_ignore_ascii_case("display"));
    let (pieces, laid) = match read(node) {
        Ok(math) => {
            // the linear text only for a formula that is not laid out: a book reads ten thousand formulas before its first
            // page, and a 32-bit tablet took a quarter of a second for the pieces it then dropped (math/docs/tables.md, "Time")
            let laid = laid(&math);
            let pieces = match &laid {
                Some(_) => Vec::new(),
                None => {
                    let pieces = linear::linear(&math);
                    if pieces.is_empty() {
                        math.alttext().map(line).unwrap_or_default()
                    } else {
                        pieces
                    }
                }
            };
            (pieces, laid)
        }
        Err(_) => {
            let text = attr(node, "alttext")
                .and_then(real_alttext)
                .map_or_else(|| text_of(node), str::to_owned);
            (line(&text), None)
        }
    };
    Formula { pieces, block, laid }
}

/// The formula of `node` as plain text: scripts marked with `^` and `_`, the rows of a table on lines of their own; for a
/// place that sets text in one style (a listing).
pub fn plain(node: Node<'_, '_>) -> String {
    match read(node) {
        Ok(math) => linear::plain(&math),
        Err(_) => attr(node, "alttext")
            .and_then(real_alttext)
            .map_or_else(|| text_of(node), str::to_owned),
    }
}

/// One piece on the line (none for empty text).
fn line(text: &str) -> Vec<Piece> {
    if text.trim().is_empty() {
        return Vec::new();
    }
    vec![Piece::Text {
        text: text.trim().to_owned(),
        position: Position::Line,
        look: Look::default(),
    }]
}

/// The text of a formula that was not read: its text nodes (those of annotations left out) with white space collapsed, at most
/// [`MAX_TEXT_CHARS`] characters, and a space between tokens so that they do not run together.
fn text_of(node: Node<'_, '_>) -> String {
    let mut out = String::new();
    let mut chars = 0;
    // inside an annotation (Content MathML, TeX): its depth below it
    let mut skipped = 0usize;
    for edge in walk(node) {
        match edge {
            Edge::Open(n) if n.is_element() => {
                if skipped > 0 || matches!(n.tag_name().name(), "annotation" | "annotation-xml") {
                    skipped += 1;
                } else if !out.ends_with(' ') && !out.is_empty() {
                    out.push(' ');
                    chars += 1;
                }
            }
            Edge::Close(n) if n.is_element() => skipped = skipped.saturating_sub(1),
            Edge::Open(n) if n.is_text() && skipped == 0 => {
                for c in n.text().unwrap_or("").chars() {
                    let space = c.is_whitespace();
                    if space && (out.is_empty() || out.ends_with(' ')) {
                        continue;
                    }
                    if chars >= MAX_TEXT_CHARS {
                        return out;
                    }
                    out.push(if space { ' ' } else { c });
                    chars += 1;
                }
            }
            _ => {}
        }
    }
    out
}

/// A step of a walk over a subtree: a node entered or left.
enum Edge<'a, 'i> {
    Open(Node<'a, 'i>),
    Close(Node<'a, 'i>),
}

/// The nodes of the subtree of `root` in document order, each entered and then left, by the links between nodes (no
/// recursion, no stack: a formula nested as deep as the XML parser allows costs no stack).
fn walk<'a, 'i>(root: Node<'a, 'i>) -> impl Iterator<Item = Edge<'a, 'i>> {
    let mut next = Some(Edge::Open(root));
    std::iter::from_fn(move || {
        let step = next.take()?;
        next = match step {
            Edge::Open(n) => Some(n.first_child().map_or(Edge::Close(n), Edge::Open)),
            Edge::Close(n) if n == root => None,
            Edge::Close(n) => match n.next_sibling() {
                Some(sibling) => Some(Edge::Open(sibling)),
                None => n.parent().map(Edge::Close),
            },
        };
        Some(step)
    })
}

#[cfg(test)]
#[allow(clippy::expect_used)] // a test that cannot make its fixture should stop at once
mod tests {
    use super::*;

    fn with_math(xml: &str, f: impl FnOnce(Node<'_, '_>)) {
        let document = crate::xml::parse(xml).expect("the test's XML");
        let math = document
            .descendants()
            .find(|n| n.tag_name().name() == "math")
            .expect("a math element");
        f(math);
    }

    fn text(formula: &Formula) -> String {
        formula
            .pieces
            .iter()
            .map(|p| match p {
                Piece::Text {
                    text,
                    position: Position::Raised,
                    ..
                } => format!("^{text}"),
                Piece::Text {
                    text,
                    position: Position::Lowered,
                    ..
                } => format!("_{text}"),
                Piece::Text { text, .. } => text.clone(),
                Piece::Break => "|".to_owned(),
            })
            .collect()
    }

    #[test]
    fn a_formula_in_xhtml() {
        // the linear text, as when there is no math font
        crate::math_font::choose_for_thread(None);
        let xml = r#"<p xmlns="http://www.w3.org/1999/xhtml">a <math xmlns="http://www.w3.org/1998/Math/MathML" alttext="Alternative text not available"><msup><mi>x</mi><mn>2</mn></msup></math></p>"#;
        with_math(xml, |math| {
            let formula = formula(math);
            assert_eq!(text(&formula), "x^2");
            assert!(!formula.block);
        });
    }

    #[test]
    fn no_namespace_of_its_own() {
        // the linear text, as when there is no math font
        crate::math_font::choose_for_thread(None);
        // a book that forgot xmlns on math: its elements are in XHTML's namespace
        let xml = r#"<p xmlns="http://www.w3.org/1999/xhtml"><math display="block"><mfrac><mi>a</mi><mi>b</mi></mfrac></math></p>"#;
        with_math(xml, |math| {
            let formula = formula(math);
            assert_eq!(text(&formula), "a/b");
            assert!(formula.block);
        });
    }

    #[test]
    fn refused_formulas_show_their_alttext_or_text() {
        let deep = format!("{}<mi>x</mi><mi>y</mi>{}", "<mrow>".repeat(200), "</mrow>".repeat(200));
        let with_alt = format!(r#"<math alttext=" x plus y ">{deep}</math>"#);
        with_math(&with_alt, |math| assert_eq!(text(&formula(math)), "x plus y"));
        let without =
            format!(r#"<math alttext="Alternative text not available">{deep}<annotation>TeX</annotation></math>"#);
        with_math(&without, |math| {
            assert_eq!(text(&formula(math)), "x y");
            assert_eq!(plain(math), "x y");
        });
    }

    #[test]
    fn a_hundred_thousand_elements() {
        let start = std::time::Instant::now();
        let xml = format!("<math>{}</math>", "<mi>x</mi>".repeat(100_000));
        with_math(&xml, |math| {
            assert_eq!(read(math).map(|m| m.len()), Err(ReadError::TooManyNodes));
            let shown = text(&formula(math));
            // the text of a refused formula: as much as the reader takes of one
            assert!(shown.chars().count() <= MAX_TEXT_CHARS && shown.starts_with("x x x"));
        });
        assert!(start.elapsed() < std::time::Duration::from_secs(10 * u64::from(crate::slack())));
    }
}
