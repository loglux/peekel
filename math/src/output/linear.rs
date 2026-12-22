//! A formula as a line of text: what is shown until the layout of this crate draws it, and what is shown when a formula cannot
//! be read within the limits and has no `alttext` (the caller makes that one from the markup's text).
//!
//! The tokens in order, with what text can show of the structure: scripts as raised and lowered text (one level; a script
//! inside a script is written with `^` and `_`), a fraction as `a/b`, a root as `√(…)`, an accent as a combining mark, a table
//! row by row. Parentheses are added only round a part of more than one item. Spaces: round a relation or a binary operator
//! between two operands, after a comma, round an operator that is a word (`det`, `lim`); none elsewhere. This is not the
//! operator dictionary of MathML Core (a later step): a few common signs, enough to read by.

use crate::read::{Attr, Element, Length, Math, Node, NodeId, Value};

/// Where a piece of text sits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Position {
    /// On the line.
    Line,
    /// Raised and smaller: a superscript, a limit above, a root's index.
    Raised,
    /// Lowered and smaller: a subscript, a limit below.
    Lowered,
}

/// How a piece of text is set: MathML Core sets a single-letter `mi` in italic (`text-transform: math-auto`); `mathvariant`
/// asks for bold or italic (its other styles, script, fraktur and the rest, are the layout's: a later step).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Look {
    /// Bold.
    pub bold: bool,
    /// Italic.
    pub italic: bool,
}

/// A piece of the linear text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Piece {
    /// Text in one position.
    Text {
        /// The text.
        text: String,
        /// Where it sits.
        position: Position,
        /// Bold or italic.
        look: Look,
    },
    /// The end of a line: between the rows of a table that is the whole formula (a system of equations, the lines of an
    /// `align`); a table inside a formula (a matrix) keeps its rows in the line, separated by `;`.
    Break,
}

/// The linear text of `math`: pieces with no empty text, no two adjacent in the same position, no space at the start or end
/// of a line, no two spaces together.
pub fn linear(math: &Math) -> Vec<Piece> {
    let mut writer = Writer {
        math,
        pieces: Vec::new(),
    };
    let root = math.root();
    writer.node(root, Position::Line, table_at_top(math, root));
    tidy(writer.pieces)
}

/// The linear text of `math` as plain text: raised and lowered text marked with `^` and `_` (in parentheses when longer than one
/// character), lines separated by `\n`. For a caller that cannot raise text (a title, a line of code).
pub fn plain(math: &Math) -> String {
    let mut out = String::new();
    for run in runs(linear(math)) {
        match run {
            None => out.push('\n'),
            Some((text, Position::Line)) => out.push_str(&text),
            Some((text, position)) => {
                out.push(if position == Position::Raised { '^' } else { '_' });
                if text.chars().count() > 1 {
                    out.push('(');
                    out.push_str(&text);
                    out.push(')');
                } else {
                    out.push_str(&text);
                }
            }
        }
    }
    out
}

/// The text of adjacent pieces in one position joined, whatever their look; `None` for a break.
pub(crate) fn runs(pieces: Vec<Piece>) -> Vec<Option<(String, Position)>> {
    let mut out: Vec<Option<(String, Position)>> = Vec::new();
    for piece in pieces {
        match piece {
            Piece::Break => out.push(None),
            Piece::Text { text, position, .. } => match out.last_mut() {
                Some(Some((last, p))) if *p == position => last.push_str(&text),
                _ => out.push(Some((text, position))),
            },
        }
    }
    out
}

struct Writer<'m> {
    math: &'m Math,
    pieces: Vec<Piece>,
}

