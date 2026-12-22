//! Stretchy glyphs (MathML Core 5.3, "Size variants for operators"): a glyph made as tall (or as wide) as a target, from the
//! font's MathVariants table: the glyph itself when it is large enough, else the first size variant that is, else a glyph
//! assembly of its parts, extenders repeated (5.3.1), else the last tried. Both axes are shaped here; the layout stretches
//! along the block axis (`mo` in a row, the radical sign, a large operator in display style) and leaves the inline axis to
//! `munder`/`mover` (math/ARCHITECTURE.md, "Plan", step 4).
//!
//! The overlap of two parts follows MathML Core 5.3.1 with one correction, from WPT's `stretchy.otf` (whose bottom part's start
//! connector is 0 and smaller than `minConnectorOverlap`, the assembly WPT still expects drawn, 6 em high): only the
//! connectors that meet another part bound the overlap and count for the assembly's validity, which is how HarfBuzz reads it
//! (math/docs/stretchy.md, "Decisions").

use super::{Layout, LayoutError};
use crate::font::{Assembly, Axis, GlyphId};
use crate::limits::MAX_ASSEMBLY_GLYPHS;
use crate::output::drawing::{Glyph, Item};
use crate::style::Style;

/// How far short of the target a glyph or a size variant may be and still be taken, in em of its own font size: half a
/// hundredth of an em, the rounding of a length written with two decimals. MathML Core (5.3.2) takes the first that is at least
/// the target; books write TeX's `\big` as `minsize="1.19em" maxsize="1.19em"` (540 of the De Gruyter book's 587 pairs; MathJax's
/// 1.2 em rounded) and STIX Two Math's first variant of `(` is 1.187 em: strictly, the next one (1.427 em) would be drawn, a
/// `\Big`. Chrome draws the 1.187 em one (math/docs/stretchy.md, "Against Chrome").
pub const SHORT_BY_EM: f32 = 0.005;

/// How a stretchy glyph was made, for the counts of `math_count`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Made {
    /// The glyph itself was large enough.
    Base,
    /// A size variant.
    Variant,
    /// A glyph assembly.
    Assembly,
}

/// A stretchy glyph shaped: its parts placed from its origin (y down, in em of the formula's size), its advance and its box
/// (for a vertical assembly the ascent is its length and the descent 0, MathML Core 5.3.1), its italic correction.
#[derive(Debug, Clone)]
pub struct Stretched {
    /// Each glyph and where its origin is.
    pub parts: Vec<(GlyphId, f32, f32)>,
    /// Inline size.
    pub width: f32,
    /// Above the origin.
    pub ascent: f32,
    /// Below the origin.
    pub descent: f32,
    /// The italic correction.
    pub italic: f32,
    /// How it was made.
    pub made: Made,
    /// An assembly cut at [`MAX_ASSEMBLY_GLYPHS`], shorter than asked.
    pub cut: bool,
}

impl Stretched {
    /// Its glyphs drawn in `style`, moved down by `dy` and right by `dx`; none when the style hides them.
    pub fn items(&self, style: &Style, dx: f32, dy: f32) -> Vec<Item> {
        if style.hidden {
            return Vec::new();
        }
        self.parts
            .iter()
            .map(|&(id, x, y)| {
                Item::Glyph(Glyph {
                    font: 0,
                    id,
                    x: x + dx,
                    y: y + dy,
                    scale: style.scale,
                    colour: style.colour,
                })
            })
            .collect()
    }
}

/// An assembly planned for a target: how often each extender is repeated, the overlap between parts, the glyphs and the length,
/// all in font units.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Plan {
    repeats: usize,
    overlap: f32,
    glyphs: usize,
    length: f32,
    cut: bool,
}

