//! The tree of a formula as MathML Core sees it: the elements Core lays out, plus the few MathML 3 ones it does not that a later
//! step lays out itself (`menclose`, `mlabeledtr`, `maligngroup`, `malignmark`). `mfenced` is never here: [`super::legacy`]
//! rewrites it as Core's `mrow` with `mo` fences. Nodes are kept in one vector and refer to each other by index, so the tree
//! is dropped in one piece and walked with no borrowing puzzles.

use super::attr::{Attr, Attrs, Display, Value};

/// A MathML element as it is laid out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(missing_docs)] // each is the element of that name (MathML Core 3; MathML 3 3.1.9 for the legacy ones)
pub enum Element {
    Math,
    Mrow,
    Mi,
    Mn,
    Mo,
    Mtext,
    Ms,
    Mspace,
    Mfrac,
    Msqrt,
    Mroot,
    Msub,
    Msup,
    Msubsup,
    Munder,
    Mover,
    Munderover,
    Mmultiscripts,
    Mprescripts,
    None,
    Mpadded,
    Mphantom,
    Mstyle,
    Merror,
    Maction,
    Semantics,
    Mtable,
    Mtr,
    Mtd,
    Mglyph,
    /// MathML 3: a row with a label (the label is its first `mtd`).
    Mlabeledtr,
    /// MathML 3: notations drawn round the content.
    Menclose,
    /// MathML 3: alignment marks in table cells.
    Maligngroup,
    /// See [`Element::Maligngroup`].
    Malignmark,
    /// A MathML element this crate does not know (or a Content MathML one outside an annotation): laid out as `mrow`, as MathML
    /// Core says of unknown elements.
    Unknown,
}

impl Element {
    /// The element of a local name (`mfenced` and the annotations are the reader's business, not the tree's).
    pub fn from_name(name: &str) -> Self {
        match name {
            "math" => Self::Math,
            "mrow" => Self::Mrow,
            "mi" => Self::Mi,
            "mn" => Self::Mn,
            "mo" => Self::Mo,
            "mtext" => Self::Mtext,
            "ms" => Self::Ms,
            "mspace" => Self::Mspace,
            "mfrac" => Self::Mfrac,
            "msqrt" => Self::Msqrt,
            "mroot" => Self::Mroot,
            "msub" => Self::Msub,
            "msup" => Self::Msup,
            "msubsup" => Self::Msubsup,
            "munder" => Self::Munder,
            "mover" => Self::Mover,
            "munderover" => Self::Munderover,
            "mmultiscripts" => Self::Mmultiscripts,
            "mprescripts" => Self::Mprescripts,
            "none" => Self::None,
            "mpadded" => Self::Mpadded,
            "mphantom" => Self::Mphantom,
            "mstyle" => Self::Mstyle,
            "merror" => Self::Merror,
            "maction" => Self::Maction,
            "semantics" => Self::Semantics,
            "mtable" => Self::Mtable,
            "mtr" => Self::Mtr,
            "mtd" => Self::Mtd,
            "mglyph" => Self::Mglyph,
            "mlabeledtr" => Self::Mlabeledtr,
            "menclose" => Self::Menclose,
            "maligngroup" => Self::Maligngroup,
            "malignmark" => Self::Malignmark,
            _ => Self::Unknown,
        }
    }

    /// A token element (MathML Core 3.2): its content is text.
    pub fn is_token(self) -> bool {
        matches!(self, Self::Mi | Self::Mn | Self::Mo | Self::Mtext | Self::Ms)
    }
}

/// The index of a node in [`Math::nodes`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct NodeId(pub(crate) usize);

/// One element of the tree.
#[derive(Debug, Clone, PartialEq)]
pub struct Node {
    /// What it is.
    pub element: Element,
    /// Its attributes that MathML gives meaning to, parsed and bounded.
    pub attrs: Attrs,
    /// Its child elements, in order.
    pub children: Vec<NodeId>,
    /// A token's text, white space trimmed and collapsed (MathML 3, 2.1.7); empty for other elements.
    pub text: String,
}

impl Node {
    pub(crate) fn new(element: Element) -> Self {
        Self {
            element,
            attrs: Attrs::default(),
            children: Vec::new(),
            text: String::new(),
        }
    }
}

/// A formula read: the tree of one `<math>` element, within every limit of [`crate::limits`].
#[derive(Debug, Clone, PartialEq)]
pub struct Math {
    pub(crate) nodes: Vec<Node>,
}

impl Math {
    /// The `math` element.
    pub fn root(&self) -> NodeId {
        NodeId(0)
    }

    /// A node of the tree; `None` only for an index from another tree.
    pub fn node(&self, id: NodeId) -> Option<&Node> {
        self.nodes.get(id.0)
    }

    /// The children of a node (none for an index from another tree).
    pub fn children(&self, id: NodeId) -> &[NodeId] {
        self.node(id).map_or(&[], |n| n.children.as_slice())
    }

    /// How many nodes the tree has.
    pub fn len(&self) -> usize {
        self.nodes.len()
    }

    /// Whether the tree is empty (never: a tree has its `math` element).
    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }

    /// How the formula is placed (`display`).
    pub fn display(&self) -> Display {
        match self.node(self.root()).and_then(|n| n.attrs.get(Attr::Display)) {
            Some(Value::Display(display)) => *display,
            _ => Display::Inline,
        }
    }

    /// The formula's `alttext`, when it is a real description: not empty and not a placeholder a converter writes when it has
    /// none ([`PLACEHOLDER_ALTTEXTS`]).
    pub fn alttext(&self) -> Option<&str> {
        let text = self.node(self.root())?.attrs.text(Attr::AltText)?;
        real_alttext(text)
    }

    /// How deep the tree nests (the `math` element alone is 1), found without recursion.
    pub fn depth(&self) -> usize {
        let (mut deepest, mut visited) = (0, 0);
        let mut stack = vec![(self.root(), 1)];
        while let Some((id, depth)) = stack.pop() {
            deepest = deepest.max(depth);
            // the reader makes no node a child twice; the bound would stop a tree that did from looping
            visited += 1;
            if visited > self.nodes.len() {
                break;
            }
            stack.extend(self.children(id).iter().map(|&c| (c, depth + 1)));
        }
        deepest
    }
}

/// `alttext` values written by converters that had no description to give, compared without case or surrounding space. Each
/// was seen in a book: "Alternative text not available" on all 10 281 formulas of the IDPF sample `linear-algebra.epub`.
pub const PLACEHOLDER_ALTTEXTS: [&str; 1] = ["alternative text not available"];

/// `text` trimmed, when it is a real description (see [`Math::alttext`]).
pub fn real_alttext(text: &str) -> Option<&str> {
    let text = text.trim();
    let placeholder = PLACEHOLDER_ALTTEXTS.iter().any(|p| p.eq_ignore_ascii_case(text));
    (!text.is_empty() && !placeholder).then_some(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn alttext_placeholders() {
        assert_eq!(real_alttext("  Alternative text not available "), None);
        assert_eq!(real_alttext(""), None);
        assert_eq!(real_alttext("   "), None);
        assert_eq!(real_alttext(" x squared "), Some("x squared"));
    }

    #[test]
    fn names() {
        assert_eq!(Element::from_name("mfrac"), Element::Mfrac);
        assert_eq!(Element::from_name("apply"), Element::Unknown);
        assert!(Element::Mo.is_token() && !Element::Mrow.is_token());
    }
}
