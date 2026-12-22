//! The face a word is drawn in when the face of its family list has not all its letters, named on the page (`page`) and measured
//! there (`measure`).
//!
//! usvg's own fallback, for a letter its face has not, takes the first face read that has it, of any kind, and draws the whole word in
//! it when that face has all its letters; and the word was measured in the face asked for, so the next word was drawn over it or
//! glued to it (Old Standard's "―Yet" in a bold sans face, Onegin's heading `ОНѢГИНЪ` in Arial, Georgia having no Ѣ). Here the word
//! stays whole, as usvg draws it, but the face is chosen by us and named first in its list (`face_for`): the first that has every
//! letter of the word among the faces after the first of the list, then faces of the list's kind (serif with serif, sans with sans,
//! monospace with monospace), then any; so usvg falls back no more, and the word is measured in the face it is drawn in. A letter of
//! a script was tried apart from its word once (#332's second commit) and parted Arabic punctuation from its words and Latin digits
//! from Japanese text; the author chose the whole word (10 December 2026).
//!
//! Among the faces the core tries itself (those of the list's kind, then any), a word drawn as text takes a face of outlines before a
//! colour one (`is_colour`: a colour emoji font), and a word drawn as emoji a colour face before one of outlines (`wants_emoji`, UTS
//! #51 and CSS Fonts 4 `font-variant-emoji: normal`); the other kind is taken only when no face of the wanted kind has the whole
//! word. The book's own list is kept in its order. The SM-T580 drew Standard Ebooks' "↩" (U+21A9, text by default) in serif text
//! as a blue emoji box: of its faces that had it, NotoColorEmoji was read before NotoSansSymbols (11 December 2026).

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use resvg::usvg::fontdb::{Database, Family};
use skrifa::{FontRef, MetadataProvider, Tag};
use unicode_properties::{EmojiStatus, UnicodeEmoji};

/// The kind of face a family list is of, by the first generic family in it: serif, sans serif (the default) or monospace.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Kind {
    Serif,
    Sans,
    Mono,
}

fn kind(list: &str) -> Kind {
    list.split(',')
        .map(|n| n.trim().to_ascii_lowercase())
        .find_map(|n| match n.as_str() {
            "serif" => Some(Kind::Serif),
            "sans-serif" => Some(Kind::Sans),
            "monospace" => Some(Kind::Mono),
            _ => None,
        })
        .unwrap_or(Kind::Sans)
}

/// The faces tried for a word after the list's own, by the list's kind: those of the systems the core runs on (Windows, Linux,
/// Android) that hold many scripts, the faces of Japanese, Chinese and Korean, Arabic and Hebrew among them. Then any face whose name
/// says that kind, then any face.
const SERIF_FACES: &[&str] = &[
    "Times New Roman",
    "Cambria",
    "Noto Serif",
    "DejaVu Serif",
    "Liberation Serif",
    "Tinos",
    "Palatino Linotype",
    "Sylfaen",
    "Yu Mincho",
    "MS Mincho",
    "SimSun",
    "Batang",
    "Noto Serif CJK JP",
    "Noto Serif CJK SC",
    "Noto Naskh Arabic",
    "Noto Serif Hebrew",
];
const SANS_FACES: &[&str] = &[
    "Arial",
    "Segoe UI",
    "Noto Sans",
    "Roboto",
    "DejaVu Sans",
    "Liberation Sans",
    "Arimo",
    "Tahoma",
    "Microsoft Sans Serif",
    "Segoe UI Historic",
    "Segoe UI Symbol",
    "Yu Gothic",
    "Meiryo",
    "MS Gothic",
    "Microsoft YaHei",
    "Malgun Gothic",
    "Noto Sans CJK JP",
    "Noto Sans CJK SC",
    "Noto Sans Arabic",
    "Noto Sans Hebrew",
    "Noto Sans Symbols",
    "Noto Sans Symbols2",
    "Noto Sans Math",
];
const MONO_FACES: &[&str] = &[
    "Consolas",
    "Courier New",
    "Cascadia Mono",
    "DejaVu Sans Mono",
    "Liberation Mono",
    "Cousine",
    "Noto Sans Mono",
    "Roboto Mono",
    "Droid Sans Mono",
    "MS Gothic",
];

