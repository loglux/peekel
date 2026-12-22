//! Islands in a paragraph's text: a stretch written in a language other than prose, found and broken by its own rules, the prose
//! around it by Unicode's (`docs/internal/layout.md`, "Islands"; the author's idea, 14 December 2026). The first kind: addresses of
//! the web and e-mails, found by `linkify`. A line is broken in one only where The Chicago Manual of Style (17th ed., 6.17) allows,
//! and never with a hyphen (one added would be read as a part of it): after a colon or a double slash; before a single slash, a
//! tilde, a period, a comma, a hyphen, an underscore, a question mark, a number sign, a percent sign (and an at sign, of an
//! e-mail); before or after an equals sign or an ampersand. Nowhere else, and no word of it hyphenated by its language.
//!
//! The second and third kinds (the author's yes, 15 December 2026, to the rules drawn from the set's lists): a path of a file
//! (three parts or more parted by `/` or `\`: `refs/heads/master`, `/usr/bin/env`), broken only before a slash; an option of a
//! command (`--global`, `-am`, `-S`, `--format=short`, CSS's `-epub-writing-mode`), never broken (first tried with a break after its
//! `=`: Pro Git's "опцией --date=" | "option", the very place the author found on 14 December 2026, read worse than the option
//! whole on the next line).
//!
//! The fourth and fifth (the author's yes the same day, to the rules drawn from the set's lists): a formula written as text (a
//! sign of mathematics, `x=0`, `t+1`, `π/2`, `1/2`), broken only after a relation or a plus, a minus or a times sign, as TeX breaks
//! a formula, never after a slash nor inside brackets; code written as text (`${this.name}`, `this.courses.push(course)`, `f()`),
//! broken only after a comma or a semicolon and before the period of a call.

use std::ops::Range;

/// What an island is: it says where a line may break in it (`breaks_in`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Address,
    Path,
    Option,
    Math,
    Code,
}

/// An island of a word: its chars and its kind.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Island {
    pub(crate) range: Range<usize>,
    pub(crate) kind: Kind,
}

/// The islands of a unit's text (one word, between spaces).
pub(crate) fn islands(word: &str) -> Vec<Island> {
    let found = addresses(word);
    if !found.is_empty() {
        return found;
    }
    // the word less the marks around it (a sentence's comma, a quotation's marks), and less a bracket around it that it does not
    // open or close itself (`(/etc/gitconfig).`, but `displayCourses()` and `γ(θ)` whole)
    let trim = |c: char| {
        matches!(
            c,
            '.' | ',' | ';' | ':' | '«' | '»' | '"' | '“' | '”' | '\'' | '!' | '?'
        )
    };
    let mut core = word.trim_start_matches(trim).trim_end_matches(trim);
    loop {
        let (open, close) = (core.matches(['(', '[']).count(), core.matches([')', ']']).count());
        let trimmed = if close > open {
            core.strip_suffix([')', ']']).map(|c| c.trim_end_matches(trim))
        } else if open > close {
            core.strip_prefix(['(', '[']).map(|c| c.trim_start_matches(trim))
        } else if core.starts_with('(') && core.ends_with(')') && core.len() > 2 {
            // brackets round the whole of it: `(/etc/gitconfig)`
            core.get(1..core.len() - 1)
        } else {
            None
        };
        match trimmed {
            Some(shorter) => core = shorter,
            None => break,
        }
    }
    if core.is_empty() {
        return Vec::new();
    }
    // where it begins in the word, in chars (`core` is a slice of `word`)
    let start = word[..core.as_ptr() as usize - word.as_ptr() as usize].chars().count();
    let range = start..start + core.chars().count();
    let kind = if is_option(core) {
        Kind::Option
    } else if is_path(core) {
        Kind::Path
    } else if is_code(core) {
        Kind::Code
    } else if is_math(core) {
        Kind::Math
    } else {
        return Vec::new();
    };
    vec![Island { range, kind }]
}

/// Signs only mathematics writes (a minus sign, not a hyphen; `π`).
const SIGNS: &str = "→←↔⇒⇔∞±∓≥≤≠≈≡×÷√∑∏∫∂∇∈∉⊂⊃∪∩∀∃⋅∕−π";
/// Where a formula may break: after a relation, an arrow, a plus, a minus or a times sign (TeX's places).
const MATH_BREAKS: &str = "=<>≤≥≠≈≡→⇒⇔+−×";

