//! The faces parley shapes in (`docs/internal/layout.md`, step 4, part 2): never the system's, only the faces the core measures and
//! draws in. For a piece of text in a `Font`, the face the renderer takes for it is found as `measure` finds it (the family list's
//! first face installed, `measure::face`; a word that face has not all the letters of in the face `letters::face_for` chooses), and
//! that very file (`measure::face_file`, read once) is given to parley under a family name of its own (`peekel-face-N`), so that
//! parley cannot pick another face of the same family, a face of the system, or a face of another book.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};

use parley::fontique::{
    Blob, Collection, CollectionOptions, FontInfoOverride, FontStyle as FaceStyle, FontWeight as FaceWeight,
    SourceCache,
};
use parley::{FontContext, FontFamily, FontStyle, FontWeight, LayoutContext, StyleProperty};

use crate::page::Font;

/// What parley keeps between paragraphs, one for each thread that lays out (a book's parts are laid out on several): its faces, its
/// caches, the family name each face of the core was given, by the font asked for (the family list, bold, italic; `None` for one
/// with no face), and the faces a letter no face of a list has is drawn in, by the list and the letter.
pub(crate) struct Shaper {
    pub(crate) fonts: FontContext,
    pub(crate) layout: LayoutContext<()>,
    names: HashMap<(String, bool, bool), Option<String>>,
    fallbacks: HashMap<(String, bool, bool, char), Option<String>>,
    /// The `FORGOTTEN` it was made after: an older one is made again.
    made: u64,
}

/// How many times the faces were let go (`forget`): each thread's `Shaper` made before is made again.
static FORGOTTEN: AtomicU64 = AtomicU64::new(0);

thread_local! {
    static SHAPER: RefCell<Option<Shaper>> = const { RefCell::new(None) };
}

impl Shaper {
    fn new() -> Self {
        Shaper {
            fonts: FontContext {
                collection: Collection::new(CollectionOptions {
                    shared: false,
                    system_fonts: false,
                }),
                source_cache: SourceCache::default(),
            },
            layout: LayoutContext::new(),
            names: HashMap::new(),
            fallbacks: HashMap::new(),
            made: FORGOTTEN.load(Ordering::Relaxed),
        }
    }

    /// The family name parley knows the face of `font` by, the face registered the first time it is asked for.
    fn name_of(&mut self, font: &Font) -> Option<String> {
        let key = (crate::page::family(font.family.as_deref()), font.bold, font.italic);
        if let Some(known) = self.names.get(&key) {
            return known.clone();
        }
        let name = crate::measure::face_file(font).map(|(data, weight, upright)| {
            let name = format!("peekel-face-{}", self.names.len());
            // the face's file as `measure` keeps it: a face of a collection is a file of its own there already (`one_face`)
            let blob = Blob::new(data);
            self.fonts.collection.register_fonts(
                blob,
                Some(FontInfoOverride {
                    family_name: Some(&name),
                    weight: Some(FaceWeight::new(f32::from(weight))),
                    style: Some(if upright { FaceStyle::Normal } else { FaceStyle::Italic }),
                    ..FontInfoOverride::default()
                }),
            );
            name
        });
        self.names.insert(key, name.clone());
        name
    }

    /// The family name of the face usvg draws `c` in when no face of `font`'s list has it (`fallback_family`), registered as
    /// `name_of` registers a face.
    fn fallback_of(&mut self, font: &Font, c: char) -> Option<String> {
        let key = (crate::page::family(font.family.as_deref()), font.bold, font.italic, c);
        if let Some(known) = self.fallbacks.get(&key) {
            return known.clone();
        }
        let name = fallback_face(&key.0, font.bold, font.italic, c).map(|(data, weight, upright)| {
            let name = format!("peekel-fallback-{}", self.fallbacks.len());
            self.fonts.collection.register_fonts(
                Blob::new(std::sync::Arc::new(data)),
                Some(FontInfoOverride {
                    family_name: Some(&name),
                    weight: Some(FaceWeight::new(weight)),
                    style: Some(if upright { FaceStyle::Normal } else { FaceStyle::Italic }),
                    ..FontInfoOverride::default()
                }),
            );
            name
        });
        self.fallbacks.insert(key, name.clone());
        name
    }

