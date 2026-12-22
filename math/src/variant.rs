//! `mathvariant` as characters: a letter or digit of a token turned into its Mathematical Alphanumeric Symbol (Unicode 16.0,
//! U+1D400 to U+1D7FF, with the holes filled by the Letterlike Symbols U+2100 to U+214F), as MathML 3 (3.2.2, "Mathematics
//! style attributes common to token elements") asks and MathML Core does for `mi` alone with its `math-auto` transform (4.2: a
//! single character turned italic by the table of C.1, which [`transform`] reproduces: the test below checks every row).
//!
//! The four Arabic variants (`initial`, `tailed`, `looped`, `stretched`) are not mapped: the character is kept (the books
//! counted have none, math/ARCHITECTURE.md).

use crate::read::MathVariant;

/// Where the 26 capitals of a style start, and the 26 small letters.
fn latin_base(variant: MathVariant) -> Option<(u32, u32)> {
    use MathVariant as V;
    Some(match variant {
        V::Bold => (0x1D400, 0x1D41A),
        V::Italic => (0x1D434, 0x1D44E),
        V::BoldItalic => (0x1D468, 0x1D482),
        V::Script => (0x1D49C, 0x1D4B6),
        V::BoldScript => (0x1D4D0, 0x1D4EA),
        V::Fraktur => (0x1D504, 0x1D51E),
        V::DoubleStruck => (0x1D538, 0x1D552),
        V::BoldFraktur => (0x1D56C, 0x1D586),
        V::SansSerif => (0x1D5A0, 0x1D5BA),
        V::BoldSansSerif => (0x1D5D4, 0x1D5EE),
        V::SansSerifItalic => (0x1D608, 0x1D622),
        V::SansSerifBoldItalic => (0x1D63C, 0x1D656),
        V::Monospace => (0x1D670, 0x1D68A),
        _ => return None,
    })
}

/// The letters of the Mathematical Alphanumeric Symbols that Unicode encodes in the Letterlike Symbols instead (their places in
/// the block are reserved): (variant, letter, character).
const HOLES: [(MathVariant, char, char); 24] = [
    (MathVariant::Italic, 'h', '\u{210E}'),
    (MathVariant::Script, 'B', '\u{212C}'),
    (MathVariant::Script, 'E', '\u{2130}'),
    (MathVariant::Script, 'F', '\u{2131}'),
    (MathVariant::Script, 'H', '\u{210B}'),
    (MathVariant::Script, 'I', '\u{2110}'),
    (MathVariant::Script, 'L', '\u{2112}'),
    (MathVariant::Script, 'M', '\u{2133}'),
    (MathVariant::Script, 'R', '\u{211B}'),
    (MathVariant::Script, 'e', '\u{212F}'),
    (MathVariant::Script, 'g', '\u{210A}'),
    (MathVariant::Script, 'o', '\u{2134}'),
    (MathVariant::Fraktur, 'C', '\u{212D}'),
    (MathVariant::Fraktur, 'H', '\u{210C}'),
    (MathVariant::Fraktur, 'I', '\u{2111}'),
    (MathVariant::Fraktur, 'R', '\u{211C}'),
    (MathVariant::Fraktur, 'Z', '\u{2128}'),
    (MathVariant::DoubleStruck, 'C', '\u{2102}'),
    (MathVariant::DoubleStruck, 'H', '\u{210D}'),
    (MathVariant::DoubleStruck, 'N', '\u{2115}'),
    (MathVariant::DoubleStruck, 'P', '\u{2119}'),
    (MathVariant::DoubleStruck, 'Q', '\u{211A}'),
    (MathVariant::DoubleStruck, 'R', '\u{211D}'),
    (MathVariant::DoubleStruck, 'Z', '\u{2124}'),
];

/// Where the 58 Greek symbols of a style start (capitals Alpha to Omega with Theta symbol in the place of U+03A2, nabla, small
/// alpha to omega, partial differential, then the variants epsilon, theta, kappa, phi, rho, pi).
fn greek_base(variant: MathVariant) -> Option<u32> {
    use MathVariant as V;
    Some(match variant {
        V::Bold => 0x1D6A8,
        V::Italic => 0x1D6E2,
        V::BoldItalic => 0x1D71C,
        V::BoldSansSerif => 0x1D756,
        V::SansSerifBoldItalic => 0x1D790,
        _ => return None,
    })
}

/// The place of a Greek symbol in a style's run of 58.
fn greek_index(c: char) -> Option<u32> {
    let u = c as u32;
    Some(match c {
        '\u{0391}'..='\u{03A1}' | '\u{03A3}'..='\u{03A9}' => u - 0x391,
        '\u{03F4}' => 17,
        '\u{2207}' => 25,
        '\u{03B1}'..='\u{03C9}' => u - 0x3B1 + 26,
        '\u{2202}' => 51,
        '\u{03F5}' => 52,
        '\u{03D1}' => 53,
        '\u{03F0}' => 54,
        '\u{03D5}' => 55,
        '\u{03F1}' => 56,
        '\u{03D6}' => 57,
        _ => return None,
    })
}

