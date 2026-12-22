//! Underscripts and overscripts (MathML Core 3.4.2): `munder`, `mover` and `munderover`. Limits over and under a large
//! operator (`∑`, `∏`, `lim`) and accents (hats, bars, tildes, arrows over a letter or a wide expression, braces over and
//! under), the operators among the children stretched along the inline axis to the width of the rest (3.4.2.2), and an
//! operator with `movablelimits` that is not in display style laid out with its limits as a subscript and a superscript
//! (3.4.2.1). An element with the wrong number of children is laid out as `mrow`.
//!
//! Where this follows something other than Core's words, each in math/docs/underover.md, "Decisions":
//! - the vertical gaps keep the scripts' ink apart (a script's ascent or descent is added to the gap), as WPT's
//!   `underover-1` and `underover-parameters-3` expect of an underscript and as Core says of limits;
//! - the gap under an operator stretched along the inline axis is StretchStackGapBelowMin and the one over it
//!   StretchStackGapAboveMin, as OpenType names them and WPT's `underover-parameters-2` measures them (Core's text swaps them);
//! - an overscript is placed by its top accent attachment, in its extents as in its offset (Core's offset says half its width);
//! - an accent over a base that is one glyph with a top accent attachment is centred on that attachment, as OpenType's MATH
//!   table means it (Core centres every overscript on the middle of the base);
//! - under an accent, a base that is one glyph takes its dotless form (`dtls`: i and j and their mathematical styles), and an
//!   accent that is one glyph over a base higher than FlattenedAccentBaseHeight its flattened form (`flac`), as OpenType's
//!   tags for math processing ask (math/docs/typography.md; Core has neither).

use super::{Laid, Layout, LayoutError, Stretch};
use crate::font::GlyphForm;
use crate::output::drawing::Item;
use crate::read::{Attr, Element, NodeId};
use crate::style::Style;

/// What the base is, for the gaps (3.4.2.3, 3.4.2.4).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Base {
    /// An embellished operator with the `largeop` property: limits.
    LargeOp,
    /// An embellished operator with the `stretchy` property whose stretch axis is inline (an arrow, a brace).
    Stretchy,
    /// Anything else: accents, or scripts at the over- and underbar's gaps.
    Other,
}

