//! A style sheet's text: comments, `@media`, `@import`, `@namespace` and nesting flattened, `var()` and `calc()`.

#[allow(unused_imports)]
use super::*;

/// `css` with its comments out (not those inside a string).
pub(super) fn without_comments(css: &str) -> String {
    let bytes = css.as_bytes();
    let mut out = String::with_capacity(css.len());
    let (mut i, mut from) = (0, 0);
    let mut quote: Option<u8> = None;
    while i < bytes.len() {
        let b = bytes[i];
        match quote {
            Some(_) if b == b'\\' => i += 1,
            Some(q) if b == q => quote = None,
            Some(_) => {}
            None if b == b'"' || b == b'\'' => quote = Some(b),
            None if b == b'/' && bytes.get(i + 1) == Some(&b'*') => {
                out.push_str(&css[from..i]);
                let end = css[i + 2..].find("*/").map_or(bytes.len(), |e| i + 2 + e + 2);
                out.push(' ');
                i = end;
                from = end;
                continue;
            }
            None => {}
        }
        i += 1;
    }
    out.push_str(&css[from.min(css.len())..]);
    out
}

/// The first of `stops` at `from` or after it outside strings and parentheses, and where; `None` at the end of the text.
pub(super) fn next_stop(text: &str, from: usize, stops: &[u8]) -> Option<(usize, u8)> {
    let bytes = text.as_bytes();
    let (mut quote, mut parens) = (None::<u8>, 0usize);
    let mut i = from;
    while i < bytes.len() {
        let b = bytes[i];
        match quote {
            Some(_) if b == b'\\' => i += 1,
            Some(q) if b == q => quote = None,
            Some(_) => {}
            None => match b {
                b'"' | b'\'' => quote = Some(b),
                b'(' => parens += 1,
                b')' => parens = parens.saturating_sub(1),
                _ if parens == 0 && stops.contains(&b) => return Some((i, b)),
                _ => {}
            },
        }
        i += 1;
    }
    None
}

/// Where the block that opens at `open` (a `{`) closes: its `}`, or the end of the text for one left open.
pub(super) fn block_end(text: &str, open: usize) -> usize {
    let mut depth = 0usize;
    let mut at = open;
    while let Some((i, b)) = next_stop(text, at, b"{}") {
        if b == b'{' {
            depth += 1;
        } else {
            depth = depth.saturating_sub(1);
            if depth == 0 {
                return i;
            }
        }
        at = i + 1;
    }
    text.len()
}

/// Whether an `@media` rule's list of media (`screen`, `print`, `screen and (min-width: 30em)`, `not print`, `amzn-kf8`) is for a
/// reader's screen: `all`, `screen` or features alone; not `print`, `speech` or Kindle's own. Features are taken as met.
pub(super) fn media_applies(list: &str) -> bool {
    let list = list.trim().to_ascii_lowercase();
    if list.is_empty() {
        return true;
    }
    list.split(',').any(|query| {
        let query = query.trim();
        let (negated, query) = match query.strip_prefix("not ") {
            Some(rest) => (true, rest.trim_start()),
            None => (false, query.strip_prefix("only ").unwrap_or(query).trim_start()),
        };
        let kind = if query.starts_with('(') {
            "all"
        } else {
            query.split_whitespace().next().unwrap_or("all")
        };
        let ours = matches!(kind, "all" | "screen");
        ours != negated
    })
}

/// The file an `@import` names (`url("a.css")`, `"a.css"`), when it is one of the book's (not on the network).
pub(super) fn import_of(prelude: &str) -> Option<String> {
    let rest = prelude.trim();
    let named = if let Some(inside) = rest.strip_prefix("url(") {
        inside.split(')').next().unwrap_or("")
    } else {
        rest.split_whitespace().next().unwrap_or("")
    };
    let named = named.trim().trim_matches(['"', '\'']);
    (!named.is_empty() && !named.contains("://") && !named.starts_with("data:")).then(|| named.to_string())
}

