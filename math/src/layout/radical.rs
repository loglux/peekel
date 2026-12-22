//! `msqrt` and `mroot` (MathML Core 3.3.3): the radical glyph (U+221A) stretched to the height of the base, its gap and its
//! rule (3.3.3.1: the first size variant high enough, else its glyph assembly, `stretch`), an overbar over the base, and
//! `mroot`'s index raised and kerned (3.3.3.3).

use super::stretch::Made;
use super::{Laid, Layout, LayoutError};
use crate::font::Axis;
use crate::output::drawing::{Item, Rule};
use crate::read::NodeId;
use crate::style::Style;

/// The gap between the base and the bar over it, the bar's thickness and the room above it, in em of the formula's size.
#[derive(Debug, Clone, Copy)]
pub(super) struct Bar {
    pub gap: f32,
    pub rule: f32,
    pub extra: f32,
}

impl Layout<'_> {
    /// The radical sign and overbar round `base` (3.3.3.2), in `style` (the `msqrt`'s or `mroot`'s).
    pub(super) fn radical(&mut self, base: Laid, style: &Style) -> Result<Laid, LayoutError> {
        let c = self.constants;
        let s = style.scale;
        let gap = if style.display {
            c.radical_display_style_vertical_gap
        } else {
            c.radical_vertical_gap
        } * s;
        let bar = Bar {
            gap,
            rule: c.radical_rule_thickness * s,
            extra: c.radical_extra_ascender * s,
        };
        self.radical_with('\u{221A}', bar, base, style)
    }

    /// A sign stretched to the height of `base` before it and a bar over it, as the radical is laid out (3.3.3.2): the
    /// radical sign for `msqrt`, `)` for `menclose`'s `longdiv`.
    pub(super) fn radical_with(
        &mut self,
        sign: char,
        bar: Bar,
        base: Laid,
        style: &Style,
    ) -> Result<Laid, LayoutError> {
        let s = style.scale;
        let Bar { gap, rule, extra } = bar;
        // a font with no radical sign (a test font of WPT's has none): the rule and the gaps are laid out as for one of no size
        let surd = self.font.glyph(sign);
        let target = rule + gap + base.ink_ascent + base.ink_descent;
        let found = surd.map(|surd| {
            self.shape_stretchy(surd, Axis::Vertical, target, s)
                .unwrap_or_else(|| self.single(surd, s, Made::Base))
        });
        let (glyph_ascent, glyph_descent) = found.as_ref().map_or((0.0, 0.0), |f| (f.ascent, f.descent));
        match &found {
            Some(found) => self.count_stretched(found)?,
            None => self.count_glyphs(1)?,
        }
        let surd_width = found.as_ref().map_or(0.0, |f| f.width);
        let ascent = base.ascent.max(base.ink_ascent + gap + rule + extra);
        let descent = base.descent.max(glyph_ascent + glyph_descent + extra - ascent);
        let base_width = base.width;
        let mut laid = Laid::sized(surd_width + base_width, ascent, descent);
        laid.put(base, surd_width, 0.0);
        if !style.hidden {
            // the overbar's top edge: the line-ascent less RadicalExtraAscender; the surd hangs from it
            let bar_top = ascent - extra;
            laid.items.push(Item::Rule(Rule {
                x: surd_width,
                y: -bar_top,
                width: base_width.max(0.0),
                height: rule,
                colour: style.colour,
            }));
            if let Some(found) = found {
                laid.items.extend(found.items(style, 0.0, -(bar_top - glyph_ascent)));
            }
        }
        Ok(laid)
    }

    /// Lays out `msqrt` `id`: its children as a row (the anonymous `mrow` of 3.3.3), under the radical.
    pub fn sqrt(&mut self, id: NodeId, style: &Style) -> Result<Laid, LayoutError> {
        let base = self.row(id, style)?;
        self.radical(base, style)
    }

    /// Lays out `mroot` `id` (3.3.3.3); with other than two children, as `mrow`.
    pub fn root(&mut self, id: NodeId, style: &Style) -> Result<Laid, LayoutError> {
        let children = self.in_flow(id);
        let [base, index] = children.as_slice() else {
            return self.row(id, style);
        };
        let base = self.child(style, id, 0, *base)?;
        let index = self.child(style, id, 1, *index)?;
        let radical = self.radical(base, style)?;
        let c = self.constants;
        let s = style.scale;
        let before = (c.radical_kern_before_degree * s).max(0.0);
        let after = (c.radical_kern_after_degree * s).max(-index.width);
        let raise = c.radical_degree_bottom_raise_percent * (radical.ascent + radical.descent);
        // the index's bottom edge is `raise` above the radical's bottom edge (3.3.3.3, "shifted away from the line-under edge
        // by ... + the line-descent of the index"); its baseline is its depth above that
        let index_shift = -radical.descent + raise + index.descent;
        let ascent = radical.ascent.max(index_shift + index.ascent);
        let descent = radical.descent.max(index.descent - index_shift);
        let index_width = index.width;
        let radical_x = before + index_width + after;
        let mut laid = Laid::sized(radical_x + radical.width, ascent, descent);
        laid.put(index, before, index_shift);
        laid.put(radical, radical_x, 0.0);
        Ok(laid)
    }
}