impl Writer<'_> {
    fn push(&mut self, text: &str, position: Position) {
        self.push_look(text, position, Look::default());
    }

    fn push_look(&mut self, text: &str, position: Position, look: Look) {
        if text.is_empty() {
            return;
        }
        if let Some(Piece::Text {
            text: last,
            position: p,
            look: l,
        }) = self.pieces.last_mut()
            && *p == position
            && *l == look
        {
            last.push_str(text);
            return;
        }
        self.pieces.push(Piece::Text {
            text: text.to_owned(),
            position,
            look,
        });
    }

    fn element(&self, id: NodeId) -> Option<Element> {
        self.math.node(id).map(|n| n.element)
    }

    fn text(&self, id: NodeId) -> &str {
        self.math.node(id).map_or("", |n| n.text.as_str())
    }

    fn child(&self, id: NodeId, i: usize) -> Option<NodeId> {
        self.math.children(id).get(i).copied()
    }

    /// Node `id` at `position`; `top` when it is (or holds alone) the table that is the whole formula. The tree is at most
    /// [`crate::limits::MAX_DEPTH`] deep, so the recursion is bounded.
    fn node(&mut self, id: NodeId, position: Position, top: bool) {
        let math = self.math;
        let Some(node) = math.node(id) else {
            return;
        };
        let children = node.children.as_slice();
        match node.element {
            Element::Math
            | Element::Mrow
            | Element::Mstyle
            | Element::Mpadded
            | Element::Merror
            | Element::Menclose
            | Element::Mtd
            | Element::Unknown => self.row(children, position, top),
            Element::Mi | Element::Mn | Element::Mtext | Element::Mo => {
                self.push_look(&node.text, position, look(node));
            }
            Element::Ms => {
                let quote = |attr| node.attrs.text(attr).unwrap_or("\"");
                let text = format!("{}{}{}", quote(Attr::LQuote), node.text, quote(Attr::RQuote));
                self.push(&text, position);
            }
            Element::Mglyph => {
                let alt = node.attrs.text(Attr::Alt).unwrap_or("").to_owned();
                self.push(&alt, position);
            }
            Element::Mspace => {
                let wide = node.attrs.length(Attr::Width).and_then(em).is_some_and(|w| w >= 0.2);
                let newline = node.attrs.text(Attr::LineBreak).is_some_and(|b| b.trim() == "newline");
                if wide || newline {
                    self.push(" ", position);
                }
            }
            Element::Mphantom | Element::Mprescripts | Element::None | Element::Maligngroup | Element::Malignmark => {}
            Element::Semantics => {
                if let Some(&first) = children.first() {
                    self.node(first, position, top);
                }
            }
            Element::Maction => {
                let selection = match node.attrs.get(Attr::Selection) {
                    Some(Value::Index(n)) => *n as usize,
                    _ => 1,
                };
                if let Some(&chosen) = children.get(selection.saturating_sub(1)).or(children.first()) {
                    self.node(chosen, position, top);
                }
            }
            Element::Mfrac => self.fraction(id, position),
            Element::Msqrt => {
                self.push("√", position);
                self.group_row(children, position);
            }
            Element::Mroot => {
                if let Some(index) = self.child(id, 1) {
                    match (self.element(index), self.text(index)) {
                        (Some(Element::Mn), "2") => self.push("√", position),
                        (Some(Element::Mn), "3") => self.push("∛", position),
                        (Some(Element::Mn), "4") => self.push("∜", position),
                        _ => {
                            self.script(index, Position::Raised, position);
                            self.push("√", position);
                        }
                    }
                }
                if let Some(base) = self.child(id, 0) {
                    self.group(base, position);
                }
            }
            Element::Msub | Element::Msup | Element::Msubsup => {
                if let Some(base) = self.child(id, 0) {
                    self.group(base, position);
                }
                let scripts: &[Position] = match node.element {
                    Element::Msub => &[Position::Lowered],
                    Element::Msup => &[Position::Raised],
                    _ => &[Position::Lowered, Position::Raised],
                };
                for (i, &script) in scripts.iter().enumerate() {
                    if let Some(s) = self.child(id, i + 1) {
                        self.script(s, script, position);
                    }
                }
            }
            Element::Munder | Element::Mover | Element::Munderover => self.under_over(id, node.element, position),
            Element::Mmultiscripts => self.multiscripts(children, position),
            Element::Mtable => self.table(children, position, top),
            Element::Mtr | Element::Mlabeledtr => self.table_row(id, position),
        }
    }

    /// The children of a row, with spaces round its operators as the module says.
    fn row(&mut self, children: &[NodeId], position: Position, top: bool) {
        // the table that is the whole formula may sit in rows of one child
        let top = top && children.len() == 1;
        let last = children.len().saturating_sub(1);
        for (i, &child) in children.iter().enumerate() {
            if self.element(child) != Some(Element::Mo) {
                self.node(child, position, top);
                continue;
            }
            let fence = self.math.node(child).and_then(|n| n.attrs.bool(Attr::Fence)) == Some(true);
            let text = self.text(child).to_owned();
            let op = operator(&text);
            match op {
                Operator::Invisible(shown) => self.push(shown, position),
                Operator::Punctuation => {
                    self.push(&text, position);
                    self.push(" ", position);
                }
                // a relation is spaced wherever it is (an `align` cell starts with `=`), a binary operator only between two
                // operands (not a sign: `-x`)
                Operator::Relation | Operator::Binary
                    if !fence && (op == Operator::Relation || (i > 0 && i < last)) =>
                {
                    self.push(" ", position);
                    self.push(&text, position);
                    self.push(" ", position);
                }
                Operator::Word => {
                    if i > 0 {
                        self.push(" ", position);
                    }
                    self.push(&text, position);
                    if i < last {
                        self.push(" ", position);
                    }
                }
                Operator::Relation | Operator::Binary | Operator::Other => self.push(&text, position),
            }
        }
    }

    /// A script of something at `position`: raised or lowered text on the line; inside a script, `^` or `_` and the script.
    fn script(&mut self, id: NodeId, script: Position, position: Position) {
        if position == Position::Line {
            self.node(id, script, false);
        } else {
            self.push(if script == Position::Raised { "^" } else { "_" }, position);
            self.group(id, position);
        }
    }

    /// A node as one item: in parentheses when it is more than one.
    fn group(&mut self, id: NodeId, position: Position) {
        if self.atomic(id) {
            self.node(id, position, false);
        } else {
            self.push("(", position);
            self.node(id, position, false);
            self.push(")", position);
        }
    }

    /// Children that make an inferred row (of `msqrt`) as one item.
    fn group_row(&mut self, children: &[NodeId], position: Position) {
        match children {
            [only] => self.group(*only, position),
            _ if self.fenced(children) => self.row(children, position, false),
            _ => {
                self.push("(", position);
                self.row(children, position, false);
                self.push(")", position);
            }
        }
    }

    fn fraction(&mut self, id: NodeId, position: Position) {
        let (Some(numerator), Some(denominator)) = (self.child(id, 0), self.child(id, 1)) else {
            return;
        };
        self.group(numerator, position);
        // no bar (a binomial coefficient in its fences): the two side by side
        let bar = self
            .math
            .node(id)
            .and_then(|n| n.attrs.length(Attr::LineThickness))
            .is_none_or(|t| t.value != 0.0);
        self.push(if bar { "/" } else { " " }, position);
        self.group(denominator, position);
    }

    fn under_over(&mut self, id: NodeId, element: Element, position: Position) {
        let Some(base) = self.child(id, 0) else {
            return;
        };
        let (under, over) = match element {
            Element::Munder => (self.child(id, 1), None),
            Element::Mover => (None, self.child(id, 1)),
            _ => (self.child(id, 1), self.child(id, 2)),
        };
        // an accent over or under a token: its combining mark on the token's letters
        let mark = |s: Option<NodeId>, above: bool| {
            let s = s?;
            (self.element(s) == Some(Element::Mo))
                .then(|| combining(self.text(s), above))
                .flatten()
        };
        let base_token = self.token_of(base).and_then(|t| self.math.node(t));
        let base_look = base_token.map(look).unwrap_or_default();
        let base_text = base_token.map(|t| t.text.clone());
        if let Some(text) = base_text
            && under.is_none_or(|_| mark(under, false).is_some())
            && over.is_none_or(|_| mark(over, true).is_some())
            && (under.is_some() || over.is_some())
        {
            let marks: Vec<(char, bool)> = [mark(under, false), mark(over, true)].into_iter().flatten().collect();
            let mut out = String::new();
            let count = text.chars().count();
            for c in text.chars() {
                out.push(c);
                for &(m, line) in &marks {
                    // a line (overline, underline) runs under every letter; other marks only on a single letter
                    if line || count == 1 {
                        out.push(m);
                    }
                }
            }
            self.push_look(&out, position, base_look);
            return;
        }
        self.group(base, position);
        if let Some(under) = under {
            self.script(under, Position::Lowered, position);
        }
        if let Some(over) = over {
            self.script(over, Position::Raised, position);
        }
    }

    fn multiscripts(&mut self, children: &[NodeId], position: Position) {
        let Some((&base, rest)) = children.split_first() else {
            return;
        };
        let split = rest.iter().position(|&c| self.element(c) == Some(Element::Mprescripts));
        let (post, pre) = match split {
            Some(at) => (rest.get(..at).unwrap_or(&[]), rest.get(at + 1..).unwrap_or(&[])),
            None => (rest, &[][..]),
        };
        let pairs = |scripts: &[NodeId]| -> Vec<(NodeId, Position)> {
            scripts
                .iter()
                .enumerate()
                .map(|(i, &s)| {
                    (
                        s,
                        if i % 2 == 0 {
                            Position::Lowered
                        } else {
                            Position::Raised
                        },
                    )
                })
                .collect()
        };
        for (s, p) in pairs(pre) {
            self.script(s, p, position);
        }
        self.group(base, position);
        for (s, p) in pairs(post) {
            self.script(s, p, position);
        }
    }

    fn table(&mut self, rows: &[NodeId], position: Position, top: bool) {
        for (i, &row) in rows.iter().enumerate() {
            if i > 0 {
                if top && position == Position::Line {
                    self.pieces.push(Piece::Break);
                } else {
                    self.push("; ", position);
                }
            }
            self.table_row(row, position);
        }
    }

    /// A row's cells with a space between them; a label (the first cell of `mlabeledtr`) after them.
    fn table_row(&mut self, row: NodeId, position: Position) {
        let math = self.math;
        let Some(node) = math.node(row) else {
            return;
        };
        let cells = node.children.as_slice();
        let (label, cells) = match (node.element, cells.split_first()) {
            (Element::Mlabeledtr, Some((label, cells))) => (Some(*label), cells),
            _ => (None, cells),
        };
        for (i, &cell) in cells.iter().chain(label.iter()).enumerate() {
            if i > 0 {
                self.push(" ", position);
            }
            self.node(cell, position, false);
        }
    }

    /// Whether a node shows as one item (a token, a root, a script on one, a row in fences, a row of one such).
    fn atomic(&self, id: NodeId) -> bool {
        let Some(node) = self.math.node(id) else {
            return true;
        };
        match node.element {
            Element::Mi
            | Element::Mn
            | Element::Mo
            | Element::Mtext
            | Element::Ms
            | Element::Mglyph
            | Element::Mspace
            | Element::None
            | Element::Msqrt
            | Element::Mroot => true,
            Element::Msub
            | Element::Msup
            | Element::Msubsup
            | Element::Munder
            | Element::Mover
            | Element::Munderover
            | Element::Mmultiscripts
            | Element::Semantics
            | Element::Maction => node.children.first().is_none_or(|&b| self.atomic(b)),
            Element::Math
            | Element::Mrow
            | Element::Mstyle
            | Element::Mpadded
            | Element::Merror
            | Element::Menclose
            | Element::Mphantom
            | Element::Mtd
            | Element::Unknown => match node.children.as_slice() {
                [] => true,
                [only] => self.atomic(*only),
                children => self.fenced(children),
            },
            Element::Mfrac
            | Element::Mtable
            | Element::Mtr
            | Element::Mlabeledtr
            | Element::Mprescripts
            | Element::Maligngroup
            | Element::Malignmark => false,
        }
    }

    /// Whether a row starts with an opening fence and ends with a closing one.
    fn fenced(&self, children: &[NodeId]) -> bool {
        let is_fence = |id: Option<&NodeId>, chars: &str| {
            id.and_then(|&id| self.math.node(id)).is_some_and(|n| {
                n.element == Element::Mo
                    && (n.attrs.bool(Attr::Fence) == Some(true)
                        || (!n.text.is_empty() && n.text.chars().all(|c| chars.contains(c))))
            })
        };
        children.len() >= 2 && is_fence(children.first(), "([{⟨⌈⌊|‖⟦") && is_fence(children.last(), ")]}⟩⌉⌋|‖⟧")
    }

    /// The token a node is, or holds alone through rows of one child.
    fn token_of(&self, id: NodeId) -> Option<NodeId> {
        let mut id = id;
        // a row of one child per level: at most as many steps as the tree is deep
        for _ in 0..=crate::limits::MAX_DEPTH {
            let node = self.math.node(id)?;
            if node.element.is_token() {
                return Some(id);
            }
            match (node.element, node.children.as_slice()) {
                (Element::Mrow | Element::Mstyle, [only]) => id = *only,
                _ => return None,
            }
        }
        None
    }
}