/// The list chosen for a word, by its list, weight, slant and text (`None`: keep the list); at most `KEEP_CHOSEN`.
type Chosen = HashMap<(String, bool, bool, String), Option<String>>;
static CHOSEN: Mutex<Option<Chosen>> = Mutex::new(None);
const KEEP_CHOSEN: usize = 50_000;

/// Whether a face has each letter met, by its family, weight and slant (a book's face by its own name: one face a name).
type Covered = HashMap<(String, bool, bool), HashMap<char, bool>>;
static COVERED: Mutex<Option<Covered>> = Mutex::new(None);

/// Whether a face is a colour one (`is_colour`), by its family, weight and slant.
type Colour = HashMap<(String, bool, bool), bool>;
static COLOUR: Mutex<Option<Colour>> = Mutex::new(None);

/// The choices and the letters looked up let go (the fonts read again, `fontset::reload`; a book's face let go, `book_fonts::keep`).
pub(crate) fn forget() {
    if let Ok(mut chosen) = CHOSEN.lock() {
        *chosen = None;
    }
    if let Ok(mut covered) = COVERED.lock() {
        *covered = None;
    }
    if let Ok(mut colour) = COLOUR.lock() {
        *colour = None;
    }
}

/// Whether `text` is to be drawn as emoji (UTS #51 section 4, "Presentation Style"; CSS Fonts 4, `font-variant-emoji: normal`): a
/// character followed by U+FE0F (emoji presentation selector), or one whose Unicode default is emoji (Emoji_Presentation=Yes: 😀)
/// not followed by U+FE0E (text presentation selector). Else text: letters, and the signs drawn as text by default (Emoji=Yes,
/// Emoji_Presentation=No: ↩ ⇒ ✓ ★, a digit), which an emoji face may also hold.
fn wants_emoji(text: &str) -> bool {
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match chars.peek() {
            Some('\u{FE0F}') => return true,
            Some('\u{FE0E}') => {}
            _ if emoji_presentation(c) => return true,
            _ => {}
        }
    }
    false
}

/// Emoji_Presentation=Yes (emoji-data.txt).
fn emoji_presentation(c: char) -> bool {
    matches!(
        c.emoji_status(),
        EmojiStatus::EmojiPresentation
            | EmojiStatus::EmojiPresentationAndModifierBase
            | EmojiStatus::EmojiPresentationAndEmojiComponent
            | EmojiStatus::EmojiPresentationAndModifierAndEmojiComponent
    )
}

/// The tables of colour glyphs: COLR (layers of outlines in colours: Segoe UI Emoji, which has plain outlines too, drawn in colour by
/// resvg), CBDT and sbix (bitmaps: Noto Color Emoji, Samsung's, Apple's), SVG.
const COLOUR_TABLES: [Tag; 4] = [
    Tag::new(b"COLR"),
    Tag::new(b"CBDT"),
    Tag::new(b"sbix"),
    Tag::new(b"SVG "),
];

/// Whether the face `family` (bold or not, italic or not) of `fonts` draws colour glyphs (`COLOUR_TABLES`): an emoji font. fontdb
/// (0.24.0, the newest) tells nothing of it, so its tables are looked at, once a face.
fn is_colour(fonts: &Database, family: &str, bold: bool, italic: bool) -> bool {
    let key = (family.to_lowercase(), bold, italic);
    if let Ok(guard) = COLOUR.lock()
        && let Some(known) = guard.as_ref().and_then(|c| c.get(&key))
    {
        return *known;
    }
    let colour = crate::measure::face_of(fonts, family, bold, italic, false)
        .and_then(|id| {
            fonts.with_face_data(id, |data, index| {
                FontRef::from_index(data, index)
                    .is_ok_and(|font| COLOUR_TABLES.iter().any(|tag| font.table_data(*tag).is_some()))
            })
        })
        .unwrap_or(false);
    if let Ok(mut guard) = COLOUR.lock() {
        guard.get_or_insert_with(HashMap::new).insert(key, colour);
    }
    colour
}

