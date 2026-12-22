//! Layout: a [`crate::read::Math`] tree and the math font ([`crate::font::MathFont`]) into a [`Drawing`], by the algorithms of
//! MathML Core (section 3, one module per element family), with the style it computes ([`crate::style`]). It knows nothing of
//! EPUB or of any page: it gets the tree, the font and a size, and gives glyphs and rules in em with the box's width, ascent and
//! descent.
//!
//! What is laid out (math/ARCHITECTURE.md, "Plan", steps 2 to 6): the tokens (`mi`, `mn`, `mo`, `mtext`, `ms`),
//! `mspace`, `mrow` and the elements laid out as it (`mstyle`, `merror`, `mphantom`, `semantics`, `maction`, `mprescripts`,
//! `none`, unknown elements, alignment marks), `mfrac`, `msqrt`, `mroot`, `msub`, `msup`, `msubsup`, `mmultiscripts`,
//! `mpadded`, `mtable` with its rows, cells and `mlabeledtr` (step 5, `table`); the spacing of operators from the dictionary
//! ([`crate::operator`]), `largeop` in display style, stretchy operators made as tall as what is beside them in a row
//! (step 3, `stretch` and `row`: MathML Core 3.3.1.1, 3.2.4.3, 5.3), and `munder`, `mover`, `munderover` with accents,
//! `movablelimits` and operators stretched along the inline axis (step 4, `underover`), and `menclose` with its notations
//! (step 6, `enclose`).
//!
//! Every box is laid out by recursion over the tree, whose depth the reader bounded ([`crate::limits::MAX_DEPTH`]); the glyphs
//! of a formula and its size are bounded here ([`crate::limits::MAX_GLYPHS`], [`crate::limits::MAX_EXTENT_EM`]).
//! math/docs/layout.md has the decisions, the places where an implementation or the specification's text disagree, and the
//! measurements.

mod enclose;
mod fraction;
mod padded;
mod radical;
mod row;
mod scripts;
mod stretch;
mod table;
mod token;
mod underover;

#[cfg(test)]
mod enclose_tests;
#[cfg(test)]
mod fallback_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod typography_tests;

use std::fmt;

use crate::font::{Constants, GlyphId, MathFont};
use crate::limits::{MAX_EXTENT_EM, MAX_GLYPHS};
use crate::output::drawing::{Drawing, Item, Stretches};
use crate::read::{Attr, Element, Length, Math, Node, NodeId, Unit, Value};
use crate::style::{self, Place, Style};

/// Why a formula was not laid out; the caller shows its linear text instead.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LayoutError {
    /// A character the math font has no glyph for.
    MissingGlyph(char),
    /// More than [`MAX_GLYPHS`] glyphs.
    TooManyGlyphs,
    /// Wider, taller or deeper than [`MAX_EXTENT_EM`].
    TooLarge,
    /// A font that cannot be used (no units per em, or no MATH table).
    BadFont,
}

impl fmt::Display for LayoutError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingGlyph(c) => write!(f, "no glyph for U+{:04X}", u32::from(*c)),
            Self::TooManyGlyphs => f.write_str("too many glyphs"),
            Self::TooLarge => f.write_str("too large"),
            Self::BadFont => f.write_str("a font with no MATH table"),
        }
    }
}

impl std::error::Error for LayoutError {}