    /// The font stack parley shapes `text` of `font` in, as a CSS family list of the names it knows the faces by: the face it is
    /// drawn in (a word the face of the list has not all the letters of in the face `letters::face_for` chooses, as `measure`
    /// measures it), then, for a letter no face of the list has, the face usvg draws it in. `None` when no face is found.
    pub(crate) fn stack_for(&mut self, text: &str, font: &Font) -> Option<String> {
        let font = drawn_font(text, font);
        let mut stack = self.name_of(&font)?;
        if !crate::measure::has_letters(text, &font) {
            let mut seen: Vec<char> = Vec::new();
            for c in text.chars() {
                if seen.contains(&c) || crate::measure::default_ignorable(c) || c.is_whitespace() {
                    continue;
                }
                seen.push(c);
                let mut one = [0u8; 4];
                if crate::measure::has_letters(c.encode_utf8(&mut one), &font) {
                    continue;
                }
                if let Some(name) = self.fallback_of(&font, c)
                    && !stack.split(", ").any(|n| n == name)
                {
                    stack.push_str(", ");
                    stack.push_str(&name);
                }
            }
        }
        Some(stack)
    }

    /// The width of `text` shaped by parley in the faces of `font` (`stack_for`), in points; `None` when there is no face.
    fn width(&mut self, text: &str, font: &Font) -> Option<f32> {
        let stack = self.stack_for(text, font)?;
        let mut builder = self.layout.ranged_builder(&mut self.fonts, text, 1.0, false);
        builder.push_default(StyleProperty::FontSize(font.size));
        builder.push_default(StyleProperty::FontFamily(FontFamily::Source(stack.into())));
        builder.push_default(StyleProperty::FontWeight(if font.bold {
            FontWeight::BOLD
        } else {
            FontWeight::NORMAL
        }));
        builder.push_default(StyleProperty::FontStyle(if font.italic {
            FontStyle::Italic
        } else {
            FontStyle::Normal
        }));
        builder.push_default(StyleProperty::LetterSpacing(font.letter_spacing));
        builder.push_default(StyleProperty::WordSpacing(font.word_spacing));
        let mut layout = builder.build(text);
        layout.break_all_lines(None);
        Some(layout.full_width())
    }
}

/// `f` with this thread's `Shaper` (made, or made again after `forget`).
pub(crate) fn with_shaper<R>(f: impl FnOnce(&mut Shaper) -> R) -> R {
    SHAPER.with(|cell| {
        let mut cell = cell.borrow_mut();
        let now = FORGOTTEN.load(Ordering::Relaxed);
        if cell.as_ref().is_none_or(|s| s.made != now) {
            *cell = Some(Shaper::new());
        }
        let shaper = cell.get_or_insert_with(Shaper::new);
        f(shaper)
    })
}

/// `font` with the family list `text` is drawn in: the list's own, or for a word its first face has not all the letters of, the
/// list `letters::face_for` chooses (as `measure::width` measures it and `page` draws it).
pub(crate) fn drawn_font(text: &str, font: &Font) -> Font {
    if crate::measure::has_letters(text, font) {
        return font.clone();
    }
    let list = crate::page::family(font.family.as_deref());
    match crate::letters::face_for(&list, font.bold, font.italic, text) {
        Some(list) => Font {
            family: Some(list),
            ..font.clone()
        },
        None => font.clone(),
    }
}

/// The face usvg draws `c` in when the face of `list` has it not (usvg 0.51, `text::fontdb`'s `select_fallback`): the first face of
/// the database, in its order, that is like the list's face in slant, weight or width and has the letter; its file (a face of a
/// collection as a file of its own, `one_face`), its weight and whether it is upright. Read by its place in the database, not by
/// its family's name: a name the core's lists cannot hold (`page::family` keeps letters, digits, spaces, hyphens) is found too.
fn fallback_face(list: &str, bold: bool, italic: bool, c: char) -> Option<(Vec<u8>, f32, bool)> {
    let db = crate::book_fonts::database_for([list]);
    let base = db.face(crate::measure::face(&db, list, bold, italic)?)?;
    let (style, weight, stretch) = (base.style, base.weight, base.stretch);
    for face in db.faces() {
        if face.style != style && face.weight != weight && face.stretch != stretch {
            continue;
        }
        let file = db
            .with_face_data(face.id, |data, index| {
                let font = skrifa::FontRef::from_index(data, index).ok()?;
                skrifa::MetadataProvider::charmap(&font).map(c)?;
                Some(one_face(data, index).unwrap_or_else(|| data.to_vec()))
            })
            .flatten();
        if let Some(file) = file {
            let upright = face.style == resvg::usvg::fontdb::Style::Normal;
            return Some((file, f32::from(face.weight.0), upright));
        }
    }
    None
}

