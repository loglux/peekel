//! The operator dictionary of MathML Core (Editor's Draft of 30 November 2026, B.1 "Operator Dictionary", the compact form):
//! which category an operator's text and form fall in, and what spacing and properties that category gives
//! ([`properties`]). The tables below are B.1's Figures 25 to 27 as the specification prints them (Figure 27 taken from its
//! text by `math/tools/operator-dictionary.py`), 236 ranges of keys and the two categories with no encoding; nothing of an
//! implementation was copied.
//!
//! This software includes material copied from or derived from MathML Core (https://w3c.github.io/mathml-core/). Copyright (c)
//! 2026 World Wide Web Consortium (W3C). Used under the W3C Software and Document License
//! (https://www.w3.org/copyright/software-license-2023/); the notice is in `THIRD-PARTY-LICENSES.txt` (`tools/third-party.py`).
//!
//! The layout uses the spacing (`lspace`, `rspace`), `largeop`, `stretchy` and `symmetric` (with the intrinsic stretch axis of
//! Figure 28, [`inline_axis`]); `movablelimits` is read for step 4 (math/ARCHITECTURE.md, "Plan").

use crate::read::Form;

/// A category of B.1, Figure 26.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(missing_docs)] // the categories of the same names
pub enum Category {
    Default,
    ForceDefault,
    A,
    B,
    C,
    D,
    E,
    F,
    G,
    H,
    I,
    J,
    K,
    L,
    M,
}

/// What a category gives an operator (B.1, Figure 26): spacing in em and four properties.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Properties {
    /// Space before, in em of the operator's font.
    pub lspace: f32,
    /// Space after, in em of the operator's font.
    pub rspace: f32,
    /// Stretches with what is next to it.
    pub stretchy: bool,
    /// Stretches as much above the axis as below.
    pub symmetric: bool,
    /// Drawn larger in display style.
    pub largeop: bool,
    /// Its limits become scripts when not in display style (a later step).
    pub movablelimits: bool,
}

/// The two-character ASCII operators of B.1, Figure 24, in order: the `n`th is looked up as U+0320 + `n`.
const TWO_ASCII: [&str; 18] = [
    "!!", "!=", "&&", "**", "*=", "++", "+=", "--", "-=", "->", "//", "/=", ":=", "<=", "<>", "==", ">=", "||",
];

/// Category L (prefix) and M (infix) of Figure 25, which have no encoding in Figure 27.
const L_PREFIX: [char; 6] = ['\u{2145}', '\u{2146}', '\u{2202}', '\u{221A}', '\u{221B}', '\u{221C}'];
const M_INFIX: [char; 3] = [',', ':', ';'];

