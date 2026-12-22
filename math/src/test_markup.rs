//! For tests: a formula written as markup sent to a [`Reader`] as events, by a parser just big enough for the tests' own
//! markup (elements, attributes in double quotes, text, `<x/>`, `&lt;`/`&gt;`/`&amp;`; an `h:` prefix means another namespace).

use crate::read::{Math, ReadError, Reader};

/// Reads `markup` (one `math` element) into a tree.
pub fn read(markup: &str) -> Result<Math, ReadError> {
    let mut reader = Reader::new();
    send(&mut reader, markup)?;
    reader.finish()
}

/// Sends the events of `markup` to `reader`.
pub fn send(reader: &mut Reader, markup: &str) -> Result<(), ReadError> {
    let mut rest = markup;
    while !rest.is_empty() {
        if let Some(tag) = rest.strip_prefix('<') {
            let end = tag.find('>').expect("an unclosed tag");
            let inner = &tag[..end];
            rest = &tag[end + 1..];
            if let Some(_name) = inner.strip_prefix('/') {
                reader.end()?;
                continue;
            }
            let empty = inner.ends_with('/');
            let inner = inner.trim_end_matches('/');
            let (name, attrs) = inner.split_once(' ').unwrap_or((inner, ""));
            let (name, mathml) = match name.strip_prefix("h:") {
                Some(name) => (name, false),
                None => (name, true),
            };
            reader.start(name, mathml, attributes(attrs))?;
            if empty {
                reader.end()?;
            }
        } else {
            let end = rest.find('<').unwrap_or(rest.len());
            let text = rest[..end]
                .replace("&lt;", "<")
                .replace("&gt;", ">")
                .replace("&amp;", "&");
            reader.text(&text)?;
            rest = &rest[end..];
        }
    }
    Ok(())
}

fn attributes(text: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut rest = text.trim();
    while let Some((name, after)) = rest.split_once("=\"") {
        let (value, after) = after.split_once('"').expect("an unclosed value");
        out.push((name.trim().to_owned(), value.to_owned()));
        rest = after.trim();
    }
    out
}
