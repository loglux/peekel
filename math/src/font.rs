//! The math font, as the layout sees it: what the caller hands in, since the crate reads no file and depends on no font library.
//! The caller (the core, with `skrifa`) implements [`MathFont`] over the font's bytes; the layout asks it for glyphs, their
//! advances and ink boxes, and the OpenType MATH table (OpenType 1.9.1, "MATH - The mathematical typesetting table"): its
//! constants, italic corrections and the size variants of a glyph. Every value is in the font's units, as the font has it; the
//! layout scales them ([`Constants::read`]).
//!
//! MathML Core 5.1 gives a fallback for each constant a font may lack; [`Constants::read`] applies them, so that the layout
//! itself never meets a missing value.

/// A glyph of the font, by its index.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct GlyphId(pub u16);

/// The ink box of a glyph in font units, y up from the baseline (as fonts have it).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Bounds {
    /// Left edge.
    pub x_min: f32,
    /// Bottom edge (negative below the baseline).
    pub y_min: f32,
    /// Right edge.
    pub x_max: f32,
    /// Top edge.
    pub y_max: f32,
}

/// The constants of the MATH table (OpenType 1.9.1, MathConstants), in its order. Values are in font units except the three
/// percentages ([`Constant::ScriptPercentScaleDown`], [`Constant::ScriptScriptPercentScaleDown`],
/// [`Constant::RadicalDegreeBottomRaisePercent`]) and the two minimum heights, which are in font units too.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(missing_docs)] // each is the constant of the same name in OpenType's MathConstants table
pub enum Constant {
    ScriptPercentScaleDown,
    ScriptScriptPercentScaleDown,
    DelimitedSubFormulaMinHeight,
    DisplayOperatorMinHeight,
    MathLeading,
    AxisHeight,
    AccentBaseHeight,
    FlattenedAccentBaseHeight,
    SubscriptShiftDown,
    SubscriptTopMax,
    SubscriptBaselineDropMin,
    SuperscriptShiftUp,
    SuperscriptShiftUpCramped,
    SuperscriptBottomMin,
    SuperscriptBaselineDropMax,
    SubSuperscriptGapMin,
    SuperscriptBottomMaxWithSubscript,
    SpaceAfterScript,
    UpperLimitGapMin,
    UpperLimitBaselineRiseMin,
    LowerLimitGapMin,
    LowerLimitBaselineDropMin,
    StackTopShiftUp,
    StackTopDisplayStyleShiftUp,
    StackBottomShiftDown,
    StackBottomDisplayStyleShiftDown,
    StackGapMin,
    StackDisplayStyleGapMin,
    StretchStackTopShiftUp,
    StretchStackBottomShiftDown,
    StretchStackGapAboveMin,
    StretchStackGapBelowMin,
    FractionNumeratorShiftUp,
    FractionNumeratorDisplayStyleShiftUp,
    FractionDenominatorShiftDown,
    FractionDenominatorDisplayStyleShiftDown,
    FractionNumeratorGapMin,
    FractionNumDisplayStyleGapMin,
    FractionRuleThickness,
    FractionDenominatorGapMin,
    FractionDenomDisplayStyleGapMin,
    SkewedFractionHorizontalGap,
    SkewedFractionVerticalGap,
    OverbarVerticalGap,
    OverbarRuleThickness,
    OverbarExtraAscender,
    UnderbarVerticalGap,
    UnderbarRuleThickness,
    UnderbarExtraDescender,
    RadicalVerticalGap,
    RadicalDisplayStyleVerticalGap,
    RadicalRuleThickness,
    RadicalExtraAscender,
    RadicalKernBeforeDegree,
    RadicalKernAfterDegree,
    RadicalDegreeBottomRaisePercent,
}

/// The most size variants of one glyph the layout looks at (a font lists a handful; a broken one could list 65 535).
pub const MAX_VARIANTS: usize = 64;

/// The most parts of a glyph assembly the layout reads (STIX Two Math's largest has 5: a brace's two ends, its middle and two
/// extenders; a broken font could list 65 535).
pub const MAX_PARTS: usize = 32;