/// Lays `math` out with `font` at `size` CSS pixels (the font size of the text round it: lengths in pixels and points, and the
/// one-pixel padding of `mfrac`, are measured against it). The `math` element is a block (`display="block"`: `math-style:
/// normal`) or inline as its `display` says.
pub fn layout(math: &Math, font: &dyn MathFont, size: f32) -> Result<Drawing, LayoutError> {
    if !font.has_math() {
        return Err(LayoutError::BadFont);
    }
    let constants = Constants::read(font).ok_or(LayoutError::BadFont)?;
    let root = math.root();
    let node = math.node(root).ok_or(LayoutError::BadFont)?;
    let size = if size.is_finite() && size > 0.0 { size } else { 16.0 };
    let block = math.display() == crate::read::Display::Block;
    let mut layout = Layout {
        math,
        font,
        constants,
        upem: f32::from(font.units_per_em()),
        size,
        glyphs: 0,
        siblings: std::cell::RefCell::new(std::collections::HashMap::new()),
        stretches: Stretches::default(),
    };
    let style = style::root(node, block, size, &constants);
    let laid = layout.node(root, &style, None)?;
    let extent = laid.width.abs().max(laid.ascent.abs()).max(laid.descent.abs());
    // NaN is no extent either
    if extent.is_nan() || extent > MAX_EXTENT_EM {
        return Err(LayoutError::TooLarge);
    }
    Ok(Drawing {
        width: laid.width,
        ascent: laid.ascent,
        descent: laid.descent,
        items: laid.items,
        stretches: layout.stretches,
    })
}

/// A box laid out (MathML Core 3.1.1): its inline size, line-ascent and line-descent, its ink line-ascent and ink
/// line-descent, its italic correction, and what it paints, placed from its left edge on its baseline (y down, in em of the
/// formula's size).
#[derive(Debug, Clone, Default)]
pub(crate) struct Laid {
    pub width: f32,
    pub ascent: f32,
    pub descent: f32,
    pub ink_ascent: f32,
    pub ink_descent: f32,
    pub italic: f32,
    pub items: Vec<Item>,
    /// Where the row's own `maligngroup` children stand (x from its left edge): a table aligns the groups they start in
    /// (MathML 3, 3.5.5). Empty for anything but a row that has them.
    pub marks: Vec<f32>,
    /// Where along its width an accent over it is centred (MathML Core 3.1.1, "top accent attachment"): a single glyph's
    /// from the MATH table, a row of one child its child's; `None` for half the width.
    pub top_accent: Option<f32>,
    /// The one glyph the box is, with its size (a token of one character, or a row of one such at its start): what the math
    /// kern of scripts (`scripts`), the dotless base and the flattened accent (`underover`) look at; `None` for anything else.
    pub glyph: Option<(GlyphId, f32)>,
}

impl Laid {
    /// An empty box with these metrics, its ink the same as its line metrics.
    pub fn sized(width: f32, ascent: f32, descent: f32) -> Self {
        Self {
            width,
            ascent,
            descent,
            ink_ascent: ascent,
            ink_descent: descent,
            ..Self::default()
        }
    }

    /// Paints `child` with its left edge at `x` and its baseline raised by `shift` (lowered when negative).
    pub fn put(&mut self, child: Laid, x: f32, shift: f32) {
        self.items
            .extend(child.items.into_iter().map(|item| item.moved(x, -shift)));
    }
}

/// The layout of one formula: the tree, the font and its constants, the size in pixels, and the glyphs drawn so far.
pub(crate) struct Layout<'a> {
    pub math: &'a Math,
    pub font: &'a dyn MathFont,
    pub constants: Constants,
    pub upem: f32,
    pub size: f32,
    pub glyphs: usize,
    /// What the children of a node are, as an operator's form and a script's style ask of them, found once per node
    /// ([`Layout::siblings`]): asked child by child, a row of thousands of operators took a second.
    pub siblings: std::cell::RefCell<std::collections::HashMap<usize, Siblings>>,
    /// How the formula's stretchy glyphs were made.
    pub stretches: Stretches,
}

/// A stretch size constraint (MathML Core 3.1.1), in em of the formula's size.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Stretch {
    /// A block stretch size constraint: the ink line-ascent and ink line-descent an embellished operator stretched along the
    /// block axis should cover.
    Block { ascent: f32, descent: f32 },
    /// An inline stretch size constraint: the inline size an embellished operator stretched along the inline axis should
    /// cover (`munder`, `mover`, `munderover`, 3.4.2.2).
    Inline(f32),
}

/// What a node's children are, for the form of an operator among them (3.2.4.2) and the style of an `mmultiscripts`' scripts.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Siblings {
    /// The first and last in-flow child that is not space-like, when there are at least two such.
    pub ends: Option<(NodeId, NodeId)>,
    /// The index of the first `mprescripts` among all the children.
    pub prescripts: Option<usize>,
}

