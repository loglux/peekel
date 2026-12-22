//! The looks of an EPUB's text and blocks from their computed style: a span's look, a block's style and box, a cell's lines, the
//! text of generated content and of code, a picture's size from HTML's attributes.

#[allow(unused_imports)]
use super::*;

/// How an element of XHTML is read.
#[derive(PartialEq)]
pub(super) enum Kind {
    Skip,
    Inline,
    Block,
}

pub(super) fn kind(name: &str) -> Kind {
    match name {
        "script" | "style" | "head" | "title" | "noscript" | "template" | "iframe" | "object" | "embed" | "canvas"
        | "video" | "audio" | "select" => Kind::Skip,
        "math" | "span" | "a" | "em" | "i" | "strong" | "b" | "code" | "tt" | "kbd" | "samp" | "var" | "sup"
        | "sub" | "small" | "big" | "cite" | "dfn" | "abbr" | "acronym" | "q" | "u" | "s" | "strike" | "del"
        | "ins" | "mark" | "font" | "time" | "bdi" | "bdo" | "label" | "ruby" | "rb" | "rt" | "rp" | "wbr" => {
            Kind::Inline
        }
        _ => Kind::Block,
    }
}

/// The look of the text of an element as the cascade computes it (`computed`), in a paragraph whose text is `block` points: bold,
/// italic, the family, small capitals, and its size against the paragraph's (kept within 0.6 and 1.6 of it, so that its line still
/// holds it).
pub(super) fn text_look(computed: &Computed, block: f32) -> Span {
    let scale = computed.size / block.max(1.0);
    Span {
        bold: computed.bold,
        italic: computed.italic,
        mono: computed.mono,
        sans: computed.sans,
        small_caps: computed.small_caps,
        scale: ((scale - 1.0).abs() > 0.01).then(|| scale.clamp(0.6, 1.6)),
        underline: computed.underline,
        strike: computed.strike,
        colour: computed.colour,
        hidden: computed.hidden,
        letter_spacing: computed.letter_spacing / computed.size.max(1.0),
        word_spacing: computed.word_spacing / computed.size.max(1.0),
        ..Span::default()
    }
}

/// The style of a piece of text in an inline element, `computed` its style from the cascade, in a paragraph whose text is `block`
/// points: a superscript (`sup`, `vertical-align: super`, a note's number) small and raised, a subscript small and lowered.
pub(super) fn inline_style(node: Node<'_, '_>, base: &Span, computed: &Computed, block: f32) -> Span {
    let name = node.tag_name().name();
    let float = computed.float_side.or(base.float);
    let look = text_look(computed, block);
    // a floated letter may be larger than text in a line is let be (an initial letter: Wikisource's 3 em), up to `FLOAT_LARGEST`
    let scale = match float {
        Some(_) => {
            let scale = computed.size / block.max(1.0);
            ((scale - 1.0).abs() > 0.01).then(|| scale.clamp(0.6, FLOAT_LARGEST))
        }
        None => look.scale,
    };
    // the float's margins at its sides: its own, and those of the inline elements in it, added
    // (a float in a float, Wikisource's letter in its `dropinitial`, takes the outer one's too)
    let own = computed.side_margins;
    let float_margins = match base.float {
        Some(_) => [base.float_margins[0] + own[0], base.float_margins[1] + own[1]],
        None if computed.float_side.is_some() => own,
        None => [0.0; 2],
    };
    Span {
        raised: base.raised || name == "sup" || computed.shift == Shift::Super,
        // a floated element's text floats with it (its children's spans take it from it)
        float,
        float_margins,
        lowered: base.lowered || name == "sub" || computed.shift == Shift::Sub,
        scale,
        ..look
    }
}

/// The largest a floated letter is let be, in parts of its paragraph's size: an initial letter of five lines.
pub(super) const FLOAT_LARGEST: f32 = 5.0;

