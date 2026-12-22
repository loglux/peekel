use super::*;
use crate::test_markup::read;

/// The linear text with raised pieces in `^{}`, lowered ones in `_{}` and breaks as ` | `.
fn line(markup: &str) -> String {
    let math = read(markup).unwrap();
    let mut out = String::new();
    for run in runs(linear(&math)) {
        match run {
            None => out.push_str(" | "),
            Some((text, Position::Line)) => out.push_str(&text),
            Some((text, Position::Raised)) => out.push_str(&format!("^{{{text}}}")),
            Some((text, Position::Lowered)) => out.push_str(&format!("_{{{text}}}")),
        }
    }
    out
}

#[test]
fn scripts() {
    assert_eq!(line("<math><msup><mi>x</mi><mn>2</mn></msup></math>"), "x^{2}");
    assert_eq!(
        line("<math><msub><mi>a</mi><mrow><mi>i</mi><mi>j</mi></mrow></msub></math>"),
        "a_{ij}"
    );
    assert_eq!(
        line("<math><msubsup><mi>x</mi><mi>i</mi><mn>2</mn></msubsup></math>"),
        "x_{i}^{2}"
    );
    // a script in a script: marked, one level of raising only
    assert_eq!(
        line("<math><msup><mi>e</mi><mrow><msub><mi>x</mi><mi>i</mi></msub><mo>+</mo><mn>1</mn></mrow></msup></math>"),
        "e^{x_i + 1}"
    );
    assert_eq!(
        line("<math><msup><mi>e</mi><msup><mi>x</mi><mrow><mi>a</mi><mo>+</mo><mi>b</mi></mrow></msup></msup></math>"),
        "e^{x^(a + b)}"
    );
    // a base of more than one item in parentheses
    assert_eq!(
        line("<math><msup><mrow><mi>a</mi><mo>+</mo><mi>b</mi></mrow><mn>2</mn></msup></math>"),
        "(a + b)^{2}"
    );
}

