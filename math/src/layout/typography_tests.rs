//! Typography from the font (step 6b): `ssty` forms in scripts, the math kern of scripts, `dtls` bases and `flac` accents,
//! with a font made in code (OpenType 1.9.1: MathKernInfo; the Layout Tag Registry's tags for math processing).

use crate::font::test_font::{Shape, TestFont};
use crate::font::{Constant as C, Corner, GlyphForm, GlyphId, MathFont};
use crate::output::drawing::{Drawing, Item};
use crate::test_markup::read;

use super::layout;

fn laid(markup: &str, font: &TestFont) -> Drawing {
    layout(&read(markup).unwrap(), font, 10.0).unwrap()
}

fn close(actual: f32, expected: f32, what: &str) {
    assert!(
        (actual - expected).abs() < 1e-4,
        "{what}: {actual}, expected {expected}"
    );
}

/// The glyphs drawn, with their x and scale.
fn glyphs(d: &Drawing) -> Vec<(GlyphId, f32, f32)> {
    d.items
        .iter()
        .filter_map(|i| match i {
            Item::Glyph(g) => Some((g.id, g.x, g.scale)),
            _ => None,
        })
        .collect()
}

fn shape(advance: f32, ascent: f32) -> Shape {
    Shape {
        advance,
        ascent,
        descent: 0.0,
        italic: 0.0,
    }
}

#[test]
fn scripts_take_the_script_style_forms() {
    let mut font = TestFont::new();
    let two = font.glyph('2').unwrap();
    let level1 = font.add_shape(shape(1200.0, 700.0));
    let level2 = font.add_shape(shape(1400.0, 700.0));
    font.forms.insert((two.0, GlyphForm::Script(1)), level1);
    font.forms.insert((two.0, GlyphForm::Script(2)), level2);
    // the base keeps its glyph, the script takes the first alternate, a script of a script the second
    let d = laid(
        "<math><msup><mn>2</mn><msup><mn>2</mn><mn>2</mn></msup></msup></math>",
        &font,
    );
    let ids: Vec<GlyphId> = glyphs(&d).iter().map(|g| g.0).collect();
    assert_eq!(ids, [two, level1, level2]);
    // the box takes the form's advance: the second script starts after the first's 1 200 units at 0.71
    let g = glyphs(&d);
    close(g[2].1 - g[1].1, 1.2 * 0.71, "the first script's advance is its form's");
    // a font with no form: the glyph itself
    let plain = laid("<math><msup><mn>2</mn><mn>2</mn></msup></math>", &TestFont::new());
    assert!(glyphs(&plain).iter().all(|g| g.0 == two));
}

/// A font whose `1` kerns at its top right by -100 units below 500 units and -200 above, at its bottom right by -150, and
/// whose `2` kerns at its bottom left by -50 and at its top left by -30.
fn kerning_font() -> TestFont {
    let mut font = TestFont::new();
    let one = font.glyph('1').unwrap();
    let two = font.glyph('2').unwrap();
    font.kerns.insert(
        (one.0, Corner::TopRight),
        vec![(500.0, -100.0), (f32::INFINITY, -200.0)],
    );
    font.kerns
        .insert((one.0, Corner::BottomRight), vec![(f32::INFINITY, -150.0)]);
    font.kerns
        .insert((two.0, Corner::BottomLeft), vec![(f32::INFINITY, -50.0)]);
    font.kerns
        .insert((two.0, Corner::TopLeft), vec![(f32::INFINITY, -30.0)]);
    font
}

#[test]
fn a_superscript_is_kerned_as_opentype_says() {
    // the superscript (scale 0.71, Core's fallback) is raised to the base's ink top (0.7 em, the constants being 0): both
    // correction heights are 700 units on the base (its top right band above 500: -200) and 0 on the script (-50 at 0.71)
    let d = laid("<math><msup><mn>1</mn><mn>2</mn></msup></math>", &kerning_font());
    let g = glyphs(&d);
    close(g[1].1, 1.0 - 0.2 - 0.05 * 0.71, "the superscript's x");
    close(d.width, 1.0 - 0.2 - 0.05 * 0.71 + 0.71, "the width ends after it");
    // with no kern in the font, right after the base
    let d = laid("<math><msup><mn>1</mn><mn>2</mn></msup></math>", &TestFont::new());
    close(glyphs(&d)[1].1, 1.0, "no kern");
}

