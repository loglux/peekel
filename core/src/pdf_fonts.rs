//! The fonts a PDF names but does not hold.
//!
//! `hayro` draws a font that is not in the file with one of the 14 standard fonts it carries, which have Latin letters only: a Times
//! New Roman whose encoding names Russian letters (`Acyrillic`, `Becyrillic`...) lost every one of them (found by drawing this PC's
//! PDFs against Windows' own renderer, `docs/internal/pdf.md`). The vendored `hayro-font` asks for a font of its own when the standard
//! one lacks letters the encoding names (`vendor/README.md`); this answers: the family named, as installed (the spaces, capitals and
//! a `PSMT` left aside), then its free analogue of the same widths (`fontset`: Liberation Serif for Times New Roman), then a family of
//! its kind (monospace, serif or sans serif), of the weight and slant asked; the standard font when none is found. When the standard
//! font has every letter the file uses, hayro asks by the name only (`named_only`): the font named or its analogue, of the style
//! asked, or none (the standard font is kept). The fonts are those
//! the core reads for any text (`svg::fonts`: the user's own folders, the program's, the system's; on Android the folders the reader
//! gives). The widths of the file are kept: each letter of the font found is fitted to them.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use hayro::hayro_interpret::InterpreterSettings;
use hayro::hayro_interpret::font::{FallbackFontQuery, FontData, FontQuery};
use resvg::usvg::fontdb;

/// The settings every page of a PDF is drawn and read with: hayro's own, with the fonts found as above.
pub(crate) fn settings() -> InterpreterSettings {
    InterpreterSettings {
        font_resolver: Arc::new(resolve),
        ..InterpreterSettings::default()
    }
}

fn resolve(query: &FontQuery) -> Option<(FontData, u32)> {
    match query {
        FontQuery::Standard(font) => Some(font.get_font_data()),
        FontQuery::Fallback(wanted) => find(wanted).or_else(|| Some(wanted.pick_standard_font().get_font_data())),
    }
}

/// A name as compared: its letters and digits only, small, without the `PS` and `MT` some writers add (`TimesNewRomanPSMT`).
fn key(name: &str) -> String {
    let mut k: String = name
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_lowercase())
        .collect();
    for tail in ["psmt", "mt", "ps"] {
        if k.len() > tail.len()
            && let Some(rest) = k.strip_suffix(tail)
        {
            k = rest.to_string();
            break;
        }
    }
    k
}

/// The family a PDF's name of a font means: the part before a style (`TimesNewRoman,Bold`, `Arial-BoldMT`), its subset prefix gone.
fn family_part(name: &str) -> &str {
    let name = match name.split_once('+') {
        Some((prefix, rest)) if prefix.len() == 6 && prefix.chars().all(|c| c.is_ascii_uppercase()) => rest,
        _ => name,
    };
    name.split([',', '-']).next().unwrap_or(name)
}

/// The installed families `wanted` may be, as `fontdb` spells them: those whose key is the key of one of the names of the query,
/// then the free analogues of each.
fn families(db: &fontdb::Database, wanted: &FallbackFontQuery) -> Vec<String> {
    let names: Vec<String> = [&wanted.font_family, &wanted.font_name, &wanted.post_script_name]
        .into_iter()
        .flatten()
        .map(|n| key(family_part(n)))
        .filter(|k| !k.is_empty())
        .collect();
    let mut found: Vec<String> = Vec::new();
    let mut push = |family: &str| {
        if !found.iter().any(|f| f == family) {
            found.push(family.to_string());
        }
    };
    for face in db.faces() {
        for (family, _) in &face.families {
            if names.contains(&key(family)) {
                push(family);
            }
        }
    }
    for name in &names {
        for free in crate::fontset::analogues_by_key(name, key) {
            push(free);
        }
    }
    found
}

