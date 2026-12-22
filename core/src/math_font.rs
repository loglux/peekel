//! The math font the formulas of a book are laid out in (`peekel-math`'s `MathFont`, answered here with `skrifa`): its glyphs,
//! metrics and MATH table, and the outlines of its glyphs as SVG paths for drawing a page.
//!
//! Which font: the first installed face of the family `STIX Two Math` (SIL OFL; the app brings it in its folder of fonts, a
//! test or an example names its folder in `PEEKEL_FONTS`), else the first face of a family whose name holds "Math" that has a
//! MATH table (Cambria Math on Windows, a Noto Sans Math the user installed). None: formulas stay linear text
//! (`crate::math`). The font is found once and again after `fontset::reload`.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, RwLock};

use peekel_math::font::{
    Assembly, Axis, Bounds, Constant, Corner, GlyphForm, GlyphId, MAX_PARTS, MAX_VARIANTS, MathFont, Part, Shaped,
};
use resvg::usvg;
use skrifa::instance::{LocationRef, Size};
use skrifa::outline::{DrawSettings, OutlinePen};
use skrifa::raw::TableProvider;
use skrifa::raw::tables::math::{MathConstant, MathGlyphConstruction, PartFlags, StretchAxis};
use skrifa::{FontRef, MetadataProvider};

/// The family preferred.
pub const PREFERRED: &str = "STIX Two Math";

/// The most glyphs whose outlines are kept drawn (`Font::outline`): a book's formulas use a few hundred.
const MAX_KEPT_OUTLINES: usize = 4096;

/// A math font's file and what was drawn of it.
pub struct Font {
    data: Arc<Vec<u8>>,
    index: u32,
    /// Its family, as the font names it.
    pub family: String,
    /// The outlines drawn so far, by glyph: an SVG path in font units, y up.
    outlines: Mutex<HashMap<u16, Arc<str>>>,
    /// The advance, ink box and italic correction of each glyph asked for so far, found once (`Face::metrics`): a CFF font's ink
    /// box is its outline drawn, and `skrifa` reads the CFF table anew for each glyph it is asked of (math/docs/tables.md, "Time").
    metrics: RwLock<HashMap<u16, Metrics>>,
    /// The MATH table's constants, read once (`Face::constant`), by their index in `MathConstants`.
    constants: RwLock<Option<Vec<Option<f32>>>>,
    /// The glyph of each character asked for so far (`Face::glyph`): `skrifa` chooses the `cmap` subtable anew at each call.
    glyphs: RwLock<HashMap<char, Option<GlyphId>>>,
    /// The forms of glyphs asked for so far (`Face::form`): each is a walk over the GSUB's features and lookups.
    forms: RwLock<HashMap<(u16, GlyphForm), Option<GlyphId>>>,
    /// What shaping a run of text needs kept (`Face::shape`), made at the first run; `None` inside when harfrust cannot read
    /// the font.
    shaping: Mutex<Option<Option<Shaping>>>,
    /// The fonts of text taken for tokens this (math) font lacks a character of (`Face::fallback`): a glyph of the drawing
    /// with `font` k is of the k-th (from 1). At most `MAX_FALLBACKS`.
    fallbacks: RwLock<Vec<Arc<Font>>>,
    /// The key chosen for each token's text asked so far (`None`: no font has all its letters).
    chosen: RwLock<HashMap<String, Option<u16>>>,
}

/// The most fonts of text a math font takes characters from: a book needs a few (Cyrillic, CJK, a sign); each is a file read
/// into memory.
const MAX_FALLBACKS: usize = 16;

/// What shaping the math font's runs needs kept: the face as harfrust reads it, its plans (one for each direction, script and
/// language met: making a plan is most of the work of shaping a word), a buffer, and the runs shaped so far.
struct Shaping {
    font: harfrust::Font,
    plans: Vec<harfrust::ShapePlan>,
    buffer: harfrust::Buffer,
    runs: HashMap<String, Option<Vec<Shaped>>>,
}

/// The most runs whose shaping is kept: a book's formulas have a few thousand different tokens.
const MAX_KEPT_RUNS: usize = 8192;

/// A glyph's advance, ink box and italic correction, in font units.
#[derive(Debug, Clone, Copy)]
struct Metrics {
    advance: f32,
    bounds: Option<Bounds>,
    italic: Option<f32>,
    /// The top accent attachment (MathTopAccentAttachment), when the table covers the glyph.
    accent: Option<f32>,
}

/// The most glyphs whose metrics are kept (`Font::metrics`): a book's formulas use a few hundred; a font has at most 65 536.
const MAX_KEPT_METRICS: usize = 8192;

impl std::fmt::Debug for Font {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Font")
            .field("family", &self.family)
            .finish_non_exhaustive()
    }
}

