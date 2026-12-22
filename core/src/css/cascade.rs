//! The cascade: the rules that match an element, in the order of their origins, `!important` and specificity, with the filter of
//! ancestors that keeps the matching cheap.

#[allow(unused_imports)]
use super::*;

/// Where a rule comes from, lowest first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Origin {
    Ours,
    Book,
}

pub(super) struct Entry<'a> {
    selector: Selector<'a>,
    /// A rule of `::before` or `::after` (its `content` only, `Cascade::generated`); `None` for the element's own.
    pseudo: Option<Pseudo>,
    /// What the selector asks of the element's ancestors (`Filter`).
    ancestors: Filter,
    declarations: Vec<Declaration<'a>>,
    origin: Origin,
    specificity: [u8; 3],
    order: usize,
}

/// The pseudo-element a rule is of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Pseudo {
    Before,
    After,
    /// `::first-letter`: its rules make a style of their own, of the element's first letter (`Cascade::first_letter`).
    FirstLetter,
}

/// A selector without its last `::before` or `::after` (or the old `:before`, `:after`), and which it was.
pub(super) fn pseudo_of(selector: &str) -> (&str, Option<Pseudo>) {
    let lower = selector.to_ascii_lowercase();
    for (end, pseudo) in [
        ("::before", Pseudo::Before),
        ("::after", Pseudo::After),
        ("::first-letter", Pseudo::FirstLetter),
        (":before", Pseudo::Before),
        (":after", Pseudo::After),
        (":first-letter", Pseudo::FirstLetter),
    ] {
        if lower.ends_with(end) {
            let base = selector[..selector.len() - end.len()].trim_end();
            // `::before` alone is of any element
            return (if base.is_empty() { "*" } else { base }, Some(pseudo));
        }
    }
    (selector, None)
}

/// The text of a `content` value of strings (`"Table "`, `'\2013\0020'`, `"a" "b"`); `None` for `none`, `normal`, and a value with
/// anything else in it (`counter(table)`, `attr(title)`, `open-quote`), which would give part of what the book meant.
pub(super) fn content_text(value: &str) -> Option<String> {
    let mut out = String::new();
    let mut chars = value.trim().chars().peekable();
    let mut any = false;
    while let Some(&c) = chars.peek() {
        if c.is_whitespace() {
            chars.next();
            continue;
        }
        if c != '"' && c != '\'' {
            return None;
        }
        chars.next();
        any = true;
        loop {
            let ch = chars.next()?;
            if ch == c {
                break;
            }
            if ch != '\\' {
                out.push(ch);
                continue;
            }
            // an escape: up to six hex digits and one white space after them, or the letter itself
            let mut hex = String::new();
            while hex.len() < 6 && chars.peek().is_some_and(char::is_ascii_hexdigit) {
                hex.extend(chars.next());
            }
            if hex.is_empty() {
                match chars.next()? {
                    '\n' => {}
                    other => out.push(other),
                }
            } else {
                if chars.peek().is_some_and(|c| c.is_whitespace()) {
                    chars.next();
                }
                out.extend(
                    u32::from_str_radix(&hex, 16)
                        .ok()
                        .and_then(char::from_u32)
                        .filter(|c| *c != '\0'),
                );
            }
        }
        if out.chars().count() > MAX_GENERATED {
            return None;
        }
    }
    // a letter of the private use areas is a sign of an icon font the book names for it (Pro Git's `\f303`); drawn in the text's
    // face it would be a box, so it is left out
    let private = |c: char| matches!(u32::from(c), 0xE000..=0xF8FF | 0xF_0000..=0x10_FFFF);
    if out.chars().any(private) {
        out.retain(|c| !private(c));
    }
    any.then_some(out)
}

/// The most letters a `::before` or `::after` may give.
pub(super) const MAX_GENERATED: usize = 200;

/// A declaration: the property's name, its value, and whether it is `!important`.
pub(super) type Declaration<'a> = (&'a str, &'a str, bool);

/// A declaration that matches an element, with its place in the cascade (the level of its origin and importance, its rule's
/// specificity and order), its name and value, and where it comes from.
pub(super) type Found<'a> = (CascadeKey, &'a str, &'a str, Origin);

