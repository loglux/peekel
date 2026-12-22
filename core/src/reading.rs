//! The text of a page for a reader's own tools (Peekel TV, #235): the word at a point, for a translation on a long press, and the plain
//! text of one page, for reading aloud. From what the search already reads: the words a book whose text flows was laid out in (FB2,
//! EPUB, HTML), the words of a PDF's text, the zones of a DjVu page's text layer. A scan with no text has none.

use std::path::Path;

use peekel_djvu::text::Word;

use crate::content::PageBox;
use crate::decode::DecodeError;
use crate::djvu::PageWords;

/// A point this far from a word (in parts of the word's height) still takes it: a finger is not a pointer.
const NEAR: f64 = 0.5;

/// The word at (`x`, `y`) on page `page` (counted from 0; past the end, the last) as drawn at `size` pixels (the picture `decode_page`
/// or `decode_page_within` gave: any scale of the page), and its box in those pixels. The word as the page has it, without the marks
/// round it (quotes, a comma after it); a word broken at a line's end is given whole, with the box of the part pointed at. The word the
/// point is in, else the nearest within half a line; `None` when there is none, for a page with no text and for any other file.
///
/// A book whose text flows is the one laid out at the text size and page shape set now (`book::set_text_size`, `set_page_shape`), as
/// its pages are drawn.
pub fn word_at(
    path: &Path,
    page: usize,
    size: (u32, u32),
    x: u32,
    y: u32,
) -> Result<Option<(String, PageBox)>, DecodeError> {
    let Some((words, units)) = page_words(path, page)? else {
        return Ok(None);
    };
    Ok(nearest(&words, units, size, (x, y)))
}

/// The text of page `page` (counted from 0; past the end, the last) in reading order, for reading aloud: the lines of a paragraph
/// joined by a space and a word broken at a line's end joined again; a line break between paragraphs where the file marks them (a book
/// whose text flows always; a DjVu text layer where it says so, on about one page in seven of the books measured; a PDF never, its lines
/// are not told apart from its paragraphs). `None` for a page with no text and for any other file.
pub fn page_text(path: &Path, page: usize) -> Result<Option<String>, DecodeError> {
    if let Some(laid) = laid(path)? {
        let index = page.min(laid.pages.len().saturating_sub(1));
        return Ok(laid
            .pages
            .get(index)
            .map(|p| p.text.trim_end().to_string())
            .filter(|t| !t.trim().is_empty()));
    }
    if crate::djvu::is_djvu(path) {
        return Ok(crate::djvu::page_text(path, page)?
            .map(|t| readable(&t, &['\u{1f}', '\u{1d}', '\u{0b}']))
            .filter(|t| !t.is_empty()));
    }
    if crate::pdf::is_pdf(path) {
        let (text, _) = crate::pdf_text::page_words(path, page)?;
        return Ok(Some(readable(&text.text, &[])).filter(|t| !t.is_empty()));
    }
    Ok(None)
}

/// A link of the text of a page ([`links`]): where it leads, and the box of its text in the pixels of the page drawn at the `size`
/// asked for (a link broken over two lines is two).
#[derive(Debug, Clone, PartialEq)]
pub struct LinkBox {
    /// Where it leads, for [`follow`]: a place of the book, or an address of the web.
    pub to: String,
    /// A note's number: [`follow`] gives the note's text, to be shown without leaving the page.
    pub note: bool,
    /// An address of the web, which the core never opens: the app shows it and asks.
    pub web: bool,
    pub drawn: PageBox,
}

/// The links of page `page` (counted from 0; past the end, the last) of a book whose text flows (FB2, EPUB, HTML), drawn at `size`
/// pixels, in the order drawn. Empty for a page with none and for any other file. The book laid out at the text size and page shape
/// set now, as for [`word_at`].
pub fn links(path: &Path, page: usize, size: (u32, u32)) -> Result<Vec<LinkBox>, DecodeError> {
    if crate::pdf::is_pdf(path) {
        return pdf_links(path, page, size);
    }
    let Some(laid) = laid(path)? else {
        return Ok(Vec::new());
    };
    let Some(scale) = scales(laid.units(), size) else {
        return Ok(Vec::new());
    };
    let index = page.min(laid.pages.len().saturating_sub(1));
    Ok(laid
        .pages
        .get(index)
        .map(|p| {
            p.links
                .iter()
                .map(|(rect, link)| LinkBox {
                    to: link.to.to_string(),
                    note: link.note,
                    web: link.is_web(),
                    drawn: box_of(*rect, scale, size),
                })
                .collect()
        })
        .unwrap_or_default())
}

/// The prefix of the [`LinkBox::to`] of a link of a PDF to a page of it: `#page=` and the page's number, from 0.
const PDF_PAGE: &str = "#page=";

/// The links of a PDF's page (`pdf_links`): an address of the web as it is, a page of the document as `#page=N`.
fn pdf_links(path: &Path, page: usize, size: (u32, u32)) -> Result<Vec<LinkBox>, DecodeError> {
    let (links, units) = crate::pdf_links::page_links(path, page)?;
    let Some(scale) = scales(units, size) else {
        return Ok(Vec::new());
    };
    Ok(links
        .into_iter()
        .map(|link| {
            let (to, web) = match link.goes {
                crate::pdf_links::Goes::Page(n) => (format!("{PDF_PAGE}{n}"), false),
                crate::pdf_links::Goes::Web(address) => (address, true),
            };
            LinkBox {
                to,
                note: false,
                web,
                drawn: box_of(link.rect, scale, size),
            }
        })
        .collect())
}

/// The link at (`x`, `y`) of page `page` drawn at `size` pixels ([`links`]): the one the point is in, else the nearest within half
/// the height of its line (a finger is not a pointer); `None` when there is none.
pub fn link_at(path: &Path, page: usize, size: (u32, u32), x: u32, y: u32) -> Result<Option<LinkBox>, DecodeError> {
    let (x, y) = (f64::from(x), f64::from(y));
    let distance = |b: &PageBox| {
        let (left, top) = (f64::from(b.x), f64::from(b.y));
        let (right, bottom) = (left + f64::from(b.width), top + f64::from(b.height));
        let dx = (left - x).max(x - right).max(0.0);
        let dy = (top - y).max(y - bottom).max(0.0);
        (dx.hypot(dy), f64::from(b.height))
    };
    Ok(links(path, page, size)?
        .into_iter()
        .map(|l| (distance(&l.drawn), l))
        .filter(|((d, height), _)| *d <= height * NEAR)
        .min_by(|((a, _), _), ((b, _), _)| a.total_cmp(b))
        .map(|(_, l)| l))
}

/// Where following a link leads ([`follow`]).
#[derive(Debug, Clone, PartialEq)]
pub enum Target {
    /// A page of the book (counted from 0), and the place there (the number of the words before it, as a reader keeps a place).
    Page { page: usize, place: usize },
    /// A note: its text, to be shown on the page the reader is on, and the page it is on in the book (for the rest of a long one).
    Note { text: String, page: Option<usize> },
    /// An address of the web.
    Web(String),
}

/// Where the link `to` ([`LinkBox::to`]) of a book whose text flows leads: a note's text when it is a note's (`note`) and the book
/// has its text, else its page; an address of the web as it is. `None` when the book has no such place (a link to a part not in
/// its order, or an id it does not have) and for any other file. The book laid out at the text size and page shape set now.
pub fn follow(path: &Path, to: &str, note: bool) -> Result<Option<Target>, DecodeError> {
    let link = crate::book::Link { to: to.into(), note };
    if link.is_web() {
        return Ok(Some(Target::Web(to.trim().to_string())));
    }
    if crate::pdf::is_pdf(path) {
        // a page of the document, counted from 0; no place in the words: a PDF's reader goes by the page
        let Some(page) = to.strip_prefix(PDF_PAGE).and_then(|n| n.parse::<usize>().ok()) else {
            return Ok(None);
        };
        let count = crate::pdf::page_size(path, 0)?.1;
        return Ok((page < count).then_some(Target::Page { page, place: 0 }));
    }
    let Some(laid) = laid(path)? else {
        return Ok(None);
    };
    let anchors = &laid.links.anchors;
    // an id the part does not have: its part
    let place = anchors
        .get(to)
        .or_else(|| to.split_once('#').and_then(|(part, _)| anchors.get(part)))
        .copied();
    let page = place.map(|p| crate::book::page_at(&laid, p));
    if note && let Some(text) = laid.links.notes.get(to).filter(|t| !t.trim().is_empty()) {
        return Ok(Some(Target::Note {
            text: text.clone(),
            page,
        }));
    }
    Ok(place.zip(page).map(|(place, page)| Target::Page { page, place }))
}

pub use crate::book::FormulaId;

