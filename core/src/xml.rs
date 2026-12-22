//! What the document formats (docx, pptx, xlsx) share in reading XML: parsing with limits, and finding things by their local
//! name (the namespace is not looked at: the prefixes differ from file to file, and the names do not).

use roxmltree::ParsingOptions;
pub use roxmltree::{Document, Node};

use crate::decode::DecodeError;

/// Parses `text`: DTDs are refused (so entities cannot multiply), the number of nodes is limited, and the parser has a limit
/// of depth of its own.
pub fn parse(text: &str) -> Result<Document<'_>, DecodeError> {
    Document::parse_with_options(
        text,
        ParsingOptions {
            allow_dtd: false,
            nodes_limit: 3_000_000,
            ..ParsingOptions::default()
        },
    )
    .map_err(|e| DecodeError::Unreadable(format!("the XML is damaged ({e})")))
}

/// Elements open deeper than this are not mended: a file made of open tags would make each closing tag look far up (and the parser
/// has a limit of depth of its own, far below).
const MAX_MENDED_DEPTH: usize = 1024;

/// The elements of HTML that never have content (`<br>`, `<img ...>`): closed where they are, so the text after them is not put
/// inside them.
const EMPTY: &[&str] = &[
    "area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "param", "source", "track", "wbr",
];

/// How a text was parsed by [`parse_or_mend`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Parsed {
    /// As it is: it was XML.
    Whole,
    /// Mended (`mend`), its text all there: an element never closed inside it, a bare `&`...
    Mended,
    /// Mended, and its first element still open where the text ends: the file is cut short (a download stopped), the rest of it is
    /// not there to read.
    Cut,
}

/// Parses `text` as [`parse`] does; when that fails, parses it mended (`mend`), the mended text kept in `mended`, and says how. The
/// first error is the one given when the mended text fails too.
pub fn parse_or_mend<'t>(text: &'t str, mended: &'t mut Option<String>) -> Result<(Document<'t>, Parsed), DecodeError> {
    let first = match parse(text) {
        Ok(document) => return Ok((document, Parsed::Whole)),
        Err(e) => e,
    };
    let (text, cut) = match mend(text) {
        Some(m) => m,
        None => return Err(first),
    };
    let mended: &'t String = mended.insert(text);
    parse(mended)
        .map(|d| (d, if cut { Parsed::Cut } else { Parsed::Mended }))
        .map_err(|_| first)
}

/// `text`, XML that does not parse, made into XML that may, as other readers read such books (a converter's FB2 with a `<title>`
/// never closed, an EPUB with a bare `&`): a `&` that begins no reference the parser knows is `&amp;`, a `<` that begins no tag is `&lt;`; an attribute
/// with no quotes is quoted, one with no value given its name, one given twice kept once; a closing tag closes the elements opened
/// after the one it names, and one that names no open element is left out; HTML's empty elements (`EMPTY`) are closed where they
/// are; what is open at the end is closed, and said (`true`: the text is cut short). Comments, CDATA and processing instructions are
/// kept, a DOCTYPE left out. `None` when the
/// elements are open deeper than `MAX_MENDED_DEPTH`. Linear in the text, but for the walk up the open elements, which that bounds.
pub fn mend(text: &str) -> Option<(String, bool)> {
    let mut out = String::with_capacity(text.len() + text.len() / 16);
    let mut open: Vec<&str> = Vec::new();
    let mut rest = text;
    while let Some(at) = rest.find('<') {
        text_into(&rest[..at], &mut out);
        let after = &rest[at..];
        // kept as they are, to their end (or the end of the text)
        let kept = [("<!--", "-->"), ("<![CDATA[", "]]>"), ("<?", "?>")]
            .into_iter()
            .find(|(start, _)| after.starts_with(start));
        if let Some((start, end)) = kept {
            match after[start.len()..].find(end) {
                Some(e) => {
                    let e = start.len() + e + end.len();
                    out.push_str(&after[..e]);
                    rest = &after[e..];
                }
                None => rest = "",
            }
            continue;
        }
        if after.starts_with("<!") {
            // a DOCTYPE, with its subset in brackets when it has one (whose declarations have `>` of their own)
            let close = after.find('>').unwrap_or(after.len());
            rest = match after[..close].find('[') {
                Some(_) => after.find("]>").map_or("", |e| &after[e + 2..]),
                None => after.get(close + 1..).unwrap_or(""),
            };
            continue;
        }
        let closing = after.starts_with("</");
        let name_at = if closing { 2 } else { 1 };
        let name_len = name_length(&after[name_at..]);
        if name_len == 0 {
            out.push_str("&lt;");
            rest = &after[1..];
            continue;
        }
        let name = &after[name_at..name_at + name_len];
        let (attributes, self_closed, end) = tag_rest(&after[name_at + name_len..]);
        rest = &after[name_at + name_len + end..];
        if closing {
            if let Some(level) = open.iter().rposition(|o| *o == name) {
                for o in open.drain(level..).rev() {
                    out.push_str("</");
                    out.push_str(o);
                    out.push('>');
                }
            }
            continue;
        }
        out.push('<');
        out.push_str(name);
        let mut seen: Vec<&str> = Vec::new();
        for (attribute, value) in attributes {
            if seen.contains(&attribute) {
                continue;
            }
            seen.push(attribute);
            out.push(' ');
            out.push_str(attribute);
            out.push_str("=\"");
            text_into(&value.unwrap_or(attribute).replace('"', "&quot;"), &mut out);
            out.push('"');
        }
        if self_closed || EMPTY.contains(&name.to_ascii_lowercase().as_str()) {
            out.push_str("/>");
        } else {
            out.push('>');
            if open.len() >= MAX_MENDED_DEPTH {
                return None;
            }
            open.push(name);
        }
    }
    text_into(rest, &mut out);
    let cut = !open.is_empty();
    for o in open.into_iter().rev() {
        out.push_str("</");
        out.push_str(o);
        out.push('>');
    }
    Some((out, cut))
}

