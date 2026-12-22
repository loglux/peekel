//! Tokens (MathML Core 3.2): `mtext`, `mi`, `mn`, `ms` laid out as text (3.2.1.1), `mo` the same unless it is stretched along the
//! block axis or a large operator in display style (3.2.4.3, with `stretch`), and `mspace` (3.2.5).
//!
//! A run of two characters or more is shaped by the font ([`crate::font::MathFont::shape`]: kerning, ligatures, marks, as a
//! browser shapes a token's text); one character, or a run the font does not shape, is set from its `cmap` and advance. In a
//! script every glyph takes the font's script-style form (`ssty`, of script level 1 or 2). math/docs/typography.md. A
//! character the font lacks refuses the formula ([`LayoutError::MissingGlyph`]), except white space and the invisible
//! operators, which take their width from Unicode.

use super::{Laid, Layout, LayoutError, Parent, Stretch};
use crate::font::{Axis, GlyphForm, GlyphId};
use crate::operator::{self, Properties};
use crate::output::drawing::{Glyph, Item};
use crate::read::{Attr, Element, Form, MathVariant, NodeId, Unit, Value};
use crate::style::Style;
use crate::variant;

/// The width of a space character the font has no glyph for, in em (Unicode's own description of each), `None` for a
/// character that is not a space.
fn space_width(c: char) -> Option<f32> {
    Some(match c {
        ' ' | '\u{00A0}' => 0.25,
        '\u{2000}' | '\u{2002}' => 0.5,
        '\u{2001}' | '\u{2003}' => 1.0,
        '\u{2004}' => 1.0 / 3.0,
        '\u{2005}' => 0.25,
        '\u{2006}' => 1.0 / 6.0,
        '\u{2007}' => 0.5,
        '\u{2008}' => 0.25,
        '\u{2009}' => 0.2,
        '\u{200A}' => 0.1,
        '\u{202F}' => 0.2,
        '\u{205F}' => 4.0 / 18.0,
        '\u{3000}' => 1.0,
        // zero width: joiners, the invisible operators (function application, times, separator, plus), the word joiner
        '\u{200B}'..='\u{200D}' | '\u{2060}'..='\u{2064}' | '\u{FEFF}' => 0.0,
        _ => return None,
    })
}

