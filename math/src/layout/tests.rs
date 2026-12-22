//! The layout against MathML Core's formulas and WPT's numbers.
//!
//! The WPT tests (`mathml/presentation-markup/*`, commit 7c0f718) measure boxes of `mspace` elements drawn with a font whose one
//! MATH constant is set to a round value (`fonts/math/*.woff`, 1 000 units per em, the constants the test does not concern set
//! to 0 by its script). Here the same markup is laid out with [`TestFont`] carrying the same constants, and each `mspace` the
//! test measures is found by a `mathbackground` of its own colour: the background is a rectangle exactly over its box. The
//! expectations are WPT's, in em (WPT's pixels at 10 px a em). The core's tests lay the same markup out with the real WPT fonts
//! (converted to OpenType), through its own reading of fonts.

use crate::font::test_font::{Shape, TestFont};
use crate::font::{Constant, GlyphId, MathFont};
use crate::output::drawing::{Drawing, Item, Rule};
use crate::test_markup::read;

use super::{LayoutError, layout};

/// WPT's fonts are used at 10 px.
const SIZE: f32 = 10.0;

fn laid(markup: &str, font: &TestFont) -> Drawing {
    let math = read(markup).expect("the test's markup");
    layout(&math, font, SIZE).expect("laid out")
}

/// The box of the `mspace` marked `mathbackground="#00000n"`.
fn mark(drawing: &Drawing, n: u8) -> Rule {
    drawing
        .items
        .iter()
        .find_map(|item| match item {
            Item::Rule(rule) if rule.colour == Some([0, 0, n]) => Some(*rule),
            _ => None,
        })
        .unwrap_or_else(|| panic!("no box marked {n}"))
}

fn top(r: Rule) -> f32 {
    r.y
}
fn bottom(r: Rule) -> f32 {
    r.y + r.height
}
fn left(r: Rule) -> f32 {
    r.x
}
fn right(r: Rule) -> f32 {
    r.x + r.width
}

fn close(actual: f32, expected: f32, what: &str) {
    assert!(
        (actual - expected).abs() < 1e-3,
        "{what}: {actual} em, expected {expected} em"
    );
}

/// A WPT font: these constants (in its units), every other 0.
fn wpt_font(constants: &[(Constant, f32)]) -> TestFont {
    let mut font = TestFont::new();
    for &(c, v) in constants {
        font = font.with(c, v);
    }
    font
}

