//! A book's style sheets as a cascade (`docs/internal/css-cascade.md`): the sheets of a part of an EPUB or of a page of HTML parsed
//! (`simplecss`, Apache-2.0 OR MIT), their at-rules dealt with here (`@media` for the screen kept, `@import` gathered, `@font-face`
//! kept for later), and for each element the declarations that match it, in the order of the cascade (our sheet, the book's, the
//! book's `!important`, with the element's own `style` above the book's sheets), made into its computed style: what it inherits from
//! its parent and what is its own, the lengths in points.
//!
//! A file may be made to hurt: the number of rules, the length of a selector and the work of matching are bounded; past the bound an
//! element gets what it inherits, and the book is still read.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};

use roxmltree::Node;
use simplecss::{AttributeOperator, Element, PseudoClass, Selector, SelectorToken, SelectorTokenizer};

use crate::book::{Align, Edge, Fit, Hyphens, SIZE};

/// The most rules of a part taken, all its sheets together.
const MAX_RULES: usize = 20_000;
/// The longest selector taken (as `simplecss` writes it), and the most combinators in one: a longer one is dropped.
const MAX_SELECTOR: usize = 512;
const MAX_COMBINATORS: usize = 8;
/// The steps of matching (a move to a parent or a sibling) one part may take; past them no rule of a book matches any more. Our 9
/// EPUB take at most 23,670 in a part (24 November 2026); 20 million took 15 s in a test on the CI's runner.
const MAX_STEPS: u64 = 1_000_000;
/// The largest share of the containing block's width a margin, a padding or an indent is taken at (`10000%` is 100 %); the layout
/// keeps what the insets of a paragraph take together within a part of the line (`book::MOST_INSET`) and an indent within half of it.
const MOST_SHARE: f32 = 1.0;
/// How deep `@media` and `@supports` blocks are read inside one another.
const MAX_NESTING: usize = 8;

/// Our sheet for a part that brings style sheets of its own: HTML's suggested rendering, as EPUB Reading Systems 3.3 asks, under
/// the book's rules.
pub(crate) const HTML_SHEET: &str = "
html, body { display: block; text-align: start; text-indent: 0 }
p { margin: 1em 0 }
blockquote, figure { margin: 1em 40px }
ul, ol { margin: 1em 0; padding-left: 40px }
ul ul, ul ol, ol ul, ol ol { margin: 0 }
dl { margin: 1em 0 }
dd { margin-left: 40px }
pre { margin: 1em 0; font-family: monospace }
code, kbd, samp, tt { font-family: monospace }
h1 { font-size: 2em; margin: 0.67em 0 }
h2 { font-size: 1.5em; margin: 0.83em 0 }
h3 { font-size: 1.17em; margin: 1em 0 }
h4 { margin: 1.33em 0 }
h5 { font-size: 0.83em; margin: 1.67em 0 }
h6 { font-size: 0.67em; margin: 2.33em 0 }
h1, h2, h3, h4, h5, h6, b, strong, th { font-weight: bold }
i, em, cite, dfn, var, address { font-style: italic }
small { font-size: smaller }
u, ins { text-decoration: underline }
s, strike, del { text-decoration: line-through }
ol { list-style-type: decimal }
ul ul, ol ul { list-style-type: circle }
ul ul ul, ol ul ul, ul ol ul { list-style-type: square }
hr { margin: 0.5em 0 }
big { font-size: larger }
caption, center { text-align: center }
table { border-collapse: separate; border-spacing: 2px }
[hidden] { display: none }
";

/// Our sheet for a part with no style sheet at all: the look such books had before their sheets were read (justified, the first line
/// indented, no space between paragraphs, headings centred), as Readium CSS gives its own look only to a book with no styles.
pub(crate) const PLAIN_SHEET: &str = "
html, body { display: block; text-align: justify; text-indent: 1.6em }
h1, h2, h3, h4, h5, h6 { text-align: center; text-indent: 0; margin: 6.9pt 0; font-weight: bold }
h1 { font-size: 1.35em }
h2 { font-size: 1.18em }
h3, h4, h5, h6 { font-size: 1.05em }
b, strong, th { font-weight: bold }
i, em, cite, dfn, var { font-style: italic }
li, dt, dd, figcaption, caption, pre, td, th, center { text-indent: 0 }
figcaption, caption, center { text-align: center }
figcaption, caption { font-style: italic }
u, ins { text-decoration: underline }
s, strike, del { text-decoration: line-through }
ol { list-style-type: decimal }
ul, ol { margin-left: 1.5em; text-align: start }
blockquote { margin: 0.4em 2em }
pre, code, kbd, samp, tt { font-family: monospace }
[hidden] { display: none }
";

/// A sheet's text with its at-rules dealt with: the rules to parse (those of an `@media` for the screen taken out of it, their
/// selectors with the sheet's namespaces written into them, `qualify`), the sheets it imports (to be read before it), and the bodies
/// of its `@font-face` rules.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Flat {
    pub(crate) text: String,
    pub(crate) imports: Vec<String>,
    pub(crate) fonts: Vec<String>,
    /// The sheet's `@namespace` declarations, and whether a rule has come (an `@namespace` after one is not taken).
    namespaces: Namespaces,
    ruled: bool,
}

/// The namespaces a sheet declares (CSS Namespaces 3): each prefix with its namespace name, and the default one; a name `""` is the
/// null namespace. A prefix is declared only in its own sheet (§3.2), is case-sensitive, and the last declaration of it counts (§3.3).
#[derive(Debug, Clone, Default, PartialEq)]
struct Namespaces {
    prefixes: Vec<(String, String)>,
    default: Option<String>,
}

/// The most `@namespace` prefixes a sheet declares that are taken; a selector with a prefix past them is one undeclared.
const MAX_NAMESPACES: usize = 64;

/// The names a namespace is written into a selector by for `simplecss`, which reads no prefixes (`Visited::attribute_matches` reads
/// them back): an attribute `p|type` is `[__peekelns_at_<hash of p's namespace>_type]` (`any` for `*|type`), and an element in a
/// namespace (`m|math`, or any element under a default namespace) has `[__peekelns_el_<hash>]` added to its compound.
const ATTRIBUTE_MARK: &str = "__peekelns_at_";
const ELEMENT_MARK: &str = "__peekelns_el_";
/// A `:not(X)` written for `simplecss`, which reads no `:not()`: an attribute `[__peekelns_not_<X in hex>]` that an element has when
/// it is not `X` (`negations`, `Visited::attribute_matches`).
const NOT_MARK: &str = "__peekelns_not_";

/// A structural pseudo-class `simplecss` does not read (`:last-child`, `:first-of-type`, `:nth-child(2n+1)`, `:root`) written for it
/// as an attribute `[__peekelns_pc_<the pseudo-class in hex>]` that an element has when it is so (`structural`,
/// `Visited::structural_matches`). An attribute counts as a pseudo-class does in specificity, so none is taken off.
const PC_MARK: &str = "__peekelns_pc_";

/// The structural pseudo-classes written as `PC_MARK` attributes: those without an argument, and those with an `an+b`.
const STRUCTURAL: [&str; 7] = [
    "last-child",
    "only-child",
    "first-of-type",
    "last-of-type",
    "only-of-type",
    "root",
    "empty",
];
const STRUCTURAL_NTH: [&str; 4] = ["nth-child", "nth-last-child", "nth-of-type", "nth-last-of-type"];

/// What is read of a rule of `::before` or `::after`: its text, its bold and its italic, and whether it is out of the flow (`Generated`).
const GENERATED: [&str; 5] = ["content", "font-weight", "font-style", "float", "position"];
/// The namespace of the elements of a part, for an element that has none (a page of HTML, written out as XML without one): HTML's.
const XHTML: &str = "http://www.w3.org/1999/xhtml";

mod cascade;
mod computed;
mod selectors;
mod sheet;
#[allow(unused_imports)]
pub(crate) use cascade::*;
#[allow(unused_imports)]
pub(crate) use computed::*;
#[allow(unused_imports)]
pub(crate) use selectors::*;
#[allow(unused_imports)]
pub(crate) use sheet::*;

#[cfg(test)]
#[allow(clippy::expect_used)] // a test that cannot make its fixture should stop at once
mod tests {
    use super::*;

    fn walk(cascade: &Cascade<'_>, node: Node<'_, '_>, parent: &Computed, out: &mut HashMap<String, Computed>) {
        let computed = cascade.compute(node, parent);
        if let Some(id) = node.attribute("id") {
            out.insert(id.to_string(), computed.clone());
        }
        for child in node.children().filter(Node::is_element) {
            walk(cascade, child, &computed, out);
        }
    }