/// Code written as text: a letter, and `${`, `$(`, `%(`, `=>`, `==`, `::`, a backquote, `()`, or a call of a method (`a.b(`).
fn is_code(word: &str) -> bool {
    if !word.chars().any(|c| c.is_ascii_alphabetic()) {
        return false;
    }
    if ["${", "$(", "%(", "=>", "==", "::", "`", "()"]
        .iter()
        .any(|m| word.contains(m))
    {
        return true;
    }
    // a method called: a period, a name, a bracket
    word.match_indices('.').any(|(at, _)| {
        let name: String = word[at + 1..]
            .chars()
            .take_while(|c| c.is_alphanumeric() || *c == '_')
            .collect();
        !name.is_empty() && word[at + 1 + name.len()..].starts_with('(') && at > 0
    })
}

/// A formula written as text: a sign of `SIGNS`; a Greek letter with a bracket, a digit or an operator (`γ(θ)`); a relation of
/// short operands (`x=0`, `N>0`); short operands with `+`, `*`, `^`, `×` or `/` between them and no three letters in a row (not a
/// word: `t+1`, `1/x`, `1/2`, `12+22+32`).
fn is_math(word: &str) -> bool {
    if word.chars().count() < 2 {
        return false;
    }
    if word.chars().any(|c| SIGNS.contains(c)) {
        return true;
    }
    let greek = word.chars().any(|c| matches!(c, 'α'..='ω' | 'Α'..='Ω'));
    if greek && word.chars().any(|c| c.is_ascii_digit() || "()=+*/^<>".contains(c)) {
        return true;
    }
    let operand = |part: &str| {
        let n = part.chars().count();
        (1..=6).contains(&n)
            && part
                .chars()
                .all(|c| c.is_alphanumeric() || matches!(c, '.' | '\'' | '′' | '(' | ')'))
    };
    let three_letters = |part: &str| {
        let mut run = 0;
        part.chars().any(|c| {
            run = if c.is_alphabetic() { run + 1 } else { 0 };
            run >= 3
        })
    };
    if word.contains(['=', '<', '>']) {
        // each side a short operand or an expression of them (`f(x+y)=xy+z`)
        let term = |part: &str| {
            let n = part.chars().count();
            (1..=16).contains(&n)
                && !three_letters(part)
                && part.chars().all(|c| c.is_alphanumeric() || "+-*/^().'′×".contains(c))
        };
        let parts: Vec<&str> = word.split(['=', '<', '>']).collect();
        return parts.len() >= 2 && parts.iter().all(|p| operand(p) || term(p));
    }
    let three_letters = three_letters(word);
    if three_letters || !word.contains(['+', '*', '^', '×', '/']) {
        return false;
    }
    let parts: Vec<&str> = word.split(['+', '*', '^', '×', '/']).collect();
    parts.len() >= 2 && parts.iter().all(|p| operand(p))
}

/// An option of a command: `--` and a small letter, then letters, digits and hyphens (`--recurse-submodules`); or `-` and one letter
/// (`-S`), or `-` and a small letter and more (`-am`, `-epub-writing-mode`); either with `=` and a value. Not `--If` (Gutenberg's dash
/// before a word), nor `-5`, nor a word of another alphabet.
fn is_option(word: &str) -> bool {
    let name = word.split('=').next().unwrap_or(word);
    let tail_ok = |rest: &str| {
        rest.chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
    };
    if let Some(rest) = name.strip_prefix("--") {
        rest.chars().next().is_some_and(|c| c.is_ascii_lowercase()) && tail_ok(rest)
    } else if let Some(rest) = name.strip_prefix('-') {
        let mut chars = rest.chars();
        match (chars.next(), chars.next()) {
            (Some(c), None) => c.is_ascii_alphabetic(),
            (Some(c), Some(_)) => c.is_ascii_lowercase() && tail_ok(rest),
            _ => false,
        }
    } else {
        false
    }
}