/// The place of a declaration in the cascade: the level of its origin and importance, its rule's specificity and order.
pub(super) type CascadeKey = (u8, [u8; 3], usize);

/// The declarations of a block (`margin: 1em; font: 12px/1.5 "PT Serif", serif !important`), parted at `;` outside strings and
/// parentheses. (`simplecss` reads a value only up to a `/`, and loses the rest of the rule after it.)
pub(super) fn declarations(block: &str) -> Vec<Declaration<'_>> {
    let mut out = Vec::new();
    let mut from = 0;
    loop {
        let end = next_stop(block, from, b";").map_or(block.len(), |(at, _)| at);
        if let Some((name, value)) = block[from..end].split_once(':') {
            let name = name.trim();
            let mut value = value.trim();
            let mut important = false;
            if let Some(bang) = value.rfind('!')
                && value[bang + 1..].trim().eq_ignore_ascii_case("important")
            {
                important = true;
                value = value[..bang].trim();
            }
            if !name.is_empty() && !value.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
                out.push((name, value, important));
            }
        }
        if end >= block.len() {
            return out;
        }
        from = end + 1;
    }
}

/// The rules of a flattened sheet (`flatten`): the text of each one's selectors and of its block.
pub(super) fn rules_of(text: &str) -> Vec<(&str, &str)> {
    let mut out = Vec::new();
    let mut from = 0;
    while let Some((open, _)) = next_stop(text, from, b"{") {
        let close = block_end(text, open);
        out.push((&text[from..open], &text[open + 1..close.min(text.len())]));
        from = close + 1;
        if from >= text.len() {
            break;
        }
    }
    out
}

/// Whether a selector is one `simplecss` reads whole: elements, `*`, classes, ids, attributes (`[x]`, `=`, `~=`, `|=`), the
/// combinators ` `, `>`, `+`, and the pseudo-classes it knows, `:not()` as `negations` writes it. A pseudo-element
/// (`::first-letter`), `~`, a `:not()` of what is not read, `:nth-child()` and the like are not, and their rule is dropped, as a
/// browser drops a rule it does not understand.
pub(super) fn supported(selector: &str) -> bool {
    let (selector, _) = pseudo_of(selector);
    // what is inside an attribute's quoted value (`[epub|type~="z3998:poem"]`) is no part of the selector's syntax
    let selector = &without_strings(selector);
    // `~=` is an operator `simplecss` reads; a `~` left is the combinator it does not
    let bare = selector.replace("~=", "=");
    if selector.contains("::")
        || bare.contains(['~', '\\', '(', ')']) && !selector.contains(":lang(")
        || ["^=", "$=", "*="].iter().any(|op| selector.contains(op))
    {
        return false;
    }
    selector.split(':').skip(1).all(|after| {
        ["first-child", "link", "visited", "hover", "active", "focus", "lang("]
            .iter()
            .any(|known| after.to_ascii_lowercase().starts_with(known))
    })
}

/// `text` with what is inside its quoted strings taken out (`[a="b:c"]` as `[a=""]`).
pub(super) fn without_strings(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut quote = None::<char>;
    let mut escaped = false;
    for c in text.chars() {
        match quote {
            Some(_) if escaped => escaped = false,
            Some(_) if c == '\\' => escaped = true,
            Some(q) if c == q => {
                quote = None;
                out.push(c);
            }
            Some(_) => {}
            None => {
                if c == '"' || c == '\'' {
                    quote = Some(c);
                }
                out.push(c);
            }
        }
    }
    out
}

/// The rules of a part, put in buckets by what the rightmost part of their selector needs (an id, a class, an element), so that an
/// element tries only those that may match it.
pub(crate) struct Cascade<'a> {
    pub(super) entries: Vec<Entry<'a>>,
    pub(super) by_id: HashMap<String, Vec<usize>>,
    pub(super) by_class: HashMap<String, Vec<usize>>,
    pub(super) by_name: HashMap<String, Vec<usize>>,
    pub(super) by_attribute: HashMap<String, Vec<usize>>,
    pub(super) any: Vec<usize>,
    /// The rules of `::before` and `::after`, tried for each element apart from the rest (`generated`): a book has some tens.
    pub(super) pseudo: Vec<usize>,
    pub(super) steps: Cell<u64>,
    /// The size of the text of the part's root (`html`), which `rem` is of.
    pub(super) root: Cell<f32>,
    /// The attributes whose values a rule asks an ancestor for (`[epub|type~="z3998:verse"] p`): those an element's `Filter` takes
    /// the words of.
    pub(super) valued: HashSet<String>,
    /// Whether a rule asks anything of an ancestor, and the `Filter` of each element whose children were looked at (what it and its
    /// ancestors are), by its document and its id in it.
    pub(super) filtered: bool,
    pub(super) filters: RefCell<(usize, Vec<Option<Filter>>)>,
}

