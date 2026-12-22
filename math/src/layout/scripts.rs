//! Scripts (MathML Core 3.4.1, 3.4.3): `msub`, `msup`, `msubsup` and `mmultiscripts`, the shifts from the MATH table with the
//! gaps it asks for, the italic correction of the base before a superscript and that of a large operator taken off before a
//! subscript, and SpaceAfterScript after each pair. An element with the wrong number of children (or an `mmultiscripts` that
//! is not valid) is laid out as `mrow`.
//!
//! Beyond MathML Core (which has no math kern): a base and a script that are each one glyph are kerned by the MATH table's
//! MathKernInfo, as OpenType 1.9.1 describes it (MathKernInfo table, "The kerning algorithm for subscripts and superscripts"):
//! the first pair of postscripts only, the prescripts not (OpenType speaks of the scripts after a base).
//! math/docs/typography.md.

use super::{Laid, Layout, LayoutError, Stretch};
use crate::font::Corner;
use crate::read::{Element, NodeId};
use crate::style::Style;

/// The shifts of a pair of scripts and what they need of the base.
struct Shifts {
    sub: f32,
    sup: f32,
}

impl Layout<'_> {
    /// The italic correction of `base` laid out as `laid`, and its LargeOpItalicCorrection: the first unless the base is an
    /// embellished operator with `largeop`, the second only then (3.4.1.2, 3.4.1.3).
    fn corrections(&self, parent: NodeId, base: NodeId, laid: &Laid, style: &Style) -> (f32, f32) {
        let large = self.core_operator(base).is_some_and(|core| {
            let scale = style.scale;
            self.properties(core, base, Some((parent, 0)), scale).largeop
        });
        if large { (0.0, laid.italic) } else { (laid.italic, 0.0) }
    }

    /// SubShift of 3.4.1.2 for a base and a subscript.
    fn sub_shift(&self, base: &Laid, sub: &Laid, s: f32) -> f32 {
        let c = self.constants;
        (c.subscript_shift_down * s)
            .max(sub.ink_ascent - c.subscript_top_max * s)
            .max(c.subscript_baseline_drop_min * s + base.ink_descent)
    }

    /// SuperShift of 3.4.1.3 for a base and a superscript, `style` the scripted element's.
    fn sup_shift(&self, base: &Laid, sup: &Laid, style: &Style) -> f32 {
        let c = self.constants;
        let s = style.scale;
        let up = if style.cramped {
            c.superscript_shift_up_cramped
        } else {
            c.superscript_shift_up
        };
        (up * s)
            .max(c.superscript_bottom_min * s + sup.ink_descent)
            .max(base.ink_ascent - c.superscript_baseline_drop_max * s)
    }

    /// The math kern of a base and a script at a corner (OpenType, MathKernInfo): the base's kern at `base_corner` plus the
    /// script's at `script_corner`, each at a height measured from its own baseline, at the two correction heights `heights`
    /// (y up from the base's baseline); the smaller of the two sums, in em of the formula's size. 0 unless both are one glyph
    /// ("a math-layout engine may use kerning values of zero for each corner of the box").
    fn math_kern(&self, base: &Laid, script: &Laid, corners: (Corner, Corner), shift: f32, heights: [f32; 2]) -> f32 {
        let (Some((b, bs)), Some((p, ps))) = (base.glyph, script.glyph) else {
            return 0.0;
        };
        // a height in em of the formula into the font units of a glyph drawn at `scale`, and back
        let units = |em: f32, scale: f32| em / scale * self.upem;
        let sums = heights.map(|h| {
            let kb = self
                .font
                .kern(b, corners.0, units(h, bs))
                .map_or(0.0, |k| self.em(k, bs));
            let kp = self
                .font
                .kern(p, corners.1, units(h - shift, ps))
                .map_or(0.0, |k| self.em(k, ps));
            kb + kp
        });
        let kern = sums[0].min(sums[1]);
        if kern.is_finite() { kern } else { 0.0 }
    }

    /// The shifts of a subscript and a superscript together (3.4.1.4): the gap between them made at least SubSuperscriptGapMin,
    /// the superscript raised first as far as SuperscriptBottomMaxWithSubscript allows, then the subscript lowered.
    fn pair_shifts(&self, mut shifts: Shifts, sub: &Laid, sup: &Laid, s: f32) -> Shifts {
        let c = self.constants;
        let gap_min = c.sub_superscript_gap_min * s;
        let gap = (shifts.sub - sub.ink_ascent) + (shifts.sup - sup.ink_descent);
        if gap < gap_min {
            let delta = c.superscript_bottom_max_with_subscript * s - (shifts.sup - sup.ink_descent);
            if delta > 0.0 {
                let delta = delta.min(gap_min - gap);
                shifts.sup += delta;
            }
            let gap = (shifts.sub - sub.ink_ascent) + (shifts.sup - sup.ink_descent);
            let delta = gap_min - gap;
            if delta > 0.0 {
                shifts.sub += delta;
            }
        }
        shifts
    }

    /// Lays out `msub`, `msup` or `msubsup` `id`, its base with the stretch size constraint `stretch` (3.4.1: a scripted
    /// element whose base is an embellished operator is one).
    pub fn scripts(&mut self, id: NodeId, style: &Style, stretch: Option<Stretch>) -> Result<Laid, LayoutError> {
        let element = self.get(id).element;
        let children = self.in_flow(id);
        let wanted = if element == Element::Msubsup { 3 } else { 2 };
        if children.len() != wanted {
            return self.row_in(id, style, stretch);
        }
        let mut laid_children = Vec::with_capacity(wanted);
        for (index, &child) in children.iter().enumerate() {
            let constraint = if index == 0 { stretch } else { None };
            laid_children.push(self.child_in(style, id, index, child, constraint)?);
        }
        let mut it = laid_children.into_iter();
        let (Some(base), Some(first)) = (it.next(), it.next()) else {
            return self.row_in(id, style, stretch);
        };
        let (sub, sup) = match element {
            Element::Msub => (Some(first), None),
            Element::Msup => (None, Some(first)),
            _ => (Some(first), it.next()),
        };
        let base_id = children.first().copied().unwrap_or(id);
        self.attach(id, base_id, base, vec![(sub, sup)], Vec::new(), style)
    }

    /// Lays out `mmultiscripts` `id` (3.4.3): a base, pairs of postscripts, and after `mprescripts` pairs of prescripts; as
    /// `mrow` when it is not valid (a pair left incomplete, a second `mprescripts`, `mprescripts` first).
    pub fn multiscripts(&mut self, id: NodeId, style: &Style, stretch: Option<Stretch>) -> Result<Laid, LayoutError> {
        let children = self.in_flow(id);
        let marks: Vec<usize> = children
            .iter()
            .enumerate()
            .filter(|&(_, &c)| self.get(c).element == Element::Mprescripts)
            .map(|(i, _)| i)
            .collect();
        let (post_end, pre_start) = match marks.as_slice() {
            [] => (children.len(), children.len()),
            [at] => (*at, *at + 1),
            _ => return self.row_in(id, style, stretch),
        };
        let valid = post_end >= 1 && (post_end - 1).is_multiple_of(2) && (children.len() - pre_start).is_multiple_of(2);
        if !valid {
            return self.row_in(id, style, stretch);
        }
        let mut laid = Vec::with_capacity(children.len());
        for (index, &child) in children.iter().enumerate() {
            let constraint = if index == 0 { stretch } else { None };
            laid.push(Some(self.child_in(style, id, index, child, constraint)?));
        }
        let mut take = |i: usize| laid.get_mut(i).and_then(Option::take);
        let Some(base) = take(0) else {
            return self.row_in(id, style, stretch);
        };
        let post: Vec<(Option<Laid>, Option<Laid>)> =
            (1..post_end).step_by(2).map(|i| (take(i), take(i + 1))).collect();
        let pre: Vec<(Option<Laid>, Option<Laid>)> = (pre_start..children.len())
            .step_by(2)
            .map(|i| (take(i), take(i + 1)))
            .collect();
        let base_id = children.first().copied().unwrap_or(id);
        self.attach(id, base_id, base, post, pre, style)
    }

    /// The base with its postscripts and prescripts (pairs of subscript and superscript, either of which may be missing for
    /// `msub` and `msup`), by 3.4.1 for one pair and 3.4.3.1 for several.
    pub fn attach(
        &mut self,
        id: NodeId,
        base_id: NodeId,
        base: Laid,
        post: Vec<(Option<Laid>, Option<Laid>)>,
        pre: Vec<(Option<Laid>, Option<Laid>)>,
        style: &Style,
    ) -> Result<Laid, LayoutError> {
        let s = style.scale;
        let space = self.constants.space_after_script * s;
        let (italic, large_italic) = self.corrections(id, base_id, &base, style);
        // SubShift and SuperShift: the largest of every pair's (3.4.3.1), each pair's by 3.4.1.4 when it has both
        let mut shifts = Shifts { sub: 0.0, sup: 0.0 };
        for (sub, sup) in post.iter().chain(pre.iter()) {
            let pair = match (sub, sup) {
                (Some(b), Some(p)) => self.pair_shifts(
                    Shifts {
                        sub: self.sub_shift(&base, b, s),
                        sup: self.sup_shift(&base, p, style),
                    },
                    b,
                    p,
                    s,
                ),
                (Some(b), None) => Shifts {
                    sub: self.sub_shift(&base, b, s),
                    sup: 0.0,
                },
                (None, Some(p)) => Shifts {
                    sub: 0.0,
                    sup: self.sup_shift(&base, p, style),
                },
                (None, None) => Shifts { sub: 0.0, sup: 0.0 },
            };
            shifts.sub = shifts.sub.max(pair.sub);
            shifts.sup = shifts.sup.max(pair.sup);
        }
        let (mut ascent, mut descent) = (base.ascent, base.descent);
        for (sub, sup) in post.iter().chain(pre.iter()) {
            if let Some(b) = sub {
                ascent = ascent.max(b.ascent - shifts.sub);
                descent = descent.max(b.descent + shifts.sub);
            }
            if let Some(p) = sup {
                ascent = ascent.max(p.ascent + shifts.sup);
                descent = descent.max(p.descent - shifts.sup);
            }
        }
        let mut laid = Laid::sized(0.0, ascent, descent);
        let mut x = 0.0f32;
        // prescripts, right-aligned in their column, each pair followed by SpaceAfterScript before it (3.4.3.1)
        for (sub, sup) in pre {
            x += space;
            let width = sub
                .as_ref()
                .map_or(0.0, |b| b.width)
                .max(sup.as_ref().map_or(0.0, |p| p.width));
            if let Some(b) = sub {
                let bw = b.width;
                laid.put(b, x + width - bw, -shifts.sub);
            }
            if let Some(p) = sup {
                let pw = p.width;
                laid.put(p, x + width - pw, shifts.sup);
            }
            x += width;
        }
        let base_width = base.width;
        let laid_base = (base.ink_ascent, base.ink_descent);
        // what the math kern needs of the base once it is put
        let kernel = Laid {
            glyph: base.glyph,
            ..Laid::default()
        };
        laid.put(base, x, 0.0);
        x += base_width;
        // each postscript pair: the subscript at the offset less LargeOpItalicCorrection, the superscript at it plus
        // ItalicCorrection; the width reaches the further of their ends and SpaceAfterScript after it, as 3.4.1.2 to 3.4.1.4
        // give for one pair (3.4.3.1's own wording swaps the two corrections and leaves the space out; its note says one pair
        // is laid out as msubsup, which is what this does: math/docs/layout.md)
        let mut width = x;
        let (base_ink_ascent, base_ink_descent) = (laid_base.0, laid_base.1);
        for (k, (sub, sup)) in post.into_iter().enumerate() {
            let sub_width = sub.as_ref().map_or(0.0, |b| b.width);
            let sup_width = sup.as_ref().map_or(0.0, |p| p.width);
            let mut end = x;
            if let Some(b) = sub {
                // OpenType: at the top of the subscript and at the bottom of the base
                let kern = if k == 0 {
                    let heights = [b.ink_ascent - shifts.sub, -base_ink_descent];
                    self.math_kern(
                        &kernel,
                        &b,
                        (Corner::BottomRight, Corner::TopLeft),
                        -shifts.sub,
                        heights,
                    )
                } else {
                    0.0
                };
                end = end.max(x + sub_width - large_italic + kern);
                laid.put(b, x - large_italic + kern, -shifts.sub);
            }
            if let Some(p) = sup {
                // at the bottom of the superscript and at the top of the base
                let kern = if k == 0 {
                    let heights = [shifts.sup - p.ink_descent, base_ink_ascent];
                    self.math_kern(&kernel, &p, (Corner::TopRight, Corner::BottomLeft), shifts.sup, heights)
                } else {
                    0.0
                };
                end = end.max(x + sup_width + italic + kern);
                laid.put(p, x + italic + kern, shifts.sup);
            }
            width = width.max(end + space);
            x += sub_width.max(sup_width) + space;
        }
        laid.width = width;
        laid.ink_ascent = laid.ascent;
        laid.ink_descent = laid.descent;
        Ok(laid)
    }
}