/// A text's first letter (CSS 2.1 §5.12.2: with the punctuation before it and after it), the text before it (white space) and after
/// it; `None` for a text with no letter or digit.
pub(super) fn first_letter_of(text: &str) -> Option<(&str, &str, &str)> {
    let start = text.find(|c: char| !c.is_whitespace())?;
    let mut end = None;
    for (at, c) in text[start..].char_indices() {
        if c.is_alphanumeric() {
            end = Some(start + at + c.len_utf8());
            break;
        }
        if c.is_whitespace() {
            return None;
        }
    }
    let mut end = end?;
    // the punctuation after it, up to a space or a letter
    for c in text[end..].chars() {
        if c.is_whitespace() || c.is_alphanumeric() {
            break;
        }
        end += c.len_utf8();
    }
    Some((&text[..start], &text[start..end], &text[end..]))
}

/// The text of a listing (`pre`): its text nodes as they are, a formula in it as its plain text (`math::plain`).
pub(super) fn listing_text(node: Node<'_, '_>) -> String {
    let mut text = String::new();
    // the end, in the source, of the formula being passed over
    let mut inside: Option<usize> = None;
    for n in node.descendants() {
        if inside.is_some_and(|end| n.range().start < end) {
            continue;
        }
        inside = None;
        if n.is_element() && n.tag_name().name() == "math" {
            text.push_str(&crate::math::plain(n));
            inside = Some(n.range().end);
        } else if n.is_text() {
            text.push_str(n.text().unwrap_or(""));
        }
    }
    text
}

/// What an `epub:switch` (EPUB 3.0, 3.3 deprecates it) shows: its first `epub:case` in MathML, which is read now, else its
/// `epub:default` (a picture of the formula, as a rule); never both.
pub(super) fn switch_case<'a, 'i>(switch: Node<'a, 'i>) -> Option<Node<'a, 'i>> {
    switch
        .children()
        .find(|c| c.tag_name().name() == "case" && attr(*c, "required-namespace").is_some_and(|n| n.trim() == MATHML))
        .or_else(|| child(switch, "default"))
}

/// The lines `border` gives `cell` of what `node` gives it, `node` the cell itself or one it is in (its row, its rows' group), the
/// table's borders collapsed onto the cells' (CSS 2.1 §17.6.2): all the cell's own; of a row its top and bottom, its left for its
/// first cell and its right for its last; of a group its top for its first row and its bottom for its last, and its sides as a row's.
pub(super) fn cell_edges(
    node: Node<'_, '_>,
    cell: Node<'_, '_>,
    border: &[Option<book::Edge>; 4],
) -> [Option<book::Edge>; 4] {
    if node == cell {
        return *border;
    }
    let Some(row) = cell.ancestors().find(|a| a.tag_name().name() == "tr") else {
        return [None; 4];
    };
    let in_row: Vec<Node<'_, '_>> = row
        .children()
        .filter(|c| c.is_element() && matches!(c.tag_name().name(), "td" | "th"))
        .collect();
    let (first_cell, last_cell) = (in_row.first() == Some(&cell), in_row.last() == Some(&cell));
    let (first_row, last_row) = if node == row {
        (true, true)
    } else {
        let rows: Vec<Node<'_, '_>> = node
            .children()
            .filter(|c| c.is_element() && c.tag_name().name() == "tr")
            .collect();
        (rows.first() == Some(&row), rows.last() == Some(&row))
    };
    let [top, right, bottom, left] = *border;
    [
        top.filter(|_| first_row),
        right.filter(|_| last_cell),
        bottom.filter(|_| last_row),
        left.filter(|_| first_cell),
    ]
}

/// The colour of the lines HTML's `border="1"` gives a table (a browser's grey), and the thickest drawn, in points.
pub(super) const ATTRIBUTE_LINE: [u8; 3] = [128, 128, 128];
pub(super) const THICKEST_ATTRIBUTE_LINE: f32 = 3.0;

