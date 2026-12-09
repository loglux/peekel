use crate::FontData;
use crate::GlyphId;
use crate::{HintingCache, UNITS_PER_EM};
use kurbo::{Affine, BezPath};
use siphasher::sip128::{Hasher128, SipHasher13};
use skrifa::font::Kind;
use skrifa::raw::model::attribute::Style;
use skrifa::raw::model::charmap::Encoding;
use skrifa::raw::ps::cff::CffFontRef;
use skrifa::raw::{FontRef, TableProvider};
use skrifa::{
    DrawMemory, Font, GlyphSource, GlyphSourceOrder, HintOptions, OutlineSource, RasterTarget,
    ScalerFont, Tag,
};
use std::fmt::{Debug, Formatter};
use std::hash::{Hash, Hasher};
use std::ops::Range;
use std::sync::Arc;

mod pen;

use pen::OutlinePath;

#[derive(Clone)]
pub(crate) struct FontProgram(Arc<Inner>);

impl FontProgram {
    pub(crate) fn new(data: FontData, index: u32) -> Option<Self> {
        let data = mended_glyph_table(&data, index).unwrap_or(data);
        let mut font = Font::new(data.clone(), index)?;

        // Some embedded OpenType fonts lack `maxp`, so skrifa finds no glyphs.
        if matches!(font.kind(), Kind::Sfnt(..))
            && font.num_glyphs() == 0
            && let Some(cff) = cff_table_font(&data, index)
        {
            font = cff;
        }

        // Reject invalid `post` versions, which skrifa accepts (pdf.js issue 9462).
        if matches!(font.kind(), Kind::Sfnt(..))
            && font.tables().post().is_ok_and(|p| {
                !matches!(
                    p.version().to_major_minor(),
                    (1, 0) | (2, 0) | (2, 5) | (3, 0)
                )
            })
        {
            return None;
        }

        let scaler = ScalerFont::unhinted(font.clone(), Some(UNITS_PER_EM));

        Some(Self(Arc::new(Inner {
            hash: content_hash(data.as_ref().as_ref(), index),
            data,
            font,
            scaler,
        })))
    }

    pub(crate) fn kind(&self) -> ProgramKind {
        match self.font().kind() {
            Kind::Sfnt(..) => ProgramKind::Sfnt,
            Kind::Cff(..) => ProgramKind::Cff,
            Kind::Type1(_) => ProgramKind::Type1,
        }
    }

    pub(crate) fn content_hash(&self) -> u128 {
        self.0.hash
    }

    pub(crate) fn data(&self) -> &FontData {
        &self.0.data
    }

    pub(crate) fn has_cff_outlines(&self) -> bool {
        self.cff().is_some()
    }

    pub(crate) fn is_cid_keyed(&self) -> bool {
        self.font().is_cid_keyed()
    }

    pub(crate) fn glyph_by_name(&self, name: &str) -> Option<GlyphId> {
        self.font().glyph_by_name(name).map(GlyphId::from_skrifa)
    }

    pub(crate) fn glyph_name(&self, glyph: GlyphId) -> Option<String> {
        let name = self.font().glyph_name(glyph.to_skrifa())?;
        if name.is_synthesized() {
            return None;
        }

        Some(name.as_str().to_string())
    }

    pub(crate) fn glyph_by_cid(&self, cid: u32) -> Option<GlyphId> {
        self.font().glyph_by_cid(cid).map(GlyphId::from_skrifa)
    }

    pub(crate) fn builtin_encoding_glyph(&self, code: u8) -> Option<GlyphId> {
        let font = self.font();
        let glyph = match font.kind() {
            Kind::Type1(t) => t.encoding()?.map(code),
            Kind::Cff(cff, _) => cff.encoding()?.map(code),
            Kind::Sfnt(..) => self.cff()?.encoding()?.map(code),
        };

        glyph.map(GlyphId::from_skrifa)
    }

    pub(crate) fn builtin_encoding_glyph_name(&self, code: u8) -> Option<&str> {
        let font = self.font();
        match font.kind() {
            Kind::Type1(t) => t.encoding()?.glyph_name(code),
            Kind::Cff(cff, _) => cff_glyph_name(&cff, cff.encoding()?.map(code)?),
            Kind::Sfnt(..) => {
                let cff = self.cff()?;
                cff_glyph_name(cff, cff.encoding()?.map(code)?)
            }
        }
    }

    pub(crate) fn cmap_glyph(&self, c: char) -> Option<GlyphId> {
        self.font()
            .charmap()
            .map_unicode(c)
            .map(GlyphId::from_skrifa)
    }

