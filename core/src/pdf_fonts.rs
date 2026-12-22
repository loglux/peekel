//! The fonts a PDF names but does not hold.
//!
//! `hayro` draws a font that is not in the file with one of the 14 standard fonts it carries, which have Latin letters only: a Times
//! New Roman whose encoding names Russian letters (`Acyrillic`, `Becyrillic`...) lost every one of them (found by drawing this PC's
//! PDFs against Windows' own renderer, `docs/internal/pdf.md`). The vendored `hayro-font` asks for a font of its own when the standard
//! one lacks letters the encoding names (`vendor/README.md`); this answers: the family named, as installed (the spaces, capitals and
//! a `PSMT` left aside), then its free analogue of the same widths (`fontset`: Liberation Serif for Times New Roman), then a family of
//! its kind (monospace, serif or sans serif), of the weight and slant asked; the standard font when none is found. When the standard
//! font has every letter the file uses, hayro asks by the name only (`named_only`): the font named or its analogue, of the style
//! asked, or none (the standard font is kept). A standard font itself (Times-Bold, or `TimesNewRoman,Bold` taken for it) is
//! answered with one of its very widths and more letters (`standard`: Times New Roman, Arial, Courier New, or their analogues;
//! hayro's own when none is installed), so that a composite font named as a standard one keeps its Russian, Polish and Czech
//! letters (pdf.js's `issue5244.pdf`). The fonts are those
//! the core reads for any text (`svg::fonts`: the user's own folders, the program's, the system's; on Android the folders the reader
//! gives). The widths of the file are kept: each letter of the font found is fitted to them.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use hayro::hayro_interpret::InterpreterSettings;
use hayro::hayro_interpret::font::{FallbackFontQuery, FontData, FontQuery, StandardFont};
use hayro::hayro_interpret::hayro_cmap::CidFamily;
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
        FontQuery::Standard(font) => standard(*font).or_else(|| Some(font.get_font_data())),
        FontQuery::Fallback(wanted) => find(wanted).or_else(|| Some(wanted.pick_standard_font().get_font_data())),
    }
}

/// A font of the very widths of the standard font `font` and more letters than hayro's own (Latin only): Times New Roman, Arial,
/// Courier New, as installed, or their free analogues (Liberation, then Tinos, Arimo, Cousine, which Android fetches), of its weight
/// and slant. Symbol and ZapfDingbats keep hayro's own (their letters are not those of a text font); none found: hayro's own.
fn standard(font: StandardFont) -> Option<(FontData, u32)> {
    if OWN_STANDARD.load(std::sync::atomic::Ordering::Relaxed) {
        return None;
    }
    let family = match font {
        StandardFont::TimesRoman
        | StandardFont::TimesBold
        | StandardFont::TimesItalic
        | StandardFont::TimesBoldItalic => "Times New Roman",
        StandardFont::Helvetica
        | StandardFont::HelveticaBold
        | StandardFont::HelveticaOblique
        | StandardFont::HelveticaBoldOblique => "Arial",
        StandardFont::Courier
        | StandardFont::CourierBold
        | StandardFont::CourierOblique
        | StandardFont::CourierBoldOblique => "Courier New",
        StandardFont::Symbol | StandardFont::ZapfDingBats => return None,
    };
    let name = font.postscript_name();
    let bold = name.contains("Bold");
    let italic = name.contains("Italic") || name.contains("Oblique");
    let db = crate::svg::fonts();
    let names: Vec<&str> = std::iter::once(family)
        .chain(crate::fontset::analogues(family).iter().copied())
        .collect();
    let list: Vec<fontdb::Family<'_>> = names.iter().map(|f| fontdb::Family::Name(f)).collect();
    let id = db.query(&fontdb::Query {
        families: &list,
        weight: if bold {
            fontdb::Weight::BOLD
        } else {
            fontdb::Weight::NORMAL
        },
        stretch: fontdb::Stretch::Normal,
        style: if italic {
            fontdb::Style::Italic
        } else {
            fontdb::Style::Normal
        },
    })?;
    // of the very style: a plain face is not taken for a bold or italic one hayro's own font has
    let face = db.face(id)?;
    if bold != (face.weight.0 >= 600) || italic == (face.style == fontdb::Style::Normal) {
        return None;
    }
    load(&db, id)
}