impl Layout<'_> {
    /// The `mathvariant` a token's text is set in (MathML Core 4.2 and 3.2.2): an `mi` of one character is italic unless it says
    /// `normal`; any token's `mathvariant` (MathML 3, 3.2.2, legacy) is applied; `None` for no change.
    fn variant_of(&self, id: NodeId) -> Option<MathVariant> {
        let node = self.get(id);
        let given = match node.attrs.get(Attr::MathVariant) {
            Some(Value::Variant(v)) => Some(*v),
            _ => None,
        };
        match given {
            Some(MathVariant::Normal) => None,
            Some(v) => Some(v),
            None if node.element == Element::Mi && node.text.chars().count() == 1 => Some(MathVariant::Italic),
            None => None,
        }
    }

    /// A token's text: its characters, with `ms`'s quotes (MathML 3, 3.2.8: `lquote` and `rquote`, `"` by default; Core
    /// dropped them, the books' markup expects them).
    fn token_text(&self, id: NodeId) -> String {
        let node = self.get(id);
        if node.element != Element::Ms {
            return node.text.clone();
        }
        let quote = |attr| node.attrs.text(attr).unwrap_or("\"").to_owned();
        format!("{}{}{}", quote(Attr::LQuote), node.text, quote(Attr::RQuote))
    }

    /// A token laid out as text (3.2.1.1).
    pub fn token(&mut self, id: NodeId, style: &Style) -> Result<Laid, LayoutError> {
        let text = self.token_text(id);
        let variant = self.variant_of(id);
        self.text(&text, variant, style)
    }

    /// `text` set in the math font at the size of `style`, each character in the style of `variant` when the font has it so
    /// (3.2.1.1: the box is the ink box of the text; a single glyph's italic correction from the MATH table).
    pub fn text(&mut self, text: &str, variant: Option<MathVariant>, style: &Style) -> Result<Laid, LayoutError> {
        let scale = style.scale;
        let mut laid = Laid::default();
        let (mut top, mut bottom) = (f32::NEG_INFINITY, f32::INFINITY);
        let mut x = 0.0f32;
        let mut glyphs: Vec<GlyphId> = Vec::new();
        // OpenType's `ssty`: "glyph variants adjusted to be more suitable for use in subscripts and superscripts", the first
        // alternate at script level 1 and the second at 2 and deeper ("currently, only the first two alternates are used")
        let script = u8::try_from(style.depth.clamp(0, 2)).unwrap_or(0);
        let ssty = |g: GlyphId| {
            if script > 0 {
                self.font.form(g, GlyphForm::Script(script)).unwrap_or(g)
            } else {
                g
            }
        };
        // the characters set: each in its mathvariant's style where the font has that
        let set: String = text
            .chars()
            .map(|c| {
                variant
                    .and_then(|v| variant::transform(c, v))
                    .filter(|s| self.font.glyph(*s).is_some())
                    .unwrap_or(c)
            })
            .collect();
        // a character the math font lacks (not white space, which needs no glyph): the whole token in another font
        if let Some(missing) = set
            .chars()
            .find(|c| self.font.glyph(*c).is_none() && space_width(*c).is_none())
        {
            return self.text_elsewhere(&set, missing, style);
        }
        // a run of two characters or more shaped by the font, as a browser shapes it (kerning, ligatures, marks); a glyph's
        // script form takes its place with the difference of their advances
        let run = if set.chars().nth(1).is_some() {
            self.font.shape(&set)
        } else {
            None
        };
        // each glyph and where its origin is (y down)
        let mut placed: Vec<(GlyphId, f32, f32)> = Vec::new();
        if let Some(run) = run {
            for shaped in run {
                let glyph = ssty(shaped.glyph);
                let advance = shaped.advance + self.font.advance(glyph) - self.font.advance(shaped.glyph);
                let (dx, dy) = (self.em(shaped.x_offset, scale), self.em(shaped.y_offset, scale));
                placed.push((glyph, x + dx, -dy));
                x += self.em(advance, scale);
            }
        } else {
            for c in set.chars() {
                let Some(glyph) = self.font.glyph(c).map(ssty) else {
                    match space_width(c) {
                        Some(width) => {
                            x += width * scale;
                            continue;
                        }
                        None => return Err(LayoutError::MissingGlyph(c)),
                    }
                };
                placed.push((glyph, x, 0.0));
                x += self.em(self.font.advance(glyph), scale);
            }
        }
        for (glyph, gx, gy) in placed {
            self.count_glyphs(1)?;
            if let Some(b) = self.font.bounds(glyph) {
                top = top.max(self.em(b.y_max, scale) - gy);
                bottom = bottom.min(self.em(b.y_min, scale) - gy);
            }
            if !style.hidden {
                laid.items.push(Item::Glyph(Glyph {
                    id: glyph,
                    font: 0,
                    x: gx,
                    y: gy,
                    scale,
                    colour: style.colour,
                }));
            }
            glyphs.push(glyph);
        }
        laid.width = x;
        if top.is_finite() && bottom.is_finite() {
            laid.ink_ascent = top;
            laid.ink_descent = -bottom;
        }
        laid.ascent = laid.ink_ascent;
        laid.descent = laid.ink_descent;
        if let [glyph] = glyphs.as_slice() {
            laid.italic = self.font.italic_correction(*glyph).map_or(0.0, |i| self.em(i, scale));
            laid.top_accent = self.font.top_accent_attachment(*glyph).map(|a| self.em(a, scale));
            laid.glyph = Some((*glyph, scale));
        }
        Ok(laid)
    }

    /// `text` (a token's, `missing` a character of it the math font lacks) set whole in the font the caller gives for it
    /// ([`crate::font::MathFont::fallback`]: its own order of fonts for text), shaped when the font shapes it, at the size of
    /// `style`; the box is the ink box, with no italic correction, attachment or script form (those are the math font's).
    /// [`LayoutError::MissingGlyph`] when there is no such font, or when it lacks a character too.
    fn text_elsewhere(&mut self, text: &str, missing: char, style: &Style) -> Result<Laid, LayoutError> {
        let math_font = self.font;
        let Some((key, font)) = math_font.fallback(text).filter(|(key, _)| *key > 0) else {
            return Err(LayoutError::MissingGlyph(missing));
        };
        let upem = f32::from(font.units_per_em());
        if upem < 1.0 {
            return Err(LayoutError::MissingGlyph(missing));
        }
        let scale = style.scale;
        let em = |v: f32| v / upem * scale;
        let mut placed: Vec<(GlyphId, f32, f32)> = Vec::new();
        let mut x = 0.0f32;
        match font.shape(text) {
            Some(run) => {
                for shaped in run {
                    placed.push((shaped.glyph, x + em(shaped.x_offset), -em(shaped.y_offset)));
                    x += em(shaped.advance);
                }
            }
            None => {
                for c in text.chars() {
                    match font.glyph(c) {
                        Some(glyph) => {
                            placed.push((glyph, x, 0.0));
                            x += em(font.advance(glyph));
                        }
                        None => match space_width(c) {
                            Some(width) => x += width * scale,
                            None => return Err(LayoutError::MissingGlyph(c)),
                        },
                    }
                }
            }
        }
        let mut laid = Laid::default();
        let (mut top, mut bottom) = (f32::NEG_INFINITY, f32::INFINITY);
        for (glyph, gx, gy) in placed {
            self.count_glyphs(1)?;
            if let Some(b) = font.bounds(glyph) {
                top = top.max(em(b.y_max) - gy);
                bottom = bottom.min(em(b.y_min) - gy);
            }
            if !style.hidden {
                laid.items.push(Item::Glyph(Glyph {
                    id: glyph,
                    font: key,
                    x: gx,
                    y: gy,
                    scale,
                    colour: style.colour,
                }));
            }
        }
        laid.width = x;
        if top.is_finite() && bottom.is_finite() {
            laid.ink_ascent = top;
            laid.ink_descent = -bottom;
        }
        laid.ascent = laid.ink_ascent;
        laid.descent = laid.ink_descent;
        Ok(laid)
    }

    /// `mspace` (3.2.5): `width`, `height` (line-ascent) and `depth` (line-descent), each a length that is not a percentage;
    /// negative height and depth are 0.
    pub fn space(&self, id: NodeId, style: &Style) -> Laid {
        let node = self.get(id);
        let get = |attr| node.attrs.length(attr).and_then(|l| self.length(l, style.scale));
        let width = get(Attr::Width).unwrap_or(0.0);
        let ascent = get(Attr::Height).unwrap_or(0.0).max(0.0);
        let descent = get(Attr::Depth).unwrap_or(0.0).max(0.0);
        Laid::sized(width, ascent, descent)
    }

    /// The form of the embellished operator `id` (3.2.4.2), as the child at `index` of `parent`, and whether the markup gave
    /// it (`form` on its core operator `core`).
    pub fn form_of(&self, core: NodeId, id: NodeId, parent: Parent) -> (Form, bool) {
        if let Some(Value::Form(form)) = self.get(core).attrs.get(Attr::Form) {
            return (*form, true);
        }
        let Some((parent, index)) = parent else {
            return (Form::Infix, false);
        };
        use Element as E;
        let element = self.get(parent).element;
        match element {
            E::Math
            | E::Mrow
            | E::Mstyle
            | E::Mphantom
            | E::Merror
            | E::Semantics
            | E::Maction
            | E::Mprescripts
            | E::Unknown
            | E::Mpadded
            | E::Msqrt
            // a cell "generates an anonymous mrow box" (3.5.3); a row or cell outside a table is laid out as a row
            | E::Mtd
            | E::Mtr
            | E::Mlabeledtr => {
                // the first and the last of two in-flow children or more that are not space-like
                match self.siblings(parent).ends {
                    Some((first, _)) if first == id => (Form::Prefix, false),
                    Some((_, last)) if last == id => (Form::Postfix, false),
                    _ => (Form::Infix, false),
                }
            }
            E::Msub | E::Msup | E::Msubsup | E::Munder | E::Mover | E::Munderover | E::Mmultiscripts if index > 0 => {
                (Form::Postfix, false)
            }
            _ => (Form::Infix, false),
        }
    }

    /// The properties of the embellished operator `id` whose core is `core` (3.2.4.2): the dictionary's for its text and form,
    /// overridden by the attributes of the core; `lspace` and `rspace` in em of the formula's size at the core's font size
    /// `scale`.
    pub fn properties(&self, core: NodeId, id: NodeId, parent: Parent, scale: f32) -> Properties {
        let (form, explicit) = self.form_of(core, id, parent);
        let node = self.get(core);
        let mut p = operator::lookup(&node.text, form, explicit);
        let space = |attr, default: f32| match node.attrs.length(attr) {
            Some(l) => match l.unit {
                crate::read::Unit::Percent => default * l.value / 100.0 * scale,
                crate::read::Unit::Multiple => default * l.value * scale,
                _ => self.length(l, scale).unwrap_or(default * scale),
            },
            None => default * scale,
        };
        p.lspace = space(Attr::LSpace, p.lspace);
        p.rspace = space(Attr::RSpace, p.rspace);
        if let Some(b) = node.attrs.bool(Attr::LargeOp) {
            p.largeop = b;
        }
        if let Some(b) = node.attrs.bool(Attr::Stretchy) {
            p.stretchy = b;
        }
        if let Some(b) = node.attrs.bool(Attr::Symmetric) {
            p.symmetric = b;
        }
        if let Some(b) = node.attrs.bool(Attr::MovableLimits) {
            p.movablelimits = b;
        }
        p
    }

    /// `minsize` or `maxsize` of the operator `id` in em at the font size `scale` (3.2.4.3): a percentage of `height`, the height
    /// of its glyph unstretched, as is a unitless number (MathML 3, 3.2.5.2.1: "a multiple of the reference size, being the size
    /// of the unstretched glyph"); `None` when it is absent or cannot be read (`maxsize="infinity"`, MathML 3's default).
    fn size_limit(&self, id: NodeId, attr: Attr, height: f32, scale: f32) -> Option<f32> {
        let l = self.get(id).attrs.length(attr)?;
        match l.unit {
            Unit::Percent => Some(l.value / 100.0 * height),
            Unit::Multiple => Some(l.value * height),
            _ => self.length(l, scale),
        }
    }

    /// The target of a stretchy operator `id` along the block axis for a block constraint of this ascent and descent
    /// (3.2.4.3): symmetric about the math axis when it is `symmetric`, then made at least `minsize` (100 % of its glyph's
    /// height `height` by default) and at most `maxsize` (no limit by default), keeping its ascent and descent in proportion
    /// about the axis. Its target ascent and descent in em.
    fn block_target(
        &self,
        id: NodeId,
        (target_ascent, target_descent): (f32, f32),
        symmetric: bool,
        height: f32,
        scale: f32,
    ) -> (f32, f32) {
        let axis = self.constants.axis_height * scale;
        let (mut ascent, mut descent) = if symmetric {
            let half = (target_ascent - axis).max(target_descent + axis);
            (half + axis, half - axis)
        } else {
            (target_ascent, target_descent)
        };
        let min = self
            .size_limit(id, Attr::MinSize, height, scale)
            .unwrap_or(height)
            .max(0.0);
        let max = self
            .size_limit(id, Attr::MaxSize, height, scale)
            .unwrap_or(f32::INFINITY)
            .max(min);
        let total = ascent + descent;
        if total <= 0.0 {
            ascent = min / 2.0 + axis;
            descent = min - ascent;
        } else if total < min {
            ascent = ((ascent - axis) * min / total + axis).max(0.0);
            descent = min - ascent;
        } else if max < total {
            ascent = ((ascent - axis) * max / total + axis).max(0.0);
            descent = max - ascent;
        }
        (ascent, descent)
    }

    /// `mo` (3.2.4.3): text, unless it is one character that the font can stretch and either a stretchy operator given a stretch
    /// size constraint along its own stretch axis (along the block axis made as tall as its target, the glyph's centre on the
    /// target's; along the inline axis, in `munder`, `mover` and `munderover`, made as wide as its target), or a `largeop` in
    /// display style (made at least `DisplayOperatorMinHeight` high, centred on the axis when symmetric).
    pub fn operator(
        &mut self,
        id: NodeId,
        style: &Style,
        parent: Parent,
        stretch: Option<Stretch>,
    ) -> Result<Laid, LayoutError> {
        let node = self.get(id);
        let mut chars = node.text.chars();
        let single = match (chars.next(), chars.next()) {
            (Some(c), None) => Some(c),
            _ => None,
        };
        let Some(base) = single.and_then(|c| self.font.glyph(c)) else {
            return self.token(id, style);
        };
        let props = self.properties(id, id, parent, style.scale);
        let s = style.scale;
        let axis = self.constants.axis_height * s;
        let inline = operator::inline_axis(&node.text);
        let (stretched, target_ascent, target_descent) = if props.stretchy && inline {
            // 3.2.4.3: along the inline axis only with an inline constraint, else text
            let Some(Stretch::Inline(target)) = stretch else {
                return self.token(id, style);
            };
            let Some(found) = self.shape_stretchy(base, Axis::Horizontal, target, s) else {
                return self.token(id, style);
            };
            self.count_stretched(&found)?;
            let mut laid = Laid::sized(found.width, found.ascent, found.descent);
            laid.italic = found.italic;
            if let [(glyph, _, _)] = found.parts.as_slice() {
                laid.top_accent = self.font.top_accent_attachment(*glyph).map(|a| self.em(a, s));
                // wide enough at its own size: still the one glyph (an accent that may be flattened)
                laid.glyph = (*glyph == base).then_some((base, s));
            }
            laid.items = found.items(style, 0.0, 0.0);
            return Ok(laid);
        } else if props.stretchy {
            // 3.2.4.3: along the block axis only with a block constraint, else text
            let Some(Stretch::Block { ascent, descent }) = stretch else {
                return self.token(id, style);
            };
            let height = self.font.bounds(base).map_or(0.0, |b| self.em(b.y_max - b.y_min, s));
            let (ascent, descent) = self.block_target(id, (ascent, descent), props.symmetric, height, s);
            let target = ascent + descent;
            // a deprecated angle bracket the font does not stretch: the mathematical one, which it may
            let found = self.shape_stretchy(base, Axis::Vertical, target, s).or_else(|| {
                let other = single.and_then(operator::stretch_equivalent)?;
                self.shape_stretchy(self.font.glyph(other)?, Axis::Vertical, target, s)
            });
            match found {
                Some(found) => (found, ascent, descent),
                None => return self.token(id, style),
            }
        } else if props.largeop && style.display {
            let target = self.constants.display_operator_min_height * s;
            match self.shape_stretchy(base, Axis::Vertical, target, s) {
                // the target's centre: the glyph's own unless symmetric, the axis then
                Some(found) if props.symmetric => (found, target / 2.0 + axis, target / 2.0 - axis),
                Some(found) => {
                    let (a, d) = (found.ascent, found.descent);
                    (found, a, d)
                }
                None => return self.token(id, style),
            }
        } else {
            return self.token(id, style);
        };
        self.count_stretched(&stretched)?;
        // Δ: the glyph moved down so that its centre is the target's
        let delta = ((stretched.ascent - stretched.descent) - (target_ascent - target_descent)) / 2.0;
        let mut laid = Laid::sized(stretched.width, stretched.ascent - delta, stretched.descent + delta);
        laid.italic = stretched.italic;
        laid.items = stretched.items(style, 0.0, delta);
        Ok(laid)
    }
}
