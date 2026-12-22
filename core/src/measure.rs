//! The width of a piece of text in the font it is drawn in, for a page whose lines must end where the drawing ends them (a book, set
//! justified): the text shaped (`harfrust`, as usvg shapes it) in the face the renderer picks for the family list (`svg::fonts`, with a
//! book's faces the list names: `book_fonts::database_for`), its kerning, ligatures and marks counted as drawn. A word whose face has
//! not all its letters is measured in the face `letters::face_for` chooses for it, as it is drawn there; a letter no face has, and a
//! family list with nothing installed, by the rough table of `page::text_width`.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use resvg::usvg::fontdb::{Database, Family, ID, Query, Stretch, Style, Weight};
use skrifa::instance::{LocationRef, Size};
use skrifa::{FontRef, MetadataProvider};

use crate::page::{Font, text_width};

/// A font file read for measuring: its bytes, the face in it, and what shaping it needs kept (`None` when harfrust cannot read it).
struct Face {
    data: Arc<Vec<u8>>,
    index: u32,
    shaped: Option<Shaping>,
    facts: Facts,
}

/// What a face is, for making it bold or slanted by hand (`synthesis`): its families (a book's face by its own name; a system face
/// may have its name in several languages), its weight, and whether it is upright.
#[derive(Clone)]
struct Facts {
    families: Vec<String>,
    weight: u16,
    upright: bool,
}

/// What a piece of text measures in a face, in units of the size: its width, and whether the face has all its letters.
#[derive(Clone, Copy)]
struct Measured {
    units: f32,
    whole: bool,
}

/// What shaping a face needs kept: its tables found, its plans (one for each direction and script met), and the widths of the
/// pieces of text shaped so far, in units of the size.
struct Shaping {
    /// The face as harfrust reads it (it keeps the tables shaping needs), and its plans, one for each direction, script and
    /// language met: making a plan is most of the work of shaping a word.
    font: harfrust::Font,
    plans: Vec<harfrust::ShapePlan>,
    /// A buffer kept for shaping, cleared for each text (its allocation kept).
    buffer: harfrust::Buffer,
    widths: HashMap<String, Measured>,
    /// Whether the face has a letter, for each letter met.
    has: HashMap<char, bool>,
    units_per_em: f32,
}

/// The most pieces of text a book's face keeps the shaped width of; past it they are forgotten and shaped again.
const KEEP_SHAPED: usize = 50_000;

/// The faces by the font asked for (the family list, bold, italic); `None` for one the database has no face for.
type Faces = HashMap<(String, bool, bool), Option<Face>>;
static FACES: Mutex<Option<Faces>> = Mutex::new(None);

/// The faces read so far let go, after the fonts are read again (`fontset::reload`): a family may now be another file.
pub(crate) fn forget() {
    if let Ok(mut faces) = FACES.lock() {
        *faces = None;
    }
    crate::letters::forget();
    crate::inline::fonts::forget();
}

/// The faces measured in a family list that names the book's face `name` let go (`book_fonts::keep`, when the face is).
pub(crate) fn forget_face(name: &str) {
    if let Ok(mut faces) = FACES.lock()
        && let Some(faces) = faces.as_mut()
    {
        faces.retain(|(families, _, _), _| !families.split(',').any(|f| f.trim() == name));
    }
    crate::letters::forget();
    crate::inline::fonts::forget();
}

/// The width of `text` in `font`, in points. A text whose face has not all its letters is measured in the face it is drawn in
/// (`letters::face_for`: the whole word in a face that has every letter of it).
pub fn width(text: &str, font: &Font) -> f32 {
    width_in(text, font, true) + spacing_of(text, font) + font.before + font.after
}