/// Text or an attribute's value put out with a `&` that begins no reference the parser knows (`&#...;`, `&amp;` and the four others)
/// as `&amp;`, and `<` as `&lt;`.
fn text_into(text: &str, out: &mut String) {
    let mut rest = text;
    while let Some(at) = rest.find(['&', '<']) {
        out.push_str(&rest[..at]);
        let after = &rest[at..];
        if let Some(stripped) = after.strip_prefix('<') {
            out.push_str("&lt;");
            rest = stripped;
            continue;
        }
        let reference = after[1..]
            .char_indices()
            .take(32)
            .find(|&(_, c)| !(c.is_alphanumeric() || c == '#' || c == '_' || c == '-' || c == '.'))
            .filter(|&(i, c)| c == ';' && i > 0)
            .map(|(i, _)| i + 2)
            // the parser takes no DTD, so a name it does not know is an error: such a reference is shown as it is written
            .filter(|&end| {
                after[1..].starts_with('#') || matches!(&after[1..end - 1], "amp" | "lt" | "gt" | "quot" | "apos")
            });
        match reference {
            Some(end) => {
                out.push_str(&after[..end]);
                rest = &after[end..];
            }
            None => {
                out.push_str("&amp;");
                rest = &after[1..];
            }
        }
    }
    out.push_str(rest);
}

/// The length of the name at the start of `text` (letters, digits, `_`, `-`, `.`, `:`; not a digit, `-` or `.` first).
fn name_length(text: &str) -> usize {
    let mut length = 0;
    for (i, c) in text.char_indices() {
        let fits = c.is_alphabetic() || c == '_' || c == ':' || (i > 0 && (c.is_ascii_digit() || c == '-' || c == '.'));
        if !fits {
            break;
        }
        length = i + c.len_utf8();
    }
    length
}

/// The attributes of a tag from after its name, whether it ends in `/>`, and where it ends (after its `>`, or at the end of the text).
fn tag_rest(text: &str) -> (Vec<(&str, Option<&str>)>, bool, usize) {
    let mut attributes = Vec::new();
    let mut at = 0;
    let bytes = text.as_bytes();
    loop {
        while at < bytes.len()
            && (bytes[at].is_ascii_whitespace() || bytes[at] == b'/' && bytes.get(at + 1) != Some(&b'>'))
        {
            at += 1;
        }
        match bytes.get(at) {
            None => return (attributes, false, text.len()),
            Some(b'>') => return (attributes, false, at + 1),
            Some(b'/') => return (attributes, true, at + 2),
            Some(_) => {}
        }
        let length = name_length(&text[at..]);
        if length == 0 {
            // a character no name has: passed over
            at += text[at..].chars().next().map_or(1, char::len_utf8);
            continue;
        }
        let name = &text[at..at + length];
        at += length;
        while at < bytes.len() && bytes[at].is_ascii_whitespace() {
            at += 1;
        }
        if bytes.get(at) != Some(&b'=') {
            attributes.push((name, None));
            continue;
        }
        at += 1;
        while at < bytes.len() && bytes[at].is_ascii_whitespace() {
            at += 1;
        }
        let value = match bytes.get(at) {
            Some(&quote @ (b'"' | b'\'')) => {
                let start = at + 1;
                let end = text[start..].find(char::from(quote)).map_or(text.len(), |e| start + e);
                at = (end + 1).min(text.len());
                &text[start..end]
            }
            _ => {
                let start = at;
                while at < bytes.len() && !bytes[at].is_ascii_whitespace() && bytes[at] != b'>' {
                    at += 1;
                }
                &text[start..at]
            }
        };
        attributes.push((name, Some(value)));
    }
}

