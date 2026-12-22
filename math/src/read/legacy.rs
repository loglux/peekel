//! The MathML 3 markup that MathML Core dropped, rewritten into what Core lays out while the tree is built. EPUB 3.3 makes MathML
//! 3 the books' language and EPUB RS 3.3 (6.1.2.2) asks a reading system to accept all of its presentation markup; Core is what
//! we lay out. So the versions differ here, in the input, and nowhere after.
//!
//! What is rewritten (MathML 3.0 Second Edition, the section of each beside it):
//! - `mfenced` (3.3.8): an `mrow` of `mo` fences and separators round its children ([`expand_mfenced`]).
//! - `mathvariant` on `mstyle` (3.3.4): inherited by the tokens inside that give none ([`inherit_variant`]); Core does not
//!   inherit it.
//! - `mathsize="small|normal|big"` (3.2.2) and `linethickness="thin|medium|thick"` (3.3.2): as percentages ([`attribute`]).
//! - a table's rows and cells left out (3.5.1, 3.5.2: "inferred"): an `mtr` and `mtd` round a child that is neither
//!   ([`infer_rows`], [`infer_cells`]).
//! - `mode="display"` on `math` (2.2.1, deprecated): `display="block"` ([`math_mode`]).
//! - the defaults of `accent` and `accentunder` (3.4.4.2, 3.4.5.2, 3.4.6.2) from the script that is an operator
//!   ([`script_accents`]); Core takes them from the attributes only.
//!
//! Not yet: the other attributes `mstyle` passes down in MathML 3 (any attribute of the elements inside, `linethickness` of
//! the fractions in it, ...), to come with the layout of what they change (math/ARCHITECTURE.md, "Plan").

use std::borrow::Cow;

use super::attr::{Attr, Form, MathVariant, Value};
use super::tree::{Element, Node, NodeId};
use super::{Arena, ReadError};

/// An attribute's value with MathML 3's names for sizes as percentages, so that [`super::attr`] reads them as lengths.
/// `mathsize`: MathML 3 leaves the sizes of `small` and `big` open; `small` is 80 % as MathML 4's own example style sheet
/// gives it (7.4.4), `big` 120 %, the step CSS 2.1 (15.7) suggests between font sizes. `linethickness`: `thin` and `thick`
/// are also left open ("thinner/thicker than the default"); half and twice the default are our choice.
pub fn attribute<'v>(name: &str, value: &'v str) -> Cow<'v, str> {
    let named = match (name, value.trim().to_ascii_lowercase().as_str()) {
        ("mathsize", "small") => "80%",
        ("mathsize", "normal") => "100%",
        ("mathsize", "big") => "120%",
        ("linethickness", "thin") => "50%",
        ("linethickness", "medium") => "100%",
        ("linethickness", "thick") => "200%",
        _ => return Cow::Borrowed(value),
    };
    Cow::Borrowed(named)
}

/// MathML 3's inheritance of `mathvariant` from `mstyle`: a token that gives none takes `inherited` (the nearest `mstyle`'s);
/// returns what the elements inside `node` inherit.
pub fn inherit_variant(node: &mut Node, inherited: Option<MathVariant>) -> Option<MathVariant> {
    let own = match node.attrs.get(Attr::MathVariant) {
        Some(Value::Variant(v)) => Some(*v),
        _ => None,
    };
    if node.element.is_token()
        && own.is_none()
        && let Some(variant) = inherited
    {
        node.attrs.set(Attr::MathVariant, Value::Variant(variant));
    }
    if node.element == Element::Mstyle {
        own.or(inherited)
    } else {
        inherited
    }
}