impl Font {
    /// The font in `data` (face `index`), when `skrifa` reads it and it has a MATH table.
    pub fn new(data: Vec<u8>, index: u32) -> Option<Self> {
        let face = FontRef::from_index(&data, index).ok()?;
        face.math().ok()?;
        Self::any(data, index)
    }

    /// The font in `data` (face `index`), when `skrifa` reads it, with or without a MATH table (a font of text a token's
    /// characters are taken from: `Face::fallback`).
    fn any(data: Vec<u8>, index: u32) -> Option<Self> {
        FontRef::from_index(&data, index).ok()?;
        let family = crate::font::family(&data).unwrap_or_default();
        Some(Self {
            data: Arc::new(data),
            index,
            family,
            outlines: Mutex::new(HashMap::new()),
            metrics: RwLock::new(HashMap::new()),
            constants: RwLock::new(None),
            glyphs: RwLock::new(HashMap::new()),
            forms: RwLock::new(HashMap::new()),
            shaping: Mutex::new(None),
            fallbacks: RwLock::new(Vec::new()),
            chosen: RwLock::new(HashMap::new()),
        })
    }

    /// The face read, to answer the layout ([`Face`]).
    pub fn face(&self) -> Option<Face<'_>> {
        let font = FontRef::from_index(self.data.as_slice(), self.index).ok()?;
        Some(Face { font, kept: self })
    }

    /// The outline of `glyph` as SVG path data in font units (y up), drawn once and kept; `None` for a glyph that draws
    /// nothing or that cannot be drawn.
    pub fn outline(&self, glyph: GlyphId) -> Option<Arc<str>> {
        if let Ok(kept) = self.outlines.lock()
            && let Some(path) = kept.get(&glyph.0)
        {
            return Some(Arc::clone(path));
        }
        let face = FontRef::from_index(self.data.as_slice(), self.index).ok()?;
        let outline = face.outline_glyphs().get(skrifa::GlyphId::new(u32::from(glyph.0)))?;
        let mut pen = SvgPath(String::new());
        outline
            .draw(
                DrawSettings::unhinted(Size::unscaled(), LocationRef::default()),
                &mut pen,
            )
            .ok()?;
        if pen.0.is_empty() {
            return None;
        }
        let path: Arc<str> = Arc::from(pen.0);
        if let Ok(mut kept) = self.outlines.lock() {
            if kept.len() >= MAX_KEPT_OUTLINES {
                kept.clear();
            }
            kept.insert(glyph.0, Arc::clone(&path));
        }
        Some(path)
    }

    /// The font of text whose glyphs a drawing marks with `key` (`peekel_math::output::drawing::Glyph::font`, from 1), taken
    /// by `Face::fallback` for a character this font lacks.
    pub fn fallback(&self, key: u16) -> Option<Arc<Font>> {
        let index = usize::from(key).checked_sub(1)?;
        self.fallbacks.read().ok()?.get(index).cloned()
    }

    /// The key of the font of text for `text` (see `Face::fallback`): the core's own choice for a word whose face lacks a
    /// letter (`letters::face_for`, with the math font's family first and faces of its kind after it, serif or sans serif,
    /// the colour/emoji rule of #344 with it), read once and kept.
    fn fallback_for(&self, text: &str) -> Option<u16> {
        if let Ok(chosen) = self.chosen.read()
            && let Some(known) = chosen.get(text)
        {
            return *known;
        }
        let key = self.choose_fallback(text);
        if let Ok(mut chosen) = self.chosen.write() {
            if chosen.len() >= MAX_KEPT_METRICS {
                chosen.clear();
            }
            chosen.insert(text.to_string(), key);
        }
        key
    }

    fn choose_fallback(&self, text: &str) -> Option<u16> {
        // a token of right-to-left and left-to-right letters is not set here (it is neither shaped nor ordered: `Face::shape`);
        // it stays the formula's linear text, which the page orders
        if mixed_directions(text) {
            return None;
        }
        // faces of the math font's kind after it: sans serif after a sans math font (Noto Sans Math), else serif
        let kind = if self.family.to_lowercase().contains("sans") {
            "sans-serif"
        } else {
            "serif"
        };
        let list = format!("{}, {kind}", self.family);
        let chosen = crate::letters::face_for(&list, false, false, text)?;
        let family = chosen.split(',').next()?.trim().to_string();
        if let Ok(kept) = self.fallbacks.read()
            && let Some(at) = kept.iter().position(|f| f.family.eq_ignore_ascii_case(&family))
        {
            return u16::try_from(at + 1).ok();
        }
        let db = crate::svg::fonts();
        let id = crate::measure::face_of(&db, &family, false, false, false)?;
        let font = db
            .with_face_data(id, |data, index| Font::any(data.to_vec(), index))
            .flatten()?;
        let mut kept = self.fallbacks.write().ok()?;
        if kept.len() >= MAX_FALLBACKS {
            return None;
        }
        kept.push(Arc::new(font));
        u16::try_from(kept.len()).ok()
    }

    /// The font's units per em.
    pub fn units_per_em(&self) -> f32 {
        FontRef::from_index(self.data.as_slice(), self.index)
            .ok()
            .and_then(|f| f.head().ok())
            .map_or(1000.0, |h| f32::from(h.units_per_em().max(1)))
    }
}