/// The fonts found, by `fontdb`'s id: each file read once.
fn kept() -> &'static Mutex<HashMap<fontdb::ID, (FontData, u32)>> {
    static KEPT: std::sync::OnceLock<Mutex<HashMap<fontdb::ID, (FontData, u32)>>> = std::sync::OnceLock::new();
    KEPT.get_or_init(|| Mutex::new(HashMap::new()))
}

/// The fonts kept let go, after the fonts are read again (`fontset::reload`): `fontdb` gives its faces new ids.
pub(crate) fn forget() {
    if let Ok(mut kept) = kept().lock() {
        kept.clear();
    }
}

fn find(wanted: &FallbackFontQuery) -> Option<(FontData, u32)> {
    let db = crate::svg::fonts();
    let named = families(&db, wanted);
    // the standard font has every letter: the font named or its analogue only, not one of its kind
    if wanted.named_only && named.is_empty() {
        return None;
    }
    let mut list: Vec<fontdb::Family<'_>> = named.iter().map(|f| fontdb::Family::Name(f)).collect();
    if !wanted.named_only {
        list.push(if wanted.is_fixed_pitch {
            fontdb::Family::Monospace
        } else if wanted.is_serif {
            fontdb::Family::Serif
        } else {
            fontdb::Family::SansSerif
        });
    }
    let weight = if wanted.is_bold {
        wanted.font_weight.max(700)
    } else {
        wanted.font_weight
    };
    let query = fontdb::Query {
        families: &list,
        weight: fontdb::Weight(u16::try_from(weight.clamp(100, 900)).unwrap_or(400)),
        stretch: fontdb::Stretch::Normal,
        style: if wanted.is_italic {
            fontdb::Style::Italic
        } else {
            fontdb::Style::Normal
        },
    };
    let id = db.query(&query)?;
    // and of the style asked: a plain face is not taken for a bold or italic one the standard font has (Lucida Console is
    // installed on Windows without a bold face: Courier-Bold stays)
    if wanted.named_only {
        let face = db.face(id)?;
        if (wanted.is_bold && face.weight.0 < 600) || (wanted.is_italic && face.style == fontdb::Style::Normal) {
            return None;
        }
    }
    if let Ok(kept) = kept().lock()
        && let Some(font) = kept.get(&id)
    {
        return Some(font.clone());
    }
    let (data, index) = db.with_face_data(id, |data, index| (data.to_vec(), index))?;
    let font: (FontData, u32) = (Arc::new(data), index);
    if let Ok(mut kept) = kept().lock() {
        kept.insert(id, font.clone());
    }
    Some(font)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pdf_name_of_a_font_gives_the_family_it_means() {
        assert_eq!(key(family_part("TimesNewRoman,BoldItalic")), "timesnewroman");
        assert_eq!(key(family_part("ABCDEF+TimesNewRomanPSMT")), "timesnewroman");
        assert_eq!(key(family_part("Arial-BoldMT")), "arial");
        assert_eq!(key("Times New Roman"), "timesnewroman");
        // a name that is only a tail is left as it is
        assert_eq!(key("MT"), "mt");
    }

    /// The share of dark pixels in the rows `rows` of `image`.
    fn ink(image: &image::RgbaImage, rows: std::ops::Range<u32>) -> f64 {
        let mut dark = 0u64;
        let mut all = 0u64;
        for y in rows {
            for x in 0..image.width() {
                all += 1;
                if image.get_pixel(x, y).0[0] < 128 {
                    dark += 1;
                }
            }
        }
        dark as f64 / all.max(1) as f64
    }

    #[test]
    #[allow(clippy::expect_used)] // a test that cannot read its fixture should stop at once
    #[allow(clippy::print_stderr)] // a machine with no font to see by says so, rather than pass in silence
    fn the_russian_and_latvian_letters_of_a_font_the_file_does_not_hold_are_drawn() {
        // the font this machine gives for a Times New Roman not in the file; with no Russian letters in it, there is nothing to see
        let wanted = FallbackFontQuery {
            post_script_name: Some("TimesNewRoman".into()),
            font_weight: 400,
            is_serif: true,
            ..FallbackFontQuery::default()
        };
        let has_russian = find(&wanted).is_some_and(|(data, index)| {
            use skrifa::MetadataProvider;
            skrifa::FontRef::from_index((*data).as_ref(), index)
                .is_ok_and(|font| font.charmap().map('Б').is_some() && font.charmap().map('ā').is_some())
        });
        if !has_russian {
            eprintln!(
                "no font with Russian and Latvian letters for Times New Roman on this machine: the test has nothing to see"
            );
            return;
        }
        // the letters in a row, every one as wide; and words, with the widths of Times New Roman
        // and the same letters in a composite font (Type0) not in the file
        for name in ["not-embedded.pdf", "not-embedded-times.pdf", "not-embedded-cid.pdf"] {
            let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("tests/pdf")
                .join(name);
            let (page, _) = crate::pdf::render_page_scaled(&path, 0, 0.5).expect("the page drawn");
            // three lines, one to each third of the page: Latin, Russian, Latvian, Polish and Czech
            let third = page.height() / 3;
            let latin = ink(&page, 0..third);
            let russian = ink(&page, third..2 * third);
            let more = ink(&page, 2 * third..page.height());
            assert!(latin > 0.01, "{name}: the Latin line drawn: {latin}");
            assert!(
                russian > latin / 2.0,
                "{name}: the Russian line drawn as much as the Latin one: {russian} against {latin}"
            );
            assert!(
                more > latin / 2.0,
                "{name}: the Latvian and Polish line drawn as much as the Latin one: {more} against {latin}"
            );
        }
    }

    /// What hayro asks the resolver for the fonts not in the file of the first page of the test file `name`, whatever the machine's
    /// fonts are: for each, its PostScript name, `FontName`, and whether monospace, serif, bold, by the name only.
    type Asked = (Option<String>, Option<String>, bool, bool, bool, bool);

    #[allow(clippy::expect_used)] // a test that cannot read its fixture should stop at once
    fn asked(name: &str) -> Vec<Asked> {
        let asked: Arc<Mutex<Vec<Asked>>> = Arc::new(Mutex::new(Vec::new()));
        let seen = Arc::clone(&asked);
        let settings = InterpreterSettings {
            font_resolver: Arc::new(move |query: &FontQuery| {
                if let FontQuery::Fallback(wanted) = query
                    && let Ok(mut seen) = seen.lock()
                {
                    seen.push((
                        wanted.post_script_name.clone(),
                        wanted.font_name.clone(),
                        wanted.is_fixed_pitch,
                        wanted.is_serif,
                        wanted.is_bold,
                        wanted.named_only,
                    ));
                }
                resolve(query)
            }),
            ..InterpreterSettings::default()
        };
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/pdf")
            .join(name);
        let data = std::fs::read(path).expect("the fixture read");
        let pdf = hayro::hayro_syntax::Pdf::new(Arc::new(data)).expect("the fixture parsed");
        let pages = pdf.pages();
        let page = pages.first().expect("a page");
        let _ = hayro::render(
            page,
            &hayro::RenderCache::new(),
            &settings,
            &hayro::RenderSettings::default(),
            &hayro::PixmapSettings::default(),
        );
        asked.lock().expect("the queries").clone()
    }

    #[test]
    fn a_monospace_font_not_in_the_file_is_asked_for_as_monospace() {
        // hayro did not read the fixed-pitch flag (Helvetica stood for a monospace font, its letters stretched to 600), and asked
        // the system for a font of their kind where Courier has every letter but the no-break space and the soft hyphen
        let asked = asked("not-embedded-mono.pdf");
        let find = |name: &str| {
            asked
                .iter()
                .find(|q| q.0.as_deref() == Some(name))
                .unwrap_or_else(|| panic!("{name} asked of the resolver: {asked:?}"))
                .clone()
        };
        // Courier and Courier-Bold have the Latin letters of Monaco and Menlo-Bold: asked for by the name only (not a font of their
        // kind, which on Android has no bold), as monospace, bold or not
        for (name, bold) in [("Monaco", false), ("Menlo-Bold", true)] {
            let (_, font_name, fixed, _, is_bold, named_only) = find(name);
            assert_eq!(
                font_name.as_deref(),
                Some(name),
                "{name}: the descriptor's FontName read"
            );
            assert!(fixed, "{name}: asked for as fixed pitch");
            assert_eq!(is_bold, bold, "{name}: bold");
            assert!(named_only, "{name}: by the name only, Courier having its letters");
        }
        // Consolas names Russian letters, which Courier lacks: asked for as monospace, any font of its kind will do
        let (_, font_name, fixed, _, is_bold, named_only) = find("Consolas");
        assert_eq!(
            font_name.as_deref(),
            Some("Consolas"),
            "Consolas: the descriptor's FontName read"
        );
        assert!(
            fixed && !is_bold && !named_only,
            "Consolas: monospace, plain, any font of its kind"
        );
    }

    #[test]
    fn a_composite_font_not_in_the_file_named_as_a_standard_one_is_asked_for() {
        // `TimesNewRoman,Bold` in a Type0 font: hayro drew it with the standard Times-Bold, which has Latin letters only, and never
        // asked; now it asks as for any other font not in the file, serif and bold as Times-Bold is, any font of its kind
        let asked = asked("not-embedded-cid.pdf");
        let found = asked
            .iter()
            .find(|q| q.0.as_deref() == Some("TimesNewRoman,Bold"))
            .unwrap_or_else(|| panic!("TimesNewRoman,Bold asked of the resolver: {asked:?}"));
        let (_, font_name, fixed, serif, bold, named_only) = found.clone();
        assert_eq!(
            font_name.as_deref(),
            Some("TimesNewRoman,Bold"),
            "the descendant font's descriptor read"
        );
        assert!(
            serif && bold && !fixed && !named_only,
            "serif and bold, any font of its kind: {found:?}"
        );
    }

    #[test]
    #[allow(clippy::expect_used)] // a test that cannot read its fixture should stop at once
    fn a_font_whose_table_of_glyphs_is_broken_is_drawn() {
        // two lines of a square, a space and a smaller square, each in a font the file holds whose `loca` is broken: its format
        // named 256, its glyphs stored out of order; hayro drew no square of the first (boxes) and no big one of the second
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/pdf/broken-loca.pdf");
        let (page, _) = crate::pdf::render_page_scaled(&path, 0, 1.0).expect("the page drawn");
        let scale = page.width() as f64 / 160.0;
        let at = |x: f64| (x * scale) as u32;
        // the share of dark pixels between the points x0 and x1 across and y0 and y1 up
        let ink_in = |x0: f64, x1: f64, y0: f64, y1: f64| {
            let (top, bottom) = (at(160.0 - y1), at(160.0 - y0));
            let mut dark = 0u64;
            let mut all = 0u64;
            for y in top..bottom {
                for x in at(x0)..at(x1) {
                    all += 1;
                    if page.get_pixel(x, y).0[0] < 128 {
                        dark += 1;
                    }
                }
            }
            dark as f64 / all.max(1) as f64
        };
        for (line, base) in [("its format named 256", 105.0), ("its glyphs out of order", 25.0)] {
            // within the big square (32 points across of the glyph's 40, 28 up) and the small one (20 by 16), a point in from each side
            let big = ink_in(25.0, 55.0, base + 1.0, base + 27.0);
            let small = ink_in(111.0, 129.0, base + 7.0, base + 21.0);
            let space = ink_in(62.0, 98.0, base, base + 28.0);
            assert!(big > 0.9, "{line}: the big square drawn: {big}");
            assert!(small > 0.9, "{line}: the small square drawn: {small}");
            assert!(space < 0.01, "{line}: the space left empty, not another glyph: {space}");
        }
    }
}
