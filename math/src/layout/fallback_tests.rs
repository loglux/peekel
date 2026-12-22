//! A token with a character the math font lacks, set whole in the font of text the caller gives (step 6c).

use crate::font::MathFont;
use crate::font::test_font::{Shape, TestFont};
use crate::layout::LayoutError;
use crate::output::drawing::{Drawing, Glyph, Item};
use crate::test_markup::read;

use super::layout;

fn glyphs(d: &Drawing) -> Vec<Glyph> {
    d.items
        .iter()
        .filter_map(|i| match i {
            Item::Glyph(g) => Some(*g),
            _ => None,
        })
        .collect()
}

/// A math font without Cyrillic, and a font of text of 2 000 units per em whose `ж` and `ы` are 1 000 units wide (half an
/// em) and 1 400 high, and that also has an `x`.
fn fonts() -> TestFont {
    let mut text = TestFont::new();
    text.upem = 2000;
    let shape = Shape {
        advance: 1000.0,
        ascent: 1400.0,
        descent: 0.0,
        italic: 0.0,
    };
    text.set('ж', shape);
    text.set('ы', shape);
    let mut math = TestFont::new();
    math.other = Some(Box::new(text));
    math
}

#[test]
fn a_token_the_math_font_lacks_a_letter_of_is_set_whole_in_the_font_of_text() {
    let font = fonts();
    let other = font.other.as_ref().unwrap();
    let d = layout(
        &read("<math><mi>a</mi><mo>+</mo><mtext>жx</mtext></math>").unwrap(),
        &font,
        10.0,
    )
    .unwrap();
    let g = glyphs(&d);
    // a and + from the math font (key 0), the whole token from the other (key 1): its x too, not the math font's
    assert_eq!(g.iter().map(|g| g.font).collect::<Vec<_>>(), [0, 0, 1, 1]);
    assert_eq!(g[2].id, other.glyph('ж').unwrap());
    assert_eq!(g[3].id, other.glyph('x').unwrap());
    // in that font's units: ж is half an em (1 000 of 2 000)
    assert!((g[3].x - g[2].x - 0.5).abs() < 1e-4);
    // its ink: 1 400 of 2 000 units high
    assert!((d.ascent - 0.7).abs() < 1e-4, "{}", d.ascent);
    // in a script, at the script's size
    let d = layout(
        &read("<math><msup><mi>e</mi><mtext>ы</mtext></msup></math>").unwrap(),
        &font,
        10.0,
    )
    .unwrap();
    let g = glyphs(&d);
    assert_eq!(g[1].font, 1);
    assert!((g[1].scale - 0.71).abs() < 1e-4);
}

#[test]
fn no_font_has_it_the_formula_is_refused_as_before() {
    let font = fonts();
    let refused = layout(&read("<math><mtext>жщ</mtext></math>").unwrap(), &font, 10.0).err();
    assert_eq!(refused, Some(LayoutError::MissingGlyph('ж')));
    let plain = TestFont::new();
    let refused = layout(&read("<math><mtext>ж</mtext></math>").unwrap(), &plain, 10.0).err();
    assert_eq!(refused, Some(LayoutError::MissingGlyph('ж')));
    // white space needs no glyph and no other font
    let d = layout(&read("<math><mtext>a\u{2003}b</mtext></math>").unwrap(), &plain, 10.0).unwrap();
    assert!(glyphs(&d).iter().all(|g| g.font == 0));
}

#[test]
fn an_item_stays_small() {
    // the font's key takes the glyph's padding; strokes and triangles are boxed (math/docs/menclose.md)
    assert_eq!(std::mem::size_of::<Item>(), 24);
}