/// Where the ten digits of a style start.
fn digit_base(variant: MathVariant) -> Option<u32> {
    use MathVariant as V;
    Some(match variant {
        V::Bold => 0x1D7CE,
        V::DoubleStruck => 0x1D7D8,
        V::SansSerif => 0x1D7E2,
        V::BoldSansSerif => 0x1D7EC,
        V::Monospace => 0x1D7F6,
        _ => return None,
    })
}

/// `c` in the style of `variant`, `None` when that style has no such character (or `variant` is `normal`).
pub fn transform(c: char, variant: MathVariant) -> Option<char> {
    if let Some(&(_, _, hole)) = HOLES.iter().find(|(v, l, _)| *v == variant && *l == c) {
        return Some(hole);
    }
    let code = match c {
        'A'..='Z' => latin_base(variant).map(|(capital, _)| capital + (c as u32 - 'A' as u32)),
        'a'..='z' => latin_base(variant).map(|(_, small)| small + (c as u32 - 'a' as u32)),
        '0'..='9' => digit_base(variant).map(|base| base + (c as u32 - '0' as u32)),
        '\u{0131}' if variant == MathVariant::Italic => Some(0x1D6A4),
        '\u{0237}' if variant == MathVariant::Italic => Some(0x1D6A5),
        '\u{03DC}' if variant == MathVariant::Bold => Some(0x1D7CA),
        '\u{03DD}' if variant == MathVariant::Bold => Some(0x1D7CB),
        _ => greek_index(c).and_then(|i| greek_base(variant).map(|base| base + i)),
    }?;
    char::from_u32(code)
}