/// A path: three parts or more parted by `/` or by `\`; not digits and marks alone (a date, `1/2/3`), not markup or code shown as
/// text (`<`, `>`, `=`, `"`, `*`, `(`, `)`: step 3's), not a run of base64 (a picture written into a page's text).
fn is_path(word: &str) -> bool {
    (word.matches('/').count() >= 2 || word.matches('\\').count() >= 2)
        && !word.contains(['<', '>', '=', '"', '*', '(', ')'])
        && !word
            .chars()
            .all(|c| c.is_ascii_digit() || matches!(c, '/' | '\\' | '.' | '-'))
        && !base64(word)
}

/// Whether `word` looks like base64: 24 chars or more of its alphabet alone, with small and capital letters and digits together, or
/// with most of its parts (between `/` and `+`) of four letters or more without a vowel.
fn base64(word: &str) -> bool {
    let core = word.trim_matches(['/', '\\']);
    if core.chars().count() < 24
        || !core
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '/' | '='))
    {
        return false;
    }
    let mixed = core.chars().any(|c| c.is_ascii_lowercase())
        && core.chars().any(|c| c.is_ascii_uppercase())
        && core.chars().any(|c| c.is_ascii_digit());
    let parts: Vec<&str> = core.split(['/', '+']).filter(|p| !p.is_empty()).collect();
    let vowelless = parts
        .iter()
        .filter(|p| p.len() >= 4 && !p.chars().any(|c| "aeiouAEIOU".contains(c)))
        .count();
    mixed || vowelless * 2 >= parts.len()
}

/// The addresses and e-mails of a word (`linkify`).
fn addresses(word: &str) -> Vec<Island> {
    // a word with neither of the marks every address and e-mail has is none (most words: no finder run)
    if !word.contains(['.', '@', ':']) {
        return Vec::new();
    }
    let mut finder = linkify::LinkFinder::new();
    finder.url_must_have_scheme(false);
    finder
        .links(word)
        .filter(|link| *link.kind() == linkify::LinkKind::Email || addressed(link.as_str()))
        .map(|link| {
            let start = word[..link.start()].chars().count();
            start..start + link.as_str().chars().count()
        })
        .filter(|r| r.len() > 1)
        .map(|range| Island {
            range,
            kind: Kind::Address,
        })
        .collect()
}

/// The top-level domains of the web an address without a scheme is taken by (`linkify`, asked for none, takes any name with a
/// dot: "MI.MMA", a section of a linear algebra; "section004.xhtml", a file in a listing; "Node.js"): the generic ones books name,
/// and the countries' most written, in lower case as addresses are written. Not those that are also the endings of files a book
/// names (`.md`, `.py`, `.rs`, `.sh`, `.pl`): "README.md" is a file far oftener than a site of Moldova; nor `.name`, `.pro`,
/// `.int`, `.museum`, the endings of a program's names ("this.name") far oftener than of a site.
const DOMAINS: [&str; 58] = [
    "com", "org", "net", "edu", "gov", "mil", "info", "io", "dev", "app", "ai", "biz", "uk", "de", "ru", "fr", "jp",
    "cn", "it", "es", "nl", "ca", "au", "ch", "se", "no", "fi", "dk", "at", "be", "ie", "nz", "in", "br", "mx", "kr",
    "ua", "by", "kz", "il", "za", "eu", "us", "gr", "cz", "hu", "ro", "pt", "tr", "lv", "lt", "ee", "su", "tv", "me",
    "cc", "ar", "cl",
];

/// Whether `link` (an address `linkify` found) is one: with a scheme (`https://`, `ftp://`), beginning `www.`, or a name ending in
/// one of `DOMAINS`.
fn addressed(link: &str) -> bool {
    if link.contains("://") || link.get(..4).is_some_and(|w| w.eq_ignore_ascii_case("www.")) {
        return true;
    }
    let host = link.split(['/', '?', '#', ':']).next().unwrap_or(link);
    DOMAINS.contains(&host.rsplit('.').next().unwrap_or(""))
}

/// The least piece of an island a line may begin or end with: no "www" at a line's end, no "g" at the next one's start.
const LEAST_HEAD: usize = 4;
const LEAST_TAIL: usize = 3;