    /// PEEKEL: the vertical form of a glyph (the font's `vert` single substitutions, the feature HarfBuzz applies to vertical
    /// text; not `vrt2`), for vertical text drawn with a font the file does not hold: a CID found through Unicode is the
    /// horizontal form, so the wave dash and the long vowel mark came out as in horizontal text. `None` when the font has none.
    pub(crate) fn vertical_glyph(&self, glyph: GlyphId) -> Option<GlyphId> {
        use skrifa::raw::tables::gsub::{SingleSubst, SubstitutionSubtables};

        let gsub = self.font().tables().gsub().ok()?;
        let features = gsub.feature_list().ok()?;
        let lookups = gsub.lookup_list().ok()?;
        let wanted = glyph.to_skrifa();
        for tag in [Tag::new(b"vert")] {
            for record in features.feature_records().iter().filter(|r| r.feature_tag() == tag) {
                let Ok(feature) = record.feature(features.offset_data()) else {
                    continue;
                };
                for index in feature.lookup_list_indices() {
                    let Ok(lookup) = lookups.lookups().get(usize::from(index.get())) else {
                        continue;
                    };
                    let Ok(SubstitutionSubtables::Single(subtables)) = lookup.subtables() else {
                        continue;
                    };
                    for subtable in subtables.iter().flatten() {
                        let found = match subtable {
                            SingleSubst::Format1(table) => table.coverage().ok().and_then(|c| c.get(wanted)).map(|_| {
                                (wanted.to_u32() as i64 + i64::from(table.delta_glyph_id())).rem_euclid(65536) as u32
                            }),
                            SingleSubst::Format2(table) => table
                                .coverage()
                                .ok()
                                .and_then(|c| c.get(wanted))
                                .and_then(|i| table.substitute_glyph_ids().get(i as usize))
                                .map(|g| g.get().to_u32()),
                            // the formats of 24-bit glyph ids: not met in the fonts looked at
                            _ => None,
                        };
                        if let Some(found) = found {
                            return Some(GlyphId::new(found));
                        }
                    }
                }
            }
        }
        None
    }

    pub(crate) fn cmap_variant_glyph(&self, c: char, selector: char) -> Option<GlyphId> {
        self.font()
            .charmap()
            .map_unicode_variant(c, selector)
            .map(GlyphId::from_skrifa)
    }

    pub(crate) fn cmap_subtables(&self) -> Vec<CmapSubtable<'_>> {
        let charmap = self.font().charmap();
        charmap
            .encodings()
            .filter_map(|encoding| {
                let (platform, encoding_id) = encoding.sfnt_ids()?;
                Some(CmapSubtable {
                    font: self.font(),
                    platform: match platform {
                        0 => CmapPlatform::Unicode,
                        1 => CmapPlatform::Macintosh,
                        3 => CmapPlatform::Windows,
                        _ => CmapPlatform::Other,
                    },
                    encoding_id,
                    encoding,
                })
            })
            .collect()
    }

    pub(crate) fn advance_width(&self, glyph: GlyphId) -> Option<f32> {
        let font = self.sfnt()?;
        let advance = font.glyph_metrics().h_advance(glyph.to_skrifa());

        Some(advance * UNITS_PER_EM / f32::from(font.units_per_em()))
    }

    pub(crate) fn weight(&self) -> Option<u32> {
        let weight = self.sfnt()?.default_attributes().weight.value().round() as u32;
        (weight > 0).then_some(weight)
    }

    pub(crate) fn is_italic(&self) -> bool {
        self.sfnt()
            .is_some_and(|font| font.default_attributes().style != Style::Normal)
    }

    pub(crate) fn is_monospace(&self) -> bool {
        self.sfnt()
            .and_then(|font| font.style_metrics().is_fixed_pitch)
            .unwrap_or(false)
    }

    pub(crate) fn hinted_outline(
        &self,
        glyph: GlyphId,
        ppem: f32,
        cache: &HintingCache,
    ) -> Option<BezPath> {
        // Fonts that need their instructions are drawn by `outline`, which runs them.
        if self.font().is_hint_reliant() {
            return None;
        }

        let scaler = cache.get_or_insert_with(self.content_hash(), ppem, || {
            // Like FreeType's light hinting, TrueType outlines use the auto-hinter.
            let options = match self.font().outline_glyphs().source() {
                Some(OutlineSource::Glyf) => HintOptions::auto(),
                _ => HintOptions::interpreter(),
            };
            let scaler = ScalerFont::hinted(
                self.font().clone(),
                ppem,
                options.with_target(RasterTarget::Light),
            );

            scaler.is_hinted().then_some(scaler)
        })?;

        let mut path = OutlinePath::new();
        scaler
            .outline(glyph.to_skrifa())?
            .draw(DrawMemory::Scratch, &mut path)
            .ok()?;

        Some(Affine::scale(f64::from(UNITS_PER_EM / ppem)) * path.take())
    }

    pub(crate) fn outline(&self, glyph: GlyphId) -> BezPath {
        let mut path = OutlinePath::new();
        if let Some(outline) = self.0.scaler.outline(glyph.to_skrifa()) {
            let _ = outline.draw(DrawMemory::Scratch, &mut path);
        }

        path.take()
    }

    fn font(&self) -> &Font {
        &self.0.font
    }

    fn cff(&self) -> Option<&CffFontRef<'_>> {
        self.font()
            .outline_glyphs_with(GlyphSourceOrder::new(&[GlyphSource::Cff]))
            .cff_font()
    }

    fn sfnt(&self) -> Option<&Font> {
        matches!(self.font().kind(), Kind::Sfnt(..)).then(|| self.font())
    }
}