#[test]
fn fractions_and_roots() {
    assert_eq!(line("<math><mfrac><mi>a</mi><mi>b</mi></mfrac></math>"), "a/b");
    assert_eq!(
        line(
            "<math><mfrac><mrow><mi>a</mi><mo>+</mo><mn>1</mn></mrow><mrow><mn>2</mn><mi>c</mi></mrow></mfrac></math>"
        ),
        "(a + 1)/(2c)"
    );
    assert_eq!(line("<math><msqrt><mn>2</mn></msqrt></math>"), "√2");
    assert_eq!(
        line("<math><msqrt><mi>x</mi><mo>+</mo><mn>1</mn></msqrt></math>"),
        "√(x + 1)"
    );
    assert_eq!(line("<math><mroot><mi>x</mi><mn>3</mn></mroot></math>"), "∛x");
    assert_eq!(line("<math><mroot><mi>x</mi><mi>n</mi></mroot></math>"), "^{n}√x");
    // a binomial coefficient: no bar
    assert_eq!(
        line(r#"<math><mfenced><mfrac linethickness="0"><mi>n</mi><mi>k</mi></mfrac></mfenced></math>"#),
        "(n k)"
    );
}

#[test]
fn fences_and_operators() {
    assert_eq!(
        line(r#"<math><mi>t</mi><mfenced separators="" open="(" close=")"><mrow><mi>A</mi></mrow></mfenced></math>"#),
        "t(A)"
    );
    assert_eq!(line("<math><mfenced><mi>a</mi><mi>b</mi></mfenced></math>"), "(a, b)");
    assert_eq!(line("<math><mo>-</mo><mi>x</mi><mo>=</mo><mi>y</mi></math>"), "-x = y");
    assert_eq!(line("<math><mo>det</mo><mi>A</mi></math>"), "det A");
    assert_eq!(line("<math><mn>2</mn><mo>det</mo><mi>A</mi></math>"), "2 det A");
    assert_eq!(line("<math><mi>sin</mi><mo>\u{2061}</mo><mi>x</mi></math>"), "sin x");
    assert_eq!(line("<math><mn>2</mn><mo>\u{2062}</mo><mi>x</mi></math>"), "2x");
    assert_eq!(
        line(r#"<math><ms lquote="«" rquote="»">a b</ms><ms>c</ms></math>"#),
        "«a b»\"c\""
    );
}

#[test]
fn accents() {
    assert_eq!(
        line(r#"<math><mover accent="true"><mi>x</mi><mo>¯</mo></mover></math>"#),
        "x\u{304}"
    );
    assert_eq!(line(r#"<math><mover><mi>v</mi><mo>→</mo></mover></math>"#), "v\u{20D7}");
    assert_eq!(
        line(r#"<math><mover><mi>AB</mi><mo>‾</mo></mover></math>"#),
        "A\u{305}B\u{305}"
    );
    assert_eq!(
        line(r#"<math><munder><mi>x</mi><mo>_</mo></munder></math>"#),
        "x\u{332}"
    );
    // not an accent: the over part raised
    assert_eq!(line(r#"<math><mover><mi>x</mi><mi>n</mi></mover></math>"#), "x^{n}");
}

#[test]
fn limits() {
    // linear-algebra.epub's sum
    let sum = r#"<math><munderover accentunder="false" accent="false"><mrow><mo mathsize="big"> ∑</mo></mrow><mrow><mi>i</mi><mo>=</mo><mn>1</mn></mrow><mrow><mi>n</mi></mrow></munderover><msub><mrow><mfenced separators="" open="[" close="]"><mrow><mi>A</mi></mrow></mfenced></mrow><mrow><mi>i</mi><mi>i</mi></mrow></msub></math>"#;
    assert_eq!(line(sum), "∑_{i = 1}^{n}[A]_{ii}");
    assert_eq!(
        line(
            "<math><mmultiscripts><mi>F</mi><mi>a</mi><none/><mprescripts/><mn>1</mn><mn>2</mn></mmultiscripts></math>"
        ),
        "_{1}^{2}F_{a}"
    );
}

#[test]
fn tables() {
    // a table that is the whole formula: its rows are lines (linear-algebra's align*), a relation spaced at a cell's start
    let align = r#"<math><mtable columnalign="left"><mtr><mtd columnalign="right"><mi>x</mi></mtd><mtd><mo>=</mo><mn>1</mn><mspace width="2em"/></mtd><mtd/></mtr><mtr><mtd><mi>y</mi></mtd><mtd><mo>=</mo><mn>2</mn></mtd></mtr></mtable></math>"#;
    assert_eq!(line(align), "x = 1 | y = 2");
    // a matrix inside a formula: rows separated by `;`
    let matrix = r#"<math><mi>A</mi><mo>=</mo><mfenced open="[" close="]"><mtable><mtr><mtd><mn>1</mn></mtd><mtd><mn>2</mn></mtd></mtr><mtr><mtd><mn>3</mn></mtd><mtd><mn>4</mn></mtd></mtr></mtable></mfenced></math>"#;
    assert_eq!(line(matrix), "A = [1 2; 3 4]");
    // a label after its row
    let labelled =
        r#"<math><mtable><mlabeledtr><mtd><mtext>(1)</mtext></mtd><mtd><mi>x</mi></mtd></mlabeledtr></mtable></math>"#;
    assert_eq!(line(labelled), "x (1)");
}

#[test]
fn hidden_and_chosen() {
    assert_eq!(
        line("<math><mi>a</mi><mphantom><mi>b</mi></mphantom><mi>c</mi></math>"),
        "ac"
    );
    assert_eq!(
        line(r#"<math><maction actiontype="toggle" selection="2"><mi>a</mi><mi>b</mi></maction></math>"#),
        "b"
    );
    assert_eq!(
        line(r#"<math><maction selection="9"><mi>a</mi><mi>b</mi></maction></math>"#),
        "a"
    );
    assert_eq!(
        line(r#"<math><mi>a</mi><mspace width="0.1em"/><mi>b</mi><mspace width="thickmathspace"/><mi>c</mi></math>"#),
        "ab c"
    );
}

#[test]
fn empty_and_spaces() {
    assert_eq!(linear(&read("<math/>").unwrap()), Vec::new());
    assert_eq!(
        linear(&read("<math><mspace width=\"1em\"/></math>").unwrap()),
        Vec::new()
    );
    assert_eq!(
        line("<math><mtext>  a  </mtext><mspace width=\"1em\"/><mspace width=\"1em\"/><mtext>b</mtext></math>"),
        "a b"
    );
}

#[test]
fn plain_text() {
    let math = read("<math><msubsup><mi>x</mi><mi>i</mi><mrow><mn>2</mn><mi>k</mi></mrow></msubsup></math>").unwrap();
    assert_eq!(plain(&math), "x_i^(2k)");
}

#[test]
fn deepest_tree_is_written() {
    // a formula at the limit of depth of scripts in scripts: written without trouble, every level marked
    let levels = crate::limits::MAX_DEPTH / 2 - 1;
    let markup = format!(
        "<math>{}<mi>x</mi>{}</math>",
        "<msup><mi>e</mi>".repeat(levels),
        "</msup>".repeat(levels)
    );
    let text = line(&markup);
    assert_eq!(text.matches('^').count(), levels);
}

#[test]
fn looks() {
    let math = read(r#"<math><mi>x</mi><mi>sin</mi><mi mathvariant="bold-script">C</mi><mn>2</mn></math>"#).unwrap();
    let looks: Vec<(String, bool, bool)> = linear(&math)
        .into_iter()
        .filter_map(|p| match p {
            Piece::Text { text, look, .. } => Some((text, look.bold, look.italic)),
            Piece::Break => None,
        })
        .collect();
    let expected = [
        ("x", false, true),
        ("sin", false, false),
        ("C", true, false),
        ("2", false, false),
    ];
    assert_eq!(looks, expected.map(|(t, b, i)| (t.to_owned(), b, i)));
}
