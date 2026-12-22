//! The inline formatting context: a paragraph's text made into lines. Its spans cut at white space into units (a word in its
//! fonts, measured as it is drawn: `measure`), a word too wide for a line cut, a formula made smaller to fit, and the units put on
//! lines as many as fit, those a no-break space joins kept together, a Russian word broken with a hyphen (`hyphen`) when a justified
//! line would be loose. The block layout (`book::Builder::paragraph_of`) asks for the lines and places them one by one, so that a
//! page may end between any two. `docs/internal/layout.md`, step 4: parley is to break the lines behind this module.

use std::sync::Arc;

pub(crate) mod fonts;
pub(crate) mod islands;
pub(crate) mod lines;

use crate::book::{Block, Link, MONO, SANS, SERIF, SIZE, Span, Style, TABLE_BAR, link_colour};
use crate::measure::width;
use crate::page::Font;

/// A word that does not fit is broken (`hyphen`) when, without it, the spaces of the line would grow to more than this many times
/// their width.
pub(crate) const HYPHENATE_WHEN: f32 = 1.4;

/// How far a piece of text is lifted from the line (`by`: 1 up, a note's number, a superscript; -1 down, a subscript; 0 not), and
/// the formula it draws in the place of its text, with the factor it is made smaller by to fit its line (`fit_formulas`; 0, the
/// default: its own size; a plain `f32`, not an `Option`, keeps the struct small, and a book has millions of pieces), and the link
/// it is the text of (`Span::link`).
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct Lift {
    pub(crate) by: i8,
    pub(crate) formula: Option<Arc<crate::math::Laid>>,
    pub(crate) picture: Option<Arc<crate::book::InlinePicture>>,
    pub(crate) fit: f32,
    pub(crate) link: Option<Arc<Link>>,
    /// Not drawn (`Span::hidden`).
    pub(crate) hidden: bool,
}

impl Lift {
    /// Whether it draws an object in the place of its text (a formula, a picture): one piece of its line, never broken or cut, set
    /// apart from the text's faces.
    pub(crate) fn is_object(&self) -> bool {
        self.formula.is_some() || self.picture.is_some()
    }

    /// What its formula's size is multiplied by: 1, or less when it was made smaller to fit its line.
    pub(crate) fn fit(&self) -> f32 {
        if self.fit > 0.0 { self.fit } else { 1.0 }
    }

    /// The size, in points, its formula is drawn at in a font of `size` points.
    pub(crate) fn formula_size(&self, size: f32) -> f32 {
        size * self.fit()
    }
}

impl Span {
    pub(crate) fn lift(&self) -> Lift {
        let by = if self.raised {
            1
        } else if self.lowered {
            -1
        } else {
            0
        };
        Lift {
            by,
            formula: self.formula.clone(),
            picture: self.picture.clone(),
            fit: 0.0,
            link: self.link.clone(),
            hidden: self.hidden,
        }
    }
}

/// How far a piece is raised from the baseline of a line of text of `size` points.
pub(crate) fn lift_of(lift: &Lift, size: f32) -> f32 {
    match lift.by {
        1 => size * 0.35,
        -1 => -size * 0.12,
        _ => 0.0,
    }
}

/// How far the formulas of `line` reach above and below its baseline, in points (0 for a line with none).
pub(crate) fn formula_reach(line: &[Unit], size: f32, align: bool) -> (f32, f32) {
    let (mut above, mut below) = (0.0f32, 0.0f32);
    for (_, font, lift) in line.iter().flat_map(|u| &u.pieces) {
        if let Some(laid) = &lift.formula {
            let raised = lift_of(lift, size);
            let drawn = lift.formula_size(font.size);
            above = above.max(laid.drawing.ascent * drawn + raised);
            below = below.max(laid.drawing.descent * drawn - raised);
        }
        if let Some(picture) = &lift.picture {
            // its bottom its rise above the baseline (on it, by default)
            let raised = lift_of(lift, size) + picture.rise_now(align) * font.size;
            above = above.max(picture.height * font.size + raised);
            below = below.max(-raised);
        }
    }
    (above, below)
}