/// `mfenced` (MathML 3, 3.3.8.2), read as an `mrow` that still has its `open`, `close` and `separators`, made what MathML 3
/// says it is the same as: `<mrow><mo fence="true">(</mo> <mrow>a <mo separator="true">,</mo> b</mrow> <mo
/// fence="true">)</mo></mrow>`. `open` is `(` and `close` `)` unless given (an empty one is no fence); `separators` is `,` unless
/// given, its white space is not a separator, an empty one means none, and its last is repeated when it has fewer than the
/// gaps. The inner `mrow` is there only for two children or more.
pub(crate) fn expand_mfenced(arena: &mut Arena, id: NodeId) -> Result<(), ReadError> {
    let Some(node) = arena.get_mut(id) else {
        return Ok(());
    };
    let open = node.attrs.text(Attr::Open).unwrap_or("(").trim().to_owned();
    let close = node.attrs.text(Attr::Close).unwrap_or(")").trim().to_owned();
    let separators: Vec<char> = node
        .attrs
        .text(Attr::Separators)
        .unwrap_or(",")
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect();
    for attr in [Attr::Open, Attr::Close, Attr::Separators] {
        node.attrs.remove(attr);
    }
    let children = std::mem::take(&mut node.children);

    let mut row = Vec::with_capacity(3);
    if !open.is_empty() {
        row.push(fence(arena, &open, Form::Prefix)?);
    }
    match children.len() {
        0 => {}
        1 => row.extend(children),
        n => {
            let mut inner = Vec::with_capacity(2 * n);
            for (i, child) in children.into_iter().enumerate() {
                if i > 0
                    && let Some(&c) = separators.get(i - 1).or(separators.last())
                {
                    arena.count_text(1, 1)?;
                    let mut mo = Node::new(Element::Mo);
                    mo.text.push(c);
                    mo.attrs.set(Attr::Separator, Value::Bool(true));
                    inner.push(arena.add(mo)?);
                }
                inner.push(child);
            }
            row.push(arena.wrap(Element::Mrow, inner)?);
        }
    }
    if !close.is_empty() {
        row.push(fence(arena, &close, Form::Postfix)?);
    }
    if let Some(node) = arena.get_mut(id) {
        node.children = row;
    }
    Ok(())
}

/// An `mo` fence of `text`, counted against the limits of text as a token of the markup is.
fn fence(arena: &mut Arena, text: &str, form: Form) -> Result<NodeId, ReadError> {
    let chars = text.chars().count();
    arena.count_text(chars, chars)?;
    let mut mo = Node::new(Element::Mo);
    mo.text.push_str(text);
    mo.attrs.set(Attr::Fence, Value::Bool(true));
    mo.attrs.set(Attr::Form, Value::Form(form));
    arena.add(mo)
}

/// A row's children that are not cells, each put in an `mtd` of its own (MathML 3, 3.5.2.1: "an mtd is inferred").
pub(crate) fn infer_cells(arena: &mut Arena, row: NodeId) -> Result<(), ReadError> {
    let children = arena.get(row).map(|n| n.children.clone()).unwrap_or_default();
    let mut cells = Vec::with_capacity(children.len());
    for child in children {
        let element = arena.get(child).map(|n| n.element);
        cells.push(if element == Some(Element::Mtd) {
            child
        } else {
            arena.wrap(Element::Mtd, vec![child])?
        });
    }
    if let Some(node) = arena.get_mut(row) {
        node.children = cells;
    }
    Ok(())
}

/// A table's children that are not rows, each put in an `mtr` (and an `mtd` when it is not one) of its own (MathML 3, 3.5.1.1).
pub(crate) fn infer_rows(arena: &mut Arena, table: NodeId) -> Result<(), ReadError> {
    let children = arena.get(table).map(|n| n.children.clone()).unwrap_or_default();
    let mut rows = Vec::with_capacity(children.len());
    for child in children {
        let element = arena.get(child).map(|n| n.element);
        rows.push(match element {
            Some(Element::Mtr | Element::Mlabeledtr) => child,
            Some(Element::Mtd) => arena.wrap(Element::Mtr, vec![child])?,
            _ => {
                let cell = arena.wrap(Element::Mtd, vec![child])?;
                arena.wrap(Element::Mtr, vec![cell])?
            }
        });
    }
    if let Some(node) = arena.get_mut(table) {
        node.children = rows;
    }
    Ok(())
}