/// The space `font`'s spacing adds to `text` (`Font::letter_spacing`, `Font::word_spacing`): after each letter, and after each space,
/// as the drawing (SVG's `letter-spacing`, `word-spacing`) and parley (`inline::lines`) add it.
pub(crate) fn spacing_of(text: &str, font: &Font) -> f32 {
    // (tested by `book::letter_spacing_widens_a_word_by_its_letters`)
    if font.letter_spacing == 0.0 && font.word_spacing == 0.0 {
        return 0.0;
    }
    let letters = text.chars().count() as f32;
    let spaces = text.chars().filter(|c| *c == ' ' || *c == '\u{a0}').count() as f32;
    font.letter_spacing * letters + font.word_spacing * spaces
}

/// The width of `text` in `font`, in points; in the face `letters::face_for` chooses when `fall_back` is true and the face has not
/// all its letters, else with such a letter counted by the rough table. A face made bold by hand (`synthesis`) is as wide as it is:
/// the stroke is painted, not advanced (CSS Fonts 4's test `synthetic-bold-does-not-widen-advances`, `docs/internal/css-cascade.md`).
fn width_in(text: &str, font: &Font, fall_back: bool) -> f32 {
    let key = (crate::page::family(font.family.as_deref()), font.bold, font.italic);
    let Some((measured, _)) = in_face(&key, text, font) else {
        return text_width(text, font);
    };
    let units = measured.units;
    if measured.whole || !fall_back {
        return units * font.size;
    }
    // no lock is held: the choosing and the measuring in the face chosen take it
    match crate::letters::face_for(&key.0, font.bold, font.italic, text) {
        Some(list) => {
            let in_list = Font {
                family: Some(list),
                ..font.clone()
            };
            width_in(text, &in_list, false)
        }
        None => units * font.size,
    }
}

/// Whether the face of `font` has every letter of `text` (a text it has not all is drawn in another face, `letters::face_for`);
/// true when no face is found (nothing to choose then).
pub(crate) fn has_all(text: &str, font: &Font) -> bool {
    let key = (crate::page::family(font.family.as_deref()), font.bold, font.italic);
    in_face(&key, text, font).is_none_or(|(measured, _)| measured.whole)
}

/// `has_all` without shaping `text`: only the face's letters looked up (kept for each letter met). For parley's faces
/// (`inline::fonts`), which ask of every piece of a paragraph and shape it themselves.
pub(crate) fn has_letters(text: &str, font: &Font) -> bool {
    let key = (crate::page::family(font.family.as_deref()), font.bold, font.italic);
    let Ok(mut guard) = FACES.lock() else {
        return true;
    };
    let faces = guard.get_or_insert_with(HashMap::new);
    let face = faces.entry(key).or_insert_with_key(|(families, bold, italic)| {
        load(
            &crate::book_fonts::database_for([families.as_str()]),
            families,
            *bold,
            *italic,
        )
    });
    let Some(face) = face.as_mut() else {
        return true;
    };
    let Some(shaping) = face.shaped.as_mut() else {
        return true;
    };
    let data = &face.data;
    let index = face.index;
    let mut skrifa_font: Option<Option<FontRef<'_>>> = None;
    text.chars().filter(|c| !default_ignorable(*c)).all(|c| {
        *shaping.has.entry(c).or_insert_with(|| {
            skrifa_font
                .get_or_insert_with(|| FontRef::from_index(data, index).ok())
                .as_ref()
                .is_some_and(|f| f.charmap().map(c).is_some())
        })
    })
}

/// The families a document named itself in `font` (`Font::named`), each followed by its free stand-ins (`fontset`), as they are
/// drawn: a face of them is made bold or slanted by hand when it has not the weight or slant asked for (`synthesis`).
pub(crate) fn named_families(font: &Font) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for name in font
        .family
        .as_deref()
        .unwrap_or("")
        .split(',')
        .map(str::trim)
        .filter(|n| !n.is_empty())
        .take(font.named)
    {
        out.push(name.to_string());
        out.extend(crate::fontset::analogues(name).iter().map(|f| f.to_string()));
    }
    out
}