/// The width of a piece of a line: its text in its font, or its formula at the size it is drawn at.
pub(crate) fn piece_width(text: &str, font: &Font, lift: &Lift) -> f32 {
    // a formula's or a picture's with the room an inline element leaves beside it (`Font::before`, `after`), as a text's
    // (`measure::width`) holds it
    match (&lift.formula, &lift.picture) {
        (Some(laid), _) => laid.drawing.width * lift.formula_size(font.size) + font.before + font.after,
        (None, Some(picture)) => picture.width * font.size + font.before + font.after,
        (None, None) => width(text, font),
    }
}

/// A unit of a line that is not broken: the pieces of a word in their fonts (`emphasis` and the comma after it), its width, and
/// whether a space follows it. A word broken at the end of a line is two units: the head (with the hyphen drawn) and the tail on
/// the next line; both know the whole word, for the search and the text of the page.
#[derive(Default, Clone)]
pub(crate) struct Unit {
    pub(crate) pieces: Vec<(String, Font, Lift)>,
    pub(crate) width: f32,
    pub(crate) space: bool,
    /// The whole word, when this is a part of one broken at a line's end.
    pub(crate) whole: Option<String>,
    /// The part of a broken word that ends a line.
    pub(crate) head: bool,
    /// The part of a broken word that starts a line.
    pub(crate) tail: bool,
    /// A later piece of a unit wider than the line, cut where the line ends (`units_of`): not a word of its own in the count of words,
    /// so that the count is that of the text (`words_in`) and not of the width of a line.
    pub(crate) more: bool,
    /// The space after it is one a line does not break at (a no-break space, U+00A0 or U+202F: "1 000", "Mr. Smith", a French
    /// colon's space): it and the next unit stay on one line. Still two words in the count of words.
    pub(crate) glue: bool,
    /// Where parley put it on its line, from the line's left, in points (`lines::lines`): the order its line is drawn in, left to
    /// right, which Unicode's bidirectional algorithm gives (a word of Hebrew or Arabic, a paragraph written right to left); 0 from
    /// the core's own breaker.
    pub(crate) at: f32,
    /// Its left edge on its line as parley placed it, from the line's start, in points (`lines::lines`): where the core puts it
    /// (`book::Builder::paragraph_of`; docs/internal/layout.md, "One source of the words' places on a line"). `None` from the
    /// core's own breaker, for text with no face to shape it in.
    pub(crate) left: Option<f32>,
}

impl Unit {
    pub(crate) fn text(&self) -> String {
        self.pieces.iter().map(|(t, _, _)| t.as_str()).collect()
    }

    /// Whether all of it is hidden (`Span::hidden`): no word of the page.
    pub(crate) fn is_hidden(&self) -> bool {
        !self.pieces.is_empty() && self.pieces.iter().all(|(_, _, lift)| lift.hidden)
    }

    /// Whether this is the bar between the cells of a table's row set as a line (no word of the text).
    pub(crate) fn is_bar(&self) -> bool {
        self.more && self.whole.is_none() && self.pieces.len() == 1 && self.pieces[0].0 == TABLE_BAR
    }

    /// The word, whole if this is a part of one.
    pub(crate) fn word(&self) -> String {
        self.whole.clone().unwrap_or_else(|| self.text())
    }