/// The plan of `assembly` for a length of `target` font units with a minimum overlap of `min_overlap` (MathML Core 5.3.1):
/// `None` for an assembly that cannot grow (no extender, or extenders that overlap away their whole length) or whose meeting
/// connectors are shorter than the minimum overlap. The repetitions are cut so that it draws at most [`MAX_ASSEMBLY_GLYPHS`]
/// glyphs.
fn plan(assembly: &Assembly, target: f32, min_overlap: f32) -> Option<Plan> {
    let parts = &assembly.parts;
    let min_overlap = min_overlap.max(0.0);
    let n_ext = parts.iter().filter(|p| p.extender).count();
    let n_non = parts.len() - n_ext;
    let s_ext: f32 = parts.iter().filter(|p| p.extender).map(|p| p.full_advance).sum();
    let s_non: f32 = parts.iter().filter(|p| !p.extender).map(|p| p.full_advance).sum();
    let growth = s_ext - min_overlap * n_ext as f32;
    if n_ext == 0 || growth <= 0.0 || n_non > MAX_ASSEMBLY_GLYPHS || !growth.is_finite() {
        return None;
    }
    // the connectors that meet another part: every start but the first part's, every end but the last part's (an extender at
    // either end meets itself when repeated)
    let last = parts.len() - 1;
    let mut connectors = f32::INFINITY;
    for (i, p) in parts.iter().enumerate() {
        if i > 0 || p.extender {
            connectors = connectors.min(p.start_connector);
        }
        if i < last || p.extender {
            connectors = connectors.min(p.end_connector);
        }
    }
    if connectors < min_overlap {
        return None;
    }
    // r_min: the fewest repetitions whose assembly at the minimum overlap is at least `target`
    let wanted = ((target - s_non + min_overlap * (n_non as f32 - 1.0)) / growth)
        .ceil()
        .max(0.0);
    let most = (MAX_ASSEMBLY_GLYPHS - n_non) / n_ext;
    // `wanted` is finite and at least 0; compared as a float so that a huge one is not cast first
    let (repeats, cut) = if wanted > most as f32 {
        (most, true)
    } else {
        (wanted as usize, false)
    };
    let glyphs = n_non + repeats * n_ext;
    let full = s_non + repeats as f32 * s_ext;
    let overlap = if glyphs <= 1 {
        0.0
    } else {
        // o_max: the extra length shared evenly, no more than the connectors allow, no less than the minimum
        ((full - target) / (glyphs - 1) as f32).min(connectors).max(min_overlap)
    };
    let length = full - overlap * glyphs.saturating_sub(1) as f32;
    Some(Plan {
        repeats,
        overlap,
        glyphs,
        length,
        cut,
    })
}

