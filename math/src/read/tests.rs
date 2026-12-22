use std::time::{Duration, Instant};

use super::*;
use crate::limits::{MAX_ATTRIBUTE_CHARS, MAX_SPAN};
use crate::test_markup::{read, send};

/// The tree as text: `element(children)`, a token's text in quotes, attributes left out.
fn shape(math: &Math) -> String {
    fn walk(math: &Math, id: NodeId, out: &mut String) {
        let Some(node) = math.node(id) else { return };
        out.push_str(&format!("{:?}", node.element).to_lowercase());
        if node.element.is_token() {
            out.push_str(&format!("'{}'", node.text));
        }
        if !node.children.is_empty() {
            out.push('(');
            for (i, &c) in node.children.iter().enumerate() {
                if i > 0 {
                    out.push(' ');
                }
                walk(math, c, out);
            }
            out.push(')');
        }
    }
    let mut out = String::new();
    walk(math, math.root(), &mut out);
    out
}

fn tree(markup: &str) -> String {
    shape(&read(markup).unwrap())
}

#[test]
fn a_formula() {
    let math = read(r#"<math display="block" alttext="x squared"><msup><mi> x </mi><mn>2</mn></msup></math>"#).unwrap();
    assert_eq!(shape(&math), "math(msup(mi'x' mn'2'))");
    assert_eq!(math.display(), Display::Block);
    assert_eq!(math.alttext(), Some("x squared"));
    assert_eq!(math.depth(), 3);
}

#[test]
fn placeholder_alttext_is_none() {
    let math = read(r#"<math alttext="Alternative text not available"><mi>A</mi></math>"#).unwrap();
    assert_eq!(math.alttext(), None);
    assert_eq!(math.display(), Display::Inline);
}

#[test]
fn token_white_space_collapsed() {
    let math = read("<math><mtext>\n   for \t all\n x  </mtext><mi>a<h:b> b </h:b>c</mi></math>").unwrap();
    assert_eq!(shape(&math), "math(mtext'for all x' mi'a b c')");
    // MathML 2.1.7: only space, tab, line feed and carriage return are white space; a no-break space (and the other spaces of
    // Unicode) is kept, at the edges too, and not collapsed
    let math = read("<math><mn>1</mn><mtext> times\u{A0}\u{A0}two </mtext><mtext>\u{A0}</mtext><mtext>\u{2003}x\u{A0}</mtext></math>").unwrap();
    assert_eq!(
        shape(&math),
        "math(mn'1' mtext'times\u{A0}\u{A0}two' mtext'\u{A0}' mtext'\u{2003}x\u{A0}')"
    );
    // a no-break space alone outside a token is text, not white space
    assert_eq!(tree("<math><mrow>\u{A0}</mrow></math>"), "math(mrow(mtext'\u{A0}'))");
}

#[test]
fn text_outside_tokens() {
    assert_eq!(
        tree("<math>\n  <mrow> x + <mi>y</mi> </mrow>\n</math>"),
        "math(mrow(mtext'x +' mi'y'))"
    );
}

#[test]
fn mglyph_alt_in_a_token() {
    assert_eq!(
        tree(r#"<math><mi>a<mglyph alt="star" src="s.png"/></mi></math>"#),
        "math(mi'astar')"
    );
}

#[test]
fn foreign_elements() {
    // outside a token: an unknown element, laid out as a row
    assert_eq!(tree("<math><h:span><mi>x</mi></h:span></math>"), "math(unknown(mi'x'))");
    // a Content MathML element outside an annotation
    assert_eq!(
        tree("<math><apply><ci>x</ci></apply></math>"),
        "math(unknown(unknown(mtext'x')))"
    );
}

#[test]
fn annotations_are_read_past() {
    let markup = r#"<math><semantics><mrow><mi>x</mi></mrow><annotation-xml encoding="MathML-Content"><apply><plus/><ci>x</ci></apply></annotation-xml><annotation encoding="TeX">x</annotation></semantics></math>"#;
    assert_eq!(tree(markup), "math(semantics(mrow(mi'x')))");
}

#[test]
fn mfenced_defaults() {
    assert_eq!(
        tree("<math><mfenced><mi>a</mi><mi>b</mi><mi>c</mi></mfenced></math>"),
        "math(mrow(mo'(' mrow(mi'a' mo',' mi'b' mo',' mi'c') mo')'))"
    );
}

#[test]
fn mfenced_given() {
    // the book's form: separators="" open="(" close=")" round one row
    assert_eq!(
        tree(r#"<math><mfenced separators="" open="[" close="]"><mrow><mi>A</mi></mrow></mfenced></math>"#),
        "math(mrow(mo'[' mrow(mi'A') mo']'))"
    );
    // separators with spaces, the last one repeated; no closing fence
    assert_eq!(
        tree(
            r#"<math><mfenced open="{" close="" separators=" ; , "><mi>a</mi><mi>b</mi><mi>c</mi><mi>d</mi></mfenced></math>"#
        ),
        "math(mrow(mo'{' mrow(mi'a' mo';' mi'b' mo',' mi'c' mo',' mi'd')))"
    );
    // empty
    assert_eq!(tree("<math><mfenced/></math>"), "math(mrow(mo'(' mo')'))");
    // two children, no separators
    assert_eq!(
        tree(r#"<math><mfenced separators=""><mi>a</mi><mi>b</mi></mfenced></math>"#),
        "math(mrow(mo'(' mrow(mi'a' mi'b') mo')'))"
    );
}

#[test]
fn mfenced_marks_its_fences() {
    let math = read(r#"<math><mfenced mathcolor="red"><mi>a</mi></mfenced></math>"#).unwrap();
    let row = math.node(math.children(math.root())[0]).unwrap();
    assert_eq!(row.attrs.text(Attr::MathColor), Some("red"));
    assert_eq!(row.attrs.text(Attr::Open), None);
    let open = math.node(row.children[0]).unwrap();
    assert_eq!(open.attrs.bool(Attr::Fence), Some(true));
    assert_eq!(open.attrs.get(Attr::Form), Some(&Value::Form(Form::Prefix)));
}

#[test]
fn mstyle_passes_mathvariant_down() {
    let math = read(
        r#"<math><mstyle mathvariant="bold-script"><mi>A</mi><mrow><mi mathvariant="normal">B</mi><mn>1</mn></mrow></mstyle><mi>C</mi></math>"#,
    )
    .unwrap();
    let variant = |text: &str| {
        math.nodes
            .iter()
            .find(|n| n.text == text)
            .and_then(|n| match n.attrs.get(Attr::MathVariant) {
                Some(Value::Variant(v)) => Some(*v),
                _ => None,
            })
    };
    assert_eq!(variant("A"), Some(MathVariant::BoldScript));
    assert_eq!(variant("B"), Some(MathVariant::Normal));
    assert_eq!(variant("1"), Some(MathVariant::BoldScript));
    assert_eq!(variant("C"), None);
}

#[test]
fn legacy_sizes() {
    let math = read(r#"<math mode="display"><mo mathsize="big">∑</mo><mfrac linethickness="thick"><mi>a</mi><mi>b</mi></mfrac></math>"#)
        .unwrap();
    assert_eq!(math.display(), Display::Block);
    let sum = math.node(math.children(math.root())[0]).unwrap();
    assert_eq!(
        sum.attrs.length(Attr::MathSize).map(|l| (l.value, l.unit)),
        Some((120.0, Unit::Percent))
    );
    let frac = math.node(math.children(math.root())[1]).unwrap();
    assert_eq!(
        frac.attrs.length(Attr::LineThickness).map(|l| (l.value, l.unit)),
        Some((200.0, Unit::Percent))
    );
}

#[test]
fn table_rows_and_cells_inferred() {
    assert_eq!(
        tree("<math><mtable><mtr><mi>a</mi><mtd><mi>b</mi></mtd></mtr><mtd><mi>c</mi></mtd><mi>d</mi></mtable></math>"),
        "math(mtable(mtr(mtd(mi'a') mtd(mi'b')) mtr(mtd(mi'c')) mtr(mtd(mi'd'))))"
    );
}

#[test]
fn bad_attributes_are_dropped() {
    let math = read(
        r#"<math><mspace width="1e999em" height="infpx" depth="-5pt"/><mstyle scriptlevel="+99999999999" displaystyle="maybe"><mi>x</mi></mstyle></math>"#,
    )
    .unwrap();
    let space = math.node(math.children(math.root())[0]).unwrap();
    assert_eq!(space.attrs.length(Attr::Width), None);
    assert_eq!(space.attrs.length(Attr::Height), None);
    assert_eq!(space.attrs.length(Attr::Depth).map(|l| l.value), Some(-5.0));
    let style = math.node(math.children(math.root())[1]).unwrap();
    assert_eq!(
        style.attrs.get(Attr::ScriptLevel),
        Some(&Value::ScriptLevel(ScriptLevel::Add(24)))
    );
    assert_eq!(style.attrs.get(Attr::DisplayStyle), None);
}

// --- what is refused

/// `f` returns within a second (in a debug build), with `expected`.
fn refused_quickly(expected: ReadError, f: impl FnOnce() -> Result<Math, ReadError>) {
    let start = Instant::now();
    assert_eq!(f().map(|m| m.len()), Err(expected));
    assert!(start.elapsed() < Duration::from_secs(1), "took {:?}", start.elapsed());
}

#[test]
fn not_math() {
    assert_eq!(
        read("<mrow><mi>x</mi></mrow>").map(|m| m.len()),
        Err(ReadError::NotMath)
    );
    assert_eq!(Reader::new().finish().map(|m| m.len()), Err(ReadError::NotMath));
}

#[test]
fn unbalanced() {
    let mut reader = Reader::new();
    send(&mut reader, "<math><mi>x</mi>").unwrap();
    assert_eq!(reader.finish().map(|m| m.len()), Err(ReadError::Unbalanced));
    let mut reader = Reader::new();
    send(&mut reader, "<math/>").unwrap();
    assert_eq!(reader.start("mi", true, [("", "")]), Err(ReadError::Unbalanced));
    assert_eq!(reader.end(), Err(ReadError::Unbalanced));
}

#[test]
fn ten_thousand_levels() {
    refused_quickly(ReadError::TooDeep, || {
        let mut reader = Reader::new();
        reader.start("math", true, [("", "")])?;
        for _ in 0..10_000 {
            reader.start("mrow", true, [("", "")])?;
        }
        reader.finish()
    });
}

#[test]
fn depth_at_the_limit() {
    let markup = |levels: usize| {
        format!(
            "<math>{}<mi>x</mi>{}</math>",
            "<mrow>".repeat(levels),
            "</mrow>".repeat(levels)
        )
    };
    // math + rows + mi
    let math = read(&markup(MAX_DEPTH - 2)).unwrap();
    assert_eq!(math.depth(), MAX_DEPTH);
    assert_eq!(read(&markup(MAX_DEPTH - 1)).map(|m| m.len()), Err(ReadError::TooDeep));
}

#[test]
fn mfenced_counts_two_levels() {
    let markup = |levels: usize| {
        format!(
            "<math>{}<mi>x</mi><mi>y</mi>{}</math>",
            "<mfenced>".repeat(levels),
            "</mfenced>".repeat(levels)
        )
    };
    // math, two levels per mfenced, the tokens: the tree's depth is within the limit whatever it nests
    let deepest = (MAX_DEPTH - 2) / 2;
    let math = read(&markup(deepest)).unwrap();
    assert!(math.depth() <= MAX_DEPTH);
    assert_eq!(read(&markup(deepest + 1)).map(|m| m.len()), Err(ReadError::TooDeep));
}

#[test]
fn deep_annotations_count_too() {
    let markup = format!(
        "<math><semantics><mi>x</mi><annotation-xml>{}{}</annotation-xml></semantics></math>",
        "<apply>".repeat(100),
        "</apply>".repeat(100)
    );
    assert_eq!(read(&markup).map(|m| m.len()), Err(ReadError::TooDeep));
}

#[test]
fn a_million_nodes() {
    refused_quickly(ReadError::TooManyNodes, || {
        let mut reader = Reader::new();
        reader.start("math", true, [("", "")])?;
        for _ in 0..1_000_000 {
            reader.start("mi", true, [("", "")])?;
            reader.text("x")?;
            reader.end()?;
        }
        reader.end()?;
        reader.finish()
    });
}

#[test]
fn nodes_at_the_limit() {
    // math + mi elements: exactly the limit is read; the rewriting's nodes count too
    let markup = |n: usize| format!("<math>{}</math>", "<mi>x</mi>".repeat(n));
    assert_eq!(read(&markup(MAX_NODES - 1)).map(|m| m.len()), Ok(MAX_NODES));
    assert_eq!(read(&markup(MAX_NODES)).map(|m| m.len()), Err(ReadError::TooManyNodes));
    // one mfenced of n children makes n + 1 separators, fences and rows more
    let fenced = |n: usize| format!("<math><mfenced>{}</mfenced></math>", "<mi>x</mi>".repeat(n));
    assert_eq!(
        read(&fenced(MAX_NODES / 2)).map(|m| m.len()),
        Err(ReadError::TooManyNodes)
    );
}

#[test]
fn long_tokens_and_text() {
    let token = format!("<math><mtext>{}</mtext></math>", "a".repeat(MAX_TOKEN_CHARS + 1));
    assert_eq!(read(&token).map(|m| m.len()), Err(ReadError::TokenTooLong));
    let token = format!("<math><mtext>{}</mtext></math>", "a ".repeat(MAX_TOKEN_CHARS / 2));
    assert!(read(&token).is_ok());
    // a million spaces collapse to nothing
    let spaces = format!("<math><mtext>{}x</mtext></math>", " ".repeat(1_000_000));
    assert_eq!(read(&spaces).map(|m| m.len()), Ok(2));
    let many = format!(
        "<math>{}</math>",
        format!("<mtext>{}</mtext>", "a".repeat(MAX_TOKEN_CHARS)).repeat(70)
    );
    assert_eq!(read(&many).map(|m| m.len()), Err(ReadError::TooMuchText));
    // a fence of the longest attribute is a token too long
    let fence = format!(
        r#"<math><mfenced open="{}"><mi>x</mi></mfenced></math>"#,
        "(".repeat(MAX_ATTRIBUTE_CHARS)
    );
    assert_eq!(read(&fence).map(|m| m.len()), Err(ReadError::TokenTooLong));
}

#[test]
fn spans_and_cells() {
    // a span of four billion is cut to the limit: one cell of 1 000 columns is within it
    let one = r#"<math><mtable><mtr><mtd columnspan="4000000000"><mi>x</mi></mtd></mtr></mtable></math>"#;
    let math = read(one).unwrap();
    let cell = math.nodes.iter().find(|n| n.element == Element::Mtd).unwrap();
    assert_eq!(cell.attrs.get(Attr::ColumnSpan), Some(&Value::Span(MAX_SPAN)));
    // eleven such cells in a row, or ten rows of one such cell below a cell of rowspan 1 000: too many
    let wide = format!(
        "<math><mtable><mtr>{}</mtr></mtable></math>",
        r#"<mtd columnspan="1000"/>"#.repeat(11)
    );
    assert_eq!(read(&wide).map(|m| m.len()), Err(ReadError::TooManyCells));
    let tall =
        r#"<math><mtable><mtr><mtd rowspan="99999" columnspan="999"/><mtd columnspan="99"/></mtr></mtable></math>"#;
    assert_eq!(read(tall).map(|m| m.len()), Err(ReadError::TooManyCells));
    // the test books' widest: 16 columns
    let normal = format!(
        "<math><mtable>{}</mtable></math>",
        format!("<mtr>{}</mtr>", "<mtd><mn>1</mn></mtd>".repeat(16)).repeat(16)
    );
    assert!(read(&normal).is_ok());
}

#[test]
fn hostile_attributes_everywhere() {
    // every attribute of the crate with rubbish and with huge values: read, nothing refused, nothing kept that is not bounded
    let names = [
        "width",
        "height",
        "depth",
        "lspace",
        "rspace",
        "voffset",
        "minsize",
        "maxsize",
        "linethickness",
        "mathsize",
        "scriptlevel",
        "columnspan",
        "rowspan",
        "selection",
        "mathvariant",
        "form",
        "display",
        "accent",
        "stretchy",
    ];
    for value in [
        "",
        "-",
        "1e38",
        "1e400em",
        "nan",
        "-inf",
        "999999999999999999999999999999em",
        "+-1",
        "\u{0}",
        "∞",
    ] {
        let attrs: String = names.iter().map(|n| format!(r#" {n}="{value}""#)).collect();
        let math = read(&format!("<math><mo{attrs}>x</mo></math>")).unwrap();
        for node in &math.nodes {
            for (_, v) in node.attrs.iter() {
                if let Value::Length(l) = v {
                    assert!(
                        l.value.is_finite() && l.value.abs() <= attr::MAX_RELATIVE,
                        "{value:?}: {l:?}"
                    );
                }
            }
        }
    }
}

#[test]
fn accents_default_as_mathml_3_says() {
    // (markup, the accent of the element written in the tree, its accentunder)
    let accents = |markup: &str| {
        let math = read(markup).unwrap();
        let node = math
            .nodes
            .iter()
            .find(|n| matches!(n.element, Element::Munder | Element::Mover | Element::Munderover))
            .unwrap();
        (node.attrs.bool(Attr::Accent), node.attrs.bool(Attr::AccentUnder))
    };
    // the dictionary's accents: a spacing circumflex, a macron, an arrow, a brace under
    assert_eq!(
        accents("<math><mover><mi>x</mi><mo>^</mo></mover></math>"),
        (Some(true), None)
    );
    assert_eq!(
        accents("<math><mover><mi>x</mi><mo>\u{AF}</mo></mover></math>"),
        (Some(true), None)
    );
    assert_eq!(
        accents("<math><mover><mi>x</mi><mo>\u{2192}</mo></mover></math>"),
        (Some(true), None)
    );
    assert_eq!(
        accents("<math><munder><mi>x</mi><mo>\u{23DF}</mo></munder></math>"),
        (None, Some(true))
    );
    // a combining mark (our choice), inside an mrow with a space-like mtext beside it
    assert_eq!(
        accents("<math><mover><mi>x</mi><mrow><mtext> </mtext><mo>\u{304}</mo></mrow></mover></math>"),
        (Some(true), None)
    );
    // the mo's own accent attribute: either way
    assert_eq!(
        accents(r#"<math><mover><mi>x</mi><mo accent="true">·</mo></mover></math>"#),
        (Some(true), None)
    );
    assert_eq!(
        accents(r#"<math><mover><mi>x</mi><mo accent="false">^</mo></mover></math>"#),
        (None, None)
    );
    // the element's own attribute wins over its script's
    assert_eq!(
        accents(r#"<math><mover accent="false"><mi>x</mi><mo accent="true">¯</mo></mover></math>"#),
        (Some(false), None)
    );
    // not an operator, not an accent, two operators in a row: nothing
    assert_eq!(
        accents("<math><mover><mi>x</mi><mi>n</mi></mover></math>"),
        (None, None)
    );
    assert_eq!(
        accents("<math><mover><mi>x</mi><mo>+</mo></mover></math>"),
        (None, None)
    );
    assert_eq!(
        accents("<math><mover><mi>x</mi><mrow><mo>^</mo><mo>^</mo></mrow></mover></math>"),
        (None, None)
    );
    // munderover: the overscript is the third child, the underscript the second
    assert_eq!(
        accents("<math><munderover><mo>∑</mo><mo>\u{23DF}</mo><mi>n</mi></munderover></math>"),
        (None, Some(true))
    );
    assert_eq!(
        accents("<math><munderover><mo>∑</mo><mi>i</mi><mo>~</mo></munderover></math>"),
        (Some(true), None)
    );
}