/// A pen writing SVG path data, numbers rounded to a tenth of a unit.
struct SvgPath(String);

impl SvgPath {
    fn push(&mut self, command: char, points: &[f32]) {
        use std::fmt::Write;
        self.0.push(command);
        for (i, p) in points.iter().enumerate() {
            if i > 0 {
                self.0.push(' ');
            }
            let _ = write!(self.0, "{}", (p * 10.0).round() / 10.0);
        }
    }
}

impl OutlinePen for SvgPath {
    fn move_to(&mut self, x: f32, y: f32) {
        self.push('M', &[x, y]);
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.push('L', &[x, y]);
    }
    fn quad_to(&mut self, cx0: f32, cy0: f32, x: f32, y: f32) {
        self.push('Q', &[cx0, cy0, x, y]);
    }
    fn curve_to(&mut self, cx0: f32, cy0: f32, cx1: f32, cy1: f32, x: f32, y: f32) {
        self.push('C', &[cx0, cy0, cx1, cy1, x, y]);
    }
    fn close(&mut self) {
        self.0.push('Z');
    }
}

/// A math font read for one layout, with what is kept of it across layouts.
pub struct Face<'a> {
    font: FontRef<'a>,
    kept: &'a Font,
}

impl std::fmt::Debug for Face<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Face").finish_non_exhaustive()
    }
}

impl Face<'_> {
    fn gid(glyph: GlyphId) -> skrifa::GlyphId {
        skrifa::GlyphId::new(u32::from(glyph.0))
    }

    /// How `glyph` is stretched along `axis` (MathVariants), `None` when the font does not stretch it so.
    fn construction(&self, glyph: GlyphId, axis: Axis) -> Option<MathGlyphConstruction<'_>> {
        let variants = self.font.math().ok()?.math_variants().ok()?;
        let axis = match axis {
            Axis::Vertical => StretchAxis::Vertical,
            Axis::Horizontal => StretchAxis::Horizontal,
        };
        variants.glyph_construction(Self::gid(glyph), axis)
    }

    /// The advance, ink box and italic correction of `glyph`, found once per font.
    fn metrics(&self, glyph: GlyphId) -> Metrics {
        if let Ok(kept) = self.kept.metrics.read()
            && let Some(found) = kept.get(&glyph.0)
        {
            return *found;
        }
        let metrics = self.font.glyph_metrics(Size::unscaled(), LocationRef::default());
        let gid = Self::gid(glyph);
        let bounds = metrics.bounds(gid).and_then(|b| {
            (b.x_max > b.x_min || b.y_max > b.y_min).then_some(Bounds {
                x_min: b.x_min,
                y_min: b.y_min,
                x_max: b.x_max,
                y_max: b.y_max,
            })
        });
        let italic = (|| {
            let info = self.font.math().ok()?.math_glyph_info().ok()?;
            let corrections = info.math_italics_correction_info()?.ok()?;
            corrections.correction(gid).map(|v| v as f32)
        })();
        let accent = (|| {
            let info = self.font.math().ok()?.math_glyph_info().ok()?;
            let attachments = info.math_top_accent_attachment()?.ok()?;
            attachments.attachment(gid).map(|v| v as f32)
        })();
        let found = Metrics {
            advance: metrics.advance_width(gid).unwrap_or(0.0),
            bounds,
            italic,
            accent,
        };
        if let Ok(mut kept) = self.kept.metrics.write() {
            if kept.len() >= MAX_KEPT_METRICS {
                kept.clear();
            }
            kept.insert(glyph.0, found);
        }
        found
    }

    /// The constant of index `index` of the MATH table (`None` when it cannot be read), all of them read once per font.
    fn constant_at(&self, index: usize) -> Option<f32> {
        if let Ok(kept) = self.kept.constants.read()
            && let Some(found) = kept.as_ref()
        {
            return found.get(index).copied().flatten();
        }
        self.constants()?.get(index).copied().flatten()
    }

    /// Every constant of the MATH table by its index (`None` for one it cannot read), read and kept.
    fn constants(&self) -> Option<Vec<Option<f32>>> {
        let math = self.font.math().ok()?;
        let constants = math.math_constants().ok()?;
        let swapped = math.has_swapped_min_heights();
        let all: Vec<Option<f32>> = (0..=(Constant::RadicalDegreeBottomRaisePercent as u8))
            .map(|index| {
                // Cambria Math's two minimum heights are swapped in the builds Windows ships (read-fonts, harfbuzz#4653)
                let index = match (index, swapped) {
                    (i, true) if i == Constant::DisplayOperatorMinHeight as u8 => {
                        Constant::DelimitedSubFormulaMinHeight as u8
                    }
                    (i, true) if i == Constant::DelimitedSubFormulaMinHeight as u8 => {
                        Constant::DisplayOperatorMinHeight as u8
                    }
                    (i, _) => i,
                };
                MathConstant::new(index).map(|which| constants.constant(which) as f32)
            })
            .collect();
        if let Ok(mut kept) = self.kept.constants.write() {
            *kept = Some(all.clone());
        }
        Some(all)
    }
}

