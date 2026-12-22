//! Reading: MathML markup (MathML 3, MathML 4 or MathML Core) into a MathML Core tree ([`Math`]), every limit of
//! [`crate::limits`] checked as the markup comes, before anything is built on it.
//!
//! The markup comes as events ([`Reader::start`], [`Reader::text`], [`Reader::end`]), not as a document of some XML library: the
//! caller walks its own tree (the core walks `roxmltree`'s) and this crate depends on nothing. The events of one `<math>`
//! element, from its start to its end; a walk that stops at the first error costs no more than the limits allow.
//!
//! What the versions differ in is their input, not their layout: [`legacy`] rewrites what MathML Core dropped (`mfenced`,
//! `mathvariant` on `mstyle`, `mathsize` and `linethickness` names, rows and cells a table leaves out, `mode`) into what Core
//! lays out, as the tree is built. Annotations (`annotation`, `annotation-xml`: Content MathML, TeX source) are read past and
//! not kept; `semantics` keeps its first child, as MathML Core shows it.

pub mod attr;
pub mod legacy;
pub mod tree;

use std::fmt;

pub use attr::{Attr, Attrs, Display, Form, Length, MathVariant, ScriptLevel, Unit, Value};
pub use tree::{Element, Math, Node, NodeId};

use crate::limits::{MAX_CELLS, MAX_DEPTH, MAX_NODES, MAX_TEXT_CHARS, MAX_TOKEN_CHARS};

/// Why a formula was not read. Each is a limit of [`crate::limits`] or markup that is not one `<math>` element; the caller shows
/// the formula's fallback text instead.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadError {
    /// The first element is not `math`.
    NotMath,
    /// More than [`MAX_NODES`] elements.
    TooManyNodes,
    /// Nested deeper than [`MAX_DEPTH`].
    TooDeep,
    /// A token of more than [`MAX_TOKEN_CHARS`] characters.
    TokenTooLong,
    /// Tokens of more than [`MAX_TEXT_CHARS`] characters together.
    TooMuchText,
    /// A table of more than [`MAX_CELLS`] cells.
    TooManyCells,
    /// Ends and starts that do not pair, or events after the `math` element ended.
    Unbalanced,
}

impl fmt::Display for ReadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::NotMath => "not a math element",
            Self::TooManyNodes => "too many elements",
            Self::TooDeep => "nested too deep",
            Self::TokenTooLong => "a token too long",
            Self::TooMuchText => "too much text",
            Self::TooManyCells => "a table too large",
            Self::Unbalanced => "elements that do not pair",
        })
    }
}

impl std::error::Error for ReadError {}

/// The nodes being built and how many elements were seen: the one place a node is added, so that the limit of nodes holds for
/// the rewriting of [`legacy`] too.
#[derive(Debug, Default)]
pub(crate) struct Arena {
    pub(crate) nodes: Vec<Node>,
    /// Elements seen, kept or not.
    pub(crate) seen: usize,
    /// Characters of all tokens, those the rewriting makes included.
    pub(crate) text: usize,
}

impl Arena {
    /// Counts `chars` more characters of tokens against [`MAX_TEXT_CHARS`], and a token of `token` characters against
    /// [`MAX_TOKEN_CHARS`].
    pub(crate) fn count_text(&mut self, chars: usize, token: usize) -> Result<(), ReadError> {
        self.text += chars;
        if token > MAX_TOKEN_CHARS {
            return Err(ReadError::TokenTooLong);
        }
        if self.text > MAX_TEXT_CHARS {
            return Err(ReadError::TooMuchText);
        }
        Ok(())
    }

    /// Counts one more element against [`MAX_NODES`].
    fn count(&mut self) -> Result<(), ReadError> {
        self.seen += 1;
        if self.seen > MAX_NODES {
            return Err(ReadError::TooManyNodes);
        }
        Ok(())
    }

    /// Adds a node (counted).
    pub(crate) fn add(&mut self, node: Node) -> Result<NodeId, ReadError> {
        self.count()?;
        self.nodes.push(node);
        Ok(NodeId(self.nodes.len() - 1))
    }

    pub(crate) fn get(&self, id: NodeId) -> Option<&Node> {
        self.nodes.get(id.0)
    }

    pub(crate) fn get_mut(&mut self, id: NodeId) -> Option<&mut Node> {
        self.nodes.get_mut(id.0)
    }

    /// A new node with `children` (counted).
    pub(crate) fn wrap(&mut self, element: Element, children: Vec<NodeId>) -> Result<NodeId, ReadError> {
        let mut node = Node::new(element);
        node.children = children;
        self.add(node)
    }
}