/// Whether a line may break in `island` (its chars), of `kind`, before its char `at`, leaving no piece too short to read: an
/// address at one of Chicago's places (`breaks_between`), not within its `www.` nor just after it (`www.` stays with the name after
/// it); a path before a slash; an option nowhere.
pub(crate) fn breaks_in(kind: Kind, island: &[char], at: usize) -> bool {
    if at < LEAST_HEAD || at + LEAST_TAIL > island.len() {
        return false;
    }
    match kind {
        Kind::Address => {}
        // a path before a slash; an option nowhere (its `=` and value with it: "опцией --date=" | "option" read badly, Pro Git)
        Kind::Path => return matches!(island[at], '/' | '\\'),
        Kind::Option => return false,
        Kind::Math => {
            // after a relation or an operator, outside brackets
            let depth: i32 = island[..at]
                .iter()
                .map(|&c| match c {
                    '(' | '[' | '{' => 1,
                    ')' | ']' | '}' => -1,
                    _ => 0,
                })
                .sum();
            return depth <= 0 && MATH_BREAKS.contains(island[at - 1]);
        }
        Kind::Code => {
            // after a comma or a semicolon; before the period of a call (`this.courses` | `.push(course)`)
            let (before, after) = (island[at - 1], island[at]);
            return matches!(before, ',' | ';')
                || (after == '.'
                    && (before.is_alphanumeric() || before == ')')
                    && island.get(at + 1).is_some_and(|c| c.is_alphabetic()));
        }
    }
    let text: String = island.iter().collect::<String>().to_ascii_lowercase();
    let after_scheme = text.find("://").map_or(0, |i| i + 3);
    if text[after_scheme..].starts_with("www.") && at > after_scheme && at <= after_scheme + 4 {
        return false;
    }
    breaks_between(island[at - 1], island[at], at.checked_sub(2).map(|p| island[p]))
}

