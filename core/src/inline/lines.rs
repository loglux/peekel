//! A paragraph's lines broken by parley (`docs/internal/layout.md`, step 4, part 3). The units of the paragraph (`units_of`, words in
//! their fonts) are set as one text for parley, each piece in its faces (`fonts::Shaper::stack_for`), a formula as an inline box of
//! its width, a no-break space where two units are glued; parley breaks it into lines of the widths asked (the first line its own:
//! the indent), by Unicode's rules (UAX 14: after a dash, between Chinese and Japanese letters, a word wider than its line cut
//! anywhere) and at soft hyphens: the book's own, and in justified text the core's, put at the places `hyphen` gives. The lines
//! come back as units again, a unit cut by a line's end made two (a head, with a hyphen drawn when the line ends at a soft hyphen,
//! and a tail), each as wide as parley measured it, its pieces cut where parley's runs part (a script or a face each), so that each
//! is drawn as parley shaped it. The words keep their numbers: a tail is never a word of its own (`Builder::put_line`).
//!
//! Two rules of the core's own, kept with parley: a hyphen is drawn and counted where a line ends at a soft hyphen, and a line that
//! has no room for it is broken again a hyphen narrower; and the core's soft hyphens are taken only when the line would otherwise be
//! loose (`HYPHENATE_WHEN`; a justified line without them is full of wide spaces, and a hyphen is not wanted where it is not).

use std::borrow::Cow;
use std::ops::Range;

use parley::{
    BaseDirection, FontFamily, FontStyle, FontWeight, InlineBox, OverflowWrap, PositionedLayoutItem, StyleProperty,
    VerticalAlign,
};

use super::{HYPHENATE_WHEN, Lift, Unit, fonts, piece_width};
use crate::page::Font;

/// Where a word that begins with hyphens begins its letters (in chars), when it does: a line is not broken there. UAX #14's rule
/// LB20a, "Do not break after a word-initial hyphen", is kept by parley itself since it breaks lines by Unicode 17's rules
/// (vendor/parley_engine); after a run of hyphens (`--date`), which LB20a does not name (its hyphen is one after a space), it is
/// the core's own choice, a command's option kept whole as one written with one hyphen is.
fn word_initial(word: &str) -> Option<usize> {
    let hyphens = word.chars().take_while(|c| matches!(c, '-' | '\u{2010}')).count();
    let next = word.chars().nth(hyphens)?;
    (hyphens > 0 && next.is_alphabetic()).then_some(hyphens)
}

/// Two chars a line is not broken between, in prose, where Unicode 17's UAX #14 would break: a slash and a digit (Unicode 15.1's
/// `SY × NU`, which Unicode 16 narrowed to numbers proper, so that a long address breaks after its slashes). Prose writes
/// Wikisource's references to the pages of a scan, "(1837).pdf/102", and keys in base64: tried without it (15 December 2026),
/// Wikisource's Onegin read "(1837).pdf/" | "103". An address, a path, a formula (`π/2`) and code are islands, with their own rules
/// (`islands`); this pair is for the prose around them. It was one of three pairs kept from Unicode 15.1 for formulas and code
/// written as text (#411); the other two (a currency, plus or per cent sign before a bracket: `${`, `$(`, `%(`) are kept by code's
/// islands now, and were dropped: without them no file of the set changed.
fn kept_together(before: char, after: char) -> bool {
    before == '/' && after.is_numeric()
}

/// How a paragraph's lines are broken (`lines`): justified (the core's soft hyphens put in, a hyphen taken only where a line would
/// be loose); in the language `lang` (`hyphen`); written right to left; and in a table's cell, the width a word must pass to be
/// hyphenated there (`long`).
#[derive(Clone, Copy, Default)]
pub(crate) struct How<'a> {
    pub(crate) justify: bool,
    pub(crate) lang: Option<&'a str>,
    pub(crate) rtl: bool,
    /// Where its book lets its words be broken with a hyphen (`Style::hyphens`): the core's soft hyphens put in only with `Auto`,
    /// the book's own soft hyphens kept but with `None`.
    pub(crate) hyphens: crate::book::Hyphens,
    pub(crate) long: Option<f32>,
    /// The widths of its first lines, where they are not the first and the others' (`lines`' `(first, room)`): a line a float
    /// shortens (CSS 2.1 §9.5); none, all as `(first, room)` say.
    pub(crate) narrow: &'a [f32],
}

/// The soft hyphen, a place a word may be broken at with a hyphen drawn.
const SOFT_HYPHEN: char = '\u{ad}';
/// The no-break space set between two units glued together.
const NO_BREAK: char = '\u{a0}';
/// A paragraph's text as parley is given it (`text_of`): the text, where each unit's letters are in it, the core's soft hyphens,
/// and its formulas' boxes (where, how wide, how high).
type Prepared = (String, Vec<Placed>, Vec<usize>, Vec<(usize, f32, f32)>);
/// The word joiner, no break on either side and nothing drawn: put after the hyphens a word begins with (`word_initial`).
const JOINER: char = '\u{2060}';

/// A zero width space: a place a line may break at, with no hyphen and nothing drawn (an island's, `islands`).
const BREAK: char = '\u{200b}';
/// The object replacement character parley holds an inline box at.
const OBJECT: char = '\u{fffc}';
/// The most times a paragraph's lines are broken again for a hyphen's room or the rule of loose lines, after which they stand.
const MOST_TRIES: usize = 64;

/// Where a unit's text is in the paragraph's text: the byte of each of its letters (a formula's letters all at its box), and the
/// byte after its last.
struct Placed {
    letters: Vec<usize>,
    end: usize,
    /// Where the unit's own text begins: before its first letter, the room an inline element leaves before it (`Font::before`).
    from: usize,
}

impl Placed {
    fn start(&self) -> usize {
        self.letters.first().copied().unwrap_or(self.end)
    }

    /// How many of the unit's letters are before byte `at` of the paragraph's text.
    fn letters_before(&self, at: usize) -> usize {
        self.letters.partition_point(|&b| b < at)
    }
}

/// What a line parley broke holds: its text (without the spaces at its end), its width, the widths of its clusters and inline
/// boxes by where they are in the text, and where its runs start.
struct LaidLine {
    text: Range<usize>,
    width: f32,
    /// Each cluster and inline box: where it is in the text, its width, and where it is on the line from its left.
    pieces: Vec<(Range<usize>, f32, f32)>,
    runs: Vec<usize>,
}