/// An element open in the markup.
#[derive(Debug)]
enum Open {
    /// A node of the tree. `levels` is how deep it makes the tree (2 for `mfenced`, which becomes two `mrow`s); `variant` the
    /// `mathvariant` of the nearest `mstyle` that gives one (MathML 3 inheritance, [`legacy::inherit_variant`]).
    Node {
        id: NodeId,
        levels: usize,
        variant: Option<MathVariant>,
        fenced: bool,
    },
    /// An element inside a token (`mglyph`, HTML in `mtext`): its text is the token's.
    InToken { token: NodeId },
    /// An annotation and what is in it: read past.
    Skipped,
}

/// Builds the tree of one `<math>` element from the events of its markup. See the [module](self).
#[derive(Debug, Default)]
pub struct Reader {
    arena: Arena,
    open: Vec<Open>,
    /// How deep the open elements make the tree.
    depth: usize,
    /// The `math` element has ended.
    done: bool,
}

impl Reader {
    /// A reader waiting for the start of a `math` element.
    pub fn new() -> Self {
        Self::default()
    }

    /// The start of an element: its local name, whether it is in MathML's namespace (or in the namespace the caller found the
    /// `math` element in, for a book that forgot `xmlns`), and its attributes. The first must be `math`, whatever its namespace.
    pub fn start<N, V>(
        &mut self,
        name: &str,
        mathml: bool,
        attrs: impl IntoIterator<Item = (N, V)>,
    ) -> Result<(), ReadError>
    where
        N: AsRef<str>,
        V: AsRef<str>,
    {
        if self.done {
            return Err(ReadError::Unbalanced);
        }
        let parent = match self.open.last() {
            None if name != "math" => return Err(ReadError::NotMath),
            None => None,
            Some(Open::Skipped) => return self.push(Open::Skipped, 1),
            Some(&Open::InToken { token }) => return self.in_token(token, name, attrs),
            Some(&Open::Node { id, variant, .. }) => Some((id, variant)),
        };
        if let Some((id, _)) = parent
            && self.arena.get(id).is_some_and(|n| n.element.is_token())
        {
            return self.in_token(id, name, attrs);
        }
        if parent.is_some() && mathml && matches!(name, "annotation" | "annotation-xml") {
            return self.push(Open::Skipped, 1);
        }
        let fenced = mathml && name == "mfenced";
        let element = match (mathml, fenced) {
            (_, true) => Element::Mrow,
            (true, false) => Element::from_name(name),
            // an element of another namespace outside a token (HTML in an mrow): laid out as an unknown element, an mrow
            (false, false) if parent.is_some() => Element::Unknown,
            (false, false) => Element::Math,
        };
        let mut node = Node::new(element);
        for (name, value) in attrs {
            let value = legacy::attribute(name.as_ref(), value.as_ref());
            node.attrs.add(name.as_ref(), &value);
        }
        let inherited = parent.and_then(|(_, variant)| variant);
        let variant = legacy::inherit_variant(&mut node, inherited);
        let levels = if fenced { 2 } else { 1 };
        // the depth before the node is made, so that a refused one costs nothing
        if self.depth + levels > MAX_DEPTH {
            return Err(ReadError::TooDeep);
        }
        let id = self.arena.add(node)?;
        if let Some((parent, _)) = parent
            && let Some(p) = self.arena.get_mut(parent)
        {
            p.children.push(id);
        }
        self.push(
            Open::Node {
                id,
                levels,
                variant,
                fenced,
            },
            levels,
        )
    }

    /// An element inside token `token`: not a node; `mglyph`'s `alt` is the token's text in its place.
    fn in_token<N, V>(
        &mut self,
        token: NodeId,
        name: &str,
        attrs: impl IntoIterator<Item = (N, V)>,
    ) -> Result<(), ReadError>
    where
        N: AsRef<str>,
        V: AsRef<str>,
    {
        if name == "mglyph"
            && let Some((_, alt)) = attrs.into_iter().find(|(n, _)| n.as_ref() == "alt")
        {
            self.token_text(token, alt.as_ref())?;
        }
        self.push(Open::InToken { token }, 1)
    }

    fn push(&mut self, open: Open, levels: usize) -> Result<(), ReadError> {
        if !matches!(open, Open::Node { .. }) {
            self.arena.count()?;
            if self.depth + levels > MAX_DEPTH {
                return Err(ReadError::TooDeep);
            }
        }
        self.depth += levels;
        self.open.push(open);
        Ok(())
    }

    /// Text in the element open last: a token's content; outside tokens, white space is nothing and other text is shown as
    /// an anonymous `mtext` (our choice: MathML says nothing of it, and dropping it would hide what the book wrote).
    pub fn text(&mut self, text: &str) -> Result<(), ReadError> {
        match self.open.last() {
            Some(&Open::InToken { token }) => self.token_text(token, text),
            Some(&Open::Node { id, .. }) if self.arena.get(id).is_some_and(|n| n.element.is_token()) => {
                self.token_text(id, text)
            }
            Some(&Open::Node { id, .. }) if !text.chars().all(is_space) => {
                if self.depth + 1 > MAX_DEPTH {
                    return Err(ReadError::TooDeep);
                }
                let anonymous = self.arena.add(Node::new(Element::Mtext))?;
                if let Some(p) = self.arena.get_mut(id) {
                    p.children.push(anonymous);
                }
                self.token_text(anonymous, text)?;
                trim_end(self.arena.get_mut(anonymous));
                Ok(())
            }
            _ => Ok(()),
        }
    }