/// A Bloom filter of what elements are (their names, ids, classes, attributes, the words of their values): an element's is of its
/// ancestors, and a rule's of what its selector asks of them, so that a rule which asks an ancestor for what none of them is is not
/// tried, its way up the tree not walked (as browsers do). A rule a filter lets through is matched as always: it only spares the
/// walks that could not match (Standard Ebooks' `[epub|type~="dedication"] p > span` for each line of a poem).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct Filter([u64; 4]);

impl Filter {
    pub(super) fn add(&mut self, key: &[&str]) {
        let hash = key.iter().fold(0xcbf2_9ce4_8422_2325u64, |hash, part| {
            part.bytes()
                .chain([0])
                .fold(hash, |hash, b| (hash ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3))
        });
        for bit in [hash & 255, (hash >> 8) & 255] {
            self.0[(bit / 64) as usize] |= 1 << (bit % 64);
        }
    }

    pub(super) fn join(&mut self, other: &Filter) {
        for (a, b) in self.0.iter_mut().zip(other.0) {
            *a |= b;
        }
    }

    /// Whether every key of `self` may be in `other`.
    pub(super) fn within(&self, other: &Filter) -> bool {
        self.0.iter().zip(other.0).all(|(a, b)| a & !b == 0)
    }
}

/// The local name of an attribute as a selector is written for `simplecss` (`qualify`): the name with its namespace's mark taken off;
/// `None` for the mark of an element's namespace, which is no attribute.
pub(super) fn attribute_name(written: &str) -> Option<String> {
    if written.starts_with(ELEMENT_MARK) || written.starts_with(NOT_MARK) || written.starts_with(PC_MARK) {
        return None;
    }
    let name = written
        .strip_prefix(ATTRIBUTE_MARK)
        .and_then(|rest| rest.split_once('_'))
        .map_or(written, |(_, name)| name);
    Some(name.to_ascii_lowercase())
}

/// What a selector asks of the subject's ancestors (the compounds before a ` ` or a `>`; one before a `+` is a sibling's), as a
/// `Filter`, and the attributes whose values it asks for; nothing for a selector the tokenizer does not read.
pub(super) fn ancestors_asked(selector: &str) -> (Filter, Vec<String>) {
    let (mut asked, mut valued) = (Filter::default(), Vec::new());
    let (mut compound, mut values) = (Filter::default(), Vec::new());
    for token in SelectorTokenizer::from(selector) {
        let Ok(token) = token else {
            return (Filter::default(), Vec::new());
        };
        match token {
            SelectorToken::TypeSelector(name) => compound.add(&["t", &name.to_ascii_lowercase()]),
            SelectorToken::ClassSelector(class) => {
                compound.add(&["w", "class", class]);
                values.push("class".to_string());
            }
            SelectorToken::IdSelector(id) => {
                compound.add(&["v", "id", id]);
                values.push("id".to_string());
            }
            SelectorToken::AttributeSelector(name, operator) => {
                let Some(name) = attribute_name(name) else {
                    continue;
                };
                compound.add(&["a", &name]);
                match operator {
                    AttributeOperator::Matches(value) => compound.add(&["v", &name, value]),
                    AttributeOperator::Contains(word) => compound.add(&["w", &name, word]),
                    AttributeOperator::Exists | AttributeOperator::StartsWith(_) => {}
                }
                if matches!(operator, AttributeOperator::Matches(_) | AttributeOperator::Contains(_)) {
                    values.push(name);
                }
            }
            SelectorToken::DescendantCombinator | SelectorToken::ChildCombinator => {
                asked.join(&compound);
                valued.append(&mut values);
                compound = Filter::default();
            }
            SelectorToken::AdjacentCombinator => {
                compound = Filter::default();
                values.clear();
            }
            SelectorToken::UniversalSelector | SelectorToken::PseudoClass(_) | SelectorToken::LangPseudoClass(_) => {}
        }
    }
    (asked, valued)
}