    /// The unit broken before char `at` of its text: the head (a hyphen drawn after it, unless the break is after a hyphen of the
    /// word) and the tail.
    pub(crate) fn split(&self, at: usize) -> (Unit, Unit) {
        let mut head: Vec<(String, Font, Lift)> = Vec::new();
        let mut tail: Vec<(String, Font, Lift)> = Vec::new();
        let mut seen = 0;
        for (text, font, raised) in &self.pieces {
            let count = text.chars().count();
            if seen + count <= at {
                head.push((text.clone(), font.clone(), raised.clone()));
            } else if seen >= at {
                tail.push((text.clone(), font.clone(), raised.clone()));
            } else {
                let cut = at - seen;
                // the room before the piece stays with its head, the room after it with its tail
                let (mut first, mut rest) = (font.clone(), font.clone());
                first.after = 0.0;
                rest.before = 0.0;
                head.push((text.chars().take(cut).collect(), first, raised.clone()));
                tail.push((text.chars().skip(cut).collect(), rest, raised.clone()));
            }
            seen += count;
        }
        if let Some((text, _, _)) = head.last_mut()
            && !text.ends_with('-')
        {
            text.push('-');
        }
        let measure = |pieces: &[(String, Font, Lift)]| pieces.iter().map(|(t, f, l)| piece_width(t, f, l)).sum();
        let whole = Some(self.word());
        (
            Unit {
                width: measure(&head),
                pieces: head,
                space: false,
                whole: whole.clone(),
                head: true,
                tail: self.tail,
                more: self.more,
                glue: false,
                at: 0.0,
                left: None,
            },
            Unit {
                width: measure(&tail),
                pieces: tail,
                space: self.space,
                whole,
                head: self.head,
                tail: true,
                more: self.more,
                glue: self.glue,
                at: 0.0,
                left: None,
            },
        )
    }

    /// Whether a formula is among its pieces: such a unit is never broken or cut.
    pub(crate) fn has_formula(&self) -> bool {
        self.pieces.iter().any(|(_, _, lift)| lift.is_object())
    }

    /// The unit broken at the last place where its head fits in `room` points, if there is one (none in a unit with a formula).
    pub(crate) fn hyphenate(&self, room: f32) -> Option<(Unit, Unit)> {
        if self.has_formula() {
            return None;
        }
        // a table's cell: its language not known to the units yet (step 5)
        crate::hyphen::points(&self.text(), None)
            .into_iter()
            .rev()
            .map(|at| self.split(at))
            .find(|(head, _)| head.width <= room)
    }
}

/// The font of a span in a paragraph of this style.
pub(crate) fn font_of(span: &Span, style: &Style) -> Font {
    Font {
        before: 0.0,
        after: 0.0,
        size: SIZE * style.scale * span.scale.unwrap_or(1.0) * if span.raised || span.lowered { 0.72 } else { 1.0 },
        bold: style.bold || span.bold,
        // emphasis in an italic paragraph is upright
        italic: style.italic != span.italic,
        underline: span.underline,
        strike: span.strike,
        colour: match (&span.link, link_colour()) {
            (Some(_), Some(colour)) => colour,
            _ => span.colour.unwrap_or([0, 0, 0]),
        },
        family: Some({
            let kind = if span.mono {
                MONO
            } else if span.sans {
                SANS
            } else {
                SERIF
            };
            match &span.face {
                Some(face) => format!("{face}, {kind}"),
                None => kind.to_string(),
            }
        }),
        // the families of the book's list (`Span::face`) are made bold or slanted by hand when they have no such face; the core's not
        named: span.face.as_deref().map_or(0, |face| face.split(',').count()),
        letter_spacing: 0.0,
        word_spacing: 0.0,
    }
    .spaced(span)
}

impl Font {
    /// The font with the spacing of `span` (in its size: `Span::letter_spacing`) made points of its size.
    fn spaced(mut self, span: &Span) -> Font {
        self.letter_spacing = span.letter_spacing * self.size;
        self.word_spacing = span.word_spacing * self.size;
        self
    }
}

/// The size small capitals are drawn at, of the text's.
pub(crate) const SMALL_CAPS: f32 = 0.78;

/// The units of a paragraph: its text cut at white space, the pieces of different spans that touch kept together, each measured
/// (`measure`), a unit wider than `room` cut where the line ends (`cut_unit`). For the core's own breaker (a table's cells, a row
/// set as a line).
pub(crate) fn units_of(spans: &[Span], style: &Style, room: f32) -> Vec<Unit> {
    let units = units_made(spans, style, true);
    // a unit wider than the line (a long address) is cut where the line ends
    let mut out = Vec::with_capacity(units.len());
    for unit in units {
        cut_unit(unit, room, &mut out);
    }
    out
}

/// The units of a paragraph whose lines parley breaks (`lines::lines`): as `units_of` makes them, but not measured (parley measures
/// them as it shapes the paragraph) but for a unit with a formula, which is made to fit its line by its width (`fit_formulas`), and
/// none cut.
pub(crate) fn units_unmeasured(spans: &[Span], style: &Style) -> Vec<Unit> {
    units_made(spans, style, false)
}