/// The most lookups of one feature looked at, and the most subtables of a lookup (a font has a few; a broken one could list
/// 65 535).
const MAX_LOOKUPS: usize = 64;

impl Face<'_> {
    /// The form `form` of `glyph` from the GSUB: the lookups of the feature's records (whatever script they are under: a math
    /// font puts them under `math` or `DFLT`), single substitutions (any format) and alternate substitutions (the alternate
    /// of `ssty`'s level, the last one when there are fewer), the first lookup that covers the glyph deciding.
    fn substitute(&self, glyph: GlyphId, form: GlyphForm) -> Option<GlyphId> {
        use skrifa::raw::tables::gsub::{AlternateSubst, SingleSubst, SubstitutionSubtables};
        let tag = skrifa::Tag::new(match form {
            GlyphForm::Script(_) => b"ssty",
            GlyphForm::Dotless => b"dtls",
            GlyphForm::Flattened => b"flac",
        });
        let alternate = match form {
            GlyphForm::Script(level) => usize::from(level.clamp(1, 2) - 1),
            _ => 0,
        };
        let gsub = self.font.gsub().ok()?;
        let features = gsub.feature_list().ok()?;
        let lookups = gsub.lookup_list().ok()?.lookups();
        let gid = Self::gid(glyph);
        let mut indices: Vec<u16> = Vec::new();
        for record in features.feature_records() {
            if record.feature_tag() != tag {
                continue;
            }
            if let Ok(feature) = record.feature(features.offset_data()) {
                for index in feature.lookup_list_indices().iter().take(MAX_LOOKUPS) {
                    if !indices.contains(&index.get()) {
                        indices.push(index.get());
                    }
                }
            }
        }
        for index in indices.into_iter().take(MAX_LOOKUPS) {
            let Ok(lookup) = lookups.get(usize::from(index)) else {
                continue;
            };
            let found = match lookup.subtables().ok()? {
                SubstitutionSubtables::Single(subtables) => {
                    subtables.iter().take(MAX_LOOKUPS).flatten().find_map(|s| {
                        let to = match &s {
                            SingleSubst::Format1(f) => {
                                f.coverage().ok()?.get(gid)?;
                                let to = i64::from(gid.to_u32()) + i64::from(f.delta_glyph_id());
                                u32::try_from(to.rem_euclid(65_536)).ok()?
                            }
                            SingleSubst::Format2(f) => {
                                let at = f.coverage().ok()?.get(gid)?;
                                u32::from(f.substitute_glyph_ids().get(at as usize)?.get().to_u16())
                            }
                            SingleSubst::Format3(f) => {
                                f.coverage().ok()?.get(gid)?;
                                let to = i64::from(gid.to_u32()) + i64::from(f.delta_glyph_id().to_i32());
                                u32::try_from(to.rem_euclid(1 << 24)).ok()?
                            }
                            SingleSubst::Format4(f) => {
                                let at = f.coverage().ok()?.get(gid)?;
                                f.substitute_glyph_ids().get(at as usize)?.get().to_u32()
                            }
                        };
                        Some(to)
                    })
                }
                SubstitutionSubtables::Alternate(subtables) => {
                    subtables.iter().take(MAX_LOOKUPS).flatten().find_map(|s| match &s {
                        AlternateSubst::Format1(f) => {
                            let at = f.coverage().ok()?.get(gid)?;
                            let set = f.alternate_sets().get(at as usize).ok()?;
                            let ids = set.alternate_glyph_ids();
                            ids.get(alternate).or(ids.last()).map(|g| u32::from(g.get().to_u16()))
                        }
                        AlternateSubst::Format2(f) => {
                            let at = f.coverage().ok()?.get(gid)?;
                            let set = f.alternate_sets().get(at as usize).ok()?;
                            let ids = set.alternate_glyph_ids();
                            ids.get(alternate).or(ids.last()).map(|g| g.get().to_u32())
                        }
                    })
                }
                _ => None,
            };
            if let Some(to) = found {
                return u16::try_from(to).ok().map(GlyphId).filter(|g| *g != glyph);
            }
        }
        None
    }
}