/// A distance measured on a drawing.
type Check = fn(&Drawing) -> f32;
/// A case of a WPT test: its name, the font's constants, the markup, what is measured and WPT's expectation in em.
type Case = (&'static str, Vec<(Constant, f32)>, String, Check, f32);

/// A `mspace` of these sizes in em marked `n`.
fn space(n: u8, width: f32, height: f32, depth: f32) -> String {
    format!(r##"<mspace width="{width}em" height="{height}em" depth="{depth}em" mathbackground="#00000{n}"/>"##)
}

#[test]
fn wpt_frac_parameters_1() {
    use Constant as C;
    let blank = r#"<mspace width="3em"/>"#;
    // (constants, markup with the reference marked 1 and the measured part 2, which edges, the expectation in em)
    let ref_top_num_bottom: Check = |d| top(mark(d, 1)) - bottom(mark(d, 2));
    let den_top_ref_bottom: Check = |d| top(mark(d, 2)) - bottom(mark(d, 1));
    let cases: Vec<Case> = vec![
        (
            "AxisHeight",
            vec![(C::AxisHeight, 7000.0), (C::FractionRuleThickness, 1000.0)],
            format!(
                "<math>{}<mfrac>{}{blank}</mfrac></math>",
                space(1, 3.0, 0.0, 1.0),
                space(2, 3.0, 1.0, 0.0)
            ),
            ref_top_num_bottom,
            7.5,
        ),
        (
            "DenominatorDisplayStyleGapMin",
            vec![
                (C::FractionDenomDisplayStyleGapMin, 5000.0),
                (C::FractionRuleThickness, 1000.0),
            ],
            format!(
                r#"<math display="block">{}<mfrac>{blank}{}</mfrac></math>"#,
                space(1, 3.0, 0.5, 0.5),
                space(2, 3.0, 1.0, 0.0)
            ),
            den_top_ref_bottom,
            5.0,
        ),
        (
            "DenominatorDisplayStyleShiftDown",
            vec![
                (C::FractionDenominatorDisplayStyleShiftDown, 6000.0),
                (C::AxisHeight, 1000.0),
                (C::FractionRuleThickness, 1000.0),
            ],
            format!(
                r#"<math display="block">{}<mfrac>{blank}{}</mfrac></math>"#,
                space(1, 3.0, 1.0, 0.0),
                space(2, 3.0, 0.0, 1.0)
            ),
            den_top_ref_bottom,
            6.0,
        ),
        (
            "DenominatorDisplayStyleGapMin Displaystyle",
            vec![
                (C::FractionDenomDisplayStyleGapMin, 5000.0),
                (C::FractionRuleThickness, 1000.0),
            ],
            format!(
                r#"<math displaystyle="true">{}<mfrac>{blank}{}</mfrac></math>"#,
                space(1, 3.0, 0.5, 0.5),
                space(2, 3.0, 1.0, 0.0)
            ),
            den_top_ref_bottom,
            5.0,
        ),
        (
            "DenominatorDisplayStyleShiftDown Displaystyle on fraction",
            vec![
                (C::FractionDenominatorDisplayStyleShiftDown, 6000.0),
                (C::AxisHeight, 1000.0),
                (C::FractionRuleThickness, 1000.0),
            ],
            format!(
                r#"<math>{}<mfrac displaystyle="true">{blank}{}</mfrac></math>"#,
                space(1, 3.0, 1.0, 0.0),
                space(2, 3.0, 0.0, 1.0)
            ),
            den_top_ref_bottom,
            6.0,
        ),
        (
            "DenominatorGapMin",
            vec![
                (C::FractionDenominatorGapMin, 4000.0),
                (C::FractionRuleThickness, 1000.0),
            ],
            format!(
                "<math>{}<mfrac>{blank}{}</mfrac></math>",
                space(1, 3.0, 0.5, 0.5),
                space(2, 3.0, 1.0, 0.0)
            ),
            den_top_ref_bottom,
            4.0,
        ),
        (
            "DenominatorShiftDown",
            vec![
                (C::FractionDenominatorShiftDown, 3000.0),
                (C::AxisHeight, 1000.0),
                (C::FractionRuleThickness, 1000.0),
            ],
            format!(
                "<math>{}<mfrac>{blank}{}</mfrac></math>",
                space(1, 3.0, 1.0, 0.0),
                space(2, 3.0, 0.0, 1.0)
            ),
            den_top_ref_bottom,
            3.0,
        ),
        (
            "DenominatorGapMin Displaystyle on fraction (false)",
            vec![
                (C::FractionDenominatorGapMin, 4000.0),
                (C::FractionRuleThickness, 1000.0),
            ],
            format!(
                r#"<math displaystyle="true">{}<mfrac displaystyle="false">{blank}{}</mfrac></math>"#,
                space(1, 3.0, 0.5, 0.5),
                space(2, 3.0, 1.0, 0.0)
            ),
            den_top_ref_bottom,
            4.0,
        ),
        (
            "NumeratorDisplayStyleGapMin",
            vec![
                (C::FractionNumDisplayStyleGapMin, 8000.0),
                (C::FractionRuleThickness, 1000.0),
            ],
            format!(
                r#"<math display="block">{}<mfrac>{}{blank}</mfrac></math>"#,
                space(1, 3.0, 0.5, 0.5),
                space(2, 3.0, 0.0, 1.0)
            ),
            ref_top_num_bottom,
            8.0,
        ),
        (
            "NumeratorDisplayStyleShiftUp",
            vec![
                (C::FractionNumeratorDisplayStyleShiftUp, 2000.0),
                (C::AxisHeight, 1000.0),
                (C::FractionRuleThickness, 1000.0),
            ],
            format!(
                r#"<math display="block">{}<mfrac>{}{blank}</mfrac></math>"#,
                space(1, 3.0, 0.0, 1.0),
                space(2, 3.0, 1.0, 0.0)
            ),
            ref_top_num_bottom,
            2.0,
        ),
        (
            "NumeratorDisplayStyleGapMin Displaystyle on fraction",
            vec![
                (C::FractionNumDisplayStyleGapMin, 8000.0),
                (C::FractionRuleThickness, 1000.0),
            ],
            format!(
                r#"<math>{}<mfrac displaystyle="true">{}{blank}</mfrac></math>"#,
                space(1, 3.0, 0.5, 0.5),
                space(2, 3.0, 0.0, 1.0)
            ),
            ref_top_num_bottom,
            8.0,
        ),
        (
            "NumeratorGapMin",
            vec![(C::FractionNumeratorGapMin, 9000.0), (C::FractionRuleThickness, 1000.0)],
            format!(
                "<math>{}<mfrac>{}{blank}</mfrac></math>",
                space(1, 3.0, 0.5, 0.5),
                space(2, 3.0, 0.0, 1.0)
            ),
            ref_top_num_bottom,
            9.0,
        ),
        (
            "NumeratorShiftUp",
            vec![
                (C::FractionNumeratorShiftUp, 11000.0),
                (C::AxisHeight, 1000.0),
                (C::FractionRuleThickness, 1000.0),
            ],
            format!(
                "<math>{}<mfrac>{}{blank}</mfrac></math>",
                space(1, 3.0, 0.0, 1.0),
                space(2, 3.0, 1.0, 0.0)
            ),
            ref_top_num_bottom,
            11.0,
        ),
        (
            "FractionRuleThickness",
            vec![(C::FractionRuleThickness, 10000.0)],
            format!(
                "<math><mfrac>{}{}</mfrac></math>",
                space(1, 3.0, 1.0, 0.0),
                space(2, 3.0, 0.0, 1.0)
            ),
            |d| top(mark(d, 2)) - bottom(mark(d, 1)),
            10.0,
        ),
    ];
    for (name, constants, markup, check, expected) in cases {
        let drawing = laid(&markup, &wpt_font(&constants));
        close(check(&drawing), expected, name);
    }
}

#[test]
fn wpt_frac_parameters_2_stacks() {
    use Constant as C;
    let blank = r#"<mspace width="3em"/>"#;
    let stack = |attrs: &str, a: String, b: String| format!(r#"<mfrac linethickness="0px"{attrs}>{a}{b}</mfrac>"#);
    let cases: Vec<Case> = vec![
        (
            "BottomDisplayStyleShiftDown",
            vec![(C::StackBottomDisplayStyleShiftDown, 5000.0), (C::AxisHeight, 1000.0)],
            format!(
                r#"<math display="block">{}{}</math>"#,
                space(1, 3.0, 1.0, 0.0),
                stack("", blank.into(), space(2, 3.0, 0.0, 1.0))
            ),
            |d| top(mark(d, 2)) - bottom(mark(d, 1)),
            5.0,
        ),
        (
            "BottomShiftDown",
            vec![(C::StackBottomShiftDown, 6000.0), (C::AxisHeight, 1000.0)],
            format!(
                "<math>{}{}</math>",
                space(1, 3.0, 1.0, 0.0),
                stack("", blank.into(), space(2, 3.0, 0.0, 1.0))
            ),
            |d| top(mark(d, 2)) - bottom(mark(d, 1)),
            6.0,
        ),
        (
            "DisplayStyleGapMin on fraction",
            vec![(C::StackDisplayStyleGapMin, 4000.0)],
            format!(
                "<math>{}</math>",
                stack(
                    r#" displaystyle="true""#,
                    space(1, 3.0, 1.0, 0.0),
                    space(2, 3.0, 0.0, 1.0)
                )
            ),
            |d| top(mark(d, 2)) - bottom(mark(d, 1)),
            4.0,
        ),
        (
            "GapMin",
            vec![(C::StackGapMin, 8000.0)],
            format!(
                "<math>{}</math>",
                stack("", space(1, 3.0, 1.0, 0.0), space(2, 3.0, 0.0, 1.0))
            ),
            |d| top(mark(d, 2)) - bottom(mark(d, 1)),
            8.0,
        ),
        (
            "TopDisplayStyleShiftUp",
            vec![(C::StackTopDisplayStyleShiftUp, 3000.0), (C::AxisHeight, 1000.0)],
            format!(
                r#"<math display="block">{}{}</math>"#,
                space(1, 3.0, 0.0, 1.0),
                stack("", space(2, 3.0, 1.0, 0.0), blank.into())
            ),
            |d| top(mark(d, 1)) - bottom(mark(d, 2)),
            3.0,
        ),
        (
            "TopShiftUp with displaystyle false on fraction",
            vec![(C::StackTopShiftUp, 9000.0), (C::AxisHeight, 1000.0)],
            format!(
                r#"<math displaystyle="true">{}{}</math>"#,
                space(1, 3.0, 0.0, 1.0),
                stack(r#" displaystyle="false""#, space(2, 3.0, 1.0, 0.0), blank.into())
            ),
            |d| top(mark(d, 1)) - bottom(mark(d, 2)),
            9.0,
        ),
    ];
    for (name, constants, markup, check, expected) in cases {
        let drawing = laid(&markup, &wpt_font(&constants));
        close(check(&drawing), expected, name);
    }
}

/// WPT's radical fonts: a rule thickness of 1 000 and the radical sign with size variants 1 000 units wide.
fn radical_font(constants: &[(Constant, f32)]) -> TestFont {
    let mut font = wpt_font(constants);
    let surd = font.set(
        '√',
        Shape {
            advance: 1000.0,
            ascent: 1000.0,
            descent: 0.0,
            italic: 0.0,
        },
    );
    let variants: Vec<(GlyphId, f32)> = (1..=4)
        .map(|n| {
            let height = 2000.0 * n as f32;
            let g = font.add_shape(Shape {
                advance: 1000.0,
                ascent: height,
                descent: 0.0,
                italic: 0.0,
            });
            (g, height)
        })
        .collect();
    font.variants.insert(surd.0, variants);
    font
}

#[test]
fn wpt_root_parameters_1() {
    use Constant as C;
    let rule = (C::RadicalRuleThickness, 1000.0);
    // RadicalDegreeBottomRaisePercent: the index's bottom 25 % of the radical's height above its bottom
    let font = radical_font(&[(C::RadicalDegreeBottomRaisePercent, 25.0), rule]);
    let d = laid(
        &format!(
            "<math>{}<mroot>{}{}</mroot></math>",
            space(1, 3.0, 0.0, 1.0),
            space(3, 3.0, 10.0, 0.0),
            space(2, 3.0, 1.0, 0.0)
        ),
        &font,
    );
    let radical_height = (bottom(mark(&d, 3)) - top(mark(&d, 3))) + 1.0;
    close(
        top(mark(&d, 1)) - bottom(mark(&d, 2)),
        0.25 * radical_height,
        "RadicalDegreeBottomRaisePercent",
    );
    // the vertical gap (display and not), the extra ascender, the rule: the base's top below the radical's top
    for (constants, display, expected, name) in [
        (
            vec![(C::RadicalDisplayStyleVerticalGap, 7000.0), rule],
            true,
            8.0,
            "RadicalDisplayStyleVerticalGap",
        ),
        (
            vec![(C::RadicalExtraAscender, 3000.0), rule],
            false,
            4.0,
            "RadicalExtraAscender",
        ),
        (
            vec![(C::RadicalRuleThickness, 8000.0)],
            false,
            8.0,
            "RadicalRuleThickness",
        ),
        (
            vec![(C::RadicalVerticalGap, 6000.0), rule],
            false,
            7.0,
            "RadicalVerticalGap",
        ),
    ] {
        let font = radical_font(&constants);
        let block = if display { r#" display="block""# } else { "" };
        for element in ["msqrt", "mroot"] {
            let index = if element == "mroot" {
                r#"<mspace width="3em" height="1em"/>"#
            } else {
                ""
            };
            let d = laid(
                &format!(
                    r##"<math{block}><{element} mathbackground="#000001">{}{index}</{element}></math>"##,
                    space(2, 3.0, 1.0, 0.0)
                ),
                &font,
            );
            close(
                top(mark(&d, 2)) - top(mark(&d, 1)),
                expected,
                &format!("{name} ({element})"),
            );
        }
    }
    // RadicalKernAfterDegree: the index's right edge 5 em right of the radical sign's left edge (-5 000 after a 7 em index;
    // the kern is at most the index's width, so the index is kept at its size here: the real font's scale is the core's test)
    let font = radical_font(&[
        (C::RadicalKernAfterDegree, -5000.0),
        (C::ScriptScriptPercentScaleDown, 100.0),
        rule,
    ]);
    let d = laid(
        &format!(
            "<math><mroot>{}{}</mroot></math>",
            space(1, 3.0, 2.0, 0.0),
            space(2, 7.0, 1.0, 0.0)
        ),
        &font,
    );
    close(
        right(mark(&d, 2)) - (left(mark(&d, 1)) - 1.0),
        5.0,
        "RadicalKernAfterDegree",
    );
    // RadicalKernBeforeDegree: the index 4 em right of the radical's left edge
    let font = radical_font(&[(C::RadicalKernBeforeDegree, 4000.0), rule]);
    let d = laid(
        &format!(
            r##"<math><mroot mathbackground="#000001"><mspace width="3em" height="1em"/>{}</mroot></math>"##,
            space(2, 3.0, 1.0, 0.0)
        ),
        &font,
    );
    close(left(mark(&d, 2)) - left(mark(&d, 1)), 4.0, "RadicalKernBeforeDegree");
}

#[test]
fn wpt_subsup_parameters_1() {
    use Constant as C;
    let base = r#"<mspace height="2em" width="2em"/>"#;
    let one = r#"<mspace height="1em" width="1em"/>"#;
    // SpaceAfterScript after msub, msup, msubsup and each pair of mmultiscripts
    let font = wpt_font(&[(C::SpaceAfterScript, 3000.0)]);
    for (scripts, name) in [
        (format!("<msub>{base}{}</msub>", space(1, 1.0, 1.0, 0.0)), "msub"),
        (format!("<msup>{base}{}</msup>", space(1, 1.0, 1.0, 0.0)), "msup"),
        (
            format!("<msubsup>{base}<mspace/>{}</msubsup>", space(1, 1.0, 1.0, 0.0)),
            "msubsup",
        ),
    ] {
        let d = laid(&format!("<math>{scripts}{}</math>", space(2, 1.0, 1.0, 0.0)), &font);
        close(left(mark(&d, 2)) - right(mark(&d, 1)), 3.0, name);
    }
    let d = laid(
        &format!(
            "<math><mmultiscripts>{base}<none/>{}<none/>{}<none/>{}</mmultiscripts>{}</math>",
            space(1, 1.0, 1.0, 0.0),
            space(2, 1.0, 1.0, 0.0),
            space(3, 1.0, 1.0, 0.0),
            space(4, 1.0, 1.0, 0.0)
        ),
        &font,
    );
    close(left(mark(&d, 2)) - right(mark(&d, 1)), 3.0, "mmultiscripts first");
    close(left(mark(&d, 3)) - right(mark(&d, 2)), 3.0, "mmultiscripts second");
    close(left(mark(&d, 4)) - right(mark(&d, 3)), 3.0, "mmultiscripts last");
    // SuperscriptShiftUp, and SuperscriptShiftUpCramped inside msqrt
    for (constant, value, wrap) in [
        (C::SuperscriptShiftUp, 7.0, false),
        (C::SuperscriptShiftUpCramped, 5.0, true),
    ] {
        let font = wpt_font(&[(constant, value * 1000.0)]);
        let inner = format!(
            "{}<msup>{base}{}</msup><msubsup>{base}{one}{}</msubsup><mmultiscripts>{base}<none/>{}<none/>{}<none/>{}</mmultiscripts>",
            space(1, 1.0, 1.0, 0.0),
            space(2, 1.0, 1.0, 0.0),
            space(3, 1.0, 1.0, 0.0),
            space(4, 1.0, 1.0, 0.0),
            space(5, 1.0, 1.0, 0.0),
            space(6, 1.0, 1.0, 0.0)
        );
        let markup = if wrap {
            format!("<math><msqrt>{inner}</msqrt></math>")
        } else {
            format!("<math>{inner}</math>")
        };
        let d = laid(&markup, &font);
        for n in 2..=6 {
            close(
                bottom(mark(&d, 1)) - bottom(mark(&d, n)),
                value,
                &format!("{constant:?} {n}"),
            );
        }
    }
    // SubscriptShiftDown
    let font = wpt_font(&[(C::SubscriptShiftDown, 6000.0)]);
    let d = laid(
        &format!(
            "<math>{}<msub>{base}{}</msub><msubsup>{base}{}{one}</msubsup><mmultiscripts>{base}{}<none/>{}<none/></mmultiscripts></math>",
            space(1, 1.0, 1.0, 0.0),
            space(2, 1.0, 1.0, 0.0),
            space(3, 1.0, 1.0, 0.0),
            space(4, 1.0, 1.0, 0.0),
            space(5, 1.0, 1.0, 0.0)
        ),
        &font,
    );
    for n in 2..=5 {
        close(
            bottom(mark(&d, n)) - bottom(mark(&d, 1)),
            6.0,
            &format!("SubscriptShiftDown {n}"),
        );
    }
    // SubSuperscriptGapMin, alone and with SuperscriptBottomMaxWithSubscript
    for (constants, ref_bottom) in [
        (vec![(C::SubSuperscriptGapMin, 11000.0)], None),
        (
            vec![
                (C::SubSuperscriptGapMin, 11000.0),
                (C::SuperscriptBottomMaxWithSubscript, 3000.0),
            ],
            Some(3.0),
        ),
    ] {
        let font = wpt_font(&constants);
        let d = laid(
            &format!(
                "<math>{}<msubsup>{base}{}{}</msubsup><mmultiscripts>{base}<none/><none/>{}{}</mmultiscripts></math>",
                space(1, 1.0, 1.0, 0.0),
                space(2, 1.0, 1.0, 0.0),
                space(3, 1.0, 1.0, 0.0),
                space(4, 1.0, 1.0, 0.0),
                space(5, 1.0, 1.0, 0.0)
            ),
            &font,
        );
        for (sub, sup) in [(2, 3), (4, 5)] {
            close(top(mark(&d, sub)) - bottom(mark(&d, sup)), 11.0, "SubSuperscriptGapMin");
            if let Some(v) = ref_bottom {
                close(
                    bottom(mark(&d, 1)) - bottom(mark(&d, sup)),
                    v,
                    "SuperscriptBottomMaxWithSubscript",
                );
            }
        }
    }
    // SubscriptTopMax, SuperscriptBottomMin, SubscriptBaselineDropMin, SuperscriptBaselineDropMax
    let font = wpt_font(&[(C::SubscriptTopMax, 4000.0)]);
    let d = laid(
        &format!(
            "<math>{}<msub>{base}{}</msub></math>",
            space(1, 1.0, 1.0, 0.0),
            space(2, 1.0, 10.0, 0.0)
        ),
        &font,
    );
    close(bottom(mark(&d, 1)) - top(mark(&d, 2)), 4.0, "SubscriptTopMax");
    let font = wpt_font(&[(C::SuperscriptBottomMin, 8000.0)]);
    let d = laid(
        &format!(
            "<math>{}<msup>{base}{}</msup></math>",
            space(1, 1.0, 1.0, 0.0),
            space(2, 1.0, 0.0, 1.0)
        ),
        &font,
    );
    close(bottom(mark(&d, 1)) - bottom(mark(&d, 2)), 8.0, "SuperscriptBottomMin");
    let font = wpt_font(&[(C::SubscriptBaselineDropMin, 9000.0)]);
    let d = laid(
        &format!(
            "<math><msub>{}{}</msub></math>",
            space(1, 2.0, 2.0, 0.0),
            space(2, 1.0, 1.0, 0.0)
        ),
        &font,
    );
    close(
        bottom(mark(&d, 2)) - bottom(mark(&d, 1)),
        9.0,
        "SubscriptBaselineDropMin",
    );
    let font = wpt_font(&[(C::SuperscriptBaselineDropMax, 10000.0)]);
    let d = laid(
        &format!(
            "<math><msup>{}{}</msup></math>",
            space(1, 2.0, 15.0, 0.0),
            space(2, 1.0, 1.0, 0.0)
        ),
        &font,
    );
    close(
        bottom(mark(&d, 2)) - top(mark(&d, 1)),
        10.0,
        "SuperscriptBaselineDropMax",
    );
}

#[test]
fn scriptlevel_scales_by_the_fonts_percentages() {
    // WPT relations/css-styling/scriptlevel-001.html's font scriptpercentscaledown80-scriptscriptpercentscaledown40: a
    // script is 0.8 of the size, a script of a script 0.4
    let font = wpt_font(&[
        (Constant::ScriptPercentScaleDown, 80.0),
        (Constant::ScriptScriptPercentScaleDown, 40.0),
    ]);
    let d = laid(
        &format!(
            "<math><msup>{}<msup>{}{}</msup></msup></math>",
            space(1, 1.0, 1.0, 0.0),
            space(2, 1.0, 1.0, 0.0),
            space(3, 1.0, 1.0, 0.0)
        ),
        &font,
    );
    close(mark(&d, 1).width, 1.0, "level 0");
    close(mark(&d, 2).width, 0.8, "level 1");
    close(mark(&d, 3).width, 0.4, "level 2");
    // scriptlevel set and added; mathsize wins over font-size: math
    let d = laid(
        &format!(
            r#"<math><mstyle scriptlevel="2">{}<mstyle scriptlevel="-1">{}</mstyle></mstyle><mstyle mathsize="200%" scriptlevel="1">{}</mstyle></math>"#,
            space(1, 1.0, 1.0, 0.0),
            space(2, 1.0, 1.0, 0.0),
            space(3, 1.0, 1.0, 0.0)
        ),
        &font,
    );
    close(mark(&d, 1).width, 0.4, "scriptlevel 2");
    close(mark(&d, 2).width, 0.8, "scriptlevel -1 from 2");
    close(mark(&d, 3).width, 2.0, "mathsize 200%");
    // the depth of math-style compact fractions: the numerator of a fraction in a fraction is one level down
    let d = laid(
        &format!(
            "<math><mfrac>{}<mfrac>{}<mspace/></mfrac></mfrac></math>",
            space(1, 1.0, 1.0, 0.0),
            space(2, 1.0, 1.0, 0.0)
        ),
        &font,
    );
    close(mark(&d, 1).width, 0.8, "numerator of an inline fraction");
    close(mark(&d, 2).width, 0.4, "numerator of its numerator");
    // in display style the outer numerator keeps the size
    let d = laid(
        &format!(
            r#"<math display="block"><mfrac>{}<mspace/></mfrac></math>"#,
            space(1, 1.0, 1.0, 0.0)
        ),
        &font,
    );
    close(mark(&d, 1).width, 1.0, "numerator of a display fraction");
}

#[test]
fn tokens_are_their_ink_and_mi_is_italic() {
    let mut font = TestFont::new();
    font.set(
        '\u{1D465}',
        Shape {
            advance: 600.0,
            ascent: 450.0,
            descent: 10.0,
            italic: 50.0,
        },
    );
    let d = laid("<math><mi>x</mi></math>", &font);
    // the row's width ends with its last child's italic correction (3.3.1.2)
    close(d.width, 0.65, "advance and italic correction of italic x");
    close(d.ascent, 0.45, "ink ascent");
    close(d.descent, 0.01, "ink descent");
    let Item::Glyph(glyph) = d.items[0] else { panic!() };
    assert_eq!(Some(glyph.id), font.glyph('\u{1D465}'));
    // normal: the plain letter; an mi of several letters stays upright
    let d = laid(r#"<math><mi mathvariant="normal">x</mi><mi>sin</mi></math>"#, &font);
    let ids: Vec<GlyphId> = d
        .items
        .iter()
        .filter_map(|i| match i {
            Item::Glyph(g) => Some(g.id),
            _ => None,
        })
        .collect();
    let plain: Vec<GlyphId> = "xsin".chars().filter_map(|c| font.glyph(c)).collect();
    assert_eq!(ids, plain);
    // a slanted mi followed by an operator: its italic correction before the operator (3.3.1.2)
    let d = laid("<math><mi>x</mi><mn>1</mn></math>", &font);
    let xs: Vec<f32> = d
        .items
        .iter()
        .filter_map(|i| match i {
            Item::Glyph(g) => Some(g.x),
            _ => None,
        })
        .collect();
    close(xs[1], 0.6 + 0.05, "the italic correction after a slanted child");
}

#[test]
fn operators_are_spaced_by_the_dictionary() {
    let font = TestFont::new();
    // 1 + 2: + is infix, category B (4/18 em either side); each glyph is 1 em wide
    let d = laid("<math><mn>1</mn><mo>+</mo><mn>2</mn></math>", &font);
    close(d.width, 3.0 + 8.0 / 18.0, "1 + 2");
    // + 2: + first of a row of two is prefix, category D: no space
    let d = laid("<math><mo>+</mo><mn>2</mn></math>", &font);
    close(d.width, 2.0, "+2");
    // = is Default: 5/18 either side; given lspace 0 and rspace 1em
    let d = laid(
        r#"<math><mn>1</mn><mo lspace="0" rspace="1em">=</mo><mn>2</mn></math>"#,
        &font,
    );
    close(d.width, 4.0, "lspace and rspace given");
    // an mrow holding only an operator is embellished: its parent spaces it, not itself
    let d = laid("<math><mn>1</mn><mrow><mo>=</mo></mrow><mn>2</mn></math>", &font);
    close(d.width, 3.0 + 10.0 / 18.0, "embellished mrow");
    // a script's operator is spaced at the script's size
    let d = laid(
        "<math><msup><mn>1</mn><mrow><mn>2</mn><mo>+</mo><mn>3</mn></mrow></msup></math>",
        &font,
    );
    // the font's ScriptPercentScaleDown is 0, so Core's 0.71; its SpaceAfterScript is 0
    close(d.width, 1.0 + 0.71 * (3.0 + 8.0 / 18.0), "spacing in a script");
}

#[test]
fn a_large_operator_in_display_style_takes_a_size_variant() {
    let mut font = TestFont::new().with(Constant::DisplayOperatorMinHeight, 2000.0);
    let sum = font.glyph('∑').unwrap();
    let big = font.add_shape(Shape {
        advance: 1500.0,
        ascent: 1500.0,
        descent: 700.0,
        italic: 0.0,
    });
    font.variants.insert(sum.0, vec![(big, 2200.0)]);
    let d = laid(r#"<math display="block"><mo>∑</mo></math>"#, &font);
    let Item::Glyph(g) = d.items[0] else { panic!() };
    assert_eq!(g.id, big);
    // symmetric on the axis (0 in this font): 1.1 em above and below
    close(d.ascent, 1.1, "ascent");
    close(d.descent, 1.1, "descent");
    // inline: the glyph itself
    let d = laid("<math><mo>∑</mo></math>", &font);
    let Item::Glyph(g) = d.items[0] else { panic!() };
    assert_eq!(g.id, sum);
}

#[test]
fn a_fraction_bar_is_a_rule_on_the_axis_and_numalign_is_read() {
    let font = TestFont::new()
        .with(Constant::AxisHeight, 250.0)
        .with(Constant::FractionRuleThickness, 60.0);
    let d = laid(
        r#"<math><mfrac numalign="left"><mn>1</mn><mrow><mn>2</mn><mn>3</mn></mrow></mfrac></math>"#,
        &font,
    );
    let rule = d
        .items
        .iter()
        .find_map(|i| match i {
            Item::Rule(r) => Some(*r),
            _ => None,
        })
        .unwrap();
    close(rule.y, -(0.25 + 0.03), "bar's top");
    close(rule.height, 0.06, "bar's thickness");
    // the parts are one level down in an inline fraction: 0.71 of the size (the font gives no percentage)
    close(rule.width, 2.0 * 0.71, "bar as wide as the content");
    close(rule.x, 0.1, "a pixel of padding at 10 px");
    close(d.width, 2.0 * 0.71 + 0.2, "padding at both sides");
    let Item::Glyph(numerator) = d.items[0] else { panic!() };
    close(numerator.x, 0.1, "numerator at the left");
    // linethickness: 200 % of the default, a length, 0
    for (value, thickness) in [("200%", 0.12), ("0.5em", 0.5), ("2", 0.12), ("thick", 0.12)] {
        let d = laid(
            &format!(r#"<math><mfrac linethickness="{value}"><mn>1</mn><mn>2</mn></mfrac></math>"#),
            &font,
        );
        let rule = d.items.iter().find_map(|i| match i {
            Item::Rule(r) => Some(*r),
            _ => None,
        });
        close(rule.unwrap().height, thickness, value);
    }
    let d = laid(
        r#"<math><mfrac linethickness="0"><mn>1</mn><mn>2</mn></mfrac></math>"#,
        &font,
    );
    assert!(!d.items.iter().any(|i| matches!(i, Item::Rule(_))));
}

#[test]
fn mpadded_reads_core_and_legacy_lengths() {
    let font = TestFont::new();
    // the inner box: one glyph 1 em wide, 0.7 em high
    for (attrs, width, ascent, descent, x, shift) in [
        ("", 1.0, 0.7, 0.0, 0.0, 0.0),
        (
            r#"width="3em" height="1em" depth="2em" lspace="0.5em" voffset="0.25em""#,
            3.0,
            1.0,
            2.0,
            0.5,
            0.25,
        ),
        (r#"width="+1em" height="-0.2em""#, 2.0, 0.5, 0.0, 0.0, 0.0),
        (
            r#"width="2width" height="50%" depth="1height""#,
            2.0,
            0.35,
            0.7,
            0.0,
            0.0,
        ),
        (r#"lspace="-1em""#, 1.0, 0.7, 0.0, 0.0, 0.0),
    ] {
        let d = laid(&format!("<math><mpadded {attrs}><mn>1</mn></mpadded></math>"), &font);
        close(d.width, width, &format!("{attrs}: width"));
        close(d.ascent, ascent, &format!("{attrs}: ascent"));
        close(d.descent, descent, &format!("{attrs}: descent"));
        let Item::Glyph(g) = d.items[0] else { panic!() };
        close(g.x, x, &format!("{attrs}: lspace"));
        close(-g.y, shift, &format!("{attrs}: voffset"));
    }
}

#[test]
fn mphantom_takes_room_and_paints_nothing_merror_is_framed() {
    let font = TestFont::new();
    let d = laid(
        "<math><mphantom><mn>1</mn><mo>+</mo></mphantom><mn>2</mn></math>",
        &font,
    );
    assert_eq!(d.glyphs(), 1);
    assert!(d.width > 2.0);
    let d = laid("<math><merror><mtext>e</mtext></merror></math>", &font);
    close(d.width, 1.0 + 0.2, "a pixel of border at each side");
    let reds = d
        .items
        .iter()
        .filter(|i| matches!(i, Item::Rule(r) if r.colour == Some([255, 0, 0])))
        .count();
    assert_eq!(reds, 4);
}

#[test]
fn colours_and_variants_of_mstyle() {
    let font = TestFont::new();
    let d = laid(
        r##"<math><mstyle mathcolor="#ff0000" mathvariant="bold"><mn>1</mn></mstyle></math>"##,
        &font,
    );
    let Item::Glyph(g) = d.items[0] else { panic!() };
    assert_eq!(g.colour, Some([255, 0, 0]));
    // the font has no bold 1: the plain one is drawn
    assert_eq!(Some(g.id), font.glyph('1'));
}

#[test]
fn what_is_not_laid_out_is_refused() {
    let font = TestFont::new();
    let refuse = |markup: &str| layout(&read(markup).unwrap(), &font, SIZE).err();
    // every element is laid out since step 6 (menclose)
    assert_eq!(refuse("<math><menclose><mi>x</mi></menclose></math>"), None);
    assert_eq!(
        refuse("<math><mtext>ж</mtext></math>"),
        Some(LayoutError::MissingGlyph('ж'))
    );
    // white space and invisible operators need no glyph
    assert_eq!(
        refuse("<math><mi>a</mi><mo>\u{2062}</mo><mtext>\u{2003}</mtext></math>"),
        None
    );
    let mut no_math = TestFont::new();
    no_math.math = false;
    assert_eq!(
        layout(&read("<math><mi>x</mi></math>").unwrap(), &no_math, SIZE).err(),
        Some(LayoutError::BadFont)
    );
}

#[test]
fn hostile_formulas_are_refused_or_bounded_quickly() {
    let font = TestFont::new();
    let start = std::time::Instant::now();
    // the deepest tree the reader takes: 63 nested fractions
    let deep = format!(
        "<math>{}<mn>1</mn>{}</math>",
        "<mfrac><mn>1</mn>".repeat(62),
        "</mfrac>".repeat(62)
    );
    let d = layout(&read(&deep).unwrap(), &font, SIZE).unwrap();
    assert!(d.width.is_finite() && d.ascent.is_finite());
    // the most glyphs: 65 536 characters of text in tokens is past MAX_GLYPHS
    let tokens = format!("<math>{}</math>", "<mn>1111111111111111</mn>".repeat(4000));
    assert_eq!(
        layout(&read(&tokens).unwrap(), &font, SIZE).err(),
        Some(LayoutError::TooManyGlyphs)
    );
    // lengths at their limit on thousands of spaces: wider than MAX_EXTENT_EM
    let wide = format!("<math>{}</math>", r#"<mspace width="1000em"/>"#.repeat(5000));
    assert_eq!(
        layout(&read(&wide).unwrap(), &font, SIZE).err(),
        Some(LayoutError::TooLarge)
    );
    // a huge mathsize and scriptlevel past its range: bounded, finite
    let sized = r#"<math><mstyle mathsize="1000em"><mstyle mathsize="1000em"><mn>1</mn></mstyle></mstyle><mstyle scriptlevel="-100"><mn>1</mn></mstyle></math>"#;
    let d = layout(&read(sized).unwrap(), &font, SIZE).unwrap();
    assert!(d.width.is_finite() && d.width <= 200.0);
    // a malformed mmultiscripts, fractions and roots of the wrong arity: rows
    for markup in [
        "<math><mmultiscripts><mi>x</mi><mi>y</mi></mmultiscripts></math>",
        "<math><mmultiscripts><mprescripts/><mi>x</mi></mmultiscripts></math>",
        "<math><mmultiscripts><mi>x</mi><mprescripts/><mprescripts/></mmultiscripts></math>",
        "<math><mfrac><mi>x</mi></mfrac><mroot/><msub/><msubsup><mi>x</mi></msubsup></math>",
    ] {
        assert!(layout(&read(markup).unwrap(), &font, SIZE).is_ok(), "{markup}");
    }
    // a row of nearly MAX_NODES operators and identifiers, each operator's form found among its siblings
    let wide_row = format!("<math>{}</math>", "<mi>x</mi><mo>+</mo>".repeat(4900));
    let start_row = std::time::Instant::now();
    // (12 000 em wide: refused as too large, after it was laid out)
    assert_eq!(
        layout(&read(&wide_row).unwrap(), &font, SIZE).err(),
        Some(LayoutError::TooLarge)
    );
    let row_time = start_row.elapsed();
    assert!(row_time < std::time::Duration::from_secs(1), "{row_time:?}");
    // nested rows of embellished operators: each level asks for the core of the one inside
    let nested = format!("<math>{}<mo>+</mo>{}</math>", "<mrow>".repeat(60), "</mrow>".repeat(60));
    assert!(layout(&read(&nested).unwrap(), &font, SIZE).is_ok());
    // a size that is no size: taken as 16 px
    assert!(
        layout(
            &read("<math><mfrac><mn>1</mn><mn>2</mn></mfrac></math>").unwrap(),
            &font,
            f32::NAN
        )
        .is_ok()
    );
    assert!(start.elapsed() < std::time::Duration::from_secs(5));
}

// Tables (MathML Core 3.5, MathML 3 3.5): the font's x-height is 0.5 em, so a cell's padding is 0.4 em across and 0.25 em
// (0.5ex) up and down, and MathML 3's default spacing between cells 0.8 em and 0.5 em (1ex).

/// The table of `rows` (each a list of cells' markup) with `attributes` on `mtable`.
fn table(attributes: &str, rows: &[&[&str]]) -> String {
    let rows: String = rows
        .iter()
        .map(|cells| {
            format!(
                "<mtr>{}</mtr>",
                cells.iter().map(|c| format!("<mtd>{c}</mtd>")).collect::<String>()
            )
        })
        .collect();
    format!("<mtable {attributes}>{rows}</mtable>")
}

#[test]
fn wpt_table_default_styles_padding() {
    // WPT tables/table-default-styles-001.html: the table is its content and the cell's padding, 0.5ex 0.4em, round it; with
    // Ahem's x-height (0.8 em) that is WPT's 20 pixels at 25 pixels a em both ways
    let mut font = TestFont::new();
    font.x_height = Some(800.0);
    let reference = laid(&format!("<math>{}</math>", space(1, 0.8, 0.4, 0.0)), &font);
    let cell = laid(
        &format!(
            r##"<math><mtable mathbackground="#000002"><mtr><mtd>{}</mtd></mtr></mtable></math>"##,
            space(1, 0.8, 0.4, 0.0)
        ),
        &font,
    );
    let t = mark(&cell, 2);
    close(t.width, reference.width + 0.8, "the width");
    close(t.height, reference.ascent + reference.descent + 0.8, "the height");
    // the content in the middle of its padding
    close(left(mark(&cell, 1)) - left(t), 0.4, "the left padding");
    close(top(mark(&cell, 1)) - top(t), 0.4, "the top padding");
}

#[test]
fn wpt_table_axis_height() {
    // WPT tables/table-axis-height.html: the table's middle is AxisHeight above the baseline (5 000 units, 5 em)
    let font = wpt_font(&[(Constant::AxisHeight, 5000.0)]);
    let markup = format!(
        r##"<math>{}<mtable mathbackground="#000002"><mtr><mtd><mspace width="10em" height="0.1em"/></mtd></mtr></mtable></math>"##,
        space(1, 5.0, 0.1, 0.0)
    );
    let d = laid(&markup, &font);
    let t = mark(&d, 2);
    close(bottom(mark(&d, 1)) - (top(t) + bottom(t)) / 2.0, 5.0, "AxisHeight");
}

#[test]
fn wpt_table_cells_in_rows_and_columns() {
    // WPT tables/table-001.html: the cells of a row on one line, left to right; those of a column one above the other, their
    // left edges aligned. Here with the numbers: 2 em wide and 1 em high cells, 0.8 em between columns, 0.5 em between rows
    let font = TestFont::new();
    let s = |n| space(n, 2.0, 1.0, 0.0);
    let markup = format!(
        "<math>{}</math>",
        table(
            r##"mathbackground="#000009""##,
            &[&[&s(1), &s(2), &s(3)], &[&s(4), &s(5), &s(6)]]
        )
    );
    let d = laid(&markup, &font);
    let t = mark(&d, 9);
    for (n, row, column) in [(1, 0, 0), (2, 0, 1), (3, 0, 2), (4, 1, 0), (5, 1, 1), (6, 1, 2)] {
        let cell = mark(&d, n);
        close(left(cell) - left(t), 0.4 + 2.8 * column as f32, "a column's left edge");
        close(top(cell) - top(t), 0.25 + 1.5 * row as f32, "a row's top");
    }
    close(t.width, 0.4 + 3.0 * 2.0 + 2.0 * 0.8 + 0.4, "the width");
    close(t.height, 0.25 + 2.0 + 0.5 + 0.25, "the height");
}

#[test]
fn wpt_table_cell_is_laid_out_as_mrow() {
    // WPT tables/table-cell-mrow-layout.html: the content of mtd is laid out as an mrow, and wrapping it in one changes nothing
    let font = TestFont::new();
    let content = format!(
        "{}{}{}",
        space(1, 1.0, 2.0, 2.0),
        space(2, 1.0, 3.0, 1.0),
        space(3, 1.0, 1.0, 3.0)
    );
    let row = laid(&format!("<math><mrow>{content}</mrow></math>"), &font);
    let cell = laid(
        &format!("<math><mtable><mtr><mtd>{content}</mtd></mtr></mtable></math>"),
        &font,
    );
    let wrapped = laid(
        &format!("<math><mtable><mtr><mtd><mrow>{content}</mrow></mtd></mtr></mtable></math>"),
        &font,
    );
    for n in 1..=3 {
        close(
            left(mark(&cell, n)) - left(mark(&cell, 1)),
            left(mark(&row, n)) - left(mark(&row, 1)),
            "x in the cell",
        );
        close(
            top(mark(&cell, n)) - top(mark(&cell, 1)),
            top(mark(&row, n)) - top(mark(&row, 1)),
            "y in the cell",
        );
    }
    assert_eq!(cell, wrapped);
    close(cell.width, row.width + 0.8, "the width");
}

#[test]
fn columnalign_and_rowalign_on_table_row_and_cell() {
    let font = TestFont::new();
    // column 0 is 3 em wide (its widest cell); its other cell is 1 em: left, right or centre as the table, row or cell says
    let wide = space(1, 3.0, 1.0, 0.0);
    let markup = |attrs: &str, row_attrs: &str, cell_attrs: &str| {
        format!(
            r#"<math><mtable {attrs}><mtr>{}</mtr><mtr {row_attrs}><mtd {cell_attrs}>{}</mtd></mtr></mtable></math>"#,
            format_args!("<mtd>{wide}</mtd>"),
            space(2, 1.0, 1.0, 0.0)
        )
    };
    let x = |attrs: &str, row: &str, cell: &str| {
        let d = laid(&markup(attrs, row, cell), &font);
        left(mark(&d, 2)) - left(mark(&d, 1))
    };
    close(x("", "", ""), 1.0, "centred by default");
    close(x(r#"columnalign="left""#, "", ""), 0.0, "the table's left");
    close(
        x(r#"columnalign="right left""#, "", ""),
        2.0,
        "the table's list: right for column 0",
    );
    close(
        x(r#"columnalign="left""#, r#"columnalign="right""#, ""),
        2.0,
        "the row's",
    );
    close(
        x(
            r#"columnalign="left""#,
            r#"columnalign="right""#,
            r#"columnalign="center""#,
        ),
        1.0,
        "the cell's",
    );
    // rows: a cell 1 em high beside one 3 em high (2 up, 1 down), aligned as rowalign says
    let tall = space(1, 1.0, 2.0, 1.0);
    let y = |attrs: &str| {
        let markup = format!(
            r#"<math><mtable {attrs}><mtr><mtd>{tall}</mtd><mtd>{}</mtd></mtr></mtable></math>"#,
            space(2, 1.0, 1.0, 0.0)
        );
        let d = laid(&markup, &font);
        top(mark(&d, 2)) - top(mark(&d, 1))
    };
    close(y(""), 1.0, "baselines aligned");
    close(y(r#"rowalign="top""#), 0.0, "tops");
    close(y(r#"rowalign="bottom""#), 2.0, "bottoms");
    close(y(r#"rowalign="center""#), 1.0, "centres");
}

#[test]
fn spacing_frame_and_equal_sizes() {
    let font = TestFont::new();
    let s = |n| space(n, 1.0, 1.0, 0.0);
    let x_of = |attrs: &str| {
        let d = laid(
            &format!(
                "<math>{}</math>",
                table(attrs, &[&[&s(1), &s(2), &s(3)], &[&s(4), &s(5), &s(6)]])
            ),
            &font,
        );
        (
            left(mark(&d, 2)) - right(mark(&d, 1)),
            left(mark(&d, 3)) - right(mark(&d, 2)),
            top(mark(&d, 4)) - bottom(mark(&d, 1)),
            d.width,
        )
    };
    let (a, b, rows, width) = x_of("");
    close(a, 0.8, "columnspacing's default");
    close(b, 0.8, "columnspacing's default");
    close(rows, 0.5, "rowspacing's default, 1ex");
    close(width, 0.4 + 3.0 + 1.6 + 0.4, "the width");
    let (a, b, rows, _) = x_of(r#"columnspacing="0 2em" rowspacing="0""#);
    close(a, 0.0, "the first gap");
    close(b, 2.0, "the second gap");
    close(rows, 0.0, "no space between rows");
    // a frame: framespacing round the cells (with none, Core's padding is there all the same)
    let (_, _, _, width) = x_of(r#"frame="solid" framespacing="1em 1em""#);
    close(width, 1.0 + 3.0 + 1.6 + 1.0, "the width with framespacing");
    let wide = laid(
        &format!(
            "<math>{}</math>",
            table(r#"equalcolumns="true""#, &[&[&space(1, 3.0, 1.0, 0.0), &s(2)]])
        ),
        &font,
    );
    close(
        left(mark(&wide, 2)) - left(mark(&wide, 1)),
        3.0 + 0.8 + 1.0,
        "equal columns: centred in 3 em",
    );
}

#[test]
fn spans_place_cells_as_html_does() {
    let font = TestFont::new();
    let s = |n| space(n, 1.0, 1.0, 0.0);
    // a cell spanning two columns: the row below has two cells under it; the wide cell's excess is spread evenly
    let spanned = format!(
        r#"<math><mtable><mtr><mtd columnspan="2">{}</mtd></mtr><mtr><mtd>{}</mtd><mtd>{}</mtd></mtr></mtable></math>"#,
        space(1, 4.8, 1.0, 0.0),
        s(2),
        s(3)
    );
    let d = laid(&spanned, &font);
    // the two columns are 2 em each (4.8 less the gap of 0.8, halved), the cells centred in them
    close(left(mark(&d, 3)) - left(mark(&d, 2)), 2.8, "the second column");
    close(
        left(mark(&d, 1)),
        left(mark(&d, 2)) - 0.5,
        "the spanning cell over both",
    );
    // a cell spanning two rows pushes the next row's cell to the right
    let down = format!(
        r#"<math><mtable><mtr><mtd rowspan="2">{}</mtd><mtd>{}</mtd></mtr><mtr><mtd>{}</mtd></mtr></mtable></math>"#,
        s(1),
        s(2),
        s(3)
    );
    let d = laid(&down, &font);
    close(left(mark(&d, 3)), left(mark(&d, 2)), "pushed into the second column");
    // rowspan="0" reaches the last row, as in HTML (WPT tables/columnspan-rowspan-006.html)
    let zero = format!(
        r#"<math><mtable><mtr><mtd rowspan="0">{}</mtd><mtd>{}</mtd></mtr><mtr><mtd>{}</mtd></mtr><mtr><mtd>{}</mtd></mtr></mtable></math>"#,
        s(1),
        s(2),
        s(3),
        s(4)
    );
    let d = laid(&zero, &font);
    close(left(mark(&d, 4)), left(mark(&d, 2)), "the third row pushed too");
    // a rowspan past the last row is cut there: the table is no taller than its rows
    let past = format!(
        r#"<math><mtable><mtr><mtd rowspan="9">{}</mtd></mtr></mtable></math>"#,
        s(1)
    );
    close(laid(&past, &font).ascent + laid(&past, &font).descent, 1.5, "one row");
}

/// The rules of a drawing that are not the marks of `mspace`s (the table's lines).
fn lines(d: &Drawing) -> Vec<Rule> {
    d.items
        .iter()
        .filter_map(|i| match i {
            Item::Rule(r) if r.colour.is_none() => Some(*r),
            _ => None,
        })
        .collect()
}

#[test]
fn lines_between_columns_and_rows_and_round_the_table() {
    let font = TestFont::new();
    let s = |n| space(n, 1.0, 1.0, 0.0);
    let grid = |attrs: &str| {
        laid(
            &format!(
                "<math>{}</math>",
                table(attrs, &[&[&s(1), &s(2), &s(3)], &[&s(4), &s(5), &s(6)]])
            ),
            &font,
        )
    };
    assert!(lines(&grid("")).is_empty());
    // one line between the first two columns, the whole height, in the middle of the gap
    let d = grid(r#"columnlines="solid none""#);
    let l = lines(&d);
    assert_eq!(l.len(), 1);
    close(
        l[0].x + l[0].width / 2.0,
        (right(mark(&d, 1)) + left(mark(&d, 2))) / 2.0,
        "in the gap",
    );
    close(l[0].height, d.ascent + d.descent, "the table's height");
    // rows and a frame
    assert_eq!(lines(&grid(r#"rowlines="solid""#)).len(), 1);
    assert_eq!(lines(&grid(r#"frame="solid""#)).len(), 4);
    // dashed: dashes, at most MAX_DASHES on a line
    let dashed = lines(&grid(r#"columnlines="dashed""#));
    assert!(dashed.len() > 2 && dashed.len() <= 2 * 64, "{}", dashed.len());
    // a cell spanning two columns breaks the line between them on its row
    let spanned = format!(
        r#"<math><mtable columnlines="solid"><mtr><mtd columnspan="2">{}</mtd></mtr><mtr><mtd>{}</mtd><mtd>{}</mtd></mtr></mtable></math>"#,
        space(1, 2.8, 1.0, 0.0),
        s(2),
        s(3)
    );
    let d = laid(&spanned, &font);
    let l = lines(&d);
    assert_eq!(l.len(), 1);
    assert!(top(l[0]) > bottom(mark(&d, 1)), "below the spanning cell only");
}

#[test]
fn align_places_the_table_on_the_line() {
    let font = wpt_font(&[(Constant::AxisHeight, 250.0)]);
    let s = |n| space(n, 1.0, 1.0, 0.0);
    let at = |attrs: &str| {
        let d = laid(&format!("<math>{}</math>", table(attrs, &[&[&s(1)], &[&s(2)]])), &font);
        (d.ascent, d.descent)
    };
    // 0.25 + 1 + 0.5 + 1 + 0.25 = 3 em high
    let (a, d) = at("");
    close(a, 1.5 + 0.25, "the centre on the axis");
    close(d, 1.5 - 0.25, "the centre on the axis");
    close(at(r#"align="center""#).0, 1.5, "the centre on the baseline");
    close(at(r#"align="top""#).0, 0.0, "the top on the baseline");
    close(at(r#"align="bottom""#).0, 3.0, "the bottom on the baseline");
    close(at(r#"align="baseline 1""#).0, 1.25, "the first row's baseline");
    close(at(r#"align="baseline -1""#).0, 2.75, "the last row's baseline");
    close(at(r#"align="top 2""#).0, 1.75, "the second row's top");
    close(at(r#"align="axis 9""#).0, 1.75, "a row out of range: as axis");
}

#[test]
fn mlabeledtr_puts_its_label_beside_the_row() {
    let font = TestFont::new();
    let markup = |side: &str| {
        format!(
            r#"<math><mtable {side}><mlabeledtr><mtd>{}</mtd><mtd>{}</mtd></mlabeledtr><mtr><mtd>{}</mtd></mtr></mtable></math>"#,
            space(1, 1.0, 1.0, 0.0),
            space(2, 2.0, 1.0, 0.0),
            space(3, 2.0, 1.0, 0.0)
        )
    };
    let d = laid(&markup(""), &font);
    // the grid is one column 2 em wide; the label after it, 0.8 em away
    close(left(mark(&d, 1)), 0.4 + 2.0 + 0.4 + 0.8, "the label on the right");
    close(top(mark(&d, 1)), top(mark(&d, 2)), "on its row's baseline");
    let d = laid(&markup(r#"side="left" minlabelspacing="1em""#), &font);
    close(left(mark(&d, 1)), 0.0, "on the left");
    close(left(mark(&d, 2)), 1.0 + 1.0 + 0.4, "the grid after it");
}

#[test]
fn a_table_sets_its_cells_in_text_style_unless_it_says() {
    // mtable { math-style: compact }: a fraction in a cell of a block formula is in text style; displaystyle="true" on the
    // table sets display style in its cells (MathML 3's attribute, Core's presentational hint)
    let font = wpt_font(&[
        (Constant::FractionNumeratorShiftUp, 1000.0),
        (Constant::FractionNumeratorDisplayStyleShiftUp, 3000.0),
        (Constant::FractionRuleThickness, 100.0),
    ]);
    let fraction = format!("<mfrac>{}{}</mfrac>", space(1, 1.0, 1.0, 0.0), space(2, 1.0, 1.0, 0.0));
    let rise = |attrs: &str| {
        let d = laid(
            &format!(r#"<math display="block"><mtable {attrs}><mtr><mtd>{fraction}</mtd></mtr></mtable></math>"#),
            &font,
        );
        bottom(mark(&d, 2)) - bottom(mark(&d, 1))
    };
    // the numerator raised by its shift, the denominator lowered by half the bar and its own height (the gaps are 0); in text
    // style the parts are a script level down too, their 1 em spaces 0.71 em (Core's fallback scale)
    close(rise(""), 1.0 + 0.05 + 0.71, "text style");
    close(rise(r#"displaystyle="true""#), 3.0 + 1.05, "display style");
}

#[test]
fn hostile_tables_are_refused_or_bounded_quickly() {
    let font = TestFont::new();
    let start = std::time::Instant::now();
    // the most cells the reader takes, in one row, one column and a square: laid out, or refused as too large
    let row = format!(
        "<math><mtable><mtr>{}</mtr></mtable></math>",
        "<mtd><mn>1</mn></mtd>".repeat(3000)
    );
    assert_eq!(
        layout(&read(&row).unwrap(), &font, SIZE).err(),
        Some(LayoutError::TooLarge)
    );
    let column = format!(
        "<math><mtable>{}</mtable></math>",
        "<mtr><mtd><mn>1</mn></mtd></mtr>".repeat(1500)
    );
    assert_eq!(
        layout(&read(&column).unwrap(), &font, SIZE).err(),
        Some(LayoutError::TooLarge)
    );
    let square = format!(
        "<math><mtable>{}</mtable></math>",
        format!("<mtr>{}</mtr>", "<mtd><mn>1</mn></mtd>".repeat(50)).repeat(50)
    );
    assert!(layout(&read(&square).unwrap(), &font, SIZE).is_ok());
    // spans at their limit: a cell 1 000 columns wide over 9 rows of one cell, each of the rows below pushed by a cell above
    // spanning down to the last row (a staircase): placed in a grid of at most MAX_CELLS, or refused
    let wide = format!(
        r#"<math><mtable columnlines="dashed" rowlines="dashed" frame="dashed"><mtr><mtd columnspan="1000"><mn>1</mn></mtd></mtr>{}</mtable></math>"#,
        "<mtr><mtd><mn>1</mn></mtd></mtr>".repeat(9)
    );
    let r = layout(&read(&wide).unwrap(), &font, SIZE);
    assert!(
        matches!(r, Ok(_) | Err(LayoutError::TooLarge | LayoutError::TooManyGlyphs)),
        "{r:?}"
    );
    let stairs = format!(
        "<math><mtable>{}</mtable></math>",
        r#"<mtr><mtd rowspan="0"><mn>1</mn></mtd></mtr>"#.repeat(99)
    );
    let r = layout(&read(&stairs).unwrap(), &font, SIZE);
    assert!(matches!(r, Ok(_) | Err(LayoutError::TooLarge)), "{r:?}");
    // tables nested as deep as the reader takes them (three levels each): laid out
    let nested = format!(
        "<math>{}<mn>1</mn>{}</math>",
        "<mtable><mtr><mtd>".repeat(20),
        "</mtd></mtr></mtable>".repeat(20)
    );
    assert!(layout(&read(&nested).unwrap(), &font, SIZE).is_ok());
    // rubbish in every attribute: defaults
    let rubbish = format!(
        "<math>{}</math>",
        table(
            r#"columnalign="x 1e400" rowalign="" columnspacing="inf NaN -5em" rowspacing="1e40em" columnlines="solid x" frame="x" framespacing="x" align="axis 99999999999999999999" equalrows="maybe""#,
            &[&["<mn>1</mn>", "<mn>2</mn>"]]
        )
    );
    let d = layout(&read(&rubbish).unwrap(), &font, SIZE).unwrap();
    assert!(d.width.is_finite() && d.ascent.is_finite() && d.descent.is_finite());
    assert!(
        start.elapsed() < std::time::Duration::from_secs(5),
        "{:?}",
        start.elapsed()
    );
}

#[test]
fn alignment_groups_line_up_across_rows() {
    // MathML 2's alignment as the Springer books write it: `groupalign="{right left}"` and a `maligngroup` before "="
    let font = TestFont::new();
    let markup = format!(
        r#"<math><mtable groupalign="{{right left}}"><mtr><mtd>{}<maligngroup/>{}</mtd></mtr><mtr><mtd><maligngroup/>{}</mtd></mtr></mtable></math>"#,
        space(1, 2.0, 1.0, 0.0),
        space(2, 1.0, 1.0, 0.0),
        space(3, 3.0, 1.0, 0.0)
    );
    let d = laid(&markup, &font);
    close(left(mark(&d, 2)), left(mark(&d, 3)), "the second groups start together");
    close(
        right(mark(&d, 1)),
        left(mark(&d, 2)),
        "the first group right-aligned up to them",
    );
    close(d.width, 0.4 + 2.0 + 3.0 + 0.4, "the column is the widest groups");
    // the cell's own list wins: both groups to the left
    let own = markup.replace("<mtd>", r#"<mtd groupalign="left left">"#);
    let d = laid(&own, &font);
    close(left(mark(&d, 1)), 0.4, "left");
}

/// A font with stretchy fences, AxisHeight 250: `(` and `)` 1 em high centred on the axis (750 up, 250 down), size variants of
/// 1.5 and 2.5 em (centred alike), and an assembly of a bottom and a top of 1 em and an extender of half an em, connectors of
/// 200 and a minimum overlap of 100; `→` (inline axis) with the same; `√` with variants of 1 to 4 em and the same assembly.
fn fence_font() -> TestFont {
    use crate::font::{Assembly, Part};
    let mut font = TestFont::new().with(Constant::AxisHeight, 250.0);
    font.overlap = 100.0;
    let centred = |height: f32| Shape {
        advance: 400.0,
        ascent: height / 2.0 + 250.0,
        descent: height / 2.0 - 250.0,
        italic: 0.0,
    };
    let part = |font: &mut TestFont, height: f32| {
        font.add_shape(Shape {
            advance: 400.0,
            ascent: height,
            descent: 0.0,
            italic: 0.0,
        })
    };
    let bottom = part(&mut font, 1000.0);
    let extender = part(&mut font, 500.0);
    let top = part(&mut font, 1000.0);
    let assembly = Assembly {
        italic: 0.0,
        parts: vec![
            Part {
                glyph: bottom,
                start_connector: 0.0,
                end_connector: 200.0,
                full_advance: 1000.0,
                extender: false,
            },
            Part {
                glyph: extender,
                start_connector: 200.0,
                end_connector: 200.0,
                full_advance: 500.0,
                extender: true,
            },
            Part {
                glyph: top,
                start_connector: 200.0,
                end_connector: 0.0,
                full_advance: 1000.0,
                extender: false,
            },
        ],
    };
    for c in ['(', ')', '→'] {
        let base = font.set(c, centred(1000.0));
        let small = font.add_shape(centred(1500.0));
        let large = font.add_shape(centred(2500.0));
        font.variants
            .insert(base.0, vec![(base, 1000.0), (small, 1500.0), (large, 2500.0)]);
        font.assemblies.insert((base.0, true), assembly.clone());
    }
    let surd = font.glyph('√').unwrap();
    let variants: Vec<(GlyphId, f32)> = (1..=4)
        .map(|n| {
            let height = 1000.0 * n as f32;
            (
                font.add_shape(Shape {
                    advance: 800.0,
                    ascent: height,
                    descent: 0.0,
                    italic: 0.0,
                }),
                height,
            )
        })
        .collect();
    font.variants.insert(surd.0, variants);
    font.assemblies.insert((surd.0, true), assembly);
    font
}

/// The box of the `mo` marked `mathbackground="#00000n"`: its top and bottom (y down) and width.
fn operator_box(d: &Drawing, n: u8) -> (f32, f32, f32) {
    let r = mark(d, n);
    (top(r), bottom(r), r.width)
}

#[test]
fn a_fence_takes_the_first_size_variant_that_covers_the_row() {
    let font = fence_font();
    // U = (1.2, 0.3); symmetric about the axis (0.25): 0.95 either side, T = 1.9 em: the 2.5 em variant, centred on the axis
    let d = laid(
        r##"<math><mo mathbackground="#000001">(</mo><mspace width="1em" height="1.2em" depth="0.3em"/><mo mathbackground="#000002">)</mo></math>"##,
        &font,
    );
    for n in [1, 2] {
        let (top, bottom, _) = operator_box(&d, n);
        close(bottom - top, 2.5, "the variant's height");
        close((top + bottom) / 2.0, -0.25, "centred on the axis");
    }
    assert_eq!(d.stretches.variants, 2);
    assert_eq!(d.glyphs(), 2);
}

#[test]
fn a_fence_taller_than_its_variants_is_an_assembly() {
    let font = fence_font();
    // U = (4, 2): symmetric, 3.75 either side of the axis, T = 7.5 em; r = ceil((7500 - 2000 + 100) / (500 - 100)) = 14, 16
    // glyphs of 9 000 units with no overlap, so an overlap of 100 makes exactly 7 500 (MathML Core 5.3.1)
    let d = laid(
        r##"<math><mo mathbackground="#000001">(</mo><mspace width="1em" height="4em" depth="2em"/></math>"##,
        &font,
    );
    let (top, bottom, width) = operator_box(&d, 1);
    close(top, -4.0, "the assembly's top: the target's");
    close(bottom, 3.5, "its bottom");
    close(width, 0.4, "as wide as its parts");
    assert_eq!(d.stretches.assemblies, 1);
    assert_eq!(d.stretches.assembly_glyphs, 16);
    assert_eq!(d.glyphs(), 16);
    // the parts from the bottom up, each 0.4 em above the one before (half an em less the overlap), the bottom part's own
    // bottom on the assembly's
    let ys: Vec<f32> = d
        .items
        .iter()
        .filter_map(|i| match i {
            Item::Glyph(g) => Some(g.y),
            _ => None,
        })
        .collect();
    close(ys[0], 3.5, "the bottom part's origin");
    close(ys[0] - ys[1], 0.9, "the first extender: 1 em less the overlap above it");
    close(ys[1] - ys[2], 0.4, "the next extender");
}

#[test]
fn minsize_and_maxsize_bound_the_stretch() {
    let font = fence_font();
    let height = |markup: &str| {
        let d = laid(&format!("<math>{markup}</math>"), &font);
        let (top, bottom, _) = operator_box(&d, 1);
        (bottom - top, (top + bottom) / 2.0)
    };
    // TeX's \big as the De Gruyter book writes it: 1.19 em at least and at most; x is 0.7 em high, so T = 0.9 em is raised
    // to 1.19 about the axis and the 1.5 em variant drawn, centred on the axis
    let (h, middle) = height(r##"<mo mathbackground="#000001" minsize="1.19em" maxsize="1.19em">(</mo><mi>x</mi>"##);
    close(h, 1.5, "\\big: the 1.5 em variant");
    close(middle, -0.25, "on the axis");
    // Pandoc's \big: a unitless 1.2 is 1.2 times the glyph's own height (MathML 3), so the 1.5 em variant again
    let (h, _) = height(r##"<mo mathbackground="#000001" minsize="1.2" maxsize="1.2">(</mo><mi>x</mi>"##);
    close(h, 1.5, "a multiple of the glyph's height");
    // a percentage of the same: 240 % is 2.4 em, the 2.5 em variant
    let (h, _) = height(r##"<mo mathbackground="#000001" minsize="240%">(</mo><mi>x</mi>"##);
    close(h, 2.5, "a percentage of the glyph's height");
    // maxsize="1" beside a tall content: the glyph itself
    let (h, _) =
        height(r##"<mo mathbackground="#000001" maxsize="1">(</mo><mspace height="5em" depth="5em" width="1em"/>"##);
    close(h, 1.0, "maxsize of the glyph's own height");
    // stretchy="false": not stretched
    let (h, _) = height(
        r##"<mo mathbackground="#000001" stretchy="false">(</mo><mspace height="5em" depth="5em" width="1em"/>"##,
    );
    close(h, 1.0, "not stretchy");
    // the inline axis: an arrow beside a tall content is not stretched vertically, even when made stretchy
    let (h, _) = height(
        r##"<mo mathbackground="#000001" stretchy="true">→</mo><mspace height="5em" depth="5em" width="1em"/>"##,
    );
    close(h, 1.0, "an operator of the inline axis");
}

#[test]
fn only_stretchy_operators_take_their_own_size_counted_once() {
    let font = fence_font();
    let d = laid("<math><mrow><mo>(</mo><mo>)</mo></mrow></math>", &font);
    close(d.ascent, 0.75, "their own height");
    close(d.descent, 0.25, "their own depth");
    // the first try at a constraint of (0, 0) is not counted
    assert_eq!(d.stretches.base, 2);
    assert_eq!(d.glyphs(), 2);
}

#[test]
fn an_embellished_operator_passes_the_stretch_to_its_core() {
    let font = fence_font();
    // a fence with a subscript, and a fence in an mrow of its own with a space-like mtext: both are embellished operators
    for markup in [
        r##"<msub><mo mathbackground="#000001">(</mo><mi>i</mi></msub>"##,
        r##"<mrow><mo mathbackground="#000001">(</mo><mtext> </mtext></mrow>"##,
        r##"<mpadded><mo mathbackground="#000001">(</mo></mpadded>"##,
    ] {
        let d = laid(
            &format!(r#"<math>{markup}<mspace width="1em" height="1.2em" depth="0.3em"/></math>"#),
            &font,
        );
        let (top, bottom, _) = operator_box(&d, 1);
        close(bottom - top, 2.5, markup);
    }
}

#[test]
fn a_radical_round_a_tall_base_is_an_assembly() {
    let font = fence_font();
    let d = laid(
        r#"<math><msqrt><mspace width="1em" height="6em"/></msqrt></math>"#,
        &font,
    );
    assert_eq!(d.stretches.assemblies, 1);
    // the sign reaches the base's height (the rule and the gap are 0 in this font's constants, but its default rule thickness
    // 50 units and Core's fallbacks)
    assert!(d.ascent >= 6.0, "{}", d.ascent);
    // a base within the variants: the first variant tall enough
    let d = laid(
        r#"<math><msqrt><mspace width="1em" height="1.5em"/></msqrt></math>"#,
        &font,
    );
    assert_eq!((d.stretches.variants, d.stretches.assemblies), (1, 0));
}

#[test]
fn mfenced_fences_stretch_round_a_matrix() {
    let font = fence_font();
    let d = laid(
        "<math><mfenced><mtable><mtr><mtd><mn>1</mn></mtd></mtr><mtr><mtd><mn>2</mn></mtd></mtr><mtr><mtd><mn>3</mn></mtd></mtr></mtable></mfenced></math>",
        &font,
    );
    assert_eq!(d.stretches.variants + d.stretches.assemblies, 2, "{:?}", d.stretches);
    // the fences reach the table's height: three rows of 0.7 em at least
    assert!(d.ascent + d.descent >= 2.1, "{} + {}", d.ascent, d.descent);
}

#[test]
fn a_hostile_minsize_is_cut_and_many_are_refused() {
    let font = fence_font();
    // 1 000 em (the longest length read) of half-em extenders would be 2 500 glyphs: cut at MAX_ASSEMBLY_GLYPHS
    let start = std::time::Instant::now();
    let d = laid(r#"<math><mo minsize="1000em">(</mo><mi>x</mi></math>"#, &font);
    assert!(d.glyphs() <= crate::limits::MAX_ASSEMBLY_GLYPHS + 1, "{}", d.glyphs());
    assert_eq!(d.stretches.cut, 1);
    // an exponent is not a number here (the reader): maxsize="1e9em" is dropped, as if absent
    let d = laid(r#"<math><mo maxsize="1e9em">(</mo><mi>x</mi></math>"#, &font);
    assert_eq!(d.stretches.cut, 0);
    // a hundred such fences pass MAX_GLYPHS: the formula is refused (its linear text is shown)
    let many = r#"<mo minsize="1000em">(</mo>"#.repeat(100);
    let math = read(&format!("<math>{many}<mi>x</mi></math>")).unwrap();
    assert_eq!(layout(&math, &font, SIZE).err(), Some(LayoutError::TooManyGlyphs));
    assert!(start.elapsed() < std::time::Duration::from_secs(2));
}

#[test]
fn a_variant_a_rounding_short_of_the_target_is_taken() {
    // STIX Two Math's first variant of a fence is 1.187 em; a book's \big asks 1.19 em: the variant is taken (SHORT_BY_EM),
    // 1.2 em is too far and takes the next
    let mut font = fence_font();
    let bracket = font.set(
        '[',
        Shape {
            advance: 400.0,
            ascent: 750.0,
            descent: 250.0,
            italic: 0.0,
        },
    );
    let near = font.add_shape(Shape {
        advance: 400.0,
        ascent: 843.5,
        descent: 343.5,
        italic: 0.0,
    });
    let next = font.add_shape(Shape {
        advance: 400.0,
        ascent: 1000.0,
        descent: 500.0,
        italic: 0.0,
    });
    font.variants
        .insert(bracket.0, vec![(bracket, 1000.0), (near, 1187.0), (next, 1500.0)]);
    let drawn = |size: &str| {
        let d = laid(
            &format!(r#"<math><mo minsize="{size}" maxsize="{size}">[</mo><mi>x</mi></math>"#),
            &font,
        );
        let Item::Glyph(g) = d.items[0] else { panic!() };
        g.id
    };
    assert_eq!(drawn("1.19em"), near);
    assert_eq!(drawn("1.2em"), next);
}

#[test]
fn a_deprecated_angle_bracket_stretches_as_the_mathematical_one() {
    // U+2329 has no construction in the font, U+27E8 has: the fence is drawn with U+27E8's variant
    let mut font = fence_font();
    let shape = Shape {
        advance: 400.0,
        ascent: 750.0,
        descent: 250.0,
        italic: 0.0,
    };
    font.set('\u{2329}', shape);
    let angle = font.set('\u{27E8}', shape);
    let large = font.add_shape(Shape {
        advance: 400.0,
        ascent: 1500.0,
        descent: 1000.0,
        italic: 0.0,
    });
    font.variants.insert(angle.0, vec![(angle, 1000.0), (large, 2500.0)]);
    let d = laid(
        r#"<math><mo>〈</mo><mspace width="1em" height="1.2em" depth="0.3em"/></math>"#,
        &font,
    );
    let Item::Glyph(g) = d.items[0] else { panic!() };
    assert_eq!(g.id, large);
    // stretched to its own size (beside a lower x), it is U+27E8 too: one shape for the book's brackets
    let d = laid("<math><mo>〈</mo><mi>x</mi></math>", &font);
    let Item::Glyph(g) = d.items[0] else { panic!() };
    assert_eq!(g.id, angle);
    // not stretched (not stretchy here), its own glyph
    let d = laid(r#"<math><mo stretchy="false">〈</mo><mi>x</mi></math>"#, &font);
    let Item::Glyph(g) = d.items[0] else { panic!() };
    assert_eq!(Some(g.id), font.glyph('\u{2329}'));
}

/// The glyph drawn for `c` (its first, in the drawing's order).
fn glyph_of(d: &Drawing, font: &TestFont, c: char) -> crate::output::drawing::Glyph {
    let id = font.glyph(c).unwrap();
    d.items
        .iter()
        .find_map(|item| match item {
            Item::Glyph(g) if g.id == id => Some(*g),
            _ => None,
        })
        .unwrap_or_else(|| panic!("no glyph of {c}"))
}

/// A font for the scripts under and over: a spacing circumflex `^` 0.5 em wide whose ink is 0.6 to 0.9 em up (as an accent's
/// is), its top accent attachment at 0.25 em; the italic x's at 0.7 em of its 1 em; `∫` with an italic correction of 0.3 em;
/// `⏞` 0.5 em wide with variants of 1 and 2 em and an assembly of two ends of 0.6 em round an extender of 0.4 em.
fn under_over_font() -> TestFont {
    use crate::font::{Assembly, Part};
    let mut font = TestFont::new();
    font.overlap = 100.0;
    let hat = font.set(
        '^',
        Shape {
            advance: 500.0,
            ascent: 900.0,
            descent: -600.0,
            italic: 0.0,
        },
    );
    font.accents.insert(hat.0, 250.0);
    let x = font.glyph('\u{1D465}').unwrap();
    font.accents.insert(x.0, 700.0);
    font.set(
        '∫',
        Shape {
            advance: 1000.0,
            ascent: 700.0,
            descent: 0.0,
            italic: 300.0,
        },
    );
    let wide = |font: &mut TestFont, advance: f32| {
        font.add_shape(Shape {
            advance,
            ascent: 900.0,
            descent: -600.0,
            italic: 0.0,
        })
    };
    let brace = font.set(
        '\u{23DE}',
        Shape {
            advance: 500.0,
            ascent: 900.0,
            descent: -600.0,
            italic: 0.0,
        },
    );
    let (one, two) = (wide(&mut font, 1000.0), wide(&mut font, 2000.0));
    font.horizontal_variants
        .insert(brace.0, vec![(brace, 500.0), (one, 1000.0), (two, 2000.0)]);
    let (end, extender) = (wide(&mut font, 600.0), wide(&mut font, 400.0));
    let part = |glyph, start, end, full_advance, extender| Part {
        glyph,
        start_connector: start,
        end_connector: end,
        full_advance,
        extender,
    };
    let assembly = Assembly {
        italic: 0.0,
        parts: vec![
            part(end, 0.0, 200.0, 600.0, false),
            part(extender, 200.0, 200.0, 400.0, true),
            part(end, 200.0, 0.0, 600.0, false),
        ],
    };
    font.assemblies.insert((brace.0, false), assembly);
    font
}

#[test]
fn limits_over_and_under_in_display_and_as_scripts_inline() {
    use Constant as C;
    let font = under_over_font()
        .with(C::LowerLimitGapMin, 100.0)
        .with(C::UpperLimitGapMin, 200.0);
    let scripts = r##"<mspace mathbackground="#000002" width="5px" height="3px" depth="1px"/><mspace mathbackground="#000003" width="5px" height="3px" depth="1px"/>"##;
    // in display style ∑ is a large operator (its own glyph, 0.7 em up: the font has no variant of it). Under it: a drop of
    // its depth 0 + max(LowerLimitBaselineDropMin 0, LowerLimitGapMin 0.1 + the script's ascent 0.3) = 0.4, its top 0.1
    // down; over it: 0.7 + max(0, UpperLimitGapMin 0.2 + its depth 0.1) = 1, its bottom 0.9 up. Both centred on the sum,
    // after its lspace (3/18 em)
    let d = laid(
        &format!(r#"<math display="block"><munderover><mo>∑</mo>{scripts}</munderover></math>"#),
        &font,
    );
    close(top(mark(&d, 2)), 0.1, "the lower limit's top");
    close(bottom(mark(&d, 3)), -0.9, "the upper limit's bottom");
    for n in [2, 3] {
        close(left(mark(&d, n)), 3.0 / 18.0 + 0.25, "centred on the sum");
    }
    // inline, the sum's movablelimits makes them a subscript and a superscript after it (3.4.2.1)
    let d = laid(
        &format!("<math><munderover><mo>∑</mo>{scripts}</munderover></math>"),
        &font,
    );
    for n in [2, 3] {
        close(left(mark(&d, n)), 3.0 / 18.0 + 1.0, "after the sum");
    }
    // ... unless it says movablelimits="false"; ∫ has no movablelimits: its limits stay over and under
    for base in [r#"<mo movablelimits="false">∑</mo>"#, "<mo>∫</mo>"] {
        let d = laid(&format!("<math><munderover>{base}{scripts}</munderover></math>"), &font);
        assert!(top(mark(&d, 2)) > 0.0 && bottom(mark(&d, 3)) < -0.7, "{base}");
    }
    // the integral's italic correction (0.3 em) moves its limits apart: the upper by half of it right, the lower left
    let d = laid(
        &format!(r#"<math display="block"><munderover><mo>∫</mo>{scripts}</munderover></math>"#),
        &font,
    );
    let centre = |r: Rule| (left(r) + right(r)) / 2.0;
    close(centre(mark(&d, 3)) - centre(mark(&d, 2)), 0.3, "the limits' offset");
}

#[test]
fn an_accent_keeps_its_size_and_sits_on_the_base() {
    use Constant as C;
    let font = under_over_font()
        .with(C::AccentBaseHeight, 600.0)
        .with(C::OverbarVerticalGap, 150.0);
    // over x (0.7 em high, above AccentBaseHeight): the accent's ink bottom (0.6 em over its baseline) on the base's top, its
    // baseline 0.7 + max(0, 0.6 - 0.7) - 0.6 = 0.1 up; at the base's size
    let d = laid(
        r#"<math><mover accent="true"><mi>x</mi><mo>^</mo></mover></math>"#,
        &font,
    );
    let hat = glyph_of(&d, &font, '^');
    close(hat.y, -0.1, "the accent's baseline");
    close(hat.scale, 1.0, "the accent's size");
    // not an accent: a script (0.71), its ink OverbarVerticalGap (0.15) over the base: 0.7 + 0.15 - 0.6 x 0.71 up
    let d = laid(
        r#"<math><mover accent="false"><mi>x</mi><mo>^</mo></mover></math>"#,
        &font,
    );
    let hat = glyph_of(&d, &font, '^');
    close(hat.y, -(0.85 - 0.6 * 0.71), "a script's baseline");
    close(hat.scale, 0.71, "a script's size");
    // over a base lower than AccentBaseHeight (0.3 em): its ink bottom at AccentBaseHeight, its baseline at 0
    let d = laid(
        r#"<math><mover accent="true"><mspace width="1em" height="3px"/><mo>^</mo></mover></math>"#,
        &font,
    );
    close(glyph_of(&d, &font, '^').y, 0.0, "over a short base");
    // MathML 3's default: ^ is an accent of its dictionary
    let d = laid("<math><mover><mi>x</mi><mo>^</mo></mover></math>", &font);
    close(glyph_of(&d, &font, '^').scale, 1.0, "an accent by default");
}

#[test]
fn an_accent_is_centred_on_the_base_attachment() {
    let font = under_over_font();
    // the italic x's attachment is at 0.7 em, the hat's at 0.25: the hat starts at 0.45
    let d = laid(
        r#"<math><mover accent="true"><mi>x</mi><mo>^</mo></mover></math>"#,
        &font,
    );
    close(glyph_of(&d, &font, '^').x, 0.45, "on the base's attachment");
    close(d.width, 1.0, "within the base");
    // in an mrow of its own, the same
    let d = laid(
        r#"<math><mover accent="true"><mrow><mi>x</mi></mrow><mo>^</mo></mover></math>"#,
        &font,
    );
    close(glyph_of(&d, &font, '^').x, 0.45, "in an mrow");
    // a script that is not an accent: centred on the base's middle by its own attachment (0.25 x 0.71), as Core says
    let d = laid(
        r#"<math><mover accent="false"><mi>x</mi><mo>^</mo></mover></math>"#,
        &font,
    );
    close(glyph_of(&d, &font, '^').x, 0.5 - 0.25 * 0.71, "on the middle");
    // two letters have no attachment: the middle
    let d = laid(
        r#"<math><mover accent="true"><mi>xy</mi><mo>^</mo></mover></math>"#,
        &font,
    );
    close(glyph_of(&d, &font, '^').x, 1.0 - 0.25, "over two letters");
}

#[test]
fn an_operator_over_a_wide_base_stretches_to_it() {
    let font = under_over_font();
    let brace = |width: &str| {
        laid(
            &format!(
                r##"<math><mover><mspace width="{width}" height="5px"/><mo mathbackground="#000001">⏞</mo></mover></math>"##
            ),
            &font,
        )
    };
    // 1.5 em: the variant of 2 em, centred over the base
    let d = brace("15px");
    close(mark(&d, 1).width, 2.0, "the variant");
    close(left(mark(&d, 1)), 0.0, "the widest child at the left");
    close(d.width, 2.0, "the element's width");
    assert_eq!(d.stretches.variants, 1);
    // 0.4 em: its own glyph
    let d = brace("4px");
    close(mark(&d, 1).width, 0.5, "its own glyph");
    // 5 em: the assembly, r = ceil((5000 - 1200 + 100) / (400 - 100)) = 13 extenders, overlap 100: exactly 5 em
    let d = brace("50px");
    close(mark(&d, 1).width, 5.0, "the assembly");
    // its ink box is its parts', 0.6 to 0.9 em over its baseline (not down to the baseline)
    close(bottom(mark(&d, 1)) - top(mark(&d, 1)), 0.3, "the assembly's height");
    assert_eq!((d.stretches.assemblies, d.stretches.assembly_glyphs), (1, 15));
    // the stretched operator is the base: it covers its scripts (the widest of them, 3 em)
    let d = laid(
        r##"<math><munderover><mo mathbackground="#000001">⏞</mo><mspace width="30px"/><mspace width="10px"/></munderover></math>"##,
        &font,
    );
    close(mark(&d, 1).width, 3.0, "as wide as the widest script");
    // stretchy="false": its own glyph
    let d = laid(
        r##"<math><mover><mspace width="50px"/><mo mathbackground="#000001" stretchy="false">⏞</mo></mover></math>"##,
        &font,
    );
    close(mark(&d, 1).width, 0.5, "not stretchy");
    // only operators to stretch: the widest of their own sizes
    let d = laid(
        r##"<math><mover><mo mathbackground="#000001">⏞</mo><mo mathbackground="#000002">⏞</mo></mover></math>"##,
        &font,
    );
    close(mark(&d, 1).width, 0.5, "their own size");
    assert_eq!(d.glyphs(), 2);
}

#[test]
fn hostile_scripts_degrade_and_never_hang() {
    let font = under_over_font();
    let start = std::time::Instant::now();
    // a brace over 1 000 em: the assembly is cut at MAX_ASSEMBLY_GLYPHS, drawn shorter, counted
    let d = laid(
        r#"<math><mover><mspace width="1000em"/><mo>⏞</mo></mover></math>"#,
        &font,
    );
    assert_eq!(d.stretches.cut, 1);
    assert!(d.glyphs() <= crate::limits::MAX_ASSEMBLY_GLYPHS + 1, "{}", d.glyphs());
    // a hundred of them pass MAX_GLYPHS (or MAX_EXTENT_EM): refused, the linear text is shown
    let many = r#"<mover><mspace width="1000em"/><mo>⏞</mo></mover>"#.repeat(100);
    let math = read(&format!("<math>{many}</math>")).unwrap();
    assert!(layout(&math, &font, SIZE).is_err());
    // accents nested 60 deep (the reader's depth limit is 64), each over the last; and limits 60 deep
    let nested = format!(
        "<math>{}<mi>x</mi>{}</math>",
        r#"<mover accent="true">"#.repeat(60),
        "<mo>^</mo></mover>".repeat(60)
    );
    let d = laid(&nested, &font);
    assert_eq!(d.glyphs(), 61);
    assert!(d.ascent.is_finite() && d.ascent > 0.0);
    let nested = format!(
        r#"<math display="block">{}<mi>x</mi>{}</math>"#,
        "<munderover><mo>∑</mo>".repeat(30),
        "<mi>i</mi><mi>n</mi></munderover>".repeat(30)
    );
    let d = laid(&nested, &font);
    assert!(d.width.is_finite() && d.descent.is_finite());
    // a wrong number of children: laid out as mrow (the style sheet still makes all but the first a script: 0.71)
    let d = laid(
        "<math><mover><mi>x</mi></mover><munder><mi>a</mi><mi>b</mi><mi>c</mi></munder></math>",
        &font,
    );
    close(d.width, 1.0 + 1.0 + 2.0 * 0.71, "four letters in a row");
    assert!(start.elapsed() < std::time::Duration::from_secs(2));
}