/// The direction a glyph is stretched in (OpenType's MathVariants: `vertGlyphConstruction`, `horizGlyphConstruction`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Axis {
    /// Taller: fences, vertical arrows, the radical sign, large operators.
    Vertical,
    /// Wider: horizontal arrows, braces and bars over or under a base.
    Horizontal,
}

/// A part of a glyph assembly (OpenType's GlyphPartRecord), in font units.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Part {
    /// The glyph drawn.
    pub glyph: GlyphId,
    /// How long the straight connector at its start is (its bottom or left end).
    pub start_connector: f32,
    /// How long the straight connector at its end is (its top or right end).
    pub end_connector: f32,
    /// How far the part reaches along the axis.
    pub full_advance: f32,
    /// Whether it may be repeated (or left out) to make the assembly longer.
    pub extender: bool,
}

/// A glyph assembly (OpenType's GlyphAssembly): the parts from the bottom (or the left) up, and the italic correction of the
/// glyph they make, in font units.
#[derive(Debug, Clone, PartialEq)]
pub struct Assembly {
    /// The italic correction of the assembled glyph.
    pub italic: f32,
    /// At most [`MAX_PARTS`] parts, bottom (left) first.
    pub parts: Vec<Part>,
}

/// A math font, as the caller reads it. Every value is in the font's units (see [`MathFont::units_per_em`]); a method returns
/// `None` where the font has no such value (no MATH table, no glyph), and the layout falls back as MathML Core 5 says.
pub trait MathFont {
    /// The font's units per em (`head.unitsPerEm`); a font that gives 0 is refused by the layout.
    fn units_per_em(&self) -> u16;
    /// The glyph of a character (the font's `cmap`), `None` when it has none.
    fn glyph(&self, c: char) -> Option<GlyphId>;
    /// How far a glyph moves the pen (`hmtx`).
    fn advance(&self, glyph: GlyphId) -> f32;
    /// A glyph's ink box; `None` for a glyph that draws nothing (a space).
    fn bounds(&self, glyph: GlyphId) -> Option<Bounds>;
    /// Whether the font has a MATH table at all.
    fn has_math(&self) -> bool;
    /// A constant of the MATH table, `None` when the font has no MATH table.
    fn constant(&self, constant: Constant) -> Option<f32>;
    /// A glyph's italic correction (MathItalicsCorrectionInfo), `None` when it has none.
    fn italic_correction(&self, glyph: GlyphId) -> Option<f32>;
    /// The size variants of a glyph along `axis` (MathVariants, MathGlyphConstruction), each with its height (or width), from
    /// the smallest; at most [`MAX_VARIANTS`] are read. Empty when it has none.
    fn variants(&self, glyph: GlyphId, axis: Axis) -> Vec<(GlyphId, f32)>;
    /// The glyph assembly of a glyph along `axis` (MathGlyphConstruction's GlyphAssembly), at most [`MAX_PARTS`] parts; `None`
    /// when it has none.
    fn assembly(&self, glyph: GlyphId, axis: Axis) -> Option<Assembly>;
    /// MathVariants' `minConnectorOverlap`: how much two parts of an assembly overlap at least; 0 when the font has no MATH
    /// table.
    fn min_connector_overlap(&self) -> f32;
    /// `OS/2.sxHeight`, for the fallbacks of MathML Core 5.1 and for `ex`; `None` when the font has none.
    fn x_height(&self) -> Option<f32>;
    /// `post.underlineThickness`: MathML Core's "default rule thickness"; `None` when the font has none.
    fn underline_thickness(&self) -> Option<f32>;
    /// `OS/2.ySubscriptYOffset` and `OS/2.ySuperscriptYOffset`, fallbacks of two constants; `None` when the font has none.
    fn subscript_offsets(&self) -> Option<(f32, f32)>;
    /// A glyph's top accent attachment (MathTopAccentAttachment): where along its advance an accent over it is centred;
    /// `None` when the table does not cover it (half its advance is used then).
    fn top_accent_attachment(&self, glyph: GlyphId) -> Option<f32>;
    /// The kern of a glyph at a corner at `height` (font units, up from its baseline) from the MATH table's MathKernInfo
    /// (OpenType 1.9.1, MathKern: the value of the band the height is in); `None` when the table does not cover it (0 is used
    /// then). A font with no such table need not answer.
    fn kern(&self, glyph: GlyphId, corner: Corner, height: f32) -> Option<f32> {
        let _ = (glyph, corner, height);
        None
    }
    /// Another form of a glyph from the font's GSUB features for math (OpenType Layout Tag Registry: `ssty`, `dtls`, `flac`),
    /// `None` when the font has none for it. A font with no GSUB need not answer.
    fn form(&self, glyph: GlyphId, form: GlyphForm) -> Option<GlyphId> {
        let _ = (glyph, form);
        None
    }
    /// `text` shaped by the font's own rules (its GSUB and GPOS: kerning, ligatures, marks placed), as a browser shapes a
    /// token's text: each glyph with its advance and offset, in font units. `None` when the font is not shaped (the layout then
    /// sets the text glyph by glyph from the `cmap`), or when a character has no glyph.
    fn shape(&self, text: &str) -> Option<Vec<Shaped>> {
        let _ = text;
        None
    }
    /// Another font for `text`, a token's text with a character this font lacks: the caller's choice (its own fallback order
    /// for text), with a key of the caller's own, at least 1, that the drawing's glyphs of that font carry
    /// ([`crate::output::drawing::Glyph::font`]). `None` when there is none: the formula is refused
    /// ([`crate::LayoutError::MissingGlyph`]). The font answered need not have a MATH table.
    fn fallback(&self, text: &str) -> Option<(u16, Box<dyn MathFont + '_>)> {
        let _ = text;
        None
    }
}