/// The lines of `units` broken by parley: the first `first` points wide, the rest `room`; the core's soft hyphens put in when
/// `justify` (and in a word wider than `long` points, when given: a table's cell), in the paragraph's language `lang` (`hyphen`); `space` the width of a space of the paragraph's text, `base` its font
/// (the spaces are set in it).
/// `None` when a piece has no face parley can shape it in (no font installed at all): the caller breaks such a paragraph by the core's
/// own breaker, which measures by a rough table then, so that no text is lost.
pub(crate) fn lines(
    units: &[Unit],
    (first, room): (f32, f32),
    how: &How<'_>,
    space: f32,
    base: &Font,
) -> Option<Vec<Vec<Unit>>> {
    let How {
        justify,
        lang,
        rtl,
        hyphens,
        long,
        narrow,
    } = *how;
    if units.is_empty() {
        return Some(Vec::new());
    }
    // the core's soft hyphens: in justified text, or in a word wider than `long` points (a table's cell: a word too long for it)
    let (text, placed, ours, boxes) = atomic_joiners(text_of(units, justify, long, lang, hyphens));
    let laid = fonts::with_shaper(|shaper| {
        // the faces of each piece, found before the builder borrows the shaper
        let mut stacks: Vec<Vec<Option<String>>> = Vec::with_capacity(units.len());
        for unit in units {
            stacks.push(
                unit.pieces
                    .iter()
                    .map(|(t, f, l)| if l.is_object() { None } else { shaper.stack_for(t, f) })
                    .collect(),
            );
        }
        if stacks.iter().zip(units).any(|(st, u)| {
            st.iter()
                .zip(&u.pieces)
                .any(|(st, (_, _, l))| st.is_none() && !l.is_object())
        }) {
            return None;
        }
        let base_stack = shaper.stack_for(" ", base);
        let mut builder = shaper.layout.ranged_builder(&mut shaper.fonts, &text, 1.0, false);
        builder.set_line_break_override(Some(&atomic_override));
        push_font(&mut builder, base, base_stack.as_deref(), None);
        builder.push_default(StyleProperty::OverflowWrap(OverflowWrap::Anywhere));
        for (u, unit) in units.iter().enumerate() {
            let mut letter = 0;
            for ((piece, font, lift), stack) in unit.pieces.iter().zip(&stacks[u]) {
                let count = piece.chars().count();
                let from = placed[u].letters.get(letter).copied().unwrap_or(placed[u].end);
                let to = placed[u].letters.get(letter + count).copied().unwrap_or(placed[u].end);
                letter += count;
                if !lift.is_object() && from < to {
                    push_font(&mut builder, font, stack.as_deref(), Some(from..to));
                }
            }
        }
        for (at, width, height) in &boxes {
            builder.push_inline_box(InlineBox {
                id: *at as u64,
                index: *at,
                width: *width,
                height: *height,
                baseline: None,
                vertical_align: VerticalAlign::default(),
            });
        }
        // the paragraph's direction as its block gives it (CSS's `direction`), never guessed from its first letter: a list's item "•
        // עברית" of a page written left to right keeps its mark on the left
        builder.set_base_direction(if rtl { BaseDirection::Rtl } else { BaseDirection::Ltr });
        let mut layout = builder.build(&text);
        let mut limits: Vec<f32> = narrow.to_vec();
        let mut laid = break_into(&mut layout, &limits, first, room, &text);
        for _ in 0..MOST_TRIES {
            match recheck(
                &laid,
                &limits,
                (first, room),
                &text,
                units,
                &placed,
                if justify { &ours } else { &[] },
                space,
            ) {
                Some((line, limit)) => {
                    if limits.len() <= line {
                        limits.extend((limits.len()..=line).map(|i| if i == 0 { first } else { room }));
                    }
                    limits[line] = limit;
                    laid = break_into(&mut layout, &limits, first, room, &text);
                }
                None => break,
            }
        }
        Some(laid)
    })?;
    Some(units_of_lines(units, &placed, &laid, &text))
}

/// The paragraph's text for parley: each unit's letters (the core's soft hyphens put in before the letters `hyphen` breaks at, in
/// justified text; a formula an object character), a space after a unit followed by one (a no-break space when glued to the next).
/// With where each unit is, the places of the core's soft hyphens, and the inline boxes (their byte, width and height).
#[allow(clippy::type_complexity)]
fn text_of(
    units: &[Unit],
    justify: bool,
    long: Option<f32>,
    lang: Option<&str>,
    hyphens: crate::book::Hyphens,
) -> Prepared {
    let mut text = String::new();
    let mut placed = Vec::with_capacity(units.len());
    let mut ours = Vec::new();
    let mut boxes = Vec::new();
    for (u, unit) in units.iter().enumerate() {
        // as the core's own breaker did: no hyphen in a unit with a formula, or after a unit glued to it
        let too_long = long.is_some_and(|room| crate::inline::drawn_width(&unit.pieces) > room);
        // its islands (an address, an e-mail, a path, an option: `islands`), broken by their own rules and never hyphenated
        let chars: Vec<char> = unit.text().chars().collect();
        let islands = if unit.has_formula() {
            Vec::new()
        } else {
            super::islands::islands(&unit.text())
        };
        let inside = |at: usize| islands.iter().any(|i| i.range.start < at && at < i.range.end);
        let points: Vec<usize> = if hyphens == crate::book::Hyphens::Auto
            && (justify || too_long)
            && !unit.has_formula()
            && !(u > 0 && units[u - 1].glue)
        {
            let word: Vec<char> = unit.text().chars().collect();
            crate::hyphen::points(&unit.text(), lang)
                .into_iter()
                .filter(|&at| at > 0 && word.get(at - 1).is_some_and(|c| *c != '-' && *c != SOFT_HYPHEN))
                .filter(|&at| !inside(at))
                .collect()
        } else {
            Vec::new()
        };
        let joined = word_initial(&unit.text());
        let mut letters = Vec::new();
        let from = text.len();
        let mut index = 0;
        for (piece, font, lift) in &unit.pieces {
            if lift.is_object() {
                let at = text.len();
                text.push(OBJECT);
                let height = match (&lift.formula, &lift.picture) {
                    (Some(laid), _) => (laid.drawing.ascent + laid.drawing.descent) * lift.formula_size(font.size),
                    (None, Some(picture)) => picture.height * font.size,
                    (None, None) => 0.0,
                };
                boxes.push((at, piece_width(piece, font, lift), height));
                for _ in piece.chars() {
                    letters.push(at);
                    index += 1;
                }
                continue;
            }
            // the room an inline element leaves before its content (`Font::before`): room of its own for parley, kept to the
            // text after it by joiners, and to the text before it but where a space parts them
            if font.before > 0.0 {
                if text.chars().next_back().is_some_and(|c| !c.is_whitespace()) {
                    text.push(JOINER);
                }
                boxes.push((text.len(), font.before, 0.0));
                text.push(OBJECT);
                text.push(JOINER);
            }
            for c in piece.chars() {
                if points.contains(&index) {
                    ours.push(text.len());
                    text.push(SOFT_HYPHEN);
                }
                if let Some(island) = islands.iter().find(|i| i.range.start < index && index < i.range.end) {
                    // in an island: a break where its rules allow one (a zero width space: UAX #14 breaks after it), else none
                    let before = chars.get(index - 1).copied().unwrap_or(' ');
                    if chars
                        .get(island.range.clone())
                        .is_some_and(|own| super::islands::breaks_in(island.kind, own, index - island.range.start))
                    {
                        text.push(BREAK);
                    } else if !(before.is_alphanumeric() && c.is_alphanumeric()) {
                        // a joiner only beside a mark (UAX #14 breaks nowhere between two letters or digits): one between
                        // letters would part the font's kerning and ligatures there
                        text.push(JOINER);
                    }
                } else if joined == Some(index)
                    || text.chars().next_back().is_some_and(|before| kept_together(before, c))
                {
                    text.push(JOINER);
                }
                letters.push(text.len());
                // `hyphens: none`: not even at the book's own soft hyphens (CSS Text 3 §5.4), each kept as a joiner
                if c == SOFT_HYPHEN && hyphens == crate::book::Hyphens::None {
                    text.push(JOINER);
                } else {
                    text.push(c);
                }
                index += 1;
            }
            // and after it (`Font::after`), kept to the text before it
            if font.after > 0.0 {
                text.push(JOINER);
                boxes.push((text.len(), font.after, 0.0));
                text.push(OBJECT);
                text.push(JOINER);
            }
        }
        placed.push(Placed {
            letters,
            end: text.len(),
            from,
        });
        if unit.space && u + 1 < units.len() {
            text.push(if unit.glue { NO_BREAK } else { ' ' });
        }
    }
    (text, placed, ours, boxes)
}