/// The units of `units_of` and `units_unmeasured`, measured when `measure` (a unit with a formula always).
fn units_made(spans: &[Span], style: &Style, measure: bool) -> Vec<Unit> {
    let mut units: Vec<Unit> = Vec::new();
    let mut current: Vec<(String, Font, Lift)> = Vec::new();
    let finish = |current: &mut Vec<(String, Font, Lift)>, units: &mut Vec<Unit>, space: bool| {
        if current.is_empty() {
            if space && let Some(last) = units.last_mut() {
                last.space = true;
            }
            return;
        }
        let pieces = std::mem::take(current);
        let width = if measure || pieces.iter().any(|(_, _, l)| l.is_object()) {
            pieces.iter().map(|(t, f, l)| piece_width(t, f, l)).sum()
        } else {
            0.0
        };
        units.push(Unit {
            pieces,
            width,
            space,
            ..Unit::default()
        });
    };
    // the room an inline element leaves before its content, for the next piece of text (`Span::gap_before`), in points
    let mut pending = 0.0f32;
    let roomed = |mut font: Font, pending: &mut f32| {
        font.before += *pending;
        *pending = 0.0;
        font
    };
    for span in spans {
        let font = font_of(span, style);
        // where an inline element begins or ends: its room given to the piece of text after it, or before it
        if span.text.is_empty() && (span.gap_before > 0.0 || span.gap_after > 0.0) {
            pending += span.gap_before * font.size;
            let after = span.gap_after * font.size;
            if after > 0.0 {
                if let Some((_, f, _)) = current.last_mut() {
                    f.after += after;
                } else if let Some(unit) = units.last_mut()
                    && let Some((_, f, _)) = unit.pieces.last_mut()
                {
                    f.after += after;
                    if unit.width > 0.0 {
                        unit.width += after;
                    }
                }
            }
            continue;
        }
        // a formula: one piece, joined to the text it touches as the pieces of a word are
        if span.formula.is_some() || span.picture.is_some() {
            current.push((span.text.clone(), roomed(font, &mut pending), span.lift()));
            continue;
        }
        // small capitals: a small letter is drawn as a capital in a smaller font, so a word may be pieces of two fonts
        let small = Font {
            size: font.size * SMALL_CAPS,
            ..font.clone()
        };
        let mut piece = String::new();
        let mut piece_small = false;
        for c in span.text.chars() {
            // a figure space (U+2007) is a space of a digit's width that does not break: the indent of a line of code
            if c.is_whitespace() && c != '\u{2007}' {
                if !piece.is_empty() {
                    let f = if piece_small { &small } else { &font };
                    current.push((std::mem::take(&mut piece), roomed(f.clone(), &mut pending), span.lift()));
                }
                finish(&mut current, &mut units, true);
                // a no-break space: the word before it is glued to the next (`Unit::glue`), the count of words kept
                if matches!(c, '\u{a0}' | '\u{202f}')
                    && let Some(last) = units.last_mut()
                {
                    last.glue = true;
                }
            } else if !c.is_control() {
                let is_small = span.small_caps && c.is_lowercase();
                if is_small != piece_small && !piece.is_empty() {
                    let f = if piece_small { &small } else { &font };
                    current.push((std::mem::take(&mut piece), roomed(f.clone(), &mut pending), span.lift()));
                }
                piece_small = is_small;
                if is_small {
                    piece.extend(c.to_uppercase());
                } else {
                    piece.push(c);
                }
            }
        }
        if !piece.is_empty() {
            let f = if piece_small { small } else { font };
            current.push((piece, roomed(f, &mut pending), span.lift()));
        }
    }
    finish(&mut current, &mut units, false);
    units
}

/// A dash that two of make one longer dash (`——` in Japanese text, a dash of two ems): em dash, horizontal bar, two-em dash.
pub(crate) fn is_dash(c: char) -> bool {
    matches!(c, '\u{2014}' | '\u{2015}' | '\u{2E3A}')
}