/// B.1, Figure 27: (first key, how many keys, the category's encoding), sorted by key. A key is the character (U+0000 to U+03FF
/// as it is, U+2000 to U+2BFF less 0x1C00) plus 0x1000 for prefix or 0x2000 for postfix.
#[rustfmt::skip]
const ENTRIES: [(u16, u8, u8); 236] = [
    (0x0025, 1, 0x8),    (0x002A, 1, 0x8),    (0x002B, 1, 0x4),    (0x002D, 1, 0x4),    (0x002E, 1, 0x8),    (0x002F, 1, 0xC),
    (0x003F, 2, 0x8),    (0x005C, 1, 0xC),    (0x005E, 1, 0x8),    (0x005F, 1, 0xC),    (0x00B1, 1, 0x4),    (0x00B7, 1, 0x8),
    (0x00D7, 1, 0x8),    (0x00F7, 1, 0x4),    (0x0322, 1, 0x4),    (0x0323, 1, 0x8),    (0x032E, 1, 0x8),    (0x0422, 1, 0x8),
    (0x0443, 1, 0x8),    (0x0444, 1, 0x4),    (0x0461, 4, 0xC),    (0x0590, 6, 0x0),    (0x059A, 16, 0x0),    (0x05AA, 5, 0x0),
    (0x05B0, 6, 0x0),    (0x05B9, 1, 0x0),    (0x05BC, 16, 0x0),    (0x05CC, 10, 0x0),    (0x05DA, 16, 0x0),    (0x05EA, 7, 0x0),
    (0x05F3, 13, 0x0),    (0x0606, 1, 0xC),    (0x0612, 5, 0x4),    (0x0617, 3, 0x8),    (0x0627, 4, 0x4),    (0x0636, 1, 0x4),
    (0x0638, 1, 0x4),    (0x0640, 1, 0x8),    (0x068C, 3, 0x4),    (0x0693, 4, 0x4),    (0x0697, 1, 0x8),    (0x0698, 1, 0x4),
    (0x0699, 3, 0x8),    (0x069D, 3, 0x4),    (0x06A0, 2, 0x8),    (0x06BA, 1, 0x8),    (0x06BB, 3, 0x4),    (0x06C4, 4, 0x8),
    (0x06C9, 4, 0x8),    (0x06CE, 2, 0x4),    (0x06D2, 2, 0x4),    (0x0705, 2, 0x8),    (0x0B94, 1, 0x0),    (0x0B95, 3, 0x4),
    (0x0B99, 1, 0x0),    (0x0B9B, 7, 0x0),    (0x0BA5, 2, 0x0),    (0x0BA8, 8, 0x0),    (0x0BB1, 1, 0x0),    (0x0BB3, 1, 0x0),
    (0x0BB5, 1, 0x0),    (0x0BB8, 1, 0x0),    (0x0BBA, 5, 0x0),    (0x0BCB, 1, 0x8),    (0x0BCD, 1, 0x8),    (0x0BF0, 2, 0x0),
    (0x0BF4, 12, 0x0),    (0x0D00, 16, 0x0),    (0x0D10, 16, 0x0),    (0x0D20, 1, 0x0),    (0x0D34, 4, 0x0),    (0x0D42, 16, 0x0),
    (0x0D52, 16, 0x0),    (0x0D62, 16, 0x0),    (0x0D72, 4, 0x0),    (0x0D7C, 4, 0x0),    (0x0DB8, 1, 0x4),    (0x0DBC, 1, 0x4),
    (0x0DC4, 2, 0x4),    (0x0DC6, 3, 0x8),    (0x0DD4, 4, 0x8),    (0x0DE2, 1, 0x8),    (0x0DF5, 7, 0x4),    (0x0E1D, 2, 0x8),
    (0x0E1F, 16, 0x4),    (0x0E2F, 9, 0x8),    (0x0E38, 3, 0x4),    (0x0E3B, 3, 0x8),    (0x0E3E, 1, 0x4),    (0x0E3F, 1, 0x8),
    (0x0E40, 16, 0x4),    (0x0E50, 1, 0x8),    (0x0E51, 16, 0x4),    (0x0E61, 3, 0x4),    (0x0E64, 2, 0x8),    (0x0EDB, 1, 0x4),
    (0x0EDC, 2, 0x8),    (0x0EF6, 1, 0x4),    (0x0EFB, 1, 0x4),    (0x0EFD, 1, 0x4),    (0x0EFE, 1, 0x8),    (0x0F04, 4, 0x0),
    (0x0F0C, 6, 0x0),    (0x0F30, 15, 0x0),    (0x0F40, 13, 0x0),    (0x0F60, 6, 0x0),    (0x0F6A, 4, 0x0),    (0x0F70, 4, 0x0),
    (0x0F7A, 4, 0x0),    (0x0F80, 8, 0x0),    (0x0F95, 1, 0x0),    (0x0FA0, 16, 0x0),    (0x0FB8, 1, 0x0),    (0x1021, 1, 0x1),
    (0x1028, 1, 0x5),    (0x102B, 1, 0x1),    (0x102D, 1, 0x1),    (0x105B, 1, 0x5),    (0x107B, 2, 0x5),    (0x10AC, 1, 0x1),
    (0x10B1, 1, 0x1),    (0x1331, 1, 0x1),    (0x1416, 1, 0x5),    (0x1418, 1, 0x1),    (0x141C, 1, 0x1),    (0x1600, 2, 0x1),
    (0x1603, 2, 0x1),    (0x1607, 1, 0x1),    (0x160F, 3, 0xD),    (0x1612, 2, 0x1),    (0x161F, 4, 0x1),    (0x162B, 9, 0x9),
    (0x1634, 2, 0x1),    (0x163C, 1, 0x1),    (0x16BE, 2, 0x1),    (0x16C0, 4, 0xD),    (0x1708, 1, 0x5),    (0x170A, 1, 0x5),
    (0x1710, 1, 0x1),    (0x1719, 1, 0x1),    (0x1729, 1, 0x5),    (0x1B72, 1, 0x5),    (0x1B95, 2, 0x1),    (0x1BC0, 1, 0x1),
    (0x1BE6, 1, 0x5),    (0x1BE8, 1, 0x5),    (0x1BEA, 1, 0x5),    (0x1BEC, 1, 0x5),    (0x1BEE, 1, 0x5),    (0x1D80, 1, 0x5),
    (0x1D83, 1, 0x5),    (0x1D85, 1, 0x5),    (0x1D87, 1, 0x5),    (0x1D89, 1, 0x5),    (0x1D8B, 1, 0x5),    (0x1D8D, 1, 0x5),
    (0x1D8F, 1, 0x5),    (0x1D91, 1, 0x5),    (0x1D93, 1, 0x5),    (0x1D95, 1, 0x5),    (0x1D97, 1, 0x5),    (0x1D99, 1, 0x5),
    (0x1D9B, 16, 0x1),    (0x1DAB, 5, 0x1),    (0x1DD8, 1, 0x5),    (0x1DDA, 1, 0x5),    (0x1DFC, 1, 0x5),    (0x1E00, 11, 0xD),
    (0x1E0B, 16, 0x9),    (0x1E1B, 2, 0x9),    (0x1E1D, 2, 0xD),    (0x1EEC, 2, 0x1),    (0x1EFC, 1, 0xD),    (0x1EFF, 1, 0xD),
    (0x2021, 2, 0x2),    (0x2025, 3, 0x2),    (0x2029, 1, 0x6),    (0x205D, 1, 0x6),    (0x205E, 2, 0xA),    (0x2060, 1, 0x2),
    (0x207C, 2, 0x6),    (0x207E, 1, 0xA),    (0x20A8, 1, 0x2),    (0x20AF, 1, 0xA),    (0x20B0, 1, 0x2),    (0x20B2, 3, 0x2),
    (0x20B8, 2, 0x2),    (0x22C6, 2, 0xA),    (0x22C9, 1, 0xA),    (0x22CA, 2, 0x2),    (0x22CD, 1, 0xA),    (0x22D8, 3, 0x2),
    (0x22DC, 1, 0xA),    (0x22DD, 1, 0x2),    (0x22F7, 1, 0xA),    (0x2302, 1, 0xA),    (0x2311, 1, 0x2),    (0x2320, 1, 0x2),
    (0x2325, 1, 0x2),    (0x2327, 1, 0x2),    (0x2331, 1, 0x2),    (0x2416, 1, 0x6),    (0x2419, 3, 0x2),    (0x241D, 3, 0x2),
    (0x2432, 6, 0x2),    (0x243E, 1, 0xA),    (0x2457, 1, 0x2),    (0x24DB, 2, 0x2),    (0x2709, 1, 0x6),    (0x270B, 1, 0x6),
    (0x2722, 2, 0xA),    (0x272A, 1, 0x6),    (0x27B4, 2, 0xA),    (0x27CD, 1, 0x2),    (0x27DC, 6, 0xA),    (0x2B73, 1, 0x6),
    (0x2BE7, 1, 0x6),    (0x2BE9, 1, 0x6),    (0x2BEB, 1, 0x6),    (0x2BED, 1, 0x6),    (0x2BEF, 1, 0x6),    (0x2D80, 1, 0x6),
    (0x2D84, 1, 0x6),    (0x2D86, 1, 0x6),    (0x2D88, 1, 0x6),    (0x2D8A, 1, 0x6),    (0x2D8C, 1, 0x6),    (0x2D8E, 1, 0x6),
    (0x2D90, 1, 0x6),    (0x2D92, 1, 0x6),    (0x2D94, 1, 0x6),    (0x2D96, 1, 0x6),    (0x2D98, 2, 0x6),    (0x2DD9, 1, 0x6),
    (0x2DDB, 1, 0x6),    (0x2DFD, 1, 0x6),
];