#[test]
fn the_smaller_of_the_two_sums_is_taken() {
    // a superscript raised to 0.3 em (SuperscriptShiftUp) over a base whose ink top is at 0.7: at the script's bottom (300
    // units) the base's band below 500 (-100), at the base's top (700) the band above (-200): the smaller, -200
    let font = kerning_font()
        .with(C::SuperscriptShiftUp, 300.0)
        .with(C::SuperscriptBaselineDropMax, 700.0);
    let d = laid("<math><msup><mn>1</mn><mn>2</mn></msup></math>", &font);
    close(glyphs(&d)[1].1, 1.0 - 0.2 - 0.05 * 0.71, "the superscript's x");
}

#[test]
fn a_subscript_is_kerned_at_the_bottom_right() {
    let d = laid("<math><msub><mn>1</mn><mn>2</mn></msub></math>", &kerning_font());
    close(glyphs(&d)[1].1, 1.0 - 0.15 - 0.03 * 0.71, "the subscript's x");
}

#[test]
fn only_single_glyphs_are_kerned() {
    // a base of two glyphs is a box: OpenType allows kerns of zero for it
    let d = laid(
        "<math><msup><mrow><mn>1</mn><mn>1</mn></mrow><mn>2</mn></msup></math>",
        &kerning_font(),
    );
    close(glyphs(&d)[2].1, 2.0, "no kern after a row");
    // a row of one glyph is that glyph
    let d = laid(
        "<math><msup><mrow><mn>1</mn></mrow><mn>2</mn></msup></math>",
        &kerning_font(),
    );
    close(glyphs(&d)[1].1, 1.0 - 0.2 - 0.05 * 0.71, "a row of one is kerned");
}

#[test]
fn an_accent_takes_a_dotless_base_and_a_flat_form_over_a_high_one() {
    let mut font = TestFont::new();
    let hat = font.set('^', shape(500.0, 200.0));
    let italic_i = font.glyph('\u{1D456}').unwrap();
    let dotless = font.add_shape(shape(1000.0, 500.0));
    font.forms.insert((italic_i.0, GlyphForm::Dotless), dotless);
    let flat = font.add_shape(shape(500.0, 100.0));
    font.forms.insert((hat.0, GlyphForm::Flattened), flat);
    let font = font.with(C::FlattenedAccentBaseHeight, 600.0);
    let markup =
        |base: &str| format!(r#"<math><mover accent="true"><mi>{base}</mi><mo stretchy="false">^</mo></mover></math>"#);
    // i: its dotless form, 500 units high: under FlattenedAccentBaseHeight, the accent keeps its own form
    let d = laid(&markup("i"), &font);
    let ids: Vec<GlyphId> = glyphs(&d).iter().map(|g| g.0).collect();
    assert_eq!(ids, [dotless, hat]);
    // A: no dotless form; 700 units high, over 600: the flattened accent
    let d = laid(&markup("A"), &font);
    let ids: Vec<GlyphId> = glyphs(&d).iter().map(|g| g.0).collect();
    assert_eq!(ids, [font.glyph('A').unwrap(), flat]);
    // not an accent (accent="false"): neither
    let d = laid(
        r#"<math><mover accent="false"><mi>i</mi><mo stretchy="false">^</mo></mover></math>"#,
        &font,
    );
    let ids: Vec<GlyphId> = glyphs(&d).iter().map(|g| g.0).collect();
    assert_eq!(ids, [italic_i, hat]);
    // FlattenedAccentBaseHeight above the base: the accent's own form
    let high = {
        let mut f = TestFont::new();
        let hat = f.set('^', shape(500.0, 200.0));
        f.forms.insert((hat.0, GlyphForm::Flattened), flat);
        f.with(C::FlattenedAccentBaseHeight, 800.0)
    };
    let d = laid(&markup("A"), &high);
    assert!(glyphs(&d).iter().all(|g| g.0 != flat));
}

#[test]
fn a_hidden_or_stretched_box_is_left_as_it_is() {
    let mut font = TestFont::new();
    let italic_i = font.glyph('\u{1D456}').unwrap();
    let dotless = font.add_shape(shape(1000.0, 500.0));
    font.forms.insert((italic_i.0, GlyphForm::Dotless), dotless);
    font.set('^', shape(500.0, 200.0));
    // inside mphantom nothing is painted, the room is the dotless glyph's
    let d = laid(
        r#"<math><mphantom><mover accent="true"><mi>i</mi><mo>^</mo></mover></mphantom></math>"#,
        &font,
    );
    assert!(d.items.is_empty());
    // a base of two glyphs keeps them
    let d = laid(
        r#"<math><mover accent="true"><mrow><mi>i</mi><mi>i</mi></mrow><mo>^</mo></mover></math>"#,
        &font,
    );
    assert_eq!(glyphs(&d).iter().filter(|g| g.0 == italic_i).count(), 2);
}