/// The last letter of `part` taken off when it is a dash (`is_dash`), with its font, so that it starts the next line with the dash
/// after it.
pub(crate) fn carry_dash(part: &mut Vec<(String, Font, Lift)>) -> Option<(char, Font, Lift)> {
    let (text, font, raised) = part.last_mut()?;
    let dash = text.chars().last().filter(|c| is_dash(*c))?;
    text.pop();
    let taken = (dash, font.clone(), raised.clone());
    if text.is_empty() {
        part.pop();
    }
    Some(taken)
}

/// A unit holding a formula, wider than `room` points, made to fit it: its formulas drawn smaller, all by one factor (glyphs,
/// rules and gaps alike, their baseline kept), but never below `math::MIN_FIT_SCALE` of their size; the text that touches them
/// keeps its size. One still wider is drawn at that size and cut where its line ends (`Builder::put_line`). `math/docs/wide.md`.
pub(crate) fn fit_formulas(unit: &mut Unit, room: f32) {
    if unit.width <= room || !unit.has_formula() {
        return;
    }
    // a formula is measured to the end of its ink: room its box ends in (after a table's last cell) is let pass the edge
    let (mut formulas, mut text) = (0.0f32, 0.0f32);
    for (t, font, lift) in &unit.pieces {
        match &lift.formula {
            Some(laid) => formulas += laid.ink_right * lift.formula_size(font.size),
            None => text += piece_width(t, font, lift),
        }
    }
    if formulas <= 0.0 {
        return;
    }
    let scale = ((room - text) / formulas).clamp(crate::math::MIN_FIT_SCALE, 1.0);
    for (_, _, lift) in &mut unit.pieces {
        if lift.formula.is_some() {
            lift.fit = scale;
        }
    }
    unit.width = drawn_width(&unit.pieces);
}

/// `unit` as it is when it is no wider than `room`, else cut where `room` ends into pieces (the later ones not counted as words).
pub(crate) fn cut_unit(unit: Unit, room: f32, out: &mut Vec<Unit>) {
    // a formula is not cut into pieces: one wider than the line is made smaller (`fit_formulas`) and, still too wide, cut where
    // it is drawn
    if unit.width <= room || unit.has_formula() {
        out.push(unit);
        return;
    }
    let space = unit.space;
    // the first piece is what the unit was (a tail of a word broken before stays a tail, not a word of its own), the later ones
    // pieces of it; each knows the whole word
    let (tail, whole) = (unit.tail, Some(unit.word()));
    let mut part: Vec<(String, Font, Lift)> = Vec::new();
    let mut part_width = 0.0;
    let mut more = false;
    for (text, font, raised) in unit.pieces {
        for c in text.chars() {
            let w = width(&c.to_string(), &font);
            if part_width + w > room && part_width > 0.0 {
                // two dashes that make one long dash (Japanese ――) are not parted: the first goes to the next line with the second
                let carried = if is_dash(c) {
                    carry_dash(&mut part).map(|(dash, dash_font, dash_raised)| {
                        part_width -= width(&dash.to_string(), &dash_font);
                        (dash, dash_font, dash_raised)
                    })
                } else {
                    None
                };
                if !part.is_empty() {
                    let pieces = std::mem::take(&mut part);
                    out.push(Unit {
                        width: drawn_width(&pieces),
                        pieces,
                        more,
                        tail,
                        whole: whole.clone(),
                        ..Unit::default()
                    });
                    more = true;
                }
                part_width = 0.0;
                if let Some((dash, dash_font, dash_raised)) = carried {
                    part_width += width(&dash.to_string(), &dash_font);
                    part.push((dash.to_string(), dash_font, dash_raised));
                }
            }
            match part.last_mut() {
                Some((t, f, r)) if *f == font && *r == raised => t.push(c),
                _ => part.push((c.to_string(), font.clone(), raised.clone())),
            }
            part_width += w;
        }
    }
    if !part.is_empty() {
        out.push(Unit {
            width: drawn_width(&part),
            pieces: part,
            space,
            more,
            tail,
            whole,
            ..Unit::default()
        });
    }
}