/// A node's parent and its index there, for the form of an operator (3.2.4.2).
pub(crate) type Parent = Option<(NodeId, usize)>;

/// What [`Layout::get`] gives for an index from another tree (never met: the tree made its own indices).
static EMPTY: std::sync::OnceLock<Node> = std::sync::OnceLock::new();

impl Layout<'_> {
    /// The node `id`.
    pub fn get(&self, id: NodeId) -> &Node {
        self.math
            .node(id)
            .unwrap_or_else(|| EMPTY.get_or_init(|| Node::new(Element::Mrow)))
    }

    /// The children of `id` that are laid out (in flow): all of them, but only the selected one of `maction` (MathML 3, 3.7.1,
    /// `selection`; MathML Core shows the first) and the first of `semantics` (the reader kept no other).
    pub fn in_flow(&self, id: NodeId) -> Vec<NodeId> {
        let node = self.get(id);
        match node.element {
            Element::Maction => {
                let selection = match node.attrs.get(Attr::Selection) {
                    Some(Value::Index(n)) => *n as usize,
                    _ => 1,
                };
                let chosen = node.children.get(selection.saturating_sub(1)).or(node.children.first());
                chosen.copied().into_iter().collect()
            }
            Element::Semantics => node.children.first().copied().into_iter().collect(),
            _ => node.children.clone(),
        }
    }

    /// What the children of `parent` are ([`Siblings`]), found once.
    pub fn siblings(&self, parent: NodeId) -> Siblings {
        if let Some(found) = self.siblings.borrow().get(&parent.0) {
            return *found;
        }
        let counted: Vec<NodeId> = self
            .in_flow(parent)
            .into_iter()
            .filter(|&c| !self.space_like(c))
            .collect();
        let ends = match counted.as_slice() {
            [first, .., last] => Some((*first, *last)),
            _ => None,
        };
        let prescripts = self
            .get(parent)
            .children
            .iter()
            .position(|&c| self.get(c).element == Element::Mprescripts);
        let found = Siblings { ends, prescripts };
        self.siblings.borrow_mut().insert(parent.0, found);
        found
    }

    /// The style of the child `child` at `index` of `parent` (whose style is `style`).
    pub fn child_style(&self, style: &Style, parent: NodeId, index: usize, child: NodeId) -> Style {
        let parent_node = self.get(parent);
        let after_prescripts = parent_node.element == Element::Mmultiscripts
            && self.siblings(parent).prescripts.is_some_and(|at| at < index);
        let place = Place {
            parent: parent_node.element,
            index,
            after_prescripts,
            accent: parent_node.attrs.bool(Attr::Accent) == Some(true),
            accent_under: parent_node.attrs.bool(Attr::AccentUnder) == Some(true),
        };
        style::child(style, place, self.get(child), self.size, &self.constants)
    }

    /// Lays out the child `child` at `index` of `parent`.
    pub fn child(&mut self, style: &Style, parent: NodeId, index: usize, child: NodeId) -> Result<Laid, LayoutError> {
        self.child_in(style, parent, index, child, None)
    }

    /// Lays out the child `child` at `index` of `parent` with the stretch size constraint `stretch`.
    pub fn child_in(
        &mut self,
        style: &Style,
        parent: NodeId,
        index: usize,
        child: NodeId,
        stretch: Option<Stretch>,
    ) -> Result<Laid, LayoutError> {
        let child_style = self.child_style(style, parent, index, child);
        self.node_in(child, &child_style, Some((parent, index)), stretch)
    }

    /// Lays out node `id` in style `style`, without a stretch size constraint.
    pub fn node(&mut self, id: NodeId, style: &Style, parent: Parent) -> Result<Laid, LayoutError> {
        self.node_in(id, style, parent, None)
    }

    /// Lays out node `id` in style `style` with the stretch size constraint `stretch`, which only an embellished operator uses
    /// (MathML Core 3.1.1): an `mo` stretches to it; a scripted element and `mfrac` pass it to their first child; a grouping
    /// element and `mpadded` to their one embellished operator (3.3.1.1); every other element ignores it.
    pub fn node_in(
        &mut self,
        id: NodeId,
        style: &Style,
        parent: Parent,
        stretch: Option<Stretch>,
    ) -> Result<Laid, LayoutError> {
        use Element as E;
        let element = self.get(id).element;
        let laid = match element {
            E::Mi | E::Mn | E::Mtext | E::Ms => self.token(id, style)?,
            E::Mo => self.operator(id, style, parent, stretch)?,
            E::Mspace => self.space(id, style),
            E::Mfrac => self.fraction(id, style, stretch)?,
            E::Msqrt => self.sqrt(id, style)?,
            E::Mroot => self.root(id, style)?,
            E::Msub | E::Msup | E::Msubsup => self.scripts(id, style, stretch)?,
            E::Mmultiscripts => self.multiscripts(id, style, stretch)?,
            E::Mpadded => self.padded(id, style, stretch)?,
            E::Merror => self.error(id, style, stretch)?,
            E::Math
            | E::Mrow
            | E::Mstyle
            | E::Mphantom
            | E::Semantics
            | E::Maction
            | E::Mprescripts
            | E::None
            | E::Maligngroup
            | E::Malignmark
            | E::Mglyph
            | E::Unknown => self.row_in(id, style, stretch)?,
            E::Mtable => self.table(id, style)?,
            // a row or cell outside a table (the reader puts every one inside it in place): its content as a row
            E::Mtr | E::Mtd | E::Mlabeledtr => self.row(id, style)?,
            E::Munder | E::Mover | E::Munderover => self.under_over(id, style, stretch)?,
            E::Menclose => self.enclose(id, style)?,
        };
        Ok(self.background(id, style, laid))
    }

    /// `mathbackground` (2.1.5): a rectangle of its colour under the box.
    fn background(&self, id: NodeId, style: &Style, mut laid: Laid) -> Laid {
        let Some(colour) = self
            .get(id)
            .attrs
            .text(Attr::MathBackground)
            .and_then(style::parse_colour)
        else {
            return laid;
        };
        if style.hidden {
            return laid;
        }
        let rule = crate::output::drawing::Rule {
            x: 0.0,
            y: -laid.ascent,
            width: laid.width.max(0.0),
            height: (laid.ascent + laid.descent).max(0.0),
            colour: Some(colour),
        };
        laid.items.insert(0, Item::Rule(rule));
        laid
    }

    /// Counts `n` more glyphs against [`MAX_GLYPHS`].
    pub fn count_glyphs(&mut self, n: usize) -> Result<(), LayoutError> {
        self.glyphs += n;
        if self.glyphs > MAX_GLYPHS {
            return Err(LayoutError::TooManyGlyphs);
        }
        Ok(())
    }

    /// A value of the font in its units, in em of the formula's size for a node of font size `scale`.
    pub fn em(&self, units: f32, scale: f32) -> f32 {
        units / self.upem * scale
    }

    /// One CSS pixel, in em of the formula's size.
    pub fn pixel(&self) -> f32 {
        1.0 / self.size
    }

    /// A length in em of the formula's size, for a node of font size `scale` (MathML Core's `<length>`, with MathML 3's named
    /// spaces read as em): `None` for a percentage, a unitless number other than 0 and the pseudo-units of `mpadded`, which
    /// each caller resolves its own way.
    pub fn length(&self, length: Length, scale: f32) -> Option<f32> {
        let v = length.value;
        match length.unit {
            Unit::Em => Some(v * scale),
            Unit::Ex => Some(v * self.constants.x_height * scale),
            Unit::Percent | Unit::Width | Unit::Height | Unit::Depth => None,
            Unit::Multiple => (v == 0.0).then_some(0.0),
            absolute => absolute.em_at_16px().map(|em| v * em * 16.0 / self.size),
        }
    }
}