/// The category whose encoding (B.1, Figure 26) is `code`.
fn category_of(code: u8) -> Category {
    match code {
        0x0 => Category::A,
        0x4 => Category::B,
        0x8 => Category::C,
        0x1 => Category::D,
        0x2 => Category::E,
        0x5 => Category::F,
        0x6 => Category::G,
        0x9 => Category::H,
        0xA => Category::I,
        0xD => Category::J,
        0xC => Category::K,
        _ => Category::Default,
    }
}

/// B.1, "the algorithm to determine the category of an operator (Content, Form)".
pub fn category(content: &str, form: Form) -> Category {
    let mut chars = content.chars();
    let (first, second, rest) = (chars.next(), chars.next(), chars.next());
    // the length is that of UTF-16: one character outside the BMP is two
    let utf16 = content.encode_utf16().count();
    if !(1..=2).contains(&utf16) || rest.is_some() {
        return Category::Default;
    }
    let Some(first) = first else {
        return Category::Default;
    };
    let c = match second {
        None if ('\u{0320}'..='\u{03FF}').contains(&first) => return Category::Default,
        None if utf16 == 2 => {
            // U+1EEF0 and U+1EEF1, the two Arabic operators, are postfix stretchy (category I); any other is Default
            return if matches!(first, '\u{1EEF0}' | '\u{1EEF1}') && form == Form::Postfix {
                Category::I
            } else {
                Category::Default
            };
        }
        None => first,
        Some('\u{0338}' | '\u{20D2}') => first,
        Some(_) => match TWO_ASCII.iter().position(|op| *op == content) {
            Some(n) => char::from_u32(0x320 + n as u32).unwrap_or(first),
            None => return Category::Default,
        },
    };
    if form == Form::Infix && matches!(c, '|' | '\u{223C}') {
        return Category::ForceDefault;
    }
    if form == Form::Prefix && L_PREFIX.contains(&c) {
        return Category::L;
    }
    if form == Form::Infix && M_INFIX.contains(&c) {
        return Category::M;
    }
    let u = c as u32;
    let key = match u {
        0..=0x3FF => u,
        0x2000..=0x2BFF => u - 0x1C00,
        _ => return Category::Default,
    } + match form {
        Form::Infix => 0,
        Form::Prefix => 0x1000,
        Form::Postfix => 0x2000,
    };
    // the last range that starts at or before the key
    let at = ENTRIES.partition_point(|(start, _, _)| u32::from(*start) <= key);
    match at.checked_sub(1).and_then(|i| ENTRIES.get(i)) {
        Some(&(start, count, code)) if key < u32::from(start) + u32::from(count) => category_of(code),
        _ => Category::Default,
    }
}