/// The text of a token in the style of `variant` (characters with no such style kept).
pub fn apply(text: &str, variant: MathVariant) -> String {
    text.chars().map(|c| transform(c, variant).unwrap_or(c)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// MathML Core (Editor's Draft of 30 November 2026), C.1 "italic mappings": every row.
    const CORE_ITALIC: [(char, char); 112] = [
        ('A', '\u{1D434}'),
        ('B', '\u{1D435}'),
        ('C', '\u{1D436}'),
        ('D', '\u{1D437}'),
        ('E', '\u{1D438}'),
        ('F', '\u{1D439}'),
        ('G', '\u{1D43A}'),
        ('H', '\u{1D43B}'),
        ('I', '\u{1D43C}'),
        ('J', '\u{1D43D}'),
        ('K', '\u{1D43E}'),
        ('L', '\u{1D43F}'),
        ('M', '\u{1D440}'),
        ('N', '\u{1D441}'),
        ('O', '\u{1D442}'),
        ('P', '\u{1D443}'),
        ('Q', '\u{1D444}'),
        ('R', '\u{1D445}'),
        ('S', '\u{1D446}'),
        ('T', '\u{1D447}'),
        ('U', '\u{1D448}'),
        ('V', '\u{1D449}'),
        ('W', '\u{1D44A}'),
        ('X', '\u{1D44B}'),
        ('Y', '\u{1D44C}'),
        ('Z', '\u{1D44D}'),
        ('a', '\u{1D44E}'),
        ('b', '\u{1D44F}'),
        ('c', '\u{1D450}'),
        ('d', '\u{1D451}'),
        ('e', '\u{1D452}'),
        ('f', '\u{1D453}'),
        ('g', '\u{1D454}'),
        ('h', '\u{0210E}'),
        ('i', '\u{1D456}'),
        ('j', '\u{1D457}'),
        ('k', '\u{1D458}'),
        ('l', '\u{1D459}'),
        ('m', '\u{1D45A}'),
        ('n', '\u{1D45B}'),
        ('o', '\u{1D45C}'),
        ('p', '\u{1D45D}'),
        ('q', '\u{1D45E}'),
        ('r', '\u{1D45F}'),
        ('s', '\u{1D460}'),
        ('t', '\u{1D461}'),
        ('u', '\u{1D462}'),
        ('v', '\u{1D463}'),
        ('w', '\u{1D464}'),
        ('x', '\u{1D465}'),
        ('y', '\u{1D466}'),
        ('z', '\u{1D467}'),
        ('\u{0131}', '\u{1D6A4}'),
        ('\u{0237}', '\u{1D6A5}'),
        ('\u{0391}', '\u{1D6E2}'),
        ('\u{0392}', '\u{1D6E3}'),
        ('\u{0393}', '\u{1D6E4}'),
        ('\u{0394}', '\u{1D6E5}'),
        ('\u{0395}', '\u{1D6E6}'),
        ('\u{0396}', '\u{1D6E7}'),
        ('\u{0397}', '\u{1D6E8}'),
        ('\u{0398}', '\u{1D6E9}'),
        ('\u{0399}', '\u{1D6EA}'),
        ('\u{039A}', '\u{1D6EB}'),
        ('\u{039B}', '\u{1D6EC}'),
        ('\u{039C}', '\u{1D6ED}'),
        ('\u{039D}', '\u{1D6EE}'),
        ('\u{039E}', '\u{1D6EF}'),
        ('\u{039F}', '\u{1D6F0}'),
        ('\u{03A0}', '\u{1D6F1}'),
        ('\u{03A1}', '\u{1D6F2}'),
        ('\u{03F4}', '\u{1D6F3}'),
        ('\u{03A3}', '\u{1D6F4}'),
        ('\u{03A4}', '\u{1D6F5}'),
        ('\u{03A5}', '\u{1D6F6}'),
        ('\u{03A6}', '\u{1D6F7}'),
        ('\u{03A7}', '\u{1D6F8}'),
        ('\u{03A8}', '\u{1D6F9}'),
        ('\u{03A9}', '\u{1D6FA}'),
        ('\u{2207}', '\u{1D6FB}'),
        ('\u{03B1}', '\u{1D6FC}'),
        ('\u{03B2}', '\u{1D6FD}'),
        ('\u{03B3}', '\u{1D6FE}'),
        ('\u{03B4}', '\u{1D6FF}'),
        ('\u{03B5}', '\u{1D700}'),
        ('\u{03B6}', '\u{1D701}'),
        ('\u{03B7}', '\u{1D702}'),
        ('\u{03B8}', '\u{1D703}'),
        ('\u{03B9}', '\u{1D704}'),
        ('\u{03BA}', '\u{1D705}'),
        ('\u{03BB}', '\u{1D706}'),
        ('\u{03BC}', '\u{1D707}'),
        ('\u{03BD}', '\u{1D708}'),
        ('\u{03BE}', '\u{1D709}'),
        ('\u{03BF}', '\u{1D70A}'),
        ('\u{03C0}', '\u{1D70B}'),
        ('\u{03C1}', '\u{1D70C}'),
        ('\u{03C2}', '\u{1D70D}'),
        ('\u{03C3}', '\u{1D70E}'),
        ('\u{03C4}', '\u{1D70F}'),
        ('\u{03C5}', '\u{1D710}'),
        ('\u{03C6}', '\u{1D711}'),
        ('\u{03C7}', '\u{1D712}'),
        ('\u{03C8}', '\u{1D713}'),
        ('\u{03C9}', '\u{1D714}'),
        ('\u{2202}', '\u{1D715}'),
        ('\u{03F5}', '\u{1D716}'),
        ('\u{03D1}', '\u{1D717}'),
        ('\u{03F0}', '\u{1D718}'),
        ('\u{03D5}', '\u{1D719}'),
        ('\u{03F1}', '\u{1D71A}'),
        ('\u{03D6}', '\u{1D71B}'),
    ];

    #[test]
    fn italic_is_cores_table_c1() {
        for (c, italic) in CORE_ITALIC {
            assert_eq!(transform(c, MathVariant::Italic), Some(italic), "{c}");
        }
        assert_eq!(transform('∞', MathVariant::Italic), None);
        assert_eq!(transform('\u{03A2}', MathVariant::Italic), None);
    }

    #[test]
    fn other_variants_and_their_holes() {
        assert_eq!(transform('A', MathVariant::Bold), Some('\u{1D400}'));
        assert_eq!(transform('z', MathVariant::Monospace), Some('\u{1D6A3}'));
        assert_eq!(transform('R', MathVariant::DoubleStruck), Some('ℝ'));
        assert_eq!(transform('A', MathVariant::DoubleStruck), Some('\u{1D538}'));
        assert_eq!(transform('L', MathVariant::Script), Some('ℒ'));
        assert_eq!(transform('Z', MathVariant::Fraktur), Some('ℨ'));
        assert_eq!(transform('7', MathVariant::DoubleStruck), Some('\u{1D7DF}'));
        assert_eq!(transform('9', MathVariant::Monospace), Some('\u{1D7FF}'));
        assert_eq!(transform('ω', MathVariant::SansSerifBoldItalic), Some('\u{1D7C2}'));
        assert_eq!(transform('ϖ', MathVariant::Bold), Some('\u{1D6E1}'));
        // no style of its own: the character is kept by `apply`
        assert_eq!(transform('α', MathVariant::Script), None);
        assert_eq!(transform('x', MathVariant::Initial), None);
        assert_eq!(transform('x', MathVariant::Normal), None);
        assert_eq!(
            apply("sin x", MathVariant::Bold),
            "\u{1D42C}\u{1D422}\u{1D427} \u{1D431}"
        );
    }
}