/// Whether a letter counts when a face is asked whether it has a word: not white space, not one drawn as nothing (the word joiner
/// U+2060 that Standard Ebooks put by every dash, a soft hyphen: `measure::default_ignorable`), else every word holding one went to
/// another face.
fn counts(c: char) -> bool {
    !c.is_whitespace() && !crate::measure::default_ignorable(c)
}

/// Whether the installed face `family` (bold or not, italic or not) has every letter of `text` that counts (`counts`); false when it
/// is not installed.
pub(crate) fn has_all(family: &str, bold: bool, italic: bool, text: &str) -> bool {
    covers(&crate::svg::fonts(), family, bold, italic, text)
}

/// Whether the face `family` (bold or not, italic or not) of `fonts` has every letter of `text` that counts (`counts`).
fn covers(fonts: &Database, family: &str, bold: bool, italic: bool, text: &str) -> bool {
    let Some(id) = crate::measure::face_of(fonts, family, bold, italic, false) else {
        return false;
    };
    let Ok(mut guard) = COVERED.lock() else {
        return false;
    };
    let has = guard
        .get_or_insert_with(HashMap::new)
        .entry((family.to_lowercase(), bold, italic))
        .or_default();
    let unknown: Vec<char> = text.chars().filter(|c| counts(*c) && !has.contains_key(c)).collect();
    if !unknown.is_empty() {
        let found = fonts
            .with_face_data(id, |data, index| {
                let font = FontRef::from_index(data, index).ok();
                unknown
                    .iter()
                    .map(|c| (*c, font.as_ref().is_some_and(|f| f.charmap().map(*c).is_some())))
                    .collect::<Vec<_>>()
            })
            .unwrap_or_else(|| unknown.iter().map(|c| (*c, false)).collect());
        has.extend(found);
    }
    text.chars()
        .filter(|c| counts(*c))
        .all(|c| has.get(&c).copied().unwrap_or(false))
}

/// The list to draw and measure `text` in when the face of `list` (as `page::family` makes it) has not all its letters: `list` with
/// the face chosen for the word named first (see the module); `None` when the face of `list` has them all (or none of `list` is
/// installed), or no face has them all (usvg's own fallback then, as before).
pub(crate) fn face_for(list: &str, bold: bool, italic: bool, text: &str) -> Option<String> {
    if !text.chars().any(counts) {
        return None;
    }
    let key = (list.to_string(), bold, italic, text.to_string());
    if let Ok(guard) = CHOSEN.lock()
        && let Some(known) = guard.as_ref().and_then(|c| c.get(&key))
    {
        return known.clone();
    }
    let chosen = choose(list, bold, italic, text);
    if let Ok(mut guard) = CHOSEN.lock() {
        let map = guard.get_or_insert_with(HashMap::new);
        if map.len() >= KEEP_CHOSEN {
            map.clear();
        }
        map.insert(key, chosen.clone());
    }
    chosen
}

fn choose(list: &str, bold: bool, italic: bool, text: &str) -> Option<String> {
    let fonts: Arc<Database> = crate::book_fonts::database_for([list]);
    choose_in(&fonts, list, bold, italic, text)
}