/// B.1, "the algorithm to set the properties of an operator from its category" (Figure 26).
pub fn properties(category: Category) -> Properties {
    const THICK: f32 = 5.0 / 18.0;
    const MEDIUM: f32 = 4.0 / 18.0;
    const THIN: f32 = 3.0 / 18.0;
    let p = |lspace, rspace| Properties {
        lspace,
        rspace,
        stretchy: false,
        symmetric: false,
        largeop: false,
        movablelimits: false,
    };
    match category {
        Category::Default | Category::ForceDefault => p(THICK, THICK),
        Category::A => Properties {
            stretchy: true,
            ..p(THICK, THICK)
        },
        Category::B => p(MEDIUM, MEDIUM),
        Category::C => p(THIN, THIN),
        Category::D | Category::E | Category::K => p(0.0, 0.0),
        Category::F | Category::G => Properties {
            stretchy: true,
            symmetric: true,
            ..p(0.0, 0.0)
        },
        Category::H => Properties {
            symmetric: true,
            largeop: true,
            ..p(THIN, THIN)
        },
        Category::I => Properties {
            stretchy: true,
            ..p(0.0, 0.0)
        },
        Category::J => Properties {
            symmetric: true,
            largeop: true,
            movablelimits: true,
            ..p(THIN, THIN)
        },
        Category::L => p(THIN, 0.0),
        Category::M => p(0.0, THIN),
    }
}

/// The properties of an operator whose text is `content` in `form` (3.2.4.2, "Dictionary-based attributes"): its category in
/// that form; when that is Default and the form was not given by the markup (`explicit`), the category of the first of infix,
/// postfix and prefix that is not Default.
pub fn lookup(content: &str, form: Form, explicit: bool) -> Properties {
    let mut found = category(content, form);
    if found == Category::Default && !explicit {
        for other in [Form::Infix, Form::Postfix, Form::Prefix] {
            found = category(content, other);
            if found != Category::Default {
                break;
            }
        }
    }
    properties(found)
}

/// The character a stretchy operator is stretched as when the font has no construction for its own: the angle brackets U+2329
/// and U+232A (canonically equivalent to the CJK brackets U+3008 and U+3009, which some books write too) as the mathematical
/// ones, U+27E8 and U+27E9, which math fonts stretch (STIX Two Math has no variant of U+2329 and none of U+3008; Springer's
/// books write U+2329 in `mfenced`, 69 times in one of the test books). So a stretchy U+2329 is drawn as U+27E8 even at its
/// own size (one shape for the book's brackets); not stretchy, it is its own glyph. Our choice; MathML Core says nothing of it.
pub fn stretch_equivalent(c: char) -> Option<char> {
    match c {
        '\u{2329}' | '\u{3008}' => Some('\u{27E8}'),
        '\u{232A}' | '\u{3009}' => Some('\u{27E9}'),
        _ => None,
    }
}