/// A glyph of a run shaped by the font ([`MathFont::shape`]), in font units.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Shaped {
    /// The glyph.
    pub glyph: GlyphId,
    /// How far it moves the pen (kerning included).
    pub advance: f32,
    /// Where it is drawn from the pen, along x.
    pub x_offset: f32,
    /// Where it is drawn from the baseline, up.
    pub y_offset: f32,
}

/// A corner of a glyph, for its math kern (MathKernInfoRecord's four kerns).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Corner {
    /// Where a superscript meets a base.
    TopRight,
    /// Where a superscript meets the base before it.
    TopLeft,
    /// Where a subscript meets a base.
    BottomRight,
    /// Where a subscript meets the base before it.
    BottomLeft,
}

/// A form of a glyph that a math font's GSUB gives (OpenType Layout Tag Registry, "Tags for math processing").
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum GlyphForm {
    /// `ssty`: the script-style form for script level 1 or 2 (the first or second alternate; "currently, only the first two
    /// alternates are used").
    Script(u8),
    /// `dtls`: the dotless form of i, j and their mathematical styles, to put an accent over.
    Dotless,
    /// `flac`: the flattened form of an accent, over a base higher than FlattenedAccentBaseHeight.
    Flattened,
}

/// The constants the layout uses, read from the font with MathML Core's fallbacks (5.1 "Layout constants") and turned into em,
/// so that a node scales them by its own font size. The percentages are fractions (0.71, not 71).
#[derive(Debug, Clone, Copy, PartialEq)]
#[allow(missing_docs)] // each is the constant of that name of MathML Core 5.1, in em
pub struct Constants {
    pub script_percent_scale_down: f32,
    pub script_script_percent_scale_down: f32,
    pub display_operator_min_height: f32,
    pub axis_height: f32,
    pub subscript_shift_down: f32,
    pub subscript_top_max: f32,
    pub subscript_baseline_drop_min: f32,
    pub superscript_shift_up: f32,
    pub superscript_shift_up_cramped: f32,
    pub superscript_bottom_min: f32,
    pub superscript_baseline_drop_max: f32,
    pub sub_superscript_gap_min: f32,
    pub superscript_bottom_max_with_subscript: f32,
    pub space_after_script: f32,
    pub stack_top_shift_up: f32,
    pub stack_top_display_style_shift_up: f32,
    pub stack_bottom_shift_down: f32,
    pub stack_bottom_display_style_shift_down: f32,
    pub stack_gap_min: f32,
    pub stack_display_style_gap_min: f32,
    pub fraction_numerator_shift_up: f32,
    pub fraction_numerator_display_style_shift_up: f32,
    pub fraction_denominator_shift_down: f32,
    pub fraction_denominator_display_style_shift_down: f32,
    pub fraction_numerator_gap_min: f32,
    pub fraction_num_display_style_gap_min: f32,
    pub fraction_rule_thickness: f32,
    pub fraction_denominator_gap_min: f32,
    pub fraction_denom_display_style_gap_min: f32,
    pub radical_vertical_gap: f32,
    pub radical_display_style_vertical_gap: f32,
    pub radical_rule_thickness: f32,
    pub radical_extra_ascender: f32,
    pub radical_kern_before_degree: f32,
    pub radical_kern_after_degree: f32,
    pub radical_degree_bottom_raise_percent: f32,
    pub accent_base_height: f32,
    /// FlattenedAccentBaseHeight: an accent over a base higher than this takes its `flac` form (OpenType, MathConstants);
    /// MathML Core has no fallback (it does not flatten): infinite, never, when the font has none.
    pub flattened_accent_base_height: f32,
    pub upper_limit_gap_min: f32,
    pub upper_limit_baseline_rise_min: f32,
    pub lower_limit_gap_min: f32,
    pub lower_limit_baseline_drop_min: f32,
    pub stretch_stack_top_shift_up: f32,
    pub stretch_stack_bottom_shift_down: f32,
    pub stretch_stack_gap_above_min: f32,
    pub stretch_stack_gap_below_min: f32,
    pub overbar_vertical_gap: f32,
    pub overbar_rule_thickness: f32,
    pub overbar_extra_ascender: f32,
    pub underbar_vertical_gap: f32,
    pub underbar_rule_thickness: f32,
    pub underbar_extra_descender: f32,
    /// `OS/2.sxHeight` in em, or half an em when the font has none (for `ex`).
    pub x_height: f32,
}

