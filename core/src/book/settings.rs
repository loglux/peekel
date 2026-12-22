//! The reader's settings the layout reads (the size of the text, the shape of the page, justification, the code's backdrop, the
//! marks, the colour of links) and the size a paragraph's text is made to.

#[allow(unused_imports)]
use super::*;

/// The size of the text the books are laid out at, in per cent of their own: the viewer's choice, for every book (the quick view of
/// the plugin never changes it). A larger text is laid out on a page that is as much smaller, with margins as much smaller: the page is
/// drawn at the same size on the screen, so its text is larger there, and fewer words go on it.
pub(super) static TEXT_SIZE: AtomicU32 = AtomicU32::new(100);

/// Sets the size of the text (in per cent, kept within `TEXT_SIZES`); the next book or page asked for is laid out at it.
pub fn set_text_size(percent: u32) {
    TEXT_SIZE.store(percent.clamp(TEXT_SIZES.0, TEXT_SIZES.1), Ordering::Relaxed);
}

/// The size of the text, in per cent.
pub fn text_size() -> u32 {
    TEXT_SIZE.load(Ordering::Relaxed)
}

/// The shape of the page the books are laid out on, width and height in any units (the pixels of a screen, or of one column of it):
/// `0` for the book's own shape, `PAGE` (6 x 9). Set by a program that shows a page of a shape of its own (an Android TV in landscape,
/// a phone upright); the terminal viewer never sets it.
pub(super) static PAGE_SHAPE: AtomicU64 = AtomicU64::new(0);

/// Whether a block of code is drawn on a backdrop, with a little room above and below it (Peekel TV, #235, item 9: many books give their
/// code nothing that sets it off from the text). Off unless a program asks for it (the terminal viewer and the plugin never do).
pub(super) static CODE_BACKDROP: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The backdrop of a block of code a book gives no colour of its own: a little darker than the white page, so that a page a reader
/// darkens for the night (it turns the page's colours round) gets a backdrop a little lighter than its black.
pub(super) const CODE_SHADE: [u8; 3] = [238, 238, 238];
/// The room round the lines of a block of code on its backdrop, in parts of the size of the text: above and below it, and at its sides.
pub(super) const CODE_ROOM: f32 = 0.5;
pub(super) const CODE_SIDE: f32 = 0.4;

/// Sets whether a block of code is drawn on a backdrop (`CODE_BACKDROP`); the next book or page asked for is laid out so.
pub fn set_code_backdrop(on: bool) {
    CODE_BACKDROP.store(on, Ordering::Relaxed);
}

/// Whether a block of code is drawn on a backdrop.
pub fn code_backdrop() -> bool {
    CODE_BACKDROP.load(Ordering::Relaxed)
}

/// Whether the paragraphs of a book whose style sheets set them left (or say nothing) are justified and hyphenated all the same (the
/// author, 24 November 2026: a setting, on by default, the look of the books before their style sheets were read). Off, the book's own
/// alignment. Paragraphs the book centres or sets right stay so either way, as Readium CSS keeps them (`docs/internal/css-cascade.md`).
pub(super) static JUSTIFY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);

/// Sets whether paragraphs are justified whatever the book's style sheets say (`JUSTIFY`); the next book or page asked for is laid out
/// so.
pub fn set_justify(on: bool) {
    JUSTIFY.store(on, Ordering::Relaxed);
}

/// Whether a picture in a line its book gives no `vertical-align` is aligned by the reader (`InlinePicture::rise_now`): on by
/// default, the reader's switch "Auto / As in the book" (Peekel TV's Aa panel), kept for each book by the app.
pub(super) static ALIGN_PICTURES: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);

/// Sets whether pictures in lines with no alignment of their book's are aligned (`ALIGN_PICTURES`); the next book or page asked for
/// is laid out so.
pub fn set_align_pictures(on: bool) {
    ALIGN_PICTURES.store(on, Ordering::Relaxed);
}

/// Whether pictures in lines with no alignment of their book's are aligned.
pub fn align_pictures() -> bool {
    ALIGN_PICTURES.load(Ordering::Relaxed)
}

/// Whether paragraphs are justified whatever the book's style sheets say.
pub fn justify() -> bool {
    JUSTIFY.load(Ordering::Relaxed)
}