/// The characters whose intrinsic stretch axis is inline (MathML Core, B.1, Figure 28, as the specification prints it, sorted);
/// every other character's is block.
#[rustfmt::skip]
const INLINE_AXIS: [u32; 246] = [
    0x003D, 0x005E, 0x005F, 0x007E, 0x00AF, 0x02C6, 0x02C7, 0x02C9, 0x02CD, 0x02DC, 0x02F7, 0x0302,
    0x0332, 0x203E, 0x20D0, 0x20D1, 0x20D6, 0x20D7, 0x20E1, 0x2190, 0x2192, 0x2194, 0x2198, 0x2199,
    0x219A, 0x219B, 0x219C, 0x219D, 0x219E, 0x21A0, 0x21A2, 0x21A3, 0x21A4, 0x21A6, 0x21A9, 0x21AA,
    0x21AB, 0x21AC, 0x21AD, 0x21AE, 0x21B4, 0x21B9, 0x21BC, 0x21BD, 0x21C0, 0x21C1, 0x21C4, 0x21C6,
    0x21C7, 0x21C9, 0x21CB, 0x21CC, 0x21CD, 0x21CE, 0x21CF, 0x21D0, 0x21D2, 0x21D4, 0x21DA, 0x21DB,
    0x21DC, 0x21DD, 0x21E0, 0x21E2, 0x21E4, 0x21E5, 0x21E6, 0x21E8, 0x21F0, 0x21F4, 0x21F6, 0x21F7,
    0x21F8, 0x21F9, 0x21FA, 0x21FB, 0x21FC, 0x21FD, 0x21FE, 0x21FF, 0x2322, 0x2323, 0x23B4, 0x23B5,
    0x23DC, 0x23DD, 0x23DE, 0x23DF, 0x23E0, 0x23E1, 0x2500, 0x2794, 0x2799, 0x279B, 0x279C, 0x279D,
    0x279E, 0x279F, 0x27A0, 0x27A1, 0x27A5, 0x27A6, 0x27A8, 0x27A9, 0x27AA, 0x27AB, 0x27AC, 0x27AD,
    0x27AE, 0x27AF, 0x27B1, 0x27B3, 0x27B5, 0x27B8, 0x27BA, 0x27BB, 0x27BC, 0x27BD, 0x27BE, 0x27F4,
    0x27F5, 0x27F6, 0x27F7, 0x27F8, 0x27F9, 0x27FA, 0x27FB, 0x27FC, 0x27FD, 0x27FE, 0x27FF, 0x2900,
    0x2901, 0x2902, 0x2903, 0x2904, 0x2905, 0x2906, 0x2907, 0x290C, 0x290D, 0x290E, 0x290F, 0x2910,
    0x2911, 0x2914, 0x2915, 0x2916, 0x2917, 0x2918, 0x2919, 0x291A, 0x291B, 0x291C, 0x291D, 0x291E,
    0x291F, 0x2920, 0x2942, 0x2943, 0x2944, 0x2945, 0x2946, 0x2947, 0x2948, 0x294A, 0x294B, 0x294E,
    0x2950, 0x2952, 0x2953, 0x2956, 0x2957, 0x295A, 0x295B, 0x295E, 0x295F, 0x2962, 0x2964, 0x2966,
    0x2967, 0x2968, 0x2969, 0x296A, 0x296B, 0x296C, 0x296D, 0x2970, 0x2971, 0x2972, 0x2973, 0x2974,
    0x2975, 0x297C, 0x297D, 0x2B04, 0x2B05, 0x2B0C, 0x2B30, 0x2B31, 0x2B32, 0x2B33, 0x2B34, 0x2B35,
    0x2B36, 0x2B37, 0x2B38, 0x2B39, 0x2B3A, 0x2B3B, 0x2B3C, 0x2B3D, 0x2B3E, 0x2B40, 0x2B41, 0x2B42,
    0x2B43, 0x2B44, 0x2B45, 0x2B46, 0x2B47, 0x2B48, 0x2B49, 0x2B4A, 0x2B4B, 0x2B4C, 0x2B60, 0x2B62,
    0x2B64, 0x2B6A, 0x2B6C, 0x2B70, 0x2B72, 0x2B7A, 0x2B7C, 0x2B80, 0x2B82, 0x2B84, 0x2B86, 0x2B95,
    0xFE35, 0xFE36, 0xFE37, 0xFE38, 0x1EEF0, 0x1EEF1,
];