/// `text` made safe to put in XML or SVG markup: control characters out, markup characters as entities.
pub fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars().filter(|c| !c.is_control()) {
        match c {
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '&' => out.push_str("&amp;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            c => out.push(c),
        }
    }
    out
}

/// The first child element with this local name.
pub fn child<'a, 'i>(node: Node<'a, 'i>, name: &str) -> Option<Node<'a, 'i>> {
    node.children().find(|c| c.is_element() && c.tag_name().name() == name)
}

/// The child elements with this local name.
pub fn children<'a, 'i>(node: Node<'a, 'i>, name: &'a str) -> impl Iterator<Item = Node<'a, 'i>> {
    node.children()
        .filter(move |c| c.is_element() && c.tag_name().name() == name)
}

/// The first descendant element with this local name.
pub fn descendant<'a, 'i>(node: Node<'a, 'i>, name: &str) -> Option<Node<'a, 'i>> {
    node.descendants()
        .find(|c| c.is_element() && c.tag_name().name() == name)
}

/// The value of an attribute by its local name (`w:val` is `val`).
pub fn attr<'a>(node: Node<'a, '_>, name: &str) -> Option<&'a str> {
    node.attributes().find(|a| a.name() == name).map(|a| a.value())
}

/// The path of a part named by `target` in a relationship of the part at `from` (a path in the archive): relative to the
/// folder of `from`, or from the root when it starts with a slash; `..` and `.` are resolved and cannot climb out.
pub fn resolve(from: &str, target: &str) -> String {
    let joined = if let Some(absolute) = target.strip_prefix('/') {
        absolute.to_string()
    } else {
        let folder = from.rsplit_once('/').map_or("", |(folder, _)| folder);
        format!("{folder}/{target}")
    };
    let mut parts: Vec<&str> = Vec::new();
    for part in joined.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            p => parts.push(p),
        }
    }
    parts.join("/")
}

/// The relationships of a part: id -> (type, target path in the archive), read from the `_rels` file beside it.
pub fn relationships(
    archive: &crate::archive::Archive<'_>,
    part: &str,
) -> std::collections::HashMap<String, (String, String)> {
    let (folder, name) = part.rsplit_once('/').unwrap_or(("", part));
    let rels_path = format!("{folder}/_rels/{name}.rels");
    let mut out = std::collections::HashMap::new();
    let Ok(bytes) = archive.read(&rels_path, 16 * 1024 * 1024) else {
        return out;
    };
    let text = String::from_utf8_lossy(&bytes);
    let Ok(xml) = parse(&text) else {
        return out;
    };
    for r in xml.root_element().children().filter(|c| c.is_element()) {
        if let (Some(id), Some(target)) = (attr(r, "Id"), attr(r, "Target"))
            && attr(r, "TargetMode") != Some("External")
        {
            out.insert(
                id.to_string(),
                (attr(r, "Type").unwrap_or("").to_string(), resolve(part, target)),
            );
        }
    }
    out
}

/// The relationships of a part that lead out of the package (`TargetMode="External"`: a hyperlink's address): id -> target, as written.
pub fn external_relationships(
    archive: &crate::archive::Archive<'_>,
    part: &str,
) -> std::collections::HashMap<String, String> {
    let (folder, name) = part.rsplit_once('/').unwrap_or(("", part));
    let rels_path = format!("{folder}/_rels/{name}.rels");
    let mut out = std::collections::HashMap::new();
    let Ok(bytes) = archive.read(&rels_path, 16 * 1024 * 1024) else {
        return out;
    };
    let text = String::from_utf8_lossy(&bytes);
    let Ok(xml) = parse(&text) else {
        return out;
    };
    for r in xml.root_element().children().filter(|c| c.is_element()) {
        if let (Some(id), Some(target)) = (attr(r, "Id"), attr(r, "Target"))
            && attr(r, "TargetMode") == Some("External")
        {
            out.insert(id.to_string(), target.trim().to_string());
        }
    }
    out
}

#[cfg(test)]
#[allow(clippy::expect_used)] // a test that cannot make its fixture should stop at once
mod tests {
    use super::*;