impl Debug for FontProgram {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        write!(f, "FontProgram {{ .. }}")
    }
}

impl PartialEq for FontProgram {
    fn eq(&self, other: &Self) -> bool {
        self.content_hash() == other.content_hash()
    }
}

impl Eq for FontProgram {}

impl Hash for FontProgram {
    fn hash<H: Hasher>(&self, state: &mut H) {
        state.write_u128(self.content_hash());
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ProgramKind {
    Sfnt,
    Cff,
    Type1,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CmapPlatform {
    Unicode,
    Macintosh,
    Windows,
    Other,
}

pub(crate) struct CmapSubtable<'a> {
    font: &'a Font,
    platform: CmapPlatform,
    encoding_id: u16,
    encoding: Encoding,
}

impl CmapSubtable<'_> {
    pub(crate) fn platform(&self) -> CmapPlatform {
        self.platform
    }

    pub(crate) fn encoding_id(&self) -> u16 {
        self.encoding_id
    }

    pub(crate) fn map(&self, code: u32) -> Option<GlyphId> {
        self.font
            .charmap()
            .map_code(self.encoding, code)
            .map(GlyphId::from_skrifa)
    }
}

struct Inner {
    hash: u128,
    data: FontData,
    font: Font,
    scaler: ScalerFont,
}

fn cff_table_font(data: &FontData, index: u32) -> Option<Font> {
    let bytes = data.as_ref().as_ref();
    let record = *FontRef::from_index(bytes, index)
        .ok()?
        .table_directory()
        .table_records()
        .iter()
        .find(|record| record.tag() == Tag::new(b"CFF "))?;
    let start = record.offset() as usize;
    let range = start..start.checked_add(record.length() as usize)?;
    bytes.get(range.clone())?;

    let table: FontData = Arc::new(TableData {
        font: data.clone(),
        range,
    });
    Font::new(table, 0)
}

struct TableData {
    font: FontData,
    range: Range<usize>,
}

impl AsRef<[u8]> for TableData {
    fn as_ref(&self) -> &[u8] {
        &self.font.as_ref().as_ref()[self.range.clone()]
    }
}

fn cff_glyph_name<'a>(cff: &CffFontRef<'a>, glyph: skrifa::GlyphId) -> Option<&'a str> {
    if cff.is_cid() {
        return None;
    }

    let sid = cff.charset()?.string_id(glyph)?;
    std::str::from_utf8(cff.string(sid)?).ok()
}

pub(crate) fn content_hash(data: &[u8], index: u32) -> u128 {
    let mut state = SipHasher13::new();
    (data, index).hash(&mut state);
    state.finish128().as_u128()
}