/// A sheet with its at-rules dealt with (`Flat`).
pub(crate) fn flatten(css: &str) -> Flat {
    let text = without_comments(css);
    let mut out = Flat::default();
    flatten_into(&text, &mut out, 0);
    if out.text.contains("var(") {
        out.text = with_vars(&out.text);
    }
    out
}

/// The most custom properties of a sheet taken, and how deep one may name another.
pub(super) const MAX_VARS: usize = 1000;
pub(super) const MAX_VAR_DEPTH: usize = 8;

/// `text` (a flattened sheet) with each `var(--name)` written as the value the sheet gives `--name` (its last declaration, of any
/// rule), else its fallback (`var(--name, 1)`); one with neither is left as it is, a value not read. CSS Custom Properties 1 has them
/// inherited and cascaded like any property; the books of the set declare each once, on `:root` (OpenStax's
/// `--content-text-scale: 1`), so a sheet's own declarations are taken for all its elements.
pub(super) fn with_vars(text: &str) -> String {
    let mut vars: HashMap<String, String> = HashMap::new();
    let mut from = 0;
    while let Some(at) = text[from..].find("--") {
        let start = from + at;
        from = start + 2;
        // a declaration starts after `{` or `;` (and white space)
        let before = text[..start].trim_end();
        if !(before.ends_with('{') || before.ends_with(';')) {
            continue;
        }
        let name_end = text[start + 2..]
            .find(|c: char| !(c.is_alphanumeric() || c == '-' || c == '_'))
            .map_or(text.len(), |e| start + 2 + e);
        let rest = text[name_end..].trim_start();
        let Some(value) = rest.strip_prefix(':') else {
            continue;
        };
        let end = value.find([';', '}']).unwrap_or(value.len());
        if vars.len() < MAX_VARS {
            vars.insert(text[start..name_end].to_string(), value[..end].trim().to_string());
        }
    }
    let mut out = text.to_string();
    for _ in 0..MAX_VAR_DEPTH {
        if !out.contains("var(") {
            break;
        }
        out = substitute_vars(&out, &vars);
    }
    out
}

/// One pass of `with_vars`: each `var(...)` whose name is known or that has a fallback written as its value.
pub(super) fn substitute_vars(text: &str, vars: &HashMap<String, String>) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find("var(") {
        out.push_str(&rest[..at]);
        let inside = &rest[at + 4..];
        // the closing `)`, parentheses inside (a fallback with `calc()`) counted
        let mut depth = 0usize;
        let close = inside.char_indices().find_map(|(i, c)| match c {
            '(' => {
                depth += 1;
                None
            }
            ')' if depth == 0 => Some(i),
            ')' => {
                depth -= 1;
                None
            }
            _ => None,
        });
        let Some(close) = close else {
            out.push_str(&rest[at..]);
            return out;
        };
        let argument = &inside[..close];
        let (name, fallback) = match argument.split_once(',') {
            Some((name, fallback)) => (name.trim(), Some(fallback.trim())),
            None => (argument.trim(), None),
        };
        match vars.get(name).map(String::as_str).or(fallback) {
            Some(value) => out.push_str(value),
            None => out.push_str(&rest[at..at + 4 + close + 1]),
        }
        rest = &inside[close + 1..];
    }
    out.push_str(rest);
    out
}

/// The value of a `calc(...)` (CSS Values 3 §10): numbers and dimensions with `+`, `-`, `*`, `/` and parentheses, each dimension
/// (`1.7rem`, `2px`, `50%`) made points by `term`; `Some((value, true))` for a dimension, `Some((value, false))` for a number;
/// `None` for what it cannot read (a unit `term` does not know, a dimension times a dimension, a division by none).
pub(crate) fn calc(value: &str, term: &dyn Fn(&str) -> Option<f32>) -> Option<(f32, bool)> {
    let inside = value.trim().strip_prefix("calc(")?.strip_suffix(')')?;
    let tokens: Vec<char> = inside.chars().collect();
    let mut at = 0;
    let result = calc_sum(&tokens, &mut at, term, 0)?;
    while at < tokens.len() && tokens[at].is_whitespace() {
        at += 1;
    }
    (at == tokens.len() && result.0.is_finite()).then_some(result)
}

