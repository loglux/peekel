//! A book whose text flows (FB2; EPUB later): its reader turns it into blocks (paragraphs of styled pieces, pictures, the places of the
//! chapters), and they are laid out here into pages of one fixed size, as a printed book is. The size does not follow the window: the
//! viewer scales a page as it scales one of a PDF, so the number of a page stays the same whatever the window, and a spread, the place
//! where the reader stopped, the contents and the search work as they do for PDF and DjVu.
//!
//! The text is set justified with an indent, in a serif font; the words are measured in the font they are drawn in (`measure`), and
//! each word is drawn where the line puts it. A Russian word that does not fit is broken (`hyphen`) when the line would otherwise be
//! stretched much; a line that would have to be stretched too much still is left ragged (an English one, which is not broken).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

use image::RgbaImage;
use peekel_djvu::text::{Rect, Word, locate};

use crate::decode::{ContentsItem, DecodeError};
use crate::guard::unreadable;
use crate::inline::{
    Lift, Unit, break_lines, cut_unit, fit_formulas, font_of, formula_reach, lift_of, piece_width, units_of, words_of,
};
use crate::measure::width;
use crate::page::{Font, Packed, Page, Picture};

#[doc(hidden)]
pub use crate::inline::{WIDTH_SLACK, WidthCheck, check_widths};

/// The page, in points: 6 x 9 inches, a common size of a printed book.
pub const PAGE: (f32, f32) = (432.0, 648.0);
const MARGIN_SIDE: f32 = 44.0;
const MARGIN_TOP: f32 = 46.0;
const MARGIN_BOTTOM: f32 = 54.0;
/// The size of the text of the book, and the height of its line as a multiple of the size.
pub const SIZE: f32 = 11.5;
pub const LEADING: f32 = 1.38;

/// The least and the most height of a line a book's `line-height` is taken at, as multiples of the text's size: a book's `0` or
/// `0.8` would lay lines over one another, a `5` leave a line a page (the author, 13 December 2026: the book's own, within bounds).
const LEAST_LEADING: f32 = 1.0;
const MOST_LEADING: f32 = 2.5;

/// The height of the lines of a paragraph of `style`, as a multiple of its size: the book's (`Style::leading`) within bounds, else
/// the core's `LEADING`.
fn leading_of(style: &Style) -> f32 {
    style
        .leading
        .filter(|l| l.is_finite())
        .map_or(LEADING, |l| l.clamp(LEAST_LEADING, MOST_LEADING))
}
/// How far, in points, a formula made to fit its line may pass the column's edge before it is cut there (the sums of its widths
/// in `f32`).
const CUT_SLACK: f32 = 0.01;
/// The text of the book, in this order of families: a serif one on every system (`fontset` adds the free ones of the same widths).
pub(crate) const SERIF: &str = "Georgia, Times New Roman, serif";
pub(crate) const MONO: &str = "Consolas, Courier New, monospace";
pub(crate) const SANS: &str = "Arial, Helvetica, sans-serif";
/// The indent of the first line of a paragraph, in units of the size.
const INDENT: f32 = 1.6;
/// A line is stretched to the width only while a space grows to at most this many times its own width.
const MOST_STRETCH: f32 = 4.0;
/// The words of a page are counted in these units of a point, for the search's rectangles.
pub(crate) const UNITS: f32 = 4.0;
/// A book of more pages is cut there.
const MAX_PAGES: usize = 50_000;
/// The size of the text the reader may choose, in per cent of the book's own (`set_text_size`), and its step.
pub const TEXT_SIZES: (u32, u32) = (70, 200);
pub const TEXT_SIZE_STEP: u32 = 10;
/// The insets of a paragraph (an epigraph's) take at most this share of the width of the text, so that a large text keeps room.
const MOST_INSET: f32 = 0.4;
const GREY: [u8; 3] = [110, 110, 110];

/// Pictures read at most for one book, one picture's pixels, and the bytes of the files of all of them, kept packed (`Pictures`). A
/// picture past any of them is a grey box; the book still opens. The numbers and why: formats.md, "No limit of pixels for a whole
/// book" (the most a real book of the test corpus had: 1035 pictures, 7.4 million pixels in one, 21 MB of files).
const MAX_IMAGES: usize = 10_000;
/// One picture decoded whole; a sequential JPEG decoded smaller (`decode::reduced_jpeg`) may have up to `decode::MAX_PIXELS`.
const MAX_ONE_IMAGE: u64 = 40_000_000;
/// As much as a PDF the core opens (`pdf::MAX_BYTES`), which is kept whole too.
const MAX_ALL_BYTES: usize = 1024 * 1024 * 1024;
/// The pixels decoded to draw one page, as the pictures' headers say (before they are shrunk): a picture past them on its page is a
/// grey box. Four of the largest pictures; the first picture of a page is always within. It bounds the time of a drawing, not its
/// memory: the pictures are decoded one after another, each shrunk at once. The pictures of the whole book are not counted: none is
/// decoded until its page is drawn, and the decoded ones are kept within `page::DECODED_BYTES`.
const MAX_PAGE_PIXELS: u64 = 4 * MAX_ONE_IMAGE;
/// A picture is kept no larger than this on its longest side: about the pixels of a page as the viewer draws it.
const SHRINK: u32 = 1600;
/// How much smaller a picture just after a heading may be made to stay on the heading's page (`Builder::picture`), and the room the
/// heading needs below it for that (`Builder::picture_start`): else both go to the next page.
const PICTURE_SQUEEZE: f32 = 0.6;

pub(crate) mod index;
mod layout;
mod links;
mod model;
mod opened;
mod settings;
mod table;
pub use index::set_index_dir;
#[allow(unused_imports)]
pub(crate) use index::{index_of, save as save_index};
pub use layout::*;
#[allow(unused_imports)]
pub use links::*;
#[allow(unused_imports)]
pub use model::*;
#[allow(unused_imports)]
pub use opened::*;
#[allow(unused_imports)]
pub use settings::*;
pub(crate) use table::TABLE_BAR;
#[allow(unused_imports)]
use table::*;

#[cfg(test)]
#[allow(clippy::expect_used)] // a test that cannot make its fixture should stop at once
mod tests {
    use super::*;

    fn text(t: &str) -> Block {
        Block::Paragraph {
            spans: vec![Span {
                text: t.to_string(),
                ..Span::default()
            }],
            style: Style::body(),
        }
    }

    /// A span drawing the formula of `markup` (one `math` element) laid out in STIX Two Math; `None` when the math fonts are not
    /// given (`PEEKEL_MATH_FONTS`).
    fn formula_span(markup: &str) -> Option<Span> {
        let font = std::sync::Arc::new(crate::math_font::tests::font_of("STIXTwoMath-Regular.otf")?);
        crate::math_font::choose_for_thread(Some(font));
        let document = crate::xml::parse(markup).expect("the markup");
        let node = document.descendants().find(|n| n.tag_name().name() == "math")?;
        let laid = crate::math::formula(node).laid.expect("laid out");
        Some(Span {
            text: laid.text.clone(),
            formula: Some(laid),
            ..Span::default()
        })
    }