/// Whether text in `font` is made bold and whether it is slanted by hand (CSS Fonts 4, `font-synthesis`, as a browser does): when the
/// face the renderer takes for it is a book's own face, or one of the families `named` (`named_families`, of the font the text was
/// given before a face was chosen for a word), and is 200 or more lighter than bold (500 or less for 700), or upright for italic text.
/// Never for a face of the core's own lists, which have their bold and italic or are the system's choice.
pub(crate) fn synthesis(font: &Font, named: &[String]) -> (bool, bool) {
    if !font.bold && !font.italic {
        return (false, false);
    }
    let key = (crate::page::family(font.family.as_deref()), font.bold, font.italic);
    match facts(&key) {
        Some(facts) => by_hand(&facts, font, named),
        None => (false, false),
    }
}

/// `synthesis` for a face known.
fn by_hand(facts: &Facts, font: &Font, named: &[String]) -> (bool, bool) {
    let chosen = facts
        .families
        .iter()
        .any(|family| crate::book_fonts::is_book_face(family) || named.iter().any(|n| n.eq_ignore_ascii_case(family)));
    (
        chosen && font.bold && facts.weight <= 500,
        chosen && font.italic && facts.upright,
    )
}

/// The face of `key` (read when first asked for), or `None`.
fn facts(key: &(String, bool, bool)) -> Option<Facts> {
    let mut guard = FACES.lock().ok()?;
    let faces = guard.get_or_insert_with(HashMap::new);
    let face = faces.entry(key.clone()).or_insert_with_key(|(families, bold, italic)| {
        load(
            &crate::book_fonts::database_for([families.as_str()]),
            families,
            *bold,
            *italic,
        )
    });
    face.as_ref().map(|f| f.facts.clone())
}

/// What `text` measures in the face of `key`, and what the face is; `None` when no face is found.
fn in_face(key: &(String, bool, bool), text: &str, font: &Font) -> Option<(Measured, Facts)> {
    let mut guard = FACES.lock().ok()?;
    let faces = guard.get_or_insert_with(HashMap::new);
    let face = faces.entry(key.clone()).or_insert_with_key(|(families, bold, italic)| {
        load(
            &crate::book_fonts::database_for([families.as_str()]),
            families,
            *bold,
            *italic,
        )
    });
    let face = face.as_mut()?;
    Some((shaped(face, text, font), face.facts.clone()))
}

/// The file of the face the renderer takes for `font` (its family list, bold, italic: `page::family`), as it is read for measuring:
/// its bytes (a face of a collection a file of its own: `inline::fonts::one_face`), its weight and whether it is upright (`None` when no face is found). For the inline layout's
/// own shaper (`inline::fonts`), so that it shapes in the very face measured and drawn, without reading the file again.
pub(crate) fn face_file(font: &Font) -> Option<(Arc<Vec<u8>>, u16, bool)> {
    let key = (crate::page::family(font.family.as_deref()), font.bold, font.italic);
    let mut guard = FACES.lock().ok()?;
    let faces = guard.get_or_insert_with(HashMap::new);
    let face = faces.entry(key).or_insert_with_key(|(families, bold, italic)| {
        load(
            &crate::book_fonts::database_for([families.as_str()]),
            families,
            *bold,
            *italic,
        )
    });
    let face = face.as_ref()?;
    Some((Arc::clone(&face.data), face.facts.weight, face.facts.upright))
}

/// Whether `c` is a default-ignorable code point (Unicode's `Default_Ignorable_Code_Point`: the soft hyphen, the word joiner U+2060
/// Standard Ebooks put by every dash, zero-width spaces and joiners, bidi marks, variation selectors, tags): drawn as nothing, so a face
/// that has not it still has the word (`letters::face_for`), and harfrust shapes it as nothing (its own table, crate-private: the same
/// ranges).
pub(crate) fn default_ignorable(c: char) -> bool {
    matches!(
        u32::from(c),
        0x00AD
            | 0x034F
            | 0x061C
            | 0x115F..=0x1160
            | 0x17B4..=0x17B5
            | 0x180B..=0x180F
            | 0x200B..=0x200F
            | 0x202A..=0x202E
            | 0x2060..=0x206F
            | 0x3164
            | 0xFE00..=0xFE0F
            | 0xFEFF
            | 0xFFA0
            | 0xFFF0..=0xFFF8
            | 0x1BCA0..=0x1BCA3
            | 0x1D173..=0x1D17A
            | 0xE0000..=0xE0FFF
    )
}