/// How deep parentheses inside a `calc()` are read.
pub(super) const MAX_CALC_DEPTH: usize = 16;

pub(super) fn calc_sum(
    t: &[char],
    at: &mut usize,
    term: &dyn Fn(&str) -> Option<f32>,
    depth: usize,
) -> Option<(f32, bool)> {
    let mut left = calc_product(t, at, term, depth)?;
    loop {
        let save = *at;
        skip_space(t, at);
        match t.get(*at) {
            Some(&op @ ('+' | '-')) => {
                *at += 1;
                let right = calc_product(t, at, term, depth)?;
                if left.1 != right.1 {
                    return None;
                }
                left.0 += if op == '+' { right.0 } else { -right.0 };
            }
            _ => {
                *at = save;
                return Some(left);
            }
        }
    }
}

pub(super) fn calc_product(
    t: &[char],
    at: &mut usize,
    term: &dyn Fn(&str) -> Option<f32>,
    depth: usize,
) -> Option<(f32, bool)> {
    let mut left = calc_factor(t, at, term, depth)?;
    loop {
        let save = *at;
        skip_space(t, at);
        match t.get(*at) {
            Some(&op @ ('*' | '/')) => {
                *at += 1;
                let right = calc_factor(t, at, term, depth)?;
                left = match (op, left.1, right.1) {
                    ('*', true, true) => return None,
                    ('*', _, _) => (left.0 * right.0, left.1 || right.1),
                    (_, _, true) => return None,
                    _ if right.0 == 0.0 => return None,
                    _ => (left.0 / right.0, left.1),
                };
            }
            _ => {
                *at = save;
                return Some(left);
            }
        }
    }
}

pub(super) fn calc_factor(
    t: &[char],
    at: &mut usize,
    term: &dyn Fn(&str) -> Option<f32>,
    depth: usize,
) -> Option<(f32, bool)> {
    skip_space(t, at);
    if depth > MAX_CALC_DEPTH {
        return None;
    }
    // a nested `calc(` is a parenthesis
    if t[*at..].starts_with(&['c', 'a', 'l', 'c', '(']) {
        *at += 4;
    }
    if t.get(*at) == Some(&'(') {
        *at += 1;
        let inner = calc_sum(t, at, term, depth + 1)?;
        skip_space(t, at);
        if t.get(*at) != Some(&')') {
            return None;
        }
        *at += 1;
        return Some(inner);
    }
    let start = *at;
    if matches!(t.get(*at), Some('-' | '+')) {
        *at += 1;
    }
    while *at < t.len() && (t[*at].is_ascii_digit() || t[*at] == '.') {
        *at += 1;
    }
    if *at == start {
        return None;
    }
    let number_end = *at;
    while *at < t.len() && (t[*at].is_ascii_alphabetic() || t[*at] == '%') {
        *at += 1;
    }
    let token: String = t[start..*at].iter().collect();
    if *at == number_end {
        token.parse::<f32>().ok().map(|n| (n, false))
    } else {
        term(&token).map(|p| (p, true))
    }
}

pub(super) fn skip_space(t: &[char], at: &mut usize) {
    while *at < t.len() && t[*at].is_whitespace() {
        *at += 1;
    }
}