/// The width of the pieces of a part of a unit as they are drawn: each piece whole (a piece whose face has not all its letters is
/// drawn whole in another face, `letters::face_for`, so its letters measured one by one may not add up to it).
pub(crate) fn drawn_width(pieces: &[(String, Font, Lift)]) -> f32 {
    pieces
        .iter()
        .map(|(text, font, lift)| piece_width(text, font, lift))
        .sum()
}

/// `units` broken into lines of `room` points (`first`, the room of the first line), `space` between units a space follows. A
/// justified paragraph (`justify`) breaks a word that does not fit when the line without it would be stretched much.
pub(crate) fn break_lines(units: Vec<Unit>, (first, room): (f32, f32), justify: bool, space: f32) -> Vec<Vec<Unit>> {
    let mut lines: Vec<Vec<Unit>> = Vec::new();
    let mut current: Vec<Unit> = Vec::new();
    let mut used = 0.0;
    let mut queue: std::collections::VecDeque<Unit> = units.into();
    while let Some(unit) = queue.pop_front() {
        let line_room = if lines.is_empty() { first } else { room };
        let gap = if current.last().is_some_and(|u| u.space) {
            space
        } else {
            0.0
        };
        if current.is_empty() || used + gap + unit.width <= line_room {
            used += gap + unit.width;
            current.push(unit);
            continue;
        }
        // the units glued to this one by no-break spaces go to the next line with it, unless they are the whole line
        let glued = current.iter().rev().take_while(|u| u.glue).count();
        if glued > 0 && glued < current.len() {
            let carried = current.split_off(current.len() - glued);
            lines.push(std::mem::take(&mut current));
            used = 0.0;
            for (i, u) in carried.into_iter().enumerate() {
                if i > 0 {
                    used += space;
                }
                used += u.width;
                current.push(u);
            }
            queue.push_front(unit);
            continue;
        }
        if justify && !current.last().is_some_and(|u| u.glue) {
            let gaps = current[..current.len() - 1].iter().filter(|u| u.space).count();
            let loose = gaps == 0 || (line_room - used) / gaps as f32 > space * (HYPHENATE_WHEN - 1.0);
            if loose && let Some((head, tail)) = unit.hyphenate(line_room - used - gap) {
                current.push(head);
                lines.push(std::mem::take(&mut current));
                queue.push_front(tail);
                used = 0.0;
                continue;
            }
        }
        lines.push(std::mem::take(&mut current));
        used = unit.width;
        current.push(unit);
    }
    if !current.is_empty() {
        lines.push(current);
    }
    lines
}

/// The words of pieces of text that follow each other without a break (the spans of a paragraph), as `units_of` makes units of them.
pub(crate) fn words_of<'t>(pieces: impl Iterator<Item = &'t str>) -> usize {
    let (mut count, mut in_word) = (0usize, false);
    for piece in pieces {
        for c in piece.chars() {
            if c.is_whitespace() && c != '\u{2007}' {
                in_word = false;
            } else if !c.is_control() && !in_word {
                in_word = true;
                count += 1;
            }
        }
    }
    count
}

/// The pieces of text of a book's paragraphs measured twice, by `measure::width` and by parley in the same face (`fonts::width`):
/// the check of step 4, part 2 (`docs/internal/layout.md`), run by the example `parley_widths`.
#[doc(hidden)]
#[derive(Debug, Default)]
pub struct WidthCheck {
    /// The pieces measured (a formula's are not: parley does not shape them).
    pub pieces: usize,
    /// The pieces parley found no face for.
    pub no_face: usize,
    /// The pieces whose widths differ by more than `WIDTH_SLACK`: the text, the family list and size, the two widths.
    pub differ: Vec<(String, String, f32, f32)>,
    /// The largest difference met, in points.
    pub most: f32,
}

/// The difference of two widths of a piece taken as none, in points.
#[doc(hidden)]
pub const WIDTH_SLACK: f32 = 0.01;