/// A formula laid out on a page of a book whose text flows ([`formulas`]), in the pixels of the page drawn at the `size` asked
/// for.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FormulaBox {
    /// Which formula, for [`formula_picture`]: the same at any text size and page shape.
    pub id: FormulaId,
    /// The part of it the page shows: up to the column's edge when it is cut there.
    pub drawn: PageBox,
    /// Wider than its line even at `math::MIN_FIT_SCALE` of its size: drawn so and cut at the column's edge, the end faded out.
    /// The app's cue to open it whole on a tap.
    pub cut: bool,
    /// What its size was multiplied by to fit its line: 1, or down to `math::MIN_FIT_SCALE`.
    pub scale: f32,
    /// Its whole width and height at its own size (scale 1), in the same pixels: what [`formula_picture`] draws at a zoom of 1,
    /// less the room round it.
    pub whole: (u32, u32),
}

/// The formulas laid out on page `page` (counted from 0; past the end, the last) of a book whose text flows, drawn at `size`
/// pixels (the picture `decode_page` or `decode_page_within` gave), in the order drawn: each one's place, whether it is cut at
/// the column's edge, and the scale it was made to fit its line at (`math/docs/wide.md`). Empty for a page with none and for any
/// other file. The book laid out at the text size and page shape set now, as for [`word_at`].
pub fn formulas(path: &Path, page: usize, size: (u32, u32)) -> Result<Vec<FormulaBox>, DecodeError> {
    let Some(laid) = laid(path)? else {
        return Ok(Vec::new());
    };
    let index = page.min(laid.pages.len().saturating_sub(1));
    Ok(laid
        .pages
        .get(index)
        .map(|p| formula_boxes(&p.formulas, laid.units(), size))
        .unwrap_or_default())
}

/// [`formulas`] of the formulas a page draws, its size in `units`.
pub(crate) fn formula_boxes(placed: &[crate::book::Placed], units: (u32, u32), size: (u32, u32)) -> Vec<FormulaBox> {
    let Some(scale) = scales(units, size) else {
        return Vec::new();
    };
    placed
        .iter()
        .map(|p| {
            // its own size, in points, then pixels
            let own = p.size / p.fit;
            let d = &p.laid.drawing;
            let points = (d.width * own, (d.ascent + d.descent) * own);
            let px = |v: f32, s: f64| ((f64::from(v) * f64::from(crate::book::UNITS) * s).round().max(1.0)) as u32;
            FormulaBox {
                id: p.id,
                drawn: box_of(p.rect, scale, size),
                cut: p.cut,
                scale: p.fit,
                whole: (px(points.0, scale.0), px(points.1, scale.1)),
            }
        })
        .collect()
}

/// The room round a formula drawn alone, in em of its size.
const PICTURE_PAD: f32 = 0.25;

/// Formula `id` of a book whose text flows drawn alone (Peekel TV's view of a formula, to zoom and pan): at `zoom` times its own
/// size on a page drawn at `size` pixels (1: as large as the page would draw it unscaled; [`FormulaBox::whole`] is that size),
/// with a quarter of an em round it, on white, in the colours the page draws it in (a reader's night look is laid over it as
/// over the page). A zoom that would make more than `math::MAX_PICTURE_PIXELS`, or a side over `math::MAX_PICTURE_SIDE`, is made
/// smaller to fit: the zoom drawn is given with the picture. `None` when the book has no such formula (or is no book whose text
/// flows). The book laid out at the text size and page shape set now; the formula is drawn from the layout kept, not laid out
/// again.
pub fn formula_picture(
    path: &Path,
    id: FormulaId,
    size: (u32, u32),
    zoom: f32,
) -> Result<Option<(image::RgbaImage, f32)>, DecodeError> {
    match laid(path)? {
        Some(laid) => formula_picture_of(&laid, id, size, zoom),
        None => Ok(None),
    }
}

/// [`formula_picture`] of a book laid out.
pub(crate) fn formula_picture_of(
    laid: &crate::book::Laid,
    id: FormulaId,
    size: (u32, u32),
    zoom: f32,
) -> Result<Option<(image::RgbaImage, f32)>, DecodeError> {
    let Some(placed) = find_formula(laid, id) else {
        return Ok(None);
    };
    if laid.size.0 <= 0.0 || size.0 == 0 || !zoom.is_finite() || zoom <= 0.0 {
        return Ok(None);
    }
    // pixels to an em of the formula's own size
    let em = placed.size / placed.fit * size.0 as f32 / laid.size.0 * zoom;
    let (em, zoom) = picture_em(&placed.laid.drawing, em, zoom);
    Ok(Some((
        crate::page::formula_picture(&placed.laid, placed.colour, em, PICTURE_PAD)?,
        zoom,
    )))
}

/// The formula `id` among the pages of `laid`: on the page its word is on, or the next (a formula is drawn where its word is).
fn find_formula(laid: &crate::book::Laid, id: FormulaId) -> Option<&crate::book::Placed> {
    let page = crate::book::page_at(laid, id.word);
    laid.pages
        .get(page..(page + 2).min(laid.pages.len()))?
        .iter()
        .flat_map(|p| &p.formulas)
        .find(|f| f.id == id)
}

/// `em` pixels to an em of a formula drawn alone, made smaller when its picture would pass the limits (`math::MAX_PICTURE_*`),
/// with `zoom` made smaller as much.
fn picture_em(drawing: &peekel_math::Drawing, em: f32, zoom: f32) -> (f32, f32) {
    use crate::math::{MAX_PICTURE_PIXELS, MAX_PICTURE_SIDE};
    let w = drawing.width + 2.0 * PICTURE_PAD;
    let h = drawing.ascent + drawing.descent + 2.0 * PICTURE_PAD;
    let side = MAX_PICTURE_SIDE as f32;
    let mut k = 1.0f32;
    k = k.min(side / (w * em)).min(side / (h * em));
    let pixels = f64::from(w * em) * f64::from(h * em);
    if pixels > MAX_PICTURE_PIXELS as f64 {
        k = k.min(((MAX_PICTURE_PIXELS as f64 / pixels).sqrt()) as f32);
    }
    // a pixel is lost to rounding on each side
    let k = if k < 1.0 { k * 0.999 } else { 1.0 };
    (em * k, zoom * k)
}

/// The layout of a book whose text flows, `None` for any other file.
fn laid(path: &Path) -> Result<Option<std::sync::Arc<crate::book::Laid>>, DecodeError> {
    use crate::book;
    Ok(Some(if crate::fb2::is_fb2(path) {
        book::laid(path, crate::fb2::blocks)?
    } else if crate::epub::is_epub(path) {
        book::laid(path, crate::epub::blocks)?
    } else if crate::html::is_html(path) {
        book::laid(path, crate::html::blocks)?
    } else if crate::docx::is_docx(path) {
        book::laid(path, crate::docx::blocks)?
    } else {
        return Ok(None);
    }))
}

/// The words of a page and the size of the page they are counted in.
fn page_words(path: &Path, page: usize) -> Result<Option<PageWords>, DecodeError> {
    if let Some(laid) = laid(path)? {
        let index = page.min(laid.pages.len().saturating_sub(1));
        return Ok(laid.pages.get(index).map(|p| (p.words.clone(), laid.units())));
    }
    if crate::djvu::is_djvu(path) {
        return crate::djvu::page_words(path, page);
    }
    if crate::pdf::is_pdf(path) {
        let (text, size) = crate::pdf_text::page_words(path, page)?;
        return Ok(Some((text.words, size)));
    }
    Ok(None)
}

/// The words of page `page` from the one at `from` to the one at `to` (points of a picture of `size`, as for [`word_at`]; either may
/// come first), as a phrase, and their boxes in those pixels, one for each line they take: what a finger drawn over a passage picks. The
/// word at `from` is found as [`word_at`] finds it (none there: `None`); the one at `to` is the nearest at any distance, so that a finger
/// taken into a margin or between lines ends the phrase at the word nearest to it. The phrase is the words in the page's order, lines
/// joined by a space and a word broken at a line's end made whole ([`readable`]), without the marks before its first word or after its
/// last (a full stop, a question or an exclamation stays). `None` as [`word_at`] gives it.
pub fn words_between(
    path: &Path,
    page: usize,
    size: (u32, u32),
    from: (u32, u32),
    to: (u32, u32),
) -> Result<Option<(String, Vec<PageBox>)>, DecodeError> {
    let Some((words, units)) = page_words(path, page)? else {
        return Ok(None);
    };
    Ok(between(&words, units, size, from, to))
}