/// The width of `text` in a face, in units of the size, as the renderer sets it: shaped (`harfrust`, as `usvg` shapes it), so that
/// its kerning, ligatures and marks are counted as drawn (FreeSerif's "possibilities" is 5 % narrower so than its letters' advances;
/// Georgia gives U+0301 an advance of half an em, and the shaper puts the stress mark over its letter with none), and each word of a
/// justified line stands where the one before it was measured to end; and whether the face has all its letters (a letter it has
/// not, not one drawn as nothing, is counted by the rough table). Kept for each text. Every face is shaped since the stress marks of
/// a Russian book without fonts of its own ran words together (Peekel TV, 10 December 2026); before, the core's faces were measured
/// by their letters' advances.
fn shaped(face: &mut Face, text: &str, font: &Font) -> Measured {
    let Some(shaping) = face.shaped.as_mut() else {
        return Measured {
            units: 0.0,
            whole: true,
        };
    };
    if let Some(known) = shaping.widths.get(text) {
        return *known;
    }
    let data = Arc::clone(&face.data);
    let index = face.index;
    let mut units = 0.0f32;
    if !text.is_empty() {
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
        let shaped = harfrust::shape(
            &shaper,
            buffer,
            harfrust::ShapeOptions::new().plan(Some(&shaping.plans[at])),
        );
        if shaped.is_ok() {
            let advances: Vec<f32> = buffer
                .glyph_infos()
                .iter()
                .zip(buffer.glyph_positions())
                .filter(|(info, _)| info.glyph_id != 0)
                .map(|(_, position)| position.x_advance as f32)
                .collect();
            units = advances.iter().sum::<f32>() / shaping.units_per_em;
        }
    }
    let mut whole = true;
    let mut skrifa_font: Option<Option<FontRef<'_>>> = None;
    let plain = Font {
        bold: false,
        size: 1.0,
        ..font.clone()
    };
    for c in text.chars().filter(|c| !default_ignorable(*c)) {
        let has = *shaping.has.entry(c).or_insert_with(|| {
            skrifa_font
                .get_or_insert_with(|| FontRef::from_index(&data, index).ok())
                .as_ref()
                .is_some_and(|f| f.charmap().map(c).is_some())
        });
        if !has {
            whole = false;
            units += text_width(&c.to_string(), &plain);
        }
    }
    if shaping.widths.len() >= KEEP_SHAPED {
        shaping.widths.clear();
    }
    let measured = Measured { units, whole };
    shaping.widths.insert(text.to_string(), measured);
    measured
}