/// Whether the edges of blocks are shown where a book's style sheets leave them unseen: a paragraph with nothing to show where it
/// begins (no indent and no space above it, just after another such one: a book made carelessly) is given the core's indent
/// (`Style::unmarked`), the text after a table at least `ROOM_AFTER_TABLE` below it (Peekel TV, #235), and a page break the book asks
/// for after a short stretch of text not made (`SHORT_BREAK`). The author, 24 November 2026: a setting of its own, on by default.
/// Off, the book's look as its style sheets give it.
pub(super) static MARK_PARAGRAPHS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);

/// Sets whether a paragraph with nothing to show where it begins is given the core's indent (`MARK_PARAGRAPHS`); the next book or
/// page asked for is laid out so.
pub fn set_mark_paragraphs(on: bool) {
    MARK_PARAGRAPHS.store(on, Ordering::Relaxed);
}

/// Whether a paragraph with nothing to show where it begins is given the core's indent.
pub fn mark_paragraphs() -> bool {
    MARK_PARAGRAPHS.load(Ordering::Relaxed)
}

/// Whether the size most of a book's text is set in (its style sheets may make it 120 % or 84 % of the usual) is taken as the size
/// the reader chose, all the book's sizes kept in proportion to it (`body_scale`): the author, 24 November 2026, a setting of its own,
/// on by default. Off, the sizes as the book's sheets give them.
pub(super) static NORMALIZE_TEXT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);

/// Sets whether the size most of a book's text is set in is taken as the reader's (`NORMALIZE_TEXT`); the next book or page asked for
/// is laid out so.
pub fn set_normalize_text(on: bool) {
    NORMALIZE_TEXT.store(on, Ordering::Relaxed);
}

/// Whether the size most of a book's text is set in is taken as the reader's.
pub fn normalize_text() -> bool {
    NORMALIZE_TEXT.load(Ordering::Relaxed)
}

/// Whether a part of a book whose markup did not parse and was mended (`xml::mend`) says so in a line of its own at its start. The
/// author, 12 December 2026: off by default, the line only gets in a reader's way; a setting for those who look into a broken book.
/// The EPUB's rules ask a reader to report such an error (the W3C's test `pub-xml-non-validating_unclosed`): on, it is reported.
pub(super) static SHOW_MENDED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Sets whether a part whose markup was mended says so (`SHOW_MENDED`); the next book or page asked for is read so.
pub fn set_show_mended(on: bool) {
    SHOW_MENDED.store(on, Ordering::Relaxed);
}

/// Whether a part whose markup was mended says so.
pub fn show_mended() -> bool {
    SHOW_MENDED.load(Ordering::Relaxed)
}

/// The line that says a part's markup was mended (`show_mended`), in italics as the line of a part that could not be read.
pub(crate) fn mended_line() -> Block {
    Block::Paragraph {
        spans: vec![Span {
            text: "[this part of the book has errors in its markup: shown as they could be mended]".to_string(),
            italic: true,
            ..Span::default()
        }],
        style: Style::verse(),
    }
}

/// Whether a text cut short (`xml::Parsed::Cut`: a download stopped, the rest of the book not in the file) says so at its end. The
/// author, 12 December 2026: on by default, a reader should know the book is not whole and fetch it again; a setting to hide it, for
/// a book that only lacks its last closing tag (taken for one cut short).
pub(super) static SHOW_CUT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);

/// Sets whether a text cut short says so (`SHOW_CUT`); the next book or page asked for is read so.
pub fn set_show_cut(on: bool) {
    SHOW_CUT.store(on, Ordering::Relaxed);
}

/// Whether a text cut short says so.
pub fn show_cut() -> bool {
    SHOW_CUT.load(Ordering::Relaxed)
}

/// The line at the end of a text cut short (`show_cut`).
pub(crate) fn cut_line() -> Block {
    Block::Paragraph {
        spans: vec![Span {
            text: "[the file ends here: it seems not to have been downloaded whole]".to_string(),
            italic: true,
            ..Span::default()
        }],
        style: Style::verse(),
    }
}