/// The version of the way words are counted ([`Anchor`]): raised whenever a change of the core moves the numbers of words (of a book
/// whose text flows, or of a PDF's or a DjVu's text layer), so that an app keeping anchors knows to find them again by their quote
/// ([`text_of`]). `docs/internal/selection.md`. 2 since 11 December 2026: the cells of an EPUB's or an HTML page's tables are read as
/// its text is (a formula in a cell one word, what the book hides not counted, a list's marks counted). 3 since 12 December 2026:
/// rules by a namespaced attribute (`[epub|type~="..."]`) are honoured, so what they hide or set without a list's mark is not counted
/// (Standard Ebooks' Hamlet: 25 marks of its list of characters gone; `docs/internal/css-cascade.md` "4. Lengths in % and namespaces").
/// 4 since 15 December 2026: a label that floats is a word of its own, apart from the text it touched (a verse's number glued to
/// its line: The Waste Land's 4,618 words now 4,657; `docs/internal/layout.md`, step 6), and text hidden by `visibility: hidden` is
/// not counted (core #426, which moved the numbers of one file of the set and should have raised this then).
pub const COUNT_VERSION: u32 = 4;

/// The version of the way the words of a PDF's text layer are counted ([`Anchor::Fixed`]): our own reading of its text
/// (`pdf_text`), raised as [`COUNT_VERSION`] is when a change moves the numbers. Never raised yet.
pub const PDF_COUNT_VERSION: u32 = 1;

/// The version of the way the words of a DjVu's text layer are counted (its zones, `peekel_djvu::text`). Never raised yet.
pub const DJVU_COUNT_VERSION: u32 = 1;

/// The version of the way the words of the book at `path` are counted, by its kind: [`COUNT_VERSION`] for a book whose text flows,
/// [`PDF_COUNT_VERSION`], [`DJVU_COUNT_VERSION`]; `None` for any other file. An app keeps it with each anchor, and finds the anchor
/// again by its quote ([`find_quotes`]) when it differs: a change of one kind's count does not send the others' marks to be looked for.
/// Told by the file's name and first bytes, nothing laid out.
pub fn count_version(path: &Path) -> Option<u32> {
    if crate::decode::text_flows(path) {
        Some(COUNT_VERSION)
    } else if crate::djvu::is_djvu(path) {
        Some(DJVU_COUNT_VERSION)
    } else if crate::pdf::is_pdf(path) {
        Some(PDF_COUNT_VERSION)
    } else {
        None
    }
}

/// Whether the pages of the book at `path` turn from right to left: an EPUB whose spine says `page-progression-direction="rtl"` (a
/// book in Arabic or Hebrew, vertical Japanese); an app turns its pages the other way (the next on the left, a swipe to the right)
/// and puts a spread's first page on the right. False for any other file. Only the package is read, nothing laid out.
pub fn pages_right_to_left(path: &Path) -> bool {
    crate::epub::is_epub(path) && crate::epub::pages_right_to_left(path)
}

/// How many pages of a PDF or a DjVu [`find_quotes`] reads at most for one quote, outward from the page it was on: the pages near it
/// are read first, and a book of thousands of pages is not read whole for a quote that is not in it.
pub const QUOTE_PAGES: usize = 256;

/// The pages each side of the old one [`find_quotes`] reads in turn for a PDF or a DjVu, until the quote is found with the words
/// round it as they were: its own page and the next, then further.
const QUOTE_RINGS: [usize; 4] = [1, 8, 64, QUOTE_PAGES / 2];

/// The words each side of the old place [`find_quotes`] looks in first in a book whose text flows (a few chapters), before the
/// whole book: a quote found there with the words round it as they were is not looked for further.
const QUOTE_NEAR: usize = 20_000;

/// The most quotes [`find_quotes`] looks for in one call (an app keeps at most a few thousand marks a book); those past it are not
/// looked for (`None`).
pub const MAX_QUOTES: usize = 10_000;

/// A stretch as an app keeps it to find it again ([`find_quotes`]): its text and the words round it, as [`text_of`] gave them when it
/// was marked, and where it was then (the stretch's first word).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Quote {
    pub before: String,
    pub text: String,
    pub after: String,
    pub near: Anchor,
}

/// The stretches of `quotes` found again in the book at `path`, one for each (`None`: not found): marks found again after the core
/// counted the words another way (a new [`count_version`]) or in another copy of the book. Of the places with a quote's text, the
/// one whose words round it match the most, then the one nearest to where it was. The text is compared by its letters and digits
/// only, in lower case (spaces, punctuation, a hyphen at a line's end, a soft hyphen and the signs of a formula left out), so a
/// formula counted as one word where it was a word a token, or a word broken another way, still matches; when the whole text is
/// nowhere (a word inside it read another way now), its first and last letters are found apart, within about its length
/// (`quote::locate_in`).
///
/// A book whose text flows (laid out whole, as for [`text_of`], at the page shape and text size set now; the numbers do not depend on
/// them) is looked in [`QUOTE_NEAR`] words each side of where the quote was first, then whole. A PDF or a DjVu from the quote's page
/// outward, its own page and the next first, at most [`QUOTE_PAGES`] pages (a PDF within its reading's limits of time and letters
/// too, `pdf_text::pages_words`); a page whose text cannot be read is passed over, and the pages read are kept for the next quote.
/// `None` for a text with no letters, an anchor of the other kind of book, and any other file. The work is bounded: at most
/// `quote::MAX_QUOTE` letters of a quote and `quote::MAX_AROUND` round it compared, at `quote::MAX_HITS` places, [`MAX_QUOTES`]
/// quotes.
pub fn find_quotes(path: &Path, quotes: &[Quote]) -> Result<Vec<Option<Stretch>>, DecodeError> {
    let wanted = quotes.get(..quotes.len().min(MAX_QUOTES)).unwrap_or_default();
    let mut out: Vec<Option<Stretch>> = vec![None; quotes.len()];
    if wanted.is_empty() {
        return Ok(out);
    }
    if let Some(laid) = laid(path)? {
        let words = crate::book::numbered_words(&laid.pages);
        let hay = crate::quote::Haystack::new(words.iter().map(|(n, t)| (*n, t.as_str())));
        for (slot, quote) in out.iter_mut().zip(wanted) {
            if let Anchor::Flow { word: old } = quote.near {
                *slot = find_flow(&hay, &words, quote, old);
            }
        }
        return Ok(out);
    }
    let count = if crate::djvu::is_djvu(path) {
        crate::djvu::page_size(path, 0)?.1
    } else if crate::pdf::is_pdf(path) {
        crate::pdf::page_size(path, 0)?.1
    } else {
        return Ok(out);
    };
    let mut pages = std::collections::BTreeMap::new();
    for (slot, quote) in out.iter_mut().zip(wanted) {
        if let Anchor::Fixed { page, word } = quote.near {
            *slot = find_fixed(path, count, &mut pages, quote, (page, word))?;
        }
    }
    Ok(out)
}

/// One quote of [`find_quotes`]: the stretch of `text`, with `before` and `after` round it, found again near `near`.
pub fn find_quote(
    path: &Path,
    before: &str,
    text: &str,
    after: &str,
    near: Anchor,
) -> Result<Option<Stretch>, DecodeError> {
    let quote = Quote {
        before: before.to_string(),
        text: text.to_string(),
        after: after.to_string(),
        near,
    };
    Ok(find_quotes(path, std::slice::from_ref(&quote))?
        .into_iter()
        .next()
        .flatten())
}

/// [`find_quotes`] for one quote in a book whose text flows: `hay` its words by number (`words`), `old` where it was.
fn find_flow(
    hay: &crate::quote::Haystack<usize>,
    words: &[(usize, String)],
    quote: &Quote,
    old: usize,
) -> Option<Stretch> {
    use crate::quote::locate_in;
    let distance = |n: usize| n.abs_diff(old) as u64;
    let at = words.partition_point(|(n, _)| *n < old);
    let near = hay.window(
        at.saturating_sub(QUOTE_NEAR),
        at.saturating_add(QUOTE_NEAR).min(hay.len().saturating_sub(1)),
    );
    let found = locate_in(hay, &near, &quote.before, &quote.text, &quote.after, distance)
        .filter(|f| f.whole)
        .or_else(|| locate_in(hay, &hay.all(), &quote.before, &quote.text, &quote.after, distance))?;
    Stretch::of(Anchor::Flow { word: found.first }, Anchor::Flow { word: found.last })
}

/// The words of the pages of a PDF or a DjVu read so far by [`find_quotes`], by page.
type ReadPages = std::collections::BTreeMap<usize, Vec<Word>>;