    /// Adds `text` to a token's, white space collapsed to one space and none at the start (MathML 3, 2.1.7), within the limits.
    fn token_text(&mut self, token: NodeId, text: &str) -> Result<(), ReadError> {
        let Some(node) = self.arena.nodes.get_mut(token.0) else {
            return Ok(());
        };
        let before = node.text.chars().count();
        let mut chars = before;
        for c in text.chars() {
            let space = is_space(c);
            if space && (node.text.is_empty() || node.text.ends_with(' ')) {
                continue;
            }
            chars += 1;
            // checked as it grows, so that a long text costs no more than the limit
            if chars > MAX_TOKEN_CHARS {
                break;
            }
            node.text.push(if space { ' ' } else { c });
        }
        self.arena.count_text(chars - before, chars)
    }

    /// The end of the element started last.
    pub fn end(&mut self) -> Result<(), ReadError> {
        let open = self.open.pop().ok_or(ReadError::Unbalanced)?;
        let (id, levels, fenced) = match open {
            Open::Node { id, levels, fenced, .. } => (id, levels, fenced),
            Open::InToken { .. } | Open::Skipped => {
                self.depth = self.depth.saturating_sub(1);
                return Ok(());
            }
        };
        self.depth = self.depth.saturating_sub(levels);
        let element = self.arena.get(id).map(|n| n.element);
        if element.is_some_and(Element::is_token) {
            trim_end(self.arena.get_mut(id));
        }
        if fenced {
            legacy::expand_mfenced(&mut self.arena, id)?;
        }
        match element {
            Some(Element::Mtr | Element::Mlabeledtr) => legacy::infer_cells(&mut self.arena, id)?,
            Some(Element::Munder | Element::Mover | Element::Munderover) => legacy::script_accents(&mut self.arena, id),
            Some(Element::Mtable) => {
                legacy::infer_rows(&mut self.arena, id)?;
                if cells(&self.arena, id) > MAX_CELLS {
                    return Err(ReadError::TooManyCells);
                }
            }
            Some(Element::Math) if self.open.is_empty() => {
                if let Some(root) = self.arena.get_mut(id) {
                    legacy::math_mode(root);
                }
                self.done = true;
            }
            _ => {}
        }
        Ok(())
    }

    /// The tree, once the `math` element has ended.
    pub fn finish(self) -> Result<Math, ReadError> {
        if !self.done {
            return Err(if self.arena.nodes.is_empty() {
                ReadError::NotMath
            } else {
                ReadError::Unbalanced
            });
        }
        let math = Math {
            nodes: self.arena.nodes,
        };
        // the rewriting may add levels the markup had not (a table's inferred rows and cells)
        if math.depth() > MAX_DEPTH {
            return Err(ReadError::TooDeep);
        }
        Ok(math)
    }
}

/// White space as MathML means it (MathML 3 and 4, 2.1.7, after XML): space, tab, line feed, carriage return. Not the other
/// spaces of Unicode: a no-break space (U+00A0) is how a book keeps a space at the edge of a token, and it is kept.
pub fn is_space(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\n' | '\r')
}

fn trim_end(node: Option<&mut Node>) {
    if let Some(node) = node {
        let kept = node.text.trim_end_matches(is_space).len();
        node.text.truncate(kept);
    }
}

/// The cells of table `id` as the layout will place them: the larger of its grid (rows, including those its row spans reach,
/// times its widest row's columns) and the sum of the area each cell covers. In `u64`: spans are at most 1 000 each, cells at
/// most [`MAX_NODES`], so no product overflows.
fn cells(arena: &Arena, id: NodeId) -> u64 {
    let rows = arena.get(id).map_or(&[][..], |n| n.children.as_slice());
    let (mut height, mut width, mut area) = (rows.len() as u64, 0u64, 0u64);
    for (i, row) in rows.iter().enumerate() {
        let mut columns = 0u64;
        for cell in arena.get(*row).map_or(&[][..], |n| n.children.as_slice()) {
            let span = |attr| match arena.get(*cell).and_then(|c| c.attrs.get(attr)) {
                Some(Value::Span(n)) => u64::from(*n),
                _ => 1,
            };
            let (columnspan, rowspan) = (span(Attr::ColumnSpan), span(Attr::RowSpan));
            // a rowspan of 0 reaches the last row (HTML)
            let rowspan = if rowspan == 0 { (rows.len() - i) as u64 } else { rowspan };
            columns += columnspan;
            height = height.max(i as u64 + rowspan);
            area += columnspan * rowspan;
        }
        width = width.max(columns);
    }
    (height * width).max(area)
}

#[cfg(test)]
mod tests;
