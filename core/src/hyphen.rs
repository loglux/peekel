//! Where a word may be broken at the end of a line: the places `hypher` gives (TeX's hyphenation patterns, compiled into the program)
//! in the word's language, the language of its paragraph as the book gives it (`book::Style::lang`). A paragraph whose language is
//! not known has its Cyrillic words broken as Russian and the rest not at all, as the core did before it knew a book's language.
//!
//! Two rules of the core's own over the patterns, for the languages written in Cyrillic: a piece with no vowel goes with the one
//! before it (the patterns give "та-к-же", "Бо-п-ре": "так-же", "Боп-ре"), and each side of a break keeps a vowel. A hyphen already in
//! a word (`кто-то`, `well-known`) is a place to break too, the hyphen staying at the end of the line.

use hypher::Lang;

/// The places in `word` (indices of its chars: a break before that char) where it may be broken, in its paragraph's language
/// `lang` (a BCP 47 tag: `ru`, `en-GB`; `None` when not known), in order. A place after a hyphen already in the word needs no hyphen
/// added; the others do.
pub fn points(word: &str, lang: Option<&str>) -> Vec<usize> {
    let chars: Vec<char> = word.chars().collect();
    let given = lang.and_then(language);
    let mut out = Vec::new();
    let mut start = 0;
    while start < chars.len() {
        if !chars[start].is_alphabetic() {
            // a hyphen in the word: letters on both sides of it
            if chars[start] == '-'
                && start >= 2
                && chars[start - 2].is_alphabetic()
                && chars[start - 1].is_alphabetic()
                && chars.get(start + 1).is_some_and(|c| c.is_alphabetic())
            {
                out.push(start + 1);
            }
            start += 1;
            continue;
        }
        let end = (start..chars.len())
            .find(|&i| !chars[i].is_alphabetic())
            .unwrap_or(chars.len());
        let run: String = chars[start..end].iter().collect();
        let cyrillic = run.chars().any(is_cyrillic);
        let lang = given.or(if cyrillic { Some(Lang::Russian) } else { None });
        if let Some(lang) = lang {
            out.extend(breaks(&run, lang, cyrillic).into_iter().map(|at| start + at));
        }
        start = end;
    }
    out.sort_unstable();
    out.dedup();
    out
}

/// The `hypher` language of a BCP 47 tag, by its first part: `ru`, `en-GB` (English), `de-CH`; `None` for a language whose patterns
/// are not in the program.
fn language(tag: &str) -> Option<Lang> {
    let primary = tag.split(['-', '_']).next()?.trim().to_ascii_lowercase();
    let code: [u8; 2] = primary.as_bytes().try_into().ok()?;
    Lang::from_iso(code)
}

/// The places in a run of letters, by the patterns of `lang`; with the rules of Cyrillic when `cyrillic`.
fn breaks(run: &str, lang: Lang, cyrillic: bool) -> Vec<usize> {
    let mut pieces: Vec<String> = hypher::hyphenate(run, lang).map(str::to_string).collect();
    if cyrillic {
        // a piece with no vowel goes with the one before it (or, the first, with the one after)
        let mut merged: Vec<String> = Vec::with_capacity(pieces.len());
        for piece in pieces {
            match merged.last_mut() {
                Some(last) if !piece.chars().any(is_vowel) || !last.chars().any(is_vowel) => last.push_str(&piece),
                _ => merged.push(piece),
            }
        }
        pieces = merged;
    }
    let mut out = Vec::new();
    let mut at = 0;
    for piece in &pieces[..pieces.len().saturating_sub(1)] {
        at += piece.chars().count();
        out.push(at);
    }
    out
}

fn is_cyrillic(c: char) -> bool {
    matches!(c, '\u{0400}'..='\u{04FF}')
}

/// A vowel of a language written in Cyrillic (Russian, Ukrainian, Belarusian, Bulgarian).
fn is_vowel(c: char) -> bool {
    matches!(
        c.to_lowercase().next().unwrap_or(c),
        'а' | 'е' | 'ё' | 'и' | 'о' | 'у' | 'ы' | 'э' | 'ю' | 'я' | 'і' | 'ї' | 'є' | 'ў'
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The word with its breaks shown by `-`.
    fn shown(word: &str, lang: Option<&str>) -> String {
        let breaks = points(word, lang);
        word.chars()
            .enumerate()
            .flat_map(|(i, c)| {
                let mark = breaks.contains(&i) && !word.chars().nth(i.wrapping_sub(1)).is_some_and(|p| p == '-');
                mark.then_some('-').into_iter().chain(std::iter::once(c))
            })
            .collect()
    }

    #[test]
    fn russian_words_are_broken_between_syllables_by_the_patterns() {
        assert_eq!(shown("несколько", Some("ru")), "несколь-ко");
        assert_eq!(shown("закричал", Some("ru")), "за-кри-чал");
        assert_eq!(shown("эпиграф", Some("ru")), "эпи-граф");
        assert_eq!(shown("сердце", Some("ru")), "серд-це");
        // a paragraph whose language is not known: its Cyrillic words as Russian
        assert_eq!(shown("закричал", None), "за-кри-чал");
    }

    #[test]
    fn a_piece_with_no_vowel_goes_with_the_one_before() {
        assert_eq!(shown("также", Some("ru")), "так-же");
        assert!(!shown("Бопре", Some("ru")).contains("-п-"));
    }

    #[test]
    fn short_words_punctuation_and_numbers_are_left_as_they_are() {
        assert!(points("он", Some("ru")).is_empty());
        assert_eq!(shown("«закричал»,", Some("ru")), "«за-кри-чал»,");
        assert!(points("", Some("ru")).is_empty());
        assert!(points("1999", Some("ru")).is_empty());
    }

    #[test]
    fn a_word_is_broken_in_its_paragraphs_language_and_not_when_it_is_not_known() {
        assert_eq!(shown("hyphenation", Some("en")), "hy-phen-ation");
        assert_eq!(shown("hyphenation", Some("en-GB")), "hy-phen-ation");
        assert!(points("hyphenation", None).is_empty());
        assert!(points("Silbentrennung", Some("de")).len() > 1);
        // a language with no patterns in the program
        assert!(points("hyphenation", Some("ja")).is_empty());
    }

    #[test]
    fn a_hyphen_in_the_word_is_a_place_to_break() {
        // a break right after the hyphen, and none added there
        let word = "кто-нибудь";
        assert!(points(word, Some("ru")).contains(&4));
        assert!(shown(word, Some("ru")).starts_with("кто-ни"));
    }
}