/// [`find_quotes`] for one quote in a PDF or a DjVu of `count` pages: the pages read outward from `near`'s ring by ring
/// ([`QUOTE_RINGS`], those of `pages` not read again), the search over the ring's pages in their order after each; the first ring
/// where it is found with all the words round it ends it.
fn find_fixed(
    path: &Path,
    count: usize,
    pages: &mut ReadPages,
    quote: &Quote,
    near: (usize, usize),
) -> Result<Option<Stretch>, DecodeError> {
    use crate::quote::{Haystack, locate_in};
    let (old_page, old_word) = near;
    let distance = |(p, w): (usize, usize)| ((p.abs_diff(old_page) as u64) << 32) | w.abs_diff(old_word) as u64;
    let mut best = None;
    for ring in QUOTE_RINGS {
        let first = old_page.saturating_sub(ring.saturating_sub(1));
        let last = old_page.saturating_add(ring).min(count.saturating_sub(1));
        if count == 0 || first > last {
            break;
        }
        let wanted: Vec<usize> = (first..=last).filter(|p| !pages.contains_key(p)).collect();
        read_fixed(path, &wanted, pages)?;
        let hay = Haystack::new(
            pages
                .range(first..=last)
                .flat_map(|(&page, words)| words.iter().enumerate().map(move |(i, w)| ((page, i), w.text.as_str()))),
        );
        best = locate_in(&hay, &hay.all(), &quote.before, &quote.text, &quote.after, distance);
        // found with all its words round it as they were: no page further on can do better
        if best.is_some_and(|f| f.whole) || (first == 0 && last + 1 >= count) {
            break;
        }
    }
    Ok(best.and_then(|f| {
        let ((p1, w1), (p2, w2)) = (f.first, f.last);
        Stretch::of(
            Anchor::Fixed { page: p1, word: w1 },
            Anchor::Fixed { page: p2, word: w2 },
        )
    }))
}

/// The words of the PDF's or DjVu's pages `wanted` put in `pages` (a page with no text, or whose text cannot be read, as none).
fn read_fixed(path: &Path, wanted: &[usize], pages: &mut ReadPages) -> Result<(), DecodeError> {
    if crate::djvu::is_djvu(path) {
        for &page in wanted {
            let words = match crate::djvu::page_words_in_paragraphs(path, page) {
                Ok((Some((words, _, _)), _)) => words,
                _ => Vec::new(),
            };
            pages.insert(page, words);
        }
    } else {
        let read = crate::pdf_text::pages_words(path, wanted)?;
        for &page in wanted {
            pages.insert(page, Vec::new());
        }
        for (page, text, _) in read {
            pages.insert(page, text.words);
        }
    }
    Ok(())
}

/// Where a word is, so that it is found again at any page shape and text size (`docs/internal/selection.md`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Anchor {
    /// A book whose text flows (FB2, EPUB, HTML, Word): the number of the word in the book's count (the count a page's place is in).
    Flow { word: usize },
    /// A PDF or a DjVu: the page (from 0) and the number of the word in its text layer.
    Fixed { page: usize, word: usize },
}

impl Anchor {
    /// The anchor's order in its book.
    fn key(self) -> (usize, usize) {
        match self {
            Anchor::Flow { word } => (0, word),
            Anchor::Fixed { page, word } => (page, word),
        }
    }

    fn flows(self) -> bool {
        matches!(self, Anchor::Flow { .. })
    }
}

/// A run of whole words, from one to another (both in it): a selection, a highlight, a note's words, a bookmark on a word.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stretch {
    pub from: Anchor,
    pub to: Anchor,
}

impl Stretch {
    /// The stretch from `a` to `b` in the book's order, whichever comes first; `None` for anchors of two kinds.
    pub fn of(a: Anchor, b: Anchor) -> Option<Stretch> {
        if a.flows() != b.flows() {
            return None;
        }
        Some(if a.key() <= b.key() {
            Stretch { from: a, to: b }
        } else {
            Stretch { from: b, to: a }
        })
    }

    fn holds(&self, anchor: Anchor) -> bool {
        anchor.flows() == self.from.flows() && (self.from.key()..=self.to.key()).contains(&anchor.key())
    }
}

/// The words of a page, the anchor of each (`None` for one with no number: a header drawn again, the bar of a row set as a line),
/// and the size of the page they are counted in.
type Anchored = (Vec<Word>, Vec<Option<Anchor>>, (u32, u32));

fn anchored(path: &Path, page: usize) -> Result<Option<Anchored>, DecodeError> {
    if let Some(laid) = laid(path)? {
        let index = page.min(laid.pages.len().saturating_sub(1));
        return Ok(laid.pages.get(index).map(|p| {
            let anchors = p.numbers.iter().map(|n| n.map(|word| Anchor::Flow { word })).collect();
            (p.words.clone(), anchors, laid.units())
        }));
    }
    Ok(page_words(path, page)?.map(|(words, units)| {
        let anchors = (0..words.len())
            .map(|word| Some(Anchor::Fixed { page, word }))
            .collect();
        (words, anchors, units)
    }))
}

/// As [`word_at`], the word at (`x`, `y`) of page `page` drawn at `size`, as an anchor, with its box in those pixels: where a long
/// press starts a stretch. `None` as [`word_at`] gives it, and for a word with no number.
pub fn anchor_at(
    path: &Path,
    page: usize,
    size: (u32, u32),
    x: u32,
    y: u32,
) -> Result<Option<(Anchor, PageBox)>, DecodeError> {
    let Some((words, anchors, units)) = anchored(path, page)? else {
        return Ok(None);
    };
    Ok(nearest_index(&words, units, size, (x, y), true).and_then(|i| {
        let anchor = (*anchors.get(i)?)?;
        Some((anchor, box_of(words.get(i)?.rect, scales(units, size)?, size)))
    }))
}

/// As [`words_between`], the words of page `page` from the one at `from` to the one at `to` (points of a picture of `size`), as a
/// stretch: what a finger drawn over a passage picks. `None` as [`words_between`] gives it.
pub fn stretch_between(
    path: &Path,
    page: usize,
    size: (u32, u32),
    from: (u32, u32),
    to: (u32, u32),
) -> Result<Option<Stretch>, DecodeError> {
    let Some((words, anchors, units)) = anchored(path, page)? else {
        return Ok(None);
    };
    Ok(between_anchors(&words, &anchors, units, size, from, to))
}

/// [`stretch_between`] over the words of a page and their anchors.
fn between_anchors(
    words: &[Word],
    anchors: &[Option<Anchor>],
    units: (u32, u32),
    size: (u32, u32),
    from: (u32, u32),
    to: (u32, u32),
) -> Option<Stretch> {
    let a = nearest_index(words, units, size, from, true)?;
    let b = nearest_index(words, units, size, to, false)?;
    let (a, b) = (a.min(b), a.max(b));
    // the first and the last word between them with a number
    let mut numbered = anchors.get(a..=b)?.iter().flatten();
    let first = *numbered.next()?;
    let last = numbered.last().copied().unwrap_or(first);
    Stretch::of(first, last)
}

/// The boxes of the words of `stretch` on page `page` drawn at `size`, in its pixels, to paint a selection or a highlight: words that
/// stand beside each other on a line are one box with the spaces between them, not across a gap wider than the line is high (the
/// next cell of a table, the next column). Empty for a page the stretch is not on.
pub fn boxes(path: &Path, page: usize, size: (u32, u32), stretch: Stretch) -> Result<Vec<PageBox>, DecodeError> {
    let Some((words, anchors, units)) = anchored(path, page)? else {
        return Ok(Vec::new());
    };
    Ok(boxes_of(&words, &anchors, units, size, stretch))
}

/// [`boxes`] over the words of a page and their anchors.
fn boxes_of(
    words: &[Word],
    anchors: &[Option<Anchor>],
    units: (u32, u32),
    size: (u32, u32),
    stretch: Stretch,
) -> Vec<PageBox> {
    let Some(scale) = scales(units, size) else {
        return Vec::new();
    };
    let mut rects: Vec<peekel_djvu::text::Rect> = Vec::new();
    let mut last: Option<&Word> = None;
    for (word, anchor) in words.iter().zip(anchors) {
        if !anchor.is_some_and(|a| stretch.holds(a)) {
            last = None;
            continue;
        }
        let r = word.rect;
        let joined =
            last.is_some_and(|before| beside(before, word) && r.left - before.rect.right <= (r.bottom - r.top).max(1));
        match rects.last_mut() {
            Some(line) if joined => {
                line.left = line.left.min(r.left);
                line.top = line.top.min(r.top);
                line.right = line.right.max(r.right);
                line.bottom = line.bottom.max(r.bottom);
            }
            _ => rects.push(r),
        }
        last = Some(word);
    }
    rects.into_iter().map(|r| box_of(r, scale, size)).collect()
}

/// The first and the last page `stretch` is on now (from 0), at the page shape and text size set now: to go to a note. `None` for a
/// stretch of the other kind of book, and for any other file.
pub fn pages_of(path: &Path, stretch: Stretch) -> Result<Option<(usize, usize)>, DecodeError> {
    match (stretch.from, stretch.to) {
        (Anchor::Flow { word: from }, Anchor::Flow { word: to }) => {
            Ok(laid(path)?.map(|laid| (crate::book::page_at(&laid, from), crate::book::page_at(&laid, to))))
        }
        (Anchor::Fixed { page: from, .. }, Anchor::Fixed { page: to, .. }) if laid(path)?.is_none() => {
            Ok(Some((from, to)))
        }
        _ => Ok(None),
    }
}

/// How many pages past the one an anchor is on [`next_anchor`] looks at for the next word: pages with no text (a blank page, a
/// picture) are passed over, and a book of blank scans is not read whole.
const LOOK_AHEAD: usize = 4;