impl MathFont for Face<'_> {
    fn units_per_em(&self) -> u16 {
        self.font.head().map_or(0, |h| h.units_per_em())
    }

    fn glyph(&self, c: char) -> Option<GlyphId> {
        if let Ok(kept) = self.kept.glyphs.read()
            && let Some(found) = kept.get(&c)
        {
            return *found;
        }
        let found = self
            .font
            .charmap()
            .map(c)
            .and_then(|id| u16::try_from(id.to_u32()).ok())
            .map(GlyphId);
        if let Ok(mut kept) = self.kept.glyphs.write() {
            if kept.len() >= MAX_KEPT_METRICS {
                kept.clear();
            }
            kept.insert(c, found);
        }
        found
    }

    fn advance(&self, glyph: GlyphId) -> f32 {
        self.metrics(glyph).advance
    }

    fn bounds(&self, glyph: GlyphId) -> Option<Bounds> {
        self.metrics(glyph).bounds
    }

    fn has_math(&self) -> bool {
        self.font.math().is_ok()
    }

    fn constant(&self, constant: Constant) -> Option<f32> {
        self.constant_at(constant as usize)
    }

    fn italic_correction(&self, glyph: GlyphId) -> Option<f32> {
        self.metrics(glyph).italic
    }

    fn variants(&self, glyph: GlyphId, axis: Axis) -> Vec<(GlyphId, f32)> {
        let Some(construction) = self.construction(glyph, axis) else {
            return Vec::new();
        };
        construction
            .math_glyph_variant_records()
            .iter()
            .take(MAX_VARIANTS)
            .map(|r| {
                (
                    GlyphId(r.variant_glyph().to_u16()),
                    f32::from(r.advance_measurement().to_u16()),
                )
            })
            .collect()
    }

    fn assembly(&self, glyph: GlyphId, axis: Axis) -> Option<Assembly> {
        let assembly = self.construction(glyph, axis)?.glyph_assembly()?.ok()?;
        let parts = assembly
            .part_records()
            .iter()
            .take(MAX_PARTS)
            .map(|p| Part {
                glyph: GlyphId(p.glyph_id().to_u16()),
                start_connector: f32::from(p.start_connector_length().to_u16()),
                end_connector: f32::from(p.end_connector_length().to_u16()),
                full_advance: f32::from(p.full_advance().to_u16()),
                extender: p.part_flags().contains(PartFlags::EXTENDER_FLAG),
            })
            .collect();
        Some(Assembly {
            italic: f32::from(assembly.italics_correction().value().to_i16()),
            parts,
        })
    }

    fn min_connector_overlap(&self) -> f32 {
        self.font
            .math()
            .ok()
            .and_then(|m| m.math_variants().ok())
            .map_or(0.0, |v| f32::from(v.min_connector_overlap().to_u16()))
    }

    fn x_height(&self) -> Option<f32> {
        let os2 = self.font.os2().ok()?;
        os2.sx_height().filter(|h| *h > 0).map(f32::from)
    }

    fn underline_thickness(&self) -> Option<f32> {
        let post = self.font.post().ok()?;
        Some(f32::from(post.underline_thickness().to_i16()))
    }

    fn subscript_offsets(&self) -> Option<(f32, f32)> {
        let os2 = self.font.os2().ok()?;
        Some((
            f32::from(os2.y_subscript_y_offset()),
            f32::from(os2.y_superscript_y_offset()),
        ))
    }

    fn top_accent_attachment(&self, glyph: GlyphId) -> Option<f32> {
        self.metrics(glyph).accent
    }

    fn kern(&self, glyph: GlyphId, corner: Corner, height: f32) -> Option<f32> {
        use skrifa::raw::tables::math::MathKernCorner;
        let info = self.font.math().ok()?.math_glyph_info().ok()?.math_kern_info()?.ok()?;
        let corner = match corner {
            Corner::TopRight => MathKernCorner::TopRight,
            Corner::TopLeft => MathKernCorner::TopLeft,
            Corner::BottomRight => MathKernCorner::BottomRight,
            Corner::BottomLeft => MathKernCorner::BottomLeft,
        };
        // a height past i32 (never in a real formula) is the last band's
        let height = if height.is_finite() {
            height.clamp(-1e9, 1e9) as i32
        } else {
            0
        };
        info.kern(Self::gid(glyph), corner)?.kerning(height).map(|k| k as f32)
    }

    fn shape(&self, text: &str) -> Option<Vec<Shaped>> {
        // a run of right-to-left and left-to-right letters needs the bidirectional algorithm first, which this does not do:
        // shaped as one run in the direction guessed, its Latin came out backwards (WPT's direction-token: "\left" as
        // "tfel\"); set glyph by glyph instead
        if mixed_directions(text) {
            return None;
        }
        let mut kept = self.kept.shaping.lock().ok()?;
        let shaping = kept
            .get_or_insert_with(|| {
                let font = harfrust::Font::new(
                    Arc::clone(&self.kept.data) as Arc<dyn AsRef<[u8]> + Send + Sync>,
                    self.kept.index,
                )?;
                Some(Shaping {
                    font,
                    plans: Vec::new(),
                    buffer: harfrust::Buffer::new(),
                    runs: HashMap::new(),
                })
            })
            .as_mut()?;
        if let Some(known) = shaping.runs.get(text) {
            return known.clone();
        }
        let buffer = &mut shaping.buffer;
        buffer.clear();
        buffer.push_str(text);
        buffer.guess_segment_properties();
        let (direction, script) = (buffer.direction(), buffer.script());
        let key = harfrust::ShapePlanKey::new(&shaping.font, script, direction).language(buffer.language());
        let at = match shaping.plans.iter().position(|plan| key.matches(plan)) {
            Some(at) => at,
            None => {
                let plan = harfrust::ShapePlan::new(&shaping.font, direction, script, buffer.language(), &[]);
                shaping.plans.push(plan);
                shaping.plans.len() - 1
            }
        };
        let shaper = harfrust::ShaperFont::new(&shaping.font);
        let done = harfrust::shape(
            &shaper,
            buffer,
            harfrust::ShapeOptions::new().plan(shaping.plans.get(at)),
        );
        // a character the font has no glyph for (glyph 0): not shaped, so that the layout says which
        let run: Option<Vec<Shaped>> = done.ok().and_then(|()| {
            buffer
                .glyph_infos()
                .iter()
                .zip(buffer.glyph_positions())
                .map(|(info, position)| {
                    let glyph = u16::try_from(info.glyph_id).ok().filter(|g| *g != 0)?;
                    Some(Shaped {
                        glyph: GlyphId(glyph),
                        advance: position.x_advance as f32,
                        x_offset: position.x_offset as f32,
                        y_offset: position.y_offset as f32,
                    })
                })
                .collect()
        });
        if shaping.runs.len() >= MAX_KEPT_RUNS {
            shaping.runs.clear();
        }
        shaping.runs.insert(text.to_string(), run.clone());
        run
    }

    fn fallback(&self, text: &str) -> Option<(u16, Box<dyn MathFont + '_>)> {
        let key = self.kept.fallback_for(text)?;
        let font = self.kept.fallback(key)?;
        Some((key, Box::new(Owned(font))))
    }

    fn form(&self, glyph: GlyphId, form: GlyphForm) -> Option<GlyphId> {
        if let Ok(kept) = self.kept.forms.read()
            && let Some(found) = kept.get(&(glyph.0, form))
        {
            return *found;
        }
        let found = self.substitute(glyph, form);
        if let Ok(mut kept) = self.kept.forms.write() {
            if kept.len() >= MAX_KEPT_METRICS {
                kept.clear();
            }
            kept.insert((glyph.0, form), found);
        }
        found
    }
}