impl Layout<'_> {
    /// Whether the child `child` at `index` of `parent` is an embellished operator with the `stretchy` property whose stretch
    /// axis is inline (3.2.4.1).
    fn stretches_inline(&self, child: NodeId, parent: NodeId, index: usize, style: &Style) -> bool {
        let Some(core) = self.core_operator(child) else {
            return false;
        };
        crate::operator::inline_axis(&self.get(core).text)
            && self
                .properties(core, child, Some((parent, index)), style.scale)
                .stretchy
    }

    /// Lays out `munder`, `mover` or `munderover` `id` (3.4.2), its base with the stretch size constraint `stretch` (it is
    /// then an embellished operator).
    pub fn under_over(&mut self, id: NodeId, style: &Style, stretch: Option<Stretch>) -> Result<Laid, LayoutError> {
        let element = self.get(id).element;
        let children = self.in_flow(id);
        let wanted = if element == Element::Munderover { 3 } else { 2 };
        let Some(&base_id) = children.first().filter(|_| children.len() == wanted) else {
            return self.row_in(id, style, stretch);
        };
        let properties = self
            .core_operator(base_id)
            .map(|core| (core, self.properties(core, base_id, Some((id, 0)), style.scale)));
        // 3.4.2.1: not in display style, a base with movablelimits takes its limits as scripts (msub, msup, msubsup)
        if !style.display && properties.is_some_and(|(_, p)| p.movablelimits) {
            let mut laid = Vec::with_capacity(wanted);
            for (index, &child) in children.iter().enumerate() {
                let constraint = if index == 0 { stretch } else { None };
                laid.push(self.child_in(style, id, index, child, constraint)?);
            }
            let mut it = laid.into_iter();
            let (Some(base), Some(first)) = (it.next(), it.next()) else {
                return self.row_in(id, style, stretch);
            };
            let pair = match element {
                Element::Munder => (Some(first), None),
                Element::Mover => (None, Some(first)),
                _ => (Some(first), it.next()),
            };
            return self.attach(id, base_id, base, vec![pair], Vec::new(), style);
        }
        let kind = match properties {
            Some((_, p)) if p.largeop => Base::LargeOp,
            Some((core, p)) if p.stretchy && crate::operator::inline_axis(&self.get(core).text) => Base::Stretchy,
            _ => Base::Other,
        };
        let mut boxes = self.stretch_inline(id, &children, style, stretch)?.into_iter();
        let (Some(base), Some(first)) = (boxes.next(), boxes.next()) else {
            return self.row_in(id, style, stretch);
        };
        let (under, over) = match element {
            Element::Munder => (Some(first), None),
            Element::Mover => (None, Some(first)),
            _ => (Some(first), boxes.next()),
        };
        let attrs = &self.get(id).attrs;
        let accent = element != Element::Munder && attrs.bool(Attr::Accent) == Some(true);
        let accent_under = element != Element::Mover && attrs.bool(Attr::AccentUnder) == Some(true);
        let (mut base, mut over) = (base, over);
        if accent && over.is_some() {
            self.reform(&mut base, GlyphForm::Dotless);
            if base.ink_ascent > self.constants.flattened_accent_base_height * style.scale
                && let Some(o) = over.as_mut()
            {
                self.reform(o, GlyphForm::Flattened);
            }
        }
        Ok(self.place_under_over(base, under, over, kind, accent, accent_under, style))
    }

    /// A box that is one glyph ([`Laid::glyph`]) drawn in the glyph's form `form` when the font has one: the glyph changed
    /// where it is painted, the box's width, ink and line extents, italic correction and top accent attachment those of the new
    /// glyph. The box is a token's (as wide as the glyph's advance) or a row's of that one token (its italic correction
    /// added); anything else is left as it is.
    fn reform(&self, laid: &mut Laid, form: GlyphForm) {
        let Some((glyph, scale)) = laid.glyph else {
            return;
        };
        let Some(to) = self.font.form(glyph, form) else {
            return;
        };
        let em = |v: f32| self.em(v, scale);
        let advance = em(self.font.advance(glyph));
        let token = (laid.width - advance).abs() < 1e-4;
        let row = (laid.width - advance - laid.italic).abs() < 1e-4;
        // exactly one item paints it (none inside mphantom)
        let painted = laid
            .items
            .iter()
            .filter(|i| matches!(i, Item::Glyph(g) if g.id == glyph))
            .count();
        if !(token || row) || painted > 1 {
            return;
        }
        for item in &mut laid.items {
            if let Item::Glyph(g) = item
                && g.id == glyph
            {
                g.id = to;
            }
        }
        let italic = self.font.italic_correction(to).map_or(0.0, em);
        laid.width = em(self.font.advance(to)) + if row && !token { italic } else { 0.0 };
        let (top, bottom) = self.font.bounds(to).map_or((0.0, 0.0), |b| (em(b.y_max), -em(b.y_min)));
        laid.ink_ascent = top;
        laid.ink_descent = bottom;
        laid.ascent = top;
        laid.descent = bottom;
        laid.italic = italic;
        laid.top_accent = self.font.top_accent_attachment(to).map(em);
        laid.glyph = Some((to, scale));
    }

    /// 3.4.2.2, the algorithm for stretching operators along the inline axis, over the children of `id` in style `style`: the
    /// base first with the constraint `stretch` when there is one; then the children that are not operators stretched along
    /// the inline axis; then those that are, stretched to the widest of the others (of themselves at their own size when
    /// there is no other). The boxes in the children's order.
    fn stretch_inline(
        &mut self,
        id: NodeId,
        children: &[NodeId],
        style: &Style,
        stretch: Option<Stretch>,
    ) -> Result<Vec<Laid>, LayoutError> {
        let mut boxes: Vec<Option<Laid>> = vec![None; children.len()];
        if stretch.is_some()
            && let (Some(&base), Some(slot)) = (children.first(), boxes.first_mut())
        {
            *slot = Some(self.child_in(style, id, 0, base, stretch)?);
        }
        let to_stretch: Vec<bool> = children
            .iter()
            .zip(&boxes)
            .enumerate()
            .map(|(index, (&child, laid))| laid.is_none() && self.stretches_inline(child, id, index, style))
            .collect();
        let mut target = f32::NEG_INFINITY;
        let mut others = false;
        for (index, ((&child, slot), &stretches)) in children.iter().zip(boxes.iter_mut()).zip(&to_stretch).enumerate()
        {
            match slot {
                Some(laid) => target = target.max(laid.width),
                None if !stretches => {
                    let laid = self.child_in(style, id, index, child, None)?;
                    target = target.max(laid.width);
                    others = true;
                    *slot = Some(laid);
                }
                None => {}
            }
        }
        if !to_stretch.contains(&true) {
            return Ok(boxes.into_iter().map(Option::unwrap_or_default).collect());
        }
        if !others {
            // only operators to stretch (and perhaps the base laid out with a constraint): their own widths are the target; the
            // first try is laid out again below, its glyphs not the formula's
            let (glyphs, stretches) = (self.glyphs, self.stretches);
            for (index, (&child, &stretches_here)) in children.iter().zip(&to_stretch).enumerate() {
                if stretches_here {
                    let laid = self.child_in(style, id, index, child, Some(Stretch::Inline(0.0)))?;
                    target = target.max(laid.width);
                }
            }
            self.glyphs = glyphs;
            self.stretches = stretches;
        }
        let target = if target.is_finite() { target.max(0.0) } else { 0.0 };
        for (index, ((&child, slot), &stretches)) in children.iter().zip(boxes.iter_mut()).zip(&to_stretch).enumerate()
        {
            if stretches {
                *slot = Some(self.child_in(style, id, index, child, Some(Stretch::Inline(target)))?);
            }
        }
        Ok(boxes.into_iter().map(Option::unwrap_or_default).collect())
    }

    /// The base with its underscript and overscript placed (3.4.2.3 to 3.4.2.5), `style` the element's.
    #[allow(clippy::too_many_arguments)]
    fn place_under_over(
        &self,
        base: Laid,
        under: Option<Laid>,
        over: Option<Laid>,
        kind: Base,
        accent: bool,
        accent_under: bool,
        style: &Style,
    ) -> Laid {
        let c = self.constants;
        let s = style.scale;
        // LargeOpItalicCorrection: the limits of an integral are moved apart by its slant, the upper one right
        let italic = if kind == Base::LargeOp { base.italic } else { 0.0 };
        // horizontally, from the base's left edge: the underscript centred under the base's middle, the overscript's top accent
        // attachment over it (over an accent's base that has its own attachment, over that)
        let middle = base.width / 2.0;
        let anchor = match base.top_accent {
            Some(at) if accent && kind == Base::Other => at,
            _ => middle,
        };
        let over_x = over
            .as_ref()
            .map(|o| anchor - o.top_accent.unwrap_or(o.width / 2.0) + italic / 2.0);
        let under_x = under.as_ref().map(|u| middle - u.width / 2.0 - italic / 2.0);
        let mut left = 0.0f32;
        let mut right = base.width;
        if let (Some(x), Some(o)) = (over_x, &over) {
            left = left.min(x);
            right = right.max(x + o.width);
        }
        if let (Some(x), Some(u)) = (under_x, &under) {
            left = left.min(x);
            right = right.max(x + u.width);
        }
        // vertically: how far the underscript's baseline is below the base's and the overscript's above it, and the extra room
        // beyond them
        let (mut ascent, mut descent) = (base.ascent, base.descent);
        let under_drop = under.as_ref().map(|u| {
            let (shift, extra) = match kind {
                Base::LargeOp => (
                    (c.lower_limit_baseline_drop_min * s).max(c.lower_limit_gap_min * s + u.ascent),
                    0.0,
                ),
                Base::Stretchy => (
                    (c.stretch_stack_bottom_shift_down * s).max(c.stretch_stack_gap_below_min * s + u.ascent),
                    0.0,
                ),
                Base::Other => {
                    let gap = if accent_under { 0.0 } else { c.underbar_vertical_gap * s };
                    (gap + u.ascent, c.underbar_extra_descender * s)
                }
            };
            let drop = base.ink_descent + shift;
            ascent = ascent.max(u.ascent - drop);
            descent = descent.max(u.descent + drop + extra);
            drop
        });
        let over_rise = over.as_ref().map(|o| {
            let (shift, extra) = match kind {
                Base::LargeOp => (
                    (c.upper_limit_baseline_rise_min * s).max(c.upper_limit_gap_min * s + o.descent),
                    0.0,
                ),
                Base::Stretchy => (
                    (c.stretch_stack_top_shift_up * s).max(c.stretch_stack_gap_above_min * s + o.descent),
                    0.0,
                ),
                // an accent's bottom at least AccentBaseHeight above the baseline, else on the base (3.4.2.4 and its note)
                Base::Other if accent => (
                    (c.accent_base_height * s - base.ascent).max(0.0) + o.descent,
                    c.overbar_extra_ascender * s,
                ),
                Base::Other => (c.overbar_vertical_gap * s + o.descent, c.overbar_extra_ascender * s),
            };
            let rise = base.ink_ascent + shift;
            ascent = ascent.max(o.ascent + rise + extra);
            descent = descent.max(o.descent - rise);
            rise
        });
        let mut laid = Laid::sized(right - left, ascent, descent);
        laid.put(base, -left, 0.0);
        if let (Some(u), Some(x), Some(drop)) = (under, under_x, under_drop) {
            laid.put(u, x - left, -drop);
        }
        if let (Some(o), Some(x), Some(rise)) = (over, over_x, over_rise) {
            laid.put(o, x - left, rise);
        }
        laid
    }
}