/// MathML 3's `mode="display"` on `math` (deprecated, 2.2.1) as `display="block"` when `display` is not given.
pub fn math_mode(math: &mut Node) {
    if let Some(Value::Display(mode)) = math.attrs.get(Attr::Mode).cloned() {
        math.attrs.remove(Attr::Mode);
        if math.attrs.get(Attr::Display).is_none() {
            math.attrs.set(Attr::Display, Value::Display(mode));
        }
    }
}

/// The characters MathML 3's operator dictionary (Appendix C) gives the `accent` property, as ranges: 195 characters, among them
/// the spacing accents (`^`, `~`, `¨`, `¯`, `ˆ`, `˜`, ...), U+0302 and U+0311, the primes, `‾`, the horizontal arrows and the
/// horizontal brackets and braces (`⎴`, `⏞`, `⏟`, ...). Taken from the Recommendation's table by a script that reads it
/// (math/docs/underover.md); `^` and `_` are accents only as postfix operators there, which is the form of a script (MathML
/// Core 3.2.4.2).
///
/// This software includes material copied from or derived from Mathematical Markup Language (MathML) Version 3.0 2nd Edition
/// (https://www.w3.org/TR/2014/REC-MathML3-20140410/), Appendix C. Copyright (c) 2014 World Wide Web Consortium (W3C). Used
/// under the W3C Software and Document License (https://www.w3.org/copyright/software-license-2023/); the notice is in
/// `THIRD-PARTY-LICENSES.txt` (`tools/third-party.py`).
#[rustfmt::skip]
const DICTIONARY_ACCENTS: [(u32, u32); 67] = [
    (0x0022, 0x0022), (0x0027, 0x0027), (0x005E, 0x0060), (0x007E, 0x007E), (0x00A8, 0x00A8), (0x00AA, 0x00AA),
    (0x00AF, 0x00AF), (0x00B2, 0x00B4), (0x00B8, 0x00BA), (0x02C6, 0x02C7), (0x02C9, 0x02CB), (0x02CD, 0x02CD),
    (0x02D8, 0x02DA), (0x02DC, 0x02DD), (0x02F7, 0x02F7), (0x0302, 0x0302), (0x0311, 0x0311), (0x201A, 0x201B),
    (0x201E, 0x201F), (0x2033, 0x2037), (0x203E, 0x203E), (0x2057, 0x2057), (0x20DB, 0x20DC), (0x2190, 0x2190),
    (0x2192, 0x2192), (0x2194, 0x2194), (0x219A, 0x21A0), (0x21A2, 0x21A4), (0x21A6, 0x21A6), (0x21A9, 0x21AE),
    (0x21B6, 0x21B7), (0x21B9, 0x21B9), (0x21BC, 0x21BD), (0x21C0, 0x21C1), (0x21C4, 0x21C4), (0x21C6, 0x21C7),
    (0x21C9, 0x21C9), (0x21CB, 0x21D0), (0x21D2, 0x21D2), (0x21D4, 0x21D4), (0x21DA, 0x21DD), (0x21E0, 0x21E0),
    (0x21E2, 0x21E2), (0x21E4, 0x21E6), (0x21E8, 0x21E8), (0x21F0, 0x21F0), (0x21F4, 0x21F4), (0x21F6, 0x21FF),
    (0x23B4, 0x23B5), (0x23DC, 0x23E1), (0x27F5, 0x27FF), (0x2900, 0x2907), (0x290C, 0x2911), (0x2914, 0x2920),
    (0x2933, 0x2933), (0x293A, 0x293D), (0x2942, 0x2948), (0x294A, 0x294B), (0x294E, 0x294E), (0x2950, 0x2950),
    (0x2952, 0x2953), (0x295A, 0x295B), (0x295E, 0x295F), (0x2962, 0x2962), (0x2964, 0x2964), (0x2966, 0x296D),
    (0x2970, 0x297D),
];

