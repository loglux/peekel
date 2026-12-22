//! The computed style of an element: its declarations made into values in points (`Declared` to `Computed`), lengths, sizes of
//! fonts, colours, families, faces.

#[allow(unused_imports)]
use super::*;

/// How an element is laid out, as `display` says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Display {
    None,
    Inline,
    Block,
    ListItem,
    Table,
}

/// The computed style of an element: what it inherits (the indent of the first line, the alignment, the size of the text, a
/// monospace font) and what is its own (`display`, its margins and padding, its background).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Computed {
    /// As a sheet (ours or the book's) sets it; `None`: the element's own kind decides.
    pub(crate) display: Option<Display>,
    /// Top, right, bottom, left, in points.
    pub(crate) margin: [f32; 4],
    pub(crate) padding: [f32; 4],
    /// The share of the width of the containing block the right and left margin and padding are given in (`10%` is 0.1), added to
    /// their points when the page is laid out (CSS 2.1 §8.3, §8.4); top and bottom are not read (0).
    pub(crate) margin_share: [f32; 4],
    pub(crate) padding_share: [f32; 4],
    /// The indent of the first line in points, and the share of the width of its block it is given in (`text-indent: 5%`, CSS 2.1
    /// §16.1), inherited as given.
    pub(crate) indent: Option<f32>,
    pub(crate) indent_share: f32,
    pub(crate) align: Option<Align>,
    /// Its text is written right to left (`direction: rtl`, or the `dir="rtl"` of the element or an ancestor): inherited.
    pub(crate) rtl: bool,
    /// The alignment of a block's last line (`text-align-last`, `-epub-text-align-last`), inherited; `None` for `auto` (the
    /// block's own alignment, `justify` taken as its start).
    pub(crate) align_last: Option<Align>,
    /// Where its words may be hyphenated (`hyphens` and its prefixed forms, `adobe-hyphenate`), inherited.
    pub(crate) hyphens: Hyphens,
    /// The size of the text, in points.
    pub(crate) size: f32,
    /// The space added after each letter and after each space, in points (CSS Text 3 §8.2, §8.3: `letter-spacing`, `word-spacing`;
    /// `normal` is 0): inherited as these lengths, not as the `em` they may be written in (a computed length is absolute), each kept
    /// within `MOST_SPACING` of the size of the text.
    pub(crate) letter_spacing: f32,
    pub(crate) word_spacing: f32,
    /// A table's borders collapsed into one line where its cells meet (CSS 2.1 §17.6.2, `border-collapse: collapse`), else each
    /// cell's own, `border_spacing` apart (§17.6.1: horizontally and vertically, in points; HTML's sheet gives a table 2px): inherited.
    pub(crate) border_collapse: bool,
    pub(crate) border_spacing: (f32, f32),
    /// Set in a monospace font: inherited, and by the element's own declarations (a listing a class marks so).
    pub(crate) mono: bool,
    pub(crate) mono_own: bool,
    /// Set in a sans-serif font (the generic family its `font-family` ends in, or its first name is one).
    pub(crate) sans: bool,
    /// Its `font-family` list as written, in lower case (inherited): the names a book's own fonts are looked for by
    /// (`book_fonts`).
    pub(crate) families: Option<String>,
    pub(crate) bold: bool,
    pub(crate) italic: bool,
    pub(crate) small_caps: bool,
    pub(crate) background: Option<[u8; 3]>,
    /// The colour of the text (inherited), when the book gives one we can read and that shows on a white page.
    pub(crate) colour: Option<[u8; 3]>,
    pub(crate) underline: bool,
    pub(crate) strike: bool,
    pub(crate) transform: Transform,
    /// Raised (`vertical-align: super`) or lowered (`sub`): the element's own, not inherited.
    pub(crate) shift: Shift,
    /// The mark of a list's items (inherited).
    pub(crate) marker: Marker,
    /// A page break before or after the element (`page-break-before: always`, `break-after: page`).
    pub(crate) break_before: bool,
    pub(crate) break_after: bool,
    /// Not broken across pages when it fits on one (`break-inside: avoid`, `avoid-page`; `page-break-inside: avoid`): the
    /// element's own, not inherited.
    pub(crate) unbroken: bool,
    /// Its children laid out as a flex container's items (`display: flex`): not inherited.
    pub(crate) flex: Option<crate::book::Flex>,
    /// An item of a flex container (its parent's `display: flex`), and its `flex-basis`: not inherited.
    pub(crate) flex_item: bool,
    pub(crate) flex_basis: Option<(f32, f32)>,
    /// The least height of its box's children, its padding above and below counted in (`min-height` by `box-sizing`), in points and as
    /// a share of the page's height (`book::BoxStyle::min_height`): not inherited.
    pub(crate) box_min_height: Option<(f32, f32)>,
    /// The edge it floats to (`float: left`, `right`; `inline-start`, `inline-end` as left and right): not inherited.
    pub(crate) float_side: Option<crate::book::FloatSide>,
    /// The floats it goes below (`clear: left`, `right`, `both`; the start and end as left and right): not inherited.
    pub(crate) clear: [bool; 2],
    /// Its margins at the left and right in points as the book gives them, a negative one too (`margin` takes none): for what
    /// floats in a line (`book::Span::float_margins`: Wikisource's initial letter put into the page's margin, `margin-left: -4em`).
    pub(crate) side_margins: [f32; 2],
    /// The style of its first letter (`::first-letter`), when its book gives one: not inherited.
    pub(crate) first_letter: Option<Box<Computed>>,
    /// An initial letter (`initial-letter`, CSS Inline 3 §7.3): how many lines tall, and how many it sinks into; not inherited.
    pub(crate) initial_letter: Option<(f32, u32)>,
    /// Not drawn, its place kept (`visibility: hidden`, `collapse`), inherited: a child may be `visible` again.
    pub(crate) hidden: bool,
    /// The text its `::before` and `::after` give (`content` of strings), when its rules give some (`Cascade::generated`); not
    /// inherited.
    pub(crate) before: Option<Generated>,
    pub(crate) after: Option<Generated>,
    /// The width of its content (`width`, or `max-width` when it gives one), in points and as a share of the containing block's
    /// width, when the book gives one to a box that is a block and does not float (CSS 2.1 §10.2, §10.3.3); not inherited.
    pub(crate) width: Option<(f32, f32)>,
    /// The size it gives a picture (`width`, `height`, their `min-` and `max-`, CSS 2.1 §10), read of any element (a picture is
    /// an inline box, which `width` above leaves out); not inherited.
    pub(crate) fit: Fit,
    /// Where a picture in a line stands against the line's baseline (`vertical-align` of an inline replaced element, CSS 2.1
    /// §10.8.1); not inherited.
    pub(crate) picture_align: PictureAlign,
    /// Which of its margins are `auto` (top, right, bottom, left): the right and left ones share the room a `width` leaves.
    pub(crate) margin_auto: [bool; 4],
    /// The line of each side's border (top, right, bottom, left), when its style draws one and it is wider than none; not inherited.
    pub(crate) border: [Option<Edge>; 4],
    /// The height of its lines as the book gives it (`line-height`), inherited: `None` for `normal` and for none given (the core's
    /// `book::LEADING`).
    pub(crate) line_height: Option<LineHeight>,
    /// Its lines not broken at its spaces (`white-space: nowrap`, or `pre` on a span: Standard Ebooks' `abbr`, "Mr. Smith"), inherited.
    pub(crate) nowrap: bool,
}

/// A `line-height`: a number, which a child takes as it is (and multiplies by its own size), or a length in points, which a child
/// takes as it is (`1.5em`, `120%` of the element's own size, CSS 2.1 §10.8.1).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum LineHeight {
    Factor(f32),
    Points(f32),
}