/// A font of text taken for a token's characters (`Face::fallback`), answering the layout as the math font does: its
/// glyphs, metrics and shaping (its MATH values, if it has any, are not asked for).
struct Owned(Arc<Font>);

impl MathFont for Owned {
    fn units_per_em(&self) -> u16 {
        self.0.face().map_or(0, |f| f.units_per_em())
    }
    fn glyph(&self, c: char) -> Option<GlyphId> {
        self.0.face()?.glyph(c)
    }
    fn advance(&self, glyph: GlyphId) -> f32 {
        self.0.face().map_or(0.0, |f| f.advance(glyph))
    }
    fn bounds(&self, glyph: GlyphId) -> Option<Bounds> {
        self.0.face()?.bounds(glyph)
    }
    fn has_math(&self) -> bool {
        false
    }
    fn constant(&self, _: Constant) -> Option<f32> {
        None
    }
    fn italic_correction(&self, _: GlyphId) -> Option<f32> {
        None
    }
    fn variants(&self, _: GlyphId, _: Axis) -> Vec<(GlyphId, f32)> {
        Vec::new()
    }
    fn assembly(&self, _: GlyphId, _: Axis) -> Option<Assembly> {
        None
    }
    fn min_connector_overlap(&self) -> f32 {
        0.0
    }
    fn x_height(&self) -> Option<f32> {
        None
    }
    fn underline_thickness(&self) -> Option<f32> {
        None
    }
    fn subscript_offsets(&self) -> Option<(f32, f32)> {
        None
    }
    fn top_accent_attachment(&self, _: GlyphId) -> Option<f32> {
        None
    }
    fn shape(&self, text: &str) -> Option<Vec<Shaped>> {
        self.0.face()?.shape(text)
    }
}

/// Whether `text` has letters of a right-to-left script (Hebrew, Syriac, Arabic, Thaana, N'Ko, ...; their presentation
/// forms; the Arabic mathematical alphabet) and letters of another: one run of it would need the bidirectional algorithm.
fn mixed_directions(text: &str) -> bool {
    let rtl = |c: char| matches!(u32::from(c), 0x0590..=0x08FF | 0xFB1D..=0xFDFF | 0xFE70..=0xFEFF | 0x10800..=0x10FFF | 0x1E800..=0x1EFFF);
    text.chars().any(rtl) && text.chars().any(|c| c.is_alphabetic() && !rtl(c))
}