    #[test]
    fn a_formula_is_one_piece_of_a_line_and_its_line_is_made_taller_when_it_is() {
        const M: &str = r#"xmlns="http://www.w3.org/1998/Math/MathML""#;
        let Some(tall) = formula_span(&format!(
            r#"<math {M} display="block"><mfrac><mrow><mi>a</mi><mo>+</mo><mi>b</mi></mrow><mfrac><mn>1</mn><mrow><mn>2</mn><mo>+</mo><mi>c</mi></mrow></mfrac></mfrac></math>"#
        )) else {
            return;
        };
        let small = formula_span(&format!(r#"<math {M}><msup><mi>x</mi><mn>2</mn></msup></math>"#)).expect("laid out");
        let plain = |t: &str| Span {
            text: t.to_string(),
            ..Span::default()
        };
        let words = "word ".repeat(30);
        let paragraph = |formula: Span| Block::Paragraph {
            spans: vec![plain(&words), plain("so "), formula, plain(", then "), plain(&words)],
            style: Style::body(),
        };
        let count = |blocks: &[Block]| words_in(blocks);
        for formula in [tall.clone(), small.clone()] {
            let blocks = vec![paragraph(formula)];
            let laid = lay_out(&blocks, usize::MAX);
            let page = &laid.pages[0];
            assert_eq!(page.page.formulas(), 1);
            // one word with the comma after it, counted the same before and after the layout
            assert!(page.words.iter().any(|w| w.text.ends_with(',') && w.text.len() > 1));
            assert_eq!(numbered_words(&laid.pages).len(), count(&blocks));
        }
        // the tall fraction makes its line taller; x squared fits the line as it is
        let height_of = |formula: Option<Span>| {
            let mut spans = vec![plain(&words), plain("so ")];
            spans.extend(formula);
            spans.extend([plain(", then "), plain(&words)]);
            let laid = lay_out(
                &[Block::Paragraph {
                    spans,
                    style: Style::body(),
                }],
                usize::MAX,
            );
            laid.pages[0].words.last().map_or(0, |w| w.rect.bottom)
        };
        let without = height_of(Some(plain("x")));
        assert_eq!(height_of(Some(small)), without);
        assert!(height_of(Some(tall)) > without + (SIZE * UNITS) as i32);
    }

    #[test]
    fn a_formula_much_wider_than_the_line_is_drawn_smaller_and_cut() {
        const M: &str = r#"xmlns="http://www.w3.org/1998/Math/MathML""#;
        let wide = format!(r#"<math {M}>{}</math>"#, "<mi>x</mi><mo>+</mo>".repeat(40));
        let Some(formula) = formula_span(&wide) else {
            return;
        };
        let blocks = vec![Block::Paragraph {
            spans: vec![formula],
            style: Style::body(),
        }];
        let laid = lay_out(&blocks, usize::MAX);
        assert_eq!(laid.pages[0].page.formulas(), 1);
        assert_eq!(laid.pages[0].words.len(), 1);
        let placed = &laid.pages[0].formulas[0];
        assert!(placed.cut);
        assert_eq!(placed.fit, crate::math::MIN_FIT_SCALE);
        // drawn: its glyphs' outlines are ink on the page (the page holds nothing else but its number)
        let (image, _) = page(&laid, 0).expect("drawn");
        let dark = image.pixels().filter(|p| p.0[0] < 100).count();
        assert!(dark > 1000, "{dark} dark pixels");
    }

    /// The text's room on a page of the book's own shape, in points, and its left edge.
    const ROOM: f32 = PAGE.0 - 2.0 * MARGIN_SIDE;

    /// A span drawing a formula made by hand: one rule filling a box `width` em wide, `ascent` em above its baseline and
    /// `descent` below (STIX Two Math only as the font a formula needs); `None` without the math fonts.
    fn bar(width: f32, ascent: f32, descent: f32) -> Option<Span> {
        use peekel_math::output::drawing::{Item, Rule};
        let font = std::sync::Arc::new(crate::math_font::tests::font_of("STIXTwoMath-Regular.otf")?);
        let drawing = peekel_math::Drawing {
            width,
            ascent,
            descent,
            items: vec![Item::Rule(Rule {
                x: 0.0,
                y: -ascent,
                width,
                height: ascent + descent,
                colour: None,
            })],
            ..peekel_math::Drawing::default()
        };
        Some(Span {
            text: "f".to_string(),
            formula: Some(Arc::new(crate::math::Laid {
                drawing,
                font,
                text: "f".to_string(),
                ink_right: width,
            })),
            ..Span::default()
        })
    }

    /// The style of a formula that is a block of its own (as `epub` makes it): centred, no indent.
    fn display() -> Style {
        Style {
            align: Align::Center,
            indent: false,
            ..Style::body()
        }
    }

    fn close(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-4
    }

    #[test]
    fn a_formula_a_fifth_wider_than_its_line_is_drawn_at_a_fifth_less() {
        // the room in em of the text: 344 / 11.5
        let em = ROOM / SIZE;
        let Some(formula) = bar(1.2 * em, 1.0, 0.5) else {
            return;
        };
        let laid = lay_out(
            &[Block::Paragraph {
                spans: vec![formula],
                style: display(),
            }],
            usize::MAX,
        );
        let placed = &laid.pages[0].formulas[0];
        assert!(close(placed.fit, 1.0 / 1.2), "{}", placed.fit);
        assert!(close(placed.size, SIZE / 1.2));
        assert!(!placed.cut);
        // the whole column: from its left edge to its right
        assert_eq!(placed.rect.left, (MARGIN_SIDE * UNITS) as i32);
        assert!((placed.rect.right - ((MARGIN_SIDE + ROOM) * UNITS) as i32).abs() <= 1);
        assert_eq!(placed.id, FormulaId { word: 0, index: 0 });
        // one a little narrower than its line keeps its size
        let fits = bar(0.99 * em, 1.0, 0.5).expect("the font");
        let laid = lay_out(
            &[Block::Paragraph {
                spans: vec![fits],
                style: display(),
            }],
            usize::MAX,
        );
        assert_eq!(laid.pages[0].formulas[0].fit, 1.0);
    }

    #[test]
    fn the_ink_of_a_formula_ends_before_the_room_after_it() {
        const M: &str = r#"xmlns="http://www.w3.org/1998/Math/MathML""#;
        let Some(span) = formula_span(&format!(r#"<math {M}><mi>x</mi><mspace width="5em"/></math>"#)) else {
            return;
        };
        let laid = span.formula.expect("laid out");
        // x's ink ends within its advance, about half an em; the box goes on for the space
        assert!(laid.ink_right > 0.3 && laid.ink_right < 0.8, "{}", laid.ink_right);
        assert!(laid.drawing.width > 5.0);
    }

    #[test]
    fn room_a_formula_ends_in_is_not_made_smaller_for() {
        // a box twice the line's width, its ink 1.2 times (a table with room after its last cell): fitted by the ink, not cut
        let em = ROOM / SIZE;
        let Some(mut formula) = bar(2.0 * em, 1.0, 0.5) else {
            return;
        };
        if let Some(laid) = &mut formula.formula {
            let mut inked = (**laid).clone();
            inked.ink_right = 1.2 * em;
            *laid = Arc::new(inked);
        }
        let laid = lay_out(
            &[Block::Paragraph {
                spans: vec![formula],
                style: display(),
            }],
            usize::MAX,
        );
        let placed = &laid.pages[0].formulas[0];
        assert!(close(placed.fit, 1.0 / 1.2), "{}", placed.fit);
        assert!(!placed.cut);
        // its box reported up to the column's edge
        assert_eq!(placed.rect.right, ((MARGIN_SIDE + ROOM) * UNITS).ceil() as i32);
    }

    #[test]
    fn a_formula_twice_as_wide_is_drawn_at_two_thirds_and_cut_at_the_column() {
        let em = ROOM / SIZE;
        let Some(formula) = bar(2.0 * em, 1.0, 0.5) else {
            return;
        };
        let laid = lay_out(
            &[Block::Paragraph {
                spans: vec![formula],
                style: display(),
            }],
            usize::MAX,
        );
        let placed = &laid.pages[0].formulas[0];
        assert!(placed.cut);
        assert!(close(placed.fit, 2.0 / 3.0));
        assert!(close(placed.size, SIZE * 2.0 / 3.0));
        // its box ends at the column's edge, where it is cut
        assert_eq!(placed.rect.right, ((MARGIN_SIDE + ROOM) * UNITS).ceil() as i32);
        assert_eq!(laid.pages[0].words[0].rect.right, placed.rect.right);
        // drawn: no ink past the column's edge on its line, and its end faded out (lighter at the edge than at its start)
        let (image, _) = page(&laid, 0).expect("drawn");
        let scale = image.width() as f32 / PAGE.0;
        let row = ((placed.rect.top + placed.rect.bottom) as f32 / 2.0 / UNITS * scale) as u32;
        let edge = ((MARGIN_SIDE + ROOM) * scale) as u32;
        let grey = |x: u32| image.get_pixel(x, row).0[0];
        assert!((edge + 1..image.width()).all(|x| grey(x) > 250), "ink past the column");
        let start = ((MARGIN_SIDE + 1.0) * scale) as u32;
        assert!(grey(start) < 30, "{}", grey(start));
        assert!(grey(edge - 1) > grey(start) + 150, "{} at the edge", grey(edge - 1));
    }

    #[test]
    fn an_inline_formula_too_wide_goes_on_a_line_of_its_own_and_fits_the_whole_line() {
        let em = ROOM / SIZE;
        let plain = |t: &str| Span {
            text: t.to_string(),
            ..Span::default()
        };
        for (wide, fit, cut) in [(1.2, 1.0 / 1.2, false), (2.0, 2.0 / 3.0, true)] {
            let Some(formula) = bar(wide * em, 1.0, 0.5) else {
                return;
            };
            let laid = lay_out(
                &[Block::Paragraph {
                    spans: vec![plain("Some words before it "), formula, plain(" and after.")],
                    style: Style::body(),
                }],
                usize::MAX,
            );
            let page = &laid.pages[0];
            let placed = &page.formulas[0];
            // not the first word, so the whole line's room, not the first line's (which has the indent)
            assert!(close(placed.fit, fit), "{} for {wide}", placed.fit);
            assert_eq!(placed.cut, cut);
            // it starts a line of its own, below the words before it
            assert_eq!(placed.rect.left, (MARGIN_SIDE * UNITS) as i32);
            assert_eq!(placed.id.word, 4);
            let before = &page.words[3];
            assert!(before.rect.bottom <= placed.rect.top + (SIZE * UNITS) as i32);
            assert!(page.words[4].rect.top > before.rect.top);
            assert!(page.words[5].rect.top > page.words[4].rect.top);
        }
    }

    #[test]
    fn the_line_of_a_formula_made_smaller_is_as_tall_as_its_smaller_box() {
        let em = ROOM / SIZE;
        // 4 em above its baseline, 2 below: taller than a line at its own size and made smaller
        let Some(formula) = bar(1.5 * em, 4.0, 2.0) else {
            return;
        };
        let plain = |t: &str| Span {
            text: t.to_string(),
            ..Span::default()
        };
        let laid = lay_out(
            &[
                Block::Paragraph {
                    spans: vec![formula],
                    style: display(),
                },
                Block::Paragraph {
                    spans: vec![plain("After.")],
                    style: display(),
                },
            ],
            usize::MAX,
        );
        let page = &laid.pages[0];
        let placed = &page.formulas[0];
        let drawn = SIZE / 1.5;
        assert!(close(placed.size, drawn));
        // the line's top is the formula's: the room above the baseline grew by what the smaller box needs, no more
        assert!(
            (placed.rect.top - (MARGIN_TOP * UNITS) as i32).abs() <= 1,
            "{}",
            placed.rect.top
        );
        assert!((placed.rect.bottom - placed.rect.top - (6.0 * drawn * UNITS) as i32).abs() <= 2);
        // the line after it starts where the formula's line ends: its box below the formula's foot, by less than a line
        let after = page.words.last().expect("a word after");
        let foot = placed.rect.bottom;
        assert!(
            after.rect.top >= foot - (SIZE * UNITS) as i32 && after.rect.top < foot + (SIZE * LEADING * UNITS) as i32
        );
    }

    #[test]
    fn the_boxes_reported_are_where_the_formulas_are_drawn() {
        let em = ROOM / SIZE;
        let plain = |t: &str| Span {
            text: t.to_string(),
            ..Span::default()
        };
        let (Some(one), Some(two)) = (bar(3.0, 1.0, 0.5), bar(2.0 * em, 1.0, 0.5)) else {
            return;
        };
        let laid = lay_out(
            &[Block::Paragraph {
                spans: vec![plain("Let "), one, plain(" be, and "), two, plain(" too.")],
                style: Style::body(),
            }],
            usize::MAX,
        );
        let page_ = &laid.pages[0];
        assert_eq!(page_.formulas.len(), 2);
        let size = (864, 1296);
        let boxes = crate::reading::formula_boxes(&page_.formulas, laid.units(), size);
        let (image, _) = page_within(&laid, 0, size.0 as usize, size.1 as usize).expect("drawn");
        assert_eq!((image.width(), image.height()), size);
        for b in &boxes {
            // the ink inside the box reported, and none just round it on its own rows
            let d = b.drawn;
            let dark = |x: u32, y: u32| image.get_pixel(x, y).0[0] < 128;
            let inside = (d.x + 2..d.x + d.width - 2)
                .filter(|&x| dark(x, d.y + d.height / 2))
                .count();
            assert!(inside as u32 >= (d.width - 4) * 9 / 10, "{b:?}: {inside}");
            assert!(!dark(d.x.saturating_sub(3), d.y + d.height / 2), "{b:?}");
            assert!(!dark(d.x + d.width / 2, d.y.saturating_sub(3)), "{b:?}");
            assert!(!dark(d.x + d.width / 2, d.y + d.height + 2), "{b:?}");
        }
        let (small, cut) = (boxes[0], boxes[1]);
        assert_eq!((small.cut, small.scale), (false, 1.0));
        assert!(cut.cut && close(cut.scale, 2.0 / 3.0));
        assert_eq!(small.id, FormulaId { word: 1, index: 0 });
        assert_eq!(cut.id.index, 0);
        // the whole size at scale 1, in the page's pixels: 3 em at 11.5 points, the page 432 points wide in 864 pixels
        assert_eq!(small.whole, (69, 35));
        assert_eq!(cut.whole.0, (2.0 * ROOM * 2.0).round() as u32);
    }

    #[test]
    fn a_formula_drawn_alone_at_a_zoom() {
        let Some(formula) = bar(4.0, 1.0, 0.5) else {
            return;
        };
        let laid = lay_out(
            &[Block::Paragraph {
                spans: vec![formula],
                style: display(),
            }],
            usize::MAX,
        );
        let id = laid.pages[0].formulas[0].id;
        // the page drawn 864 pixels wide: 2 pixels a point, 23 an em; at a zoom of 2, 46 an em, a quarter of an em round it
        let (image, zoom) = crate::reading::formula_picture_of(&laid, id, (864, 1296), 2.0)
            .expect("drawn")
            .expect("found");
        assert_eq!(zoom, 2.0);
        assert_eq!((image.width(), image.height()), (207, 92));
        // the bar's ink inside, white round it
        assert!(image.get_pixel(103, 46).0[0] < 30);
        assert!(image.get_pixel(3, 3).0[0] > 250);
        // a formula that is not there
        let none = FormulaId { word: 7, index: 0 };
        assert!(
            crate::reading::formula_picture_of(&laid, none, (864, 1296), 1.0)
                .expect("no error")
                .is_none()
        );
    }

    #[test]
    fn a_long_low_formula_drawn_alone_fills_its_picture_to_the_edges() {
        // 60 terms in a row, low and very long (Peekel TV's own test of it): a picture whose height is rounded to whole pixels was
        // drawn with the aspect kept, the formula narrower and black bands beside it
        const M: &str = r#"xmlns="http://www.w3.org/1998/Math/MathML""#;
        let terms: String = (1..=60)
            .map(|i| format!("<msub><mi>x</mi><mn>{i}</mn></msub><mo>+</mo>"))
            .collect();
        let Some(formula) = formula_span(&format!(
            r#"<math {M} display="block"><mrow>{terms}<mi>y</mi></mrow></math>"#
        )) else {
            return;
        };
        let laid = lay_out(
            &[Block::Paragraph {
                spans: vec![formula],
                style: display(),
            }],
            usize::MAX,
        );
        let id = laid.pages[0].formulas[0].id;
        for size in [(864, 1296), (1200, 1920), (800, 1280)] {
            for zoom in [1.0, 1.3, 2.0, 0.7] {
                let (image, _) = crate::reading::formula_picture_of(&laid, id, size, zoom)
                    .expect("drawn")
                    .expect("found");
                let (w, h) = (image.width(), image.height());
                for y in 0..h {
                    for x in [0, w - 1] {
                        let px = image.get_pixel(x, y).0;
                        assert!(
                            px[3] == 255 && px[0] > 250,
                            "{size:?} zoom {zoom}: ({x}, {y}) of {w}x{h} is {px:?}"
                        );
                    }
                }
                for x in 0..w {
                    for y in [0, h - 1] {
                        let px = image.get_pixel(x, y).0;
                        assert!(
                            px[3] == 255 && px[0] > 250,
                            "{size:?} zoom {zoom}: ({x}, {y}) of {w}x{h} is {px:?}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn a_thousand_em_formula_is_cut_and_its_picture_kept_within_the_limits() {
        const M: &str = r#"xmlns="http://www.w3.org/1998/Math/MathML""#;
        let Some(formula) = formula_span(&format!(
            r#"<math {M} display="block"><mi>x</mi><mspace width="1000em"/><mi>y</mi></math>"#
        )) else {
            return;
        };
        let start = std::time::Instant::now();
        let laid = lay_out(
            &[Block::Paragraph {
                spans: vec![formula],
                style: display(),
            }],
            usize::MAX,
        );
        let placed = &laid.pages[0].formulas[0];
        assert!(placed.cut && placed.fit == crate::math::MIN_FIT_SCALE);
        assert!(placed.laid.drawing.width > 1000.0);
        page(&laid, 0).expect("drawn");
        // asked for a zoom that would make a picture of millions of pixels a side: made smaller to the limits
        let (image, zoom) = crate::reading::formula_picture_of(&laid, placed.id, (864, 1296), 100.0)
            .expect("drawn")
            .expect("found");
        assert!(image.width() <= crate::math::MAX_PICTURE_SIDE && image.height() <= crate::math::MAX_PICTURE_SIDE);
        assert!(u64::from(image.width()) * u64::from(image.height()) <= crate::math::MAX_PICTURE_PIXELS);
        assert!(zoom < 1.0, "{zoom}");
        assert!(start.elapsed() < std::time::Duration::from_secs(10 * u64::from(crate::slack())));
    }

    fn cell(text: &str) -> Cell {
        Cell::plain(text)
    }

    fn row(cells: Vec<Cell>) -> Row {
        Row { cells, head: false }
    }

    /// A cell of spans, one paragraph.
    fn span_cell(spans: Vec<Span>) -> Cell {
        let paragraphs = vec![spans];
        Cell {
            blocks: Cell::blocks_of(&paragraphs),
            paragraphs,
            ..Cell::plain("")
        }
    }

    fn plain_span(text: &str) -> Span {
        Span {
            text: text.to_string(),
            ..Span::default()
        }
    }

    #[test]
    fn a_cell_keeps_the_look_of_its_words_and_counts_them_as_the_text_does() {
        let bold = Span {
            bold: true,
            ..plain_span("Bold")
        };
        let raised = Span {
            raised: true,
            ..plain_span("2")
        };
        let mut head = row(vec![cell("Key"), cell("Value")]);
        head.head = true;
        let mut rows = vec![head];
        for _ in 0..80 {
            rows.push(row(vec![
                span_cell(vec![
                    bold.clone(),
                    plain_span(" and x"),
                    raised.clone(),
                    plain_span(" so"),
                ]),
                cell("plain words\nand a second line"),
            ]));
        }
        let blocks = vec![Block::Table(Table {
            rows,
            ..Table::default()
        })];
        let laid = lay_out(&blocks, usize::MAX);
        assert!(
            laid.pages.len() > 1,
            "the table goes on to another page, its header drawn again"
        );
        // the words counted in the layout are those `words_in` counts, in order, the header drawn again not among them
        let numbered = numbered_words(&laid.pages);
        assert_eq!(numbered.len(), words_in(&blocks));
        assert_eq!(numbered.len(), 2 + 80 * (4 + 6));
        assert!(numbered.iter().any(|(_, w)| w == "x2"));
        // drawn bold where the cell's span is bold, its other words not
        let page = &laid.pages[0].page;
        assert!(page.has_text_with(|text, font| text == "Bold" && font.bold));
        assert!(page.has_text_with(|text, font| text == "and" && !font.bold));
        assert!(page.has_text_with(|text, font| text == "2" && font.size < SIZE * TABLE_TEXT * 0.8));
    }

    #[test]
    fn a_formula_in_a_cell_is_fitted_to_its_cell_and_cut_at_its_edge() {
        let em = ROOM / (SIZE * TABLE_TEXT);
        // twice the width of the text: made as small as it may be, and cut at the edge of its cell
        let Some(wide) = bar(2.0 * em, 1.0, 0.5) else {
            return;
        };
        let table = Table {
            rows: vec![row(vec![cell("2.01"), span_cell(vec![plain_span("So "), wide])])],
            left: 0.0,
            ..Table::default()
        };
        let laid = lay_out(&[Block::Table(table.clone())], usize::MAX);
        let grid = grid_of(&table, ROOM);
        let placed = &laid.pages[0].formulas[0];
        assert!(placed.cut);
        assert!(close(placed.fit, crate::math::MIN_FIT_SCALE));
        // cut at the cell's edge, inside the table
        let edge = MARGIN_SIDE + grid.lefts[2] - TABLE_PAD;
        assert!(
            (placed.rect.right as f32 / UNITS - edge).abs() < 0.5,
            "{:?} {edge}",
            placed.rect
        );
        // a formula a little wider than its cell made smaller to fit it, not cut; the column of the number no wider than it
        let Some(near) = bar(em, 1.0, 0.5) else {
            return;
        };
        let table = Table {
            rows: vec![row(vec![cell("2.01"), span_cell(vec![near])])],
            left: 0.0,
            ..Table::default()
        };
        let laid = lay_out(&[Block::Table(table.clone())], usize::MAX);
        let placed = &laid.pages[0].formulas[0];
        assert!(
            !placed.cut && placed.fit < 1.0 && placed.fit > crate::math::MIN_FIT_SCALE,
            "{}",
            placed.fit
        );
        let grid = grid_of(&table, ROOM);
        assert!(grid.lefts[1] < ROOM / 5.0, "{:?}", grid.lefts);
        // a tall formula makes its row as much taller
        let Some(tall) = bar(2.0, 4.0, 2.0) else {
            return;
        };
        let tall_grid = grid_of(
            &Table {
                rows: vec![row(vec![cell("2.01"), span_cell(vec![tall])])],
                left: 0.0,
                ..Table::default()
            },
            ROOM,
        );
        assert!(tall_grid.rows[0] > SIZE * TABLE_TEXT * 6.0, "{:?}", tall_grid.rows);
    }

    #[test]
    fn a_column_is_as_wide_as_the_formula_in_it_when_the_table_has_room() {
        let Some(formula) = bar(12.0, 1.0, 0.5) else {
            return;
        };
        let table = Table {
            rows: vec![
                row(vec![cell("a"), span_cell(vec![formula.clone()]), cell("b")]),
                row(vec![cell("c"), cell("d"), cell("e")]),
            ],
            left: 0.0,
            ..Table::default()
        };
        let grid = grid_of(&table, ROOM);
        let column = grid.lefts[2] - grid.lefts[1] - 2.0 * TABLE_PAD;
        assert!(column + 0.01 >= 12.0 * SIZE * TABLE_TEXT, "{column}");
        let laid = lay_out(&[Block::Table(table)], usize::MAX);
        assert!(!laid.pages[0].formulas[0].cut && close(laid.pages[0].formulas[0].fit, 1.0));
    }

    #[test]
    fn a_table_is_a_grid_its_columns_as_wide_as_they_need() {
        let mut head = row(vec![
            Cell {
                head: true,
                bold: true,
                ..cell("Name")
            },
            Cell {
                head: true,
                bold: true,
                ..cell("What it is")
            },
        ]);
        head.head = true;
        let table = Table {
            rows: vec![head, row(vec![cell("ab"), cell(&"a long description ".repeat(12))])],
            left: 0.0,
            ..Table::default()
        };
        let room = PAGE.0 - 2.0 * MARGIN_SIDE;
        let grid = grid_of(&table, room);
        assert_eq!(grid.lefts.len(), 3);
        // the whole room, the long column the wider; the long cell wrapped, its row higher
        assert!(
            (grid.lefts[2] - room).abs() < 0.01 && grid.lefts[1] < room / 3.0,
            "{:?}",
            grid.lefts
        );
        assert!(
            grid.cells[3].region.height > SIZE * LEADING * 2.0 && grid.rows[1] > grid.rows[0] * 2.0,
            "{:?}",
            grid.rows
        );
        assert_eq!((grid.head, grid.scale), (1, TABLE_TEXT));
        // a table of short cells is no wider than it needs
        let small = Table {
            rows: vec![row(vec![cell("a"), cell("b")])],
            left: 0.0,
            ..Table::default()
        };
        assert!(grid_of(&small, room).lefts[2] < room / 4.0);
    }

    /// The grid of `table` laid out by the core's own layout of a page (its look the core's own).
    fn grid_in(table: &Table, room: f32) -> Option<Grid> {
        Builder::for_region(PAGE.0, None).grid(table, room, 1000.0)
    }

    fn grid_of(table: &Table, room: f32) -> Grid {
        grid_in(table, room).expect("fits")
    }

    /// The texts each cell of `grid` draws, as drawn (a word broken at a line's end its head with the hyphen, and its tail).
    fn cell_texts(grid: &Grid) -> Vec<String> {
        grid.cells.iter().flat_map(|c| c.region.page.page.texts()).collect()
    }

    #[test]
    fn a_long_word_in_a_cell_is_whole_when_the_table_has_room_and_hyphenated_when_not_cut() {
        // the routing table of Peekel TV's report: "маршрутизато" / "ра" was cut while the last column was half empty
        let bold = |t: &str| Cell {
            bold: true,
            head: true,
            ..cell(t)
        };
        let mut head = row(vec![
            bold("Номер сети"),
            bold("Адрес следующего маршрутизатора"),
            bold("Порт"),
            bold("Расстояние"),
        ]);
        head.head = true;
        let table = Table {
            rows: vec![
                head,
                row(vec![cell("202.101.15.0"), cell("202.101.16.1"), cell("1"), cell("2")]),
            ],
            left: 0.0,
            ..Table::default()
        };
        // the width of a page at the book's text size: every word whole, nothing cut
        let wide = cell_texts(&grid_of(&table, PAGE.0 - 2.0 * MARGIN_SIDE));
        assert!(wide.iter().any(|t| t == "маршрутизатора"), "{wide:?}");
        assert!(!wide.iter().any(|t| t.ends_with('-')), "{wide:?}");
        // at 120 % (the tablet's) the word is too long for any share of the width: broken with a hyphen, nothing cut
        let tablet = cell_texts(&grid_of(&table, (PAGE.0 - 2.0 * MARGIN_SIDE) / 1.2));
        let parts: Vec<&String> = tablet
            .iter()
            .filter(|t| "маршрутизатора".contains(t.trim_end_matches('-')))
            .collect();
        assert!(
            parts.iter().filter(|t| t.ends_with('-')).count() + 1 == parts.len()
                || parts.iter().any(|t| *t == "маршрутизатора"),
            "{tablet:?}"
        );
        // a word longer than `TABLE_WORD` in a room too small for it, found by narrowing: broken with a hyphen, as in the text, not cut
        let long = Table {
            rows: vec![row(vec![cell("сеть"), cell("превысокомногорассмотрительствующий")])],
            left: 0.0,
            ..Table::default()
        };
        let word = "превысокомногорассмотрительствующий";
        let narrow = (100..=344)
            .rev()
            .step_by(4)
            .filter_map(|room| grid_in(&long, room as f32))
            .map(|g| cell_texts(&g))
            .find(|texts| !texts.iter().any(|t| t == word))
            .expect("a room where the word is broken");
        let parts: Vec<&String> = narrow.iter().filter(|t| t.as_str() != "сеть").collect();
        assert!(parts.len() > 1, "{narrow:?}");
        assert!(parts[..parts.len() - 1].iter().all(|t| t.ends_with('-')), "{narrow:?}");
        assert_eq!(
            parts.iter().map(|t| t.trim_end_matches('-')).collect::<String>(),
            word,
            "{narrow:?}"
        );
    }

    #[test]
    fn numbers_stand_in_a_block_centred_in_their_column_and_the_header_is_shaded_with_a_line_under_it() {
        assert_eq!(
            [
                "1",
                "-2,5",
                "12 345",
                "3.14",
                "50 %",
                "\u{2014}",
                "202.101.15.0",
                "01.02.2020",
                "v1",
                "1-2",
                ""
            ]
            .map(number_like),
            [
                Some(true),
                Some(true),
                Some(true),
                Some(true),
                Some(true),
                Some(false),
                None,
                None,
                None,
                None,
                None
            ]
        );
        let mut head = row(vec![
            Cell {
                head: true,
                bold: true,
                ..cell("Номер сети")
            },
            Cell {
                head: true,
                bold: true,
                ..cell("Расстояние")
            },
            Cell {
                head: true,
                bold: true,
                ..cell("Год")
            },
        ]);
        head.head = true;
        let table = Table {
            rows: vec![
                head,
                row(vec![cell("202.101.15.0"), cell("1"), cell("1998")]),
                row(vec![cell("202.101.16.0"), cell("\u{2014}"), cell("12")]),
            ],
            left: 0.0,
            ..Table::default()
        };
        let grid = grid_of(&table, PAGE.0 - 2.0 * MARGIN_SIDE);
        let places: Vec<Place> = grid.cells.iter().map(|c| c.place).collect();
        // the header's cells centred by their paragraphs (`cell_blocks`), not by a place of the grid
        assert_eq!(places[..3], [Place::Left; 3]);
        // addresses to the left; one digit and a dash in one block; years of two lengths in a block as wide as the longer
        assert_eq!((places[3], places[6]), (Place::Left, Place::Left));
        let block = |i: usize| match places[i] {
            Place::Number(b) => b,
            other => panic!("{other:?}"),
        };
        assert!(
            block(4) == block(7) && block(5) == block(8) && block(5) > block(4),
            "{places:?}"
        );
        // on the page: a shade behind each header cell, a line under the header
        let laid = lay_out(&[Block::Table(table.clone())], usize::MAX);
        assert_eq!(laid.pages[0].page.filled(TABLE_HEAD_SHADE), 3);
        assert_eq!(laid.pages[0].page.lines_of(TABLE_HEAD_LINE), 1);
        // a header the book sets as a first row of bold cells (`<td><b>`): a header too, shaded, its cells where the book puts them
        let mut bold_row = table.clone();
        for cell in &mut bold_row.rows[0].cells {
            cell.head = false;
        }
        bold_row.rows[0].head = false;
        let grid = grid_of(&bold_row, PAGE.0 - 2.0 * MARGIN_SIDE);
        assert_eq!(grid.head, 1);
        assert!(grid.cells[..3].iter().all(|c| c.head && c.place == Place::Left));
        assert!(matches!(grid.cells[4].place, Place::Number(_)));
        let laid = lay_out(&[Block::Table(bold_row.clone())], usize::MAX);
        assert_eq!(laid.pages[0].page.filled(TABLE_HEAD_SHADE), 3);
        // not when a cell of that row is not bold
        bold_row.rows[0].cells[1].bold = false;
        assert_eq!(grid_of(&bold_row, PAGE.0 - 2.0 * MARGIN_SIDE).head, 0);
    }

    #[test]
    fn a_cell_the_book_aligns_stands_where_it_says_across_and_down() {
        // a row made high by its first cell; the others say where their one word goes
        let placed = |align: Option<Align>, valign: VAlign| Cell {
            align,
            valign,
            ..cell("w")
        };
        let table = Table {
            rows: vec![
                row(vec![
                    cell("one\ntwo\nthree\nfour"),
                    placed(Some(Align::Right), VAlign::Bottom),
                    placed(Some(Align::Center), VAlign::Middle),
                    placed(None, VAlign::Top),
                ]),
                // a row below that makes the columns of the word wider than it
                row(vec![
                    cell("x"),
                    cell("widewidewide"),
                    cell("widewidewide"),
                    cell("widewidewide"),
                ]),
            ],
            left: 0.0,
            ..Table::default()
        };
        let grid = grid_of(&table, PAGE.0 - 2.0 * MARGIN_SIDE);
        let places: Vec<Place> = grid.cells.iter().map(|c| c.place).collect();
        // the cells' own alignment is their paragraphs' (`cell_blocks`): the grid places them all at the left of their content
        assert_eq!(places[1..4], [Place::Left; 3]);
        let laid = lay_out(&[Block::Table(table)], usize::MAX);
        let words: Vec<_> = laid.pages[0].words.iter().filter(|w| w.text == "w").collect();
        let one = laid.pages[0]
            .words
            .iter()
            .find(|w| w.text == "one")
            .expect("the first line");
        let four = laid.pages[0]
            .words
            .iter()
            .find(|w| w.text == "four")
            .expect("the last line");
        let [right, centre, left] = words[..] else {
            panic!("{words:?}")
        };
        // down: at the foot with the last line, in the middle, at the top with the first
        // (a word put from its cell's region may be a unit of a quarter point off: its place is rounded once more)
        assert!((right.rect.top - four.rect.top).abs() <= 1 && (left.rect.top - one.rect.top).abs() <= 1);
        assert!(centre.rect.top > one.rect.top && centre.rect.top < four.rect.top);
        // across: each cell's word against its cell's edges (half the room between the edges and the word, in the middle)
        // (in points from the left of the first cell's text, which is at its left)
        let origin = one.rect.left as f32 / UNITS;
        let edges = |c: usize| {
            (
                grid.lefts[c] - grid.lefts[0],
                grid.lefts[c + 1] - grid.lefts[0] - 2.0 * TABLE_PAD,
            )
        };
        let at = |x: i32| x as f32 / UNITS - origin;
        let ((l1, r1), (l2, r2), (l3, _)) = (edges(1), edges(2), edges(3));
        assert!((at(right.rect.right) - r1).abs() < 1.0, "{} {r1}", at(right.rect.right));
        assert!(at(right.rect.left) > l1 + 1.0);
        assert!(((at(centre.rect.left) - l2) - (r2 - at(centre.rect.right))).abs() < 1.0);
        assert!((at(left.rect.left) - l3).abs() < 1.0);
    }

    #[test]
    fn cells_that_span_columns_and_rows_take_their_places() {
        let wide = Cell {
            columns: 2,
            ..cell("both")
        };
        let tall = Cell {
            rows: 2,
            ..cell("tall")
        };
        let table = Table {
            rows: vec![
                row(vec![tall, wide]),
                row(vec![cell("x"), cell("y")]),
                row(vec![cell("p"), cell("q"), cell("r")]),
            ],
            left: 0.0,
            ..Table::default()
        };
        let grid = grid_of(&table, 300.0);
        let at: Vec<(usize, usize, usize, usize)> = grid
            .cells
            .iter()
            .map(|c| (c.row, c.column, c.rows, c.columns))
            .collect();
        assert_eq!(
            at,
            [
                (0, 0, 2, 1),
                (0, 1, 1, 2),
                (1, 1, 1, 1),
                (1, 2, 1, 1),
                (2, 0, 1, 1),
                (2, 1, 1, 1),
                (2, 2, 1, 1)
            ]
        );
        // the two rows the tall cell spans are kept together
        assert_eq!((grid.group_end(0), grid.group_end(2)), (2, 3));
    }

    #[test]
    fn a_wide_table_is_made_smaller_and_a_word_too_long_for_its_column_is_cut() {
        let words = |n: usize| (0..n).map(|i| cell(&format!("Column{i}"))).collect::<Vec<_>>();
        let room = PAGE.0 - 2.0 * MARGIN_SIDE;
        // too wide at its size, not at 0.7 of it
        let mut columns = 1;
        let smaller = loop {
            let table = Table {
                rows: vec![row(words(columns))],
                left: 0.0,
                ..Table::default()
            };
            let grid = grid_of(&table, room);
            if grid.scale < TABLE_TEXT {
                break grid;
            }
            columns += 1;
        };
        assert!(smaller.scale >= TABLE_SMALLEST && (smaller.lefts[columns] - room).abs() < 0.01);
        // past that, none (the table is set a row a line)
        let table = Table {
            rows: vec![row(words(columns * 3))],
            left: 0.0,
            ..Table::default()
        };
        assert!(grid_in(&table, room).is_none());
        // an address longer than `TABLE_WORD` does not take the room of the others: it is cut in its cell
        let table = Table {
            rows: vec![row(vec![cell("short"), cell(&"www.example.org/".repeat(6))])],
            left: 0.0,
            ..Table::default()
        };
        let grid = grid_of(&table, room);
        assert_eq!(grid.scale, TABLE_TEXT);
        let address = grid.cells[1].region.page.page.texts();
        assert!(address.len() > 1, "{address:?}");
    }

    /// A table written right to left has its first column on the right (CSS 2.1 §17.5), its words still counted in the order of
    /// the text
    #[test]
    fn a_table_right_to_left_has_its_first_column_on_the_right() {
        let table = |rtl: bool| Table {
            rows: vec![row(vec![cell("first"), cell("second")])],
            left: 0.0,
            rtl,
            ..Table::default()
        };
        let x_of = |laid: &Laid, word: &str| {
            laid.pages[0]
                .words
                .iter()
                .find(|w| w.text == word)
                .map(|w| w.rect.left)
                .expect("the word")
        };
        let ltr = lay_out(&[Block::Table(table(false))], usize::MAX);
        let rtl = lay_out(&[Block::Table(table(true))], usize::MAX);
        assert!(x_of(&ltr, "first") < x_of(&ltr, "second"));
        assert!(x_of(&rtl, "first") > x_of(&rtl, "second"));
        let order = |laid: &Laid| {
            numbered_words(&laid.pages)
                .into_iter()
                .map(|(_, w)| w)
                .collect::<Vec<_>>()
        };
        assert_eq!(order(&ltr), order(&rtl));
    }

    /// A row whose pictures make it taller than a page keeps its table a grid, the pictures left out of its cells (for now, until a
    /// row is broken across pages), not the whole table set a row a line (the Tractatus's seven figures in one cell)
    #[test]
    fn a_row_its_pictures_make_taller_than_a_page_keeps_them_and_the_table_a_grid() {
        let picture = || {
            Block::Picture(
                Some(Picture::Pixels(Arc::new(RgbaImage::new(100, 200)))),
                Fit::default(),
            )
        };
        let mut tall = cell("figures");
        tall.blocks.extend((0..6).map(|_| picture()));
        let table = Table {
            rows: vec![row(vec![cell("1"), tall]), row(vec![cell("2"), cell("text")])],
            left: 0.0,
            ..Table::default()
        };
        let builder = Builder::for_region(PAGE.0, None);
        // the row is taller than the page, and broken across pages when laid out (`put_broken_row`): the grid kept, its pictures in it
        let grid = builder.grid(&table, 300.0, 500.0).expect("a grid");
        assert_eq!(grid.cells.len(), 4);
        assert!(grid.rows[0] > 500.0, "{}", grid.rows[0]);
    }

    #[test]
    fn letter_spacing_widens_a_word_by_its_letters_and_words_by_their_spaces() {
        let plain = Font::default();
        let spaced = Font {
            letter_spacing: 2.0,
            word_spacing: 5.0,
            ..Font::default()
        };
        // 2 points after each of its five letters
        let word = crate::measure::width("Hello", &spaced) - crate::measure::width("Hello", &plain);
        assert!((word - 10.0).abs() < 0.01, "{word}");
        // and 5 more after the space
        let two = crate::measure::width("a b", &spaced) - crate::measure::width("a b", &plain);
        assert!((two - (3.0 * 2.0 + 5.0)).abs() < 0.01, "{two}");
        // a span's spacing (in its size) made points of its font's size
        let span = Span {
            letter_spacing: 0.1,
            text: "x".into(),
            ..Span::default()
        };
        let font = font_of(&span, &Style::body());
        assert!((font.letter_spacing - 0.1 * font.size).abs() < 0.001);
        // a paragraph set with spacing is wider, and its words are the same
        let lay = |spacing: f32| {
            lay_out(
                &[Block::Paragraph {
                    spans: vec![Span {
                        letter_spacing: spacing,
                        text: "Spaced capitals of a heading".into(),
                        ..Span::default()
                    }],
                    style: Style::body(),
                }],
                usize::MAX,
            )
        };
        let (narrow, wide) = (lay(0.0), lay(0.2));
        let right = |laid: &Laid| laid.pages[0].words.iter().map(|w| w.rect.right).max().unwrap_or(0);
        assert!(right(&wide) > right(&narrow));
        assert_eq!(narrow.pages[0].text, wide.pages[0].text);
    }

    #[test]
    fn cells_apart_stand_their_spacing_apart_and_collapsed_lines_are_one() {
        let line = |width: f32| {
            Some(Edge {
                colour: [0, 0, 0],
                width,
            })
        };
        let bordered = |text: &str, width: f32| Cell {
            edges: [line(width); 4],
            ..cell(text)
        };
        let table = |spacing: Option<(f32, f32)>| Table {
            rows: vec![
                row(vec![bordered("a", 1.0), bordered("b", 2.0)]),
                row(vec![bordered("c", 1.0), bordered("d", 1.0)]),
            ],
            own_lines: true,
            spacing,
            ..Table::default()
        };
        let builder = Builder::for_region(PAGE.0, None);
        // apart (CSS 2.1 §17.6.1): 2 points before the first column, between the columns and after the last; above each row
        let apart = builder.grid(&table(Some((2.0, 3.0))), 300.0, 500.0).expect("a grid");
        let close = builder.grid(&table(None), 300.0, 500.0).expect("a grid");
        assert_eq!(apart.lefts[0], 2.0);
        assert_eq!(apart.gap, (2.0, 3.0));
        assert!((apart.rows[0] - close.rows[0] - 3.0).abs() < 0.01);
        // each cell keeps its four lines
        assert!(apart.cells.iter().all(|c| c.edges.iter().all(Option::is_some)));
        // collapsed (§17.6.2.1): where "a" meets "b", b's wider line wins; where "c" meets "d", as wide, the left one, c's
        let at = |text_row: usize, column: usize| {
            close
                .cells
                .iter()
                .find(|c| c.row == text_row && c.column == column)
                .expect("a cell")
        };
        assert!(at(0, 0).edges[1].is_none() && at(0, 1).edges[3].is_some());
        assert!(at(1, 0).edges[1].is_some() && at(1, 1).edges[3].is_none());
        // and where a row meets the one under it: "a" over "c", as wide, the top one's; "b" (2) over "d" (1), b's
        assert!(at(0, 0).edges[2].is_some() && at(1, 0).edges[0].is_none());
        assert!(at(0, 1).edges[2].is_some() && at(1, 1).edges[0].is_none());
    }

    #[test]
    fn a_row_taller_than_a_page_is_broken_across_pages_its_words_once_and_in_order() {
        // a speech of a play set as a table (Hamlet of Standard Ebooks): the speaker, and a speech of many lines
        let speech: Vec<String> = (0..60).map(|i| format!("line{i} of the speech")).collect();
        let paragraphs: Vec<Vec<Span>> = speech
            .iter()
            .map(|l| {
                vec![Span {
                    text: l.clone(),
                    ..Span::default()
                }]
            })
            .collect();
        let long = Cell {
            blocks: Cell::blocks_of(&paragraphs),
            paragraphs,
            ..Cell::plain("")
        };
        let table = Table {
            rows: vec![
                row(vec![cell("HAMLET."), long]),
                row(vec![cell("HORATIO."), cell("after")]),
            ],
            ..Table::default()
        };
        let blocks = vec![text("Before."), Block::Table(table), text("End.")];
        let laid = lay_out(&blocks, usize::MAX);
        assert!(laid.pages.len() >= 2, "{} pages", laid.pages.len());
        // a grid, not a row a line with bars
        let all: String = laid.pages.iter().map(|p| p.text.as_str()).collect();
        assert!(!all.contains(TABLE_BAR), "{all}");
        // every line of the speech once, in order, and the speech goes on to a page after the first
        let mut at = 0;
        for line in &speech {
            let found = all[at..].find(line.as_str()).unwrap_or_else(|| panic!("{line}"));
            at += found + line.len();
            assert_eq!(
                all.matches(&format!("{line} ")).count() + all.matches(&format!("{line}\n")).count(),
                1,
                "{line}"
            );
        }
        assert!(laid.pages[1..].iter().any(|p| p.text.contains("line59")));
        // the words numbered as the text counts them: each counted word once, the places of the pages in order
        let numbers: Vec<usize> = laid
            .pages
            .iter()
            .flat_map(|p| p.numbers.iter().flatten().copied())
            .collect();
        let mut seen = numbers.clone();
        seen.sort_unstable();
        seen.dedup();
        assert_eq!(seen.len(), words_in(&blocks), "{} numbers", seen.len());
        assert!(laid.pages.windows(2).all(|p| p[0].place <= p[1].place));
        // no word below the page's foot
        for page in &laid.pages {
            for word in &page.words {
                assert!(
                    (word.rect.bottom as f32) / UNITS <= page.page.height + 0.5,
                    "{}",
                    word.text
                );
            }
        }
    }

    #[test]
    fn a_long_table_goes_on_to_the_next_page_with_its_header_and_its_words_are_counted_once() {
        let mut head = row(vec![
            Cell {
                head: true,
                bold: true,
                ..cell("Key")
            },
            Cell {
                head: true,
                bold: true,
                ..cell("Value")
            },
        ]);
        head.head = true;
        let mut rows = vec![head];
        rows.extend((0..80).map(|i| row(vec![cell(&format!("k{i}")), cell(&format!("v{i} more"))])));
        let blocks = vec![
            text("Before."),
            Block::Table(Table {
                rows,
                ..Table::default()
            }),
            text("After."),
        ];
        let laid = lay_out(&blocks, usize::MAX);
        assert!(laid.pages.len() > 2, "{} pages", laid.pages.len());
        // each page of it starts with the header; every row once, in order
        for page in &laid.pages[1..laid.pages.len() - 1] {
            assert!(
                page.text.starts_with("Key Value\n"),
                "{:?}",
                &page.text[..20.min(page.text.len())]
            );
        }
        let all: String = laid.pages.iter().map(|p| p.text.as_str()).collect();
        for i in 0..80 {
            assert_eq!(all.matches(&format!("k{i} v{i} more\n")).count(), 1, "row {i}");
        }
        // the places: the words of the text, the header once (as `words_in` counts them before the laying out)
        let last = laid.pages.last().expect("pages");
        assert!(last.text.contains("After."));
        assert_eq!(words_in(&blocks), 1 + 2 + 80 * 3 + 1);
        let parts = parts(&blocks);
        assert_eq!(parts.len(), 1);
        assert!(laid.pages.windows(2).all(|p| p[0].place <= p[1].place));
        // and a page that starts inside the table starts at the place of its first row of the text, not of the header drawn again
        let second = &laid.pages[1];
        let first_key = second
            .text
            .lines()
            .nth(1)
            .and_then(|l| l.split(' ').next())
            .unwrap_or("");
        let row: usize = first_key.trim_start_matches('k').parse().expect("a row");
        assert_eq!(second.place, 1 + 2 + row * 3);
    }

    #[test]
    fn each_word_has_its_number_in_the_books_count_the_same_at_any_shape_and_size() {
        // words broken at a line's end, a word wider than a line cut into pieces, a table going on to another page with its header
        let paragraph =
            "Internationalisation of extraordinarily incomprehensible characteristics, again and again. ".repeat(12);
        let long = format!(
            "A link: https://example.org/{} ends here.",
            "abcdefghij0123456789".repeat(8)
        );
        let mut head = row(vec![
            Cell {
                head: true,
                ..cell("Key")
            },
            cell("Value"),
        ]);
        head.head = true;
        let mut rows = vec![head];
        rows.extend((0..60).map(|i| row(vec![cell(&format!("k{i}")), cell(&format!("v{i} more"))])));
        let mut blocks: Vec<Block> = (0..6).map(|_| text(&paragraph)).collect();
        blocks.push(text(&long));
        blocks.push(Block::Table(Table {
            rows,
            ..Table::default()
        }));
        blocks.push(text("After."));
        let count = words_in(&blocks);
        let own = lay_out(&blocks, usize::MAX);
        let wide = lay_out_on(&blocks, usize::MAX, 100, page_for(Some((1920, 1080))));
        let large = lay_out_at(&blocks, usize::MAX, 200);
        for laid in [&own, &wide, &large] {
            assert!(laid.pages.iter().all(|p| p.numbers.len() == p.words.len()));
            // each page's place is the number of its first numbered word, or less (a header drawn again comes first), or one more
            // (the page starts with the tail of a word broken on the page before: that word's number)
            for page in &laid.pages {
                if let Some(first) = page.numbers.iter().flatten().next() {
                    assert!(page.place <= *first + 1, "{} against {first}", page.place);
                }
            }
        }
        let words = numbered_words(&own.pages);
        assert_eq!(
            words.iter().map(|w| w.0).collect::<Vec<_>>(),
            (0..count).collect::<Vec<_>>()
        );
        assert_eq!(numbered_words(&wide.pages), words);
        assert_eq!(numbered_words(&large.pages), words);
        // a word made whole, the long one joined, the header once
        assert!(words.iter().any(|w| w.1 == "incomprehensible"));
        assert!(
            words
                .iter()
                .any(|w| w.1.starts_with("https://example.org/abcdefghij") && w.1.len() > 160)
        );
        assert_eq!(words.iter().filter(|w| w.1 == "Key").count(), 1);
        assert!(
            wide.pages
                .iter()
                .flat_map(|p| &p.words)
                .filter(|w| w.text == "Key")
                .count()
                > 1
        );
    }

    /// A picture's used size by CSS 2.1 §10 (as WeasyPrint's `replaced.py` has it): its own when the book gives none; a width or a
    /// height given and the other by its ratio; with both `auto`, the `min-` and `max-` of both kept with its ratio where they can be
    #[test]
    fn a_pictures_size_is_the_one_its_book_gives_with_its_ratio_kept() {
        let own = (200.0, 100.0);
        let size = |fit: Fit| replaced_size(own, &fit, 400.0, 1.0);
        assert_eq!(size(Fit::default()), (200.0, 100.0));
        // a width (in points, or a share of the room) and the height by the ratio; a height and the width by it
        assert_eq!(
            size(Fit {
                width: Some((30.75, 0.0)),
                ..Fit::default()
            }),
            (30.75, 15.375)
        );
        assert_eq!(
            size(Fit {
                width: Some((0.0, 0.25)),
                ..Fit::default()
            }),
            (100.0, 50.0)
        );
        assert_eq!(
            size(Fit {
                height: Some(10.0),
                ..Fit::default()
            }),
            (20.0, 10.0)
        );
        // both given: each as given (a picture its book stretches)
        assert_eq!(
            size(Fit {
                width: Some((30.75, 0.0)),
                height: Some(10.5),
                ..Fit::default()
            }),
            (30.75, 10.5)
        );
        // both `auto`: `max-width: 50%` narrows it with its ratio; a `max-height` too; past both, the one it passes more
        assert_eq!(
            size(Fit {
                max_width: Some((0.0, 0.25)),
                ..Fit::default()
            }),
            (100.0, 50.0)
        );
        assert_eq!(
            size(Fit {
                max_height: Some(20.0),
                ..Fit::default()
            }),
            (40.0, 20.0)
        );
        assert_eq!(
            size(Fit {
                max_width: Some((150.0, 0.0)),
                max_height: Some(50.0),
                ..Fit::default()
            }),
            (100.0, 50.0)
        );
        // a `min-width` past it: wider, with its ratio
        assert_eq!(
            size(Fit {
                min_width: Some((300.0, 0.0)),
                ..Fit::default()
            }),
            (300.0, 150.0)
        );
        // a width given and a `max-width` below it: the `max-width`
        assert_eq!(
            size(Fit {
                width: Some((300.0, 0.0)),
                max_width: Some((120.0, 0.0)),
                ..Fit::default()
            }),
            (120.0, 60.0)
        );
    }

    /// A heading and the picture after it stay together with the text the picture begins, wherever on the page the heading
    /// falls: the heading goes on with them, or the picture is made a little smaller to stay under it; never a heading alone at
    /// the foot of a page.
    #[test]
    fn a_heading_stays_with_the_picture_after_it_and_the_text_they_begin() {
        for filler in 1..60 {
            let mut blocks: Vec<Block> = (0..filler)
                .map(|i| text(&format!("Line {i} of the chapter before.")))
                .collect();
            blocks.push(Block::Paragraph {
                spans: vec![Span {
                    text: "Chapter two".to_string(),
                    ..Span::default()
                }],
                style: Style::heading(1),
            });
            blocks.push(Block::Picture(
                Some(Picture::Pixels(Arc::new(RgbaImage::new(300, 340)))),
                Fit::default(),
            ));
            blocks.push(text("After the picture the chapter goes on."));
            let laid = lay_out(&blocks, usize::MAX);
            let page = laid
                .pages
                .iter()
                .find(|p| p.text.contains("Chapter two"))
                .expect("the heading");
            assert!(
                page.text.contains("After the picture"),
                "{filler} lines before: {:?}",
                page.text
            );
        }
    }

    #[test]
    fn a_paragraph_is_found_by_any_of_its_words_over_pages_the_same_at_any_shape_and_size() {
        // a heading (words 0 and 1), a paragraph of 320 words over pages (2 to 321), a short one (322, 323), a table going on to
        // another page with its header drawn again (each cell a paragraph: "Key" 324, ..., "v0 more" 327 and 328), the last line
        let heading = Block::Paragraph {
            spans: vec![Span {
                text: "Chapter one".to_string(),
                ..Span::default()
            }],
            style: Style::heading(1),
        };
        let paragraph =
            "Internationalisation of extraordinarily incomprehensible characteristics, again and again. ".repeat(40);
        let mut head = row(vec![
            Cell {
                head: true,
                ..cell("Key")
            },
            cell("Value"),
        ]);
        head.head = true;
        let mut rows = vec![head];
        rows.extend((0..60).map(|i| row(vec![cell(&format!("k{i}")), cell(&format!("v{i} more"))])));
        let blocks = vec![
            heading,
            text(&paragraph),
            text("Short one."),
            Block::Table(Table {
                rows,
                ..Table::default()
            }),
            text("After."),
        ];
        let last = words_in(&blocks) - 1;
        let own = lay_out(&blocks, usize::MAX);
        let wide = lay_out_on(&blocks, usize::MAX, 100, page_for(Some((1920, 1080))));
        let large = lay_out_at(&blocks, usize::MAX, 200);
        assert!(page_at(&own, 321) > page_at(&own, 2), "the paragraph runs over pages");
        let starts = |laid: &Laid| laid.pages.iter().flat_map(|p| p.starts.clone()).collect::<Vec<_>>();
        assert_eq!(starts(&wide), starts(&own));
        assert_eq!(starts(&large), starts(&own));
        for laid in [&own, &wide, &large] {
            assert_eq!(paragraph_at(laid, 0), Some((0, 1)));
            assert_eq!(paragraph_at(laid, 1), Some((0, 1)));
            for word in [2, 200, 321] {
                assert_eq!(paragraph_at(laid, word), Some((2, 321)));
            }
            assert_eq!(paragraph_at(laid, 323), Some((322, 323)));
            assert_eq!(paragraph_at(laid, 324), Some((324, 324)));
            assert_eq!(paragraph_at(laid, 328), Some((327, 328)));
            assert_eq!(paragraph_at(laid, last), Some((last, last)));
            assert_eq!(paragraph_at(laid, last + 1), None);
        }
    }

    #[test]
    fn a_books_line_height_sets_its_lines_within_bounds() {
        let lines = |leading: Option<f32>| {
            let paragraph = Block::Paragraph {
                spans: vec![Span {
                    text: "word ".repeat(2000),
                    ..Span::default()
                }],
                style: Style {
                    leading,
                    ..Style::body()
                },
            };
            let laid = lay_out(&[paragraph], usize::MAX);
            laid.pages[0].text.split_whitespace().count()
        };
        // the core's own; a book's taller lines put fewer words on a page, shorter ones more; beyond the bounds as at them
        let own = lines(None);
        assert!(lines(Some(2.0)) < own && lines(Some(1.1)) > own, "{own}");
        assert_eq!(lines(Some(0.0)), lines(Some(LEAST_LEADING)));
        assert_eq!(lines(Some(9.0)), lines(Some(MOST_LEADING)));
        assert_eq!(lines(Some(f32::NAN)), own);
    }

    /// The top of the first word `word` on the first page of `blocks` laid out, in points.
    fn top_of(blocks: &[Block], word: &str) -> f32 {
        let laid = lay_out(blocks, usize::MAX);
        let page = &laid.pages[0];
        page.words
            .iter()
            .find(|w| w.text == word)
            .map_or(f32::NAN, |w| w.rect.top as f32 / UNITS)
    }

    fn opened(top: f32, bottom: f32) -> Block {
        Block::Open(Box::new(BoxStyle {
            margin: [top, 0.0, bottom, 0.0],
            ..BoxStyle::default()
        }))
    }

    #[test]
    fn a_paragraph_is_set_in_by_the_boxes_it_is_in() {
        let left_of = |blocks: &[Block]| {
            let laid = lay_out(blocks, usize::MAX);
            laid.pages[0]
                .words
                .iter()
                .find(|w| w.text == "A")
                .map_or(f32::NAN, |w| w.rect.left as f32 / UNITS)
        };
        let side = |points: f32, share: f32| {
            Block::Open(Box::new(BoxStyle {
                margin: [0.0, 0.0, 0.0, points],
                margin_share: [0.0, 0.0, 0.0, share],
                ..BoxStyle::default()
            }))
        };
        let near = |a: f32, b: f32| (a - b).abs() < 0.3;
        let flush = left_of(&[text("A")]);
        let full = lay_out(&[text("A")], usize::MAX).size.0 - 2.0 * MARGIN_SIDE;
        // points; a share of the containing block's width, the box inside a share of what the outer one leaves
        assert!(near(left_of(&[side(20.0, 0.0), text("A")]) - flush, 20.0));
        let shares = left_of(&[side(0.0, 0.1), side(0.0, 0.1), text("A")]) - flush;
        assert!(near(shares, 0.1 * full + 0.1 * 0.9 * full), "{shares} of {full}");
        // the box closed, its inset with it
        assert!(near(
            left_of(&[side(20.0, 0.0), text("B"), Block::Close, text("A")]),
            flush
        ));
    }

    #[test]
    fn the_margins_of_boxes_collapse_as_css_says_and_none_is_given_at_the_top_of_a_page() {
        // the space a list of blocks puts above "X", against "A" and "X" with nothing between them
        let gap = |between: Vec<Block>| {
            let mut blocks = vec![text("A")];
            blocks.extend(between);
            blocks.push(text("X"));
            top_of(&blocks, "X") - top_of(&[text("A"), text("X")], "X")
        };
        let near = |a: f32, b: f32| (a - b).abs() < 0.01;
        // adjoining siblings: the larger of a box's margin below and the next one's above
        let siblings = gap(vec![opened(0.0, 20.0), text("B"), Block::Close, opened(30.0, 0.0)]) - gap(vec![text("B")]);
        assert!(near(siblings, 30.0), "{siblings}");
        // a box's margin above and its first child's: the larger
        let nested = gap(vec![opened(25.0, 0.0), opened(10.0, 0.0)]);
        assert!(near(nested, 25.0), "{nested}");
        // an empty box: its margins collapse through it, with those around it
        let empty = gap(vec![opened(15.0, 40.0), Block::Close]);
        assert!(near(empty, 40.0), "{empty}");
        // padding between keeps them apart
        let apart = gap(vec![opened(20.0, 0.0), Block::Space(5.0), opened(10.0, 0.0)]);
        assert!(near(apart, 35.0), "{apart}");
        // none at the top of a page, nor across a new page the book asks for
        let top = top_of(&[opened(50.0, 0.0), text("A")], "A") - top_of(&[text("A")], "A");
        assert!(near(top, 0.0), "{top}");
        let laid = lay_out(
            &[text("A"), opened(0.0, 50.0), Block::Close, Block::NewPage, text("X")],
            usize::MAX,
        );
        let after = laid.pages[1].words[0].rect.top as f32 / UNITS;
        assert!(near(after - top_of(&[text("X")], "X"), 0.0), "{after}");
    }

    /// A box drawn round: its lines and background, its padding at the sides.
    fn framed(edges: [Option<Edge>; 4], background: Option<[u8; 3]>) -> Block {
        Block::Open(Box::new(BoxStyle {
            padding: [0.0, SIZE, 0.0, SIZE],
            edges,
            background,
            ..BoxStyle::default()
        }))
    }

    #[test]
    fn a_frame_is_drawn_round_its_blocks_and_goes_on_to_the_next_page() {
        let width = 1.25;
        let line = Some(Edge {
            colour: [0, 0, 0],
            width,
        });
        let paragraph = || text("A line of the box.");
        // a short box: its four sides on its page
        let short = lay_out(
            &[paragraph(), framed([line; 4], None), paragraph(), Block::Close],
            usize::MAX,
        );
        assert_eq!(short.pages[0].page.lines_of(width), 4);
        // a box longer than a page: its top and sides on the first, its sides and bottom on the last, its sides on those between
        let mut long = vec![framed([line; 4], None)];
        long.extend((0..200).map(|_| paragraph()));
        long.push(Block::Close);
        let laid = lay_out(&long, usize::MAX);
        let pages = laid.pages.len();
        assert!(pages >= 3, "{pages}");
        assert_eq!(laid.pages[0].page.lines_of(width), 3);
        assert_eq!(laid.pages[1].page.lines_of(width), 2);
        assert_eq!(laid.pages[pages - 1].page.lines_of(width), 3);
    }

    #[test]
    fn a_frames_background_is_drawn_under_its_whole_box_on_each_page() {
        let grey = [237, 237, 237];
        let mut blocks = vec![framed([None; 4], Some(grey))];
        blocks.extend((0..200).map(|_| text("A line of the box.")));
        blocks.push(Block::Close);
        let laid = lay_out(&blocks, usize::MAX);
        // one box a page, the box's own, under its text (the paragraphs here have no backdrop of their own)
        assert!(laid.pages.len() >= 2);
        for page in &laid.pages {
            assert_eq!(page.page.filled(grey), 1);
        }
    }

    #[test]
    fn a_box_with_lines_or_a_background_is_framed_as_a_frame_is() {
        let line = Some(Edge {
            colour: [0, 0, 0],
            width: 1.25,
        });
        let grey = [237, 237, 237];
        let boxed = |edges, background| {
            Block::Open(Box::new(BoxStyle {
                padding: [0.0, SIZE, 0.0, SIZE],
                edges,
                background,
                ..BoxStyle::default()
            }))
        };
        // lines: its four sides, round a box closed on its page
        let short = lay_out(
            &[text("Before."), boxed([line; 4], None), text("Inside."), Block::Close],
            usize::MAX,
        );
        assert_eq!(short.pages[0].page.lines_of(1.25), 4);
        // a background with no line: one box a page under the whole of it, the space between its paragraphs too
        let mut blocks = vec![boxed([None; 4], Some(grey))];
        for _ in 0..200 {
            blocks.push(text("A line of the box."));
            blocks.push(Block::Space(SIZE));
        }
        blocks.push(Block::Close);
        let laid = lay_out(&blocks, usize::MAX);
        assert!(laid.pages.len() >= 2);
        for page in &laid.pages {
            assert_eq!(page.page.filled(grey), 1);
        }
        // a box with neither: none
        let plain = lay_out(&[boxed([None; 4], None), text("Plain."), Block::Close], usize::MAX);
        assert_eq!(
            (plain.pages[0].page.lines_of(1.25), plain.pages[0].page.filled(grey)),
            (0, 0)
        );
    }

    #[test]
    fn a_table_of_one_column_is_set_as_text() {
        let table = Table {
            rows: vec![
                row(vec![cell("A saying,\nin two lines.")]),
                row(vec![cell("Its author.")]),
            ],
            left: 0.0,
            ..Table::default()
        };
        let laid = lay_out(&[Block::Table(table)], usize::MAX);
        assert_eq!(laid.pages[0].text, "A saying,\nin two lines.\nIts author.\n");
        assert_eq!(laid.pages.len(), 1);
    }

    #[test]
    fn the_size_most_of_a_books_text_is_set_in_is_made_the_readers_only_while_asked() {
        let paragraph = |text: &str, scale: f32| Block::Paragraph {
            spans: vec![Span {
                text: text.to_string(),
                ..Span::default()
            }],
            style: Style { scale, ..Style::body() },
        };
        // a book that sets its text at 120 %, its headings larger, a note smaller (Wikisource)
        let blocks = vec![
            paragraph("A Heading", 2.0),
            paragraph(&"text of the book ".repeat(40), 1.2),
            paragraph(&"more text ".repeat(40), 1.2),
            paragraph("a note", 0.9),
        ];
        assert!((body_scale(&blocks) - 1.2).abs() < 0.001);
        let look = |normalize: bool| Look {
            backdrop: false,
            justify: true,
            mark: true,
            normalize,
            mended: false,
            cut: true,
            link: 0,
            pictures: true,
        };
        let height = |normalize: bool| -> i32 {
            let laid = lay_out_with(&blocks, usize::MAX, (100, PAGE, look(normalize)));
            let word = laid.pages[0].words.iter().find(|w| w.text == "text").expect("a word");
            word.rect.bottom - word.rect.top
        };
        // the text at the reader's size while asked, at the book's 120 % when not; FB2's sizes (1) are left as they are
        let ratio = height(false) as f32 / height(true) as f32;
        assert!((ratio - 1.2).abs() < 0.03, "{ratio}");
        assert!((size_factor(&[paragraph("plain", 1.0)], look(true)) - 1.0).abs() < 0.001);
    }

    #[test]
    fn the_text_after_a_table_has_room_below_it_only_while_asked_and_a_book_giving_more_keeps_its_own() {
        let table = Block::Table(Table {
            rows: vec![Row {
                cells: vec![Cell::plain("a"), Cell::plain("b")],
                head: false,
            }],
            left: 0.0,
            ..Table::default()
        });
        // the room from the table's last line to the top of the next word, with the book's space after the table (4 px)
        let room = |space: f32, mark: bool| -> f32 {
            let blocks = vec![text("Before."), table.clone(), Block::Space(space), text("After.")];
            let look = Look {
                backdrop: false,
                justify: true,
                mark,
                normalize: true,
                mended: false,
                cut: true,
                link: 0,
                pictures: true,
            };
            let laid = lay_out_with(&blocks, usize::MAX, (100, PAGE, look));
            let words = &laid.pages[0].words;
            let b = words.iter().find(|w| w.text == "b").expect("the cell");
            let after = words.iter().find(|w| w.text == "After.").expect("the text");
            (after.rect.top - b.rect.bottom) as f32 / UNITS
        };
        let (asked, strict) = (room(3.0, true), room(3.0, false));
        assert!(asked > strict + SIZE * 0.3, "{asked} {strict}");
        // a book that gives more than the least keeps its own room
        assert!((room(3.0 * SIZE, true) - room(3.0 * SIZE, false)).abs() < 0.01);
    }

    #[test]
    fn a_box_of_text_is_drawn_on_its_background_and_a_rule_across_the_text() {
        let shaded = |text: &str, shade: Option<[u8; 3]>| Block::Paragraph {
            spans: vec![Span {
                text: text.to_string(),
                ..Span::default()
            }],
            style: Style { shade, ..Style::body() },
        };
        let blocks = vec![
            shaded("Before.", None),
            shaded("One.", Some([230, 230, 250])),
            shaded("Two.", Some([230, 230, 250])),
            Block::Rule(Style::body()),
            shaded("After.", None),
        ];
        // the backdrop of code off: a book's background of a box is drawn all the same, one panel for its two paragraphs
        let look = Look {
            backdrop: false,
            justify: true,
            mark: true,
            normalize: true,
            mended: false,
            cut: true,
            link: 0,
            pictures: true,
        };
        let laid = lay_out_with(&blocks, usize::MAX, (100, PAGE, look));
        assert_eq!(laid.pages[0].page.filled([230, 230, 250]), 1);
        assert_eq!(laid.pages[0].page.lines_of(0.75), 1);
    }

    #[test]
    fn shares_of_the_width_are_taken_of_the_page_when_laid_out_and_kept_within_the_line() {
        let words = "the quick brown fox jumps over a lazy dog and runs ".repeat(12);
        // the left edge of the first word and of the second line, the right edge of the widest line
        let edges = |style: Style, (left, right): (f32, f32), page: (f32, f32)| -> (f32, f32, f32) {
            let block = Block::Paragraph {
                spans: vec![Span {
                    text: words.clone(),
                    ..Span::default()
                }],
                style,
            };
            // its margins as shares of the text's width, on the box it is in
            let boxed = Block::Open(Box::new(BoxStyle {
                margin_share: [0.0, right, 0.0, left],
                ..BoxStyle::default()
            }));
            let laid = lay_out_with(
                &[boxed, block, Block::Close],
                usize::MAX,
                (
                    100,
                    page,
                    Look {
                        backdrop: false,
                        justify: false,
                        mark: false,
                        normalize: true,
                        mended: false,
                        cut: true,
                        link: 0,
                        pictures: true,
                    },
                ),
            );
            let page = &laid.pages[0].words;
            let second = page
                .iter()
                .find(|w| w.rect.top > page[0].rect.top)
                .map_or(0, |w| w.rect.left);
            let right = page.iter().map(|w| w.rect.right).max().unwrap_or(0);
            (
                page[0].rect.left as f32 / UNITS,
                second as f32 / UNITS,
                right as f32 / UNITS,
            )
        };
        let plain = Style {
            indent: false,
            align: Align::Left,
            ..Style::body()
        };
        let near = |a: f32, b: f32| (a - b).abs() < 1.0;
        for page in [PAGE, (PAGE.0 * 2.0, PAGE.1)] {
            let full = page.0 - 2.0 * MARGIN_SIDE;
            // 20 % of the text's width on the left, at either width of the page
            let (first, second, _) = edges(plain.clone(), (0.2, 0.0), page);
            assert!(
                near(first, MARGIN_SIDE + 0.2 * full) && near(second, first),
                "{first} {second} {full}"
            );
            // an indent of 10 % of the line's own room, on top of the margin
            let (first, second, _) = edges(
                Style {
                    indent: true,
                    indent_by: Some(0.0),
                    indent_share: 0.1,
                    ..plain.clone()
                },
                (0.2, 0.0),
                page,
            );
            assert!(near(second, MARGIN_SIDE + 0.2 * full), "{second}");
            assert!(near(first, second + 0.1 * 0.8 * full), "{first} {second}");
            // shares made to hurt: the insets together keep to their part of the line, the indent to half the line, the hanging
            // indent to the page's margin
            let (first, second, right) = edges(
                Style {
                    indent: true,
                    indent_by: Some(0.0),
                    indent_share: 1.0,
                    ..plain.clone()
                },
                (1.0, 1.0),
                page,
            );
            let room = full * (1.0 - MOST_INSET);
            assert!(near(second, MARGIN_SIDE + full * MOST_INSET / 2.0), "{second}");
            assert!(
                first <= second + room * 0.5 + 1.0 && right <= MARGIN_SIDE + full + 1.0,
                "{first} {right}"
            );
            let (first, ..) = edges(
                Style {
                    indent: true,
                    indent_by: Some(0.0),
                    indent_share: -1.0,
                    ..plain.clone()
                },
                (0.0, 0.0),
                page,
            );
            assert!(first >= 0.0, "{first}");
        }
    }

    #[test]
    fn a_paragraph_a_book_sets_left_is_justified_only_while_the_setting_asks_and_its_indent_is_the_books() {
        let words = "the quick brown fox jumps over a lazy dog and runs ".repeat(12);
        let paragraph = |align: Align, loose: bool| Block::Paragraph {
            spans: vec![Span {
                text: words.clone(),
                ..Span::default()
            }],
            style: Style {
                align,
                loose,
                indent_by: Some(3.0 * SIZE),
                ..Style::body()
            },
        };
        // the right edge of the first line, and the left edge of the first word
        let edges = |block: Block, justify: bool| -> (i32, i32) {
            let laid = lay_out_with(
                &[block],
                usize::MAX,
                (
                    100,
                    PAGE,
                    Look {
                        backdrop: false,
                        justify,
                        mark: true,
                        normalize: true,
                        mended: false,
                        cut: true,
                        link: 0,
                        pictures: true,
                    },
                ),
            );
            let page = &laid.pages[0].words;
            let first_line: Vec<&Word> = page.iter().filter(|w| w.rect.top == page[0].rect.top).collect();
            (first_line.last().map_or(0, |w| w.rect.right), page[0].rect.left)
        };
        let (justified, indented) = edges(paragraph(Align::Left, true), true);
        let (ragged, _) = edges(paragraph(Align::Left, true), false);
        let (kept, _) = edges(paragraph(Align::Left, false), true);
        let full = ((PAGE.0 - MARGIN_SIDE) * UNITS) as i32;
        assert!(
            (full - justified).abs() < (UNITS * 2.0) as i32,
            "{justified} against {full}"
        );
        assert!(ragged < justified && kept == ragged, "{ragged} {kept} {justified}");
        // the book's indent of 3em, not the core's 1.6em
        assert_eq!(indented, ((MARGIN_SIDE + 3.0 * SIZE) * UNITS) as i32);
        // a paragraph with nothing to show where it begins gets the core's indent, only while its own setting asks (whatever the
        // setting of justifying says)
        let unmarked = |mark: bool| -> i32 {
            let block = Block::Paragraph {
                spans: vec![Span {
                    text: words.clone(),
                    ..Span::default()
                }],
                style: Style {
                    align: Align::Left,
                    loose: true,
                    indent: false,
                    unmarked: true,
                    ..Style::body()
                },
            };
            let laid = lay_out_with(
                &[block],
                usize::MAX,
                (
                    100,
                    PAGE,
                    Look {
                        backdrop: false,
                        justify: false,
                        mark,
                        normalize: true,
                        mended: false,
                        cut: true,
                        link: 0,
                        pictures: true,
                    },
                ),
            );
            laid.pages[0].words[0].rect.left
        };
        assert_eq!(unmarked(true), ((MARGIN_SIDE + INDENT * SIZE) * UNITS) as i32);
        assert_eq!(unmarked(false), (MARGIN_SIDE * UNITS) as i32);
    }

    #[test]
    #[allow(clippy::expect_used)] // a page that cannot be drawn should stop the test at once
    fn a_block_of_code_is_drawn_on_a_backdrop_only_when_asked() {
        let code = |t: &str, shade: Option<[u8; 3]>| Block::Paragraph {
            spans: vec![Span {
                text: t.to_string(),
                mono: true,
                ..Span::default()
            }],
            style: Style {
                align: Align::Left,
                indent: false,
                code: true,
                shade,
                ..Style::body()
            },
        };
        let blocks = vec![
            text("Some words before the code."),
            code("let x = 1;", None),
            Block::Space(SIZE * LEADING),
            code("let y = 2;", None),
            text("Some words after it."),
            code("print(x)", Some([200, 220, 255])),
        ];
        let draw = |backdrop: bool| {
            let laid = lay_out_with(
                &blocks,
                usize::MAX,
                (
                    100,
                    PAGE,
                    Look {
                        backdrop,
                        justify: true,
                        mark: true,
                        normalize: true,
                        mended: false,
                        cut: true,
                        link: 0,
                        pictures: true,
                    },
                ),
            );
            let words: Vec<(String, Rect)> = laid.pages[0].words.iter().map(|w| (w.text.clone(), w.rect)).collect();
            (
                drawn(&laid, 0, Some(0)).expect("a page").render().expect("drawn"),
                words,
            )
        };
        // one backdrop for a block, not a box a line (whose edges left hairlines of the page between the lines on a tablet): the first
        // block, its two lines and the empty one between them, is one box; the last, of the book's colour, another
        let laid = lay_out_with(
            &blocks,
            usize::MAX,
            (
                100,
                PAGE,
                Look {
                    backdrop: true,
                    justify: true,
                    mark: true,
                    normalize: true,
                    mended: false,
                    cut: true,
                    link: 0,
                    pictures: true,
                },
            ),
        );
        assert_eq!(laid.pages[0].page.filled(CODE_SHADE), 1);
        assert_eq!(laid.pages[0].page.filled([200, 220, 255]), 1);
        let ((off, off_words), (on, on_words)) = (draw(false), draw(true));
        let count = |image: &RgbaImage, colour: [u8; 3]| image.pixels().filter(|p| p.0[..3] == colour).count();
        // off: no backdrop at all (as before); on: the core's shade behind the first block, the book's own behind the last
        assert_eq!((count(&off, CODE_SHADE), count(&off, [200, 220, 255])), (0, 0));
        assert!(count(&on, CODE_SHADE) > 5000, "{}", count(&on, CODE_SHADE));
        assert!(count(&on, [200, 220, 255]) > 1000, "{}", count(&on, [200, 220, 255]));
        // the same words; the first stays where it is, the code and what follows it come down by the room above the block
        assert_eq!(off_words.len(), on_words.len());
        assert_eq!(off_words[0], on_words[0]);
        let at = |words: &[(String, Rect)], text: &str| {
            words.iter().find(|(t, _)| t == text).map(|(_, r)| r.top).unwrap_or(0)
        };
        assert!(at(&on_words, "let") > at(&off_words, "let"));
        assert!(at(&on_words, "after") > at(&off_words, "after"));
        // the empty line in the block is on the backdrop too: one shaded run down from the first line to the second
        let column = (MARGIN_SIDE * 2048.0 / PAGE.1) as u32 + 4;
        let (from, to) = (
            (at(&on_words, "let") as f32 / UNITS * 2048.0 / PAGE.1) as u32,
            (at(&on_words, "y") as f32 / UNITS * 2048.0 / PAGE.1) as u32,
        );
        assert!(
            (from..to).all(|y| on.get_pixel(column, y).0[..3] != [255, 255, 255]),
            "{from}..{to}"
        );
    }

    #[test]
    fn a_long_text_fills_pages_and_every_word_is_on_one() {
        let paragraph = "The quick brown fox jumps over the lazy dog again and again. ".repeat(30);
        let blocks: Vec<Block> = (0..12).map(|_| text(&paragraph)).collect();
        let laid = lay_out(&blocks, usize::MAX);
        assert!(laid.pages.len() > 3, "{} pages", laid.pages.len());
        let words: usize = laid.pages.iter().map(|p| p.words.len()).sum();
        assert_eq!(words, 12 * 30 * 12);
        // every word within the text's width, and below the top margin
        let (left, right) = (
            (MARGIN_SIDE * UNITS) as i32 - 1,
            ((PAGE.0 - MARGIN_SIDE) * UNITS) as i32 + 2,
        );
        for page in &laid.pages {
            for word in &page.words {
                assert!(word.rect.left >= left && word.rect.right <= right, "{word:?}");
                assert!(word.rect.bottom <= (PAGE.1 * UNITS) as i32);
            }
        }
    }

    #[test]
    fn a_page_of_another_shape_keeps_the_width_of_the_lines_and_takes_its_height_from_the_shape() {
        // the book's own shape, a column of a TV in landscape (8:9), a whole TV screen (16:9), a very tall phone
        assert_eq!(page_for(None), PAGE);
        assert_eq!(page_for(Some((0, 5))), PAGE, "a shape with no width is none");
        assert_eq!(page_for(Some((960, 1080))), (PAGE.0, PAGE.0 * 1.125));
        assert_eq!(page_for(Some((1920, 1080))), (PAGE.0, PAGE.0 * 0.5625));
        assert_eq!(
            page_for(Some((100, 1000))),
            (PAGE.0, PAGE.0 * PAGE_SHAPES.1),
            "kept within the shapes"
        );
        assert_eq!(page_for(Some((1000, 100))), (PAGE.0, PAGE.0 * PAGE_SHAPES.0));
        let paragraph = "The quick brown fox jumps over the lazy dog again and again. ".repeat(30);
        let blocks: Vec<Block> = (0..12).map(|_| text(&paragraph)).collect();
        let own = lay_out(&blocks, usize::MAX);
        let wide = lay_out_on(&blocks, usize::MAX, 100, page_for(Some((1920, 1080))));
        assert_eq!(wide.size, (PAGE.0, PAGE.0 * 0.5625));
        // the same words on more, shorter pages, each within the page
        let words = |laid: &Laid| laid.pages.iter().map(|p| p.words.len()).sum::<usize>();
        assert_eq!(words(&wide), words(&own));
        assert!(
            wide.pages.len() > own.pages.len() * 2,
            "{} against {}",
            wide.pages.len(),
            own.pages.len()
        );
        let (right, bottom) = (
            ((PAGE.0 - MARGIN_SIDE) * UNITS) as i32 + 2,
            (wide.size.1 * UNITS) as i32,
        );
        assert!(
            wide.pages
                .iter()
                .flat_map(|p| &p.words)
                .all(|w| w.rect.right <= right && w.rect.bottom <= bottom)
        );
        // a place found again on the other shape, as for another size of the text
        for page in &own.pages {
            let there = page_at(&wide, page.place);
            assert!(wide.pages[there].place <= page.place);
            assert!(wide.pages.get(there + 1).is_none_or(|next| next.place > page.place));
        }
        // a larger text on that shape: the page smaller as PAGE is
        let large = lay_out_on(&blocks, 1, 200, page_for(Some((1920, 1080))));
        assert_eq!(large.size, (PAGE.0 / 2.0, PAGE.0 * 0.5625 / 2.0));
    }

    #[test]
    fn the_shape_of_the_page_is_kept_and_none_is_the_books_own() {
        // not set here: the books laid out by other tests at the same time read it
        assert_eq!(unpacked(packed(Some((1920, 1080)))), Some((1920, 1080)));
        assert_eq!(unpacked(packed(Some((u32::MAX, 1)))), Some((u32::MAX, 1)));
        assert_eq!(unpacked(packed(Some((0, 1080)))), None);
        assert_eq!(unpacked(packed(None)), None);
        assert_eq!(page_shape(), None, "the book's own unless a program sets it");
    }

    #[test]
    fn a_larger_text_is_laid_out_on_a_smaller_page_into_more_pages_and_the_place_of_a_page_is_found_again() {
        let paragraph = "The quick brown fox jumps over the lazy dog again and again. ".repeat(30);
        let blocks: Vec<Block> = (0..12).map(|_| text(&paragraph)).collect();
        let own = lay_out(&blocks, usize::MAX);
        let large = lay_out_at(&blocks, usize::MAX, 150);
        assert_eq!(own.size, PAGE);
        assert!((large.size.0 - PAGE.0 / 1.5).abs() < 0.01 && (large.size.1 - PAGE.1 / 1.5).abs() < 0.01);
        assert_eq!(
            large.units(),
            ((PAGE.0 / 1.5 * UNITS) as u32, (PAGE.1 / 1.5 * UNITS) as u32)
        );
        assert!(
            large.pages.len() > own.pages.len() * 2,
            "{} pages against {}",
            large.pages.len(),
            own.pages.len()
        );
        // the same words, each within the smaller page's margins
        let words = |laid: &Laid| laid.pages.iter().map(|p| p.words.len()).sum::<usize>();
        assert_eq!(words(&large), words(&own));
        let right = ((large.size.0 - MARGIN_SIDE / 1.5) * UNITS) as i32 + 2;
        assert!(large.pages.iter().flat_map(|p| &p.words).all(|w| w.rect.right <= right));
        // a place is the number of words before the page: each page found again at its own size, and at the other size the page that
        // has its first word
        for (index, page) in own.pages.iter().enumerate() {
            assert_eq!(page_at(&own, place_of(&own, index)), index);
            let there = page_at(&large, page.place);
            let first = &large.pages[there];
            assert!(first.place <= page.place, "page {index}");
            assert!(
                large.pages.get(there + 1).is_none_or(|next| next.place > page.place),
                "page {index}"
            );
        }
        assert_eq!(own.pages[0].place, 0);
        assert_eq!(
            page_at(&large, usize::MAX),
            large.pages.len() - 1,
            "past the end: the last page"
        );
        // sizes out of the range are taken as its ends
        assert_eq!(
            lay_out_at(&blocks, 1, 1000).size,
            lay_out_at(&blocks, 1, TEXT_SIZES.1).size
        );
    }

    #[test]
    fn a_page_without_words_comes_before_the_text_that_follows_it_when_a_place_is_found() {
        let image = Arc::new(RgbaImage::new(40, 60));
        let blocks = vec![Block::Cover(image.into()), text("Words after the cover.")];
        let laid = lay_out(&blocks, usize::MAX);
        assert_eq!(laid.pages.len(), 2);
        assert_eq!((laid.pages[0].place, laid.pages[1].place), (0, 0));
        assert_eq!(page_at(&laid, 0), 0, "the cover, not the text after it");
        assert_eq!(page_at(&laid, 2), 1);
    }

    #[test]
    fn the_insets_of_an_epigraph_leave_room_for_a_large_text() {
        let epigraph = Block::Paragraph {
            spans: vec![Span {
                text: "Words of an epigraph that is set in to the right. ".repeat(4),
                ..Span::default()
            }],
            style: Style::verse(),
        };
        let set_in = Block::Open(Box::new(BoxStyle {
            margin: [0.0, 0.0, 0.0, PAGE.0 * 0.3],
            ..BoxStyle::default()
        }));
        let large = lay_out_at(&[set_in, epigraph, Block::Close], usize::MAX, TEXT_SIZES.1);
        let k = TEXT_SIZES.1 as f32 / 100.0;
        let full = (PAGE.0 - 2.0 * MARGIN_SIDE) / k;
        let lefts = large.pages[0].words.iter().map(|w| w.rect.left).min().unwrap_or(0);
        let start = ((MARGIN_SIDE / k + full * MOST_INSET) * UNITS) as i32;
        assert!(lefts <= start + 1, "{lefts} against {start}: the inset made smaller");
    }

    #[test]
    fn a_justified_line_ends_at_the_right_margin_and_the_last_line_does_not() {
        let laid = lay_out(&[text(&"word ".repeat(200))], usize::MAX);
        let words = &laid.pages[0].words;
        let right = ((PAGE.0 - MARGIN_SIDE) * UNITS) as i32;
        // the last word of the first line: the one before the first that starts a new line
        let first_line_top = words[0].rect.top;
        let end = words
            .iter()
            .take_while(|w| w.rect.top == first_line_top)
            .last()
            .map(|w| w.rect.right);
        assert!(end.is_some_and(|e| (e - right).abs() <= 2), "{end:?} against {right}");
        let last = words.last().map(|w| w.rect.right).unwrap_or(0);
        assert!(last < right - 40, "the last line is not stretched: {last}");
    }

    #[test]
    fn a_line_of_code_too_long_for_the_page_wraps_left_its_spaces_kept_while_prose_is_justified() {
        // a list of names in columns, as a book sets it in a `pre` or an FB2's `<p><code>`: wider than the page (Pro Git's list of
        // its translators, seen wrapped on Peekel TV)
        let line = "Anna Smith        Bob Jones           Carol White     Dan Brown       Eve Black   Fay Gray";
        let block = |code: bool| Block::Paragraph {
            spans: vec![Span {
                text: if code {
                    crate::epub::code_text(line)
                } else {
                    line.to_string()
                },
                mono: true,
                ..Span::default()
            }],
            style: if code {
                Style {
                    align: Align::Left,
                    indent: false,
                    code: true,
                    ..Style::body()
                }
            } else {
                Style {
                    align: Align::Left,
                    loose: true,
                    indent: false,
                    ..Style::body()
                }
            },
        };
        let lines = |code: bool| -> Vec<Vec<(String, i32)>> {
            let laid = lay_out_with(
                &[block(code)],
                usize::MAX,
                (
                    100,
                    PAGE,
                    Look {
                        backdrop: false,
                        justify: true,
                        mark: true,
                        normalize: true,
                        mended: false,
                        cut: true,
                        link: 0,
                        pictures: true,
                    },
                ),
            );
            let mut lines: Vec<Vec<(String, i32)>> = Vec::new();
            let mut top = None;
            for word in &laid.pages[0].words {
                if top != Some(word.rect.top) {
                    top = Some(word.rect.top);
                    lines.push(Vec::new());
                }
                if let Some(last) = lines.last_mut() {
                    last.push((word.text.clone(), word.rect.left));
                }
            }
            lines
        };
        let column = width(
            " ",
            &font_of(
                &Span {
                    mono: true,
                    ..Span::default()
                },
                &Style::body(),
            ),
        );
        let left = (MARGIN_SIDE * UNITS) as i32;
        let code = lines(true);
        assert!(code.len() == 2, "{code:?}");
        // each word of a line where its column puts it: the line's start, then one character's width a character, spaces too
        for found in &code {
            let start = line.find(found[0].0.trim_end_matches('\u{2007}')).unwrap_or(0);
            for (word, x) in found {
                let at = line.find(word.trim_end_matches('\u{2007}')).unwrap_or(0) - start;
                let expected = ((MARGIN_SIDE + at as f32 * column) * UNITS) as i32;
                assert!(
                    (x - expected).abs() <= 1,
                    "{word:?} at {x}, its column at {expected}: {code:?}"
                );
            }
            // the line, and the one it wraps to, start at the left edge
            assert_eq!(found[0].1, left, "{code:?}");
        }
        // the same words as a paragraph of prose are justified (the first line stretched to the right margin)
        let prose = lines(false);
        let right = |l: &Vec<(String, i32)>| l.last().map_or(0, |(_, x)| *x);
        assert!(
            prose.len() == 2 && right(&prose[0]) > right(&code[0]),
            "{prose:?} against {code:?}"
        );
    }

    #[test]
    fn a_mark_leads_to_the_page_of_what_follows_it_and_a_chapter_starts_a_page() {
        let filler = "Some words to fill the page with text. ".repeat(40);
        let blocks = vec![
            Block::Mark {
                depth: 0,
                title: "One".to_string(),
            },
            text(&filler),
            Block::NewPage,
            Block::Mark {
                depth: 0,
                title: "Two".to_string(),
            },
            text("The second chapter."),
        ];
        let laid = lay_out(&blocks, usize::MAX);
        let pages: Vec<Option<usize>> = laid.contents.iter().map(|c| c.page).collect();
        assert_eq!(pages[0], Some(0));
        let two = pages[1].unwrap_or(0);
        assert!(two >= 1);
        assert!(laid.pages[two].text.starts_with("The second chapter."));
        assert_eq!(laid.pages.len(), two + 1);
    }

    #[test]
    fn a_heading_at_the_foot_of_a_page_goes_with_its_text_to_the_next() {
        // fill a page to its last line or two, then a heading
        let mut blocks: Vec<Block> = Vec::new();
        for _ in 0..200 {
            blocks.push(Block::Paragraph {
                spans: vec![Span {
                    text: "Line".to_string(),
                    ..Span::default()
                }],
                style: Style::verse(),
            });
        }
        let laid = lay_out(&blocks, usize::MAX);
        let per_page = laid.pages[0].words.len();
        let mut blocks: Vec<Block> = blocks.into_iter().take(per_page - 1).collect();
        blocks.push(Block::Paragraph {
            spans: vec![Span {
                text: "Heading".to_string(),
                ..Span::default()
            }],
            style: Style::heading(1),
        });
        blocks.push(text("After the heading."));
        let laid = lay_out(&blocks, usize::MAX);
        assert_eq!(laid.pages.len(), 2);
        assert!(laid.pages[1].text.starts_with("Heading"), "{:?}", laid.pages[1].text);
    }

    /// A box its book keeps whole (`break-inside: avoid`: a figure and its caption, a stanza) begins on the next page when it does
    /// not fit below what is on this one; one taller than a page is broken as any other (CSS Fragmentation 3 §3.3)
    #[test]
    fn a_box_kept_whole_goes_to_the_next_page_unless_it_is_taller_than_one() {
        let line = || Block::Paragraph {
            spans: vec![Span {
                text: "Line".to_string(),
                ..Span::default()
            }],
            style: Style::verse(),
        };
        let per_page = lay_out(&vec![line(); 200], usize::MAX).pages[0].words.len();
        let whole = |lines: usize, unbroken: bool| {
            let mut blocks: Vec<Block> = (0..per_page - 2).map(|_| line()).collect();
            blocks.push(Block::Open(Box::new(BoxStyle {
                unbroken,
                ..BoxStyle::default()
            })));
            blocks.push(text("First"));
            blocks.extend((0..lines).map(|_| line()));
            blocks.push(Block::Close);
            lay_out(&blocks, usize::MAX)
        };
        // four lines, two of which would fit at the foot: kept, all on the next page
        let laid = whole(3, true);
        assert!(laid.pages[1].text.starts_with("First"), "{:?}", laid.pages[1].text);
        // the same not kept: begun at the foot
        let laid = whole(3, false);
        assert!(laid.pages[0].text.contains("First"));
        // taller than a page: begun at the foot as well
        let laid = whole(per_page + 5, true);
        assert!(laid.pages[0].text.contains("First"));
    }

    /// The book's even size is taken from its start (`EVEN_SIZE_LETTERS`): a book read by its parts knows it before the rest is read
    #[test]
    fn the_even_size_is_taken_from_the_books_start() {
        let paragraph = |letters: usize, scale: f32| Block::Paragraph {
            spans: vec![Span {
                text: "x".repeat(letters),
                ..Span::default()
            }],
            style: Style { scale, ..Style::body() },
        };
        // its start set at 1.0, more of its text after that at 1.2: its start's
        let mut blocks: Vec<Block> = (0..50).map(|_| paragraph(1_000, 1.0)).collect();
        blocks.extend((0..300).map(|_| paragraph(1_000, 1.2)));
        assert!((body_scale(&blocks) - 1.0).abs() < 0.001, "{}", body_scale(&blocks));
        // a short book: of all its text
        let short = vec![paragraph(100, 1.0), paragraph(300, 1.2)];
        assert!((body_scale(&short) - 1.2).abs() < 0.001);
    }

    #[test]
    fn the_words_found_are_marked_and_a_word_too_long_for_a_line_is_cut() {
        let long = "x".repeat(400);
        let laid = lay_out(&[text(&format!("find me {long}"))], usize::MAX);
        assert!(laid.pages[0].words.len() > 3);
        let mut image = RgbaImage::from_pixel(864, 1296, image::Rgba([255, 255, 255, 255]));
        assert_eq!(mark_words(&laid, 0, "me", &mut image), 1);
        assert_eq!(mark_words(&laid, 0, "absent", &mut image), 0);
    }

    #[test]
    fn a_russian_word_is_broken_at_a_line_end_and_found_whole() {
        // some line ends with a broken word: its two parts are two words on the page, each knowing the whole word; at one size of the
        // text or another, whatever the widths of the faces of the machine (the lines of a sentence said again and again can all end
        // between words at one size)
        let blocks = [text(
            &"Капитанская дочка Пугачёва переправлялась через широкую реку. ".repeat(20),
        )];
        let laid = (100..=200)
            .step_by(5)
            .map(|percent| lay_out_at(&blocks, usize::MAX, percent))
            .find(|laid| laid.pages[0].words.windows(2).any(|w| w[0].text == w[1].text))
            .expect("a word broken at some size");
        // the text of the pages has each word once
        let text: String = laid.pages.iter().map(|p| p.text.as_str()).collect();
        assert_eq!(text.matches("Капитанская").count(), 20, "{text}");
        assert!(!text.contains('-'));
        let needle = peekel_djvu::text::normalise("переправлялась");
        let found: usize = (0..laid.pages.len())
            .map(|page| {
                let mut image = RgbaImage::from_pixel(864, 1296, image::Rgba([255, 255, 255, 255]));
                mark_words(&laid, page, &needle, &mut image)
            })
            .sum();
        assert!(found >= 20, "{found}");
    }

    #[test]
    fn only_the_first_page_is_laid_out_when_one_is_asked_for() {
        let blocks: Vec<Block> = (0..50).map(|_| text(&"many words here ".repeat(60))).collect();
        assert_eq!(lay_out(&blocks, 1).pages.len(), 1);
    }

    #[test]
    fn a_cover_is_a_page_of_its_own_with_no_number() {
        let cover = Arc::new(RgbaImage::from_pixel(60, 90, image::Rgba([200, 0, 0, 255])));
        let laid = lay_out(&[Block::Cover(cover.into()), text("Chapter one.")], usize::MAX);
        assert_eq!(laid.pages.len(), 2);
        assert!(laid.pages[0].text.is_empty());
        assert!(laid.pages[1].text.starts_with("Chapter one."));
    }

    /// A PNG of `width` x `height` grey pixels said, the data of a few given (a picture made to hurt: its size is read, its decoding
    /// fails).
    fn png_claiming(width: u32, height: u32) -> Vec<u8> {
        let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
        let mut chunk = |kind: &[u8], data: &[u8]| {
            png.extend_from_slice(&(data.len() as u32).to_be_bytes());
            let mut crc = flate2::Crc::new();
            crc.update(kind);
            crc.update(data);
            png.extend_from_slice(kind);
            png.extend_from_slice(data);
            png.extend_from_slice(&crc.sum().to_be_bytes());
        };
        let mut header = Vec::new();
        header.extend_from_slice(&width.to_be_bytes());
        header.extend_from_slice(&height.to_be_bytes());
        header.extend_from_slice(&[8, 0, 0, 0, 0]);
        chunk(b"IHDR", &header);
        // the data of a few pixels of the first row, no more
        let mut data = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::fast());
        std::io::Write::write_all(&mut data, &[0; 16]).expect("compressed");
        chunk(b"IDAT", &data.finish().expect("compressed"));
        chunk(b"IEND", &[]);
        png
    }

    #[test]
    fn a_book_keeps_all_its_pictures_however_many_pixels_they_have_together() {
        // 1100 pictures of 4 million pixels: 2.8 billion once shrunk, past the 120 million the whole book once had (Pro Git's 190
        // figures lost 40 to it) and the 300 pictures (a book of the test corpus has 1035); none is decoded until its page is drawn
        let mut pictures = Pictures::default();
        let file = png_claiming(2000, 2000);
        for n in 0..1100 {
            assert!(pictures.get(&n.to_string(), || Some(file.clone())).is_some(), "{n}");
        }
        // the number of pictures is still a limit
        let mut many = Pictures {
            images: MAX_IMAGES - 1,
            ..Pictures::default()
        };
        assert!(many.get("the last", || Some(file.clone())).is_some());
        assert!(many.get("one more", || Some(file.clone())).is_none());
        // and so are the bytes of their files kept
        let mut small = Pictures {
            room: file.len() * 2,
            ..Pictures::default()
        };
        assert!(small.get("a", || Some(file.clone())).is_some());
        assert!(small.get("b", || Some(file.clone())).is_some());
        assert!(small.get("c", || Some(file.clone())).is_none());
        // a picture past the pixels of one is refused by its header
        let mut fresh = Pictures::default();
        assert!(fresh.get("huge", || Some(png_claiming(10_000, 5_000))).is_none());
    }

    #[test]
    fn a_page_decodes_no_more_than_its_pixels_and_the_rest_are_grey_boxes() {
        // pictures said to be of 40 million pixels each, wide and low: shrunk, ten fit on a page
        let file = png_claiming(40_000, 1_000);
        let mut pictures = Pictures::default();
        let blocks: Vec<Block> = (0..10)
            .map(|n| Block::Picture(pictures.get(&n.to_string(), || Some(file.clone())), Fit::default()))
            .collect();
        assert!(blocks.iter().all(|b| matches!(b, Block::Picture(Some(_), _))));
        let laid = lay_out(&blocks, usize::MAX);
        assert_eq!(laid.pages.len(), 1);
        let page = format!("{:?}", laid.pages[0].page);
        assert_eq!(page.matches("Packed(").count(), 4, "{page}");
        assert_eq!(page.matches("fill: Some([235, 235, 235])").count(), 6, "{page}");
        // drawn, the four fail past their headers and are left out; the page is drawn all the same
        assert!(super::page(&laid, 0).is_ok());
        // a page of its own each, every one is laid in
        let apart: Vec<Block> = blocks.iter().flat_map(|b| [b.clone(), Block::NewPage]).collect();
        let laid = lay_out(&apart, usize::MAX);
        let packed: usize = laid
            .pages
            .iter()
            .map(|p| format!("{:?}", p.page).matches("Packed(").count())
            .sum();
        assert_eq!(packed, 10);
    }

    /// Blocks laid out in a region of their own and put at a place: drawn and found there, their words counted on from the
    /// layout's, as laid out alone but moved.
    #[test]
    fn blocks_laid_out_in_a_region_are_put_where_their_place_is() {
        let blocks = [
            Block::Paragraph {
                spans: vec![Span {
                    text: "One two three four five six seven eight nine ten eleven twelve".to_string(),
                    ..Span::default()
                }],
                style: Style::body(),
            },
            Block::Paragraph {
                spans: vec![Span {
                    text: "Thirteen fourteen".to_string(),
                    ..Span::default()
                }],
                style: Style::body(),
            },
        ];
        let mut outer = Builder::for_region(400.0, None);
        outer.words = 5;
        let region = outer.lay_out_region(&blocks, 120.0, 1.0);
        assert!(region.height > SIZE * 3.0, "{}", region.height);
        assert_eq!(region.words, 14);
        let alone: Vec<Rect> = region.page.words.iter().map(|w| w.rect).collect();
        outer.put_region(&region, 30.0, 50.0, true);
        assert_eq!(outer.words, 19);
        assert_eq!(outer.page.numbers.first().copied().flatten(), Some(5));
        // put again as a header drawn again: no numbers, nothing counted
        outer.put_region(&region, 30.0, 300.0, false);
        assert_eq!(outer.words, 19);
        assert!(outer.page.numbers[14..].iter().all(Option::is_none));
        let (dx, dy) = ((30.0 * UNITS) as i32, (50.0 * UNITS) as i32);
        for (put, was) in outer.page.words.iter().zip(&alone) {
            assert_eq!((put.rect.left, put.rect.top), (was.left + dx, was.top + dy));
        }
        assert!(outer.page.text.starts_with("One two"));
    }
}