impl Constants {
    /// The constants of `font` in em (MathML Core 5.1): each read from the MATH table, or its fallback when the font has none.
    /// `None` for a font with no units per em.
    pub fn read(font: &dyn MathFont) -> Option<Self> {
        use Constant as C;
        let upem = f32::from(font.units_per_em());
        if upem < 1.0 {
            return None;
        }
        // a value of the font in em, finite, within the bounds of a length
        let em = |units: f32| {
            let v = units / upem;
            if v.is_finite() {
                v.clamp(-crate::limits::MAX_LENGTH_EM, crate::limits::MAX_LENGTH_EM)
            } else {
                0.0
            }
        };
        let get = |c: Constant| font.constant(c).map(em);
        // "Default fallback constant": 0; "default rule thickness": post.underlineThickness or that
        let rule = font.underline_thickness().map_or(0.0, em);
        let x_height = font.x_height().map(em);
        let sx = x_height.unwrap_or(0.0);
        let (sub_offset, sup_offset) = font.subscript_offsets().map_or((0.0, 0.0), |(b, p)| (em(b), em(p)));
        let percent = |c: Constant, fallback: f32| match font.constant(c) {
            Some(v) if v > 0.0 && v.is_finite() => (v / 100.0).min(10.0),
            _ => fallback,
        };
        Some(Self {
            script_percent_scale_down: percent(C::ScriptPercentScaleDown, 0.71),
            script_script_percent_scale_down: percent(C::ScriptScriptPercentScaleDown, 0.5041),
            display_operator_min_height: get(C::DisplayOperatorMinHeight).unwrap_or(0.0),
            axis_height: get(C::AxisHeight).unwrap_or(sx / 2.0),
            subscript_shift_down: get(C::SubscriptShiftDown).unwrap_or(sub_offset),
            subscript_top_max: get(C::SubscriptTopMax).unwrap_or(0.8 * sx),
            subscript_baseline_drop_min: get(C::SubscriptBaselineDropMin).unwrap_or(0.0),
            superscript_shift_up: get(C::SuperscriptShiftUp).unwrap_or(sup_offset),
            superscript_shift_up_cramped: get(C::SuperscriptShiftUpCramped).unwrap_or(0.0),
            superscript_bottom_min: get(C::SuperscriptBottomMin).unwrap_or(0.25 * sx),
            superscript_baseline_drop_max: get(C::SuperscriptBaselineDropMax).unwrap_or(0.0),
            sub_superscript_gap_min: get(C::SubSuperscriptGapMin).unwrap_or(4.0 * rule),
            superscript_bottom_max_with_subscript: get(C::SuperscriptBottomMaxWithSubscript).unwrap_or(0.8 * sx),
            space_after_script: get(C::SpaceAfterScript).unwrap_or(1.0 / 24.0),
            stack_top_shift_up: get(C::StackTopShiftUp).unwrap_or(0.0),
            stack_top_display_style_shift_up: get(C::StackTopDisplayStyleShiftUp).unwrap_or(0.0),
            stack_bottom_shift_down: get(C::StackBottomShiftDown).unwrap_or(0.0),
            stack_bottom_display_style_shift_down: get(C::StackBottomDisplayStyleShiftDown).unwrap_or(0.0),
            stack_gap_min: get(C::StackGapMin).unwrap_or(3.0 * rule),
            stack_display_style_gap_min: get(C::StackDisplayStyleGapMin).unwrap_or(7.0 * rule),
            fraction_numerator_shift_up: get(C::FractionNumeratorShiftUp).unwrap_or(0.0),
            fraction_numerator_display_style_shift_up: get(C::FractionNumeratorDisplayStyleShiftUp).unwrap_or(0.0),
            fraction_denominator_shift_down: get(C::FractionDenominatorShiftDown).unwrap_or(0.0),
            fraction_denominator_display_style_shift_down: get(C::FractionDenominatorDisplayStyleShiftDown)
                .unwrap_or(0.0),
            fraction_numerator_gap_min: get(C::FractionNumeratorGapMin).unwrap_or(rule),
            fraction_num_display_style_gap_min: get(C::FractionNumDisplayStyleGapMin).unwrap_or(3.0 * rule),
            fraction_rule_thickness: get(C::FractionRuleThickness).unwrap_or(rule),
            fraction_denominator_gap_min: get(C::FractionDenominatorGapMin).unwrap_or(rule),
            fraction_denom_display_style_gap_min: get(C::FractionDenomDisplayStyleGapMin).unwrap_or(3.0 * rule),
            radical_vertical_gap: get(C::RadicalVerticalGap).unwrap_or(1.25 * rule),
            radical_display_style_vertical_gap: get(C::RadicalDisplayStyleVerticalGap).unwrap_or(rule + 0.25 * sx),
            radical_rule_thickness: get(C::RadicalRuleThickness).unwrap_or(rule),
            radical_extra_ascender: get(C::RadicalExtraAscender).unwrap_or(rule),
            radical_kern_before_degree: get(C::RadicalKernBeforeDegree).unwrap_or(5.0 / 18.0),
            radical_kern_after_degree: get(C::RadicalKernAfterDegree).unwrap_or(-10.0 / 18.0),
            radical_degree_bottom_raise_percent: percent(C::RadicalDegreeBottomRaisePercent, 0.6),
            accent_base_height: get(C::AccentBaseHeight).unwrap_or(sx),
            flattened_accent_base_height: get(C::FlattenedAccentBaseHeight).unwrap_or(f32::INFINITY),
            upper_limit_gap_min: get(C::UpperLimitGapMin).unwrap_or(0.0),
            upper_limit_baseline_rise_min: get(C::UpperLimitBaselineRiseMin).unwrap_or(0.0),
            lower_limit_gap_min: get(C::LowerLimitGapMin).unwrap_or(0.0),
            lower_limit_baseline_drop_min: get(C::LowerLimitBaselineDropMin).unwrap_or(0.0),
            stretch_stack_top_shift_up: get(C::StretchStackTopShiftUp).unwrap_or(0.0),
            stretch_stack_bottom_shift_down: get(C::StretchStackBottomShiftDown).unwrap_or(0.0),
            stretch_stack_gap_above_min: get(C::StretchStackGapAboveMin).unwrap_or(0.0),
            stretch_stack_gap_below_min: get(C::StretchStackGapBelowMin).unwrap_or(0.0),
            overbar_vertical_gap: get(C::OverbarVerticalGap).unwrap_or(3.0 * rule),
            overbar_rule_thickness: get(C::OverbarRuleThickness).unwrap_or(rule),
            overbar_extra_ascender: get(C::OverbarExtraAscender).unwrap_or(rule),
            underbar_vertical_gap: get(C::UnderbarVerticalGap).unwrap_or(3.0 * rule),
            underbar_rule_thickness: get(C::UnderbarRuleThickness).unwrap_or(rule),
            underbar_extra_descender: get(C::UnderbarExtraDescender).unwrap_or(rule),
            x_height: x_height.filter(|x| *x > 0.0).unwrap_or(0.5),
        })
    }
}