/// The paragraph the word at `anchor` is in, as the stretch from its first word to its last: to join two highlights that meet inside
/// one paragraph, and to ask before joining two that meet where one paragraph ends and the next begins. Its ends are words a
/// selection can begin and end at, as [`stretch_between`] picks them: a mark alone at either end (the dash that begins a line of
/// dialogue) is left out of it. `None` when it is not known: an anchor out of the book's words or of the other kind of book, a page
/// with no text, any other file.
///
/// - A book whose text flows: the paragraph as the book has it, over pages when it runs over them; a heading, a line of verse, a
///   line of a table of one column (an epigraph), a table's row set as a line and each cell of a table set as a grid are paragraphs
///   of their own (`book::paragraph_at`).
/// - A DjVu: the paragraph zone of its text layer, where the page has them; where it has none (most pages), as a PDF.
/// - A PDF: from the lines of the page (`paragraphs_by_lines`): a new paragraph after a gap clearly larger than the usual space
///   between lines, at a line set in against the column's left edge, and after a line of justified text that ends well short of the
///   column's right edge. A paragraph of a PDF or a DjVu stays within one page.
pub fn paragraph_of(path: &Path, anchor: Anchor) -> Result<Option<Stretch>, DecodeError> {
    match anchor {
        Anchor::Flow { word } => {
            let Some(laid) = laid(path)? else {
                return Ok(None);
            };
            let Some((from, to)) = crate::book::paragraph_at(&laid, word) else {
                return Ok(None);
            };
            let first = crate::book::page_at(&laid, from);
            let last = crate::book::page_at(&laid, to).max(first);
            let words = crate::book::numbered_words(laid.pages.get(first..=last).unwrap_or_default());
            let mut inside = words
                .iter()
                .filter(|(n, text)| (from..=to).contains(n) && is_word(text))
                .map(|(n, _)| *n);
            let start = inside.next();
            let (from, to) = match (start, inside.next_back().or(start)) {
                (Some(a), Some(b)) => (a, b),
                _ => (from, to),
            };
            Ok(Some(Stretch {
                from: Anchor::Flow { word: from },
                to: Anchor::Flow { word: to },
            }))
        }
        Anchor::Fixed { page, word } => {
            let Some((words, zones)) = fixed_words(path, page)? else {
                return Ok(None);
            };
            Ok(fixed_paragraph(&words, &zones, word).map(|(from, to)| Stretch {
                from: Anchor::Fixed { page, word: from },
                to: Anchor::Fixed { page, word: to },
            }))
        }
    }
}

/// The word after the one at `anchor` in the book's order, as an anchor: to tell whether two highlights meet end to end. The next
/// word a selection can begin at (a mark alone, a dash, is passed over, as [`paragraph_of`] leaves it out); for a PDF or a DjVu,
/// after the last word of a page the first of the next page with words, looked for over a few pages only (`LOOK_AHEAD`). `None` at
/// the end of the book, when there is none so near, for an anchor out of the book's words or of the other kind of book, and for any
/// other file.
pub fn next_anchor(path: &Path, anchor: Anchor) -> Result<Option<Anchor>, DecodeError> {
    match anchor {
        Anchor::Flow { word } => {
            let Some(laid) = laid(path)? else {
                return Ok(None);
            };
            let first = crate::book::page_at(&laid, word.saturating_add(1));
            let end = first.saturating_add(LOOK_AHEAD + 1).min(laid.pages.len());
            let words = crate::book::numbered_words(laid.pages.get(first..end).unwrap_or_default());
            Ok(words
                .iter()
                .find(|(n, text)| *n > word && is_word(text))
                .map(|(n, _)| Anchor::Flow { word: *n }))
        }
        Anchor::Fixed { page, word } => next_fixed(path, page, word),
    }
}

/// [`next_anchor`] for a PDF or a DjVu.
fn next_fixed(path: &Path, page: usize, word: usize) -> Result<Option<Anchor>, DecodeError> {
    let after = |words: &[Word], from: usize| {
        words
            .iter()
            .enumerate()
            .skip(from)
            .find(|(_, w)| one_word(w))
            .map(|(i, _)| i)
    };
    let fixed = |page, word| Some(Anchor::Fixed { page, word });
    if crate::djvu::is_djvu(path) {
        let (found, count) = crate::djvu::page_words_in_paragraphs(path, page)?;
        let Some((words, _, _)) = found.filter(|(words, ..)| word < words.len()) else {
            return Ok(None);
        };
        if let Some(next) = after(&words, word.saturating_add(1)) {
            return Ok(fixed(page, next));
        }
        for next_page in page.saturating_add(1)..count.min(page.saturating_add(1 + LOOK_AHEAD)) {
            // a page further on whose text cannot be read is passed over, as one with none
            if let Ok((Some((words, _, _)), _)) = crate::djvu::page_words_in_paragraphs(path, next_page)
                && let Some(next) = after(&words, 0)
            {
                return Ok(fixed(next_page, next));
            }
        }
        return Ok(None);
    }
    if crate::pdf::is_pdf(path) {
        let pages: Vec<usize> = (page..=page.saturating_add(LOOK_AHEAD)).collect();
        let read = crate::pdf_text::pages_words(path, &pages)?;
        if !read
            .first()
            .is_some_and(|(number, text, _)| *number == page && word < text.words.len())
        {
            return Ok(None);
        }
        return Ok(read.iter().find_map(|(number, text, _)| {
            let from = if *number == page { word.saturating_add(1) } else { 0 };
            after(&text.words, from).and_then(|next| fixed(*number, next))
        }));
    }
    Ok(None)
}

/// The words of a page and the paragraph zone of each (`None` where the file marks none).
type ZonedWords = (Vec<Word>, Vec<Option<usize>>);

/// The words of page `page` of a PDF or a DjVu (a page past the end has none, here) and the paragraph zone of each where the file
/// marks them (a DjVu's text layer; never a PDF); `None` for a page with no text, past the end, and for any other file.
fn fixed_words(path: &Path, page: usize) -> Result<Option<ZonedWords>, DecodeError> {
    if crate::djvu::is_djvu(path) {
        return Ok(crate::djvu::page_words_in_paragraphs(path, page)?
            .0
            .map(|(words, zones, _)| (words, zones)));
    }
    if crate::pdf::is_pdf(path) {
        return Ok(crate::pdf_text::pages_words(path, &[page])?
            .into_iter()
            .next()
            .map(|(_, text, _)| {
                let zones = vec![None; text.words.len()];
                (text.words, zones)
            }));
    }
    Ok(None)
}

/// The first and the last word of the paragraph word `word` of a fixed page is in: by the paragraph zones of the page where it has
/// any, else by its lines (`paragraphs_by_lines`); its ends words a selection can begin and end at, where it has any. `None` for a
/// word out of the page's.
fn fixed_paragraph(words: &[Word], zones: &[Option<usize>], word: usize) -> Option<(usize, usize)> {
    if word >= words.len() {
        return None;
    }
    let of: Vec<Option<usize>> = if zones.len() == words.len() && zones.iter().any(Option::is_some) {
        zones.to_vec()
    } else {
        paragraphs_by_lines(words).into_iter().map(Some).collect()
    };
    let here = *of.get(word)?;
    let from = of[..word].iter().rposition(|p| *p != here).map_or(0, |i| i + 1);
    let to = of[word..]
        .iter()
        .position(|p| *p != here)
        .map_or(of.len(), |i| word + i)
        - 1;
    let mut inside = (from..=to).filter(|&i| words.get(i).is_some_and(one_word));
    let start = inside.next();
    Some(match (start, inside.next_back().or(start)) {
        (Some(a), Some(b)) => (a, b),
        _ => (from, to),
    })
}