/// `text` with each run of white space inside it made one no-break space (U+00A0), so that its lines are not broken there; a run at
/// either end stays a space, a place to break before or after it.
pub(super) fn no_break(text: &str) -> String {
    let (start, end) = (text.len() - text.trim_start().len(), text.trim_end().len());
    if start >= end {
        return text.to_string();
    }
    let inner: Vec<&str> = text[start..end].split_whitespace().collect();
    format!("{}{}{}", &text[..start], inner.join("\u{a0}"), &text[end..])
}

/// The look of the text a `::before` or `::after` gives (`css::Generated`): the element's, made bold or italic or not as its rules
/// say (OpenStax's labels "Problem:", "Solution:" in bold).
pub(super) fn generated_look(span: &Span, generated: &css::Generated) -> Span {
    Span {
        bold: generated.bold.unwrap_or(span.bold),
        italic: generated.italic.unwrap_or(span.italic),
        ..span.clone()
    }
}

/// Whether two spans look the same (so that the text of the second can join the first).
pub(super) fn same_look(a: &Span, b: &Span) -> bool {
    a.bold == b.bold
        && a.italic == b.italic
        && a.mono == b.mono
        && a.raised == b.raised
        && a.lowered == b.lowered
        && a.sans == b.sans
        && a.small_caps == b.small_caps
        && a.scale == b.scale
        && a.underline == b.underline
        && a.strike == b.strike
        && a.colour == b.colour
        && a.face == b.face
        && a.link == b.link
        && a.hidden == b.hidden
        && a.float == b.float
        && a.letter_spacing == b.letter_spacing
        && a.word_spacing == b.word_spacing
        // a mark of an inline element's room (`inline_room`) takes no text
        && a.gap_before == 0.0
        && a.gap_after == 0.0
        && b.gap_before == 0.0
        && b.gap_after == 0.0
        && a.formula.is_none()
        && b.formula.is_none()
        && a.picture.is_none()
        && b.picture.is_none()
}

/// The object replacement character: the text of a picture in a line (`Span::picture`), one word of it.
pub(super) const OBJECT: char = '\u{fffc}';

/// `fit` with HTML's `width` and `height` of an `img` (pixels, or a share of the width) where the style sheets give none (CSS 2.1
/// §6.4.4, presentational hints below the book's rules).
pub(super) fn with_attributes(node: Node<'_, '_>, fit: &Fit) -> Fit {
    let mut fit = *fit;
    if node.tag_name().name() == "img" {
        let given = |name: &str| attr(node, name).map(str::trim);
        if fit.width.is_none() {
            fit.width = given("width").and_then(|v| match v.strip_suffix('%') {
                Some(share) => share
                    .trim()
                    .parse::<f32>()
                    .ok()
                    .filter(|s| *s >= 0.0)
                    .map(|s| (0.0, s / 100.0)),
                None => v
                    .trim_end_matches("px")
                    .parse::<f32>()
                    .ok()
                    .filter(|p| *p >= 0.0)
                    .map(|p| (p * book::PX, 0.0)),
            });
        }
        if fit.height.is_none() {
            fit.height = given("height")
                .filter(|v| !v.ends_with('%'))
                .and_then(|v| v.trim_end_matches("px").parse::<f32>().ok())
                .filter(|p| *p >= 0.0)
                .map(|p| p * book::PX);
        }
    }
    fit
}

/// Whether the paragraph `node` stands in (its nearest block: t14 wraps each picture in a `span` of its sentence) has text beside it:
/// a picture in a sentence, not alone in its paragraph (a no-break space beside it is none).
pub(super) fn text_beside(node: Node<'_, '_>) -> bool {
    let block = node
        .ancestors()
        .skip(1)
        .find(|a| a.is_element() && kind(a.tag_name().name()) == Kind::Block);
    // the text of its own lines: not inside the picture, nor inside a block within that block (the paragraphs beside a picture
    // that stands between them in `body`)
    block.is_some_and(|block| {
        block
            .descendants()
            .filter(|d| {
                d.is_text()
                    && d.ancestors()
                        .take_while(|a| *a != block)
                        .all(|a| a != node && !(a.is_element() && kind(a.tag_name().name()) == Kind::Block))
            })
            .any(|d| d.text().is_some_and(|t| !t.trim().is_empty()))
    })
}