#[cfg(test)]
pub(crate) mod test_font {
    //! A font made in code for the tests: every glyph a box whose size the test sets, every MATH constant settable, as the
    //! fonts of WPT's `fonts/math` are made (`mathml/tools/utils/mathfont.py`: 1 000 units per em, one constant set, the
    //! rest 0).

    use std::collections::HashMap;

    use super::{Assembly, Axis, Bounds, Constant, Corner, GlyphForm, GlyphId, MathFont};

    /// A glyph: advance, ascent, descent, italic correction, in font units.
    #[derive(Clone, Copy)]
    pub struct Shape {
        pub advance: f32,
        pub ascent: f32,
        pub descent: f32,
        pub italic: f32,
    }

    #[derive(Clone)]
    pub struct TestFont {
        pub upem: u16,
        pub glyphs: HashMap<char, (GlyphId, Shape)>,
        pub constants: HashMap<u8, f32>,
        pub math: bool,
        pub variants: HashMap<u16, Vec<(GlyphId, f32)>>,
        pub horizontal_variants: HashMap<u16, Vec<(GlyphId, f32)>>,
        pub assemblies: HashMap<(u16, bool), Assembly>,
        pub overlap: f32,
        pub shapes: HashMap<u16, Shape>,
        pub x_height: Option<f32>,
        pub rule: Option<f32>,
        pub accents: HashMap<u16, f32>,
        /// Math kerns: by glyph and corner, the bands (the upper bound of each but the last, and its kern), lowest first.
        pub kerns: HashMap<(u16, Corner), Vec<(f32, f32)>>,
        /// GSUB forms.
        pub forms: HashMap<(u16, GlyphForm), GlyphId>,
        /// A font of text for what this one lacks, given with key 1 when it has every character asked for.
        pub other: Option<Box<TestFont>>,
    }

