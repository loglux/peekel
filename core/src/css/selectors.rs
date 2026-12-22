//! Selectors: their namespaces, `:not()`, the structural pseudo-classes and attributes written in `simplecss`'s terms, and an
//! element of the book matched against them (`Visited`).

#[allow(unused_imports)]
use super::*;

impl Namespaces {
    pub(super) fn declare(&mut self, prefix: Option<String>, uri: String) {
        match prefix {
            None => self.default = Some(uri),
            Some(prefix) => {
                if let Some(known) = self.prefixes.iter_mut().find(|(p, _)| *p == prefix) {
                    known.1 = uri;
                } else if self.prefixes.len() < MAX_NAMESPACES {
                    self.prefixes.push((prefix, uri));
                }
            }
        }
    }

    /// The namespace name of a prefix as a selector writes it; `None` for one undeclared.
    pub(super) fn of(&self, prefix: &str) -> Option<&str> {
        self.prefixes
            .iter()
            .find(|(p, _)| p == prefix)
            .map(|(_, uri)| uri.as_str())
    }
}

/// A namespace name as written into a selector (`ATTRIBUTE_MARK`, `ELEMENT_MARK`): 16 hex digits of its FNV-1a hash.
pub(super) fn namespace_code(uri: &str) -> String {
    format!("{:016x}", fnv(uri))
}