/// No place to break between a formula or a picture (an atomic inline, at its object replacement character) and a character of
/// UAX #14's classes GL, WJ or ZWJ beside it, the no-break space aside: CSS Text 3, 5.1, "there must be no soft wrap opportunity
/// between atomic inlines and adjacent characters belonging to the Unicode GL, WJ, or ZWJ line breaking classes". parley gives an
/// opportunity on both sides of every inline object (its `builder.rs`: "TODO: We may want to follow CSS atomic inline's break
/// behavior more closely") and this exception is not kept there; its override is (`set_line_break_override`, above the object's).
fn atomic_override(cx: parley::LineBreakContext) -> Option<bool> {
    // GL (no-break space left out), WJ and ZWJ, as UAX #14's data has them
    let glue = |c: char| {
        matches!(
            c,
            '\u{034F}' | '\u{035C}'
                ..='\u{0362}'
                    | '\u{0F08}'
                    | '\u{0F0C}'
                    | '\u{0F12}'
                    | '\u{0FD9}'
                    | '\u{0FDA}'
                    | '\u{180E}'
                    | '\u{2007}'
                    | '\u{2011}'
                    | '\u{202F}'
                    | '\u{2060}'
                    | '\u{FEFF}'
                    | '\u{200D}'
        )
    };
    ((cx.before == OBJECT && glue(cx.after)) || (glue(cx.before) && cx.after == OBJECT)).then_some(false)
}

/// A formula or a picture in a line (an atomic inline) kept with the hyphen, the punctuation and the brackets beside it, as UAX #14
/// keeps an ideograph with them (LB13, LB21 and their like): the core's own choice. CSS Text 3, 5.1, gives a place to break on
/// both sides of an atomic inline "for Web-compatibility", before a full stop too ("x" at a line's end and "-axis" on the next in
/// Little Book of Linear Algebra; t14's formulas as pictures, "y = 5" and ". Если"), but none next to a word joiner, which this
/// puts there (`atomic_override` keeps that). The segmenter parley breaks lines with is asked of the letters beside the object with
/// an ideograph between them; where it keeps them together, a word joiner is put beside the object.
fn atomic_joiners((text, mut placed, mut ours, mut boxes): Prepared) -> Prepared {
    use icu_segmenter::LineSegmenter;
    use icu_segmenter::options::LineBreakOptions;
    if boxes.is_empty() {
        return (text, placed, ours, boxes);
    }
    let segmenter = LineSegmenter::new_17_for_non_complex_scripts(LineBreakOptions::default());
    // the places a joiner goes, as offsets of the text as it is
    let mut joins: Vec<usize> = Vec::new();
    for &(at, _, _) in &boxes {
        let before = text[..at].chars().next_back();
        let after = text[at + OBJECT.len_utf8()..].chars().next();
        let mut probe = String::new();
        if let Some(c) = before {
            probe.push(c);
        }
        let ideograph = probe.len();
        probe.push('\u{4e00}');
        let behind = probe.len();
        if let Some(c) = after {
            probe.push(c);
        }
        let breaks: Vec<usize> = segmenter.segment_str(&probe).collect();
        // (a space beside it: a place to break as the text's own, no joiner wanted)
        if before.is_some_and(|c| c != OBJECT && !c.is_whitespace()) && !breaks.contains(&ideograph) {
            joins.push(at);
        }
        if after.is_some_and(|c| c != OBJECT && !c.is_whitespace()) && !breaks.contains(&behind) {
            joins.push(at + OBJECT.len_utf8());
        }
    }
    if joins.is_empty() {
        return (text, placed, ours, boxes);
    }
    joins.sort_unstable();
    joins.dedup();
    let shift = |x: usize| x + JOINER.len_utf8() * joins.partition_point(|&j| j <= x);
    let mut joined = String::with_capacity(text.len() + joins.len() * JOINER.len_utf8());
    let mut from = 0;
    for &j in &joins {
        joined.push_str(&text[from..j]);
        joined.push(JOINER);
        from = j;
    }
    joined.push_str(&text[from..]);
    for place in &mut placed {
        for letter in &mut place.letters {
            *letter = shift(*letter);
        }
        // a unit's end is where its last letter ends: a joiner put there (after a formula that ends it) is its own
        place.end = shift(place.end);
        place.from = shift(place.from);
    }
    for at in &mut ours {
        *at = shift(*at);
    }
    for (at, _, _) in &mut boxes {
        *at = shift(*at);
    }
    (joined, placed, ours, boxes)
}

/// The face, size, weight and slant of `font` given to parley over `range` (the default when `None`), in the faces `stack`.
fn push_font(
    builder: &mut parley::RangedBuilder<'_, ()>,
    font: &Font,
    stack: Option<&str>,
    range: Option<Range<usize>>,
) {
    let props = [
        StyleProperty::FontSize(font.size),
        StyleProperty::FontWeight(if font.bold {
            FontWeight::BOLD
        } else {
            FontWeight::NORMAL
        }),
        StyleProperty::FontStyle(if font.italic {
            FontStyle::Italic
        } else {
            FontStyle::Normal
        }),
        // CSS Text 3 §8.2, §8.3: after each letter, after each space
        StyleProperty::LetterSpacing(font.letter_spacing),
        StyleProperty::WordSpacing(font.word_spacing),
    ];
    for prop in props {
        match &range {
            Some(r) => builder.push(prop, r.clone()),
            None => builder.push_default(prop),
        }
    }
    if let Some(stack) = stack {
        let family = StyleProperty::FontFamily(FontFamily::Source(Cow::Owned(stack.to_string())));
        match range {
            Some(r) => builder.push(family, r),
            None => builder.push_default(family),
        }
    }
}