/// How a token is set (see [`Look`]).
fn look(node: &Node) -> Look {
    use crate::read::MathVariant as V;
    match node.attrs.get(Attr::MathVariant) {
        Some(Value::Variant(variant)) => Look {
            bold: matches!(
                variant,
                V::Bold | V::BoldItalic | V::BoldFraktur | V::BoldScript | V::BoldSansSerif | V::SansSerifBoldItalic
            ),
            italic: matches!(
                variant,
                V::Italic | V::BoldItalic | V::SansSerifItalic | V::SansSerifBoldItalic
            ),
        },
        _ => Look {
            bold: false,
            italic: node.element == Element::Mi && node.text.chars().count() == 1,
        },
    }
}

/// Whether the formula is a table alone (through rows of one child), so that its rows are lines.
fn table_at_top(math: &Math, root: NodeId) -> bool {
    let mut id = root;
    for _ in 0..=crate::limits::MAX_DEPTH {
        let Some(node) = math.node(id) else {
            return false;
        };
        match (node.element, node.children.as_slice()) {
            (Element::Mtable, _) => return true,
            (Element::Math | Element::Mrow | Element::Mstyle, [only]) => id = *only,
            _ => return false,
        }
    }
    false
}

/// A length in em, when its unit has a size of its own.
fn em(length: Length) -> Option<f32> {
    length.unit.approx_em(length.value)
}