/// The face the renderer takes for a family list (`Georgia, Liberation Serif, serif`), read into memory.
fn load(db: &Database, families: &str, bold: bool, italic: bool) -> Option<Face> {
    let id = face(db, families, bold, italic)?;
    let (data, index) = db.with_face_data(id, |data, index| (data.to_vec(), index))?;
    // a face of a collection (`.ttc`) kept as a file of its own (`inline::fonts::one_face`): the one copy read, which parley shapes in
    // too, not a second one for it
    let (data, index) = match crate::inline::fonts::one_face(&data, index) {
        Some(single) => (single, 0),
        None => (data, index),
    };
    let info = db.face(id)?;
    let units_per_em = f32::from(
        FontRef::from_index(&data, index)
            .map(|f| f.metrics(Size::unscaled(), LocationRef::default()).units_per_em)
            .unwrap_or(1000)
            .max(1),
    );
    let data = Arc::new(data);
    let font = harfrust::Font::new(Arc::clone(&data) as Arc<dyn AsRef<[u8]> + Send + Sync>, index);
    let (font, weight, slanted) = match font {
        Some(font) => {
            let (font, weight, slanted) = instance(font, bold, italic);
            (Some(font), weight, slanted)
        }
        None => (None, None, false),
    };
    let facts = Facts {
        families: info.families.iter().map(|(name, _)| name.clone()).collect(),
        weight: weight.unwrap_or(info.weight.0),
        upright: info.style == Style::Normal && !slanted,
    };
    let shaped = font.map(|font| Shaping {
        font,
        plans: Vec::new(),
        buffer: harfrust::Buffer::new(),
        widths: HashMap::new(),
        has: HashMap::new(),
        units_per_em,
    });
    Some(Face {
        data,
        index,
        shaped,
        facts,
    })
}

/// A variable font set at the instance usvg 0.51 draws text of this weight and slant in (`parser::text::convert_font`: `wght` the
/// weight asked, 400 or 700; `ital` 1 for italic text; the axes the font has not left out, as `FontCache::instance` does), so that a
/// word is measured as wide as it is drawn: Google Fonts' Arimo, Roboto and Noto (fetched by the reader) and Android 16's Roboto are
/// variable, and their bold was measured at the regular width and drawn bold, the spaces after bold words lost. With it, the weight the instance has (`None`: no `wght` axis that reaches
/// the weight asked) and whether it is slanted by its own `ital` axis: such a face has its bold and italic, and is not made bold or
/// slanted again by hand (`synthesis`; it was, "INTRODUCTORY" of a heading in Arimo drawn bolder and wider than Arial Bold).
fn instance(font: harfrust::Font, bold: bool, italic: bool) -> (harfrust::Font, Option<u16>, bool) {
    use harfrust::font::Variation;
    let axes = font.axes();
    if axes.is_empty() {
        return (font, None, false);
    }
    let reaches = |tag: &[u8; 4], value: f32| {
        axes.get_by_tag(harfrust::Tag::new(tag))
            .is_some_and(|axis| axis.min_value() <= value && value <= axis.max_value())
    };
    let weight: u16 = if bold { 700 } else { 400 };
    let mut asked = vec![Variation::new(harfrust::Tag::new(b"wght"), f32::from(weight))];
    if italic {
        asked.push(Variation::new(harfrust::Tag::new(b"ital"), 1.0));
    }
    let has_weight = reaches(b"wght", f32::from(weight));
    let slanted = italic && reaches(b"ital", 1.0);
    let set: Vec<Variation> = axes.filter(asked).collect();
    let instance = if set.is_empty() {
        font
    } else {
        font.instance_builder().variations(set).build()
    };
    (instance, has_weight.then_some(weight), slanted)
}

/// The face the renderer takes for a family list: the first family of it that `db` has, else the serif family, as `usvg`'s own choice
/// of a font does (`default_font_selector`). Without that last step a list none of whose families is installed (the core's monospace
/// list on Android, Peekel TV, #235) was measured by the rough table and drawn in the serif face, and its words ran into each other.
pub(crate) fn face(db: &Database, families: &str, bold: bool, italic: bool) -> Option<ID> {
    face_of(db, families, bold, italic, true)
}