/// The lines of `layout` broken anew: line `i` as wide as `limits[i]`, else `first` for the first and `room` for the rest.
fn break_into(layout: &mut parley::Layout<()>, limits: &[f32], first: f32, room: f32, text: &str) -> Vec<LaidLine> {
    let mut breaker = layout.break_lines();
    // parley asserts that no line is wider than the layout: the layout is given no bound, each line its own
    breaker.state_mut().set_layout_max_advance(f32::INFINITY);
    let mut index = 0;
    loop {
        let limit = limits
            .get(index)
            .copied()
            .unwrap_or(if index == 0 { first } else { room });
        breaker.state_mut().set_line_max_advance(limit.max(0.0));
        if breaker.break_next().is_none() {
            break;
        }
        index += 1;
    }
    breaker.finish();
    layout
        .lines()
        .map(|line| {
            let range = line.text_range();
            let content_end = range.start + text[range.clone()].trim_end_matches(' ').len();
            let mut pieces = Vec::new();
            let mut runs = Vec::new();
            for item in line.items() {
                match item {
                    PositionedLayoutItem::GlyphRun(glyphs) => {
                        let run = glyphs.run();
                        runs.push(run.text_range().start);
                        let mut x = glyphs.offset();
                        for cluster in run.visual_clusters() {
                            pieces.push((cluster.text_range(), cluster.advance(), x));
                            x += cluster.advance();
                        }
                    }
                    PositionedLayoutItem::InlineBox(b) => {
                        let at = usize::try_from(b.id).unwrap_or(usize::MAX);
                        pieces.push((at..at + OBJECT.len_utf8(), b.width, b.x));
                    }
                }
            }
            let width = pieces
                .iter()
                .filter(|(r, _, _)| r.start < content_end)
                .map(|(_, w, _)| w)
                .sum();
            LaidLine {
                text: range.start..content_end,
                width,
                pieces,
                runs,
            }
        })
        .collect()
}

/// The first line that breaks a rule of the core's own, and the width it is to be broken at instead: a line ending at a soft hyphen
/// with no room for the hyphen (a hyphen narrower), or at one of the core's soft hyphens while the line would not be loose without
/// the head of its last word (just its words before that one).
#[allow(clippy::too_many_arguments)]
fn recheck(
    laid: &[LaidLine],
    limits: &[f32],
    (first, room): (f32, f32),
    text: &str,
    units: &[Unit],
    placed: &[Placed],
    ours: &[usize],
    space: f32,
) -> Option<(usize, f32)> {
    for (index, line) in laid.iter().enumerate() {
        let before = &text[..line.text.end];
        if !before.ends_with(SOFT_HYPHEN) || line.text.end >= text.len() {
            continue;
        }
        let limit = limits
            .get(index)
            .copied()
            .unwrap_or(if index == 0 { first } else { room });
        let hyphen_at = line.text.end - SOFT_HYPHEN.len_utf8();
        let unit = placed.partition_point(|p| p.end <= hyphen_at);
        let font = font_at(units.get(unit)?, placed.get(unit)?, hyphen_at)?;
        let hyphen = crate::measure::width("-", &font);
        if line.width + hyphen > limit + 0.01 {
            return Some((index, (limit - hyphen).max(0.0)));
        }
        if ours.contains(&hyphen_at) {
            // the line without the word: as wide as its pieces before the word, with as many spaces as units before it
            let start = placed[unit].start();
            let without: f32 = line
                .pieces
                .iter()
                .filter(|(r, _, _)| r.start >= line.text.start && r.start < start)
                .map(|(_, w, _)| w)
                .sum();
            let without = without - if start > line.text.start { space } else { 0.0 };
            let first_unit = placed.partition_point(|p| p.end <= line.text.start);
            let gaps = units[first_unit..unit].iter().filter(|u| u.space).count();
            let loose = gaps == 0 || (limit - without) / gaps as f32 > space * (HYPHENATE_WHEN - 1.0);
            if !loose {
                return Some((index, without + 0.01));
            }
        }
    }
    None
}

/// The font of the piece of `unit` that the byte `at` of the paragraph's text falls in.
fn font_at(unit: &Unit, placed: &Placed, at: usize) -> Option<Font> {
    let letter = placed.letters_before(at).saturating_sub(1);
    let mut seen = 0;
    for (piece, font, _) in &unit.pieces {
        seen += piece.chars().count();
        if letter < seen {
            return Some(font.clone());
        }
    }
    unit.pieces.last().map(|(_, f, _)| f.clone())
}

/// The lines parley broke, as units: each unit whole on its line, or its part there (`part_of`).
fn units_of_lines(units: &[Unit], placed: &[Placed], laid: &[LaidLine], text: &str) -> Vec<Vec<Unit>> {
    let mut out = Vec::with_capacity(laid.len());
    for line in laid {
        let mut on_line = Vec::new();
        let first = placed.partition_point(|p| p.end <= line.text.start);
        for (unit, place) in units.iter().zip(placed).skip(first) {
            if place.start() >= line.text.end {
                break;
            }
            let from = place.letters_before(line.text.start);
            let to = place.letters_before(line.text.end);
            if from >= to {
                continue;
            }
            let hyphen = to < place.letters.len() && text[..line.text.end].ends_with(SOFT_HYPHEN);
            let own: Vec<&(Range<usize>, f32, f32)> = line
                .pieces
                .iter()
                .filter(|(r, _, _)| {
                    r.start >= place.from.min(place.start()).max(line.text.start)
                        && r.start < place.end.min(line.text.end)
                })
                .collect();
            let width = own.iter().map(|(_, w, _)| w).sum::<f32>();
            // its place on the line: that of its first letter (a word of one direction may end with a mark the paragraph's direction
            // puts at the other end of a run, "on," closing a paragraph written right to left: the word's place is its letters')
            let first = own.iter().min_by_key(|(r, _, _)| r.start);
            let at = first.map_or(f32::INFINITY, |(_, w, x)| x + w / 2.0);
            let cuts: Vec<usize> = line
                .runs
                .iter()
                .filter(|&&r| r > place.start() && r < place.end)
                .map(|&r| place.letters_before(r))
                .collect();
            let mut part = part_of(unit, from, to, hyphen, width, &cuts);
            part.at = if at.is_finite() { at } else { 0.0 };
            // its left edge, when parley put its pieces side by side; none when it set them apart (a word of a line of both
            // directions whose mark goes to the other end of a run: such a line is put as the core puts it, `visual_places`)
            let low = own.iter().map(|(_, _, x)| *x).fold(f32::INFINITY, f32::min);
            let high = own.iter().map(|(_, w, x)| x + w).fold(f32::NEG_INFINITY, f32::max);
            part.left = (low.is_finite() && (high - low - width).abs() < 0.5).then_some(low);
            on_line.push(part);
        }
        out.push(on_line);
    }
    out
}