#[derive(PartialEq)]
enum Operator {
    /// Shown as given (the invisible operators of MathML: function application as a space, the others as nothing).
    Invisible(&'static str),
    /// A comma or semicolon: a space after it.
    Punctuation,
    /// A relation: spaces round it.
    Relation,
    /// A binary operator: spaces round it between operands.
    Binary,
    /// An operator that is a word (`det`, `lim`, `sin`).
    Word,
    Other,
}

/// The common relations, given spaces round them.
const RELATIONS: &str = "=<>≤≥≠≈≡∼≃≅∝∈∉∋⊂⊃⊆⊇⊄⊅→←↔⇒⇐⇔↦≔≪≫";
/// The common binary operators, given spaces round them between operands.
const BINARY: &str = "+-−±∓×÷·∗∘⋅∪∩∧∨⊕⊗";

fn operator(text: &str) -> Operator {
    let mut chars = text.chars();
    let single = match (chars.next(), chars.next()) {
        (Some(c), None) => Some(c),
        _ => None,
    };
    match text {
        "\u{2061}" => Operator::Invisible(" "),
        "\u{2062}" | "\u{2063}" | "\u{2064}" => Operator::Invisible(""),
        "," | ";" => Operator::Punctuation,
        _ if single.is_some_and(|c| RELATIONS.contains(c)) => Operator::Relation,
        _ if single.is_some_and(|c| BINARY.contains(c)) => Operator::Binary,
        _ if text.chars().count() > 1 && text.chars().all(char::is_alphabetic) => Operator::Word,
        _ => Operator::Other,
    }
}

/// The combining mark of an accent written as an `mo` above (`above`) or below a base, and whether it is a line.
fn combining(text: &str, above: bool) -> Option<(char, bool)> {
    let mut chars = text.chars();
    let (Some(c), None) = (chars.next(), chars.next()) else {
        return None;
    };
    Some(match (c, above) {
        ('^' | 'ˆ' | '\u{302}', true) => ('\u{302}', false),
        ('~' | '˜' | '\u{303}', true) => ('\u{303}', false),
        ('¯' | '\u{304}', true) => ('\u{304}', false),
        ('‾' | '_' | '―' | '\u{305}', true) => ('\u{305}', true),
        ('→' | '\u{20D7}', true) => ('\u{20D7}', false),
        ('˙' | '.' | '\u{307}', true) => ('\u{307}', false),
        ('¨' | '\u{308}', true) => ('\u{308}', false),
        ('ˇ' | '\u{30C}', true) => ('\u{30C}', false),
        ('´' | '\u{301}', true) => ('\u{301}', false),
        ('`' | '\u{300}', true) => ('\u{300}', false),
        ('˘' | '\u{306}', true) => ('\u{306}', false),
        ('_' | '‾' | '¯' | '―' | '\u{332}', false) => ('\u{332}', true),
        ('~' | '\u{330}', false) => ('\u{330}', false),
        ('.' | '˙' | '\u{323}', false) => ('\u{323}', false),
        _ => return None,
    })
}

/// Pieces tidied: white space collapsed across pieces, none at the start or end of a line, no empty piece, adjacent pieces of
/// one position joined.
fn tidy(pieces: Vec<Piece>) -> Vec<Piece> {
    let mut out: Vec<Piece> = Vec::with_capacity(pieces.len());
    // whether the text so far on this line ends with a space (or nothing is on it yet)
    let mut after_space = true;
    for piece in pieces {
        match piece {
            Piece::Break => {
                trim_line_end(&mut out);
                if !out.is_empty() && out.last() != Some(&Piece::Break) {
                    out.push(Piece::Break);
                }
                after_space = true;
            }
            Piece::Text { text, position, look } => {
                let mut kept = String::with_capacity(text.len());
                for c in text.chars() {
                    let space = c.is_whitespace();
                    if space && after_space {
                        continue;
                    }
                    after_space = space;
                    kept.push(if space { ' ' } else { c });
                }
                if kept.is_empty() {
                    continue;
                }
                match out.last_mut() {
                    Some(Piece::Text {
                        text: last,
                        position: p,
                        look: l,
                    }) if *p == position && *l == look => {
                        last.push_str(&kept);
                    }
                    _ => out.push(Piece::Text {
                        text: kept,
                        position,
                        look,
                    }),
                }
            }
        }
    }
    trim_line_end(&mut out);
    if out.last() == Some(&Piece::Break) {
        out.pop();
    }
    out
}

/// The spaces at the end of the last line taken off (and a piece left empty by it).
fn trim_line_end(out: &mut Vec<Piece>) {
    while let Some(Piece::Text { text, .. }) = out.last_mut() {
        let kept = text.trim_end().len();
        text.truncate(kept);
        if !text.is_empty() {
            return;
        }
        out.pop();
    }
}

#[cfg(test)]
mod tests;