    #[test]
    fn xml_that_does_not_parse_is_mended_as_other_readers_read_it() {
        let mended = |text: &str| mend(text).expect("mended").0;
        // a title never closed (a converter's FB2): closed by its section's closing tag, the next section beside it
        assert_eq!(
            mended("<b><section><title><p>T</p></section><section><p>x</p></section></b>"),
            "<b><section><title><p>T</p></title></section><section><p>x</p></section></b>"
        );
        // a bare `&`, a name the parser does not know, a `<` that begins no tag; references it knows kept
        assert_eq!(
            mended("<p>R&D &nbsp; 1 < 2 &amp; &#233; &#x41;</p>"),
            "<p>R&amp;D &amp;nbsp; 1 &lt; 2 &amp; &#233; &#x41;</p>"
        );
        // a closing tag of nothing open left out; what is open at the end closed
        assert_eq!(mended("<a><b>x</c></b>y"), "<a><b>x</b>y</a>");
        // attributes: no quotes, no value, given twice, `&` and `<` in a value
        assert_eq!(
            mended(r#"<a href=x.html?a=1&b=2 hidden id='i' id="j" title="1<2">t</a>"#),
            r#"<a href="x.html?a=1&amp;b=2" hidden="hidden" id="i" title="1&lt;2">t</a>"#
        );
        // HTML's empty elements closed where they are, a tag closed by `/>` kept so
        assert_eq!(
            mended("<p>a<br>b<img src='c'><empty-line/>d</p>"),
            r#"<p>a<br/>b<img src="c"/><empty-line/>d</p>"#
        );
        // comments, CDATA and processing instructions kept, a DOCTYPE left out
        assert_eq!(
            mended("<?xml version='1.0'?><!DOCTYPE x><r><!-- c & d --><![CDATA[<&>]]>&</r>"),
            "<?xml version='1.0'?><r><!-- c & d --><![CDATA[<&>]]>&amp;</r>"
        );
        // a DOCTYPE in the middle of a page, with a subset that declares an entity reading a file: left out whole, the reference shown
        // as it is written
        assert_eq!(
            mended(
                "<body><!DOCTYPE foo [ <!ELEMENT foo ANY > <!ENTITY xxe SYSTEM \"file:///etc/hosts\" >]><foo>&xxe;</foo></body>"
            ),
            "<body><foo>&amp;xxe;</foo></body>"
        );
        // what is mended parses
        let text = "<FictionBook><body><section><title><p>T</p></section><p>R&D</p></body></FictionBook>";
        assert!(parse(text).is_err());
        let mut kept = None;
        let (document, how) = parse_or_mend(text, &mut kept).expect("mended and parsed");
        assert_eq!(how, Parsed::Mended);
        assert_eq!(document.descendants().filter(|n| n.has_tag_name("section")).count(), 1);
        assert!(document.descendants().any(|n| n.text() == Some("R&D")));
        // a text cut short: said so; one whose elements are all closed in the end is not
        assert_eq!(mend("<a><b>x</b>y").map(|m| m.1), Some(true));
        assert_eq!(mend("<a>x</c></a>").map(|m| m.1), Some(false));
        let mut kept = None;
        assert_eq!(
            parse_or_mend("<a><p>cut", &mut kept).map(|(_, how)| how).ok(),
            Some(Parsed::Cut)
        );
        let mut kept = None;
        assert_eq!(
            parse_or_mend("<a>whole</a>", &mut kept).map(|(_, how)| how).ok(),
            Some(Parsed::Whole)
        );
        // elements open deeper than the bound are not mended
        assert!(mend(&"<a>".repeat(MAX_MENDED_DEPTH + 1)).is_none());
        assert!(mend(&"<a>".repeat(MAX_MENDED_DEPTH)).is_some());
    }

    #[test]
    fn markup_characters_become_entities_and_control_characters_go() {
        assert_eq!(escape("a<b>&\"'\u{7}"), "a&lt;b&gt;&amp;&quot;&apos;");
    }

    #[test]
    fn targets_are_resolved_against_the_part_and_cannot_climb_out_of_the_archive() {
        assert_eq!(resolve("word/document.xml", "media/a.png"), "word/media/a.png");
        assert_eq!(resolve("ppt/slides/slide1.xml", "../media/a.png"), "ppt/media/a.png");
        assert_eq!(resolve("ppt/slides/slide1.xml", "/ppt/media/a.png"), "ppt/media/a.png");
        assert_eq!(resolve("a/b.xml", "../../../x"), "x");
        assert_eq!(resolve("top.xml", "x.xml"), "x.xml");
    }

    #[test]
    fn local_names_are_found_whatever_the_prefix() {
        let doc = parse(r#"<p:a xmlns:p="u" xmlns:q="v"><q:b q:val="1"/><p:b/></p:a>"#).expect("parses");
        let root = doc.root_element();
        assert_eq!(attr(child(root, "b").expect("b"), "val"), Some("1"));
        assert_eq!(children(root, "b").count(), 2);
        assert!(descendant(root, "c").is_none());
        assert!(parse("<!DOCTYPE d [<!ENTITY a 'x'>]><d>&a;</d>").is_err());
    }
}