    /// The computed style of each element of `xml` that has an id, under our sheet for a styled book and `css` (the book's).
    fn styles(css: &str, xml: &str) -> HashMap<String, Computed> {
        let flat = flatten(css);
        let sources = [(Origin::Ours, HTML_SHEET), (Origin::Book, flat.text.as_str())];
        let cascade = Cascade::new(&sources);
        let document = roxmltree::Document::parse(xml).expect("XML");
        let mut out = HashMap::new();
        walk(&cascade, document.root_element(), &Computed::root(), &mut out);
        out
    }

    fn get<'m>(styles: &'m HashMap<String, Computed>, id: &str) -> &'m Computed {
        styles.get(id).expect("an element of that id")
    }

    #[test]
    fn at_rules_are_dealt_with_and_comments_are_left_out() {
        let flat = flatten(
            r#"@charset "utf-8"; @import url("base.css"); @import 'more.css' screen; @import url(http://x.org/a.css);
/* p { margin: 9em } */ p { content: "/* not a comment */"; margin: 1em }
@media screen { .s { margin: 2em } } @media print { .p { margin: 3em } } @media amzn-kf8 { .k { margin: 4em } }
@media not print { .n { margin: 5em } } @media (min-width: 30em) { .f { margin: 6em } }
@supports (display: grid) { @media all { .g { margin: 7em } } }
@font-face { font-family: "PT Mono"; src: url(../fonts/mono.ttf) } @page { margin: 1cm }"#,
        );
        assert_eq!(flat.imports, ["base.css", "more.css"]);
        assert_eq!(flat.fonts.len(), 1);
        assert!(flat.fonts[0].contains("PT Mono"));
        for kept in [".s", ".n", ".f", ".g", "not a comment"] {
            assert!(flat.text.contains(kept), "{kept} in {}", flat.text);
        }
        for dropped in [".p", ".k", "9em", "@page", "@font-face", "@media"] {
            assert!(!flat.text.contains(dropped), "{dropped} in {}", flat.text);
        }
        // a sheet cut off or of nonsense makes what it can and does not stop
        for nonsense in [
            "p.x { margin: 1em /* never closed",
            "}}}{{{ .y { margin: 1em } {",
            "@media screen { .z {",
            "@",
            "",
            "\"",
            "@import",
            "p { margin: 1em } ) ( } p:not( { x }",
        ] {
            let flat = flatten(nonsense);
            let _ = Cascade::new(&[(Origin::Book, flat.text.as_str())]);
        }
    }

    #[test]
    fn a_font_face_rule_gives_its_family_weight_slant_and_the_files_that_may_be_read() {
        let face = font_face(
            r#"font-family: "Free Serif"; font-weight: 800; font-style: italic;
src: local("Free Serif"), url(data:font/woff2;base64,AAAA) format("woff2"), url('../fonts/a b.ttf') format('truetype'),
url(x.eot) format("embedded-opentype"), url(https://example.com/f.woff), url(f.svg#f) format("svg"), url( plain.otf )"#,
        )
        .expect("a face");
        assert_eq!(face.family, "free serif");
        assert_eq!((face.weight, face.slant), ((800, 800), Slant::Italic));
        assert_eq!(
            face.sources,
            vec!["data:font/woff2;base64,AAAA", "../fonts/a b.ttf", "plain.otf"]
        );
        // a range of weights, oblique, and the defaults
        let range = font_face("font-family: V; src: url(v.ttf); font-weight: 900 100; font-style: oblique 10deg")
            .expect("a face");
        assert_eq!((range.weight, range.slant), ((100, 900), Slant::Oblique));
        let plain = font_face("src: url(p.ttf); font-family: P").expect("a face");
        assert_eq!((plain.weight, plain.slant), ((400, 400), Slant::Normal));
        // no family, a generic one, no file that may be read
        for none in [
            "src: url(a.ttf)",
            "font-family: serif; src: url(a.ttf)",
            "font-family: A; src: local(A)",
            "font-family: A; src: url(a.eot) format('embedded-opentype')",
            "font-family: A",
            "",
            "font-family: A; src: url(",
        ] {
            assert_eq!(font_face(none), None, "{none}");
        }
        assert_eq!(
            family_names(r#""PT Serif", Georgia ,serif, 'Old, Standard'"#),
            vec!["pt serif", "georgia", "serif", "old, standard"]
        );
        assert!(generic_family("sans-serif") && !generic_family("georgia"));
    }

    #[test]
    fn a_monospace_family_is_told_by_its_generic_family_or_its_first_name() {
        // the list of a book of Wikisource: its text was set as code for "Monomakh Unicode"
        assert!(!monospace(
            "cambria, times new roman, times, freeserif, noto serif, serif, monomakh unicode, sans-serif, calibri, segoe ui"
        ));
        assert!(!monospace("monomakh unicode, serif"));
        assert!(!monospace("georgia, courier"));
        for mono in [
            "'pt mono'",
            "\"sfmono-regular\", menlo, monospace",
            "\"courier new\"",
            "dejavu sans mono",
            "consolas",
        ] {
            assert!(monospace(mono), "{mono}");
        }
    }

    #[test]
    fn every_generic_family_of_css_has_a_kind() {
        assert!(monospace("ui-monospace") && monospace("\"No Such Face\", ui-monospace"));
        for sans in ["system-ui", "ui-sans-serif", "ui-rounded", "'verdana'"] {
            assert!(sans_serif(sans), "{sans}");
        }
        for serif in [
            "ui-serif",
            "cursive",
            "fantasy",
            "math",
            "fangsong",
            "petit formal script, cursive",
        ] {
            assert_eq!(kind(serif), Kind::Serif, "{serif}");
        }
    }

    #[test]
    fn the_cascade_orders_rules_by_importance_specificity_and_place() {
        let styles = styles(
            r#"#a { margin-left: 3em } .c { margin-left: 2em } p { margin-left: 1em }
p.later { margin-left: 4em } p.later { margin-left: 5em }
.imp { margin-left: 6em !important } .imp2 { margin-left: 7em !important }
div > p.child { margin-left: 8em } div p.deep { margin-left: 9em } span + p.next { margin-left: 10em }
p::first-letter { margin-right: 5em } p:not(.x) { margin-right: 6em } p:first-child { margin-top: 2pt }"#,
            r#"<html><body><div><p id="a" class="c">x</p><p id="later" class="later">x</p>
<p id="imp" class="imp" style="margin-left: 1pt">x</p><p id="imp2" class="imp2" style="margin-left: 1pt !important">x</p>
<p id="own" class="c" style="margin-left: 11pt">x</p><p id="child" class="child">x</p><section><p id="deep" class="deep">x</p></section>
<span>s</span><p id="next" class="next">x</p></div></body></html>"#,
        );
        let left = |id: &str| get(&styles, id).margin[3];
        // an id over a class over an element, whatever their order; the later of two of the same weight
        assert_eq!(left("a"), 3.0 * SIZE);
        assert_eq!(left("later"), 5.0 * SIZE);
        // the book's important over the element's own; the element's own important over that; its own over the sheets
        assert_eq!(left("imp"), 6.0 * SIZE);
        assert_eq!(left("imp2"), 1.0);
        assert_eq!(left("own"), 11.0);
        // a child, a descendant, a next sibling
        assert_eq!(left("child"), 8.0 * SIZE);
        assert_eq!(left("deep"), 9.0 * SIZE);
        assert_eq!(left("next"), 10.0 * SIZE);
        // a pseudo-element is not taken; `:not()` and `:first-child` are
        assert_eq!(get(&styles, "a").margin[1], 6.0 * SIZE);
        assert_eq!(get(&styles, "a").margin[0], 2.0);
        assert_eq!(get(&styles, "later").margin[0], SIZE);
    }

    #[test]
    fn values_are_inherited_and_resolved() {
        let styles = styles(
            r#"body { text-indent: 1.5em; text-align: justify; font-family: Georgia, serif }
.big { font-size: 2em; margin: 1em 2em 3em } .half { font-size: 50% } .abs { font-size: 24pt } .huge { font-size: 90em }
.in { margin-left: inherit } .center { text-align: center } .none { display: none } .blockish { display: block }
.code { font: 10pt/1.2 "Courier New", monospace } .bad { margin: -1em 10% auto 1e999em; background: #ffffff }
.shade { background: rgb(240, 240, 240) url(x.png) } .zero { text-indent: 0 } .tabbed { margin-left: 4pt }"#,
            "<html><body><div id=\"big\" class=\"big\"><p id=\"in\" class=\"in\">x</p><p id=\"plain\">x</p>\
             <p id=\"half\" class=\"half\">x</p></div><p id=\"abs\" class=\"abs\">x</p><p id=\"huge\" class=\"huge\">x</p>\
             <p id=\"center\" class=\"center\">x</p><p id=\"none\" class=\"none\">x</p><span id=\"blockish\" class=\"blockish\">x</span>\
             <p id=\"code\" class=\"code\">x</p><p id=\"bad\" class=\"bad\">x</p><p id=\"shade\" class=\"shade\">x</p>\
             <p id=\"zero\" class=\"zero\">x</p><p id=\"tabbed\" class=\"a\ttabbed\">x</p></body></html>",
        );
        // the em of a margin is the element's own size; margins are not inherited unless asked for
        let big = get(&styles, "big");
        assert_eq!(big.size, 2.0 * SIZE);
        assert_eq!(big.margin, [2.0 * SIZE, 4.0 * SIZE, 6.0 * SIZE, 4.0 * SIZE]);
        assert_eq!(get(&styles, "in").margin[3], 4.0 * SIZE);
        // `p` of our sheet has 1em above and below, of its own size, which it inherits
        assert_eq!(get(&styles, "plain").margin, [2.0 * SIZE, 0.0, 2.0 * SIZE, 0.0]);
        assert_eq!(get(&styles, "half").size, SIZE);
        // an absolute size against 12 points; kept within three times the book's
        assert_eq!(get(&styles, "abs").size, 2.0 * SIZE);
        assert_eq!(get(&styles, "huge").size, 3.0 * SIZE);
        // the indent (computed where it is set, of the body's size) and the alignment inherited
        let plain = get(&styles, "plain");
        assert_eq!(
            (plain.indent, plain.align, plain.mono),
            (Some(1.5 * SIZE), Some(Align::Justify), false)
        );
        assert_eq!(get(&styles, "center").align, Some(Align::Center));
        assert_eq!(get(&styles, "zero").indent, Some(0.0));
        // a monospace font and its size from `font`
        let code = get(&styles, "code");
        assert!(
            code.mono && code.mono_own && (code.size - 10.0 * SIZE / 12.0).abs() < 0.01,
            "{code:?}"
        );
        assert_eq!(get(&styles, "none").display, Some(Display::None));
        assert_eq!(get(&styles, "blockish").display, Some(Display::Block));
        // a negative margin kept (CSS 2.1 §8.3); a share of the width, `auto`, a length no page holds: none; white sets nothing off
        let bad = get(&styles, "bad");
        assert_eq!((bad.margin, bad.background), ([-SIZE, 0.0, 0.0, 0.0], None));
        assert_eq!(get(&styles, "shade").background, Some([240, 240, 240]));
        // classes parted by a tab
        assert_eq!(get(&styles, "tabbed").margin[3], 4.0);
    }

    #[test]
    fn the_font_properties_are_computed_and_inherited() {
        let styles = styles(
            r#"body { font-family: Georgia, serif } .caption { font-family: "PT Sans", sans-serif; font-weight: 700 }
.thin { font-weight: 400 } .light { font-weight: lighter } .oblique { font-style: oblique 10deg } .upright { font-style: normal }
.sc { font-variant: small-caps } .short { font: italic small-caps bold 9pt/1.2 Verdana } .plain-font { font: 12pt serif }
.arial { font-family: Arial } .mono { font-family: monospace }"#,
            "<html><body><p id=\"caption\" class=\"caption\">x<span id=\"inner\">y</span><b id=\"b\" class=\"thin\">z</b></p>\
             <p id=\"plain\">x<b id=\"bold\">y</b><em id=\"em\">z<i id=\"upright\" class=\"upright\">w</i></em></p>\
             <p id=\"oblique\" class=\"oblique\">x</p><p id=\"sc\" class=\"sc\">x</p><p id=\"short\" class=\"short\">x</p>\
             <h2 id=\"h2\">x<span id=\"plainfont\" class=\"plain-font\">y</span></h2><p id=\"arial\" class=\"arial\">x</p>\
             <p id=\"mono\" class=\"mono\">x</p><b id=\"light\" class=\"light\">x</b></body></html>",
        );
        let look = |id: &str| {
            let c = get(&styles, id);
            (c.bold, c.italic, c.sans, c.small_caps)
        };
        // a sans caption bold by number, inherited by its span; `b` made normal by its class
        assert_eq!(look("caption"), (true, false, true, false));
        assert_eq!(look("inner"), (true, false, true, false));
        assert_eq!(look("b"), (false, false, true, false));
        // our sheet: `b` bold, `em` italic, `font-style: normal` upright inside it, a heading bold
        assert_eq!(look("plain"), (false, false, false, false));
        assert_eq!(look("bold"), (true, false, false, false));
        assert_eq!(look("em"), (false, true, false, false));
        assert_eq!(look("upright"), (false, false, false, false));
        assert_eq!(look("h2"), (true, false, false, false));
        assert_eq!(look("oblique"), (false, true, false, false));
        assert_eq!(look("sc"), (false, false, false, true));
        assert_eq!(look("light"), (false, false, false, false));
        // `font` sets them all, and back to normal those it does not name (bold in a heading no more)
        assert_eq!(look("short"), (true, true, true, true));
        assert!((get(&styles, "short").size - 9.0 * SIZE / 12.0).abs() < 0.01);
        assert_eq!(look("plainfont"), (false, false, false, false));
        // a sans face known by its name; monospace is not sans
        assert!(get(&styles, "arial").sans);
        let mono = get(&styles, "mono");
        assert!(mono.mono && !mono.sans);
        assert!(sans_serif("\"pt sans\", arial") && !sans_serif("georgia, serif") && !sans_serif("times new roman"));
        // the first face a reader would have decides: a serif one before a generic sans-serif (Wikisource), Arial before `serif`
        assert!(!sans_serif(
            "cambria, times new roman, times, freeserif, noto serif, serif, monomakh unicode, sans-serif, calibri, segoe ui"
        ));
        assert!(sans_serif("arial, serif") && !sans_serif("freeserif") && !sans_serif("monomakh unicode, serif"));
    }

    #[test]
    fn colour_decoration_transform_shift_lists_and_breaks_are_computed() {
        let styles = styles(
            r#".navy { color: navy } .pale { color: #fafafa } .hex { color: #333 } .u { text-decoration: underline }
.plain { text-decoration: none } .up { text-transform: uppercase } .sup { vertical-align: super } .roman { list-style: upper-roman inside }
.brk { page-break-before: always } .after { break-after: page } .avoid { page-break-before: avoid }"#,
            "<html><body><div id=\"navy\" class=\"navy u up\"><p id=\"inner\">x<span id=\"pale\" class=\"pale plain\">y</span></p>\
             <span id=\"hex\" class=\"hex\">z</span></div><span id=\"sup\" class=\"sup\">1</span><del id=\"del\">d</del>\
             <ol id=\"ol\"><li id=\"li\">a</li></ol><ul id=\"ul\" class=\"roman\"><li id=\"li2\">b</li></ul>\
             <h2 id=\"brk\" class=\"brk\">h</h2><p id=\"after\" class=\"after\">p</p><p id=\"avoid\" class=\"avoid\">p</p></body></html>",
        );
        let navy = get(&styles, "navy");
        assert_eq!(
            (navy.colour, navy.underline, navy.transform),
            (Some([0, 0, 128]), true, Transform::Upper)
        );
        // inherited by a child; a colour too light for a white page is not taken; `none` takes the decoration off
        let inner = get(&styles, "inner");
        assert_eq!(
            (inner.colour, inner.underline, inner.transform),
            (Some([0, 0, 128]), true, Transform::Upper)
        );
        let pale = get(&styles, "pale");
        assert_eq!((pale.colour, pale.underline), (Some([0, 0, 128]), false));
        assert_eq!(get(&styles, "hex").colour, Some([0x33, 0x33, 0x33]));
        assert_eq!(get(&styles, "sup").shift, Shift::Super);
        assert!(get(&styles, "del").strike);
        // a list's mark inherited by its items; `list-style` names it among other words
        assert_eq!(get(&styles, "li").marker, Marker::Decimal);
        assert_eq!(get(&styles, "li2").marker, Marker::UpperRoman);
        assert!(get(&styles, "brk").break_before && get(&styles, "after").break_after);
        assert!(!get(&styles, "avoid").break_before && !get(&styles, "inner").break_before);
    }

    #[test]
    fn marks_and_transforms_are_written_as_css_has_them() {
        let marks: Vec<String> = [
            (Marker::Disc, 1),
            (Marker::Decimal, 12),
            (Marker::LowerAlpha, 27),
            (Marker::UpperAlpha, 2),
            (Marker::LowerRoman, 4),
            (Marker::UpperRoman, 1994),
            (Marker::LowerGreek, 18),
            (Marker::UpperRoman, 0),
            (Marker::None, 3),
        ]
        .iter()
        .map(|(m, n)| m.of(*n))
        .collect();
        assert_eq!(
            marks,
            [
                "\u{2022} ",
                "12. ",
                "aa. ",
                "B. ",
                "iv. ",
                "MCMXCIV. ",
                "σ. ",
                "0. ",
                ""
            ]
        );
        assert_eq!(
            Transform::Capitalize.apply("the «old» man-of-war", true),
            "The «Old» Man-of-war"
        );
        assert_eq!(Transform::Capitalize.apply("tail of a word", false), "tail Of A Word");
        assert_eq!(Transform::Upper.apply("straße", true), "STRASSE");
    }

    #[test]
    fn rem_is_of_the_size_of_the_root() {
        // a book that sets its root smaller and its paragraphs in `rem` (its text was drawn 1.2 times too large when `rem` was taken
        // as the book's base size)
        let styles = styles(
            "html { font-size: 0.7rem } p { font-size: 1.2rem; text-indent: 1rem; margin-top: 2rem }",
            "<html id=\"html\"><body><p id=\"p\">x</p></body></html>",
        );
        let root = get(&styles, "html").size;
        let p = get(&styles, "p");
        assert!((root - 0.7 * SIZE).abs() < 0.01, "{root}");
        assert!((p.size - 1.2 * root).abs() < 0.01, "{}", p.size);
        assert!((p.indent.unwrap_or(0.0) - root).abs() < 0.01 && (p.margin[0] - 2.0 * root).abs() < 0.01);
    }

    #[test]
    fn a_selector_made_to_try_every_way_up_a_deep_tree_is_bounded() {
        let depth = 60;
        let xml = format!(
            "<html><body>{}<p id=\"end\">x</p>{}</body></html>",
            "<div>".repeat(depth),
            "</div>".repeat(depth)
        );
        let mut css = String::new();
        // no `section` above the `p`: each rule tries every way of choosing its `div`s among the sixty before it fails
        for i in 0..2000 {
            css.push_str(&format!(
                "section div div div div div div div p {{ margin-left: {i}em }}\n"
            ));
        }
        css.push_str(&format!("{} {{ margin-left: 1em }}", "div ".repeat(200) + "p"));
        css.push_str(&".a".repeat(1000));
        css.push_str(" { margin: 1em }");
        let start = std::time::Instant::now();
        let styles = styles(&css, &xml);
        assert!(start.elapsed().as_secs() < 10, "{:?}", start.elapsed());
        assert_eq!(get(&styles, "end").margin[3], 0.0);
    }

    #[test]
    fn names_in_capitals_are_matched_and_declared_as_in_small_letters() {
        // the element's name, an attribute's name and a property's name are looked up as they are when they are in small letters, and
        // in small letters when they are not
        let styles = styles(
            "body { margin: 0 } p { margin-left: 1em } [data-x] { text-indent: 2em } .c { MARGIN-RIGHT: 3em } \
             [lang] { padding-left: 4em }",
            r#"<html><body><P id="a">x</P><p id="b" DATA-X="1">y</p><p id="c" class="c">z</p><p id="d">w</p>
<div id="e" LANG="en">v</div></body></html>"#,
        );
        let (a, b, c, d, e) = (
            get(&styles, "a"),
            get(&styles, "b"),
            get(&styles, "c"),
            get(&styles, "d"),
            get(&styles, "e"),
        );
        assert_eq!(a.margin[3], d.margin[3]);
        assert!(b.margin[3] > 0.0);
        assert_eq!(b.indent, Some(2.0 * SIZE));
        assert_eq!(c.margin[1], 3.0 * SIZE);
        assert_eq!(e.padding[3], 4.0 * SIZE);
    }

    #[test]
    fn a_rule_asking_an_ancestor_for_what_none_is_is_not_walked_and_what_matches_still_does() {
        // what the filter keeps, and what it leaves out: a compound before a `+` is a sibling's, not an ancestor's
        let (asked, valued) = ancestors_asked("[class~='a'] h1 + p > span");
        let mut want = Filter::default();
        want.add(&["a", "class"]);
        want.add(&["w", "class", "a"]);
        want.add(&["t", "p"]);
        assert!(asked.within(&want) && want.within(&asked));
        assert_eq!(valued, ["class"]);
        assert_eq!(ancestors_asked("p").0, Filter::default());
        let xml = r#"<html xmlns="http://www.w3.org/1999/xhtml" xmlns:epub="http://www.idpf.org/2007/ops"><body>
<section epub:type="z3998:poem chapter" lang="en"><div class="x	verse" id="v"><p><span id="line">A line</span></p>
<h1 id="h">H</h1><p id="after">After</p></div></section></body></html>"#;
        let sheet = r#"@namespace epub "http://www.idpf.org/2007/ops";
               [epub|type~="z3998:poem"] p > span { margin-left: 1em }
               [epub|type~="dedication"] p > span { margin-left: 9em }
               .verse span { margin-right: 2em }
               [class~="x"] span { padding-left: 4em }
               #v p > span { padding-right: 3em }
               [lang] span { margin-top: 5em }
               section > div span { margin-bottom: 6em }
               [epub|type~="z3998:poem"] h1 + p { text-indent: 7em }"#;
        let styles = styles(sheet, xml);
        let line = get(&styles, "line");
        // each asks for what an ancestor is, by a word of a value (parted by a tab for a class), an id, an attribute, a name
        assert_eq!(line.margin, [5.0 * SIZE, 2.0 * SIZE, 6.0 * SIZE, SIZE]);
        assert_eq!(line.padding[1], 3.0 * SIZE);
        assert_eq!(line.padding[3], 4.0 * SIZE);
        assert_eq!(get(&styles, "after").indent, Some(7.0 * SIZE));
        // a poem of many lines and a rule for a dedication there is none of: the rule takes no step up the tree
        let lines = "<p><span>A line</span></p>".repeat(200);
        let poem = format!(
            r#"<html xmlns="http://www.w3.org/1999/xhtml" xmlns:epub="http://www.idpf.org/2007/ops"><body><article><section epub:type="z3998:poem"><div>{lines}</div></section></article></body></html>"#
        );
        let flat = flatten(
            r#"@namespace epub "http://www.idpf.org/2007/ops"; [epub|type~="dedication"] p > span { margin-left: 9em }"#,
        );
        let cascade = Cascade::new(&[(Origin::Book, flat.text.as_str())]);
        let document = roxmltree::Document::parse(&poem).expect("XML");
        let mut out = HashMap::new();
        walk(&cascade, document.root_element(), &Computed::root(), &mut out);
        assert_eq!(cascade.steps.get(), MAX_STEPS);
    }

    /// A part of Standard Ebooks' kind: XHTML with `epub:type` (EPUB's namespace) and an element of MathML.
    const TYPED: &str = r#"<html xmlns="http://www.w3.org/1999/xhtml" xmlns:epub="http://www.idpf.org/2007/ops"><body>
<section id="poem" epub:type="z3998:poem"><p id="verse"><span id="line">A line</span></p></section>
<p id="plain" type="z3998:poem">Plain</p>
<p id="xmllang" xml:lang="fr">Fr</p>
<math xmlns="http://www.w3.org/1998/Math/MathML" id="math" class="m"><mi id="mi">x</mi></math>
</body></html>"#;

    /// The direction of the text: `dir` (any case) and `direction`, inherited, the book's `direction` over `dir`; `start` and `end`
    /// kept as they are, for the block to resolve by its own direction.
    #[test]
    fn the_direction_of_the_text_is_read_and_inherited_and_start_and_end_are_kept() {
        let doc = r#"<html xmlns="http://www.w3.org/1999/xhtml"><body>
<p id="ltr">a</p><div id="box" dir="RTL"><p id="inner">b</p><p id="back" dir="ltr">c</p></div>
<p id="css" class="r">d</p><p id="over" class="l" dir="rtl">e</p><p id="end" class="e">f</p></body></html>"#;
        let styles = styles(
            ".r { direction: rtl } .l { direction: ltr } .e { text-align: end }",
            doc,
        );
        let rtl = |id: &str| get(&styles, id).rtl;
        assert!(!rtl("ltr") && rtl("box") && rtl("inner") && !rtl("back") && rtl("css") && !rtl("over"));
        assert_eq!(get(&styles, "end").align, Some(Align::End));
        // the start of our own sheet, not "left"
        assert_eq!(get(&styles, "ltr").align, Some(Align::Start));
    }

    #[test]
    fn calc_and_var_give_sizes_lengths_and_line_heights() {
        let styles = styles(
            ":root { --scale: 1.5; --gap: 2em } h2 { font-size: calc(1rem * var(--scale)) }
             .m { margin-left: calc(var(--gap) + 12px) } .lh { line-height: calc(1.2 * var(--scale)) }
             .fb { margin-left: var(--missing, 3em) } .bad { margin-left: calc(1em * 2em) } .none { font-size: var(--missing) }
             .nest { margin-left: calc((1em + 1em) / 2) }",
            r#"<html><body><h2 id="h">x</h2><p id="m" class="m">x</p><p id="lh" class="lh">x</p><p id="fb" class="fb">x</p>
<p id="bad" class="bad">x</p><p id="none" class="none">x</p><p id="nest" class="nest">x</p></body></html>"#,
        );
        assert!(
            (get(&styles, "h").size - 1.5 * SIZE).abs() < 0.01,
            "{}",
            get(&styles, "h").size
        );
        assert!((get(&styles, "m").margin[3] - (2.0 * SIZE + 9.0)).abs() < 0.01);
        assert!(matches!(get(&styles, "lh").line_height, Some(LineHeight::Factor(f)) if (f - 1.8).abs() < 1e-5));
        // a fallback; what cannot be read leaves what it would be without it
        assert_eq!(get(&styles, "fb").margin[3], 3.0 * SIZE);
        assert_eq!(get(&styles, "bad").margin[3], 0.0);
        assert_eq!(get(&styles, "none").size, SIZE);
        assert_eq!(get(&styles, "nest").margin[3], SIZE);
        let term = |t: &str| length(t, SIZE, SIZE);
        assert_eq!(calc("calc(1px / 0)", &term), None);
        assert_eq!(calc("calc(2 * 3)", &term), Some((6.0, false)));
        assert_eq!(calc("calc(1em + 2)", &term), None);
        assert_eq!(
            calc(&format!("calc({}1px{})", "(".repeat(40), ")".repeat(40)), &term),
            None
        );
    }

    #[test]
    fn structural_pseudo_classes_match_by_the_elements_place() {
        let styles = styles(
            "li:last-child { text-indent: 1em } p:first-of-type { text-indent: 2em } p:last-of-type { text-indent: 3em }
             li:nth-child(odd) { margin-left: 1em } li:nth-child(2n) { margin-right: 1em } li:nth-last-child(-n+2) { padding-left: 1em }
             :root { color: #123456 } span:only-child { font-weight: bold } div:empty { margin-top: 5em }
             li:not(:last-child) { padding-right: 2em } li:nth-child(of x) { margin-top: 9em }",
            r#"<html><body><ul><li id="a">a</li><li id="b">b</li><li id="c">c</li><li id="d">d</li></ul>
<div><h2>t</h2><p id="p1">x</p><p id="p2">x</p><p id="p3">x</p></div><div><span id="only">x</span></div><div id="empty"> <!-- x --> </div></body></html>"#,
        );
        let indent = |id: &str| get(&styles, id).indent;
        assert_eq!(indent("d"), Some(SIZE));
        assert_ne!(indent("c"), Some(SIZE));
        // of its own name among its siblings, the heading before it not counted
        assert_eq!((indent("p1"), indent("p3")), (Some(2.0 * SIZE), Some(3.0 * SIZE)));
        assert!(indent("p2") != Some(2.0 * SIZE) && indent("p2") != Some(3.0 * SIZE));
        // an+b, from the start and from the end
        let sides = |id: &str| {
            (
                get(&styles, id).margin[3],
                get(&styles, id).margin[1],
                get(&styles, id).padding[3],
            )
        };
        assert_eq!(sides("a"), (SIZE, 0.0, 0.0));
        assert_eq!(sides("b"), (0.0, SIZE, 0.0));
        assert_eq!(sides("c"), (SIZE, 0.0, SIZE));
        assert_eq!(sides("d"), (0.0, SIZE, SIZE));
        // inside `:not()`; `:root`; an only child; empty with white space and a comment; an argument not read takes none
        assert_eq!(
            (get(&styles, "a").padding[1], get(&styles, "d").padding[1]),
            (2.0 * SIZE, 0.0)
        );
        assert!(get(&styles, "only").bold);
        assert_eq!(get(&styles, "empty").margin[0], 5.0 * SIZE);
        assert_eq!(get(&styles, "a").margin[0], 0.0);
        assert_eq!(get(&styles, "p1").colour, Some([0x12, 0x34, 0x56]));
    }

    #[test]
    fn not_matches_what_its_selectors_do_not_anywhere_in_a_selector() {
        let styles = styles(
            r#"@namespace epub "http://www.idpf.org/2007/ops";
               .box > *:not(section):not(header):first-child { text-indent: 1em }
               :not(figure) > .media { text-align: center }
               p:not(.a, [data-x="y"]) { margin-left: 2em }
               p:not([epub|type~="note"]) { font-weight: bold }
               p.s:not(.zzz) { text-indent: 3em } p.s { text-indent: 4em }
               p:not(div p) { margin-right: 9em } p:not(:has(b)) { margin-right: 8em }"#,
            r#"<html xmlns:epub="http://www.idpf.org/2007/ops"><body>
<div class="box"><p id="first">x</p><p id="second">x</p></div>
<div class="box"><section id="sec"><p>x</p></section></div>
<figure><span id="in-figure" class="media">x</span></figure><div><span id="loose" class="media">x</span></div>
<p id="a" class="a">x</p><p id="y" data-x="y">x</p><p id="plain">x</p>
<p id="note" epub:type="footnote note">x</p><p id="s" class="s">x</p></body></html>"#,
        );
        // in the subject: the first child that is not a section
        assert_eq!(get(&styles, "first").indent, Some(SIZE));
        assert_ne!(get(&styles, "second").indent, Some(SIZE));
        assert_ne!(get(&styles, "sec").indent, Some(SIZE));
        // in an ancestor's place: OpenStax's media not in a figure
        assert_eq!(get(&styles, "loose").align, Some(Align::Center));
        assert_ne!(get(&styles, "in-figure").align, Some(Align::Center));
        // a list: neither of them; an attribute with a namespace
        assert_eq!(get(&styles, "a").margin[3], 0.0);
        assert_eq!(get(&styles, "y").margin[3], 0.0);
        assert_eq!(get(&styles, "plain").margin[3], 2.0 * SIZE);
        assert!(!get(&styles, "note").bold && get(&styles, "plain").bold);
        // it counts as its selector does: `p.s:not(.zzz)` over the later `p.s`
        assert_eq!(get(&styles, "s").indent, Some(3.0 * SIZE));
        // a combinator or a pseudo-class not read in it: the rule dropped
        assert_eq!(get(&styles, "plain").margin[1], 0.0);
    }

    #[test]
    fn namespaced_attribute_selectors_match_by_the_namespaces_the_sheet_declares() {
        let styles = styles(
            r#"@charset "utf-8";
               @namespace epub "http://www.idpf.org/2007/ops";
               @namespace xml url(http://www.w3.org/XML/1998/namespace);
               [epub|type~="z3998:poem"] p > span { display: block; padding-left: 1em; text-indent: -1em }
               [type~="z3998:poem"] { margin-left: 3em }
               [*|type~="z3998:poem"] { margin-right: 2em }
               [|type] { margin-top: 4em }
               [xml|lang|="fr"] { text-indent: 5em }
               [ epub|type ~= "z3998:poem" ] { margin-bottom: 1em }"#,
            TYPED,
        );
        let line = get(&styles, "line");
        assert_eq!(
            (line.display, line.padding[3], line.indent),
            (Some(Display::Block), SIZE, Some(-SIZE))
        );
        // an attribute written with no prefix is one in no namespace: `[type]` is not `epub:type`
        let poem = get(&styles, "poem");
        let plain = get(&styles, "plain");
        assert_eq!((poem.margin[3], plain.margin[3]), (0.0, 3.0 * SIZE));
        // `*|` is any namespace, `|` none
        assert_eq!((poem.margin[1], plain.margin[1]), (2.0 * SIZE, 2.0 * SIZE));
        assert_eq!((poem.margin[0], plain.margin[0]), (0.0, 4.0 * SIZE));
        assert_eq!(get(&styles, "xmllang").indent, Some(5.0 * SIZE));
        // white space inside the brackets
        assert_eq!(poem.margin[2], SIZE);
    }

    #[test]
    fn a_prefix_not_declared_drops_its_whole_rule_and_a_late_declaration_is_not_taken() {
        let styles = styles(
            r#"@namespace epub "http://www.idpf.org/2007/ops";
               p, [nope|type] { margin-left: 3em }
               [epub|type="z3998:poem"], p { margin-right: 2em }
               p { padding-top: 1em }
               @namespace late "http://www.idpf.org/2007/ops";
               [late|type], p { padding-bottom: 5em }
               [title="a|b"], p { text-indent: 2em }
               [epub|type|="z3998:poem"] { padding-left: 1em }"#,
            TYPED,
        );
        let plain = get(&styles, "plain");
        // the whole list is invalid with one undeclared prefix; `epub` is declared, so its list holds
        assert_eq!((plain.margin[3], plain.margin[1]), (0.0, 2.0 * SIZE));
        // `late` comes after a rule: not declared
        assert_eq!(plain.padding[2], 0.0);
        // a `|` in a string is no prefix; `|=` is an operator
        assert_eq!(plain.indent, Some(2.0 * SIZE));
        assert_eq!(get(&styles, "poem").padding[3], SIZE);
        // a sheet with no `@namespace` drops a rule with a prefix too
        let none = styles_of("[epub|type] { margin-left: 3em } p { margin-right: 1em }");
        assert_eq!(
            (get(&none, "poem").margin[3], get(&none, "plain").margin[1]),
            (0.0, SIZE)
        );
    }

    fn styles_of(css: &str) -> HashMap<String, Computed> {
        styles(css, TYPED)
    }

    #[test]
    fn namespaced_type_selectors_and_a_default_namespace_choose_elements() {
        let styles = styles_of(
            r#"@namespace m "http://www.w3.org/1998/Math/MathML";
               @namespace h "http://www.w3.org/1999/xhtml";
               m|mi { margin-left: 1em }
               h|mi { margin-right: 1em }
               *|section { margin-top: 2em }
               |p { padding-bottom: 2em }
               m|* { padding-right: 1em }"#,
        );
        let mi = get(&styles, "mi");
        assert_eq!((mi.margin[3], mi.margin[1], mi.padding[1]), (SIZE, 0.0, SIZE));
        assert_eq!(get(&styles, "poem").margin[0], 2.0 * SIZE);
        // the elements are XHTML's: none has no namespace
        assert_eq!(get(&styles, "plain").padding[2], 0.0);
        assert_eq!(get(&styles, "plain").padding[1], 0.0);
        // a default namespace: a compound without a prefix of its own matches only elements in it, a class too
        let styles = styles_of(
            r#"@namespace url("http://www.w3.org/1998/Math/MathML");
               .m { margin-left: 1em } mi { margin-right: 1em } p { padding-top: 1em } * { padding-left: 1em }"#,
        );
        assert_eq!(get(&styles, "math").margin[3], SIZE);
        assert_eq!(get(&styles, "mi").margin[1], SIZE);
        assert_eq!(
            (get(&styles, "plain").padding[0], get(&styles, "plain").padding[3]),
            (0.0, 0.0)
        );
        let styles = styles_of(r#"@namespace "http://www.w3.org/1999/xhtml"; p { padding-top: 1em }"#);
        assert_eq!(get(&styles, "plain").padding[0], SIZE);
        // a namespace counts nothing in the specificity: the later rule of the same weight wins
        let styles = styles_of(
            r#"@namespace h "http://www.w3.org/1999/xhtml"; h|p { margin-left: 1em } p { margin-left: 2em }"#,
        );
        assert_eq!(get(&styles, "plain").margin[3], 2.0 * SIZE);
    }

    #[test]
    fn rules_by_an_attribute_are_tried_on_the_elements_that_have_it() {
        let styles = styles(
            r#"[title~="b"] { margin-left: 1em } *[title="a b"] { margin-right: 1em } p[title='a b'] { padding-left: 1em }
               [title="a b"] > [lang] { padding-right: 1em } [TITLE] { padding-top: 1em }"#,
            r#"<html><body><p id="t" title="a b"><span id="s" lang="en">x</span></p><p id="u">y</p></body></html>"#,
        );
        let t = get(&styles, "t");
        assert_eq!(
            (t.margin[3], t.margin[1], t.padding[3], t.padding[0]),
            (SIZE, SIZE, SIZE, SIZE)
        );
        assert_eq!(get(&styles, "s").padding[1], SIZE);
        let u = get(&styles, "u");
        assert_eq!(
            (u.margin[3], u.margin[1], u.padding[3], u.padding[0]),
            (0.0, 0.0, 0.0, 0.0)
        );
    }

    #[test]
    fn hostile_namespaces_are_bounded() {
        let mut css = String::new();
        for i in 0..10_000 {
            css.push_str(&format!("@namespace p{i} \"urn:{i}\";\n"));
        }
        // a prefix past the most taken is undeclared; the first ones hold
        css.push_str("[p9999|x] { margin-left: 1em } [p1|x], p { margin-right: 1em }\n");
        css.push_str(&format!("{} {{ padding-top: 1em }}\n", "[p1|type]".repeat(5_000)));
        css.push_str("@namespace; @namespace a; @namespace \"unclosed; [a|b|c] { padding-bottom: 1em }");
        let start = std::time::Instant::now();
        let styles = styles_of(&css);
        assert!(start.elapsed().as_secs() < 5, "{:?}", start.elapsed());
        let plain = get(&styles, "plain");
        assert_eq!(
            (plain.margin[3], plain.margin[1], plain.padding[0], plain.padding[2]),
            (0.0, SIZE, 0.0, 0.0)
        );
    }

    /// `::first-letter`'s rules make a style of the element's first letter, computed from the element's; others are not touched
    #[test]
    fn first_letter_rules_make_a_style_of_their_own() {
        let styles = styles(
            "p { font-size: 10pt } p.d::first-letter { float: left; font-size: 3em; color: red } p.d:first-letter { font-weight: bold }",
            r#"<div><p id="d" class="d">Once</p><p id="plain">Twice</p></div>"#,
        );
        let first = get(&styles, "d")
            .first_letter
            .as_deref()
            .expect("a first letter's style");
        assert_eq!(first.float_side, Some(crate::book::FloatSide::Left));
        let paragraph = get(&styles, "d").size;
        assert!(
            (first.size - 3.0 * paragraph).abs() < 0.01,
            "{} {paragraph}",
            first.size
        );
        assert!(first.bold);
        assert!(get(&styles, "d").float_side.is_none());
        assert!(get(&styles, "plain").first_letter.is_none());
    }

    /// `initial-letter` and its prefixed form: a size, and a sink (its whole lines when not given; `drop`, `raise`)
    #[test]
    fn initial_letter_is_read() {
        let styles = styles(
            ".a { initial-letter: 3 } .b { -webkit-initial-letter: 3 2 } .c { initial-letter: 2.5 drop } .n { initial-letter: normal }",
            r#"<div><p id="a" class="a"/><p id="b" class="b"/><p id="c" class="c"/><p id="n" class="n"/></div>"#,
        );
        assert_eq!(get(&styles, "a").initial_letter, Some((3.0, 3)));
        assert_eq!(get(&styles, "b").initial_letter, Some((3.0, 2)));
        assert_eq!(get(&styles, "c").initial_letter, Some((2.5, 3)));
        assert_eq!(get(&styles, "n").initial_letter, None);
    }

    /// `visibility`: `hidden` and `collapse` hide, inherited; `visible` shows a child again
    #[test]
    fn visibility_is_inherited_and_a_child_may_be_visible_again() {
        let styles = styles(
            ".h { visibility: hidden } .c { visibility: collapse } .v { visibility: visible }",
            r#"<div id="plain"><div id="h" class="h"><p id="in">in</p><p id="v" class="v"/></div><div id="c" class="c"/></div>"#,
        );
        let get = |id: &str| styles.get(id).map(|c| c.hidden).expect("computed");
        assert!(get("h") && get("in") && get("c"));
        assert!(!get("plain") && !get("v"));
    }

    /// `break-inside` and `page-break-inside`: `avoid` and `avoid-page` keep an element whole; not inherited
    #[test]
    fn break_inside_avoid_is_read_and_not_inherited() {
        let styles = styles(
            "figure { break-inside: avoid } .v { page-break-inside: avoid } .p { break-inside: avoid-page } .c { break-inside: avoid-column }",
            r#"<div id="plain"><figure id="f"><p id="in">in</p></figure><div id="v" class="v"/><div id="p" class="p"/><div id="c" class="c"/></div>"#,
        );
        let get = |id: &str| styles.get(id).map(|c| c.unbroken).expect("computed");
        assert!(get("f") && get("v") && get("p"));
        assert!(!get("plain") && !get("in") && !get("c"));
    }

    /// `hyphens` and its prefixed forms, and Adobe's `adobe-hyphenate`, inherited; the core's own default where a book gives none
    #[test]
    fn hyphens_are_read_with_their_prefixed_forms() {
        let styles = styles(
            ".n { hyphens: none } .m { -epub-hyphens: manual } .a { adobe-hyphenate: none } .x { -webkit-hyphens: auto }",
            r#"<div id="plain"><p id="n" class="n"><span id="in">in</span></p><p id="m" class="m"/><p id="a" class="a"/><p id="x" class="x"/></div>"#,
        );
        let get = |id: &str| styles.get(id).map(|c| c.hyphens).expect("computed");
        assert_eq!(get("plain"), Hyphens::Auto);
        assert_eq!(get("n"), Hyphens::None);
        assert_eq!(get("in"), Hyphens::None);
        assert_eq!(get("m"), Hyphens::Manual);
        assert_eq!(get("a"), Hyphens::None);
        assert_eq!(get("x"), Hyphens::Auto);
    }

    /// `letter-spacing` and `word-spacing` (CSS Text 3 §8.2, §8.3): lengths in points, `normal` 0, inherited as the length the parent
    /// computed (not its `em` again in the child's size), kept within `MOST_SPACING` of the size
    #[test]
    fn letter_and_word_spacing_are_lengths_inherited_as_computed() {
        let styles = styles(
            "p { font-size: 10pt } .s { letter-spacing: 0.1em; word-spacing: 3pt } .big { font-size: 20pt } .n { letter-spacing: normal } \
             .huge { letter-spacing: 50em } .bad { letter-spacing: wide }",
            r#"<div id="plain"><p id="s" class="s"><span id="big" class="big">x</span><span id="n" class="n">y</span>
<span id="bad" class="bad">z</span></p><p id="huge" class="huge"/></div>"#,
        );
        let get = |id: &str| {
            styles
                .get(id)
                .map(|c| (c.letter_spacing, c.word_spacing))
                .expect("computed")
        };
        let size = |id: &str| styles.get(id).map(|c| c.size).expect("computed");
        assert_eq!(get("plain"), (0.0, 0.0));
        let (letters, words) = get("s");
        let em = 0.1 * size("s");
        assert!(
            (letters - em).abs() < 0.001 && (words - 3.0).abs() < 0.01,
            "{letters} {words}"
        );
        // the child of a larger size keeps the parent's length, not 0.1 of its own size
        assert!(size("big") > 1.5 * size("s"));
        assert!((get("big").0 - em).abs() < 0.001, "{:?}", get("big"));
        assert_eq!(get("n").0, 0.0);
        // a value that cannot be read: the parent's
        assert!((get("bad").0 - em).abs() < 0.001);
        // a book may be made to hurt: at most twice the size
        assert!((get("huge").0 - 2.0 * size("huge")).abs() < 0.01, "{:?}", get("huge"));
    }

    /// `border-collapse` and `border-spacing` (CSS 2.1 §17.6), inherited; one length for both ways or across then down; none negative
    #[test]
    fn border_collapse_and_spacing_are_read_and_inherited() {
        let styles = styles(
            ".c { border-collapse: collapse } .s { border-spacing: 4pt } .two { border-spacing: 1pt 3pt } .neg { border-spacing: -5pt }",
            r#"<div id="plain"><div id="c" class="c"><div id="in"/></div><div id="s" class="s"/><div id="two" class="two"/>
<div id="neg" class="neg"/></div>"#,
        );
        let get = |id: &str| {
            styles
                .get(id)
                .map(|c| (c.border_collapse, c.border_spacing))
                .expect("computed")
        };
        assert_eq!(get("plain"), (false, (0.0, 0.0)));
        assert!(get("c").0 && get("in").0);
        let (_, (a, d)) = get("s");
        assert!((a - 4.0).abs() < 0.01 && (d - 4.0).abs() < 0.01);
        let (_, (a, d)) = get("two");
        assert!((a - 1.0).abs() < 0.01 && (d - 3.0).abs() < 0.01);
        assert_eq!(get("neg").1, (0.0, 0.0));
    }

    /// A box `position: absolute` (or `fixed`) set further off than any page is not drawn, as a browser shows none of it (Standard
    /// Ebooks' "Colophon" heading, `left: -999em`); a box set off a little, or not taken out of the flow, is
    #[test]
    fn a_box_set_off_every_page_is_not_drawn() {
        let styles = styles(
            ".far { position: absolute; left: -999em } .fixed { position: fixed; top: -9999px } .near { position: absolute; left: -2em }
             .flow { position: relative; left: -999em }",
            r#"<div><div id="far" class="far"/><div id="fixed" class="fixed"/><div id="near" class="near"/><div id="flow" class="flow"/></div>"#,
        );
        let display = |id: &str| styles.get(id).map(|c| c.display).expect("computed");
        assert_eq!(display("far"), Some(Display::None));
        assert_eq!(display("fixed"), Some(Display::None));
        assert_ne!(display("near"), Some(Display::None));
        assert_ne!(display("flow"), Some(Display::None));
    }

    /// Every property `Declared::set` reads is in the reference of what the core reads    /// Every property `Declared::set` reads is in the reference of what the core reads    /// Every property `Declared::set` reads is in the reference of what the core reads (`docs/internal/css-support.md`), by its name
    /// or by a `name-*` row, so that a property read is never left out of it (the author, 13 December 2026: not to get lost in what
    /// is supported). A row of what is not read is the reference's own care.
    #[test]
    fn every_property_read_is_in_the_support_reference() {
        let reference = include_str!("../../../docs/internal/css-support.md");
        let source = include_str!("computed.rs");
        let start = source
            .find("    pub(super) fn set(&mut self, name: &str")
            .expect("Declared::set");
        let end = start
            + source[start..]
                .find("    pub(super) fn compute(")
                .expect("Declared::compute");
        // the names of the arms of its `match name`: a line that starts with a string, up to its `=>`; not the words of a value
        let not_properties = [
            "top",
            "right",
            "bottom",
            "left",
            "italic",
            "oblique",
            "small-caps",
            "normal",
        ];
        let mut names: Vec<&str> = Vec::new();
        for line in source[start..end].lines() {
            let line = line.trim_start();
            let Some(arm) = line.split_once("=>").map(|(arm, _)| arm) else {
                continue;
            };
            if !arm.starts_with('"') {
                continue;
            }
            for name in arm.split('|').map(|n| n.trim().trim_matches('"')) {
                if !name.is_empty()
                    && name.chars().all(|c| c.is_ascii_lowercase() || c == '-')
                    && !not_properties.contains(&name)
                {
                    names.push(name);
                }
            }
        }
        assert!(
            names.len() > 20 && names.contains(&"font-size") && names.contains(&"border"),
            "{names:?}"
        );
        for name in GENERATED {
            names.push(name);
        }
        let missing: Vec<&str> = names
            .into_iter()
            .filter(|name| {
                let by_name = reference.contains(&format!("`{name}`"));
                let by_family = name
                    .match_indices('-')
                    .any(|(at, _)| reference.contains(&format!("`{}-*`", &name[..at])));
                !by_name && !by_family
            })
            .collect();
        assert!(
            missing.is_empty(),
            "read but not in docs/internal/css-support.md: {missing:?}"
        );
    }

    #[test]
    fn a_line_height_is_a_number_or_points_and_is_inherited_so() {
        let styles = styles(
            "body { line-height: 1.5 } .em { font-size: 20px; line-height: 1.5em } .pc { line-height: 120% } .n { line-height: normal }
             .c { line-height: calc(1em + 2px) } .f { font: 12px/2 serif } .fs { font: 12px serif } .neg { line-height: -1 }",
            r#"<html><body><p id="p">x</p><div class="em"><p id="em-child" style="font-size: 10px">x</p></div>
<p id="pc" class="pc">x</p><p id="n" class="n">x</p><p id="c" class="c">x</p><p id="f" class="f">x</p><p id="fs" class="fs">x</p>
<p id="neg" class="neg">x</p></body></html>"#,
        );
        let factor = |id: &str| get(&styles, id).line_height.map(|l| l.factor(get(&styles, id).size));
        // a number inherited as a number
        assert_eq!(get(&styles, "p").line_height, Some(LineHeight::Factor(1.5)));
        // a length, `em` of the element's own size, inherited as points: twice the child's smaller size
        assert_eq!(factor("em-child"), Some(3.0));
        assert_eq!(get(&styles, "pc").line_height, Some(LineHeight::Points(1.2 * SIZE)));
        // `normal` is the core's own; the shorthand sets it, or back to normal
        assert_eq!(get(&styles, "n").line_height, None);
        // `calc()` read since §18: a length
        assert_eq!(get(&styles, "c").line_height, Some(LineHeight::Points(SIZE + 1.5)));
        assert_eq!(get(&styles, "f").line_height, Some(LineHeight::Factor(2.0)));
        assert_eq!(get(&styles, "fs").line_height, None);
        assert_eq!(get(&styles, "neg").line_height, Some(LineHeight::Factor(1.5)));
    }

    #[test]
    fn borders_give_each_side_its_line() {
        let styles = styles(
            ".all { border: 1px solid #ccc } .top { border-top: thin dashed } .mixed { border: 2px solid red; border-left: none }
             .parts { border-style: solid none; border-width: 4px; border-color: rgb(0, 0, 255) } .no { border: 3px }
             .huge { border: 1000px solid } .zero { border: 0 solid }",
            r#"<html><body><p id="all" class="all">x</p><p id="top" class="top">x</p><p id="mixed" class="mixed">x</p>
<p id="parts" class="parts">x</p><p id="no" class="no">x</p><p id="huge" class="huge">x</p><p id="zero" class="zero">x</p>
<div class="all"><p id="in">x</p></div></body></html>"#,
        );
        let line = |colour: [u8; 3], width: f32| Some(Edge { colour, width });
        assert_eq!(get(&styles, "all").border, [line([204, 204, 204], 0.75); 4]);
        // a side alone; `thin` 1 px; the text's colour when none is given
        assert_eq!(get(&styles, "top").border, [line([0, 0, 0], 0.75), None, None, None]);
        assert_eq!(
            get(&styles, "mixed").border,
            [
                line([255, 0, 0], 1.5),
                line([255, 0, 0], 1.5),
                line([255, 0, 0], 1.5),
                None
            ]
        );
        // the parts each for the sides, a colour with spaces for all of them
        assert_eq!(
            get(&styles, "parts").border,
            [line([0, 0, 255], 3.0), None, line([0, 0, 255], 3.0), None]
        );
        // no style, no line; one too thick drawn as thick as the most; none wide
        assert_eq!(get(&styles, "no").border, [None; 4]);
        assert_eq!(get(&styles, "huge").border, [line([0, 0, 0], THICKEST_BORDER); 4]);
        assert_eq!(get(&styles, "zero").border, [None; 4]);
        // not inherited
        assert_eq!(get(&styles, "in").border, [None; 4]);
    }

    #[test]
    fn a_width_is_kept_for_a_block_that_does_not_float() {
        let styles = styles(
            ".w { width: 75% } .m { width: 20em; max-width: 30em } .a { margin: 0 auto; width: 10em } .f { float: right; width: 8em }
             .i { display: inline-block; width: 50% } .n { width: auto } .neg { width: -5em } .c { width: calc(100% - 2em) }
             .big { width: 400% }",
            r#"<html><body><p id="w" class="w">x</p><p id="m" class="m">x</p><p id="a" class="a">x</p><p id="f" class="f">x</p>
<p id="i" class="i">x</p><p id="n" class="n">x</p><p id="neg" class="neg">x</p><p id="c" class="c">x</p><div id="big" class="big"><p id="in">x</p></div></body></html>"#,
        );
        assert_eq!(get(&styles, "w").width, Some((0.0, 0.75)));
        // `max-width` before `width`: with the margins `auto`, a column no wider than it, centred
        assert_eq!(get(&styles, "m").width, Some((30.0 * SIZE, 0.0)));
        let centred = get(&styles, "a");
        assert_eq!(
            (centred.width, centred.margin_auto),
            (Some((10.0 * SIZE, 0.0)), [false, true, false, true])
        );
        assert_eq!(centred.margin, [0.0; 4]);
        // what floats, an inline box, what the layout cannot keep: no width; a share made to hurt is the whole; not inherited
        for id in ["f", "i", "n", "neg", "c", "in"] {
            assert_eq!(get(&styles, id).width, None, "{id}");
        }
        assert_eq!(get(&styles, "big").width, Some((0.0, 1.0)));
    }

    #[test]
    fn percentages_of_the_sides_and_the_indent_are_kept_as_shares_of_the_width() {
        let styles = styles(
            "div { margin: 5% 10%; padding-left: 2.5%; text-indent: -10% }
             p { margin-left: 1em } .huge { margin-right: 10000%; text-indent: 10000% } .back { margin-left: -5%; text-indent: 1em }",
            r#"<html><body><div id="box"><p id="in">x</p><p id="huge" class="huge">y</p><p id="back" class="back">z</p></div></body></html>"#,
        );
        let div = get(&styles, "box");
        // the left and right in shares; the top and bottom (a share of the width too) not read
        assert_eq!((div.margin, div.margin_share), ([0.0; 4], [0.0, 0.1, 0.0, 0.1]));
        assert_eq!(div.padding_share, [0.0, 0.0, 0.0, 0.025]);
        assert_eq!((div.indent, div.indent_share), (Some(0.0), -0.1));
        // the indent is inherited as a share; a margin in points has no share
        let inner = get(&styles, "in");
        assert_eq!(
            (inner.margin[3], inner.margin_share[3], inner.indent_share),
            (SIZE, 0.0, -0.1)
        );
        // a share made to hurt is kept within the width; a negative margin is taken, its sign kept (CSS 2.1 §8.3); an indent in points
        // has no share
        let huge = get(&styles, "huge");
        assert_eq!((huge.margin_share[1], huge.indent_share), (1.0, 1.0));
        let back = get(&styles, "back");
        assert_eq!(
            (back.margin_share[3], back.indent, back.indent_share),
            (-0.05, Some(SIZE), 0.0)
        );
        assert_eq!(
            (share("12.5%"), share("12.5"), share("x%"), share("1e40%")),
            (Some(0.125), None, None, None)
        );
    }

    /// `content` of strings: joined, their escapes read (a code of up to six hex digits and the space after it), quotes of
    /// either kind; `none`, a counter, an attribute or a quote word give nothing; an icon font's letters are left out.
    #[test]
    fn the_text_of_content_is_its_strings() {
        assert_eq!(content_text(r#""Table ""#).as_deref(), Some("Table "));
        assert_eq!(content_text(r#"'\2013\0020' "x""#).as_deref(), Some("\u{2013} x"));
        assert_eq!(content_text(r#""\00a0(""#).as_deref(), Some("\u{a0}("));
        assert_eq!(content_text(r#""\"""#).as_deref(), Some("\""));
        assert_eq!(content_text(r#""""#).as_deref(), Some(""));
        assert_eq!(content_text("none"), None);
        assert_eq!(content_text(r#""Table " counter(table) ".""#), None);
        assert_eq!(content_text("attr(data-label)"), None);
        assert_eq!(content_text("open-quote"), None);
        assert_eq!(content_text(r#""\f303""#).as_deref(), Some(""));
        assert_eq!(content_text(r#""unclosed"#), None);
    }

    /// The text `::before` and `::after` give an element is computed with its style, by the cascade's order; the element's own
    /// style is not touched by them, and a child does not take its parent's.
    #[test]
    fn before_and_after_give_their_text_to_the_element_they_are_of() {
        let css = r#"p.stage::before { content: "("; color: red } p.stage::after { content: ")" }
            .stage:before { content: "["; font-weight: bold; position: absolute } em::after { content: "!"; font-style: italic; font-weight: 400 }
            p::after { content: none }"#;
        let page =
            r#"<html><body><p id="s" class="stage">Exit<em id="e">now</em></p><p id="plain">Text</p></body></html>"#;
        let document = roxmltree::Document::parse(page).expect("parses");
        let cascade = Cascade::new(&[(Origin::Book, css)]);
        let mut styles: HashMap<String, Computed> = HashMap::new();
        let root = Computed::root();
        for node in document.descendants().filter(|n| n.is_element()) {
            let parent = node
                .parent_element()
                .and_then(|p| p.attribute("id"))
                .and_then(|id| styles.get(id))
                .cloned();
            let computed = cascade.compute(node, parent.as_ref().unwrap_or(&root));
            if let Some(id) = node.attribute("id") {
                styles.insert(id.to_string(), computed);
            }
        }
        // the more specific `p.stage::before` wins over `.stage:before`; `p::after: none` loses to `p.stage::after`
        let text = |g: &Option<Generated>| g.as_ref().map(|g| g.text.clone());
        assert_eq!(text(&get(&styles, "s").before).as_deref(), Some("("));
        assert_eq!(text(&get(&styles, "s").after).as_deref(), Some(")"));
        // bold and italic each from the rule that wins it (`.stage:before` gives the bold, `p.stage::before` none); the colour not
        let look = |g: &Option<Generated>| g.as_ref().map(|g| (g.bold, g.italic));
        assert_eq!(look(&get(&styles, "s").before), Some((Some(true), None)));
        assert_eq!(look(&get(&styles, "s").after), Some((None, None)));
        assert_eq!(look(&get(&styles, "e").after), Some((Some(false), Some(true))));
        // out of the flow by the rule that wins it (`position: absolute` of `.stage:before`), or not
        let floats = |g: &Option<Generated>| g.as_ref().map(|g| g.floats);
        assert_eq!(floats(&get(&styles, "s").before), Some(true));
        assert_eq!(floats(&get(&styles, "e").after), Some(false));
        assert_eq!(get(&styles, "s").colour, None);
        assert_eq!(get(&styles, "e").before, None);
        assert_eq!(text(&get(&styles, "e").after).as_deref(), Some("!"));
        assert_eq!(get(&styles, "plain").after, None);
    }
}