/// What an element is, as `ancestors_asked` asks it: its name, its attributes, and the values and the words of the values of those in
/// `valued` (a class's words parted by any white space, as `Visited::attribute_matches` reads them; another's by spaces, as
/// `AttributeOperator::Contains` does).
pub(super) fn what_is(node: Node<'_, '_>, valued: &HashSet<String>) -> Filter {
    let mut filter = Filter::default();
    filter.add(&["t", &node.tag_name().name().to_ascii_lowercase()]);
    for attribute in node.attributes() {
        let name = attribute.name().to_ascii_lowercase();
        filter.add(&["a", &name]);
        if !valued.contains(&name) {
            continue;
        }
        let value = attribute.value();
        if name == "class" {
            let joined = value.split_whitespace().collect::<Vec<_>>().join(" ");
            filter.add(&["v", &name, &joined]);
            for word in value.split_whitespace() {
                filter.add(&["w", &name, word]);
            }
        } else {
            filter.add(&["v", &name, value]);
            for word in value.split(' ') {
                filter.add(&["w", &name, word]);
            }
        }
    }
    filter
}

/// What the rightmost part of a selector (as `simplecss` writes it: `div > p[class~='x']`) needs: an id, a class, an element, or
/// nothing it can be told by.
pub(super) enum Need {
    Id(String),
    Class(String),
    Name(String),
    /// An attribute of that local name, in any namespace (`[epub|type~="z3998:poem"]`, which most elements have not).
    Attribute(String),
    Any,
}

pub(super) fn need(written: &str) -> Need {
    let last = written.rsplit([' ', '>', '+']).next().unwrap_or("");
    let quoted = |key: &str| -> Option<String> {
        let at = last.find(key)? + key.len();
        let rest = &last[at..];
        Some(rest.split('\'').next().unwrap_or("").to_string())
    };
    if let Some(id) = quoted("[id='") {
        return Need::Id(id);
    }
    if let Some(class) = quoted("[class~='") {
        return Need::Class(class);
    }
    // the name and the attributes read where no quoted value can hide a space or a `>` (`[title='a b'] p`)
    let bare = without_strings(written);
    let last = bare.rsplit([' ', '>', '+']).next().unwrap_or("");
    let name: String = last
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || *c == '-')
        .collect();
    if !name.is_empty() {
        return Need::Name(name.to_ascii_lowercase());
    }
    // the first attribute the compound asks for that is one of the element's own (not a namespace written in, `ELEMENT_MARK`)
    let attribute = last.split('[').skip(1).find_map(|part| {
        let part = part
            .strip_prefix(ATTRIBUTE_MARK)
            .map_or(part, |rest| rest.split_once('_').map_or(rest, |(_, n)| n));
        let name: String = part
            .chars()
            .take_while(|c| c.is_alphanumeric() || *c == '-' || *c == '_' || !c.is_ascii())
            .collect();
        (!name.is_empty() && !name.starts_with("__peekelns_")).then(|| name.to_lowercase())
    });
    match attribute {
        Some(name) => Need::Attribute(name),
        None => Need::Any,
    }
}