/// The settings of the look a layout is made with, beside the size of the text and the shape of the page: blocks of code on a backdrop
/// (`set_code_backdrop`), paragraphs justified (`set_justify`), paragraphs with nothing to show where they begin indented
/// (`set_mark_paragraphs`), the size of most of the text the reader's (`set_normalize_text`), a line where markup was mended
/// (`set_show_mended`), a line where a text is cut short (`set_show_cut`), pictures in lines aligned (`set_align_pictures`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) struct Look {
    pub(super) backdrop: bool,
    pub(super) justify: bool,
    pub(super) mark: bool,
    pub(super) normalize: bool,
    pub(super) mended: bool,
    pub(super) cut: bool,
    pub(super) link: u32,
    pub(super) pictures: bool,
}

pub(super) fn look() -> Look {
    Look {
        backdrop: code_backdrop(),
        justify: justify(),
        mark: mark_paragraphs(),
        normalize: normalize_text(),
        mended: show_mended(),
        cut: show_cut(),
        link: LINK_COLOUR.load(Ordering::Relaxed),
        pictures: align_pictures(),
    }
}

/// The colour the text of a link is drawn in, `0x01RRGGBB` (0: the book's own): set by a reader that shows where a tap follows a
/// link (Peekel TV: its accent). Never by the terminal viewer or the plugin.
pub(super) static LINK_COLOUR: AtomicU32 = AtomicU32::new(0);

/// Sets the colour the text of a link is drawn in (`None`: the book's own); the next book or page asked for is laid out so.
pub fn set_link_colour(colour: Option<[u8; 3]>) {
    let packed = colour.map_or(0, |[r, g, b]| {
        0x0100_0000 | u32::from(r) << 16 | u32::from(g) << 8 | u32::from(b)
    });
    LINK_COLOUR.store(packed, Ordering::Relaxed);
}

/// The colour the text of a link is drawn in, when one is set.
pub fn link_colour() -> Option<[u8; 3]> {
    let packed = LINK_COLOUR.load(Ordering::Relaxed);
    (packed != 0).then_some([(packed >> 16) as u8, (packed >> 8) as u8, packed as u8])
}

/// The letters of a book's start its body's size is taken from (`body_scale`): its first parts are enough (measured on the set, 16
/// December 2026: from 10,000 letters on, every file's even size is that of its whole text; 40,000, about twenty pages, keeps a
/// margin), and a book read by its parts (`docs/internal/layout.md`, "reading it by parts") knows it before the rest is read.
pub(crate) const EVEN_SIZE_LETTERS: usize = 40_000;

/// The size most of the text of `blocks` is set in, of the book's size: that of the paragraphs (not code) with the most letters in
/// its first `EVEN_SIZE_LETTERS`,
/// among sizes taken to a hundredth; 1 for a book with none. Kept within half and twice, so that a book of odd sizes stays readable.
pub(super) fn body_scale(blocks: &[Block]) -> f32 {
    let mut letters: HashMap<u32, usize> = HashMap::new();
    let mut seen = 0usize;
    for block in blocks {
        if seen >= EVEN_SIZE_LETTERS {
            break;
        }
        if let Block::Paragraph { spans, style } = block
            && !style.code
        {
            let count: usize = spans.iter().map(|s| s.text.chars().count()).sum();
            seen += count;
            *letters.entry((style.scale * 100.0).round() as u32).or_default() += count;
        }
    }
    letters
        .into_iter()
        .max_by_key(|(scale, count)| (*count, *scale))
        .map_or(1.0, |(scale, _)| (scale as f32 / 100.0).clamp(0.5, 2.0))
}