impl LineHeight {
    /// As a multiple of the size `size` of the text it is the height of.
    pub(crate) fn factor(self, size: f32) -> f32 {
        match self {
            LineHeight::Factor(f) => f,
            LineHeight::Points(p) => p / size.max(1.0),
        }
    }
}

/// The text a `::before` or `::after` gives (`Cascade::generated`), and the bold and italic its rules set (`None`: as the element's
/// text is).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Generated {
    pub(crate) text: String,
    pub(crate) bold: Option<bool>,
    pub(crate) italic: Option<bool>,
    /// Out of the flow of the text: set beside it (`float: left` or `right`: a list's mark the book draws itself, Pro Git's) or put
    /// where the book places it (`position: absolute` or `fixed`: a quotation mark in a quotation's corner, IDPF's). Put at the start
    /// of the first line of the block that follows, not on a line of its own.
    pub(crate) floats: bool,
}

/// `text-transform`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Transform {
    None,
    Upper,
    Lower,
    Capitalize,
}

impl Transform {
    /// `text` as this transform makes it; `word_start` whether the text before it ended a word (for `Capitalize`).
    pub(crate) fn apply(self, text: &str, word_start: bool) -> String {
        match self {
            Transform::None => text.to_string(),
            Transform::Upper => text.to_uppercase(),
            Transform::Lower => text.to_lowercase(),
            Transform::Capitalize => {
                let mut out = String::with_capacity(text.len());
                let mut start = word_start;
                for c in text.chars() {
                    if start && c.is_alphabetic() {
                        out.extend(c.to_uppercase());
                    } else {
                        out.push(c);
                    }
                    start = c.is_whitespace() || (start && !c.is_alphanumeric());
                }
                out
            }
        }
    }
}

/// `vertical-align` as the core draws it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Shift {
    Base,
    Super,
    Sub,
}

/// `list-style-type`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Marker {
    Disc,
    Circle,
    Square,
    Decimal,
    LowerAlpha,
    UpperAlpha,
    LowerRoman,
    UpperRoman,
    LowerGreek,
    None,
}

impl Marker {
    /// The mark of the item numbered `n` (from 1), with the space after it.
    pub(crate) fn of(self, n: i64) -> String {
        // 1 is a, 26 z, 27 aa
        let letters = |n: i64, alphabet: &str| -> String {
            let alphabet: Vec<char> = alphabet.chars().collect();
            let count = alphabet.len() as i64;
            let mut n = n.max(1);
            let mut out = Vec::new();
            while n > 0 {
                n -= 1;
                out.push(alphabet[(n % count) as usize]);
                n /= count;
            }
            out.iter().rev().collect()
        };
        const LATIN: &str = "abcdefghijklmnopqrstuvwxyz";
        // the Greek letters CSS counts with: no final sigma
        const GREEK: &str = "αβγδεζηθικλμνξοπρστυφχψω";
        match self {
            Marker::Disc => "\u{2022} ".to_string(),
            Marker::Circle => "\u{25E6} ".to_string(),
            Marker::Square => "\u{25AA} ".to_string(),
            Marker::Decimal => format!("{n}. "),
            Marker::LowerAlpha => format!("{}. ", letters(n, LATIN)),
            Marker::UpperAlpha => format!("{}. ", letters(n, LATIN).to_uppercase()),
            Marker::LowerRoman => format!("{}. ", roman(n).to_lowercase()),
            Marker::UpperRoman => format!("{}. ", roman(n)),
            Marker::LowerGreek => format!("{}. ", letters(n, GREEK)),
            Marker::None => String::new(),
        }
    }
}

/// A number in Roman numerals (1 to 3999; others as Arabic ones).
pub(super) fn roman(n: i64) -> String {
    if !(1..4000).contains(&n) {
        return n.to_string();
    }
    let mut n = n;
    let mut out = String::new();
    for (value, letters) in [
        (1000, "M"),
        (900, "CM"),
        (500, "D"),
        (400, "CD"),
        (100, "C"),
        (90, "XC"),
        (50, "L"),
        (40, "XL"),
        (10, "X"),
        (9, "IX"),
        (5, "V"),
        (4, "IV"),
        (1, "I"),
    ] {
        while n >= value {
            out.push_str(letters);
            n -= value;
        }
    }
    out
}

impl Computed {
    /// The style above the root of a part.
    pub(crate) fn root() -> Self {
        Self {
            display: None,
            margin: [0.0; 4],
            padding: [0.0; 4],
            margin_share: [0.0; 4],
            padding_share: [0.0; 4],
            indent: None,
            indent_share: 0.0,
            align: None,
            rtl: false,
            hyphens: Hyphens::Auto,
            letter_spacing: 0.0,
            word_spacing: 0.0,
            border_collapse: false,
            border_spacing: (0.0, 0.0),
            align_last: None,
            size: SIZE,
            mono: false,
            mono_own: false,
            sans: false,
            families: None,
            bold: false,
            italic: false,
            small_caps: false,
            background: None,
            colour: None,
            underline: false,
            strike: false,
            transform: Transform::None,
            shift: Shift::Base,
            marker: Marker::Disc,
            break_before: false,
            unbroken: false,
            float_side: None,
            flex: None,
            flex_item: false,
            flex_basis: None,
            box_min_height: None,
            clear: [false; 2],
            side_margins: [0.0; 2],
            first_letter: None,
            initial_letter: None,
            hidden: false,
            break_after: false,
            before: None,
            after: None,
            width: None,
            fit: Fit {
                css: true,
                ..Fit::default()
            },
            picture_align: PictureAlign::Unset,
            margin_auto: [false; 4],
            border: [None; 4],
            line_height: None,
            nowrap: false,
        }
    }
}