/// The style of the text of a block element, `computed` its style from the cascade, in the block whose style is `outer`, `base` what
/// the element is (a paragraph, a heading): the size, the alignment and the indent the cascade gives, the margins and padding at its
/// sides added to those of the blocks it is in, the background the book gives it or the one it is on. Bold and italic are the spans'
/// (`text_look`), not the paragraph's.
/// The box of an element (`book::BoxStyle`, `Block::Open`) as its sheets give it.
pub(super) fn box_of(computed: &Computed) -> book::BoxStyle {
    book::BoxStyle {
        margin: computed.margin,
        margin_share: computed.margin_share,
        margin_auto: computed.margin_auto,
        padding: computed.padding,
        padding_share: computed.padding_share,
        edges: computed.border,
        background: computed.background,
        width: computed.width,
        break_before: computed.break_before,
        break_after: computed.break_after,
        unbroken: computed.unbroken,
        float: computed.float_side,
        clear: computed.clear,
        flex: computed.flex,
        min_height: computed.box_min_height,
        fitted: false,
        basis: computed.flex_basis,
    }
}

/// The language an element names itself (`xml:lang`, else `lang`): its blocks' (`book::Style::lang`); `None` when it names none (its
/// parent's then) or an empty one.
pub(super) fn own_lang(node: Node<'_, '_>) -> Option<std::sync::Arc<str>> {
    node.attribute(("http://www.w3.org/XML/1998/namespace", "lang"))
        .or_else(|| node.attribute("lang"))
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(std::sync::Arc::from)
}

pub(super) fn block_style(outer: &Style, computed: &Computed, base: Style) -> Style {
    // `start` and `end` (and no alignment at all, the start) by the block's direction: right and left in text written right to left
    let start = if computed.rtl { Align::Right } else { Align::Left };
    let end = if computed.rtl { Align::Left } else { Align::Right };
    let resolve = |align: Align| match align {
        Align::Start => start,
        Align::End => end,
        other => other,
    };
    let align = computed.align.map_or(start, resolve);
    let (indent, indent_by, indent_share) = match computed.indent {
        Some(points) if points != 0.0 || computed.indent_share != 0.0 => (true, Some(points), computed.indent_share),
        _ => (false, None, 0.0),
    };
    Style {
        scale: computed.size / SIZE,
        bold: false,
        italic: false,
        align,
        // set at its start, the reader's setting may justify it
        loose: align == start,
        rtl: computed.rtl,
        hyphens: computed.hyphens,
        align_last: computed.align_last.map(resolve),
        indent,
        indent_by,
        indent_share,
        // the height of its lines as a multiple of its own size, as the book gives it (`book::leading_of` keeps it within bounds)
        leading: computed.line_height.map(|l| l.factor(computed.size)),
        shade: computed.background.or(outer.shade),
        ..base
    }
}

/// A line of code as it is drawn: its indent kept as figure spaces (which the layout neither stretches nor breaks at); inside the line
/// a run of spaces is one space a long line may break at, with figure spaces before it for the rest of the run.
pub(crate) fn code_text(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut leading = true;
    let mut spaces = 0;
    for c in line.chars() {
        let width = match c {
            ' ' | '\u{a0}' => 1,
            '\t' => 4,
            _ => 0,
        };
        if width > 0 {
            if leading {
                out.extend(std::iter::repeat_n('\u{2007}', width));
            } else {
                spaces += width;
            }
            continue;
        }
        leading = false;
        if spaces > 0 {
            out.extend(std::iter::repeat_n('\u{2007}', spaces - 1));
            out.push(' ');
            spaces = 0;
        }
        out.push(c);
    }
    out
}