    impl TestFont {
        /// 1 000 units per em, every constant 0, a MATH table, and the letters, digits and a few signs each a box of one em
        /// (advance), 700 units up (ascent) and none down; `√` 1 000 up and 200 down.
        pub fn new() -> Self {
            let mut font = Self {
                upem: 1000,
                glyphs: HashMap::new(),
                constants: HashMap::new(),
                math: true,
                variants: HashMap::new(),
                horizontal_variants: HashMap::new(),
                assemblies: HashMap::new(),
                overlap: 0.0,
                shapes: HashMap::new(),
                x_height: Some(500.0),
                rule: Some(50.0),
                accents: HashMap::new(),
                kerns: HashMap::new(),
                forms: HashMap::new(),
                other: None,
            };
            let box_shape = Shape {
                advance: 1000.0,
                ascent: 700.0,
                descent: 0.0,
                italic: 0.0,
            };
            for c in ('a'..='z')
                .chain('A'..='Z')
                .chain('0'..='9')
                .chain("+=−()[],|∑∫".chars())
            {
                font.set(c, box_shape);
            }
            // the italic letters of the Mathematical Alphanumeric Symbols, as most math fonts have them
            for c in 'a'..='z' {
                if let Some(italic) = crate::variant::transform(c, crate::read::MathVariant::Italic) {
                    font.set(italic, box_shape);
                }
            }
            font.set(
                '√',
                Shape {
                    advance: 800.0,
                    ascent: 1000.0,
                    descent: 200.0,
                    italic: 0.0,
                },
            );
            font.set(
                ' ',
                Shape {
                    ascent: 0.0,
                    ..box_shape
                },
            );
            font
        }

