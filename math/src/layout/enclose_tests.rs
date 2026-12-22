//! `menclose` against the sizes of the MathML in HTML5 Implementation Note (3.3.9), with a font made in code: ξ8
//! (OverbarRuleThickness) 0.1 em, the over- and underbar's gaps 0.2 and 0.3 em, their rules 0.1 and 0.15 em, the extra room 0.05
//! and 0.07 em; the content an `mspace` 2 em wide, 1 em high and 0.5 em deep.

use crate::font::Constant as C;
use crate::font::test_font::TestFont;
use crate::output::drawing::{Drawing, Item, Rule, Shape};
use crate::test_markup::read;

use super::enclose::{Notation, notations};
use super::layout;

fn font() -> TestFont {
    TestFont::new()
        .with(C::OverbarRuleThickness, 100.0)
        .with(C::OverbarVerticalGap, 200.0)
        .with(C::OverbarExtraAscender, 50.0)
        .with(C::UnderbarRuleThickness, 150.0)
        .with(C::UnderbarVerticalGap, 300.0)
        .with(C::UnderbarExtraDescender, 70.0)
}

const CONTENT: &str = r##"<mspace width="2em" height="1em" depth="0.5em" mathbackground="#000001"/>"##;

fn enclosed(notation: &str) -> Drawing {
    let math = read(&format!(
        r#"<math><menclose notation="{notation}">{CONTENT}</menclose></math>"#
    ))
    .unwrap();
    layout(&math, &font(), 10.0).unwrap()
}

fn close(actual: f32, expected: f32, what: &str) {
    assert!(
        (actual - expected).abs() < 1e-4,
        "{what}: {actual}, expected {expected}"
    );
}

/// The content's box (its background), and the rules drawn that are not it.
fn content(d: &Drawing) -> Rule {
    d.items
        .iter()
        .find_map(|i| match i {
            Item::Rule(r) if r.colour == Some([0, 0, 1]) => Some(*r),
            _ => None,
        })
        .unwrap()
}
fn rules(d: &Drawing) -> Vec<Rule> {
    d.items
        .iter()
        .filter_map(|i| match i {
            Item::Rule(r) if r.colour != Some([0, 0, 1]) => Some(*r),
            _ => None,
        })
        .collect()
}

#[test]
fn notations_are_read_as_mathml_4_says() {
    use Notation as N;
    // MathML 4: no attribute or an empty one draws nothing (MathML 3's default was longdiv)
    assert!(notations(None).is_empty());
    assert!(notations(Some("  ")).is_empty());
    // compared ASCII case-insensitively; unknown names ignored; box is its four sides, each once
    assert_eq!(
        notations(Some("BOX Left nothing")),
        vec![N::Left, N::Right, N::Top, N::Bottom]
    );
    // the note: actuarial is right top, madruwb right bottom; MathML 4's northeastarrow is MathML 3's updiagonalarrow
    assert_eq!(notations(Some("actuarial")), vec![N::Right, N::Top]);
    assert_eq!(notations(Some("madruwb")), vec![N::Right, N::Bottom]);
    assert_eq!(
        notations(Some("northeastarrow updiagonalarrow")),
        vec![N::UpDiagonalArrow]
    );
}

#[test]
fn no_notation_is_the_content_alone() {
    let d = enclosed("");
    close(d.width, 2.0, "width");
    close(d.ascent, 1.0, "ascent");
    close(d.descent, 0.5, "descent");
    assert_eq!(d.items.len(), 1);
}

#[test]
fn left_and_right_are_bars_of_xi8_3xi8_from_the_content() {
    // the note: a bar of ξ8, 3ξ8 from the content, ξ8 of room beyond; as long as the content and the over- and underbar's gap
    // and rule above and below
    let d = enclosed("left");
    let c = content(&d);
    close(c.x, 0.5, "the content after 5ξ8");
    close(d.width, 2.5, "width");
    let [bar] = rules(&d)[..] else { panic!() };
    close(bar.x, 0.1, "the bar after ξ8 of room");
    close(bar.width, 0.1, "the bar's thickness, ξ8");
    close(
        bar.y,
        -(1.0 + 0.2 + 0.1),
        "its top: content, OverbarVerticalGap, OverbarRuleThickness",
    );
    close(
        bar.y + bar.height,
        0.5 + 0.3 + 0.15,
        "its bottom: content, UnderbarVerticalGap, UnderbarRuleThickness",
    );
    close(d.ascent, 1.3, "ascent");
    close(d.descent, 0.95, "descent");
    let d = enclosed("right");
    close(content(&d).x, 0.0, "nothing before");
    close(d.width, 2.5, "width");
    close(rules(&d)[0].x, 2.3, "the bar 3ξ8 after the content");
}