/// Whether `content` is one character whose intrinsic stretch axis is inline (MathML Core 3.2.4.1: the stretch axis of an
/// embellished operator is inline only then, block otherwise).
pub fn inline_axis(content: &str) -> bool {
    let mut chars = content.chars();
    match (chars.next(), chars.next()) {
        (Some(c), None) => INLINE_AXIS.binary_search(&u32::from(c)).is_ok(),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tables_hold_what_the_specification_counts() {
        // B.1, Figure 27: "716 entries (236 ranges of length at most 16)", sorted by key
        assert_eq!(ENTRIES.iter().map(|e| usize::from(e.1)).sum::<usize>(), 716);
        assert!(ENTRIES.iter().all(|e| (1..=16).contains(&e.1)));
        assert!(ENTRIES.windows(2).all(|w| w[0].0 + u16::from(w[0].1) <= w[1].0));
    }

    #[test]
    fn stretch_axes() {
        // Figure 28: 246 code points, sorted
        assert!(INLINE_AXIS.windows(2).all(|w| w[0] < w[1]));
        for c in ["=", "^", "\u{2190}", "\u{2192}", "\u{23DE}", "\u{FE37}", "\u{1EEF1}"] {
            assert!(inline_axis(c), "{c}");
        }
        for c in [
            "(", "|", "\u{2016}", "\u{2191}", "\u{21A8}", "\u{221A}", "\u{222B}", "{", "\u{27E8}", "->",
        ] {
            assert!(!inline_axis(c), "{c}");
        }
    }

    #[test]
    fn categories_of_common_operators() {
        use Category as C;
        assert_eq!(category("+", Form::Infix), C::B);
        assert_eq!(category("-", Form::Infix), C::B);
        assert_eq!(category("\u{2212}", Form::Infix), C::B);
        assert_eq!(category("+", Form::Prefix), C::D);
        assert_eq!(category("=", Form::Infix), C::Default);
        assert_eq!(category("×", Form::Infix), C::C);
        assert_eq!(category("(", Form::Prefix), C::F);
        assert_eq!(category(")", Form::Postfix), C::G);
        assert_eq!(category("∑", Form::Prefix), C::J);
        assert_eq!(category("∫", Form::Prefix), C::H);
        assert_eq!(category("→", Form::Infix), C::A);
        assert_eq!(category(",", Form::Infix), C::M);
        assert_eq!(category("√", Form::Prefix), C::L);
        assert_eq!(category("|", Form::Infix), C::ForceDefault);
        assert_eq!(category("!", Form::Postfix), C::E);
        assert_eq!(category("\u{2061}", Form::Infix), C::K);
        assert_eq!(category("^", Form::Postfix), C::I);
        // two characters: an ASCII pair, a negation, anything else
        assert_eq!(category("&&", Form::Infix), C::B);
        assert_eq!(category("+\u{0338}", Form::Infix), C::B);
        assert_eq!(category("ab", Form::Infix), C::Default);
        assert_eq!(category("abc", Form::Infix), C::Default);
        assert_eq!(category("", Form::Infix), C::Default);
        // U+0320 to U+03FF alone, and a character outside the BMP
        assert_eq!(category("\u{0322}", Form::Infix), C::Default);
        assert_eq!(category("\u{1EEF0}", Form::Postfix), C::I);
        assert_eq!(category("\u{1D400}", Form::Infix), C::Default);
    }

    #[test]
    fn the_form_falls_back_unless_given() {
        // a sum in infix position: Default, so the prefix form's J is taken
        assert!(lookup("∑", Form::Infix, false).largeop);
        assert!(!lookup("∑", Form::Infix, true).largeop);
        // | infix is ForceDefault: no fallback
        assert_eq!(lookup("|", Form::Infix, false).lspace, 5.0 / 18.0);
        assert_eq!(lookup("(", Form::Infix, false).lspace, 0.0);
        assert_eq!(lookup("+", Form::Infix, false).lspace, 4.0 / 18.0);
    }
}