pub(super) fn fnv(text: &str) -> u64 {
    text.bytes().fold(0xcbf2_9ce4_8422_2325, |hash, b| {
        (hash ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
    })
}

/// A rule's list of selectors with the sheet's namespaces written into each (`qualify`); `None` when one of them names a prefix the
/// sheet has not declared, which makes the whole list invalid. A sheet that declares none keeps its selectors as they are, but a
/// prefix in them is still undeclared.
pub(super) fn qualify_list(selectors: &str, namespaces: &Namespaces) -> Option<String> {
    let plain = !selectors.contains('|') && namespaces.default.is_none();
    if plain && !selectors.contains("not(") && !STRUCTURAL.iter().chain(&STRUCTURAL_NTH).any(|p| selectors.contains(p))
    {
        return Some(selectors.to_string());
    }
    let mut out = String::with_capacity(selectors.len() + 32);
    let mut from = 0;
    loop {
        let end = next_stop(selectors, from, b",").map_or(selectors.len(), |(at, _)| at);
        let one = &selectors[from..end];
        if !out.is_empty() {
            out.push(',');
        }
        if one.len() > MAX_SELECTOR {
            // dropped later as too long; its prefixes are not looked at
            out.push_str(one);
        } else if plain {
            out.push_str(&negations(&structural(one), namespaces));
        } else {
            out.push_str(&negations(&qualify(&structural(one), namespaces)?, namespaces));
        }
        if end >= selectors.len() {
            return Some(out);
        }
        from = end + 1;
    }
}

/// A selector with each `:not(X)` written as the attribute `simplecss` asks after (`NOT_MARK`), `X` a list of compound selectors it
/// reads (`:not(ul, ol)` is not `ul` and not `ol`; Selectors 4 §4.3), each with the sheet's namespaces written in. One that is not
/// (`:not(div p)`, `:not(:nth-child(2))`) is left as it was, and its rule is dropped (`supported`).
pub(super) fn negations(selector: &str, namespaces: &Namespaces) -> String {
    let chars: Vec<char> = selector.chars().collect();
    let mut out = String::with_capacity(selector.len() * 2);
    let (mut i, mut quote, mut brackets) = (0, None::<char>, 0usize);
    let opens = |at: usize| {
        chars.len() > at + 5
            && chars[at..at + 5]
                .iter()
                .collect::<String>()
                .eq_ignore_ascii_case(":not(")
    };
    while i < chars.len() {
        let c = chars[i];
        match quote {
            Some(q) => {
                if c == '\\' {
                    out.push(c);
                    i += 1;
                } else if c == q {
                    quote = None;
                }
            }
            None if c == '"' || c == '\'' => quote = Some(c),
            None if c == '[' => brackets += 1,
            None if c == ']' => brackets = brackets.saturating_sub(1),
            None if brackets == 0 && opens(i) => {
                if let Some((written, end)) = negation(&chars, i + 5, namespaces) {
                    out.push_str(&written);
                    i = end;
                    continue;
                }
            }
            None => {}
        }
        if let Some(&c) = chars.get(i) {
            out.push(c);
        }
        i += 1;
    }
    out
}

/// A selector with each structural pseudo-class `simplecss` does not read written as the attribute it asks after (`PC_MARK`),
/// inside a `:not()` too; outside strings and `[...]`.
pub(super) fn structural(selector: &str) -> String {
    let chars: Vec<char> = selector.chars().collect();
    let mut out = String::with_capacity(selector.len() * 2);
    let (mut i, mut quote, mut brackets) = (0, None::<char>, 0usize);
    while i < chars.len() {
        let c = chars[i];
        match quote {
            Some(q) => {
                if c == q {
                    quote = None;
                }
            }
            None if c == '"' || c == '\'' => quote = Some(c),
            None if c == '[' => brackets += 1,
            None if c == ']' => brackets = brackets.saturating_sub(1),
            // a pseudo-class, not a pseudo-element (`::`)
            None if brackets == 0 && c == ':' && chars.get(i + 1) != Some(&':') && (i == 0 || chars[i - 1] != ':') => {
                let name_end = (i + 1..chars.len())
                    .find(|&j| !(chars[j].is_ascii_alphanumeric() || chars[j] == '-'))
                    .unwrap_or(chars.len());
                let name: String = chars[i + 1..name_end].iter().collect::<String>().to_ascii_lowercase();
                let (written, end) = if STRUCTURAL.contains(&name.as_str()) {
                    (Some(name), name_end)
                } else if STRUCTURAL_NTH.contains(&name.as_str()) && chars.get(name_end) == Some(&'(') {
                    match (name_end..chars.len()).find(|&j| chars[j] == ')') {
                        Some(close) => {
                            let argument: String = chars[name_end + 1..close].iter().collect();
                            (
                                Some(format!("{name}({})", argument.trim().to_ascii_lowercase())),
                                close + 1,
                            )
                        }
                        None => (None, i + 1),
                    }
                } else {
                    (None, i + 1)
                };
                if let Some(written) = written {
                    out.push('[');
                    out.push_str(PC_MARK);
                    for byte in written.bytes() {
                        out.push_str(&format!("{byte:02x}"));
                    }
                    out.push(']');
                    i = end;
                    continue;
                }
            }
            None => {}
        }
        out.push(c);
        i += 1;
    }
    out
}

/// Whether the `an+b` of an `:nth-*()` (`odd`, `even`, `3`, `2n+1`, `-n+3`) takes the element at `index` (from 1); `None` for an
/// argument it cannot read (`of S` among them), which takes none.
pub(super) fn nth_takes(argument: &str, index: i64) -> Option<bool> {
    let text: String = argument.chars().filter(|c| !c.is_whitespace()).collect();
    let (a, b): (i64, i64) = match text.as_str() {
        "odd" => (2, 1),
        "even" => (2, 0),
        _ => match text.split_once('n') {
            None => (0, text.parse().ok()?),
            Some((a, b)) => {
                let a = match a {
                    "" | "+" => 1,
                    "-" => -1,
                    a => a.parse().ok()?,
                };
                let b = if b.is_empty() { 0 } else { b.parse().ok()? };
                (a, b)
            }
        },
    };
    Some(if a == 0 {
        index == b
    } else {
        // index = a*k + b for some k >= 0
        let k = index - b;
        k % a == 0 && k / a >= 0
    })
}

/// The argument of a `:not(` that starts at `from`, written as `NOT_MARK` attributes, and where it ends (after its `)`); `None` for
/// one `simplecss` could not read (a combinator in it, a pseudo-class it does not know) or that is not closed.
pub(super) fn negation(chars: &[char], from: usize, namespaces: &Namespaces) -> Option<(String, usize)> {
    let (mut depth, mut quote, mut close) = (0usize, None::<char>, None);
    for (at, &c) in chars.iter().enumerate().skip(from) {
        match quote {
            Some(q) if c == q => quote = None,
            Some(_) => {}
            None => match c {
                '"' | '\'' => quote = Some(c),
                '(' => depth += 1,
                ')' if depth == 0 => {
                    close = Some(at);
                    break;
                }
                ')' => depth -= 1,
                _ => {}
            },
        }
    }
    let close = close?;
    let argument: String = chars[from..close].iter().collect();
    let mut written = String::new();
    for item in argument.split(',') {
        let item = negations(item.trim(), namespaces);
        let bare = without_strings(&item);
        let combinator = bare.trim().contains([' ', '>', '+']) || bare.replace("~=", "").contains('~');
        if item.is_empty() || combinator || item.contains("::") || !supported(&item) {
            return None;
        }
        let item = if !item.contains('|') && namespaces.default.is_none() {
            item
        } else {
            qualify(&item, namespaces)?
        };
        written.push('[');
        written.push_str(NOT_MARK);
        for byte in item.bytes() {
            written.push_str(&format!("{byte:02x}"));
        }
        written.push(']');
    }
    Some((written, close + 1))
}

/// The selector a `NOT_MARK` attribute's name holds (`negation`).
pub(super) fn negated(code: &str) -> Option<String> {
    let bytes: Option<Vec<u8>> = (0..code.len())
        .step_by(2)
        .map(|at| code.get(at..at + 2).and_then(|pair| u8::from_str_radix(pair, 16).ok()))
        .collect();
    String::from_utf8(bytes?).ok()
}

/// One selector with its namespaces written in for `simplecss` (Selectors 4 §5.3, §6.4; CSS Namespaces 3 §3.3): an attribute `p|a`
/// as `[__peekelns_at_<code>_a]`, `*|a` as `__peekelns_at_any_a`, `|a` and `a` as `a` (an attribute with no namespace: the default
/// namespace is not for attributes); an element `p|E` or `p|*` as `E` or `*` with `[__peekelns_el_<code>]`, `*|E` as `E`, `|E` with
/// the code `none`, and a compound with no prefix of its own the sheet's default namespace, if it declares one. `None` for a prefix
/// that is not declared. Whitespace inside `[...]` is taken out (outside strings): `simplecss` reads none there.
pub(super) fn qualify(selector: &str, namespaces: &Namespaces) -> Option<String> {
    let chars: Vec<char> = selector.chars().collect();
    let mut out = String::with_capacity(selector.len() + 32);
    let mut i = 0;
    let ident_end = |from: usize| {
        let mut j = from;
        while j < chars.len()
            && (chars[j].is_alphanumeric() || chars[j] == '-' || chars[j] == '_' || !chars[j].is_ascii())
        {
            j += 1;
        }
        j
    };
    // a name or `*` at `from`, and where it ends
    let name_at = |from: usize| -> (String, usize) {
        if chars.get(from) == Some(&'*') {
            ("*".to_string(), from + 1)
        } else {
            let end = ident_end(from);
            (chars[from..end].iter().collect(), end)
        }
    };
    // a namespace prefix: `x|` not followed by `=` (which is the operator `|=`)
    let prefixed = |at: usize| chars.get(at) == Some(&'|') && chars.get(at + 1) != Some(&'=');
    let element_code = |prefix: &str| -> Option<Option<String>> {
        Some(match prefix {
            "*" => None,
            "" => Some("none".to_string()),
            p => {
                let uri = namespaces.of(p)?;
                Some(if uri.is_empty() {
                    "none".to_string()
                } else {
                    namespace_code(uri)
                })
            }
        })
    };
    let default = namespaces.default.as_deref().map(|uri| {
        if uri.is_empty() {
            "none".to_string()
        } else {
            namespace_code(uri)
        }
    });
    while i < chars.len() {
        // a compound: its type or universal part first, perhaps with a prefix
        while i < chars.len() && chars[i].is_whitespace() {
            out.push(chars[i]);
            i += 1;
        }
        if i >= chars.len() {
            break;
        }
        let compound = out.len();
        let (first, after) = name_at(i);
        let code = if prefixed(after) {
            let (name, end) = name_at(after + 1);
            if name.is_empty() {
                return None;
            }
            out.push_str(&name);
            i = end;
            element_code(&first)?
        } else if first.is_empty() && prefixed(i) {
            // `|E`: no namespace
            let (name, end) = name_at(i + 1);
            if name.is_empty() {
                return None;
            }
            out.push_str(&name);
            i = end;
            Some("none".to_string())
        } else {
            out.push_str(&first);
            i = after;
            default.clone()
        };
        // the rest of the compound, up to a combinator
        let (mut parens, mut quote) = (0usize, None::<char>);
        while i < chars.len() {
            let c = chars[i];
            if let Some(q) = quote {
                out.push(c);
                if c == '\\' && i + 1 < chars.len() {
                    out.push(chars[i + 1]);
                    i += 1;
                } else if c == q {
                    quote = None;
                }
                i += 1;
                continue;
            }
            match c {
                '"' | '\'' => quote = Some(c),
                '(' => parens += 1,
                ')' => parens = parens.saturating_sub(1),
                _ if parens > 0 => {}
                '[' => {
                    i = attribute(&chars, i, namespaces, &mut out)?;
                    continue;
                }
                '>' | '+' => break,
                '~' if chars.get(i + 1) != Some(&'=') => break,
                _ if c.is_whitespace() => break,
                _ => {}
            }
            out.push(c);
            i += 1;
        }
        // not to a compound left empty (a selector starting with a combinator stays as invalid as it was)
        if let Some(code) = code.filter(|_| out.len() > compound) {
            out.push('[');
            out.push_str(ELEMENT_MARK);
            out.push_str(&code);
            out.push(']');
        }
        // the combinator and the space round it
        while i < chars.len() && (chars[i].is_whitespace() || matches!(chars[i], '>' | '+' | '~')) {
            out.push(chars[i]);
            i += 1;
        }
    }
    Some(out)
}

/// The attribute selector that opens at `open` (a `[`) written into `out` with its namespace (`qualify`), and where it ends; `None`
/// for an undeclared prefix.
pub(super) fn attribute(chars: &[char], open: usize, namespaces: &Namespaces, out: &mut String) -> Option<usize> {
    let mut i = open + 1;
    let skip = |mut i: usize| {
        while i < chars.len() && chars[i].is_whitespace() {
            i += 1;
        }
        i
    };
    let ident_end = |from: usize| {
        let mut j = from;
        while j < chars.len()
            && (chars[j].is_alphanumeric() || chars[j] == '-' || chars[j] == '_' || !chars[j].is_ascii())
        {
            j += 1;
        }
        j
    };
    i = skip(i);
    let first_end = if chars.get(i) == Some(&'*') {
        i + 1
    } else {
        ident_end(i)
    };
    let first: String = chars[i..first_end].iter().collect();
    out.push('[');
    if chars.get(first_end) == Some(&'|') && chars.get(first_end + 1) != Some(&'=') {
        let name_end = ident_end(first_end + 1);
        let name: String = chars[first_end + 1..name_end].iter().collect();
        if name.is_empty() {
            return None;
        }
        match first.as_str() {
            "" => {}
            "*" => {
                out.push_str(ATTRIBUTE_MARK);
                out.push_str("any_");
            }
            prefix => {
                let uri = namespaces.of(prefix)?;
                if !uri.is_empty() {
                    out.push_str(ATTRIBUTE_MARK);
                    out.push_str(&namespace_code(uri));
                    out.push('_');
                }
            }
        }
        out.push_str(&name);
        i = name_end;
    } else {
        out.push_str(&first);
        i = first_end;
    }
    // the operator and the value, white space outside strings taken out
    let mut quote = None::<char>;
    while i < chars.len() {
        let c = chars[i];
        match quote {
            Some(q) => {
                out.push(c);
                if c == '\\' && i + 1 < chars.len() {
                    out.push(chars[i + 1]);
                    i += 1;
                } else if c == q {
                    quote = None;
                }
            }
            None => match c {
                '"' | '\'' => {
                    quote = Some(c);
                    out.push(c);
                }
                ']' => {
                    out.push(c);
                    return Some(i + 1);
                }
                _ if c.is_whitespace() => {}
                _ => out.push(c),
            },
        }
        i += 1;
    }
    Some(i)
}

/// An element as `simplecss` asks after it; every step to a parent or a sibling is counted against the part's bound (`MAX_STEPS`), so
/// that a selector made to try every way up a deep tree cannot take long.
#[derive(Clone, Copy)]
pub(super) struct Visited<'n, 'i, 's> {
    pub(super) node: Node<'n, 'i>,
    pub(super) steps: &'s Cell<u64>,
}