#[test]
fn top_and_bottom_are_the_over_and_underbar_4xi8_longer_each_side() {
    let d = enclosed("top");
    let [bar] = rules(&d)[..] else { panic!() };
    close(content(&d).x, 0.4, "the content after 4ξ8");
    close(bar.x, 0.0, "the bar from the box's left edge");
    close(bar.width, 2.8, "the content and 4ξ8 each side");
    close(bar.y + bar.height, -1.2, "OverbarVerticalGap above the content");
    close(bar.height, 0.1, "OverbarRuleThickness");
    close(d.ascent, 1.0 + 0.2 + 0.1 + 0.05, "and OverbarExtraAscender above it");
    let d = enclosed("bottom");
    let [bar] = rules(&d)[..] else { panic!() };
    close(bar.y, 0.8, "UnderbarVerticalGap below the content");
    close(bar.height, 0.15, "UnderbarRuleThickness");
    close(
        d.descent,
        0.5 + 0.3 + 0.15 + 0.07,
        "and UnderbarExtraDescender below it",
    );
}

#[test]
fn a_box_has_its_corners_closed() {
    let d = enclosed("box");
    let rules = rules(&d);
    assert_eq!(rules.len(), 4);
    let left = rules.iter().map(|r| r.x).fold(f32::INFINITY, f32::min);
    let right = rules.iter().map(|r| r.x + r.width).fold(f32::NEG_INFINITY, f32::max);
    let top = rules.iter().map(|r| r.y).fold(f32::INFINITY, f32::min);
    let bottom = rules.iter().map(|r| r.y + r.height).fold(f32::NEG_INFINITY, f32::max);
    // the top bar's ends are the side bars' outer edges, and the side bars reach the top bar's top and the bottom bar's bottom
    for r in &rules {
        if r.width > 1.0 {
            close(r.x, left, "a horizontal bar starts at the left bar's outer edge");
            close(r.x + r.width, right, "and ends at the right bar's");
        } else {
            close(r.y, top, "a side bar starts at the top bar's top");
            close(r.y + r.height, bottom, "and ends at the bottom bar's bottom");
        }
    }
    close(d.width, 3.0, "5ξ8 each side");
}

#[test]
fn rounded_box_and_circle_follow_the_note() {
    // the note: the ink box grown by 7ξ8/2, corners and a pen of ξ8 (corners 3ξ8), ξ8 of room round the pen
    let d = enclosed("roundedbox");
    let Some(Item::Stroke(s)) = d.items.iter().find(|i| matches!(i, Item::Stroke(_))) else {
        panic!()
    };
    let Shape::RoundedBox {
        x,
        y,
        width,
        height,
        radius,
    } = s.shape
    else {
        panic!()
    };
    close(s.thickness, 0.1, "pen");
    close(radius, 0.3, "corners");
    close(width, 2.7, "width: the content and 7ξ8/2 each side");
    close(height, 2.2, "height");
    close(x, 0.15, "left: ξ8 of room and half the pen before it");
    close(y, -1.35, "top");
    close(d.width, 3.0, "the box: 5ξ8 each side");
    close(d.ascent, 1.5, "ascent");
    // an ellipse through the content's corners: radii √2/2 of its width and height
    let d = enclosed("circle");
    let Some(Item::Stroke(s)) = d.items.iter().find(|i| matches!(i, Item::Stroke(_))) else {
        panic!()
    };
    let Shape::Ellipse { cx, cy, rx, ry } = s.shape else {
        panic!()
    };
    close(rx, 2.0 * std::f32::consts::FRAC_1_SQRT_2, "rx");
    close(ry, 1.5 * std::f32::consts::FRAC_1_SQRT_2, "ry");
    close(cy, -0.25, "centred on the content's box");
    close(cx - content(&d).x, 1.0, "centred along x");
    close(d.width, 2.0 * rx + 0.1 + 0.2, "the ellipse, its pen and ξ8 each side");
}