/// The values declared for an element, the winner of each property (a shorthand sets its parts), as written.
#[derive(Default)]
pub(super) struct Declared<'v> {
    pub(super) display: Option<&'v str>,
    pub(super) margin: [Option<&'v str>; 4],
    pub(super) padding: [Option<&'v str>; 4],
    pub(super) indent: Option<&'v str>,
    pub(super) align: Option<&'v str>,
    pub(super) direction: Option<&'v str>,
    pub(super) hyphens: Option<&'v str>,
    pub(super) letter_spacing: Option<&'v str>,
    pub(super) border_collapse: Option<&'v str>,
    pub(super) border_spacing: Option<&'v str>,
    pub(super) word_spacing: Option<&'v str>,
    pub(super) align_last: Option<&'v str>,
    pub(super) size: Option<&'v str>,
    pub(super) family: Option<(&'v str, Origin)>,
    pub(super) weight: Option<&'v str>,
    pub(super) style: Option<&'v str>,
    pub(super) variant: Option<&'v str>,
    pub(super) background: Option<&'v str>,
    pub(super) colour: Option<&'v str>,
    pub(super) decoration: Option<&'v str>,
    pub(super) transform: Option<&'v str>,
    pub(super) shift: Option<&'v str>,
    pub(super) marker: Option<&'v str>,
    pub(super) break_before: Option<&'v str>,
    pub(super) break_after: Option<&'v str>,
    pub(super) break_inside: Option<&'v str>,
    pub(super) visibility: Option<&'v str>,
    pub(super) clear: Option<&'v str>,
    pub(super) initial_letter: Option<&'v str>,
    pub(super) width: Option<&'v str>,
    pub(super) max_width: Option<&'v str>,
    pub(super) min_width: Option<&'v str>,
    pub(super) height: Option<&'v str>,
    pub(super) min_height: Option<&'v str>,
    pub(super) max_height: Option<&'v str>,
    pub(super) float: Option<&'v str>,
    pub(super) flex_direction: Option<&'v str>,
    pub(super) flex_basis: Option<&'v str>,
    pub(super) justify_content: Option<&'v str>,
    pub(super) align_items: Option<&'v str>,
    pub(super) box_sizing: Option<&'v str>,
    pub(super) position: Option<&'v str>,
    /// `top`, `right`, `bottom`, `left`
    pub(super) insets: [Option<&'v str>; 4],
    /// Each side's border (top, right, bottom, left): its width, style and colour as declared, `Some("")` for one a shorthand set
    /// back to its initial value.
    pub(super) border: [[Option<&'v str>; 3]; 4],
    pub(super) line_height: Option<&'v str>,
    pub(super) white_space: Option<&'v str>,
}

/// The width, style and colour a `border` shorthand gives a side (`1px solid #ccc`, `thin dotted`, `none`): each word known by what
/// it is, a part not given set back to its initial value (`Some("")`).
pub(super) fn border_parts(value: &str) -> [Option<&str>; 3] {
    let mut parts = [Some(""); 3];
    let mut rest = value.trim();
    while !rest.is_empty() {
        // a word, or a function with its spaces (`rgb(1, 2, 3)`)
        let end = match (rest.find('('), rest.find(char::is_whitespace)) {
            (Some(open), space) if space.is_none_or(|s| open < s) => {
                rest[open..].find(')').map_or(rest.len(), |c| open + c + 1)
            }
            (_, Some(space)) => space,
            (_, None) => rest.len(),
        };
        let word = &rest[..end];
        let lower = word.to_ascii_lowercase();
        let part = if BORDER_STYLES.contains(&lower.as_str()) {
            1
        } else if matches!(lower.as_str(), "thin" | "medium" | "thick")
            || lower.starts_with(|c: char| c.is_ascii_digit() || c == '.')
        {
            0
        } else {
            2
        };
        parts[part] = Some(word);
        rest = rest[end..].trim_start();
    }
    parts
}

/// A length that may be a share of the page's height (`min-height: calc(98vh - 3em)`, Standard Ebooks' epigraphs): in points and as
/// that share (`vh`, CSS Values 4 §6.1.2: a page is what a book's reader shows, its viewport); a sum or difference of such in
/// `calc()`; none below 0. A share of the containing block's height (`%`) is none: that height is the content's (CSS 2.1 §10.7).
fn page_length(value: &str, size: f32, root: f32) -> Option<(f32, f32)> {
    let value = value.trim().to_ascii_lowercase();
    let term = |t: &str| -> Option<(f32, f32)> {
        match t.strip_suffix("vh") {
            Some(number) => number
                .parse::<f32>()
                .ok()
                .filter(|n| n.is_finite())
                .map(|n| (0.0, n / 100.0)),
            None => points_of(t, size, root).map(|p| (p, 0.0)),
        }
    };
    let (points, share) = match value.strip_prefix("calc(").and_then(|v| v.strip_suffix(')')) {
        // terms parted by ` + ` and ` - ` (the spaces are calc()'s own, §10.1)
        Some(inner) => {
            let mut sum = (0.0, 0.0);
            let mut sign = 1.0;
            for (i, part) in inner.split_whitespace().enumerate() {
                if i % 2 == 1 {
                    sign = match part {
                        "+" => 1.0,
                        "-" => -1.0,
                        _ => return None,
                    };
                } else {
                    let (p, s) = term(part)?;
                    sum = (sum.0 + sign * p, sum.1 + sign * s);
                }
            }
            sum
        }
        None => term(&value)?,
    };
    // a negative height is none (the layout takes it as 0 where a share of the page does not make up for it)
    (points.abs() <= 2000.0 && (0.0..=1.0).contains(&share) && (points >= 0.0 || share > 0.0))
        .then_some((points, share))
}

/// An offset this far out (in points, more than 13 inches) sets a box off every page (`position: absolute` or `fixed`).
const OFF_PAGE: f32 = 1000.0;

/// The styles of a border's line (CSS Backgrounds 3 §3.2); `none` and `hidden` draw none, the others are drawn as a solid line.
pub(super) const BORDER_STYLES: [&str; 10] = [
    "none", "hidden", "dotted", "dashed", "solid", "double", "groove", "ridge", "inset", "outset",
];

/// A CSS pixel in points (CSS Values 3 §6.2: 96 a inch, as 72 points are).
pub(super) const PX_POINTS: f32 = 0.75;

/// The thickest line of a border drawn, in points: a thicker one made to hurt or to frame a page is drawn as thick as this.
pub(super) const THICKEST_BORDER: f32 = 6.0;

/// The four sides of a shorthand (`1em`, `1em 2em`, `1em 2em 3em`, `1em 2em 3em 4em`): top, right, bottom, left.
pub(super) fn sides(value: &str) -> Option<[&str; 4]> {
    let values: Vec<&str> = value.split_whitespace().collect();
    Some(match values.as_slice() {
        [all] => [*all; 4],
        [vertical, sides] => [*vertical, *sides, *vertical, *sides],
        [top, sides, bottom] => [*top, *sides, *bottom, *sides],
        [top, right, bottom, left] => [*top, *right, *bottom, *left],
        _ => return None,
    })
}

impl<'v> Declared<'v> {
    pub(super) fn set(&mut self, name: &str, value: &'v str, origin: Origin) {
        let side = |name: &str| match name {
            "top" => Some(0),
            "right" => Some(1),
            "bottom" => Some(2),
            "left" => Some(3),
            _ => None,
        };
        match name {
            "display" => self.display = Some(value),
            "margin" => {
                if let Some(all) = sides(value) {
                    self.margin = all.map(Some);
                }
            }
            "padding" => {
                if let Some(all) = sides(value) {
                    self.padding = all.map(Some);
                }
            }
            "text-indent" => self.indent = Some(value),
            "text-align" => self.align = Some(value),
            "letter-spacing" => self.letter_spacing = Some(value),
            "border-collapse" => self.border_collapse = Some(value),
            "border-spacing" => self.border_spacing = Some(value),
            "word-spacing" => self.word_spacing = Some(value),
            "text-align-last" | "-epub-text-align-last" => self.align_last = Some(value),
            "direction" => self.direction = Some(value),
            "hyphens" | "-epub-hyphens" | "-webkit-hyphens" | "-moz-hyphens" | "-ms-hyphens" => {
                self.hyphens = Some(value)
            }
            // Adobe's: `none` as `hyphens: none`, `explicit` as `manual`
            "adobe-hyphenate" => {
                self.hyphens = Some(match value.trim().to_ascii_lowercase().as_str() {
                    "none" => "none",
                    "explicit" => "manual",
                    _ => "auto",
                })
            }
            "font-size" => self.size = Some(value),
            "font-family" => self.family = Some((value, origin)),
            "font-weight" => self.weight = Some(value),
            "font-style" => self.style = Some(value),
            "font-variant" | "font-variant-caps" => self.variant = Some(value),
            "font" => {
                // `italic small-caps bold 12px/1.5 "PT Mono", monospace`: the size is the first word that is one, the style, variant
                // and weight come before it (each back to normal when not given, as the shorthand sets them), the families after it
                let words: Vec<&str> = value.split_whitespace().collect();
                if let Some(at) = words
                    .iter()
                    .position(|w| font_size(w.split('/').next().unwrap_or(""), SIZE, SIZE).is_some())
                {
                    let word = words[at];
                    let size = word.split('/').next().unwrap_or("");
                    if let Some(start) = value.find(word) {
                        self.size = Some(&value[start..start + size.len()]);
                        // the line's height after the size (`12px/1.5`), else back to normal as the shorthand sets it
                        self.line_height = Some(word.split_once('/').map_or("normal", |(_, h)| {
                            let at = start + size.len() + 1;
                            &value[at..at + h.len()]
                        }));
                        let families = value[start + word.len()..].trim();
                        if !families.is_empty() {
                            self.family = Some((families, origin));
                        }
                        self.weight = Some("normal");
                        self.style = Some("normal");
                        self.variant = Some("normal");
                        for before in &words[..at] {
                            match before.to_ascii_lowercase().as_str() {
                                "italic" | "oblique" => self.style = Some(before),
                                "small-caps" => self.variant = Some(before),
                                "normal" => {}
                                _ => self.weight = Some(before),
                            }
                        }
                    }
                }
            }
            "background-color" | "background" => self.background = Some(value),
            "color" => self.colour = Some(value),
            "text-decoration" | "text-decoration-line" => self.decoration = Some(value),
            "text-transform" => self.transform = Some(value),
            "vertical-align" => self.shift = Some(value),
            "list-style-type" | "list-style" => self.marker = Some(value),
            "page-break-before" | "break-before" => self.break_before = Some(value),
            "page-break-inside" | "break-inside" => self.break_inside = Some(value),
            "visibility" => self.visibility = Some(value),
            "clear" => self.clear = Some(value),
            "initial-letter" | "-webkit-initial-letter" => self.initial_letter = Some(value),
            "page-break-after" | "break-after" => self.break_after = Some(value),
            "line-height" => self.line_height = Some(value),
            "white-space" | "text-wrap-mode" => self.white_space = Some(value),
            "width" => self.width = Some(value),
            "max-width" => self.max_width = Some(value),
            "min-width" => self.min_width = Some(value),
            "height" => self.height = Some(value),
            "min-height" => self.min_height = Some(value),
            "max-height" => self.max_height = Some(value),
            "float" => self.float = Some(value),
            "position" => self.position = Some(value),
            "flex-direction" => self.flex_direction = Some(value),
            "flex-basis" => self.flex_basis = Some(value),
            "justify-content" => self.justify_content = Some(value),
            "align-items" => self.align_items = Some(value),
            "box-sizing" => self.box_sizing = Some(value),
            "top" => self.insets[0] = Some(value),
            "right" => self.insets[1] = Some(value),
            "bottom" => self.insets[2] = Some(value),
            "left" => self.insets[3] = Some(value),
            "border" => self.border = [border_parts(value); 4],
            "border-width" | "border-style" | "border-color" => {
                let part = match name {
                    "border-width" => 0,
                    "border-style" => 1,
                    _ => 2,
                };
                // a colour `rgb(1, 2, 3)` has spaces inside it: one for every side
                let all = if value.contains('(') {
                    Some([value; 4])
                } else {
                    sides(value)
                };
                if let Some(all) = all {
                    for (side, value) in self.border.iter_mut().zip(all) {
                        side[part] = Some(value);
                    }
                }
            }
            _ if name.starts_with("border-") => {
                let rest = &name["border-".len()..];
                let (which, part) = rest.split_once('-').map_or((rest, None), |(w, p)| (w, Some(p)));
                if let Some(which) = side(which) {
                    match part {
                        None => self.border[which] = border_parts(value),
                        Some("width") => self.border[which][0] = Some(value),
                        Some("style") => self.border[which][1] = Some(value),
                        Some("color") => self.border[which][2] = Some(value),
                        Some(_) => {}
                    }
                }
            }
            _ => {
                if let Some(which) = name.strip_prefix("margin-").and_then(side) {
                    self.margin[which] = Some(value);
                } else if let Some(which) = name.strip_prefix("padding-").and_then(side) {
                    self.padding[which] = Some(value);
                }
            }
        }
    }

    pub(super) fn compute(&self, parent: &Computed, root: f32) -> Computed {
        let lower = |v: &str| v.trim().to_ascii_lowercase();
        let size = match self.size.map(lower).as_deref() {
            Some("inherit") | None => parent.size,
            Some("initial") => SIZE,
            Some(value) => font_size(value, parent.size, root).unwrap_or(parent.size),
        };
        // a side in points and in a share of the containing block's width (the left and right ones only: a share of the top or bottom
        // would be of the width too, which the blocks do not know; not read); a negative one taken for a margin (CSS 2.1 §8.3: "negative
        // values for margin properties are allowed"), within `MOST_NEGATIVE` of the size of the text, never for a padding (§8.4)
        let box_side = |declared: Option<&str>, inherited: (f32, f32), across: bool, signed: bool| -> (f32, f32) {
            let least = if signed { -MOST_NEGATIVE } else { 0.0 };
            match declared.map(lower).as_deref() {
                None | Some("initial" | "auto") => (0.0, 0.0),
                Some("inherit") => inherited,
                Some(value) if across && value.ends_with('%') => (
                    0.0,
                    share(value).unwrap_or(0.0).clamp(least.max(-MOST_SHARE), MOST_SHARE),
                ),
                Some(value) => (
                    length(value, size, root).filter(|l| *l >= least * size).unwrap_or(0.0),
                    0.0,
                ),
            }
        };
        // the sides' margins with their sign, of lengths only
        let signed = |declared: Option<&str>| declared.and_then(|v| length(&lower(v), size, root)).unwrap_or(0.0);
        let side_margins = [signed(self.margin[3]), signed(self.margin[1])];
        let (mut margin, mut margin_share) = ([0.0; 4], [0.0; 4]);
        let (mut padding, mut padding_share) = ([0.0; 4], [0.0; 4]);
        for i in 0..4 {
            let across = i % 2 == 1;
            (margin[i], margin_share[i]) =
                box_side(self.margin[i], (parent.margin[i], parent.margin_share[i]), across, true);
            (padding[i], padding_share[i]) = box_side(
                self.padding[i],
                (parent.padding[i], parent.padding_share[i]),
                across,
                false,
            );
        }
        let display = match self.display.map(lower).as_deref() {
            None | Some("initial") => None,
            Some("inherit") => parent.display,
            Some("none") => Some(Display::None),
            Some("inline" | "inline-block" | "inline-flex" | "inline-grid" | "contents" | "ruby") => {
                Some(Display::Inline)
            }
            Some("list-item") => Some(Display::ListItem),
            Some(value) if value.starts_with("table") || value == "inline-table" => Some(Display::Table),
            Some(_) => Some(Display::Block),
        };
        // a box taken out of the flow and set further off than any page reaches (`position: absolute` or `fixed`, `left: -999em`:
        // a heading a book keeps for screen readers, Standard Ebooks' "Colophon") is not seen in a browser: nor drawn here, nor
        // given room (CSS 2.1 §9.3.2, §10); other offsets are not read yet
        let out_of_flow = matches!(self.position.map(lower).as_deref(), Some("absolute" | "fixed"));
        let off_page = out_of_flow
            && self
                .insets
                .iter()
                .flatten()
                .filter_map(|v| points_of(v, size, root))
                .any(|v| v <= -OFF_PAGE);
        let display = if off_page { Some(Display::None) } else { display };
        // a flex container's child is a block (blockified, CSS Flexbox 1 §4: an `inline-block` there is a block)
        let display = match display {
            Some(Display::Inline) if parent.flex.is_some() => Some(Display::Block),
            other => other,
        };
        let flex = matches!(self.display.map(lower).as_deref(), Some("flex")).then(|| {
            let place = |value: Option<&str>, stretch: bool| match value.map(lower).as_deref() {
                Some("center") => crate::book::FlexPlace::Center,
                Some("flex-end" | "end") => crate::book::FlexPlace::End,
                Some("flex-start" | "start") => crate::book::FlexPlace::Start,
                _ if stretch => crate::book::FlexPlace::Stretch,
                _ => crate::book::FlexPlace::Start,
            };
            crate::book::Flex {
                column: matches!(
                    self.flex_direction.map(lower).as_deref(),
                    Some("column" | "column-reverse")
                ),
                reverse: matches!(
                    self.flex_direction.map(lower).as_deref(),
                    Some("row-reverse" | "column-reverse")
                ),
                justify: place(self.justify_content, false),
                align: place(self.align_items, true),
            }
        });
        let (indent, indent_share) = match self.indent.map(lower).as_deref() {
            None | Some("inherit") => (parent.indent, parent.indent_share),
            Some("initial") => (Some(0.0), 0.0),
            Some(value) => match share(value) {
                Some(share) => (Some(0.0), share.clamp(-MOST_SHARE, MOST_SHARE)),
                None => match length(value, size, root) {
                    Some(points) => (Some(points), 0.0),
                    None => (parent.indent, parent.indent_share),
                },
            },
        };
        // the spacing of letters and of words (`normal` 0); a value that cannot be read, or `inherit`, the parent's
        let spacing = |value: Option<&str>, inherited: f32| match value.map(lower).as_deref() {
            None | Some("inherit") => inherited,
            Some("normal" | "initial") => 0.0,
            Some(value) => length(value, size, root).map_or(inherited, |points| {
                points.clamp(-MOST_SPACING * size, MOST_SPACING * size)
            }),
        };
        let letter_spacing = spacing(self.letter_spacing, parent.letter_spacing);
        let border_collapse = match self.border_collapse.map(lower).as_deref() {
            Some("collapse") => true,
            Some("separate" | "initial") => false,
            _ => parent.border_collapse,
        };
        // one length for both ways, or the horizontal then the vertical; none negative (§17.6.1), at most `MOST_SPACING` of the size
        let border_spacing = match self.border_spacing.map(lower).as_deref() {
            None | Some("inherit") => parent.border_spacing,
            Some("initial") => (0.0, 0.0),
            Some(value) => {
                let lengths: Vec<f32> = value
                    .split_whitespace()
                    .filter_map(|v| length(v, size, root))
                    .map(|l| l.clamp(0.0, MOST_SPACING * size))
                    .collect();
                match lengths.as_slice() {
                    [both] => (*both, *both),
                    [across, down] => (*across, *down),
                    _ => parent.border_spacing,
                }
            }
        };
        let word_spacing = spacing(self.word_spacing, parent.word_spacing);
        let hyphens = match self.hyphens.map(lower).as_deref() {
            Some("none") => Hyphens::None,
            Some("manual") => Hyphens::Manual,
            Some("auto") => Hyphens::Auto,
            _ => parent.hyphens,
        };
        let rtl = match self.direction.map(lower).as_deref() {
            Some("rtl") => true,
            Some("ltr") => false,
            _ => parent.rtl,
        };
        let align_last = match self.align_last.map(lower).as_deref() {
            None | Some("inherit") => parent.align_last,
            Some("start") => Some(Align::Start),
            Some("end") => Some(Align::End),
            Some("left") => Some(Align::Left),
            Some("right") => Some(Align::Right),
            Some("center") => Some(Align::Center),
            Some("justify") => Some(Align::Justify),
            Some("auto" | "initial") => None,
            Some(_) => parent.align_last,
        };
        let align = match self.align.map(lower).as_deref() {
            None | Some("inherit") => parent.align,
            Some("start" | "initial") => Some(Align::Start),
            Some("end") => Some(Align::End),
            Some("left" | "-webkit-left" | "-moz-left") => Some(Align::Left),
            Some("right" | "-webkit-right" | "-moz-right") => Some(Align::Right),
            Some("center" | "-webkit-center" | "-moz-center") => Some(Align::Center),
            Some("justify" | "justify-all") => Some(Align::Justify),
            Some(_) => parent.align,
        };
        let (mono, mono_own, sans) = match self.family {
            None => (parent.mono, false, parent.sans),
            Some((value, origin)) => {
                let value = lower(value);
                if value == "inherit" {
                    (parent.mono, false, parent.sans)
                } else {
                    let mono = monospace(&value);
                    (mono, mono && origin == Origin::Book, !mono && sans_serif(&value))
                }
            }
        };
        let families = match self.family {
            None => parent.families.clone(),
            Some((value, _)) => {
                let value = value.trim().to_lowercase();
                if value == "inherit" {
                    parent.families.clone()
                } else {
                    Some(value)
                }
            }
        };
        let bold = match self.weight.map(lower).as_deref() {
            None | Some("inherit") => parent.bold,
            Some("bold" | "bolder") => true,
            Some("normal" | "lighter" | "initial") => false,
            Some(value) => value.parse::<f32>().map_or(parent.bold, |w| w >= 600.0),
        };
        let italic = match self.style.map(lower).as_deref() {
            None | Some("inherit") => parent.italic,
            Some(value) => value == "italic" || value.starts_with("oblique"),
        };
        let small_caps = match self.variant.map(lower).as_deref() {
            None | Some("inherit") => parent.small_caps,
            Some(value) => value
                .split_whitespace()
                .any(|w| w == "small-caps" || w == "all-small-caps"),
        };
        let background = match self.background.map(lower).as_deref() {
            None => None,
            Some("inherit") => parent.background,
            Some(value) => {
                // `rgb(...)` has spaces inside it; the other forms are a word of the value
                let rgb = value
                    .find("rgb(")
                    .and_then(|at| value[at..].find(')').map(|end| &value[at..=at + end]));
                rgb.and_then(colour)
                    .or_else(|| value.split_whitespace().find_map(colour))
            }
        };
        let colour = match self.colour.map(lower).as_deref() {
            None | Some("inherit") => parent.colour,
            Some("initial" | "currentcolor") => None,
            Some(value) => text_colour(value).or(parent.colour),
        };
        // a decoration is drawn under or through the text of the element's children too (as CSS propagates it)
        let (underline, strike) = match self.decoration.map(lower).as_deref() {
            None | Some("inherit") => (parent.underline, parent.strike),
            Some(value) if value.split_whitespace().any(|w| w == "none") => (false, false),
            Some(value) => (
                parent.underline || value.contains("underline"),
                parent.strike || value.contains("line-through"),
            ),
        };
        let transform = match self.transform.map(lower).as_deref() {
            None | Some("inherit") => parent.transform,
            Some("uppercase") => Transform::Upper,
            Some("lowercase") => Transform::Lower,
            Some("capitalize") => Transform::Capitalize,
            Some(_) => Transform::None,
        };
        // a picture's alignment in its line: the keywords CSS 2.1 §10.8.1 gives, or a length that raises it (lowers, when less
        // than nought); `sub`, `super` as the core raises text (`inline::lift_of`); a share of the line's height not read
        let picture_align = match self.shift.map(lower).as_deref() {
            Some("middle") => PictureAlign::Middle,
            Some("text-top" | "top") => PictureAlign::TextTop,
            Some("text-bottom" | "bottom") => PictureAlign::TextBottom,
            Some("super") => PictureAlign::Raise(size * 0.35),
            Some("sub") => PictureAlign::Raise(-size * 0.12),
            Some(value) => length(value, size, root).map_or(PictureAlign::Baseline, PictureAlign::Raise),
            // none given: on the baseline, as CSS says, unless the reader aligns such pictures (`book::set_align_pictures`)
            None => PictureAlign::Unset,
        };
        let shift = match self.shift.map(lower).as_deref() {
            Some("super" | "top" | "text-top") => Shift::Super,
            Some("sub" | "bottom" | "text-bottom") => Shift::Sub,
            _ => Shift::Base,
        };
        let marker = match self.marker.map(lower).as_deref() {
            None | Some("inherit") => parent.marker,
            Some(value) => value.split_whitespace().find_map(marker_of).unwrap_or(parent.marker),
        };
        // a width the layout can keep: a length or a share of the containing block, not `auto`, `none`, `calc()` or a negative one;
        // of a block only (an inline box, a cell, a box that floats is not narrowed: what floats is laid out in the flow)
        let floats = !matches!(
            self.float.map(lower).as_deref(),
            None | Some("none" | "initial" | "inherit" | "unset")
        );
        let width_of = |value: &str| -> Option<(f32, f32)> {
            let value = lower(value);
            if value.ends_with('%') {
                share(&value).filter(|s| *s > 0.0).map(|s| (0.0, s.min(1.0)))
            } else {
                length(&value, size, root).filter(|l| *l > 0.0).map(|l| (l, 0.0))
            }
        };
        let width = match display {
            Some(Display::Inline | Display::Table | Display::None) => None,
            _ if floats => None,
            _ => self
                .max_width
                .and_then(width_of)
                .or_else(|| self.width.and_then(width_of)),
        };
        // a picture's size (CSS 2.1 §10): a length or a share of the containing block's width across, a length down (a share of a
        // height the page does not give is `auto`); `auto`, `none`, a negative one and what is not read are none
        let across = |value: &str| -> Option<(f32, f32)> {
            let value = lower(value);
            if value.ends_with('%') {
                share(&value).filter(|s| *s >= 0.0).map(|s| (0.0, s))
            } else {
                length(&value, size, root).filter(|l| *l >= 0.0).map(|l| (l, 0.0))
            }
        };
        let down = |value: &str| -> Option<f32> {
            let value = lower(value);
            (!value.ends_with('%'))
                .then(|| length(&value, size, root))
                .flatten()
                .filter(|l| *l >= 0.0)
        };
        let fit = Fit {
            width: self.width.and_then(across),
            height: self.height.and_then(down),
            min_width: self.min_width.and_then(across),
            max_width: self.max_width.and_then(across),
            min_height: self.min_height.and_then(down),
            max_height: self.max_height.and_then(down),
            css: true,
        };
        let margin_auto = self.margin.map(|m| m.is_some_and(|m| lower(m) == "auto"));
        // a number stays a number (each child multiplies its own size), a length or a share is points from here down; what is not
        // read (`calc()`, `var()`) leaves what is inherited
        let line_height = match self.line_height.map(lower).as_deref() {
            None | Some("inherit") => parent.line_height,
            Some("normal" | "initial" | "unset") => None,
            Some(value) if value.starts_with("calc(") => {
                let term = |t: &str| match t.strip_suffix('%') {
                    Some(share) => share.parse::<f32>().ok().map(|s| s / 100.0 * size),
                    None => length(t, size, root),
                };
                match calc(value, &term) {
                    Some((number, false)) if number >= 0.0 => Some(LineHeight::Factor(number)),
                    Some((points, true)) if points >= 0.0 => Some(LineHeight::Points(points)),
                    _ => parent.line_height,
                }
            }
            Some(value) => match (value.parse::<f32>(), share(value)) {
                (Ok(number), _) if number.is_finite() && number >= 0.0 => Some(LineHeight::Factor(number)),
                (_, Some(share)) if share >= 0.0 => Some(LineHeight::Points(share * size)),
                _ => length(value, size, root)
                    .filter(|l| *l >= 0.0)
                    .map(LineHeight::Points)
                    .or(parent.line_height),
            },
        };
        // a side's line: drawn when its style is one that draws, as wide as its width (`medium` when not given), in its colour (the
        // text's when not given)
        let border = self.border.map(|[width, style, line_colour]| {
            let style = style.map(lower).filter(|s| !s.is_empty())?;
            if !BORDER_STYLES.contains(&style.as_str()) || matches!(style.as_str(), "none" | "hidden") {
                return None;
            }
            let width = match width.map(lower).as_deref() {
                None | Some("" | "medium" | "initial") => 3.0 * PX_POINTS,
                Some("thin") => PX_POINTS,
                Some("thick") => 5.0 * PX_POINTS,
                Some(value) => length(value, size, root)?,
            };
            if width <= 0.0 {
                return None;
            }
            let line_colour = match line_colour.map(lower).as_deref() {
                None | Some("" | "currentcolor" | "initial" | "inherit") => colour.unwrap_or([0, 0, 0]),
                Some(value) => crate::css::colour(value)?,
            };
            Some(Edge {
                colour: line_colour,
                width: width.min(THICKEST_BORDER),
            })
        });
        let breaks = |value: Option<&str>| {
            matches!(
                value.map(lower).as_deref(),
                Some("always" | "page" | "left" | "right" | "recto" | "verso")
            )
        };
        Computed {
            display,
            margin,
            padding,
            margin_share,
            padding_share,
            indent,
            indent_share,
            align,
            rtl,
            hyphens,
            letter_spacing,
            border_collapse,
            border_spacing,
            word_spacing,
            align_last,
            size,
            mono,
            mono_own,
            sans,
            families,
            bold,
            italic,
            small_caps,
            background,
            colour,
            underline,
            strike,
            transform,
            shift,
            marker,
            break_before: breaks(self.break_before),
            break_after: breaks(self.break_after),
            unbroken: matches!(self.break_inside.map(lower).as_deref(), Some("avoid" | "avoid-page")),
            float_side: match self.float.map(lower).as_deref() {
                Some("left" | "inline-start") => Some(crate::book::FloatSide::Left),
                Some("right" | "inline-end") => Some(crate::book::FloatSide::Right),
                _ => None,
            },
            side_margins,
            flex,
            flex_item: parent.flex.is_some(),
            flex_basis: self.flex_basis.and_then(across),
            box_min_height: self
                .min_height
                .and_then(|value| page_length(value, size, root))
                .map(|(points, share)| {
                    // its children's least height: the padding above and below is among them (as space), the lines round it are not
                    let lines: f32 = [border[0], border[2]].iter().flatten().map(|e| e.width).sum();
                    if matches!(self.box_sizing.map(lower).as_deref(), Some("border-box")) {
                        (points - lines, share)
                    } else {
                        (points + padding[0] + padding[2], share)
                    }
                }),
            first_letter: None,
            // `<size> <sink>?`: the sink is the size's whole lines when not given (a drop cap); `normal` none (CSS Inline 3 §7.3)
            initial_letter: self.initial_letter.and_then(|value| {
                let mut parts = value.split_whitespace();
                let size: f32 = parts.next()?.parse().ok().filter(|s: &f32| *s >= 1.0 && *s <= 10.0)?;
                let sink = parts
                    .next()
                    .and_then(|s| match s.to_ascii_lowercase().as_str() {
                        "drop" => Some(size.ceil() as u32),
                        "raise" => Some(1),
                        n => n.parse::<u32>().ok(),
                    })
                    .unwrap_or(size.floor() as u32)
                    .clamp(1, 10);
                Some((size, sink))
            }),
            clear: match self.clear.map(lower).as_deref() {
                Some("left" | "inline-start") => [true, false],
                Some("right" | "inline-end") => [false, true],
                Some("both") => [true, true],
                _ => [false, false],
            },
            hidden: match self.visibility.map(lower).as_deref() {
                Some("hidden" | "collapse") => true,
                Some("visible") => false,
                _ => parent.hidden,
            },
            before: None,
            after: None,
            width,
            fit,
            picture_align,
            margin_auto,
            border,
            line_height,
            nowrap: match self.white_space.map(lower).as_deref() {
                None | Some("inherit") => parent.nowrap,
                Some(value) => matches!(value, "nowrap" | "pre"),
            },
        }
    }
}

/// The mark a `list-style-type` (or a word of `list-style`) names.
pub(super) fn marker_of(word: &str) -> Option<Marker> {
    Some(match word {
        "disc" => Marker::Disc,
        "circle" => Marker::Circle,
        "square" => Marker::Square,
        "decimal" | "decimal-leading-zero" => Marker::Decimal,
        "lower-alpha" | "lower-latin" => Marker::LowerAlpha,
        "upper-alpha" | "upper-latin" => Marker::UpperAlpha,
        "lower-roman" => Marker::LowerRoman,
        "upper-roman" => Marker::UpperRoman,
        "lower-greek" => Marker::LowerGreek,
        "none" => Marker::None,
        _ => return None,
    })
}

/// The colour of a text (`#333`, `rgb(0, 0, 128)`, a name: `colour`): `None` for one we cannot read, and for one so light that it
/// would not show on the white page (a book made for a dark one).
pub(super) fn text_colour(value: &str) -> Option<[u8; 3]> {
    let rgb = colour(value)?;
    let light = 0.299 * f32::from(rgb[0]) + 0.587 * f32::from(rgb[1]) + 0.114 * f32::from(rgb[2]);
    (light < 200.0).then_some(rgb)
}

/// A length in points, `size` the size of the element's text (for `em`) and `root` the root's (for `rem`): `2em`, `1.5rem`, `12pt`,
/// `16px`, `1cm`, `5mm`, `0.5in`, `0`; `None` for one that is not (`auto`, a word, a share of the width `%`: that is `share`, laid out
/// The most a letter's or a word's spacing may be, in either way, in the size of the text (`Computed::letter_spacing`): a book may
/// be made to hurt, and a spacing larger than this would push its letters a line apart.
const MOST_SPACING: f32 = 2.0;

/// The most negative a margin may be, in the size of the text (`Computed::margin`): a book may be made to hurt, and a margin of a
/// thousand ems would put its text off the page.
const MOST_NEGATIVE: f32 = 10.0;

/// against the width when the page is).
pub(crate) fn length(value: &str, size: f32, root: f32) -> Option<f32> {
    // a length no page could hold is not one: the limit of a margin, a width, an indent (an offset that sets a box off the page
    // takes `points_of` as it is)
    points_of(value, size, root).filter(|points| points.abs() <= 2000.0)
}

/// A length in points, however long (CSS Values 4 §6): a number and its unit, `0`, or `calc()`; `None` for anything else.
pub(crate) fn points_of(value: &str, size: f32, root: f32) -> Option<f32> {
    let value = value.trim();
    if value == "0" {
        return Some(0.0);
    }
    if value.starts_with("calc(") {
        return match calc(value, &|t| points_of(t, size, root))? {
            (points, true) => points.is_finite().then_some(points),
            (number, false) => (number == 0.0).then_some(0.0),
        };
    }
    let split = value.find(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-' || c == '+'))?;
    let (number, unit) = value.split_at(split);
    let number: f32 = number.parse().ok()?;
    let points = match unit.to_ascii_lowercase().as_str() {
        "em" => number * size,
        "rem" => number * root,
        "ex" | "ch" => number * size * 0.5,
        "pt" => number,
        "px" => number * 0.75,
        "pc" => number * 12.0,
        "in" => number * 72.0,
        "cm" => number * 72.0 / 2.54,
        "mm" => number * 72.0 / 25.4,
        _ => return None,
    };
    points.is_finite().then_some(points)
}

/// A share of the width of the containing block (`5%` is 0.05, `-10%` is -0.1); `None` for what is not a percentage. Kept by the
/// caller within `MOST_SHARE` either way.
pub(crate) fn share(value: &str) -> Option<f32> {
    let number: f32 = value.trim().strip_suffix('%')?.trim().parse().ok()?;
    number.is_finite().then_some(number / 100.0)
}

/// The size of the text a `font-size` gives, in points, `parent` the size it is in: a keyword (`small`, `larger`), a share of the
/// parent's (`1.2em`, `120%`), or an absolute size taken against 12 points as the book's base, so that the reader's size of the text
/// still scales it. Kept between half and three times the book's size.
pub(crate) fn font_size(value: &str, parent: f32, root: f32) -> Option<f32> {
    let value = value.trim().to_ascii_lowercase();
    let points = match value.as_str() {
        "xx-small" => SIZE * 0.6,
        "x-small" => SIZE * 0.75,
        "small" => SIZE * 0.89,
        "medium" => SIZE,
        "large" => SIZE * 1.2,
        "x-large" => SIZE * 1.5,
        "xx-large" => SIZE * 2.0,
        "xxx-large" => SIZE * 3.0,
        "larger" => parent * 1.2,
        "smaller" => parent / 1.2,
        _ if value.starts_with("calc(") => {
            // each term as a size of its own would be (`1.7rem`, `120%`, `12px`), unbounded; the sum bounded below
            let term = |t: &str| -> Option<f32> {
                if let Some(share) = t.strip_suffix('%') {
                    Some(parent * share.parse::<f32>().ok()? / 100.0)
                } else if t.ends_with("rem") || t.ends_with("em") || t.ends_with("ex") || t.ends_with("ch") {
                    length(t, parent, root)
                } else {
                    length(t, parent, root).map(|l| l * SIZE / 12.0)
                }
            };
            match calc(&value, &term)? {
                (points, true) => points,
                _ => return None,
            }
        }
        _ => {
            if let Some(share) = value.strip_suffix('%') {
                parent * share.trim().parse::<f32>().ok()? / 100.0
            } else if value.ends_with("rem") || value.ends_with("em") || value.ends_with("ex") || value.ends_with("ch")
            {
                length(&value, parent, root)?
            } else {
                length(&value, parent, root)? * SIZE / 12.0
            }
        }
    };
    (points.is_finite() && points > 0.0).then(|| points.clamp(SIZE * 0.5, SIZE * 3.0))
}

/// The kind of face a font family is, as far as we can tell it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    Serif,
    Sans,
    Mono,
}

/// What one name of a `font-family` list (lower case, without its quotes) is: a generic family, or a face known by a word of its
/// name (a word that ends in `mono`, `Courier`, `Consolas`; `Sans`, `Arial`, `Verdana`; `Serif`, `Times`, `Georgia`); `None` for
/// one we cannot tell (`Monomakh Unicode`, a serif face of a book of Wikisource, only begins with "mono"). The generic families of CSS
/// Fonts 4 go to the three kinds the core has: `ui-monospace` mono; `system-ui`, `ui-sans-serif`, `ui-rounded` sans; `ui-serif`,
/// `cursive`, `fantasy`, `math`, `fangsong` serif.
pub(super) fn kind_of(name: &str) -> Option<Kind> {
    match name {
        "monospace" | "ui-monospace" => return Some(Kind::Mono),
        "sans-serif" | "system-ui" | "ui-sans-serif" | "ui-rounded" => return Some(Kind::Sans),
        "serif" | "ui-serif" | "cursive" | "fantasy" | "math" | "fangsong" => return Some(Kind::Serif),
        _ => {}
    }
    let words: Vec<&str> = name
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect();
    if words
        .iter()
        .any(|w| w.ends_with("mono") || w.starts_with("courier") || *w == "consolas")
    {
        return Some(Kind::Mono);
    }
    let sans = [
        "sans",
        "arial",
        "helvetica",
        "verdana",
        "tahoma",
        "calibri",
        "segoe",
        "roboto",
        "trebuchet",
        "ubuntu",
        "candara",
        "frutiger",
        "myriad",
        "futura",
        "geneva",
    ];
    if words.iter().any(|w| sans.contains(w)) {
        return Some(Kind::Sans);
    }
    let serif = [
        "serif",
        "times",
        "georgia",
        "cambria",
        "garamond",
        "palatino",
        "baskerville",
        "bookman",
        "charter",
        "minion",
    ];
    words
        .iter()
        .any(|w| serif.contains(w) || w.ends_with("serif"))
        .then_some(Kind::Serif)
}

/// The kind of face a `font-family` list (lower case) asks for: that of its first name we can tell (a reader uses the first face it
/// has, and a generic family is always had), serif when none.
pub(super) fn kind(value: &str) -> Kind {
    value
        .split(',')
        .map(|n| n.trim().trim_matches(['"', '\'']).trim())
        .find_map(kind_of)
        .unwrap_or(Kind::Serif)
}

/// Whether a `font-family` list (lower case) asks for a monospace face (`kind`): `"PT Mono", monospace`, `Consolas`; not
/// `Georgia, Courier`, nor a list that names a serif face before a monospace one.
pub(crate) fn monospace(value: &str) -> bool {
    kind(value) == Kind::Mono
}

/// Whether a `font-family` list (lower case) asks for a sans-serif face (`kind`): `"PT Sans", sans-serif`, `Arial`; not `Cambria,
/// Times New Roman, serif, sans-serif` (the list of a book of Wikisource, whose first face is a serif one).
pub(crate) fn sans_serif(value: &str) -> bool {
    kind(value) == Kind::Sans
}

/// The names of a `font-family` list (`"PT Serif", Georgia, serif`), without their quotes, in lower case.
pub(crate) fn family_names(value: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut from = 0;
    loop {
        let end = next_stop(value, from, b",").map_or(value.len(), |(at, _)| at);
        let name = value[from..end].trim().trim_matches(['"', '\'']).trim();
        if !name.is_empty() {
            out.push(name.to_lowercase());
        }
        if end >= value.len() {
            return out;
        }
        from = end + 1;
    }
}

/// Whether a name of a `font-family` list (lower case) is a generic family, which every reader has: the names after it are not
/// reached.
pub(crate) fn generic_family(name: &str) -> bool {
    matches!(
        name,
        "serif"
            | "sans-serif"
            | "monospace"
            | "cursive"
            | "fantasy"
            | "system-ui"
            | "ui-serif"
            | "ui-sans-serif"
            | "ui-monospace"
            | "ui-rounded"
            | "math"
            | "emoji"
            | "fangsong"
            | "inherit"
            | "initial"
    )
}

/// How a face of a book's own font is slanted (`font-style` of its `@font-face`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Slant {
    Normal,
    Italic,
    Oblique,
}

/// A face of a book's own font, as an `@font-face` rule declares it: its family (lower case), the weights it covers, its slant, and
/// its files in the order given (`url(...)` as written, those of a format that is not read left out).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct FontFace {
    pub(crate) family: String,
    pub(crate) weight: (u16, u16),
    pub(crate) slant: Slant,
    pub(crate) sources: Vec<String>,
}

/// The formats of a font file that are read: TrueType and OpenType (a collection too), WOFF and WOFF2 (`book_fonts::unpack`).
pub(super) const FONT_FORMATS: &[&str] = &[
    "truetype",
    "opentype",
    "woff",
    "woff2",
    "truetype-variations",
    "opentype-variations",
    "woff-variations",
    "woff2-variations",
    "collection",
];

/// The face an `@font-face` rule's body declares; `None` when it names no family or no file that may be read.
pub(crate) fn font_face(body: &str) -> Option<FontFace> {
    let mut family = None;
    let mut weight = (400, 400);
    let mut slant = Slant::Normal;
    let mut sources = Vec::new();
    for (name, value, _) in declarations(body) {
        match name.to_ascii_lowercase().as_str() {
            "font-family" => {
                family = family_names(value).into_iter().next();
            }
            "font-weight" => {
                let one = |w: &str| match w.to_ascii_lowercase().as_str() {
                    "normal" => Some(400),
                    "bold" => Some(700),
                    number => number.parse::<f32>().ok().map(|n| n.clamp(1.0, 1000.0) as u16),
                };
                let words: Vec<Option<u16>> = value.split_whitespace().map(one).collect();
                weight = match words.as_slice() {
                    [Some(w)] => (*w, *w),
                    [Some(a), Some(b)] => ((*a).min(*b), (*a).max(*b)),
                    _ => (400, 400),
                };
            }
            "font-style" => {
                let value = value.trim().to_ascii_lowercase();
                slant = if value == "italic" {
                    Slant::Italic
                } else if value.starts_with("oblique") {
                    Slant::Oblique
                } else {
                    Slant::Normal
                };
            }
            "src" => {
                sources.clear();
                let mut from = 0;
                loop {
                    let end = next_stop(value, from, b",").map_or(value.len(), |(at, _)| at);
                    if let Some(url) = font_source(&value[from..end]) {
                        sources.push(url);
                    }
                    if end >= value.len() {
                        break;
                    }
                    from = end + 1;
                }
            }
            _ => {}
        }
    }
    let family = family.filter(|f| !generic_family(f))?;
    (!sources.is_empty()).then_some(FontFace {
        family,
        weight,
        slant,
        sources,
    })
}

/// The file of one item of `src` (`url("../fonts/a.woff2") format("woff2")`), when it is a file of a format that is read: not
/// `local(...)`, not an address on the network.
pub(super) fn font_source(item: &str) -> Option<String> {
    let item = item.trim();
    if !item.get(..4).is_some_and(|head| head.eq_ignore_ascii_case("url(")) {
        return None;
    }
    let inside = item[4..].trim_start();
    let (url, rest) = match inside.chars().next() {
        Some(quote @ ('"' | '\'')) => {
            let end = inside[1..].find(quote)? + 1;
            let after = inside[end + 1..].trim_start().strip_prefix(')')?;
            (&inside[1..end], after)
        }
        _ => {
            let end = inside.find(')')?;
            (inside[..end].trim(), &inside[end + 1..])
        }
    };
    let rest = rest.trim().to_ascii_lowercase();
    if let Some(format) = rest.strip_prefix("format(") {
        let known = format
            .split(')')
            .next()
            .unwrap_or("")
            .split(',')
            .any(|f| FONT_FORMATS.contains(&f.trim().trim_matches(['"', '\''])));
        if !known {
            return None;
        }
    }
    let url = url.trim();
    (!url.is_empty() && !url.contains("://")).then(|| url.to_string())
}

/// A colour (`#eee`, `#f4f4f4`, `rgb(244, 244, 244)`, `hsl(...)`, any of CSS's names: `gainsboro`), read by `svgtypes` as usvg reads
/// an SVG's; `None` for any other, for one wholly transparent, and for white, which sets nothing off on a white page.
pub(crate) fn colour(value: &str) -> Option<[u8; 3]> {
    let value = value.trim().trim_end_matches(',');
    let read: svgtypes::Color = value.parse().ok()?;
    let rgb = [read.red, read.green, read.blue];
    (read.alpha > 0 && rgb != [255, 255, 255]).then_some(rgb)
}

/// Where a picture in a line stands (`Computed::picture_align`): its bottom on the baseline; its middle at the baseline raised by
/// half the x-height; its top at the top of the text, its bottom at the bottom of the text; raised by a length, in points.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum PictureAlign {
    /// None given by the book (on the baseline, as CSS's initial value, unless the reader aligns it: `InlinePicture::rise_now`).
    Unset,
    Baseline,
    Middle,
    TextTop,
    TextBottom,
    Raise(f32),
}