/// PEEKEL: a TrueType font whose table of where each glyph begins (`loca`) is broken was not drawn, or only in part. Two kinds were
/// found among pdf.js's test files: a `head` naming neither of the two formats of `loca` (`issue2537r.pdf`: 256, where 1 is meant;
/// each letter a box), and offsets out of order (`issue11131_reduced.pdf`: a glyph ended where the next one begins, so most were
/// empty and "Operating Account" came out "p r ti g"). PDFium and pdf.js draw both. The font is rebuilt in a copy: the format told
/// by the size of `loca` against the number of glyphs, each glyph ending where the nearest offset after its own begins, `glyf`
/// written anew in that order and `loca` of 4 bytes to an offset. `None` when there is nothing to mend (a sound font is used as it
/// is) or it cannot be read.
fn mended_glyph_table(data: &FontData, index: u32) -> Option<FontData> {
    let bytes: &[u8] = data.as_ref().as_ref();
    // a collection is left as it is
    if index != 0 || bytes.get(0..4)? == b"ttcf" {
        return None;
    }
    let u16_at = |at: usize| Some(u16::from_be_bytes(bytes.get(at..at + 2)?.try_into().ok()?));
    let u32_at = |at: usize| Some(u32::from_be_bytes(bytes.get(at..at + 4)?.try_into().ok()?));
    let mut tables: Vec<([u8; 4], &[u8])> = Vec::new();
    for i in 0..usize::from(u16_at(4)?) {
        let record = 12 + 16 * i;
        let tag: [u8; 4] = bytes.get(record..record + 4)?.try_into().ok()?;
        let at = u32_at(record + 8)? as usize;
        let length = u32_at(record + 12)? as usize;
        tables.push((tag, bytes.get(at..at.checked_add(length)?)?));
    }
    let table = |tag: &[u8; 4]| tables.iter().find(|(t, _)| t == tag).map(|(_, b)| *b);
    let head = table(b"head")?;
    let loca = table(b"loca")?;
    let glyf = table(b"glyf")?;
    let glyphs = usize::from(u16::from_be_bytes(table(b"maxp")?.get(4..6)?.try_into().ok()?));
    let named = u16::from_be_bytes(head.get(50..52)?.try_into().ok()?);
    let long = if named <= 1 {
        named == 1
    } else {
        loca.len() >= (glyphs + 1) * 4
    };
    let offsets: Vec<usize> = (0..=glyphs)
        .map(|i| {
            if long {
                Some(u32::from_be_bytes(loca.get(4 * i..4 * i + 4)?.try_into().ok()?) as usize)
            } else {
                Some(usize::from(u16::from_be_bytes(loca.get(2 * i..2 * i + 2)?.try_into().ok()?)) * 2)
            }
        })
        .collect::<Option<_>>()?;
    let in_order = offsets.windows(2).all(|w| w[0] <= w[1]);
    if named <= 1 && in_order {
        return None;
    }
    let mut sorted = offsets.clone();
    sorted.push(glyf.len());
    sorted.sort_unstable();
    sorted.dedup();
    let mut new_glyf: Vec<u8> = Vec::with_capacity(glyf.len());
    let mut new_loca: Vec<u8> = Vec::with_capacity((glyphs + 1) * 4);
    for pair in offsets.windows(2) {
        let (start, next) = (pair[0], pair[1]);
        new_loca.extend_from_slice(&u32::try_from(new_glyf.len()).ok()?.to_be_bytes());
        // a glyph whose next offset is its own is empty (a space), not the glyph after it
        let end = if next == start {
            start
        } else {
            sorted.iter().copied().find(|&o| o > start).unwrap_or(start).min(glyf.len())
        };
        if start < end {
            new_glyf.extend_from_slice(glyf.get(start..end)?);
            if new_glyf.len() % 2 == 1 {
                new_glyf.push(0);
            }
        }
    }
    new_loca.extend_from_slice(&u32::try_from(new_glyf.len()).ok()?.to_be_bytes());
    let mut new_head = head.to_vec();
    new_head.get_mut(50..52)?.copy_from_slice(&1u16.to_be_bytes());
    // the tables again, in their order, `head`, `loca` and `glyf` replaced; checksums are not read
    let parts: Vec<([u8; 4], &[u8])> = tables
        .iter()
        .map(|(tag, b)| {
            let b: &[u8] = match tag {
                b"head" => &new_head,
                b"loca" => &new_loca,
                b"glyf" => &new_glyf,
                _ => b,
            };
            (*tag, b)
        })
        .collect();
    let mut out: Vec<u8> = bytes.get(0..12)?.to_vec();
    let mut at = 12 + 16 * parts.len();
    for (tag, b) in &parts {
        out.extend_from_slice(tag);
        out.extend_from_slice(&0u32.to_be_bytes());
        out.extend_from_slice(&u32::try_from(at).ok()?.to_be_bytes());
        out.extend_from_slice(&u32::try_from(b.len()).ok()?.to_be_bytes());
        at += b.len().next_multiple_of(4);
    }
    for (_, b) in &parts {
        out.extend_from_slice(b);
        out.resize(out.len().next_multiple_of(4), 0);
    }
    Some(Arc::new(out))
}