/// The face of the first family of `families` that `db` has; after them the serif family when `serif_last` (as `face`).
pub(crate) fn face_of(db: &Database, families: &str, bold: bool, italic: bool, serif_last: bool) -> Option<ID> {
    let mut names: Vec<Family<'_>> = families
        .split(',')
        .map(str::trim)
        .filter(|n| !n.is_empty())
        .map(|name| match name.to_ascii_lowercase().as_str() {
            "serif" => Family::Serif,
            "sans-serif" => Family::SansSerif,
            "monospace" => Family::Monospace,
            _ => Family::Name(name),
        })
        .collect();
    if serif_last {
        names.push(Family::Serif);
    }
    db.query(&Query {
        families: &names,
        weight: if bold { Weight::BOLD } else { Weight::NORMAL },
        stretch: Stretch::Normal,
        style: if italic { Style::Italic } else { Style::Normal },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_word_is_measured_and_wider_letters_make_it_wider() {
        let font = Font {
            size: 12.0,
            family: Some("Times New Roman".to_string()),
            ..Font::default()
        };
        let narrow = width("iiii", &font);
        let wide = width("MMMM", &font);
        assert!(narrow > 0.0 && wide > narrow * 2.0, "{narrow} {wide}");
        assert_eq!(width("", &font), 0.0);
        // twice the size, twice the width
        let big = Font {
            size: 24.0,
            ..font.clone()
        };
        assert!((width("Word", &big) - 2.0 * width("Word", &font)).abs() < 0.01);
    }

    /// A database of one face: the serif face of this machine's fonts, alone, as on a system whose fonts have no monospace face the
    /// core knows by name (Android's); `None` on a machine with no serif face at all.
    fn serif_only() -> Option<(Database, Vec<u8>)> {
        let all = crate::svg::fonts();
        let id = all.query(&Query {
            families: &[Family::Serif],
            ..Query::default()
        })?;
        let data = all.with_face_data(id, |data, _| data.to_vec())?;
        let mut db = Database::new();
        db.load_font_data(data.clone());
        crate::svg::set_generic_families(&mut db);
        Some((db, data))
    }

    #[test]
    fn a_family_list_with_nothing_installed_is_measured_in_the_serif_face_it_is_drawn_in() {
        let Some((db, data)) = serif_only() else {
            return;
        };
        // the core's list for a line of code, as a page names it
        let mono = crate::page::family(Some("Consolas, Courier New, monospace"));
        for (bold, italic) in [(false, false), (true, false), (false, true)] {
            let face = load(&db, &mono, bold, italic).map(|f| f.data.as_ref().clone());
            assert_eq!(face.as_ref(), Some(&data), "{mono} {bold} {italic}");
        }
    }

    #[test]
    fn a_word_is_measured_as_the_shaper_sets_it_and_what_is_drawn_as_nothing_takes_no_room() {
        let font = Font {
            size: 12.0,
            family: Some("Georgia, Times New Roman, serif".to_string()),
            ..Font::default()
        };
        // the word joiner and the soft hyphen are drawn as nothing
        let plain = width("word", &font);
        assert!((width("wo\u{2060}rd", &font) - plain).abs() < 0.01);
        assert!((width("wo\u{ad}rd", &font) - plain).abs() < 0.01);
        assert!(default_ignorable('\u{2060}') && default_ignorable('\u{feff}') && !default_ignorable('a'));
        // a stress mark takes what the shaper gives it, not more than a letter: the comma and the space after the word stay
        let stressed = width("\u{43c}\u{443}\u{43a}\u{430}\u{301},", &font);
        let bare = width("\u{43c}\u{443}\u{43a}\u{430},", &font);
        assert!(
            stressed >= bare - 0.01 && stressed < bare + 12.0 * 0.6,
            "{bare} {stressed}"
        );
    }

    #[test]
    fn a_face_the_book_named_is_made_bold_or_slanted_by_hand_when_it_has_no_such_face_and_the_cores_faces_are_not() {
        let face = |family: &str, weight, upright| Facts {
            families: vec![family.to_string()],
            weight,
            upright,
        };
        let font = |bold, italic| Font {
            bold,
            italic,
            ..Font::default()
        };
        let named = vec!["MS PGothic".to_string()];
        let regular = face("MS PGothic", 400, true);
        // a face of a name the book gave, with no bold and no italic (capitals do not matter)
        assert_eq!(by_hand(&regular, &font(true, false), &named), (true, false));
        assert_eq!(by_hand(&regular, &font(false, true), &named), (false, true));
        assert_eq!(
            by_hand(&face("ms pgothic", 500, true), &font(true, true), &named),
            (true, true)
        );
        // 600 is near enough to bold; an italic face is not slanted again; nothing asked, nothing made
        assert_eq!(
            by_hand(&face("MS PGothic", 600, false), &font(true, true), &named),
            (false, false)
        );
        assert_eq!(by_hand(&regular, &font(false, false), &named), (false, false));
        // the same face reached by the core's own lists (no name given): never
        assert_eq!(by_hand(&regular, &font(true, true), &[]), (false, false));
        // a book's own face, as before
        assert_eq!(
            by_hand(&face("PeekelBookFont-1", 400, true), &font(true, false), &[]),
            (true, false)
        );
        // the families named are those of the head of the list, with their free stand-ins
        let list = Font {
            family: Some("Cambria, PeekelBookFont-1, Georgia, Times New Roman, serif".to_string()),
            named: 2,
            ..Font::default()
        };
        assert_eq!(named_families(&list), ["Cambria", "Caladea", "PeekelBookFont-1"]);
        assert!(named_families(&Font::default()).is_empty());
    }

    #[test]
    fn a_variable_font_is_measured_at_the_weight_it_is_drawn_and_is_not_made_bold_again() {
        // a face of this machine with a `wght` axis from 400 to 700 (Bahnschrift on Windows; Google Fonts' Arimo, Roboto, Noto;
        // Ubuntu's Ubuntu), alone in a database of its own (Ubuntu's Ubuntu has static bold faces beside its variable one); none, nothing to
        // test
        let fonts = crate::svg::fonts();
        let wght = skrifa::Tag::new(b"wght");
        let Some((family, data)) = fonts.faces().find_map(|face| {
            let data = fonts
                .with_face_data(face.id, |data, index| {
                    let reaches = index == 0
                        && FontRef::from_index(data, index).ok().is_some_and(|font| {
                            font.axes().iter().any(|axis| {
                                axis.tag() == wght && axis.min_value() <= 400.0 && axis.max_value() >= 700.0
                            })
                        });
                    reaches.then(|| data.to_vec())
                })
                .flatten()?;
            (face.style == Style::Normal)
                .then(|| face.families.first().map(|(name, _)| (name.clone(), data)))
                .flatten()
        }) else {
            return;
        };
        let mut all = Database::new();
        all.load_font_data(data);
        let (Some(regular), Some(bold)) = (load(&all, &family, false, false), load(&all, &family, true, false)) else {
            panic!("{family} found and not loaded");
        };
        // the bold instance has its weight: not made bold again by hand, even when the book names it
        assert_eq!(bold.facts.weight, 700, "{family}");
        let named = vec![family.clone()];
        let font = |bold| Font {
            bold,
            family: Some(family.clone()),
            ..Font::default()
        };
        assert_eq!(by_hand(&bold.facts, &font(true), &named), (false, false), "{family}");
        // and shaped at that weight, as usvg draws it (the instance's coordinates set; Arimo's "Author Biography" is then wider,
        // Bahnschrift keeps its widths at every weight)
        let at = |face: &Face| {
            face.shaped
                .as_ref()
                .is_some_and(|s| s.font.normalized_coords().iter().any(|c| c.to_f32() != 0.0))
        };
        assert!(at(&bold) || at(&regular), "{family}");
        let (mut regular, mut bold) = (regular, bold);
        let thin = shaped(&mut regular, "Author Biography", &font(false)).units;
        let heavy = shaped(&mut bold, "Author Biography", &font(true)).units;
        assert!(heavy >= thin, "{family}: {thin} {heavy}");
    }

    #[test]
    fn a_family_that_is_not_installed_falls_to_one_that_is() {
        let font = Font {
            family: Some("No Such Family At All".to_string()),
            ..Font::default()
        };
        assert!(width("Hello", &font) > 0.0);
    }
}