/// Adds text to the spans of a paragraph in a style, the soft hyphens and zero-width spaces of the book left out (the layout breaks
/// words itself).
/// The room an inline element's margin, border and padding leave before its content and after it (CSS 2.1 §10.3.1: horizontal margins,
/// borders and padding apply to an inline box), in its size of text (`em`): the left side then the right. A negative margin is
/// left out for now (docs/internal/layout.md, "the order of CSS": negative margins come later), and each side is kept within
/// `MOST_INLINE_ROOM` em (a book may be made to hurt).
pub(super) fn inline_room(computed: &Computed) -> (f32, f32) {
    let side = |at: usize| {
        let border = computed.border[at].map_or(0.0, |e| e.width);
        let points = computed.margin[at].max(0.0) + computed.padding[at].max(0.0) + border.max(0.0);
        (points / computed.size.max(1.0)).min(MOST_INLINE_ROOM)
    };
    (side(3), side(1))
}

/// The most room an inline element's margin, border and padding leave on one side, in its size of text (`inline_room`).
const MOST_INLINE_ROOM: f32 = 10.0;

pub(super) fn add_text(run: &mut Vec<Span>, text: &str, style: &Span) {
    let text: String = text.chars().filter(|c| !matches!(c, '\u{AD}' | '\u{200B}')).collect();
    match run.last_mut() {
        Some(last) if same_look(last, style) => {
            last.text.push_str(&text);
        }
        _ => run.push(Span { text, ..style.clone() }),
    }
}

/// How far the bottom of a picture `height` points high stands above the baseline of text `size` points large, in em, as its
/// `vertical-align` says (CSS 2.1 §10.8.1): `middle` its middle at the baseline raised by half the x-height (half an em: CSS's
/// own x-height when a font's is not known), `text-top` its top at the text's top and `text-bottom` its bottom at the text's
/// bottom (0.8 and 0.2 em from the baseline: the core's measure of a line's ascent and descent), a length raising it.
pub(super) fn picture_rise(align: css::PictureAlign, height: f32, size: f32) -> f32 {
    let points = match align {
        css::PictureAlign::Unset | css::PictureAlign::Baseline => 0.0,
        css::PictureAlign::Middle => size * 0.25 - height / 2.0,
        css::PictureAlign::TextTop => size * 0.8 - height,
        css::PictureAlign::TextBottom => -size * 0.2,
        css::PictureAlign::Raise(points) => points,
    };
    points / size
}

/// The most pixels a picture in a line is decoded to look for its ink (`ink_rows`): a formula or a sign as a picture has some
/// thousands (t14's); a larger one is taken by its box.
const INK_MOST_PIXELS: u64 = 1_000_000;

/// Where the ink of `picture` is, from its top, as shares of its height (`book::InlinePicture::ink`): its first and last rows with a
/// pixel neither near white nor near clear; `None` for one too large to decode for it, one not read, or one with no ink.
pub(super) fn ink_rows(picture: &crate::page::Picture) -> Option<(f32, f32)> {
    if picture.decoded_pixels() > INK_MOST_PIXELS {
        return None;
    }
    let image = picture.pixels()?;
    let (width, height) = image.dimensions();
    if height == 0 {
        return None;
    }
    let inked = |y: u32| {
        (0..width).any(|x| {
            let [r, g, b, a] = image.get_pixel(x, y).0;
            a > 64 && (u32::from(r) + u32::from(g) + u32::from(b)) < 3 * 200
        })
    };
    let top = (0..height).find(|&y| inked(y))?;
    let bottom = (0..height).rev().find(|&y| inked(y))?;
    Some((top as f32 / height as f32, (bottom + 1) as f32 / height as f32))
}