/// The paragraph of each of `words` of a page (a number from 0, the same for the words of one paragraph), from the lines they make,
/// for a page whose file does not mark its paragraphs (a PDF; a DjVu with no paragraph zones). The lines are the words beside each
/// other ([`beside`]); a column is a run of lines each below the one before it and across from it. A new paragraph begins:
///
/// - at a new column;
/// - after a gap: the step from a line's top to the next one's is larger than the page's usual step (the median) by more than
///   two-fifths of the line's height (a space between paragraphs, a heading);
/// - at a line set in more than half its height from the column's left edge (its leftmost line) when the line before it is not
///   (a first line's indent; the lines of a block set in as a whole stay one paragraph, its first line a new one);
/// - after a line that ends short of the column's right edge (its rightmost line) by more than three times its height, where the
///   column is justified (at least half its lines, and three or more, end at its right edge): the last line of a paragraph.
///
/// Not told apart: paragraphs with none of these between them (no indent, no space, a last line that fills the line), and the lines
/// of a list with a hanging indent are split after the first. Centred lines of different lengths (a heading of several lines) may be
/// told apart one by one.
fn paragraphs_by_lines(words: &[Word]) -> Vec<usize> {
    use peekel_djvu::text::Rect;
    // the line of each word, and the box of each line
    let mut line_of: Vec<usize> = Vec::with_capacity(words.len());
    let mut lines: Vec<Rect> = Vec::new();
    let mut before: Option<&Word> = None;
    for word in words {
        match lines.last_mut() {
            Some(line) if before.is_some_and(|b| beside(b, word)) => {
                line.left = line.left.min(word.rect.left);
                line.top = line.top.min(word.rect.top);
                line.right = line.right.max(word.rect.right);
                line.bottom = line.bottom.max(word.rect.bottom);
            }
            _ => lines.push(word.rect),
        }
        line_of.push(lines.len() - 1);
        before = Some(word);
    }
    let height = |r: &Rect| i64::from(r.bottom - r.top).max(1);
    let mut steps: Vec<i64> = lines
        .windows(2)
        .map(|pair| i64::from(pair[1].top) - i64::from(pair[0].top))
        .filter(|&step| step > 0)
        .collect();
    steps.sort_unstable();
    let step = steps.get(steps.len() / 2).copied();
    // the columns: a line not below the one before it, or not across from it, begins one
    let mut column_of: Vec<usize> = Vec::with_capacity(lines.len());
    for (i, line) in lines.iter().enumerate() {
        let new = i == 0
            || lines
                .get(i - 1)
                .is_some_and(|b| line.top <= b.top || line.left >= b.right || line.right <= b.left);
        column_of.push(column_of.last().map_or(0, |&c| c + usize::from(new)));
    }
    let columns = column_of.last().map_or(0, |&c| c + 1);
    // each column's left and right edges, and whether it is justified
    let mut edges: Vec<(i64, i64, bool)> = vec![(i64::MAX, i64::MIN, false); columns];
    for (line, &column) in lines.iter().zip(&column_of) {
        let edge = &mut edges[column];
        edge.0 = edge.0.min(i64::from(line.left));
        edge.1 = edge.1.max(i64::from(line.right));
    }
    // how many lines each column has, and how many of them end at its right edge (one pass: a page made to hurt may have a column a
    // line)
    let mut flush: Vec<(usize, usize)> = vec![(0, 0); columns];
    for (line, &column) in lines.iter().zip(&column_of) {
        let at_edge = edges[column].1 - i64::from(line.right) <= height(line) / 2;
        flush[column].0 += 1;
        flush[column].1 += usize::from(at_edge);
    }
    for (edge, (count, flush)) in edges.iter_mut().zip(flush) {
        edge.2 = count >= 3 && flush * 2 >= count;
    }
    let set_in = |line: &Rect, column: usize| i64::from(line.left) - edges[column].0 > height(line) / 2;
    let mut paragraph_of_line: Vec<usize> = Vec::with_capacity(lines.len());
    for (i, line) in lines.iter().enumerate() {
        let column = column_of[i];
        let new = match (i.checked_sub(1).and_then(|b| lines.get(b)), i.checked_sub(1)) {
            (Some(b), Some(bi)) => {
                column_of[bi] != column
                    || step.is_some_and(|step| (i64::from(line.top) - i64::from(b.top)) * 5 > step * 5 + height(b) * 2)
                    || (set_in(line, column) && !set_in(b, column))
                    || (edges[column].2 && edges[column].1 - i64::from(b.right) > height(b) * 3)
            }
            _ => false,
        };
        paragraph_of_line.push(paragraph_of_line.last().map_or(0, |&p| p + usize::from(new)));
    }
    line_of.into_iter().map(|line| paragraph_of_line[line]).collect()
}

/// The text of `stretch`, with up to `around` words before it and after it: (before, the stretch's, after), in reading order, a word
/// broken at a line's end whole: to copy, to share, and to keep as its quote, by which it is found again when the numbers moved. For a
/// PDF or a DjVu the words around it are taken from its first and its last page only. `None` when the stretch has no words in this
/// file.
pub fn text_of(path: &Path, stretch: Stretch, around: usize) -> Result<Option<(String, String, String)>, DecodeError> {
    if let (Anchor::Flow { word: from }, Anchor::Flow { word: to }) = (stretch.from, stretch.to) {
        let Some(laid) = laid(path)? else {
            return Ok(None);
        };
        let first = crate::book::page_at(&laid, from.saturating_sub(around));
        let last = crate::book::page_at(&laid, to.saturating_add(around)).max(first);
        let pages = laid.pages.get(first..=last).unwrap_or_default();
        return Ok(flow_text(&crate::book::numbered_words(pages), from, to, around));
    }
    let (
        Anchor::Fixed {
            page: from_page,
            word: from,
        },
        Anchor::Fixed {
            page: to_page,
            word: to,
        },
    ) = (stretch.from, stretch.to)
    else {
        return Ok(None);
    };
    if laid(path)?.is_some() {
        return Ok(None);
    }
    let mut pages = Vec::new();
    for page in from_page..=to_page {
        let Some((words, _)) = page_words(path, page)? else {
            return Ok(None);
        };
        pages.push(words);
    }
    Ok(fixed_text(&pages, from, to, around))
}

/// [`text_of`] for a book whose text flows, from its words by number (`book::numbered_words`).
fn flow_text(words: &[(usize, String)], from: usize, to: usize, around: usize) -> Option<(String, String, String)> {
    let part = |range: std::ops::Range<usize>| -> String {
        words
            .iter()
            .filter(|(n, _)| range.contains(n))
            .map(|(_, t)| t.as_str())
            .collect::<Vec<_>>()
            .join(" ")
    };
    let inside = part(from..to.saturating_add(1));
    if inside.is_empty() {
        return None;
    }
    Some((
        part(from.saturating_sub(around)..from),
        inside,
        part(to.saturating_add(1)..to.saturating_add(1).saturating_add(around)),
    ))
}

/// [`text_of`] for a PDF or a DjVu: `pages` the words of the stretch's pages, from its first; `from` a word of the first, `to` of the
/// last.
fn fixed_text(pages: &[Vec<Word>], from: usize, to: usize, around: usize) -> Option<(String, String, String)> {
    let last = pages.len().checked_sub(1)?;
    let mut inside: Vec<Word> = Vec::new();
    for (index, words) in pages.iter().enumerate() {
        let start = if index == 0 { from } else { 0 };
        let end = if index == last {
            to.saturating_add(1)
        } else {
            words.len()
        };
        inside.extend(
            words
                .get(start..end.min(words.len()))
                .unwrap_or_default()
                .iter()
                .cloned(),
        );
    }
    if inside.is_empty() {
        return None;
    }
    let first = pages.first()?;
    let before = first
        .get(from.saturating_sub(around)..from.min(first.len()))
        .unwrap_or_default();
    let end = pages.get(last)?;
    let start = to.saturating_add(1).min(end.len());
    let after = end
        .get(start..start.saturating_add(around).min(end.len()))
        .unwrap_or_default();
    Some((phrase(before), phrase(&inside), phrase(after)))
}

/// Words of a fixed page as text: a line a line, joined as [`readable`] joins them (a word broken at a line's end whole).
fn phrase(words: &[Word]) -> String {
    let mut lines: Vec<Vec<&Word>> = Vec::new();
    for word in words.iter().filter(|w| !w.text.trim().is_empty()) {
        match lines.last_mut() {
            Some(line) if line.last().is_some_and(|before| beside(before, word)) => line.push(word),
            _ => lines.push(vec![word]),
        }
    }
    let text = lines
        .iter()
        .map(|line| line.iter().map(|w| w.text.as_str()).collect::<Vec<_>>().join(" "))
        .collect::<Vec<_>>()
        .join("\n");
    readable(&text, &[])
}

/// [`words_between`] over the words of a page counted in `units`.
fn between(
    words: &[Word],
    units: (u32, u32),
    size: (u32, u32),
    from: (u32, u32),
    to: (u32, u32),
) -> Option<(String, Vec<PageBox>)> {
    let first = nearest_index(words, units, size, from, true)?;
    let last = nearest_index(words, units, size, to, false)?;
    let (first, last) = (first.min(last), first.max(last));
    let chosen: Vec<&Word> = words.get(first..=last)?.iter().filter(|w| one_word(w)).collect();
    // the lines: a word that does not stand beside the one before it (not level with it, or back at the left) begins one
    let mut lines: Vec<Vec<&Word>> = Vec::new();
    for word in chosen {
        match lines.last_mut() {
            Some(line) if line.last().is_some_and(|before| beside(before, word)) => line.push(word),
            _ => lines.push(vec![word]),
        }
    }
    let text = lines
        .iter()
        .map(|line| line.iter().map(|w| w.text.as_str()).collect::<Vec<_>>().join(" "))
        .collect::<Vec<_>>()
        .join("\n");
    let text = readable(&text, &[]);
    let text = text
        .trim_start_matches(|c: char| !c.is_alphanumeric())
        .trim_end_matches(|c: char| !c.is_alphanumeric() && !matches!(c, '.' | '!' | '?' | '…'));
    if text.is_empty() {
        return None;
    }
    let scale = scales(units, size)?;
    let boxes = lines
        .iter()
        .filter_map(|line| {
            let rect = line.iter().map(|w| w.rect).reduce(|a, b| peekel_djvu::text::Rect {
                left: a.left.min(b.left),
                top: a.top.min(b.top),
                right: a.right.max(b.right),
                bottom: a.bottom.max(b.bottom),
            })?;
            Some(box_of(rect, scale, size))
        })
        .collect();
    Some((text.to_string(), boxes))
}