/// hayro's own standard fonts only (`pdf::set_own_standard_fonts`).
static OWN_STANDARD: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub(crate) fn set_own_standard_fonts(own: bool) {
    OWN_STANDARD.store(own, std::sync::atomic::Ordering::Relaxed);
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

/// The families that hold the letters of a CJK character collection, serif ones (Mincho, Song, Ming, Batang) then sans serif ones
/// (Gothic, Hei), as Windows and Android name them; and a letter each must have.
fn cjk_families(family: &CidFamily) -> Option<(&'static [&'static str], &'static [&'static str], char)> {
    Some(match family {
        CidFamily::AdobeJapan1 => (
            &["Yu Mincho", "MS Mincho", "Noto Serif CJK JP", "Source Han Serif JP"],
            &[
                "Yu Gothic",
                "MS Gothic",
                "Meiryo",
                "Noto Sans CJK JP",
                "Source Han Sans JP",
            ],
            'あ',
        ),
        CidFamily::AdobeGB1 => (
            &["SimSun", "NSimSun", "Noto Serif CJK SC", "Source Han Serif SC"],
            &[
                "Microsoft YaHei",
                "SimHei",
                "DengXian",
                "Noto Sans CJK SC",
                "Source Han Sans SC",
            ],
            '国',
        ),
        CidFamily::AdobeCNS1 => (
            &["PMingLiU", "MingLiU", "Noto Serif CJK TC", "Source Han Serif TC"],
            &["Microsoft JhengHei", "Noto Sans CJK TC", "Source Han Sans TC"],
            '國',
        ),
        CidFamily::AdobeKorea1 => (
            &["Batang", "Noto Serif CJK KR", "Source Han Serif KR"],
            &["Malgun Gothic", "Gulim", "Noto Sans CJK KR", "Source Han Sans KR"],
            '한',
        ),
        _ => return None,
    })
}

/// An installed font for a CJK font the file does not hold (`perf_text_cjk_nonembedded.pdf`, `issue13343.pdf` of pdf.js's test
/// files: drawn with a Latin font, the page was other glyphs): of its language and kind, else of its language; one that has a
/// letter of the language.
fn cjk(db: &fontdb::Database, wanted: &FallbackFontQuery) -> Option<fontdb::ID> {
    let family = &wanted.character_collection.as_ref()?.family;
    cjk_of(db, family, wanted.is_serif, wanted.is_bold)
}

/// An installed font that has the letters of the CJK character collection `family`, serif or not, bold or not as asked if there is.
fn cjk_of(db: &fontdb::Database, family: &CidFamily, is_serif: bool, is_bold: bool) -> Option<fontdb::ID> {
    let (serif, sans, letter) = cjk_families(family)?;
    let (first, then) = if is_serif { (serif, sans) } else { (sans, serif) };
    let weight = if is_bold {
        fontdb::Weight::BOLD
    } else {
        fontdb::Weight::NORMAL
    };
    first.iter().chain(then).find_map(|family| {
        let id = db.query(&fontdb::Query {
            families: &[fontdb::Family::Name(family)],
            weight,
            stretch: fontdb::Stretch::Normal,
            style: fontdb::Style::Normal,
        })?;
        let has = db
            .with_face_data(id, |data, index| {
                use skrifa::MetadataProvider;
                skrifa::FontRef::from_index(data, index).is_ok_and(|font| font.charmap().map(letter).is_some())
            })
            .unwrap_or(false);
        has.then_some(id)
    })
}