/// The math font found, `None` before the first look and after `fontset::reload` (`forget`); `Some(None)` when there is none.
static FOUND: RwLock<Option<Option<Arc<Font>>>> = RwLock::new(None);

#[cfg(test)]
thread_local! {
    /// A test's own choice of math font (or of none), for its thread only: what the installed fonts give differs between
    /// machines (Windows has Cambria Math).
    static CHOSEN: std::cell::RefCell<Option<Option<Arc<Font>>>> = const { std::cell::RefCell::new(None) };
}

/// Makes `font` (or none) the math font of this thread's formulas: for tests.
#[cfg(test)]
pub(crate) fn choose_for_thread(font: Option<Arc<Font>>) {
    CHOSEN.with(|chosen| *chosen.borrow_mut() = Some(font));
}

/// This thread's own choice of math font, if a test made one (`choose_for_thread`): for the threads that read a book's parts.
#[cfg(test)]
pub(crate) fn chosen_for_thread() -> Option<Option<Arc<Font>>> {
    CHOSEN.with(|chosen| chosen.borrow().clone())
}

/// The math font formulas are laid out in (see the module), found once.
pub fn font() -> Option<Arc<Font>> {
    #[cfg(test)]
    if let Some(chosen) = CHOSEN.with(|chosen| chosen.borrow().clone()) {
        return chosen;
    }
    if let Ok(found) = FOUND.read()
        && let Some(font) = found.as_ref()
    {
        return font.clone();
    }
    let font = find().map(Arc::new);
    if let Ok(mut found) = FOUND.write() {
        *found = Some(font.clone());
    }
    font
}

/// Lets go of the font found: the next formula looks again.
pub fn forget() {
    if let Ok(mut found) = FOUND.write() {
        *found = None;
    }
}

/// The math font among the installed ones (see the module).
fn find() -> Option<Font> {
    let db = crate::svg::fonts();
    let load = |id| {
        db.with_face_data(id, |data, index| Font::new(data.to_vec(), index))
            .flatten()
    };
    let named = |face: &usvg::fontdb::FaceInfo, wanted: &dyn Fn(&str) -> bool| {
        face.families.iter().any(|(family, _)| wanted(family))
    };
    let preferred = db
        .faces()
        .filter(|face| named(face, &|f| f.eq_ignore_ascii_case(PREFERRED)))
        .find_map(|face| load(face.id));
    preferred.or_else(|| {
        db.faces()
            .filter(|face| named(face, &|f| f.to_lowercase().contains("math")))
            .find_map(|face| load(face.id))
    })
}

#[cfg(test)]
#[allow(clippy::expect_used, clippy::print_stderr)] // a test that cannot read its fixture stops at once; a skipped one says so
pub(crate) mod tests {
    use super::*;

    /// The folder of math fonts for tests (`PEEKEL_MATH_FONTS`: STIX Two Math, Noto Sans Math, Latin Modern Math, Libertinus
    /// Math), or `None` with a note when it is not given: the fonts are not in the repository.
    pub fn math_fonts() -> Option<std::path::PathBuf> {
        let dir = std::env::var_os("PEEKEL_MATH_FONTS").map(std::path::PathBuf::from);
        if dir.is_none() {
            eprintln!("skipped: PEEKEL_MATH_FONTS (a folder with STIXTwoMath-Regular.otf) is not set");
        }
        dir
    }

    /// The font of `file` in the folder of math fonts.
    pub fn font_of(file: &str) -> Option<Font> {
        let path = math_fonts()?.join(file);
        let data = std::fs::read(&path).ok()?;
        Font::new(data, 0)
    }

    #[test]
    fn stix_two_math_answers_the_layout() {
        let Some(font) = font_of("STIXTwoMath-Regular.otf") else {
            return;
        };
        assert_eq!(font.family, "STIX Two Math");
        let face = font.face().expect("read");
        assert_eq!(face.units_per_em(), 1000);
        assert!(face.has_math());
        // its constants as the font has them (read with Python's standard library from its MATH table, 11 December 2026)
        assert_eq!(face.constant(Constant::AxisHeight), Some(258.0));
        assert_eq!(face.constant(Constant::ScriptPercentScaleDown), Some(70.0));
        assert_eq!(face.constant(Constant::FractionRuleThickness), Some(68.0));
        let x = face.glyph('x').expect("x");
        assert!(face.advance(x) > 0.0);
        let italic_f = face.glyph('\u{1D453}').expect("italic f");
        assert!(face.italic_correction(italic_f).is_some_and(|i| i > 0.0));
        // the sum's two size variants, the larger short of DisplayOperatorMinHeight (1 800): it is drawn in display style
        let sum = face.glyph('∑').expect("∑");
        let heights: Vec<f32> = face.variants(sum, Axis::Vertical).iter().map(|v| v.1).collect();
        assert_eq!(heights, [1031.0, 1326.0]);
        assert_eq!(face.constant(Constant::DisplayOperatorMinHeight), Some(1800.0));
        let surd = face.glyph('√').expect("√");
        assert!(face.variants(surd, Axis::Vertical).len() >= 3);
        assert!(font.outline(x).is_some_and(|p| p.starts_with('M')));
        assert!(font.outline(face.glyph(' ').expect("space")).is_none());
    }