/// Letters `from..to` of `unit` as a unit of a line, `width` points wide as parley measured them: its pieces cut also before the
/// letters `cuts` (where parley's runs part), a hyphen drawn after it when `hyphen` (and counted in its width), a head when it ends
/// before the unit does, a tail when it starts after (the whole word kept for the search and the text of the page).
fn part_of(unit: &Unit, from: usize, to: usize, hyphen: bool, width: f32, cuts: &[usize]) -> Unit {
    let total = unit.text().chars().count();
    let whole = from == 0 && to >= total;
    let mut pieces: Vec<(String, Font, Lift)> = Vec::new();
    let mut seen = 0;
    for (piece, font, lift) in &unit.pieces {
        let count = piece.chars().count();
        if lift.is_object() {
            // a formula is never cut: it goes with the part its first letter is in
            if seen >= from && seen < to.max(from + 1) {
                pieces.push((piece.clone(), font.clone(), lift.clone()));
            }
            seen += count;
            continue;
        }
        let mut current = String::new();
        for (i, c) in piece.chars().enumerate() {
            let at = seen + i;
            if at < from || at >= to {
                continue;
            }
            if cuts.contains(&at) && !current.is_empty() {
                pieces.push((std::mem::take(&mut current), font.clone(), lift.clone()));
            }
            current.push(c);
        }
        if !current.is_empty() {
            pieces.push((current, font.clone(), lift.clone()));
        }
        seen += count;
    }
    let mut width = width;
    if hyphen
        && let Some((text, font, _)) = pieces.last_mut()
        && !text.ends_with('-')
    {
        width += crate::measure::width("-", font);
        text.push('-');
    }
    if whole {
        return Unit {
            pieces,
            width,
            space: unit.space,
            whole: unit.whole.clone(),
            head: unit.head,
            tail: unit.tail,
            more: unit.more,
            glue: unit.glue,
            at: 0.0,
            left: None,
        };
    }
    let ends = to >= total;
    Unit {
        pieces,
        width,
        space: ends && unit.space,
        whole: Some(unit.word()),
        head: !ends || unit.head,
        tail: from > 0 || unit.tail,
        more: unit.more,
        glue: ends && unit.glue,
        at: 0.0,
        left: None,
    }
}

#[cfg(test)]
#[allow(clippy::expect_used)] // a test that cannot make its fixture should stop at once
mod tests {
    use super::*;
    use crate::book::{Span, Style};

    fn units(text: &str) -> Vec<Unit> {
        let spans = [Span {
            text: text.to_string(),
            ..Span::default()
        }];
        crate::inline::units_unmeasured(&spans, &Style::body())
    }

    fn texts(lines: &[Vec<Unit>]) -> Vec<String> {
        lines
            .iter()
            .map(|l| l.iter().map(Unit::text).collect::<Vec<_>>().join(" "))
            .collect()
    }

    fn base() -> Font {
        crate::inline::font_of(&Span::default(), &Style::body())
    }

    #[test]
    fn an_address_wider_than_its_line_is_broken_after_a_slash_and_kept_one_word() {
        let all = units("see https://github.com/libgit2/libgit2/blob/development/PROJECTS.md now");
        let space = crate::measure::width(" ", &base());
        let Some(lines) = lines(
            &all,
            (120.0, 120.0),
            &How {
                justify: false,
                ..How::default()
            },
            space,
            &base(),
        ) else {
            return; // no face installed: the core's own breaker lays it out
        };
        let shown = texts(&lines);
        assert!(lines.len() > 2, "{shown:?}");
        // the address is one word, its parts on several lines, each a tail of it after the first
        let parts: Vec<&Unit> = lines
            .iter()
            .flatten()
            .filter(|u| u.word().starts_with("https:"))
            .collect();
        assert!(parts.len() > 1, "{shown:?}");
        assert!(parts[1..].iter().all(|u| u.tail), "{shown:?}");
        assert!(parts.iter().all(|u| u.word().ends_with("PROJECTS.md")));
        for line in &lines {
            let width: f32 = line.iter().map(|u| u.width).sum();
            assert!(width <= 120.0 + space * line.len() as f32, "{shown:?}");
        }
    }

    /// An address in justified text (an island, `islands`): broken only at Chicago's places, with no hyphen added and none of its
    /// words hyphenated by the language, the pieces making the address again
    #[test]
    fn an_address_breaks_only_at_chicagos_places_and_with_no_hyphen() {
        let address = "https://www.example-library.org/collections/manuscripts?author=dickens&title=bleakhouse";
        let all = units(&format!("Read it at {address} today"));
        let space = crate::measure::width(" ", &base());
        let Some(lines) = lines(
            &all,
            (90.0, 90.0),
            &How {
                justify: true,
                lang: Some("en"),
                ..How::default()
            },
            space,
            &base(),
        ) else {
            return; // no face installed
        };
        let shown = texts(&lines);
        let parts: Vec<String> = lines
            .iter()
            .flatten()
            .filter(|u| u.word() == address)
            .map(Unit::text)
            .collect();
        assert!(parts.len() > 2, "{shown:?}");
        assert_eq!(parts.concat(), address, "{shown:?}");
        for pair in parts.windows(2) {
            let (end, start) = (
                pair[0].chars().last().unwrap_or(' '),
                pair[1].chars().next().unwrap_or(' '),
            );
            assert!(
                super::super::islands::breaks_between(end, start, pair[0].chars().rev().nth(1)),
                "{:?} | {:?} in {shown:?}",
                pair[0],
                pair[1]
            );
        }
    }

    /// A path in justified text breaks only before its slashes and an option never inside, neither hyphenated (islands)
    #[test]
    fn a_path_breaks_before_its_slashes_and_an_option_not_at_all() {
        let path = "/home/schacon/projects/simplegit/lib/simplegit.rb";
        let option = "--recurse-submodules";
        let all = units(&format!("Edit {path} and run with {option} afterwards"));
        let space = crate::measure::width(" ", &base());
        let Some(lines) = lines(
            &all,
            (120.0, 120.0),
            &How {
                justify: true,
                lang: Some("en"),
                ..How::default()
            },
            space,
            &base(),
        ) else {
            return; // no face installed
        };
        let shown = texts(&lines);
        let parts: Vec<String> = lines
            .iter()
            .flatten()
            .filter(|u| u.word() == path)
            .map(Unit::text)
            .collect();
        assert!(parts.len() > 1, "{shown:?}");
        assert_eq!(parts.concat(), path, "{shown:?}");
        assert!(parts[1..].iter().all(|p| p.starts_with('/')), "{shown:?}");
        let whole: Vec<&Unit> = lines.iter().flatten().filter(|u| u.word() == option).collect();
        assert_eq!(whole.len(), 1, "{shown:?}");
        assert_eq!(whole[0].text(), option, "{shown:?}");
    }