impl<'a> Cascade<'a> {
    /// The rules of `sheets` (each flattened, `flatten`), in their order.
    pub(crate) fn new(sheets: &[(Origin, &'a str)]) -> Self {
        let mut cascade = Cascade {
            entries: Vec::new(),
            by_id: HashMap::new(),
            by_class: HashMap::new(),
            by_name: HashMap::new(),
            by_attribute: HashMap::new(),
            any: Vec::new(),
            pseudo: Vec::new(),
            steps: Cell::new(MAX_STEPS),
            root: Cell::new(SIZE),
            valued: HashSet::new(),
            filtered: false,
            filters: RefCell::new((0, Vec::new())),
        };
        for (origin, text) in sheets {
            for (selectors, block) in rules_of(text) {
                let declared = declarations(block);
                if declared.is_empty() {
                    continue;
                }
                let mut from = 0;
                loop {
                    let end = next_stop(selectors, from, b",").map_or(selectors.len(), |(at, _)| at);
                    let one = selectors[from..end].trim();
                    if cascade.entries.len() >= MAX_RULES {
                        return cascade;
                    }
                    if !one.is_empty() && one.len() <= MAX_SELECTOR && supported(one) {
                        let (base, pseudo) = pseudo_of(one);
                        if pseudo.is_none() {
                            cascade.add(one, &declared, *origin, None);
                        } else if pseudo == Some(Pseudo::FirstLetter) {
                            // the first letter's: all its declarations, as an element's (CSS 2.1 §5.12.2)
                            cascade.add(base, &declared, *origin, pseudo);
                        } else {
                            // of a pseudo-element, only what it shows and its bold and italic
                            let content: Vec<Declaration<'a>> = declared
                                .iter()
                                .filter(|(name, ..)| GENERATED.iter().any(|kept| name.eq_ignore_ascii_case(kept)))
                                .copied()
                                .collect();
                            if !content.is_empty() {
                                cascade.add(base, &content, *origin, pseudo);
                            }
                        }
                    }
                    if end >= selectors.len() {
                        break;
                    }
                    from = end + 1;
                }
            }
        }
        cascade
    }

    /// One selector of a rule and the rule's declarations.
    fn add(&mut self, text: &'a str, declarations: &[Declaration<'a>], origin: Origin, pseudo: Option<Pseudo>) {
        let Some(selector) = Selector::parse(text) else {
            return;
        };
        let written = selector.to_string();
        let compounds = written.split([' ', '>', '+']).filter(|p| !p.is_empty()).count();
        // `simplecss` asserts that a selector has a part and starts with no combinator: such a one is never handed to it
        if written.is_empty() || written.starts_with([' ', '>', '+']) || compounds > MAX_COMBINATORS + 1 {
            return;
        }
        let index = self.entries.len();
        match (pseudo, need(&written)) {
            (Some(_), _) => self.pseudo.push(index),
            (None, Need::Id(id)) => self.by_id.entry(id).or_default().push(index),
            (None, Need::Class(class)) => self.by_class.entry(class).or_default().push(index),
            (None, Need::Name(name)) => self.by_name.entry(name).or_default().push(index),
            (None, Need::Attribute(name)) => self.by_attribute.entry(name).or_default().push(index),
            (None, Need::Any) => self.any.push(index),
        }
        // a namespace written in as an attribute (`ELEMENT_MARK`) adds nothing to the specificity, as a prefix does not
        let mut specificity = selector.specificity();
        let marks = written.matches(ELEMENT_MARK).count() + written.matches(NOT_MARK).count();
        specificity[1] = specificity[1].saturating_sub(u8::try_from(marks).unwrap_or(u8::MAX));
        // a `:not()` counts as the selector in it does (Selectors 4 §17)
        for code in written.split(NOT_MARK).skip(1) {
            let code: String = code.chars().take_while(char::is_ascii_hexdigit).collect();
            if let Some(inner) = negated(&code).as_deref().and_then(Selector::parse) {
                for (all, one) in specificity.iter_mut().zip(inner.specificity()) {
                    *all = all.saturating_add(one);
                }
            }
        }
        let (ancestors, valued) = ancestors_asked(text);
        self.filtered |= ancestors != Filter::default();
        self.valued.extend(valued);
        self.entries.push(Entry {
            ancestors,
            specificity,
            selector,
            declarations: declarations.to_vec(),
            origin,
            order: index,
            pseudo,
        });
    }

    /// The `Filter` of what the ancestors of `node` are: its parent's, kept with what the parent is, for each element looked at.
    fn ancestors_of(&self, node: Node<'_, '_>) -> Filter {
        let Some(parent) = node.parent_element() else {
            return Filter::default();
        };
        let document = std::ptr::from_ref(node.document()) as usize;
        let mut cache = self.filters.borrow_mut();
        if cache.0 != document {
            *cache = (document, Vec::new());
        }
        let filters = &mut cache.1;
        // up from the parent to the nearest element whose filter (with itself) is known, or past the root; then down again
        let mut chain = Vec::new();
        let mut at = Some(parent);
        let mut filter = Filter::default();
        while let Some(element) = at {
            if let Some(Some(known)) = filters.get(element.id().get_usize()) {
                filter = *known;
                break;
            }
            chain.push(element);
            at = element.parent_element();
        }
        for element in chain.into_iter().rev() {
            filter.join(&what_is(element, &self.valued));
            let at = element.id().get_usize();
            if filters.len() <= at {
                filters.resize(at + 1, None);
            }
            filters[at] = Some(filter);
        }
        filter
    }

    /// The rules that may match `node`, by its id, its classes and its name.
    fn candidates(&self, node: Node<'_, '_>) -> Vec<usize> {
        let mut out: Vec<usize> = self.any.clone();
        if let Some(id) = node.attribute("id")
            && let Some(found) = self.by_id.get(id)
        {
            out.extend(found);
        }
        for class in node.attribute("class").unwrap_or("").split_whitespace() {
            if let Some(found) = self.by_class.get(class) {
                out.extend(found);
            }
        }
        let name = node.tag_name().name();
        let found = if name.bytes().any(|b| b.is_ascii_uppercase()) {
            self.by_name.get(&name.to_ascii_lowercase())
        } else {
            self.by_name.get(name)
        };
        if let Some(found) = found {
            out.extend(found);
        }
        if !self.by_attribute.is_empty() {
            for attribute in node.attributes() {
                let name = attribute.name();
                // most names are ASCII and lower case already: looked up as they are, not copied
                let found = if name.bytes().all(|b| b.is_ascii() && !b.is_ascii_uppercase()) {
                    self.by_attribute.get(name)
                } else {
                    self.by_attribute.get(&name.to_lowercase())
                };
                if let Some(found) = found {
                    out.extend(found);
                }
            }
        }
        out.sort_unstable();
        out.dedup();
        out
    }

    /// The computed style of `node`, whose parent's is `parent`.
    pub(crate) fn compute(&self, node: Node<'_, '_>, parent: &Computed) -> Computed {
        // the declarations that match, with their place in the cascade: our normal ones, the book's, the element's own `style`, the
        // book's important ones, the element's own important ones
        let mut found: Vec<Found<'_>> = Vec::new();
        let ancestors = if self.filtered {
            self.ancestors_of(node)
        } else {
            Filter::default()
        };
        for index in self.candidates(node) {
            if self.steps.get() == 0 {
                break;
            }
            let entry = &self.entries[index];
            if !entry.ancestors.within(&ancestors) {
                continue;
            }
            let element = Visited {
                node,
                steps: &self.steps,
            };
            if entry.selector.matches(&element) {
                for (name, value, important) in &entry.declarations {
                    let level = match (entry.origin, important) {
                        (Origin::Ours, _) => 0,
                        (Origin::Book, false) => 1,
                        (Origin::Book, true) => 3,
                    };
                    found.push(((level, entry.specificity, entry.order), name, value, entry.origin));
                }
            }
        }
        let own = node.attribute("style").unwrap_or("");
        for (name, value, important) in declarations(own) {
            let level = if important { 4 } else { 2 };
            found.push(((level, [0; 3], 0), name, value, Origin::Book));
        }
        found.sort_by_key(|(key, ..)| *key);
        let mut declared = Declared::default();
        for (_, name, value, origin) in found {
            if name.bytes().any(|b| b.is_ascii_uppercase()) {
                declared.set(&name.to_ascii_lowercase(), value.trim(), origin);
            } else {
                declared.set(name, value.trim(), origin);
            }
        }
        // `dir="rtl"` and `dir="ltr"`: HTML's own sheet sets `direction` by them, under any `direction` of the book's
        if declared.direction.is_none() {
            declared.direction = match node.attribute("dir").map(str::trim) {
                Some(d) if d.eq_ignore_ascii_case("rtl") => Some("rtl"),
                Some(d) if d.eq_ignore_ascii_case("ltr") => Some("ltr"),
                _ => None,
            };
        }
        // `rem` is of the root's size; the root's own `rem` of the initial size
        let is_root = node.parent_element().is_none();
        let mut computed = declared.compute(parent, if is_root { SIZE } else { self.root.get() });
        if is_root {
            self.root.set(computed.size);
        }
        if !self.pseudo.is_empty() {
            (computed.before, computed.after) = self.generated(node, &ancestors);
            computed.first_letter = self.first_letter(node, &ancestors, &computed).map(Box::new);
        }
        computed
    }

    /// The style of `node`'s first letter (`::first-letter`, CSS 2.1 §5.12.2), computed from its own as from a parent's, when
    /// rules of the book give it one.
    fn first_letter(&self, node: Node<'_, '_>, ancestors: &Filter, computed: &Computed) -> Option<Computed> {
        let mut found: Vec<(CascadeKey, &str, &str)> = Vec::new();
        for &index in &self.pseudo {
            if self.steps.get() == 0 {
                break;
            }
            let entry = &self.entries[index];
            if entry.pseudo != Some(Pseudo::FirstLetter) || !entry.ancestors.within(ancestors) {
                continue;
            }
            let element = Visited {
                node,
                steps: &self.steps,
            };
            if !entry.selector.matches(&element) {
                continue;
            }
            for (name, value, important) in &entry.declarations {
                let level = match (entry.origin, important) {
                    (Origin::Ours, _) => 0,
                    (Origin::Book, false) => 1,
                    (Origin::Book, true) => 3,
                };
                found.push(((level, entry.specificity, entry.order), name, value));
            }
        }
        if found.is_empty() {
            return None;
        }
        found.sort_by_key(|(key, ..)| *key);
        let mut declared = Declared::default();
        let names: Vec<String> = found.iter().map(|(_, name, _)| name.to_ascii_lowercase()).collect();
        for ((_, _, value), name) in found.iter().zip(&names) {
            declared.set(name, value.trim(), Origin::Book);
        }
        Some(declared.compute(computed, self.root.get()))
    }

    /// The text the rules of `::before` and `::after` give `node` (`content` of strings): of each, the declaration that wins the
    /// cascade, as for any property.
    fn generated(&self, node: Node<'_, '_>, ancestors: &Filter) -> (Option<Generated>, Option<Generated>) {
        // for `::before` and `::after`, the value that wins of each property kept (`GENERATED`)
        let mut best: [[Option<(CascadeKey, &str)>; 5]; 2] = [[None; 5]; 2];
        for &index in &self.pseudo {
            if self.steps.get() == 0 {
                break;
            }
            let entry = &self.entries[index];
            if !entry.ancestors.within(ancestors) {
                continue;
            }
            let element = Visited {
                node,
                steps: &self.steps,
            };
            if entry.pseudo == Some(Pseudo::FirstLetter) || !entry.selector.matches(&element) {
                continue;
            }
            let slot = usize::from(entry.pseudo == Some(Pseudo::After));
            for (name, value, important) in &entry.declarations {
                let Some(property) = GENERATED.iter().position(|kept| name.eq_ignore_ascii_case(kept)) else {
                    continue;
                };
                let level = match (entry.origin, important) {
                    (Origin::Ours, _) => 0,
                    (Origin::Book, false) => 1,
                    (Origin::Book, true) => 3,
                };
                let key = (level, entry.specificity, entry.order);
                if best[slot][property].is_none_or(|(k, _)| key >= k) {
                    best[slot][property] = Some((key, value));
                }
            }
        }
        let lower = |b: Option<(_, &str)>| b.map(|(_, v)| v.trim().to_ascii_lowercase());
        let generated = |[content, weight, style, float, position]: [Option<(CascadeKey, &str)>; 5]| {
            let text = content.and_then(|(_, v)| content_text(v)).filter(|t| !t.is_empty())?;
            Some(Generated {
                text,
                bold: lower(weight).and_then(|w| match w.as_str() {
                    "bold" | "bolder" => Some(true),
                    "normal" | "lighter" => Some(false),
                    w => w.parse::<f32>().ok().map(|w| w >= 600.0),
                }),
                italic: lower(style).and_then(|s| match s.as_str() {
                    "normal" => Some(false),
                    s if s == "italic" || s.starts_with("oblique") => Some(true),
                    _ => None,
                }),
                floats: lower(float)
                    .is_some_and(|f| matches!(f.as_str(), "left" | "right" | "inline-start" | "inline-end"))
                    || lower(position).is_some_and(|p| matches!(p.as_str(), "absolute" | "fixed")),
            })
        };
        let [before, after] = best;
        (generated(before), generated(after))
    }
}