pub(super) fn flatten_into(text: &str, out: &mut Flat, nesting: usize) {
    let mut i = 0;
    while i < text.len() {
        let rest = &text[i..];
        let skipped = rest.len() - rest.trim_start().len();
        i += skipped;
        if i >= text.len() {
            break;
        }
        if text[i..].starts_with('@') {
            let name: String = text[i + 1..]
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '-')
                .collect::<String>()
                .to_ascii_lowercase();
            let prelude_from = i + 1 + name.len();
            match next_stop(text, prelude_from, b";{") {
                Some((at, b';')) => {
                    if name == "import" && nesting == 0 {
                        out.imports.extend(import_of(&text[prelude_from..at]));
                    }
                    // `@namespace` before every rule of the sheet (after `@charset` and `@import`), else not taken (§3.1)
                    if name == "namespace" && nesting == 0 && !out.ruled {
                        if let Some((prefix, uri)) = namespace_of(&text[prelude_from..at]) {
                            out.namespaces.declare(prefix, uri);
                        }
                    } else if !matches!(name.as_str(), "import" | "charset") {
                        out.ruled = true;
                    }
                    i = at + 1;
                }
                Some((open, _)) => {
                    let close = block_end(text, open);
                    let body = &text[open + 1..close.min(text.len())];
                    let prelude = &text[prelude_from..open];
                    out.ruled = true;
                    match name.as_str() {
                        "media" if nesting < MAX_NESTING && media_applies(prelude) => {
                            flatten_into(body, out, nesting + 1)
                        }
                        "supports" if nesting < MAX_NESTING => flatten_into(body, out, nesting + 1),
                        "font-face" => out.fonts.push(body.trim().to_string()),
                        _ => {}
                    }
                    i = close + 1;
                }
                None => break,
            }
            continue;
        }
        // a rule: its selectors and its block
        let Some((open, b)) = next_stop(text, i, b"{}") else {
            break;
        };
        if b == b'}' {
            // a stray `}`
            i = open + 1;
            continue;
        }
        let close = block_end(text, open);
        out.ruled = true;
        // a rule whose selectors name a prefix the sheet has not declared is dropped whole (Selectors 4 §6.4, §3.9)
        if let Some(selectors) = qualify_list(&text[i..open], &out.namespaces) {
            out.text.push_str(&selectors);
            out.text.push_str(&text[open..close.min(text.len())]);
            out.text.push_str("}\n");
        }
        i = close + 1;
    }
}

/// The prefix (`None` for the default namespace) and the namespace name an `@namespace` declares (`epub "http://..."`,
/// `url(http://...)`, `x url("...")`); `None` for one that is not well formed.
pub(super) fn namespace_of(prelude: &str) -> Option<(Option<String>, String)> {
    let prelude = prelude.trim();
    let starts_name =
        |s: &str| s.starts_with(['"', '\'']) || s.get(..4).is_some_and(|u| u.eq_ignore_ascii_case("url("));
    let (prefix, rest) = if starts_name(prelude) {
        (None, prelude)
    } else {
        let end = prelude.find(char::is_whitespace)?;
        let prefix = &prelude[..end];
        if !is_ident(prefix) {
            return None;
        }
        (Some(prefix.to_string()), prelude[end..].trim_start())
    };
    let name = if let Some(quote) = rest.chars().next().filter(|c| *c == '"' || *c == '\'') {
        let inner = &rest[1..];
        let end = inner.find(quote)?;
        if !inner[end + 1..].trim().is_empty() {
            return None;
        }
        &inner[..end]
    } else {
        let inner = rest.get(4..)?.strip_suffix(')')?.trim();
        inner.trim_matches(['"', '\''])
    };
    Some((prefix, name.to_string()))
}

/// Whether `text` is a CSS identifier as a prefix or a name is written (letters, digits, `-`, `_`, not starting with a digit).
pub(super) fn is_ident(text: &str) -> bool {
    let rest = text.strip_prefix('-').unwrap_or(text);
    rest.chars()
        .next()
        .is_some_and(|c| c.is_alphabetic() || c == '_' || !c.is_ascii())
        && text
            .chars()
            .all(|c| c.is_alphanumeric() || c == '-' || c == '_' || !c.is_ascii())
}