    /// Where parley lets `text` be broken, as the core gives it text (the base font, a line of no width: a line ends at each place
    /// a line may end); `None` with no face installed.
    fn breaks_of(text: &str) -> Option<Vec<usize>> {
        fonts::with_shaper(|shaper| {
            let base = base();
            let stack = shaper.stack_for(" ", &base)?;
            let mut builder = shaper.layout.ranged_builder(&mut shaper.fonts, text, 1.0, false);
            push_font(&mut builder, &base, Some(&stack), None);
            let mut layout = builder.build(text);
            layout.break_all_lines(Some(0.0));
            Some(
                layout
                    .lines()
                    .map(|l| l.text_range().end)
                    .filter(|&end| end < text.len())
                    .collect(),
            )
        })
    }

    /// parley breaks lines by Unicode 17's rules (vendor/parley_engine): a word-initial hyphen is kept with its word even with no
    /// joiner of the core's (LB20a), and a space before an ideographic space is a place to break (LB18 of Unicode 17)
    #[test]
    fn parley_breaks_lines_by_unicode_17s_rules() {
        let Some(breaks) = breaks_of("use -v here") else {
            return; // no face installed
        };
        // after "use " and after "-v ", not after the hyphen (the rules of Unicode 15.1 broke there)
        assert_eq!(breaks, vec![4, 7]);
    }

    /// Unicode's own test of line breaking (UAX #14's LineBreakTest.txt of Unicode 18, kept outside the repository, in
    /// `C:\peekel-testbooks\unicode` (`/mnt/c/...` in WSL), or where `PEEKEL_UNICODE_TESTS` says; skipped when it is not there):
    /// each case through the segmenter parley breaks lines with, set as parley sets it (`LineBreakOptions` left as they are:
    /// strict, CSS's `line-break: auto`), against the standard. parley takes its places as they are (`breaks_of` cannot show them:
    /// a line of no width hangs its spaces, as CSS says). The cases that differ are named here, each with its rule.
    #[test]
    fn lines_break_where_unicodes_own_test_says() {
        use icu_segmenter::LineSegmenter;
        use icu_segmenter::options::LineBreakOptions;
        let folder = std::env::var("PEEKEL_UNICODE_TESTS").unwrap_or_else(|_| {
            if cfg!(windows) {
                "C:/peekel-testbooks/unicode".into()
            } else {
                "/mnt/c/peekel-testbooks/unicode".into()
            }
        });
        let Ok(data) = std::fs::read_to_string(format!("{folder}/LineBreakTest.txt")) else {
            return;
        };
        let segmenter = LineSegmenter::new_17_for_non_complex_scripts(LineBreakOptions::default());
        let mut cases = 0;
        let mut differ: Vec<String> = Vec::new();
        for (number, line) in data.lines().enumerate() {
            let (case, comment) = line.split_once('#').unwrap_or((line, ""));
            if case.trim().is_empty() {
                continue;
            }
            let mut text = String::new();
            let mut want = Vec::new();
            for token in case.split_whitespace() {
                match token {
                    "÷" => want.push(text.len()),
                    "×" => {}
                    hex => text.push(
                        u32::from_str_radix(hex, 16)
                            .ok()
                            .and_then(char::from_u32)
                            .expect("a code point"),
                    ),
                }
            }
            want.retain(|&at| at > 0);
            cases += 1;
            let got: Vec<usize> = segmenter.segment_str(&text).filter(|&at| at > 0).collect();
            if got != want {
                differ.push(format!("{}\t{case}\tgot {got:?} want {want:?}\t#{comment}", number + 1));
            }
        }
        assert!(cases > 19_000, "{cases}");
        if let Ok(out) = std::env::var("PEEKEL_UNICODE_DIFFER") {
            let _ = std::fs::write(out, differ.join("\n"));
        }
        // the cases ICU breaks otherwise than Unicode 18 says, by their line in the file (each one a place ICU lets a line end and
        // the standard does not), and why; a case that differs and is not named here, or one named that no longer differs (ICU
        // keeping a newer rule: take the name out), fails
        // Thai and Myanmar letters with their marks (`SA`): a line of them is broken by a dictionary, which the core leaves out
        // (`complex-scripts`, 3.1 MB); they differ from Unicode 17's own test too
        const COMPLEX: [usize; 10] = [14589, 14591, 14593, 14863, 14865, 14869, 14871, 15141, 15143, 15145];
        // rules of Unicode 18, newer than ICU 2.4's of Unicode 17: LB12a (a no-break character after an ideographic space or a
        // tab), LB20a with a soft hyphen at the start of a word, the middle dot `·` of Chinese text (LB15), and three of the
        // sentences the test ends with
        const NEWER: [usize; 30] = [
            2599, 2601, 2603, 2605, 2875, 2877, 2879, 2881, 7203, 7205, 7207, 7209, 7215, 7217, 7219, 7221, 7223, 7225,
            7311, 7313, 7419, 7421, 7443, 7445, 7447, 7449, 19353, 19364, 19366, 19368,
        ];
        let named: Vec<usize> = COMPLEX.iter().chain(&NEWER).copied().collect();
        let found: Vec<usize> = differ
            .iter()
            .filter_map(|d| d.split('\t').next().and_then(|n| n.parse().ok()))
            .collect();
        let unnamed: Vec<&String> = differ
            .iter()
            .filter(|d| {
                d.split('\t')
                    .next()
                    .and_then(|n| n.parse().ok())
                    .is_none_or(|n: usize| !named.contains(&n))
            })
            .collect();
        assert!(
            unnamed.is_empty(),
            "{} of {cases} differ and are not named: {unnamed:#?}",
            unnamed.len()
        );
        let gone: Vec<&usize> = named.iter().filter(|n| !found.contains(n)).collect();
        assert!(gone.is_empty(), "named, and broken as the standard says now: {gone:?}");
    }