fn find(wanted: &FallbackFontQuery) -> Option<(FontData, u32)> {
    let db = crate::svg::fonts();
    let named = families(&db, wanted);
    // the standard font has every letter: the font named or its analogue only, not one of its kind
    if wanted.named_only && named.is_empty() {
        return None;
    }
    // a Chinese, Japanese or Korean font not installed: one of its language, which has its letters (a font of its kind has none)
    if named.is_empty()
        && !wanted.named_only
        && let Some(id) = cjk(&db, wanted)
    {
        return load(&db, id);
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
    load(&db, id)
}

/// The face `id` of `db`, read once (`kept`).
fn load(db: &fontdb::Database, id: fontdb::ID) -> Option<(FontData, u32)> {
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

    /// A composite font not in the file whose `ToUnicode` is an identity map (the predefined `Identity-H`, or a copy of it under any name)
    /// says nothing of the letters: the codes are the glyphs' numbers in the font found, the same as with no `ToUnicode` at all. hayro
    /// read the copy as a map of the letters and drew "1" for "N" (pdf.js's `issue5801.pdf`; `vendor/README.md`). A copy that also names
    /// letters (`bfchar`) is a map of letters and is used.
    #[test]
    #[allow(clippy::expect_used)] // a test that cannot draw its fixture should stop at once
    fn an_identity_map_as_to_unicode_does_not_choose_the_letters() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/pdf/not-embedded-glyph-ids.pdf");
        let (page, _) = crate::pdf::render_page_scaled(&path, 0, 1.0).expect("the page drawn");
        // the page is 240 points high, four lines 60 points apart (their baselines 40, 100, 160, 220 from the top)
        let point = f64::from(page.height()) / 240.0;
        let ink = |line: usize| -> f64 {
            let from = ((20.0 + 60.0 * line as f64) * point) as u32;
            let rows = from..from + (40.0 * point) as u32;
            let dark: f64 = rows
                .flat_map(|y| (0..page.width()).map(move |x| (x, y)))
                .map(|(x, y)| 1.0 - f64::from(page.get_pixel(x, y).0[0]) / 255.0)
                .sum();
            dark / (f64::from(page.width()) * point)
        };
        // a baseline's place is not a whole pixel, so the edges are smoothed differently: the ink, not the pixels
        let lines: Vec<f64> = (0..4).map(ink).collect();
        assert!(lines[1] > 1.0, "the line with no ToUnicode is drawn: {lines:?}");
        for (i, name) in [(0, "the copy named Identity-H"), (2, "the copy under another name")] {
            assert!(
                (lines[i] - lines[1]).abs() < lines[1] * 0.03,
                "{name} is as no ToUnicode: {lines:?}"
            );
        }
        assert!(
            (lines[3] - lines[1]).abs() > lines[1] * 0.2,
            "a copy that names letters is used: {lines:?}"
        );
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
                // hayro's own standard fonts (Latin only), whatever is installed: what hayro asks depends on the letters they lack
                match query {
                    FontQuery::Standard(font) => Some(font.get_font_data()),
                    FontQuery::Fallback(_) => resolve(query),
                }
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
    #[allow(clippy::expect_used)] // a font that cannot be read should stop the test at once
    #[allow(clippy::print_stderr)] // a machine with none of the fonts says so, rather than pass in silence
    fn a_standard_font_is_one_of_its_very_widths_with_more_letters() {
        // hayro's own standard fonts have Latin letters only: a composite font not in the file named `TimesNewRoman,Bold`, which
        // hayro draws with Times-Bold and asks nothing more, lost its Russian, Polish and Czech letters (pdf.js's `issue5244.pdf`)
        use skrifa::MetadataProvider;
        for font in [
            StandardFont::TimesBold,
            StandardFont::Helvetica,
            StandardFont::CourierOblique,
        ] {
            let Some((data, index)) = standard(font) else {
                eprintln!("{font:?}: none of its very widths on this machine: hayro's own is kept");
                continue;
            };
            let face = skrifa::FontRef::from_index((*data).as_ref(), index).expect("the font read");
            let has = |c: char| face.charmap().map(c).is_some();
            assert!(
                has('Б') && has('ł') && has('ř'),
                "{font:?}: Russian, Polish, Czech letters"
            );
            let attributes = face.attributes();
            assert_eq!(
                attributes.weight.value() >= 600.0,
                font.postscript_name().contains("Bold"),
                "{font:?}: its weight"
            );
            assert_eq!(
                attributes.style != skrifa::attribute::Style::Normal,
                font.postscript_name().contains("Oblique"),
                "{font:?}: its slant"
            );
        }
        // Symbol and ZapfDingbats keep hayro's own
        assert!(standard(StandardFont::Symbol).is_none() && standard(StandardFont::ZapfDingBats).is_none());
    }

    #[test]
    #[allow(clippy::expect_used)] // a test that cannot read its fixture should stop at once
    #[allow(clippy::print_stderr)] // a machine with no font of the language says so, rather than pass in silence
    fn a_chinese_or_japanese_font_not_in_the_file_is_one_of_its_language() {
        // Japanese, Simplified and Traditional Chinese and Korean fonts not in the file (Ryumin-Light, STSong-Light, MSung-Light,
        // HYSMyeongJo-Medium): hayro asks with the character collection, and the
        // core answered with a Latin font, the page other glyphs; now with an installed font that has the line's letters
        type Given = Vec<(CidFamily, Option<(FontData, u32)>)>;
        let given: Arc<Mutex<Given>> = Arc::new(Mutex::new(Vec::new()));
        let seen = Arc::clone(&given);
        let settings = InterpreterSettings {
            font_resolver: Arc::new(move |query: &FontQuery| {
                let font = resolve(query);
                if let FontQuery::Fallback(wanted) = query
                    && let Some(cc) = &wanted.character_collection
                    && let Ok(mut seen) = seen.lock()
                {
                    seen.push((cc.family.clone(), font.clone()));
                }
                font
            }),
            ..InterpreterSettings::default()
        };
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/pdf/not-embedded-cjk.pdf");
        let pdf =
            hayro::hayro_syntax::Pdf::new(Arc::new(std::fs::read(path).expect("the fixture read"))).expect("parsed");
        let pages = pdf.pages();
        let _ = hayro::render(
            pages.first().expect("a page"),
            &hayro::RenderCache::new(),
            &settings,
            &hayro::RenderSettings::default(),
            &hayro::PixmapSettings::default(),
        );
        let given = given.lock().expect("the queries").clone();
        for (family, line) in [
            (CidFamily::AdobeJapan1, "日本語の文字"),
            (CidFamily::AdobeGB1, "中文字体测试"),
            (CidFamily::AdobeCNS1, "繁體中文字型"),
            (CidFamily::AdobeKorea1, "한국어글꼴"),
        ] {
            let (_, font) = given
                .iter()
                .find(|(f, _)| *f == family)
                .unwrap_or_else(|| panic!("{family:?} asked of the resolver: {given:?}", given = given.len()));
            if cjk_of(&crate::svg::fonts(), &family, false, false).is_none() {
                eprintln!("{family:?}: no font of the language on this machine: the test has nothing to see");
                continue;
            }
            let (data, index) = font.clone().expect("a font given");
            use skrifa::MetadataProvider;
            let face = skrifa::FontRef::from_index((*data).as_ref(), index).expect("the font read");
            for c in line.chars() {
                assert!(face.charmap().map(c).is_some(), "{family:?}: {c} in the font given");
            }
        }
    }

    #[test]
    #[allow(clippy::expect_used)] // a test that cannot read its fixture should stop at once
    #[allow(clippy::print_stderr)] // a machine with no Japanese font says so, rather than pass in silence
    fn vertical_japanese_in_a_font_not_in_the_file_takes_the_vertical_forms() {
        // あ〜あーあ in one column (UniJIS-UCS2-V): the wave dash and the long vowel mark were drawn in their horizontal forms,
        // lying across the column; the font's vertical forms (`vert`) stand along it
        if cjk_of(&crate::svg::fonts(), &CidFamily::AdobeJapan1, false, false).is_none() {
            eprintln!("no Japanese font on this machine: the test has nothing to see");
            return;
        }
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/pdf/not-embedded-vertical.pdf");
        let (page, _) = crate::pdf::render_page_scaled(&path, 0, 4.0).expect("the page drawn");
        let scale = page.width() as f64 / 100.0;
        // the width and the height, in points, of the ink within glyph `i`'s em square (x 30 to 70, y 200 - 40 i to 240 - 40 i)
        let ink = |i: f64| {
            let (x0, x1) = ((30.0 * scale) as u32, (70.0 * scale) as u32);
            let (top, bottom) = (((20.0 + 40.0 * i) * scale) as u32, ((60.0 + 40.0 * i) * scale) as u32);
            let (mut left, mut right, mut up, mut down) = (u32::MAX, 0, u32::MAX, 0);
            for y in top..bottom.min(page.height()) {
                for x in x0..x1.min(page.width()) {
                    if page.get_pixel(x, y).0[0] < 128 {
                        (left, right, up, down) = (left.min(x), right.max(x), up.min(y), down.max(y));
                    }
                }
            }
            assert!(left <= right, "glyph {i}: drawn");
            (f64::from(right - left) / scale, f64::from(down - up) / scale)
        };
        for (i, name) in [(1.0, "the wave dash"), (3.0, "the long vowel mark")] {
            let (width, height) = ink(i);
            assert!(height > width, "{name}: upright, {width:.1} wide and {height:.1} high");
        }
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