/// Face `index` of a collection of faces (a `.ttc`, `ttcf`) as a font file of its own, as `measure` keeps it (its one copy of the
/// file, which parley shapes in too): parley registers every face of a file under the one family name given, and keeps one of faces
/// alike (Cambria and Cambria Math, both regular, are one file). The file copied, its header overwritten by the face's own table
/// directory: a face's tables are found by offsets from the start of the file in a collection as in a single font, and the header
/// and all the faces' directories come before any table and are longer than one directory, so nothing the face reads is
/// overwritten. `None` for a file that is not a collection (kept as it is), or a collection that does not read so.
pub(crate) fn one_face(data: &[u8], index: u32) -> Option<Vec<u8>> {
    let u32_at = |at: usize| {
        data.get(at..at + 4)
            .map(|b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
    };
    let u16_at = |at: usize| data.get(at..at + 2).map(|b| u16::from_be_bytes([b[0], b[1]]));
    if data.get(..4)? != b"ttcf" {
        return None;
    }
    let faces = u32_at(8)?;
    if index >= faces {
        return None;
    }
    let directory = usize::try_from(u32_at(12 + 4 * usize::try_from(index).ok()?)?).ok()?;
    let tables = usize::from(u16_at(directory + 4)?);
    let length = 12 + 16 * tables;
    let own = data.get(directory..directory + length)?;
    // the tables start after every directory: the first table's offset bounds what may be overwritten
    let first_table = (0..tables)
        .filter_map(|t| u32_at(directory + 12 + 16 * t + 8))
        .min()
        .and_then(|o| usize::try_from(o).ok())?;
    if length > first_table {
        return None;
    }
    let mut single = data.to_vec();
    single[..length].copy_from_slice(own);
    Some(single)
}

/// The faces given to parley let go, with `measure`'s (`measure::forget`, `measure::forget_face`): a family may now be another file.
/// Each thread's `Shaper` is made again when it is next asked for.
pub(crate) fn forget() {
    FORGOTTEN.fetch_add(1, Ordering::Relaxed);
}

/// The width of `text` in `font` as parley shapes it, in points, in the faces it is drawn in (`Shaper::stack_for`); `None` when
/// no face is found.
pub(crate) fn width(text: &str, font: &Font) -> Option<f32> {
    with_shaper(|shaper| shaper.width(text, font))
}

#[cfg(test)]
#[allow(clippy::expect_used)] // a test that cannot make its fixture should stop at once
mod tests {
    use super::*;

    /// A collection of two faces of one table each: its header, the two directories, then the tables.
    fn collection() -> Vec<u8> {
        let mut data = Vec::new();
        data.extend_from_slice(b"ttcf");
        data.extend_from_slice(&0x0001_0000u32.to_be_bytes());
        data.extend_from_slice(&2u32.to_be_bytes());
        data.extend_from_slice(&20u32.to_be_bytes());
        data.extend_from_slice(&48u32.to_be_bytes());
        for (tag, offset) in [(b"aaaa", 80u32), (b"bbbb", 90u32)] {
            data.extend_from_slice(&0x0001_0000u32.to_be_bytes());
            data.extend_from_slice(&1u16.to_be_bytes());
            data.extend_from_slice(&[0; 6]);
            data.extend_from_slice(tag);
            data.extend_from_slice(&0u32.to_be_bytes());
            data.extend_from_slice(&offset.to_be_bytes());
            data.extend_from_slice(&10u32.to_be_bytes());
        }
        data.resize(100, 7);
        data
    }

    #[test]
    fn a_face_of_a_collection_is_made_a_file_of_its_own_and_its_tables_kept() {
        let data = collection();
        let single = one_face(&data, 1).expect("the second face");
        assert_eq!(single.len(), data.len());
        // its own directory at the start, its table where it was
        assert_eq!(&single[..28], &data[48..76]);
        assert_eq!(&single[76..], &data[76..]);
        assert!(one_face(&data, 2).is_none());
        // a single font is given as it is
        assert!(one_face(&single, 0).is_none());
    }
}