impl Visited<'_, '_, '_> {
    /// Whether the element is what a structural pseudo-class (`structural`, in lower case) says; each sibling looked at is a step
    /// (`MAX_STEPS`), so that a long list of siblings cannot make it long.
    fn structural_matches(&self, pseudo: &str) -> bool {
        let name = self.node.tag_name().name();
        let same = |n: &Node<'_, '_>| n.tag_name().name() == name;
        // the element siblings before and after, of any name or of its own, counted with a step each; `None` past the bound
        let count = |forward: bool, of_type: bool| -> Option<i64> {
            let mut n = 0i64;
            let mut at = if forward {
                self.node.next_sibling_element()
            } else {
                self.node.prev_sibling_element()
            };
            while let Some(sibling) = at {
                if !self.step() {
                    return None;
                }
                if !of_type || same(&sibling) {
                    n += 1;
                }
                at = if forward {
                    sibling.next_sibling_element()
                } else {
                    sibling.prev_sibling_element()
                };
            }
            Some(n)
        };
        let (base, argument) = match pseudo.split_once('(') {
            Some((base, rest)) => (base, rest.strip_suffix(')').unwrap_or(rest)),
            None => (pseudo, ""),
        };
        let index = |forward: bool, of_type: bool| count(forward, of_type).map(|n| n + 1);
        let yes = |n: Option<i64>, want: i64| n == Some(want);
        match base {
            "last-child" => yes(count(true, false), 0),
            "only-child" => yes(count(true, false), 0) && yes(count(false, false), 0),
            "first-of-type" => yes(count(false, true), 0),
            "last-of-type" => yes(count(true, true), 0),
            "only-of-type" => yes(count(false, true), 0) && yes(count(true, true), 0),
            "root" => self.node.parent_element().is_none(),
            // no element in it and no text but white space (Selectors 4 §13.2)
            "empty" => !self
                .node
                .children()
                .any(|c| c.is_element() || c.is_text() && c.text().is_some_and(|t| !t.trim().is_empty())),
            "nth-child" => index(false, false)
                .and_then(|i| nth_takes(argument, i))
                .unwrap_or(false),
            "nth-last-child" => index(true, false).and_then(|i| nth_takes(argument, i)).unwrap_or(false),
            "nth-of-type" => index(false, true).and_then(|i| nth_takes(argument, i)).unwrap_or(false),
            "nth-last-of-type" => index(true, true).and_then(|i| nth_takes(argument, i)).unwrap_or(false),
            _ => false,
        }
    }

    fn step(&self) -> bool {
        let left = self.steps.get();
        if left == 0 {
            return false;
        }
        self.steps.set(left - 1);
        true
    }
}