/// Whether `word` stands on the same line as `before`, after it: their heights overlap by half the smaller, and it is not left of it.
fn beside(before: &Word, word: &Word) -> bool {
    let (a, b) = (before.rect, word.rect);
    let overlap = a.bottom.min(b.bottom) - a.top.max(b.top);
    let smaller = (a.bottom - a.top).min(b.bottom - b.top).max(1);
    overlap * 2 >= smaller && b.left >= a.left
}

/// The scale from a page counted in `units` to a picture of `size`; `None` when either is empty.
fn scales(units: (u32, u32), size: (u32, u32)) -> Option<(f64, f64)> {
    if units.0 == 0 || units.1 == 0 || size.0 == 0 || size.1 == 0 {
        return None;
    }
    Some((
        f64::from(size.0) / f64::from(units.0),
        f64::from(size.1) / f64::from(units.1),
    ))
}

/// `rect` of a page, at `scale`, as a box of a picture of `size` (kept within it, at least a pixel each way).
fn box_of(rect: peekel_djvu::text::Rect, scale: (f64, f64), size: (u32, u32)) -> PageBox {
    let edge = |v: i32, scale: f64, limit: u32| ((f64::from(v) * scale).round().max(0.0) as u32).min(limit);
    let (left, top) = (edge(rect.left, scale.0, size.0), edge(rect.top, scale.1, size.1));
    let (right, bottom) = (edge(rect.right, scale.0, size.0), edge(rect.bottom, scale.1, size.1));
    PageBox {
        x: left,
        y: top,
        width: right.saturating_sub(left).max(1),
        height: bottom.saturating_sub(top).max(1),
    }
}

/// Whether `word` is one word: not a mark alone (a dash), not a line (a zone of a DjVu text layer whose zones go no deeper).
fn one_word(word: &Word) -> bool {
    is_word(&word.text)
}

/// Whether `text` is one word ([`one_word`]).
fn is_word(text: &str) -> bool {
    let text = bare(text);
    !text.is_empty() && !text.contains(char::is_whitespace)
}

/// Which of `words` (counted in a page of `units`) is nearest to `point` (in the pixels of a picture of `size`): within half a line of
/// it when `within`, else at any distance.
fn nearest_index(
    words: &[Word],
    units: (u32, u32),
    size: (u32, u32),
    point: (u32, u32),
    within: bool,
) -> Option<usize> {
    let (sx, sy) = scales(units, size)?;
    let (px, py) = (f64::from(point.0) / sx, f64::from(point.1) / sy);
    let (index, _) = words
        .iter()
        .enumerate()
        .filter_map(|(i, w)| {
            let r = w.rect;
            let (left, top, right, bottom) = (
                f64::from(r.left),
                f64::from(r.top),
                f64::from(r.right),
                f64::from(r.bottom),
            );
            let away_x = (left - px).max(px - right).max(0.0);
            let away_y = (top - py).max(py - bottom).max(0.0);
            let reach = (bottom - top).max(1.0) * NEAR;
            let away = away_x.hypot(away_y);
            ((!within || away <= reach) && one_word(w)).then_some((i, away))
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))?;
    Some(index)
}

/// The word nearest to `point` (in the pixels of a picture of `size`) among `words` (counted in a page of `units`), within half a line
/// of it, and its box in those pixels.
fn nearest(words: &[Word], units: (u32, u32), size: (u32, u32), point: (u32, u32)) -> Option<(String, PageBox)> {
    let index = nearest_index(words, units, size, point, true)?;
    let word = words.get(index)?;
    Some((
        bare(&word.text).to_string(),
        box_of(word.rect, scales(units, size)?, size),
    ))
}

/// A word without the marks round it: what is not a letter or a digit at its ends (`«Слово,»` is `Слово`; `пол-года` stays).
fn bare(word: &str) -> &str {
    word.trim_matches(|c: char| !c.is_alphanumeric())
}

/// Text for reading aloud from lines: the lines joined by a space, a word broken at a line's end (`сло-` and a line that starts with a
/// small letter) joined again; each of `paragraph` (the marks of a DjVu text layer) a line break; spaces made one, control characters out.
fn readable(text: &str, paragraph: &[char]) -> String {
    let mut out = String::new();
    for block in text.split(|c| paragraph.contains(&c)) {
        let mut joined = String::new();
        for line in block.split('\n') {
            let line: String = line.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
            let line = line.split_whitespace().collect::<Vec<_>>().join(" ");
            if line.is_empty() {
                continue;
            }
            // the head of a word broken at the line's end, without its hyphen
            let head = joined
                .strip_suffix('-')
                .and_then(|before| before.rsplit(' ').next())
                .filter(|head| head.chars().last().is_some_and(char::is_alphabetic))
                .map(str::to_string);
            let first = line.split(' ').next().unwrap_or_default();
            match head {
                // the line starts with the whole word again (a text layer of FineReader's does so): the head goes
                Some(head)
                    if first.chars().count() > head.chars().count()
                        && first.to_lowercase().starts_with(&head.to_lowercase()) =>
                {
                    joined.truncate(joined.len() - head.len() - 1);
                    if !joined.is_empty() && !joined.ends_with(' ') {
                        joined.push(' ');
                    }
                }
                // the tail of the word
                Some(_) if first.chars().next().is_some_and(char::is_lowercase) => {
                    joined.pop();
                }
                _ if !joined.is_empty() => joined.push(' '),
                _ => {}
            }
            joined.push_str(&line);
        }
        if !joined.is_empty() {
            if !out.is_empty() {
                out.push('\n');
            }
            out.push_str(&joined);
        }
    }
    out
}

#[cfg(test)]
#[allow(clippy::expect_used)] // a test that finds no word where it must should stop at once
mod tests {
    use super::*;
    use peekel_djvu::text::Rect;

    fn word(text: &str, left: i32, top: i32, right: i32, bottom: i32) -> Word {
        Word {
            text: text.to_string(),
            rect: Rect {
                left,
                top,
                right,
                bottom,
            },
        }
    }

    #[test]
    fn the_word_pointed_at_or_the_nearest_within_half_a_line() {
        let words = [word("«Hello,", 10, 10, 50, 30), word("world»", 60, 10, 100, 30)];
        // a page of 200 x 100 drawn at twice its size
        let at = |x, y| nearest(&words, (200, 100), (400, 200), (x, y));
        let (text, b) = at(40, 40).expect("a word");
        assert_eq!(text, "Hello");
        assert_eq!(
            b,
            PageBox {
                x: 20,
                y: 20,
                width: 80,
                height: 40
            }
        );
        assert_eq!(at(150, 40).map(|w| w.0).as_deref(), Some("world"));
        // in the gap between them: the nearer
        assert_eq!(at(108, 40).map(|w| w.0).as_deref(), Some("Hello"));
        assert_eq!(at(112, 40).map(|w| w.0).as_deref(), Some("world"));
        // half a line below still; further, nothing
        assert_eq!(at(40, 78).map(|w| w.0).as_deref(), Some("Hello"));
        assert_eq!(at(40, 90), None);
        assert_eq!(at(390, 190), None);
        // a dash alone is no word, nor a line
        assert_eq!(nearest(&[word("—", 0, 0, 10, 10)], (20, 20), (20, 20), (5, 5)), None);
        assert_eq!(
            nearest(&[word("a line of words", 0, 0, 10, 10)], (20, 20), (20, 20), (5, 5)),
            None
        );
        assert_eq!(nearest(&words, (0, 0), (400, 200), (40, 40)), None);
    }

