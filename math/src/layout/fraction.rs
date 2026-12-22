//! `mfrac` (MathML Core 3.3.2): numerator over denominator, with a bar (3.3.2.1) or without (3.3.2.2, a stack), a pixel of
//! padding at each side (`mfrac { padding-inline: 1px }`), the parts centred, or aligned as MathML 3's `numalign` and
//! `denomalign` say (3.3.2.2 of MathML 3, legacy). `bevelled` (MathML 3) is not drawn as a slash: the fraction is laid out
//! as Core lays it out (WPT `frac-legacy-bevelled-attribute.tentative.html` expects the same).

use super::{Laid, Layout, LayoutError, Stretch};
use crate::output::drawing::{Item, Rule};
use crate::read::{Attr, NodeId, Unit};
use crate::style::Style;

impl Layout<'_> {
    /// The fraction's line thickness (3.3.2: `linethickness` a length, a percentage of FractionRuleThickness, MathML 3's
    /// unitless multiple of it; negative is 0; absent or invalid, FractionRuleThickness).
    fn thickness(&self, id: NodeId, style: &Style) -> f32 {
        let default = self.constants.fraction_rule_thickness * style.scale;
        let given = self.get(id).attrs.length(Attr::LineThickness);
        let t = match given {
            Some(l) if l.unit == Unit::Percent => default * l.value / 100.0,
            Some(l) if l.unit == Unit::Multiple => default * l.value,
            Some(l) => self.length(l, style.scale).unwrap_or(default),
            None => default,
        };
        t.max(0.0)
    }

    /// Where a part of `width` stands in a fraction of `content` width, by its `numalign` or `denomalign` (MathML 3, legacy:
    /// `left`, `right`, `center` the default).
    fn aligned(&self, id: NodeId, attr: Attr, content: f32, width: f32) -> f32 {
        match self.get(id).attrs.text(attr).map(str::trim) {
            Some(a) if a.eq_ignore_ascii_case("left") => 0.0,
            Some(a) if a.eq_ignore_ascii_case("right") => content - width,
            _ => (content - width) / 2.0,
        }
    }

    /// Lays out `mfrac` `id`, its numerator with the stretch size constraint `stretch` (3.3.2.1: an `mfrac` whose numerator is
    /// an embellished operator is one); with other than two children, as `mrow`.
    pub fn fraction(&mut self, id: NodeId, style: &Style, stretch: Option<Stretch>) -> Result<Laid, LayoutError> {
        let children = self.in_flow(id);
        let [numerator, denominator] = children.as_slice() else {
            return self.row_in(id, style, stretch);
        };
        let num = self.child_in(style, id, 0, *numerator, stretch)?;
        let den = self.child(style, id, 1, *denominator)?;
        let c = self.constants;
        let s = style.scale;
        let thickness = self.thickness(id, style);
        let axis = c.axis_height * s;
        let content = num.width.max(den.width);
        let (num_shift, den_shift, ascent, descent);
        if thickness > 0.0 {
            // 3.3.2.1
            let (shift_up, gap_up, shift_down, gap_down) = if style.display {
                (
                    c.fraction_numerator_display_style_shift_up,
                    c.fraction_num_display_style_gap_min,
                    c.fraction_denominator_display_style_shift_down,
                    c.fraction_denom_display_style_gap_min,
                )
            } else {
                (
                    c.fraction_numerator_shift_up,
                    c.fraction_numerator_gap_min,
                    c.fraction_denominator_shift_down,
                    c.fraction_denominator_gap_min,
                )
            };
            num_shift = (shift_up * s).max(axis + thickness / 2.0 + gap_up * s + num.ink_descent);
            den_shift = (shift_down * s).max(thickness / 2.0 + gap_down * s + den.ink_ascent - axis);
            ascent = (num_shift + num.ascent)
                .max(-den_shift + den.ascent)
                .max(axis + thickness / 2.0);
            descent = (-num_shift + num.descent)
                .max(den_shift + den.descent)
                .max(-axis + thickness / 2.0)
                .max(0.0);
        } else {
            // 3.3.2.2
            let (mut top, mut bottom, gap_min) = if style.display {
                (
                    c.stack_top_display_style_shift_up * s,
                    c.stack_bottom_display_style_shift_down * s,
                    c.stack_display_style_gap_min * s,
                )
            } else {
                (
                    c.stack_top_shift_up * s,
                    c.stack_bottom_shift_down * s,
                    c.stack_gap_min * s,
                )
            };
            let gap = (bottom - den.ink_ascent) + (top - num.ink_descent);
            let delta = gap_min - gap;
            if delta > 0.0 {
                top += delta / 2.0;
                bottom += delta - delta / 2.0;
            }
            num_shift = top;
            den_shift = bottom;
            ascent = (top + num.ascent).max(-bottom + den.ascent);
            descent = (-top + num.descent).max(bottom + den.descent).max(0.0);
        }
        let pad = self.pixel();
        let mut laid = Laid::sized(content + 2.0 * pad, ascent, descent);
        let num_x = pad + self.aligned(id, Attr::NumAlign, content, num.width);
        let den_x = pad + self.aligned(id, Attr::DenomAlign, content, den.width);
        laid.put(num, num_x, num_shift);
        laid.put(den, den_x, -den_shift);
        if thickness > 0.0 && !style.hidden {
            laid.items.push(Item::Rule(Rule {
                x: pad,
                y: -(axis + thickness / 2.0),
                width: content.max(0.0),
                height: thickness,
                colour: style.colour,
            }));
        }
        Ok(laid)
    }
}