impl Layout<'_> {
    /// MathML Core 5.3.2, "shape a stretchy glyph" `base` along `axis` to `target` em at the font size `scale` (a glyph or a
    /// variant [`SHORT_BY_EM`] short of it is taken): `None` when the font has no construction for it along that axis (the
    /// caller lays out text).
    pub fn shape_stretchy(&self, base: GlyphId, axis: Axis, target: f32, scale: f32) -> Option<Stretched> {
        let variants = self.font.variants(base, axis);
        let assembly = self
            .font
            .assembly(base, axis)
            .filter(|a| !a.parts.is_empty() && a.parts.len() <= crate::font::MAX_PARTS);
        if variants.is_empty() && assembly.is_none() {
            return None;
        }
        let single = |glyph: GlyphId, made: Made| self.single(glyph, scale, made);
        let size = |s: &Stretched| match axis {
            Axis::Vertical => s.ascent + s.descent,
            Axis::Horizontal => s.width,
        };
        let target_reached = |size: f32| size >= target - SHORT_BY_EM * scale;
        let own = single(base, Made::Base);
        if target_reached(size(&own)) {
            return Some(own);
        }
        let mut last = own;
        for (glyph, measure) in variants.into_iter().take(crate::font::MAX_VARIANTS) {
            last = single(glyph, if glyph == base { Made::Base } else { Made::Variant });
            if target_reached(self.em(measure, scale)) {
                return Some(last);
            }
        }
        if let Some(assembly) = assembly {
            let units = target / scale * self.upem;
            if units.is_finite()
                && let Some(plan) = plan(&assembly, units, self.font.min_connector_overlap())
            {
                return Some(self.assembled(&assembly, plan, axis, scale));
            }
        }
        Some(last)
    }

    /// A glyph as it is: its advance, its ink box, its italic correction.
    pub fn single(&self, glyph: GlyphId, scale: f32, made: Made) -> Stretched {
        let (ascent, descent) = self
            .font
            .bounds(glyph)
            .map_or((0.0, 0.0), |b| (self.em(b.y_max, scale), -self.em(b.y_min, scale)));
        Stretched {
            parts: vec![(glyph, 0.0, 0.0)],
            width: self.em(self.font.advance(glyph), scale),
            ascent,
            descent,
            italic: self.font.italic_correction(glyph).map_or(0.0, |i| self.em(i, scale)),
            made,
            cut: false,
        }
    }

    /// The glyph assembly drawn by `plan` (MathML Core 5.3.1, "the shaping of the glyph assembly"): each part, an extender
    /// `plan.repeats` times, its start on the previous part's end less the overlap: a vertical one from the bottom up, each
    /// part's bottom edge at its place (5.3.1's "(left, bottom)"; the origin and the bottom are the same for most parts, not for
    /// STIX Two Math's `|`, which is its own part and reaches 0.22 em below its baseline), the assembly's origin at the first
    /// part's bottom; a horizontal one from the left, each part's origin at its place.
    fn assembled(&self, assembly: &Assembly, plan: Plan, axis: Axis, scale: f32) -> Stretched {
        let mut parts = Vec::with_capacity(plan.glyphs);
        let mut at = 0.0f32;
        // a horizontal assembly's ink box is its parts': an overbar's lies wholly above the baseline (a negative descent)
        let (mut width, mut ascent, mut descent) = (0.0f32, f32::NEG_INFINITY, f32::NEG_INFINITY);
        for part in &assembly.parts {
            let times = if part.extender { plan.repeats } else { 1 };
            for _ in 0..times {
                let offset = self.em(at, scale);
                match axis {
                    Axis::Vertical => {
                        // the part's bottom edge (its ink's: a glyph has no vertical origin of its own) on the assembly's
                        // running length
                        let bottom = self.font.bounds(part.glyph).map_or(0.0, |b| b.y_min);
                        parts.push((part.glyph, 0.0, -(offset - self.em(bottom, scale))));
                        width = width.max(self.em(self.font.advance(part.glyph), scale));
                    }
                    Axis::Horizontal => {
                        parts.push((part.glyph, offset, 0.0));
                        if let Some(b) = self.font.bounds(part.glyph) {
                            ascent = ascent.max(self.em(b.y_max, scale));
                            descent = descent.max(-self.em(b.y_min, scale));
                        }
                    }
                }
                at += part.full_advance - plan.overlap;
            }
        }
        let length = self.em(plan.length, scale);
        let (width, ascent, descent) = match axis {
            Axis::Vertical => (width, length, 0.0),
            Axis::Horizontal if ascent.is_finite() && descent.is_finite() => (length, ascent, descent),
            Axis::Horizontal => (length, 0.0, 0.0),
        };
        Stretched {
            parts,
            width,
            ascent,
            descent,
            italic: self.em(assembly.italic, scale),
            made: Made::Assembly,
            cut: plan.cut,
        }
    }

    /// Counts a stretchy glyph against the formula's glyphs and in the formula's counts of how glyphs were stretched.
    pub fn count_stretched(&mut self, stretched: &Stretched) -> Result<(), LayoutError> {
        self.count_glyphs(stretched.parts.len())?;
        match stretched.made {
            Made::Base => self.stretches.base += 1,
            Made::Variant => self.stretches.variants += 1,
            Made::Assembly => {
                self.stretches.assemblies += 1;
                self.stretches.assembly_glyphs += stretched.parts.len();
                self.stretches.largest_assembly = self.stretches.largest_assembly.max(stretched.parts.len());
            }
        }
        if stretched.cut {
            self.stretches.cut += 1;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::font::Part;

    fn part(advance: f32, start: f32, end: f32, extender: bool) -> Part {
        Part {
            glyph: GlyphId(1),
            start_connector: start,
            end_connector: end,
            full_advance: advance,
            extender,
        }
    }

    /// WPT's `stretchy.otf` (mathml/tools/stretchy.py): a bottom of 3 em whose start connector is 0, an extender of 2 em, a
    /// minimum overlap of half an em. For 6 em: r_min = ceil((6000 - 3000 + 500 x 0) / (2000 - 500)) = 2, three glyphs of 7 em
    /// with no overlap, so o_max = (7000 - 6000) / 2 = 500 and the assembly is exactly 6 em (WPT's
    /// `stretch-along-block-axis-001` expects 6 em).
    #[test]
    fn wpt_stretchy_assembly() {
        let assembly = Assembly {
            italic: 0.0,
            parts: vec![part(3000.0, 0.0, 1000.0, false), part(2000.0, 1000.0, 1000.0, true)],
        };
        let p = plan(&assembly, 6000.0, 500.0).expect("valid");
        assert_eq!((p.repeats, p.glyphs), (2, 3));
        assert!(
            (p.overlap - 500.0).abs() < 1e-3 && (p.length - 6000.0).abs() < 1e-3,
            "{p:?}"
        );
        // shorter than the bottom part: no extender at all, one glyph, no overlap
        let p = plan(&assembly, 1000.0, 500.0).expect("valid");
        assert_eq!((p.repeats, p.glyphs, p.overlap, p.length), (0, 1, 0.0, 3000.0));
    }

    /// WPT's `axisheight5000-verticalarrow14000.otf` (mathml/tools/axisheight.py): a bottom of 19 em, an extender of 1 em, no
    /// minimum overlap; 30 em takes 11 extenders and no overlap (mo-axis-height-1, "glyph assembly").
    #[test]
    fn wpt_axis_height_assembly() {
        let assembly = Assembly {
            italic: 0.0,
            parts: vec![part(19000.0, 0.0, 1000.0, false), part(1000.0, 1000.0, 1000.0, true)],
        };
        let p = plan(&assembly, 30000.0, 0.0).expect("valid");
        assert_eq!((p.repeats, p.glyphs), (11, 12));
        assert!(p.overlap.abs() < 1e-3 && (p.length - 30000.0).abs() < 1e-3, "{p:?}");
    }

    /// The spec's validity: no extender, or extenders that overlap away their length, or meeting connectors shorter than the
    /// minimum overlap, cannot be used.
    #[test]
    fn invalid_assemblies() {
        let no_extender = Assembly {
            italic: 0.0,
            parts: vec![part(1000.0, 100.0, 100.0, false), part(1000.0, 100.0, 100.0, false)],
        };
        assert!(plan(&no_extender, 5000.0, 50.0).is_none());
        let overlapping = Assembly {
            italic: 0.0,
            parts: vec![part(1000.0, 500.0, 500.0, false), part(400.0, 400.0, 400.0, true)],
        };
        assert!(plan(&overlapping, 5000.0, 400.0).is_none());
        let short_connector = Assembly {
            italic: 0.0,
            parts: vec![part(1000.0, 0.0, 100.0, false), part(1000.0, 500.0, 500.0, true)],
        };
        assert!(plan(&short_connector, 5000.0, 200.0).is_none());
    }

    /// A brace of three non-extenders and two extenders: the length is at least the target, the overlap within the minimum and
    /// the connectors, both extenders repeated alike (MathML Core 5.3.1).
    #[test]
    fn brace_like_assembly() {
        let assembly = Assembly {
            italic: 0.0,
            parts: vec![
                part(800.0, 0.0, 150.0, false),
                part(300.0, 150.0, 150.0, true),
                part(1000.0, 150.0, 150.0, false),
                part(300.0, 150.0, 150.0, true),
                part(800.0, 150.0, 0.0, false),
            ],
        };
        for target in [2600.0, 3000.0, 4321.0, 10_000.0] {
            let p = plan(&assembly, target, 50.0).expect("valid");
            assert!(p.length >= target - 1e-2, "{target}: {p:?}");
            assert!((50.0..=150.0).contains(&p.overlap), "{target}: {p:?}");
            assert_eq!(p.glyphs, 3 + 2 * p.repeats);
            // the fewest repetitions: one fewer would be too short even at the minimum overlap
            if p.repeats > 0 {
                let fewer = 2600.0 + 600.0 * (p.repeats - 1) as f32 - 50.0 * (3 + 2 * (p.repeats - 1) - 1) as f32;
                assert!(fewer < target, "{target}: {p:?}");
            }
        }
    }

    /// A hostile target (a thousand em at the smallest font scale, or infinity) draws at most MAX_ASSEMBLY_GLYPHS glyphs, and says
    /// it was cut.
    #[test]
    fn hostile_target_is_cut() {
        let assembly = Assembly {
            italic: 0.0,
            parts: vec![part(1000.0, 0.0, 100.0, false), part(10.0, 5.0, 5.0, true)],
        };
        for target in [1e9_f32, f32::MAX, 1e12] {
            let p = plan(&assembly, target, 1.0).expect("valid");
            assert!(p.glyphs <= MAX_ASSEMBLY_GLYPHS && p.cut, "{p:?}");
            assert!(p.length.is_finite() && p.overlap >= 1.0, "{p:?}");
        }
    }
}