        pub fn set(&mut self, c: char, shape: Shape) -> GlyphId {
            let id = match self.glyphs.get(&c) {
                Some((id, _)) => *id,
                None => GlyphId(self.glyphs.len() as u16 + 1),
            };
            self.glyphs.insert(c, (id, shape));
            self.shapes.insert(id.0, shape);
            id
        }

        /// A glyph that is no character's (a size variant).
        pub fn add_shape(&mut self, shape: Shape) -> GlyphId {
            let id = GlyphId(1000 + self.shapes.len() as u16);
            self.shapes.insert(id.0, shape);
            id
        }

        pub fn with(mut self, constant: Constant, value: f32) -> Self {
            self.constants.insert(constant as u8, value);
            self
        }
    }

    impl MathFont for TestFont {
        fn units_per_em(&self) -> u16 {
            self.upem
        }
        fn glyph(&self, c: char) -> Option<GlyphId> {
            self.glyphs.get(&c).map(|(id, _)| *id)
        }
        fn advance(&self, glyph: GlyphId) -> f32 {
            self.shapes.get(&glyph.0).map_or(0.0, |s| s.advance)
        }
        fn bounds(&self, glyph: GlyphId) -> Option<Bounds> {
            let s = self.shapes.get(&glyph.0)?;
            (s.ascent + s.descent > 0.0).then_some(Bounds {
                x_min: 0.0,
                y_min: -s.descent,
                x_max: s.advance,
                y_max: s.ascent,
            })
        }
        fn has_math(&self) -> bool {
            self.math
        }
        fn constant(&self, constant: Constant) -> Option<f32> {
            self.math
                .then(|| self.constants.get(&(constant as u8)).copied().unwrap_or(0.0))
        }
        fn italic_correction(&self, glyph: GlyphId) -> Option<f32> {
            self.shapes.get(&glyph.0).map(|s| s.italic).filter(|i| *i != 0.0)
        }
        fn variants(&self, glyph: GlyphId, axis: Axis) -> Vec<(GlyphId, f32)> {
            let table = match axis {
                Axis::Vertical => &self.variants,
                Axis::Horizontal => &self.horizontal_variants,
            };
            table.get(&glyph.0).cloned().unwrap_or_default()
        }
        fn assembly(&self, glyph: GlyphId, axis: Axis) -> Option<Assembly> {
            self.assemblies.get(&(glyph.0, axis == Axis::Vertical)).cloned()
        }
        fn min_connector_overlap(&self) -> f32 {
            self.overlap
        }
        fn x_height(&self) -> Option<f32> {
            self.x_height
        }
        fn underline_thickness(&self) -> Option<f32> {
            self.rule
        }
        fn subscript_offsets(&self) -> Option<(f32, f32)> {
            None
        }
        fn top_accent_attachment(&self, glyph: GlyphId) -> Option<f32> {
            self.accents.get(&glyph.0).copied()
        }
        fn kern(&self, glyph: GlyphId, corner: Corner, height: f32) -> Option<f32> {
            // OpenType's MathKern: the band whose lower bound is the last correction height at or below the height
            let bands = self.kerns.get(&(glyph.0, corner))?;
            bands
                .iter()
                .find(|(top, _)| height < *top)
                .or(bands.last())
                .map(|(_, k)| *k)
        }
        fn form(&self, glyph: GlyphId, form: GlyphForm) -> Option<GlyphId> {
            self.forms.get(&(glyph.0, form)).copied()
        }
        fn fallback(&self, text: &str) -> Option<(u16, Box<dyn MathFont + '_>)> {
            let other = self.other.as_ref()?;
            text.chars()
                .filter(|c| !c.is_whitespace())
                .all(|c| other.glyph(c).is_some())
                .then(|| (1, Box::new((**other).clone()) as Box<dyn MathFont>))
        }
    }
}