/// Whether a line may break between `before` and `after`, two chars of an island (Chicago's places, above).
pub(crate) fn breaks_between(before: char, after: char, previous: Option<char>) -> bool {
    // after a colon, after a double slash; a scheme's `://` kept whole (`https:` alone at a line's end reads as no address)
    if before == ':' && after != '/' || before == '/' && previous == Some('/') && after != '/' {
        return true;
    }
    // before or after an equals sign or an ampersand
    if matches!(before, '=' | '&') || matches!(after, '=' | '&') {
        return true;
    }
    // before a single slash (not one of a double), and the other marks
    match after {
        '/' => before != '/' && before != ':',
        '~' | '.' | ',' | '-' | '_' | '?' | '#' | '%' | '@' => true,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(word: &str) -> Vec<String> {
        let chars: Vec<char> = word.chars().collect();
        islands(word)
            .into_iter()
            .map(|i| chars[i.range].iter().collect())
            .collect()
    }

    fn kind(word: &str) -> Option<Kind> {
        islands(word).first().map(|i| i.kind)
    }

    /// Paths and options, as the set has them; the prose and noise they are not
    #[test]
    fn paths_and_options_are_found_and_their_likes_are_not() {
        for path in [
            "refs/heads/master",
            "/usr/bin/env",
            "~/.ssh/authorized_keys",
            "(/etc/gitconfig).",
            "C:\\Users\\me\\file.txt",
        ] {
            assert_eq!(kind(path), Some(Kind::Path), "{path}");
        }
        assert_eq!(found("(/etc/gitconfig)."), ["/etc/gitconfig"]);
        for option in [
            "--global",
            "-am",
            "-S",
            "--format=short",
            "-epub-writing-mode",
            "--recurse-submodules,",
        ] {
            assert_eq!(kind(option), Some(Kind::Option), "{option}");
        }
        for math in [
            "x=0",
            "N>0",
            "t+1",
            "1/x",
            "π/2",
            "−π/2",
            "3×3",
            "γ(θ)",
            "1/2",
            "i)1≤i≤n",
            "12+22+32",
        ] {
            assert_eq!(kind(math), Some(Kind::Math), "{math}");
        }
        for code in [
            "${this.name}",
            "this.courses.push(course)",
            "displayCourses()",
            "first-line/::first-letter",
            "%(refname)",
        ] {
            assert_eq!(kind(code), Some(Kind::Code), "{code}");
        }
        for neither in [
            "SHA-1",
            "UTF-8",
            "1990-91",
            "3-4",
            "CIFAR-10",
            "Σίβυλλα",
            "λόγος",
            "e.g.",
            "and",
            "1990",
            "words,",
        ] {
            assert_eq!(kind(neither), None, "{neither}");
        }
        for neither in [
            "--If",
            "-5",
            "-то",
            "N/A",
            "and/or",
            "1/2/2026",
            "<bvar><ci>x</ci></bvar>",
            "word",
            "x-axis",
            "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg==",
        ] {
            // neither a path nor an option (`N/A`, `1/2/2026` are short formulas, harmlessly)
            assert!(!matches!(kind(neither), Some(Kind::Path | Kind::Option)), "{neither}");
        }
    }

    /// Addresses with and without a scheme and e-mails are islands, their surrounding punctuation not; prose is none
    #[test]
    fn addresses_and_emails_are_found_and_prose_is_not() {
        assert_eq!(
            found("https://doi.org/10.1007/978-3-031-12409-9"),
            ["https://doi.org/10.1007/978-3-031-12409-9"]
        );
        assert_eq!(found("(www.gutenberg.org/donate)."), ["www.gutenberg.org/donate"]);
        assert_eq!(found("standardebooks.org,"), ["standardebooks.org"]);
        assert_eq!(found("editor@example.com"), ["editor@example.com"]);
        for prose in [
            "MI.MMA",
            "Node.js",
            "README.md",
            "main.py",
            "this.name",
            "index.html",
            "section004.xhtml",
            "Fig.3.2",
            "N/A",
            "and/or",
            "TCP/IP",
            "1/2",
            "Мбит/с",
            "end.",
            "e.g.",
            "U.S.A.",
            "10:30",
            "word",
        ] {
            // no address (a short formula, `N/A`, `1/2`, is an island of another kind)
            assert!(
                islands(prose).iter().all(|i| i.kind != Kind::Address),
                "{prose}: {:?}",
                found(prose)
            );
        }
    }

    /// Chicago's places, and no other
    #[test]
    fn an_address_breaks_only_where_chicago_allows() {
        let places = |word: &str| -> String {
            let chars: Vec<char> = word.chars().collect();
            let mut out = String::new();
            for (i, c) in chars.iter().enumerate() {
                if i > 0 && breaks_between(chars[i - 1], *c, i.checked_sub(2).map(|p| chars[p])) {
                    out.push('|');
                }
                out.push(*c);
            }
            out
        };
        assert_eq!(
            places("https://www.ex-ample.org/a_b?x=1&y=2#top"),
            "https://|www|.ex|-ample|.org|/a|_b|?x|=|1|&|y|=|2|#top"
        );
        assert_eq!(places("name@host.com"), "name|@host|.com");
        // in an island: not within `www.`, no piece shorter than 4 at its start or 3 at its end
        let island = |word: &str| -> String {
            let chars: Vec<char> = word.chars().collect();
            let kind = kind(word).unwrap_or(Kind::Address);
            let mut out = String::new();
            for (i, c) in chars.iter().enumerate() {
                if i > 0 && breaks_in(kind, &chars, i) {
                    out.push('|');
                }
                out.push(*c);
            }
            out
        };
        assert_eq!(island("www.gutenberg.org/donate"), "www.gutenberg|.org|/donate");
        assert_eq!(island("https://www.example.org/abc"), "https://|www.example|.org|/abc");
        assert_eq!(island("a.b.org"), "a.b.org");
        assert_eq!(island("/usr/local/bin/extMerge"), "/usr|/local|/bin|/extMerge");
        assert_eq!(island("--recurse-submodules"), "--recurse-submodules");
        assert_eq!(island("--format=short"), "--format=short");
        assert_eq!(island("a+b=c+d"), "a+b=|c+d");
        assert_eq!(island("f(x+y)=xy+z"), "f(x+y)=|xy+z");
        assert_eq!(island("1/2"), "1/2");
        assert_eq!(island("this.courses.push(course)"), "this|.courses|.push(course)");
    }
}