/// Whether an `mo` of `text` with no `accent` attribute is an accent by default: one character that MathML 3's dictionary
/// makes one ([`DICTIONARY_ACCENTS`]), or a combining mark (U+0300 to U+036F, U+1DC0 to U+1DFF, U+20D0 to U+20FF, U+FE20 to
/// U+FE2F). The marks are our choice: MathML 3's table lists only U+0302, U+0311, U+20DB and U+20DC of them, and Springer's
/// converter writes `\bar`, `\dot`, `\ddot` and `\breve` as U+0304, U+0307, U+0308 and U+0306 over a base with no `accent`
/// (Introduction to Dark Matter 103 times, Statistical Foundations of Actuarial Learning 108: math/docs/underover.md); a
/// combining mark is an accent by what it is.
pub fn accent_by_default(text: &str) -> bool {
    let mut chars = text.chars();
    let (Some(c), None) = (chars.next(), chars.next()) else {
        return false;
    };
    let c = u32::from(c);
    let mark = matches!(c, 0x0300..=0x036F | 0x1DC0..=0x1DFF | 0x20D0..=0x20FF | 0xFE20..=0xFE2F);
    mark || DICTIONARY_ACCENTS
        .iter()
        .any(|&(first, last)| (first..=last).contains(&c))
}

/// MathML 3's defaults of `accent` and `accentunder` (3.4.4.2, 3.4.5.2, 3.4.6.2), which MathML Core dropped (its scripts are
/// accents only when the attribute says so): when `munder`, `mover` or `munderover` does not give one, a script that is an
/// embellished operator makes it what its core `mo` is, that `mo`'s own `accent` attribute or else the operator dictionary's
/// ([`accent_by_default`]). Written as the attribute, so that the layout reads Core.
pub(crate) fn script_accents(arena: &mut Arena, id: NodeId) {
    let Some(node) = arena.get(id) else {
        return;
    };
    let (under, over) = match node.element {
        Element::Munder => (node.children.get(1), None),
        Element::Mover => (None, node.children.get(1)),
        Element::Munderover => (node.children.get(1), node.children.get(2)),
        _ => return,
    };
    let default = |attr: Attr, script: Option<&NodeId>| {
        node.attrs.get(attr).is_none() && script.is_some_and(|&s| operator_accent(arena, s))
    };
    let (accent_under, accent) = (default(Attr::AccentUnder, under), default(Attr::Accent, over));
    if let Some(node) = arena.get_mut(id) {
        if accent_under {
            node.attrs.set(Attr::AccentUnder, Value::Bool(true));
        }
        if accent {
            node.attrs.set(Attr::Accent, Value::Bool(true));
        }
    }
}

/// Whether `id` is an embellished operator whose core `mo` is an accent (MathML 3, 3.2.5.2: its `accent` attribute, else the
/// dictionary's). The core is found as MathML Core 3.2.4.1 finds it: an `mo`; the first child of a scripted element or
/// `mfrac`; the one child of a grouping element or `mpadded` that is not space-like (`mtext`, `mspace`).
fn operator_accent(arena: &Arena, mut id: NodeId) -> bool {
    use Element as E;
    // the walk goes down the tree, which is no deeper than MAX_DEPTH
    for _ in 0..crate::limits::MAX_DEPTH {
        let Some(node) = arena.get(id) else {
            return false;
        };
        let next = match node.element {
            E::Mo => {
                return node
                    .attrs
                    .bool(Attr::Accent)
                    .unwrap_or_else(|| accent_by_default(&node.text));
            }
            E::Msub | E::Msup | E::Msubsup | E::Munder | E::Mover | E::Munderover | E::Mmultiscripts | E::Mfrac => {
                node.children.first().copied()
            }
            E::Mrow | E::Mstyle | E::Mpadded | E::Mphantom | E::Merror | E::Semantics | E::Maction | E::Unknown => {
                let mut others = node
                    .children
                    .iter()
                    .copied()
                    .filter(|&c| !matches!(arena.get(c).map(|n| n.element), Some(E::Mtext | E::Mspace)));
                match (others.next(), others.next()) {
                    (Some(only), None) => Some(only),
                    _ => None,
                }
            }
            _ => None,
        };
        match next {
            Some(child) => id = child,
            None => return false,
        }
    }
    false
}