    #[test]
    fn a_phrase_from_one_word_to_another_with_a_box_for_each_line() {
        // two lines of a page of 200 x 100, the first word of the second the end of a word broken at the line's end
        let words = [
            word("«The", 10, 10, 40, 20),
            word("time", 45, 10, 70, 20),
            word("trav-", 75, 10, 100, 20),
            word("eller,", 10, 30, 40, 40),
            word("said", 45, 30, 70, 40),
            word("he.»", 75, 30, 100, 40),
        ];
        // drawn at twice its size
        let at = |from, to| between(&words, (200, 100), (400, 200), from, to);
        let (text, boxes) = at((30, 30), (190, 70)).expect("a phrase");
        assert_eq!(text, "The time traveller, said he.");
        assert_eq!(
            boxes,
            [
                PageBox {
                    x: 20,
                    y: 20,
                    width: 180,
                    height: 20
                },
                PageBox {
                    x: 20,
                    y: 60,
                    width: 180,
                    height: 20
                }
            ]
        );
        // dragged backwards, the same; one word alone, without its marks
        assert_eq!(
            at((190, 70), (30, 30)).map(|p| p.0).as_deref(),
            Some("The time traveller, said he.")
        );
        assert_eq!(at((110, 30), (110, 30)).map(|p| p.0).as_deref(), Some("time"));
        // the end taken into the margin far below: the nearest word still ends it; the start must be at a word
        assert_eq!(
            at((110, 30), (110, 199)).map(|p| p.0).as_deref(),
            Some("time traveller, said")
        );
        assert_eq!(at((110, 120), (190, 70)), None);
        assert_eq!(between(&words, (0, 0), (400, 200), (30, 30), (190, 70)), None);
    }

    #[test]
    fn a_stretch_by_anchors_its_boxes_joined_on_a_line_and_its_text_with_words_around() {
        // two lines of a page of 200 x 100, the second ending in a cell far to the right; the third word a header drawn again (no number)
        let words = [
            word("One", 10, 10, 40, 20),
            word("two", 45, 10, 70, 20),
            word("Key", 75, 10, 100, 20),
            word("four", 10, 30, 40, 40),
            word("five", 45, 30, 70, 40),
            word("far", 150, 30, 180, 40),
        ];
        let anchors: Vec<Option<Anchor>> = [Some(10), Some(11), None, Some(12), Some(13), Some(14)]
            .into_iter()
            .map(|n| n.map(|word| Anchor::Flow { word }))
            .collect();
        let flow = |word| Anchor::Flow { word };
        // drawn at twice its size; dragged backwards from "five" to "two"
        let stretch =
            between_anchors(&words, &anchors, (200, 100), (400, 200), (110, 70), (110, 30)).expect("a stretch");
        assert_eq!(
            stretch,
            Stretch {
                from: flow(11),
                to: flow(13)
            }
        );
        // "One two" one box, the header after it not in it; "four five" one box; "far", across a wide gap, one of its own
        let all = Stretch::of(flow(10), flow(14)).expect("one kind");
        let boxes = boxes_of(&words, &anchors, (200, 100), (400, 200), all);
        assert_eq!(boxes.len(), 3, "{boxes:?}");
        assert_eq!(
            boxes[1],
            PageBox {
                x: 20,
                y: 60,
                width: 120,
                height: 20
            }
        );
        assert!(
            boxes_of(
                &words,
                &anchors,
                (200, 100),
                (400, 200),
                Stretch::of(flow(20), flow(30)).expect("one kind")
            )
            .is_empty()
        );
        // two kinds are no stretch; the order is the book's
        assert_eq!(Stretch::of(flow(1), Anchor::Fixed { page: 0, word: 0 }), None);
        let fixed = |page, word| Anchor::Fixed { page, word };
        assert_eq!(
            Stretch::of(fixed(3, 0), fixed(2, 9)),
            Some(Stretch {
                from: fixed(2, 9),
                to: fixed(3, 0)
            })
        );
        // the text of a flowing book's words by number, with words around
        let numbered: Vec<(usize, String)> = (0..8).map(|n| (n, format!("w{n}"))).collect();
        assert_eq!(
            flow_text(&numbered, 3, 4, 2),
            Some(("w1 w2".to_string(), "w3 w4".to_string(), "w5 w6".to_string()))
        );
        assert_eq!(
            flow_text(&numbered, 0, 0, 5),
            Some((String::new(), "w0".to_string(), "w1 w2 w3 w4 w5".to_string()))
        );
        assert_eq!(flow_text(&numbered, 20, 21, 2), None);
    }

    #[test]
    fn the_text_of_a_stretch_over_two_fixed_pages_with_a_broken_word_whole() {
        let one = vec![
            word("The", 10, 10, 40, 20),
            word("time", 45, 10, 70, 20),
            word("trav-", 75, 10, 100, 20),
        ];
        let two = vec![
            word("eller,", 10, 10, 40, 20),
            word("said", 45, 10, 70, 20),
            word("he.", 75, 10, 100, 20),
        ];
        let pages = vec![one, two];
        assert_eq!(
            fixed_text(&pages, 1, 0, 1),
            Some(("The".to_string(), "time traveller,".to_string(), "said".to_string()))
        );
        assert_eq!(
            fixed_text(&pages[..1], 0, 1, 3),
            Some((String::new(), "The time".to_string(), "trav-".to_string()))
        );
        assert_eq!(fixed_text(&pages[..1], 9, 9, 1), None);
    }

    /// A line of `count` words 10 high from `left` to `right`, its top at `top`.
    fn line(count: usize, left: i32, right: i32, top: i32) -> Vec<Word> {
        let each = (right - left) / count as i32;
        (0..count as i32)
            .map(|i| {
                let end = if i + 1 == count as i32 {
                    right
                } else {
                    left + each * (i + 1) - 4
                };
                word("w", left + each * i, top, end, top + 10)
            })
            .collect()
    }

    #[test]
    fn the_paragraphs_of_a_page_from_its_lines() {
        // a justified column (lines 12 apart from 0 to 300): a paragraph of three lines whose last ends short, one of two with no
        // indent or gap before it; then a second column, beside the first, of a line set in and one not
        let mut words: Vec<Word> = Vec::new();
        words.extend(line(4, 0, 300, 0));
        words.extend(line(4, 0, 300, 12));
        words.extend(line(2, 0, 120, 24));
        words.extend(line(4, 0, 300, 36));
        words.extend(line(4, 0, 300, 48));
        words.extend(line(3, 340, 600, 0));
        words.extend(line(4, 330, 600, 12));
        let of = paragraphs_by_lines(&words);
        assert_eq!(&of[..10], &[0; 10]);
        assert_eq!(&of[10..18], &[1; 8]);
        assert_eq!(&of[18..], &[2; 7]);
        // a column that is not justified: a short line ends no paragraph; a line set in after one that is not begins one
        let mut words: Vec<Word> = Vec::new();
        words.extend(line(4, 0, 300, 0));
        words.extend(line(2, 0, 120, 12));
        words.extend(line(4, 0, 250, 24));
        words.extend(line(4, 20, 300, 36));
        words.extend(line(4, 20, 290, 48));
        assert_eq!(paragraphs_by_lines(&words), [vec![0; 10], vec![1; 8]].concat());
        assert!(paragraphs_by_lines(&[]).is_empty());
    }

    #[test]
    fn a_fixed_paragraph_by_its_zones_or_its_lines_its_ends_words() {
        // "— Yes, he said." in a zone, then "Another." in the next; then the same with no zones, the second line after a gap
        let words = [
            word("—", 0, 0, 10, 10),
            word("Yes,", 15, 0, 40, 10),
            word("he", 45, 0, 60, 10),
            word("said.", 65, 0, 90, 10),
            word("Another.", 0, 12, 50, 22),
        ];
        let zones = [Some(7), Some(7), Some(7), Some(7), Some(9)];
        assert_eq!(fixed_paragraph(&words, &zones, 0), Some((1, 3)));
        assert_eq!(fixed_paragraph(&words, &zones, 2), Some((1, 3)));
        assert_eq!(fixed_paragraph(&words, &zones, 4), Some((4, 4)));
        assert_eq!(fixed_paragraph(&words, &zones, 5), None);
        // with no zones the lines are one paragraph (12 apart, the usual step); a dash alone is a paragraph as it is
        assert_eq!(fixed_paragraph(&words, &[None; 5], 4), Some((1, 4)));
        assert_eq!(fixed_paragraph(&words[..1], &[None], 0), Some((0, 0)));
    }

    #[test]
    fn lines_are_joined_and_a_broken_word_made_whole() {
        assert_eq!(readable("Это сло- \nво и ещё\nстрока.", &[]), "Это слово и ещё строка.");
        // the whole word again after its head: the head goes
        assert_eq!(readable("решение нера-\nнеравенства E", &[]), "решение неравенства E");
        assert_eq!(
            readable("Соответ-\nСоответствующие точки", &[]),
            "Соответствующие точки"
        );
        assert_eq!(readable("Нера-\nнеравенства", &[]), "неравенства");
        // a hyphen before a capital, or after a digit, stays
        assert_eq!(readable("Северо-\nЗапад", &[]), "Северо- Запад");
        assert_eq!(readable("1941-\nгод", &[]), "1941- год");
        // the marks of paragraphs, regions and columns, and the NUL that ends a DjVu page
        assert_eq!(
            readable(
                "One\nline.\u{1f}Two\u{1d}\u{0b}Three\0",
                &['\u{1f}', '\u{1d}', '\u{0b}']
            ),
            "One line.\nTwo\nThree"
        );
        assert_eq!(readable(" \n\t\n", &[]), "");
    }
}