    /// Unicode's own test of the bidirectional algorithm (UAX #9's BidiCharacterTest.txt of Unicode 18, beside the test of line
    /// breaking, skipped where it is not there): each case's levels as parley's analyzer resolves them, the paragraph's level too,
    /// against the standard. All 91,707 cases agree (15 December 2026); a case that does not, fails.
    #[test]
    fn letters_are_ordered_as_unicodes_own_test_of_bidi_says() {
        use parley_engine::{Analysis, AnalysisDataSources, AnalysisOptions, Analyzer, BaseDirection};
        let folder = std::env::var("PEEKEL_UNICODE_TESTS").unwrap_or_else(|_| {
            if cfg!(windows) {
                "C:/peekel-testbooks/unicode".into()
            } else {
                "/mnt/c/peekel-testbooks/unicode".into()
            }
        });
        let Ok(data) = std::fs::read_to_string(format!("{folder}/BidiCharacterTest.txt")) else {
            return;
        };
        let (mut analyzer, mut analysis, sources) = (Analyzer::new(), Analysis::new(), AnalysisDataSources::new(None));
        let (mut cases, mut differ) = (0, Vec::new());
        for (number, line) in data.lines().enumerate() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let fields: Vec<&str> = line.split(';').collect();
            if fields.len() < 5 {
                continue;
            }
            let text: String = fields[0]
                .split_whitespace()
                .map(|h| {
                    u32::from_str_radix(h, 16)
                        .ok()
                        .and_then(char::from_u32)
                        .expect("a code point")
                })
                .collect();
            let base_direction = match fields[1] {
                "0" => BaseDirection::Ltr,
                "1" => BaseDirection::Rtl,
                _ => BaseDirection::Auto,
            };
            let paragraph: u8 = fields[2].parse().expect("a level");
            let want: Vec<Option<u8>> = fields[3].split_whitespace().map(|l| l.parse().ok()).collect();
            analyzer.analyze(
                &text,
                &AnalysisOptions {
                    base_direction,
                    ..Default::default()
                },
                &mut analysis,
                &sources,
            );
            cases += 1;
            // no levels: no character of the text needs them, all at the paragraph's
            let got: Vec<u8> = if analysis.bidi_levels().is_empty() {
                vec![analysis.paragraph_level().to_u8(); text.chars().count()]
            } else {
                analysis.bidi_levels().iter().map(|l| l.to_u8()).collect()
            };
            let same = analysis.paragraph_level().to_u8() == paragraph
                && got.len() == want.len()
                && want.iter().zip(&got).all(|(w, g)| w.is_none_or(|w| w == *g));
            if !same {
                differ.push(number + 1);
            }
        }
        assert!(cases > 90_000, "{cases}");
        assert!(
            differ.is_empty(),
            "{} of {cases} differ, the first at lines {:?}",
            differ.len(),
            &differ[..differ.len().min(10)]
        );
    }

    #[test]
    fn a_formula_stays_with_a_hyphen_and_punctuation_beside_it_as_an_ideograph_does() {
        // the text as `text_of` makes it, a formula (an object replacement character) at byte `at`
        let joined = |text: &str| -> String {
            let at = text.find(OBJECT).expect("a formula");
            let placed = vec![Placed {
                letters: (0..text.len()).filter(|&i| text.is_char_boundary(i)).collect(),
                end: text.len(),
                from: 0,
            }];
            let (text, placed, _, boxes) =
                atomic_joiners((text.to_string(), placed, Vec::new(), vec![(at, 10.0, 10.0)]));
            // the box still at the formula, every letter still at its letter
            assert!(text[boxes[0].0..].starts_with(OBJECT), "{text:?}");
            assert!(
                placed[0]
                    .letters
                    .iter()
                    .all(|&l| text.is_char_boundary(l) && !text[l..].starts_with(JOINER))
            );
            text.replace(JOINER, "+")
        };
        // "x-axis": the hyphen kept with the formula, a break after it as after "x-" in text
        assert_eq!(joined("along the \u{fffc}-axis"), "along the \u{fffc}+-axis");
        // in brackets and before a comma or a full stop: kept with them
        assert_eq!(joined("(\u{fffc}), so"), "(+\u{fffc}+), so");
        assert_eq!(joined("is \u{fffc}."), "is \u{fffc}+.");
        // between spaces, or before a letter: as it was (a break there is the text's)
        assert_eq!(joined("the \u{fffc} axis"), "the \u{fffc} axis");
    }

    /// A slash and a digit kept together in prose (Wikisource's "(1837).pdf/102"); a formula and code by their islands (`π/2`, `${`)
    #[test]
    fn a_slash_before_a_digit_and_a_formula_and_code_are_kept_whole() {
        assert!(kept_together('/', '2'));
        assert!(!kept_together('/', 'e') && !kept_together('$', '{') && !kept_together('a', '{'));
        let space = crate::measure::width(" ", &base());
        // each case: the words, and the last one, which a line with room for the rest and the head of it must take whole
        for (text, head) in [
            ("in the range −π/2", "−π/"),
            ("console.log(`Grade: ${studentGrade}`);", "${"),
            ("Евгений Онегин (1837).pdf/102", "(1837).pdf/"),
        ] {
            let all = units(text);
            let words = all.len();
            let last = all.last().map(Unit::text).expect("a word");
            let at = text.rfind(' ').expect("a space") + 1 + head.len();
            let room = crate::measure::width(&text[..at], &base()) + 1.0;
            let Some(lines) = lines(&all, (room, room), &How::default(), space, &base()) else {
                return; // no face installed
            };
            let shown = texts(&lines);
            assert_eq!(lines.len(), 2, "{shown:?}");
            assert_eq!(lines[0].len(), words - 1, "{shown:?}");
            assert_eq!(lines[1][0].text(), last, "{shown:?}");
        }
    }

    #[test]
    fn a_picture_in_a_line_stays_with_the_full_stop_after_it() {
        let picture = Span {
            text: "\u{fffc}".to_string(),
            picture: Some(std::sync::Arc::new(crate::book::InlinePicture {
                image: None,
                width: 2.0,
                height: 0.8,
                rise: 0.0,
                unaligned: false,
                ink: None,
            })),
            ..Span::default()
        };
        let plain = |t: &str| Span {
            text: t.to_string(),
            ..Span::default()
        };
        let spans = vec![plain("words before it then "), picture, plain(". After")];
        let all = crate::inline::units_unmeasured(&spans, &Style::body());
        let space = crate::measure::width(" ", &base());
        let text: String = spans.iter().map(|s| s.text.as_str()).collect();
        // room for the words before it and the picture, not for the full stop
        let head = crate::measure::width("words before it then ", &base()) + 2.0 * base().size;
        for room in [head + 1.0, head + 3.0, head + 6.0] {
            let Some(lines) = lines(&all, (room, room), &How::default(), space, &base()) else {
                return;
            };
            let shown = texts(&lines);
            assert!(!shown.iter().any(|l| l.starts_with('.')), "{room} {shown:?} {text:?}");
        }
    }

    /// `hyphens: none` (Standard Ebooks' headings, 46 declarations in the set): no word broken with a hyphen, not at the book's own
    /// soft hyphens either; `manual`: at the book's soft hyphens only; the core's default hyphenates by the language
    #[test]
    fn a_paragraph_whose_book_says_hyphens_none_is_not_hyphenated() {
        let all = units(
            "the extraordinarily incomprehensible circumstances of uncharacteristically dis\u{ad}organised gentlemen",
        );
        let space = crate::measure::width(" ", &base());
        let heads = |hyphens: crate::book::Hyphens| -> Option<usize> {
            let lines = lines(
                &all,
                (150.0, 150.0),
                &How {
                    justify: true,
                    lang: Some("en"),
                    hyphens,
                    ..How::default()
                },
                space,
                &base(),
            )?;
            Some(lines.iter().filter(|l| l.last().is_some_and(|u| u.head)).count())
        };
        let Some(auto) = heads(crate::book::Hyphens::Auto) else {
            return; // no face installed
        };
        assert!(auto > 0, "the core's default hyphenates");
        assert_eq!(heads(crate::book::Hyphens::None), Some(0));
        assert!(heads(crate::book::Hyphens::Manual).is_some_and(|m| m <= 1 && m < auto));
    }

    #[test]
    fn a_word_that_begins_with_hyphens_is_not_broken_after_them() {
        // UAX #14 LB20a: no break after a word-initial hyphen; and after a run of them (`--date`), the core's own choice
        assert_eq!(word_initial("-v"), Some(1));
        assert_eq!(word_initial("--date=option"), Some(2));
        assert_eq!(word_initial("\u{2010}date"), Some(1));
        assert_eq!(word_initial("-5"), None);
        assert_eq!(word_initial("-"), None);
        assert_eq!(word_initial("well-known"), None);
        let space = crate::measure::width(" ", &base());
        for text in ["задать опцией --date=option", "use the option -verbose"] {
            let all = units(text);
            let words = all.len();
            let last = all.last().map(Unit::text).expect("a word");
            // a line with room for the words before the last and its hyphens, not for the whole of it
            let hyphens = text.rfind(' ').expect("a space") + 1 + word_initial(&last).expect("hyphens");
            let room = crate::measure::width(&text[..hyphens], &base()) + 1.0;
            let Some(lines) = lines(&all, (room, room), &How::default(), space, &base()) else {
                return; // no face installed
            };
            let shown = texts(&lines);
            assert_eq!(lines.len(), 2, "{shown:?}");
            assert_eq!(lines[0].len(), words - 1, "{shown:?}");
            assert_eq!(lines[1][0].text(), last, "{shown:?}");
            // the joiner draws nothing: the word as wide as it is measured alone
            let alone = crate::measure::width(&last, &base());
            assert!((lines[1][0].width - alone).abs() < 0.5, "{} {alone}", lines[1][0].width);
        }
    }

    #[test]
    fn a_soft_hyphen_of_the_book_is_a_place_to_break_with_a_hyphen_drawn() {
        let all = units("aaaa bbbb cccc dddd extra\u{ad}ordinarily");
        let space = crate::measure::width(" ", &base());
        let room = crate::measure::width("aaaa bbbb cccc dddd extra-", &base()) + 1.0;
        let Some(lines) = lines(
            &all,
            (room, room),
            &How {
                justify: false,
                ..How::default()
            },
            space,
            &base(),
        ) else {
            return;
        };
        let shown = texts(&lines);
        assert_eq!(lines.len(), 2, "{shown:?}");
        let head = lines[0].last().expect("a head");
        assert!(head.head && head.text().ends_with('-'), "{shown:?}");
        assert!(lines[1][0].tail, "{shown:?}");
        assert_eq!(lines[1][0].word(), "extra\u{ad}ordinarily");
    }

    #[test]
    fn a_justified_russian_line_takes_a_hyphen_only_when_it_would_be_loose() {
        let text = "Дорожные размышления мои были не очень приятны. Проигрыш мой, по тогдашним ценам, был немаловажен.";
        let all = units(text);
        let space = crate::measure::width(" ", &base());
        let Some(lines) = lines(
            &all,
            (300.0, 300.0),
            &How {
                justify: true,
                ..How::default()
            },
            space,
            &base(),
        ) else {
            return;
        };
        let shown = texts(&lines);
        // every word kept, in order
        let words: Vec<String> = lines.iter().flatten().filter(|u| !u.tail).map(Unit::word).collect();
        assert_eq!(words.len(), all.len(), "{shown:?}");
        for line in &lines[..lines.len() - 1] {
            let natural: f32 = line.iter().map(|u| u.width).sum::<f32>() + space * (line.len() - 1) as f32;
            assert!(natural <= 300.0 + 0.01, "{shown:?}");
            // a line ending with a hyphen would have been loose without the head
            if let Some(last) = line.last()
                && last.head
            {
                let without: f32 =
                    line[..line.len() - 1].iter().map(|u| u.width).sum::<f32>() + space * (line.len() - 2) as f32;
                let gaps = (line.len() - 2).max(1) as f32;
                assert!((300.0 - without) / gaps > space * (HYPHENATE_WHEN - 1.0), "{shown:?}");
            }
        }
    }

    /// A paragraph written right to left is drawn from the right, its first word rightmost; a run of Hebrew in one written left to
    /// right is drawn right to left within it, the words around it in their places; each word keeps its number in the book's count.
    #[test]
    fn words_are_drawn_in_the_order_of_their_direction_and_keep_their_numbers() {
        use crate::book::{Block, lay_out};
        let words_of = |text: &str, rtl: bool| {
            let style = Style {
                rtl,
                align: if rtl {
                    crate::book::Align::Right
                } else {
                    crate::book::Align::Left
                },
                ..Style::body()
            };
            let blocks = [Block::Paragraph {
                spans: vec![Span {
                    text: text.to_string(),
                    ..Span::default()
                }],
                style,
            }];
            let laid = lay_out(&blocks, usize::MAX);
            let page = &laid.pages[0];
            page.words
                .iter()
                .zip(&page.numbers)
                .map(|(w, n)| (w.text.clone(), w.rect.left, *n))
                .collect::<Vec<_>>()
        };
        // right to left: the words in the order of the text, each further left than the one before
        let hebrew = words_of("אחת שתיים שלוש", true);
        assert_eq!(
            hebrew.iter().map(|w| w.2).collect::<Vec<_>>(),
            [Some(0), Some(1), Some(2)]
        );
        assert!(hebrew.windows(2).all(|w| w[0].1 > w[1].1), "{hebrew:?}");
        // left to right with a run of Hebrew: "a" first, the Hebrew words right to left after it, "b" last
        let mixed = words_of("a אחת שתיים b", false);
        let x = |t: &str| mixed.iter().find(|w| w.0 == t).map(|w| w.1).unwrap_or_default();
        assert!(
            x("a") < x("שתיים") && x("שתיים") < x("אחת") && x("אחת") < x("b"),
            "{mixed:?}"
        );
        assert_eq!(
            mixed.iter().map(|w| w.2).collect::<Vec<_>>(),
            [Some(0), Some(1), Some(2), Some(3)]
        );
    }
}