    #[test]
    fn stix_two_math_gives_its_forms_and_kerns() {
        let Some(font) = font_of("STIXTwoMath-Regular.otf") else {
            return;
        };
        let face = font.face().expect("read");
        let g = |c: char| face.glyph(c).expect("in the font");
        // ssty (an alternate substitution): x's two script forms, wider than x itself (read 11 December 2026)
        let x = g('x');
        let (s1, s2) = (face.form(x, GlyphForm::Script(1)), face.form(x, GlyphForm::Script(2)));
        assert!(s1.is_some() && s2.is_some() && s1 != s2);
        assert_eq!((face.advance(x), s1.map(|s| face.advance(s))), (479.0, Some(610.0)));
        assert!(font.outline(x) != s1.and_then(|s| font.outline(s)));
        // a level past 2 takes the second
        assert_eq!(face.form(x, GlyphForm::Script(5)), s2);
        // dtls: i, j and the italic ones; flac: the combining hat, tilde and dot, not the spacing ones
        for c in ['i', 'j', '\u{1D456}', '\u{1D457}'] {
            assert!(face.form(g(c), GlyphForm::Dotless).is_some(), "dtls {c}");
        }
        assert!(face.form(g('x'), GlyphForm::Dotless).is_none());
        for c in ['\u{302}', '\u{303}', '\u{307}'] {
            assert!(face.form(g(c), GlyphForm::Flattened).is_some(), "flac {c}");
        }
        assert!(face.form(g('^'), GlyphForm::Flattened).is_none());
        assert_eq!(face.constant(Constant::FlattenedAccentBaseHeight), Some(656.0));
        // MathKernInfo: italic f's bottom right, italic A's top right in two bands
        assert_eq!(face.kern(g('\u{1D453}'), Corner::BottomRight, 0.0), Some(-199.0));
        let a = g('\u{1D434}');
        assert_eq!(face.kern(a, Corner::TopRight, 0.0), Some(58.0));
        assert_eq!(face.kern(a, Corner::TopRight, 600.0), Some(-70.0));
        assert_eq!(face.kern(g('x'), Corner::TopRight, 0.0), None);
        // laid out: a dot over X (higher than FlattenedAccentBaseHeight) flattened, an i under a hat dotless
        let lay = |markup: &str| {
            let document = crate::xml::parse(markup).expect("markup");
            let math = crate::math::read(document.root_element()).expect("read");
            let drawing = peekel_math::layout(&math, &face, 16.0).expect("laid out");
            drawing
                .items
                .iter()
                .filter_map(|i| match i {
                    peekel_math::output::drawing::Item::Glyph(g) => Some(g.id),
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        let dot = lay(r#"<math><mover accent="true"><mi>X</mi><mo>&#x307;</mo></mover></math>"#);
        assert_eq!(dot.get(1).copied(), face.form(g('\u{307}'), GlyphForm::Flattened));
        let hat = lay(r#"<math><mover accent="true"><mi>i</mi><mo>&#x302;</mo></mover></math>"#);
        assert_eq!(hat.first().copied(), face.form(g('\u{1D456}'), GlyphForm::Dotless));
        // a run shaped: "AV" kerned by the font's GPOS (as Chrome sets `<mtext>AVATAR To</mtext>` 8 % narrower than its letters)
        let run = face.shape("AV").expect("shaped");
        assert_eq!(run.iter().map(|s| s.glyph).collect::<Vec<_>>(), [g('A'), g('V')]);
        assert!(run[0].advance < face.advance(g('A')), "{run:?}");
        // a character the font lacks: not shaped
        assert!(face.shape("A\u{4E2D}").is_none());
        // Latin and Hebrew in one run: not shaped (no bidirectional algorithm here)
        assert!(mixed_directions("left \u{05D7}\u{05D5}\u{05E7}"));
        assert!(!mixed_directions("\u{05D7}\u{05D5}\u{05E7} 12") && !mixed_directions("AV"));
        assert!(face.shape("A\u{05D0}").is_none());
    }

    #[test]
    fn a_font_with_no_math_table_is_not_taken() {
        // a TrueType font of the system or none: no MATH table
        assert!(Font::new(b"not a font".to_vec(), 0).is_none());
    }
}