fn choose_in(fonts: &Database, list: &str, bold: bool, italic: bool, text: &str) -> Option<String> {
    let first = crate::measure::face_of(fonts, list, bold, italic, false)?;
    let first_family = fonts.face(first)?.families.first()?.0.clone();
    if covers(fonts, &first_family, bold, italic, text) {
        return None;
    }
    // the faces of the list after its first, a generic family as the face it stands for
    let generic = |name: &str| match name.to_ascii_lowercase().as_str() {
        "serif" => Some(fonts.family_name(&Family::Serif).to_string()),
        "sans-serif" => Some(fonts.family_name(&Family::SansSerif).to_string()),
        "monospace" => Some(fonts.family_name(&Family::Monospace).to_string()),
        _ => None,
    };
    let own: Vec<String> = list
        .split(',')
        .map(str::trim)
        .filter(|n| !n.is_empty())
        .map(|n| generic(n).unwrap_or_else(|| n.to_string()))
        .collect();
    let kind = kind(list);
    let named: &[&str] = match kind {
        Kind::Serif => SERIF_FACES,
        Kind::Sans => SANS_FACES,
        Kind::Mono => MONO_FACES,
    };
    let mut families: Vec<String> = named.iter().map(|n| n.to_string()).collect();
    let says_kind = |name: &str| {
        let name = name.to_lowercase();
        match kind {
            Kind::Mono => name.contains("mono"),
            Kind::Sans => !name.contains("mono") && (name.contains("sans") || name.contains("gothic")),
            Kind::Serif => {
                !name.contains("sans") && (name.contains("serif") || name.contains("mincho") || name.contains("song"))
            }
        }
    };
    let all: Vec<String> = fonts
        .faces()
        .filter_map(|f| f.families.first().map(|(name, _)| name.clone()))
        .filter(|name| !crate::book_fonts::is_book_face(name))
        .collect();
    families.extend(all.iter().filter(|n| says_kind(n)).cloned());
    families.extend(all);
    let mut seen = std::collections::HashSet::new();
    seen.insert(first_family.to_lowercase());
    let own: Vec<String> = own.into_iter().filter(|f| seen.insert(f.to_lowercase())).collect();
    let families: Vec<String> = families.into_iter().filter(|f| seen.insert(f.to_lowercase())).collect();
    let has = |family: &&String| covers(fonts, family, bold, italic, text);
    // the list's own faces in its order; then the core's, a face of the kind the word is drawn as first (see the module)
    let emoji = wants_emoji(text);
    // one pass: a word no face has (many in a broken book) is looked up once in each face, not twice
    let core = || {
        let mut other = None;
        for family in families.iter().filter(has) {
            if is_colour(fonts, family, bold, italic) == emoji {
                return Some(family);
            }
            other = other.or(Some(family));
        }
        other
    };
    own.iter().find(has).or_else(core).map(|face| format!("{face}, {list}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_word_is_drawn_as_emoji_by_its_selector_or_its_default() {
        // ↩ ⇒ ✓ ★ and the digits are text by default; 😀 and 🇺 (a regional indicator) emoji
        for text in [
            "↩",
            "⇒",
            "✓",
            "★",
            "word",
            "1",
            "↩\u{FE0E}",
            "😀\u{FE0E}",
            "\u{2049}",
            "\u{303D}",
        ] {
            assert!(!wants_emoji(text), "{text:?}");
        }
        for text in [
            "↩\u{FE0F}",
            "😀",
            "a😀b",
            "1\u{FE0F}\u{20E3}",
            "\u{1F1FA}\u{1F1F8}",
            "★\u{FE0F}",
        ] {
            assert!(wants_emoji(text), "{text:?}");
        }
    }

    /// The fonts of a device for tests: `PEEKEL_DEVICE_FONTS`, folders as `PATH` lists them (on this PC the SM-T580's symbol and
    /// emoji fonts, `C:\peekel-testbooks\fonts\device-t580-symbols`, and its Tinos, `...\provider-t580`), each folder's files read
    /// in the order of their names, as a device's folder; `None` with a note when it is not set: they are not in the repository.
    #[allow(clippy::print_stderr)] // a skipped test says so
    fn device_fonts() -> Option<Database> {
        let Some(list) = std::env::var_os("PEEKEL_DEVICE_FONTS") else {
            eprintln!("skipped: PEEKEL_DEVICE_FONTS (the SM-T580's symbol and emoji fonts and Tinos) is not set");
            return None;
        };
        let mut db = Database::new();
        for dir in std::env::split_paths(&list) {
            let mut files: Vec<_> = std::fs::read_dir(dir).ok()?.flatten().map(|e| e.path()).collect();
            files.sort();
            for file in files {
                let _ = db.load_font_file(file);
            }
        }
        db.set_serif_family("Tinos");
        Some(db)
    }

    #[test]
    fn a_sign_drawn_as_text_takes_an_outline_face_before_a_colour_one_and_as_emoji_a_colour_one() {
        let Some(fonts) = device_fonts() else {
            return;
        };
        let list = "Tinos, serif";
        let chosen = |text: &str| choose_in(&fonts, list, false, false, text).unwrap_or_default();
        let face = |text: &str| chosen(text).split(',').next().unwrap_or("").trim().to_string();
        // the case of the tablet: the first face read that has ↩ is a colour one (Noto Color Emoji before Noto Sans Symbols)
        let first = fonts
            .faces()
            .filter_map(|f| f.families.first().map(|(name, _)| name.clone()))
            .find(|name| covers(&fonts, name, false, false, "↩"))
            .unwrap_or_default();
        assert!(is_colour(&fonts, &first, false, false), "{first}");
        // Standard Ebooks' "back to text" arrow in serif text, alone or asked for as text: the outline face
        for text in ["↩", "↩\u{FE0E}"] {
            let face = face(text);
            assert!(
                !face.is_empty() && !is_colour(&fonts, &face, false, false),
                "{text:?}: {face}"
            );
            assert!(face.contains("Symbols"), "{text:?}: {face}");
            assert!(chosen(text).ends_with(list));
        }
        // asked for as emoji, or emoji by default: a colour face
        for text in ["↩\u{FE0F}", "\u{1F600}"] {
            let face = face(text);
            assert!(is_colour(&fonts, &face, false, false), "{text:?}: {face}");
        }
        // a sign drawn as text by default that only the emoji faces have (〽 U+303D, the part alternation mark): still drawn, from a colour face
        let face = face("\u{303D}");
        assert!(is_colour(&fonts, &face, false, false), "{face}");
        // a word the face of the list has whole keeps it
        assert_eq!(choose_in(&fonts, list, false, false, "plain"), None);
    }

    #[test]
    fn a_word_its_face_has_whole_keeps_its_list_and_one_it_has_not_takes_a_face_that_has_it_whole() {
        let list = crate::page::family(Some("Georgia, Times New Roman, serif"));
        let fonts = crate::svg::fonts();
        if crate::measure::face_of(&fonts, &list, false, false, false).is_none() {
            return;
        }
        assert_eq!(face_for(&list, false, false, "plain"), None);
        assert_eq!(face_for(&list, false, false, "  "), None);
        // a letter of no font at all (a noncharacter; a private use one is mapped by a symbol face of Linux): no face has the word,
        // usvg's fallback as before
        assert_eq!(face_for(&list, false, false, "a\u{10FFFF}b"), None);
        // the old Russian letter: a face that has the whole word, named first (on a machine where the first face lacks it)
        if let Some(chosen) = face_for(
            &list,
            false,
            false,
            "\u{41E}\u{41D}\u{462}\u{413}\u{418}\u{41D}\u{42A}.",
        ) {
            let face = chosen.split(',').next().unwrap_or("").trim().to_string();
            assert!(covers(&fonts, &face, false, false, "\u{41E}\u{41D}\u{462}"), "{chosen}");
            assert!(chosen.ends_with(&list));
        }
    }

    #[test]
    fn a_letter_drawn_as_nothing_does_not_send_a_word_to_another_face() {
        let list = crate::page::family(Some("Georgia, Times New Roman, serif"));
        let fonts = crate::svg::fonts();
        if crate::measure::face_of(&fonts, &list, false, false, false).is_none() {
            return;
        }
        // Standard Ebooks' word joiner by a dash, a soft hyphen
        assert_eq!(face_for(&list, false, false, "word\u{2060}\u{2014}"), None);
        assert_eq!(face_for(&list, false, false, "wo\u{ad}rd"), None);
        assert_eq!(face_for(&list, false, false, "\u{2060}"), None);
    }

    #[test]
    fn a_list_tells_its_kind_by_its_first_generic_family() {
        assert_eq!(
            kind("Georgia, Times New Roman, serif, Segoe UI, Arial, sans-serif"),
            Kind::Serif
        );
        assert_eq!(
            kind("Arial, Helvetica, sans-serif, Segoe UI, Arial, sans-serif"),
            Kind::Sans
        );
        assert_eq!(kind("Consolas, monospace"), Kind::Mono);
        assert_eq!(kind("Lobster"), Kind::Sans);
    }
}