/// The used size of a replaced element (CSS 2.1 §10.3.2, §10.4, §10.6.2), its own size `own` (in points), the size its book gives
/// it `fit` (`factor` the paragraphs' sizes are made by), in a containing block `room` wide. As WeasyPrint lays it out
/// (`layout/replaced.py`, BSD-3-Clause, Simon Sapin and contributors): with `width` and `height` both `auto`, its own size kept to
/// the `min-` and `max-` of both by the table of §10.4, its ratio kept where it can be; else the size given, the other side by the
/// ratio, each kept to its own `min-` and `max-`.
pub(super) fn replaced_size(own: (f32, f32), fit: &Fit, room: f32, factor: f32) -> (f32, f32) {
    let across = |(points, share): (f32, f32)| points * factor + share * room;
    let down = |points: f32| points * factor;
    let min_w = fit.min_width.map_or(0.0, across).max(0.0);
    let max_w = fit.max_width.map_or(f32::INFINITY, across).max(min_w);
    let min_h = fit.min_height.map_or(0.0, down).max(0.0);
    let max_h = fit.max_height.map_or(f32::INFINITY, down).max(min_h);
    let ratio = own.0 / own.1;
    let clamp_w = |w: f32| w.clamp(min_w, max_w);
    let clamp_h = |h: f32| h.clamp(min_h, max_h);
    match (fit.width.map(across), fit.height.map(down)) {
        (Some(w), Some(h)) => (clamp_w(w), clamp_h(h)),
        (Some(w), None) => {
            let w = clamp_w(w);
            (w, clamp_h(w / ratio))
        }
        (None, Some(h)) => (clamp_w(h * ratio), clamp_h(h)),
        (None, None) => {
            let (w, h) = own;
            let over = |v: f32, least: f32, most: f32| {
                if v < least {
                    -1
                } else if v > most {
                    1
                } else {
                    0
                }
            };
            match (over(w, min_w, max_w), over(h, min_h, max_h)) {
                (1, 0) => (max_w, (max_w * h / w).max(min_h)),
                (-1, 0) => (min_w, (min_w * h / w).min(max_h)),
                (0, 1) => ((max_h * w / h).max(min_w), max_h),
                (0, -1) => ((min_h * w / h).min(max_w), min_h),
                (1, 1) => {
                    if max_w / w <= max_h / h {
                        (max_w, (max_w * h / w).max(min_h))
                    } else {
                        ((max_h * w / h).max(min_w), max_h)
                    }
                }
                (-1, -1) => {
                    if min_w / w <= min_h / h {
                        ((min_h * w / h).min(max_w), min_h)
                    } else {
                        (min_w, (min_w * h / w).min(max_h))
                    }
                }
                (-1, 1) => (min_w, max_h),
                (1, -1) => (max_w, min_h),
                _ => (w, h),
            }
        }
    }
}

/// What the sizes of `blocks` are multiplied by in a layout of `look`: the size of most of their text made the reader's, when asked.
pub(super) fn size_factor(blocks: &[Block], look: Look) -> f32 {
    if look.normalize { 1.0 / body_scale(blocks) } else { 1.0 }
}

/// The height of a page against its width is kept within these: a page of a shape more extreme is laid out at the nearest of them.
pub const PAGE_SHAPES: (f32, f32) = (0.5, 2.5);

/// Sets the shape of the page (`None`: the book's own); the next book or page asked for is laid out on it. The width of the lines stays
/// that of `PAGE` (a line as long as in a printed book, at any size of the text); the height follows the shape, within `PAGE_SHAPES`.
/// A place in the text (`place_of`, `page_at`) is kept across a change of shape as across a change of the size of the text.
pub fn set_page_shape(shape: Option<(u32, u32)>) {
    PAGE_SHAPE.store(packed(shape), Ordering::Relaxed);
}

/// The shape of the page set by [`set_page_shape`], `None` for the book's own.
pub fn page_shape() -> Option<(u32, u32)> {
    unpacked(PAGE_SHAPE.load(Ordering::Relaxed))
}

/// A shape in one number (width above, height below); `0` for none, and for a side of 0.
pub(super) fn packed(shape: Option<(u32, u32)>) -> u64 {
    match shape {
        Some((w, h)) if w > 0 && h > 0 => (u64::from(w) << 32) | u64::from(h),
        _ => 0,
    }
}

pub(super) fn unpacked(packed: u64) -> Option<(u32, u32)> {
    (packed != 0).then_some(((packed >> 32) as u32, packed as u32))
}

/// The page, in points at the book's own size of text, for a shape (`None`: `PAGE`).
pub fn page_for(shape: Option<(u32, u32)>) -> (f32, f32) {
    match shape {
        Some((w, h)) if w > 0 && h > 0 => {
            let tall = (h as f32 / w as f32).clamp(PAGE_SHAPES.0, PAGE_SHAPES.1);
            (PAGE.0, PAGE.0 * tall)
        }
        _ => PAGE,
    }
}