#[test]
fn strikes_lie_over_the_content() {
    let d = enclosed("horizontalstrike");
    let [bar] = rules(&d)[..] else { panic!() };
    close(bar.y + bar.height / 2.0, -0.25, "through the middle of the box");
    close(bar.width, 2.0, "as wide as the content");
    close(d.width, 2.0, "the box unchanged");
    let d = enclosed("updiagonalstrike");
    let Some(Item::Stroke(s)) = d.items.iter().find(|i| matches!(i, Item::Stroke(_))) else {
        panic!()
    };
    let Shape::Line { x1, y1, x2, y2 } = s.shape else {
        panic!()
    };
    let x0 = content(&d).x;
    close(x1 - x0, 0.0, "from the left");
    close(y1, 0.5, "bottom");
    close(x2 - x0, 2.0, "to the right");
    close(y2, -1.0, "top");
    close(d.width, 2.1, "the box grown by ξ8/2 each side");
}

#[test]
fn radical_is_msqrt_and_longdiv_its_sign_a_parenthesis() {
    let sqrt = layout(
        &read(&format!("<math><msqrt>{CONTENT}</msqrt></math>")).unwrap(),
        &font(),
        10.0,
    )
    .unwrap();
    let radical = enclosed("radical");
    close(radical.width, sqrt.width, "width");
    close(radical.ascent, sqrt.ascent, "ascent");
    close(radical.descent, sqrt.descent, "descent");
    let font = font();
    let paren = crate::font::MathFont::glyph(&font, ')').unwrap();
    let d = enclosed("longdiv");
    assert!(d.items.iter().any(|i| matches!(i, Item::Glyph(g) if g.id == paren)));
    // the bar: ξ8 thick, 3ξ8 above the content's ink, ξ8 above it
    let [bar] = rules(&d)[..] else { panic!() };
    close(bar.height, 0.1, "rule");
    close(bar.y + bar.height, -1.3, "3ξ8 above the content");
    close(d.ascent, 1.5, "ξ8 above the bar");
}

#[test]
fn colour_and_phantom() {
    let math = read(&format!(
        r#"<math><menclose notation="box circle updiagonalarrow phasorangle" mathcolor="red">{CONTENT}</menclose></math>"#
    ))
    .unwrap();
    let d = layout(&math, &font(), 10.0).unwrap();
    for item in &d.items {
        let colour = match item {
            Item::Rule(r) if r.colour == Some([0, 0, 1]) => continue,
            Item::Rule(r) => r.colour,
            Item::Stroke(s) => s.colour,
            Item::Triangle(t) => t.colour,
            Item::Glyph(g) => g.colour,
        };
        assert_eq!(colour, Some([255, 0, 0]));
    }
    // every shape inside the box
    for item in &d.items {
        let right = item.right().unwrap();
        assert!(
            item.x() >= -1e-4 && right <= d.width + 1e-4,
            "{item:?} in 0..{}",
            d.width
        );
    }
    let math = read(&format!(
        r#"<math><mphantom><menclose notation="box">{CONTENT}</menclose></mphantom></math>"#
    ))
    .unwrap();
    let d = layout(&math, &font(), 10.0).unwrap();
    assert!(
        d.items
            .iter()
            .all(|i| matches!(i, Item::Rule(r) if r.colour == Some([0, 0, 1])))
    );
    close(d.width, 3.0, "room kept");
}

#[test]
fn nested_enclosures_stay_bounded() {
    // as deep as the reader allows: each level grows the box by a few ξ8 and paints a handful of shapes
    let open = r#"<menclose notation="box roundedbox circle longdiv radical updiagonalarrow phasorangle">"#;
    let markup = format!("<math>{}<mi>x</mi>{}</math>", open.repeat(60), "</menclose>".repeat(60));
    let start = std::time::Instant::now();
    let math = read(&markup).unwrap();
    match layout(&math, &font(), 10.0) {
        Ok(d) => assert!(d.width.is_finite() && d.items.len() < 2_000),
        Err(e) => assert_eq!(e, super::LayoutError::TooLarge),
    }
    assert!(start.elapsed().as_secs() < 2);
}