/// The language an element is in, from its own `xml:lang` or `lang` or its nearest ancestor's.
pub(crate) fn language(node: Node<'_, '_>) -> Option<String> {
    node.ancestors().filter(Node::is_element).find_map(|n| {
        n.attribute(("http://www.w3.org/XML/1998/namespace", "lang"))
            .or_else(|| n.attribute("lang"))
            .map(str::to_ascii_lowercase)
    })
}

impl Element for Visited<'_, '_, '_> {
    fn parent_element(&self) -> Option<Self> {
        if !self.step() {
            return None;
        }
        self.node.parent_element().map(|node| Visited { node, ..*self })
    }

    fn prev_sibling_element(&self) -> Option<Self> {
        if !self.step() {
            return None;
        }
        self.node.prev_sibling_element().map(|node| Visited { node, ..*self })
    }

    fn has_local_name(&self, name: &str) -> bool {
        self.node.tag_name().name().eq_ignore_ascii_case(name)
    }

    fn attribute_matches(&self, local_name: &str, operator: AttributeOperator<'_>) -> bool {
        // the namespace of the element (`qualify`): HTML's for one written with none
        // a structural pseudo-class (`structural`)
        if let Some(code) = local_name.strip_prefix(PC_MARK) {
            return negated(code).is_some_and(|pseudo| self.structural_matches(&pseudo));
        }
        // not what a `:not()` names (`negation`): the element matched against it, no step to another taken
        if let Some(code) = local_name.strip_prefix(NOT_MARK) {
            return negated(code)
                .as_deref()
                .and_then(Selector::parse)
                .is_some_and(|selector| !selector.matches(self));
        }
        if let Some(code) = local_name.strip_prefix(ELEMENT_MARK) {
            let namespace = self.node.tag_name().namespace().unwrap_or(XHTML);
            return code != "none" && u64::from_str_radix(code, 16).is_ok_and(|hash| hash == fnv(namespace));
        }
        // an attribute in a namespace, in any, or (written with no prefix) in none
        let (wanted, local_name) = match local_name
            .strip_prefix(ATTRIBUTE_MARK)
            .and_then(|rest| rest.split_once('_'))
        {
            Some(("any", name)) => (None, name),
            Some((code, name)) => match u64::from_str_radix(code, 16) {
                Ok(hash) => (Some(Some(hash)), name),
                Err(_) => return false,
            },
            None => (Some(None), local_name),
        };
        let Some(attribute) = self.node.attributes().find(|a| {
            a.name().eq_ignore_ascii_case(local_name) && wanted.is_none_or(|hash| a.namespace().map(fnv) == hash)
        }) else {
            return false;
        };
        if local_name.eq_ignore_ascii_case("class") {
            // classes are parted by any white space, not by spaces alone
            let classes: Vec<&str> = attribute.value().split_whitespace().collect();
            operator.matches(&classes.join(" "))
        } else {
            operator.matches(attribute.value())
        }
    }

    fn pseudo_class_matches(&self, class: PseudoClass<'_>) -> bool {
        match class {
            PseudoClass::FirstChild => self.node.prev_sibling_element().is_none(),
            PseudoClass::Link => self.node.tag_name().name() == "a" && self.node.has_attribute("href"),
            PseudoClass::Lang(wanted) => language(self.node).is_some_and(|lang| {
                let wanted = wanted.to_ascii_lowercase();
                lang == wanted || lang.strip_prefix(&wanted).is_some_and(|rest| rest.starts_with('-'))
            }),
            _ => false,
        }
    }
}