/// `WidthCheck` for the paragraphs of `blocks`, at the core's size of text and a wide line (no word is cut).
#[doc(hidden)]
pub fn check_widths(blocks: &[Block]) -> WidthCheck {
    let mut check = WidthCheck::default();
    for block in blocks {
        let Block::Paragraph { spans, style } = block else {
            continue;
        };
        for unit in units_of(spans, style, f32::MAX) {
            for (text, font, lift) in &unit.pieces {
                if lift.is_object() || text.is_empty() {
                    continue;
                }
                check.pieces += 1;
                let ours = width(text, font);
                let Some(theirs) = fonts::width(text, font) else {
                    check.no_face += 1;
                    continue;
                };
                let apart = (ours - theirs).abs();
                check.most = check.most.max(apart);
                if apart > WIDTH_SLACK {
                    let family = format!(
                        "{} {}{}{}",
                        font.family.as_deref().unwrap_or(""),
                        font.size,
                        if font.bold { " bold" } else { "" },
                        if font.italic { " italic" } else { "" }
                    );
                    check.differ.push((text.clone(), family, ours, theirs));
                }
            }
        }
    }
    check
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_dashes_that_make_one_are_not_parted_at_a_lines_end() {
        let font = font_of(&Span::default(), &Style::body());
        let text = "\u{3042}\u{3042}\u{2014}\u{2014}\u{3044}\u{3044}";
        // room for the two letters and the first dash only
        let room = width("\u{3042}\u{3042}\u{2014}", &font) + 0.01;
        let unit = Unit {
            pieces: vec![(text.to_string(), font.clone(), Lift::default())],
            width: width(text, &font),
            ..Unit::default()
        };
        let mut out = Vec::new();
        cut_unit(unit, room, &mut out);
        let texts: Vec<String> = out.iter().map(Unit::text).collect();
        assert_eq!(texts.concat(), text);
        assert!(texts.len() > 1, "{texts:?}");
        for pair in texts.windows(2) {
            assert!(
                !(pair[0].ends_with('\u{2014}') && pair[1].starts_with('\u{2014}')),
                "{texts:?}"
            );
        }
        // each part as wide as its letters
        for unit in &out {
            assert!((unit.width - width(&unit.text(), &font)).abs() < 0.5, "{}", unit.text());
        }
    }

    #[test]
    fn a_line_is_not_broken_at_a_no_break_space_and_the_words_are_still_two() {
        let text: String = (0..60)
            .map(|i| format!("{} Mr.\u{a0}Smith 1\u{202f}000 ", "w".repeat(1 + i % 7)))
            .collect();
        let spans = vec![Span {
            text: text.clone(),
            ..Span::default()
        }];
        let style = Style::body();
        let room = 40.0 * SIZE;
        let units = units_of(&spans, &style, room);
        // the count of words as before: a no-break space parts two words
        assert_eq!(units.len(), words_of([text.as_str()].into_iter()));
        assert_eq!(units.len(), 60 * 5);
        let lines = break_lines(units, (room, room), true, 3.0);
        assert!(lines.len() > 3);
        for line in &lines[..lines.len() - 1] {
            let last = line.last().map(Unit::word).unwrap_or_default();
            assert!(
                last != "Mr." && last != "1",
                "a line ends at a no-break space: {:?}",
                line.iter().map(Unit::word).collect::<Vec<_>>()
            );
        }
    }

    #[test]
    fn small_capitals_are_capitals_a_size_smaller_and_a_word_keeps_its_place() {
        let spans = [Span {
            text: "Tolstoy wrote".to_string(),
            small_caps: true,
            ..Span::default()
        }];
        let units = units_of(&spans, &Style::body(), 1000.0);
        assert_eq!(units.len(), 2);
        let pieces: Vec<(&str, f32)> = units[0].pieces.iter().map(|(t, f, _)| (t.as_str(), f.size)).collect();
        assert_eq!(pieces, [("T", SIZE), ("OLSTOY", SIZE * SMALL_CAPS)]);
        assert_eq!(units[1].text(), "WROTE");
        // a sans face and a size of its own
        let font = font_of(
            &Span {
                sans: true,
                scale: Some(0.8),
                ..Span::default()
            },
            &Style::body(),
        );
        assert_eq!((font.family.as_deref(), font.size), (Some(SANS), SIZE * 0.8));
    }
}
