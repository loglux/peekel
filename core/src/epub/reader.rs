//! The reader of an EPUB's parts (`Reader`): the markup walked with the cascade, its blocks, paragraphs, lists, tables and their
//! cells, pictures, drawings and formulas made into the book's blocks.

#[allow(unused_imports)]
use super::*;

/// Where the pictures of what is read are: the archive of an EPUB, or the folder of an HTML file (`html`).
#[derive(Clone, Copy)]
pub(crate) enum Source<'r, 'a> {
    Archive(&'r Archive<'a>),
    Folder(&'r Path),
}

impl Source<'_, '_> {
    /// The file at `path`, at most `max` bytes: in an archive, a path as `resolve` makes it from its root; in a folder, a path relative to
    /// it as the page wrote it (`relative`), which may go above it (a site's pictures beside its pages) but not to another drive, a
    /// server or the root.
    pub(super) fn read(&self, path: &str, max: usize) -> Option<Vec<u8>> {
        match self {
            Self::Archive(archive) => archive.read(path, max).ok(),
            Self::Folder(folder) => {
                if path.is_empty() || path.starts_with('/') || path.contains([':', '\\']) {
                    return None;
                }
                let file = path
                    .split('/')
                    .filter(|p| !p.is_empty() && *p != ".")
                    .fold(folder.to_path_buf(), |f, p| f.join(p));
                read_limited(&file, max as u64).ok()
            }
        }
    }
}

/// A link of a page in a folder as a path relative to that folder: its place (`#...`) and query (`?...`) cut off, `%20` and the like
/// decoded.
pub(super) fn relative(href: &str) -> String {
    let file = href.split(['#', '?']).next().unwrap_or_default();
    unescape(file.trim())
}
/// A picture written in the link itself (`data:image/png;base64,...`), as saved web pages have them; at most `max` bytes.
pub(super) fn data_url(href: &str, max: usize) -> Option<Vec<u8>> {
    use base64::Engine;
    let rest = href.trim().strip_prefix("data:")?;
    let (head, data) = rest.split_once(',')?;
    if !head.ends_with(";base64") || data.len() / 4 * 3 > max {
        return None;
    }
    let compact: String = data.chars().filter(|c| !c.is_whitespace()).collect();
    base64::engine::general_purpose::STANDARD
        .decode(&compact)
        .or_else(|_| base64::engine::general_purpose::STANDARD_NO_PAD.decode(&compact))
        .ok()
}

/// What reading a book has made.
pub(crate) struct Reader<'r, 'a> {
    pub(super) source: Source<'r, 'a>,
    /// The pictures of the book read so far, within its limits: shared by the readers of its parts (`read_parts`).
    pub(super) pictures: std::sync::Arc<std::sync::Mutex<book::Pictures>>,
    /// How many pictures written in the link itself (`data:`) the part being read has had so far: the key of the next one.
    pub(super) written_pictures: usize,
    pub(super) blocks: Vec<Block>,
    /// The lines of the contents that lead to a place in the part being read, by the id of that place.
    pub(super) places: HashMap<String, Vec<(usize, String)>>,
    /// The path of the part being read: the key of its anchors (`Block::Anchor`, `part.xhtml#id`).
    pub(super) part: String,
    /// The text of the part's own style sheets, given to an inline drawing of it (`drawing`): the page's CSS applies to its SVG.
    pub(super) part_css: String,
    /// A list's mark (`•`, `3.`) and the text of a `::before` of a block that begins with a block, for the next paragraph, each in its
    /// look (`generated_look`).
    pub(super) prefix: Option<Vec<css::Generated>>,
    /// The style sheets read so far, each once a book, by their path (`css::flatten`).
    pub(super) sheets: HashMap<String, Rc<css::Flat>>,
    /// The space the margins of the blocks ended and begun give before the next one (adjoining margins collapsed to the larger, as
    /// CSS does), put in before the next block that shows something.
    pub(super) gap: f32,
    /// How many blocks there were when a box with a frame (lines or a background) last opened or closed: a paragraph before it is
    /// not next to one after it (`unmarked`, `keep_caption`), the frame's line or edge between them.
    pub(super) framed_at: usize,
    /// The book's language (its first `dc:language`): the language of a part that names none of its own (`book::Style::lang`).
    pub(super) lang: Option<std::sync::Arc<str>>,
    /// The part being read brings style sheets of its own (our sheet is HTML's look under them, `css::HTML_SHEET`).
    pub(super) styled: bool,
    /// An HTML page (`page_blocks`): its headings `h1` to `h3` make the contents (it has none of its own), its `nav` (a site's menu)
    /// is passed over, and a picture that cannot be read leaves no grey box (a web page's icons and pictures on the network).
    pub(super) page: bool,
    /// The book's own fonts, as its sheets declare them (`book_fonts`).
    pub(super) fonts: book_fonts::BookFonts,
    /// The book's ZIP on disk, when it is read so: its pictures are read from it again when drawn, not kept (`Pictures::get_entry`).
    pub(super) on_disk: Option<std::sync::Arc<Archive<'static>>>,
    /// How many cells of tables the text being read is inside (`cell_paragraphs`): a table nested deeper than `MAX_TABLE_NESTING`
    /// is its plain text, and a block there has no box of its own (yet: step 5, part 4 of docs/internal/layout.md).
    pub(super) cells: usize,
    /// The look of the first letter of the block being read (`::first-letter`), not yet met, and the depth of the element that gave it.
    pub(super) first_letter: Option<(usize, Span)>,
    /// The formulas made so far (`math::formula`), by their namespace and their markup as the part writes it: a book of mathematics
    /// writes the same formula many times (The Little Book of Linear Algebra: 3,778 formulas, 2,015 of them different). At most
    /// `KEEP_FORMULAS`, each of markup no longer than `FORMULA_KEPT_AT_MOST`.
    pub(super) formulas: HashMap<(String, String), crate::math::Formula>,
    /// The part being read comes after others read by other readers (`read_parts`): it begins on a page of its own as it would after
    /// blocks of this reader's own.
    pub(super) after_text: bool,
}

/// The most formulas one book keeps made (`Reader::formulas`); past it they are made again.
const KEEP_FORMULAS: usize = 4096;

/// The longest markup of a formula kept made (`Reader::formulas`), in bytes: a longer one is seldom written twice.
const FORMULA_KEPT_AT_MOST: usize = 4096;

/// Where the text is read: the part's path (links in it are from there), the paragraph's style and the text's, the computed style of
/// the block element it is in (its children inherit from it), and the cascade of the part.
#[derive(Clone)]
pub(super) struct Context<'c> {
    pub(super) path: &'c str,
    pub(super) style: Style,
    pub(super) span: Span,
    pub(super) computed: Computed,
    pub(super) cascade: &'c Cascade<'c>,
    /// The insets of the boxes the block is in, summed as the layout sums them (`book::nested`): read for a table's `left`
    /// (`book::Table::left`) until tables are laid out as boxes (docs/internal/layout.md, step 5).
    pub(super) insets: book::Insets,
    /// The letters and digits of the block's text (`letters_of`): a face named by the book's `font-family` that has not all of them
    /// is passed over for the block (`book_fonts::family_list`).
    pub(super) letters: Rc<str>,
}

/// How much of a block's text is looked at for its letters (`letters_of`).
pub(super) const LETTERS_LOOKED_AT: usize = 4096;

/// The letters and digits of the text of `node` (the first `LETTERS_LOOKED_AT` characters), each once, in order.
pub(super) fn letters_of(node: Node<'_, '_>) -> Rc<str> {
    // a block's text is looked at again for each block it is in (Standard Ebooks' verse makes each line a block: 14,224 in Keats'
    // poems); so, for each block of 128 code points met, the characters looked at and those that are letters or digits, each
    // character asked about once (`char::is_alphanumeric` searches Unicode's tables: most of the time of Pro Git in Russian)
    let mut masks: Vec<(u32, u128, u128)> = vec![(0, 0, 0)];
    let mut at = 0;
    let mut looked = 0;
    for text in node.descendants().filter_map(|n| n.text()) {
        for c in text.chars().take(LETTERS_LOOKED_AT - looked) {
            looked += 1;
            let code = u32::from(c);
            let (page, bit) = (code >> 7, 1u128 << (code & 127));
            if masks[at].0 != page {
                at = match masks.iter().position(|(known, _, _)| *known == page) {
                    Some(found) => found,
                    None => {
                        masks.push((page, 0, 0));
                        masks.len() - 1
                    }
                };
            }
            let (_, seen, letters) = &mut masks[at];
            if *seen & bit == 0 {
                *seen |= bit;
                if c.is_alphanumeric() {
                    *letters |= bit;
                }
            }
        }
        if looked >= LETTERS_LOOKED_AT {
            break;
        }
    }
    masks.sort_unstable_by_key(|(page, _, _)| *page);
    let mut out = String::with_capacity(
        masks
            .iter()
            .map(|(_, _, mask)| mask.count_ones() as usize)
            .sum::<usize>()
            * 2,
    );
    for (page, _, mask) in masks {
        out.extend(
            (0u32..128)
                .filter(|b| mask & (1 << b) != 0)
                .filter_map(|b| char::from_u32((page << 7) | b)),
        );
    }
    Rc::from(out.as_str())
}

/// How deep tables inside the cells of tables are read as the text of the book is (`Reader::cell_paragraphs`): a table nested deeper
/// is its plain text. Each level reads its cells' text again into the cells of the table round it.
pub(super) const MAX_TABLE_NESTING: usize = 4;

/// How deep `@import`s are followed.
pub(super) const MAX_IMPORTS: usize = 4;

/// Elements that keep their own way of being read whatever `display` the book gives them (a heading made `inline` stays a heading).
pub(super) fn own_way(name: &str) -> bool {
    matches!(
        name,
        "h1" | "h2"
            | "h3"
            | "h4"
            | "h5"
            | "h6"
            | "ul"
            | "ol"
            | "pre"
            | "table"
            | "hr"
            | "li"
            | "img"
            | "image"
            | "svg"
            | "br"
    )
}

impl<'r, 'a> Reader<'r, 'a> {
    pub(super) fn new(source: Source<'r, 'a>, page: bool) -> Self {
        Reader {
            source,
            pictures: std::sync::Arc::default(),
            written_pictures: 0,
            blocks: Vec::new(),
            places: HashMap::new(),
            part: String::new(),
            part_css: String::new(),
            prefix: None,
            sheets: HashMap::new(),
            gap: 0.0,
            framed_at: 0,
            lang: None,
            styled: false,
            page,
            fonts: book_fonts::BookFonts::default(),
            on_disk: None,
            cells: 0,
            first_letter: None,
            formulas: HashMap::new(),
            after_text: false,
        }
    }

    /// `span`, the look of text whose computed style is `computed`, with the families its `font-family` names as a browser takes them
    /// (the book's own faces, installed ones, their free stand-ins) and the book's own face of its kind, if any
    /// (`BookFonts::families_for`); the core's faces of its kind follow them (`book::font_of`).
    pub(super) fn with_face(&mut self, mut span: Span, computed: &Computed, letters: &str) -> Span {
        let source = self.source;
        let mut read = |path: &str, max: usize| {
            if path.trim_start().starts_with("data:") {
                data_url(path, max)
            } else {
                source.read(path, max)
            }
        };
        let kind = if computed.mono {
            book_fonts::FaceKind::Mono
        } else if computed.sans {
            book_fonts::FaceKind::Sans
        } else {
            book_fonts::FaceKind::Serif
        };
        span.face = self.fonts.families_for(
            computed.families.as_deref(),
            kind,
            (computed.bold, computed.italic),
            letters,
            &mut read,
        );
        span
    }

    pub(super) fn push(&mut self, block: Block) {
        // the margins waiting are the layout's to give, from the boxes (`book::Builder::give_margin`); the reader only knows that
        // there were some (`unmarked`)
        match block {
            Block::Paragraph { .. }
            | Block::Picture(..)
            | Block::Table(_)
            | Block::Cover(_)
            | Block::Rule(_)
            | Block::NewPage => self.gap = 0.0,
            _ => {}
        }
        if self.blocks.len() < MAX_BLOCKS {
            self.blocks.push(block);
        }
    }

    /// The path of the file `href` names from the file at `from`.
    pub(super) fn resolve(&self, from: &str, href: &str) -> String {
        match self.source {
            Source::Archive(_) => target(from, href).0,
            // a page of a folder links from the folder itself; a sheet in a folder of it imports from there
            Source::Folder(_) if from.contains('/') => target(from, href).0,
            Source::Folder(_) => relative(href),
        }
    }

    /// The sheet at `path` with those it imports before it (at most `MAX_IMPORTS` deep), each read once a book; at most `MAX_SHEETS`
    /// sheets a book.
    pub(super) fn sheet(&mut self, path: &str, depth: usize, out: &mut Vec<Rc<css::Flat>>) {
        let flat = match self.sheets.get(path) {
            Some(flat) => {
                // its faces for this part too (`BookFonts::for_next_part`)
                let flat = flat.clone();
                self.declare_fonts(&flat, path);
                flat
            }
            None => {
                if self.sheets.len() >= MAX_SHEETS {
                    return;
                }
                let flat = Rc::new(
                    self.source
                        .read(path, MAX_SHEET)
                        .map(|bytes| css::flatten(&String::from_utf8_lossy(&bytes)))
                        .unwrap_or_default(),
                );
                self.declare_fonts(&flat, path);
                self.sheets.insert(path.to_string(), flat.clone());
                flat
            }
        };
        if depth < MAX_IMPORTS {
            for import in &flat.imports {
                let named = self.resolve(path, import);
                self.sheet(&named, depth + 1, out);
            }
        }
        out.push(flat);
    }

    /// The faces of the `@font-face` rules of a sheet at `path` (or held by the document at `path`), their files from there.
    pub(super) fn declare_fonts(&mut self, flat: &css::Flat, path: &str) {
        if flat.fonts.is_empty() {
            return;
        }
        let source = self.source;
        let resolve = |href: &str| match source {
            Source::Archive(_) => target(path, href).0,
            Source::Folder(_) if path.contains('/') => target(path, href).0,
            Source::Folder(_) => relative(href),
        };
        self.fonts.declare(&flat.fonts, resolve);
    }

    /// The style sheets a document at `path` links (`<link rel="stylesheet">`) and holds (`<style>`), in its order, each with what it
    /// imports before it.
    pub(super) fn sheets_of(&mut self, root: Node<'_, '_>, path: &str) -> Vec<Rc<css::Flat>> {
        let mut out = Vec::new();
        for node in root.descendants().filter(Node::is_element) {
            match node.tag_name().name() {
                "style" => {
                    let flat = css::flatten(&plain_text_raw(node));
                    self.declare_fonts(&flat, path);
                    for import in &flat.imports {
                        let named = self.resolve(path, import);
                        self.sheet(&named, 1, &mut out);
                    }
                    out.push(Rc::new(flat));
                }
                "link" if attr(node, "rel").is_some_and(|r| r.to_ascii_lowercase().contains("stylesheet")) => {
                    if let Some(href) = attr(node, "href").filter(|h| !h.contains("://")) {
                        let named = self.resolve(path, href);
                        self.sheet(&named, 0, &mut out);
                    }
                }
                _ => {}
            }
        }
        out
    }

    /// The body of a document at `path` read as the text of a part: its sheets made into a cascade (ours as HTML suggests under the
    /// book's, or the look of a book with none), its `html` and `body` computed (their margins are the page's, not the book's).
    pub(super) fn read_body(&mut self, root: Node<'_, '_>, body: Node<'_, '_>, path: &str) {
        let flats = self.sheets_of(root, path);
        self.styled = !flats.iter().all(|f| f.text.trim().is_empty());
        self.part_css = flats.iter().map(|f| f.text.as_str()).collect::<Vec<_>>().join("\n");
        let ours = if self.styled { css::HTML_SHEET } else { css::PLAIN_SHEET };
        let mut sources = vec![(Origin::Ours, ours)];
        sources.extend(flats.iter().map(|f| (Origin::Book, f.text.as_str())));
        let cascade = Cascade::new(&sources);
        let html = cascade.compute(root, &Computed::root());
        let mut computed = if body == root {
            html
        } else {
            cascade.compute(body, &html)
        };
        computed.margin = [0.0; 4];
        computed.padding = [0.0; 4];
        // those in a share of the width too (Gutenberg's `body { margin-left: 10% }`): the page has margins of its own
        computed.margin_share = [0.0; 4];
        computed.padding_share = [0.0; 4];
        // and its width (a page's `body { width: 1200px }`, a column of a web page)
        computed.width = None;
        computed.display = None;
        // the background, the breaks of `html` and `body` are the page's, not a box's
        computed.background = None;
        computed.break_before = false;
        computed.break_after = false;
        let mut style = block_style(&Style::body(), &computed, Style::body());
        // the part's language (its `html` or `body`), else the book's
        style.lang = crate::css::language(body)
            .map(|l| std::sync::Arc::from(l.as_str()))
            .or_else(|| self.lang.clone());
        let insets = book::nested(&book::Insets::default(), &box_of(&computed));
        let letters = letters_of(body);
        let span = self.with_face(text_look(&computed, computed.size), &computed, &letters);
        let context = Context {
            path,
            style,
            insets,
            span,
            computed,
            letters,
            cascade: &cascade,
        };
        // the part's start, where a link to the part alone leads
        self.part = path.to_string();
        self.push(Block::Anchor {
            id: path.into(),
            note: false,
            text: None,
            words: 0,
        });
        self.anchor(body);
        self.flow(body, &context, 0);
    }

    /// The lines of the contents that lead to an element with this id, and its place, which a link may lead to (`Block::Anchor`):
    /// a note's (`is_note`) with its text, read from the element itself, since a book may hide its notes to show them on a tap.
    pub(super) fn anchor(&mut self, node: Node<'_, '_>) {
        self.anchor_at(node, 0);
    }

    /// [`Self::anchor`] of an element inside a paragraph being gathered, `words` of it before the element.
    pub(super) fn anchor_at(&mut self, node: Node<'_, '_>, words: usize) {
        let Some(id) = attr(node, "id") else {
            return;
        };
        if let Some(lines) = self.places.remove(id) {
            for (depth, title) in lines {
                self.push(Block::Mark { depth, title });
            }
        }
        let note = is_note(node);
        let text = note.then(|| {
            let text = plain_text(node);
            let cut: String = text.chars().take(book::MAX_NOTE * 2).collect();
            cut.into()
        });
        self.push(Block::Anchor {
            id: format!("{}#{id}", self.part).into(),
            note,
            text,
            words,
        });
    }

    /// The link an `a` element makes, from the part at `from`: to a place of the book (`part.xhtml#id`, or the part alone) or an
    /// address of the web; a note's when the book says so (`epub:type="noteref"`, `role="doc-noteref"`).
    pub(super) fn link_of(&self, node: Node<'_, '_>, from: &str) -> Option<std::sync::Arc<book::Link>> {
        let href = attr(node, "href").map(str::trim).filter(|h| !h.is_empty())?;
        let web = book::Link {
            to: href.into(),
            note: false,
        };
        let to: std::sync::Arc<str> = if web.is_web() {
            web.to
        } else if href.contains(':') {
            // another scheme (`javascript:`, `data:`) leads nowhere a reader goes
            return None;
        } else {
            let (file, fragment) = href.split_once('#').unwrap_or((href, ""));
            let path = if file.is_empty() {
                from.to_string()
            } else {
                self.resolve(from, file)
            };
            match unescape(fragment) {
                f if f.is_empty() => path.into(),
                f => format!("{path}#{f}").into(),
            }
        };
        let kinds = [attr(node, "type"), attr(node, "role")];
        let note = kinds.iter().flatten().any(|k| k.contains("noteref"));
        Some(std::sync::Arc::new(book::Link { to, note }))
    }

    /// The picture at `href` from the part at `from` (or in the link itself, `data:`). A link to another place (`http:`) is no
    /// picture that can be read, and is passed over.
    pub(super) fn picture(&mut self, from: &str, href: &str, fit: &Fit) {
        if let Some(image) = self.read_picture(from, href) {
            self.push(Block::Picture(image, *fit));
        }
    }

    /// The picture at `href` from the part at `from`, read (`Some(None)`: one that could not be read, kept as a grey box in a book
    /// The picture known as `key`, its bytes given by `bytes` the first time (`Pictures::get`).
    fn kept_picture(&self, key: &str, bytes: impl FnOnce() -> Option<Vec<u8>>) -> Option<crate::page::Picture> {
        self.pictures
            .lock()
            .ok()
            .and_then(|mut pictures| pictures.get(key, bytes))
    }

    /// laid out, left out when only the text is read), or `None` when there is no picture to show (a link to another place).
    pub(super) fn read_picture(&mut self, from: &str, href: &str) -> Option<Option<crate::page::Picture>> {
        if href.trim_start().starts_with("data:") {
            // keyed by where it is (its part, and how many such pictures were before it there), so that the same picture written twice
            // is decoded twice, within the limits
            self.written_pictures += 1;
            let key = format!("data:{from}#{}", self.written_pictures);
            let image = self.kept_picture(&key, || data_url(href, MAX_PICTURE));
            return (image.is_some() || !self.page).then_some(image);
        }
        if href.contains("://") {
            return None;
        }
        let path = match self.source {
            Source::Archive(_) => target(from, href).0,
            Source::Folder(_) => relative(href),
        };
        let source = self.source;
        let image = match (&self.on_disk, source) {
            (Some(archive), Source::Archive(_)) => self
                .pictures
                .lock()
                .ok()
                .and_then(|mut pictures| pictures.get_entry(archive, &path, MAX_PICTURE)),
            _ => self.kept_picture(&path, || source.read(&path, MAX_PICTURE)),
        };
        (image.is_some() || !self.page).then_some(image)
    }

    /// An inline `<svg>` that draws (shapes, text: `draws`) as a picture of its own (`svg::render_data`): its markup cut from the
    /// part, with the namespaces the part declares for it, and each picture of the book it names (`<image href="../img.jpg">`) stored
    /// in it as a `data:` URL, since a drawing never opens a file outside itself. Keyed by where it is in the part.
    pub(super) fn drawing(&mut self, node: Node<'_, '_>, from: &str, fit: &Fit) {
        let range = node.range();
        let Some(markup) = node.document().input_text().get(range.clone()) else {
            return;
        };
        let mut markup = markup.to_string();
        // the root's own declarations: those of the part's `html` are not in the markup cut out
        let plain =
            markup.starts_with("<svg") && markup[4..].starts_with(|c: char| c.is_whitespace() || c == '>' || c == '/');
        if let Some(end) = markup.find('>').filter(|_| plain) {
            let root = markup[..end].to_string();
            let mut add = String::new();
            if !root.contains("xmlns=") {
                add.push_str(r#" xmlns="http://www.w3.org/2000/svg""#);
            }
            if markup.contains("xlink:") && !root.contains("xmlns:xlink") {
                add.push_str(r#" xmlns:xlink="http://www.w3.org/1999/xlink""#);
            }
            // the part's style sheets, which apply to its drawing too (`cnt-svg-css-inclusion`)
            if !self.part_css.trim().is_empty() {
                add.push_str(&format!(
                    ">\n<style><![CDATA[{}]]></style",
                    self.part_css.replace("]]>", "]] >")
                ));
                markup.insert_str(end, &add);
            } else {
                markup.insert_str("<svg".len(), &add);
            }
        }
        let mut stored = 0usize;
        for image in node
            .descendants()
            .filter(|n| n.is_element() && n.tag_name().name() == "image")
        {
            let Some(href) = attr(image, "href").filter(|h| !h.trim_start().starts_with("data:") && !h.contains("://"))
            else {
                continue;
            };
            let path = self.resolve(from, href);
            let Some(bytes) = self.source.read(&path, MAX_PICTURE) else {
                continue;
            };
            stored += bytes.len();
            if stored > MAX_DRAWING_PICTURES {
                break;
            }
            let kind = match bytes.get(..4) {
                Some([0x89, b'P', b'N', b'G']) => "image/png",
                Some([0xFF, 0xD8, ..]) => "image/jpeg",
                Some([b'G', b'I', b'F', _]) => "image/gif",
                _ if bytes.get(8..12) == Some(b"WEBP") => "image/webp",
                _ => continue,
            };
            use base64::Engine;
            let url = format!(
                "data:{kind};base64,{}",
                base64::engine::general_purpose::STANDARD.encode(&bytes)
            );
            markup = markup.replace(&format!("\"{href}\""), &format!("\"{url}\""));
        }
        let key = format!("{from}#svg@{}", range.start);
        let image = self.kept_picture(&key, || Some(markup.into_bytes()));
        if image.is_some() || !self.page {
            self.push(Block::Picture(image, *fit));
        }
    }

    /// The picture an `img`, an `image` (in SVG) or an `svg` element shows, if it shows one: an `svg` that draws, drawn whole
    /// (`drawing`); one that only holds a picture (a cover's page), that picture.
    /// The look of a block's first letter whose style is `first` (`::first-letter`), in a block whose style is `block`: floated as its
    /// book says, larger than text in a line is let be when it floats; an initial letter (`initial-letter: <size> <sink>`, CSS
    /// Inline 3 §7) at the left, as large as its cap height `size` lines makes it (its cap height taken as 0.7 em) and standing
    /// beside `sink` lines.
    pub(super) fn first_letter_look(&mut self, first: &Computed, block: &Computed, letters: &str) -> Span {
        let mut look = text_look(first, block.size);
        let base = block.size.max(1.0);
        match first.initial_letter {
            Some((size, sink)) => {
                const CAP: f32 = 0.7;
                let line = base * book::LEADING;
                let points = ((size - 1.0) * line + CAP * base) / CAP;
                look.scale = Some((points / base).clamp(1.0, FLOAT_LARGEST));
                look.float = Some(book::FloatSide::Left);
                look.initial = u8::try_from(sink).unwrap_or(1);
                look.float_margins = first.side_margins;
            }
            None if first.float_side.is_some() => {
                let scale = first.size / base;
                look.scale = ((scale - 1.0).abs() > 0.01).then(|| scale.clamp(0.6, FLOAT_LARGEST));
                look.float = first.float_side;
                look.float_margins = first.side_margins;
            }
            None => {}
        }
        self.with_face(look, first, letters)
    }

    /// Whether an element whose style is `computed` floats as a block: it floats, and is not in a table's cell (whose paragraphs are
    /// its text, with no boxes).
    pub(super) fn floats(&self, computed: &Computed) -> bool {
        computed.float_side.is_some() && self.cells == 0
    }

    /// A picture that floats (CSS 2.1 §9.5), or an item of a flex container (CSS Flexbox 1 §4: every child is a box): in a box of its
    /// own, its margins round it (`Builder::float`, `Builder::flex_row`).
    pub(super) fn floated_picture(&mut self, node: Node<'_, '_>, from: &str, computed: &Computed) {
        self.push(Block::Open(Box::new(book::BoxStyle {
            float: computed.float_side,
            basis: computed.flex_basis,
            margin: computed.margin,
            margin_share: computed.margin_share,
            ..book::BoxStyle::default()
        })));
        // a picture that is a flex item of a width given (`flex-basis`) and none of its own is as wide as its item (CSS Flexbox 1
        // §9.2: the item is the picture)
        let mut fit = computed.fit;
        if computed.flex_item && computed.flex_basis.is_some() && fit.width.is_none() {
            fit.width = Some((0.0, 1.0));
        }
        self.picture_of(node, from, &fit);
        self.push(Block::Close);
    }

    pub(super) fn picture_of(&mut self, node: Node<'_, '_>, from: &str, fit: &Fit) {
        if node.tag_name().name() == "svg" && draws(node) {
            self.drawing(node, from, fit);
            return;
        }
        let fit = &with_attributes(node, fit);
        let source = match node.tag_name().name() {
            "img" => attr(node, "src"),
            "image" => attr(node, "href"),
            _ => descendant(node, "image").and_then(|i| attr(i, "href")),
        };
        if let Some(source) = source {
            self.picture(from, source, fit);
        }
    }

    /// Lines of code, each a paragraph of its own: monospace, left, not stretched nor hyphenated, the spaces kept; an empty line is
    /// a space of one line.
    pub(super) fn code_lines<'l>(&mut self, lines: impl Iterator<Item = &'l str>, context: &Context<'_>) {
        let style = Style {
            align: Align::Left,
            loose: false,
            indent: false,
            indent_by: None,
            code: true,
            ..context.style.clone()
        };
        for line in lines {
            if line.trim().is_empty() {
                self.push(Block::Space(SIZE * book::LEADING));
            } else {
                self.push(Block::Paragraph {
                    spans: vec![Span {
                        text: code_text(line.trim_end()),
                        mono: true,
                        ..Span::default()
                    }],
                    style: style.clone(),
                });
            }
        }
    }

    /// The text of a listing set as lines: `br` and the edges of inner blocks break the line; the places the contents lead to are
    /// kept.
    pub(super) fn code_text_of(&mut self, node: Node<'_, '_>, text: &mut String, level: usize) {
        for c in node.children() {
            if c.is_text() {
                text.push_str(&c.text().unwrap_or("").replace('\n', " "));
                continue;
            }
            if !c.is_element() {
                continue;
            }
            self.anchor(c);
            let name = c.tag_name().name();
            match kind(name) {
                Kind::Skip => {}
                _ if name == "br" => text.push('\n'),
                _ if name == "math" => text.push_str(&crate::math::plain(c)),
                _ if level > MAX_DEPTH => text.push_str(&plain_text(c)),
                Kind::Inline => self.code_text_of(c, text, level + 1),
                Kind::Block => {
                    text.push('\n');
                    self.code_text_of(c, text, level + 1);
                    text.push('\n');
                }
            }
        }
    }

    /// The spans waiting become a paragraph (when there is text in them).
    pub(super) fn flush(&mut self, run: &mut Vec<Span>, context: &Context<'_>, indent: bool) {
        let spans = std::mem::take(run);
        if !spans.iter().any(|s| !s.text.trim().is_empty()) {
            return;
        }
        let mut spans = spans;
        if let Some(prefix) = self.prefix.take() {
            spans.splice(
                0..0,
                prefix.iter().map(|piece| Span {
                    text: piece.text.clone(),
                    ..generated_look(&context.span, piece)
                }),
            );
        }
        // a paragraph the book sets with no indent and no space above it, just after another such one: nothing on the page shows where
        // it begins (a book made by Calibre), so the layout may give it the core's indent (`Style::unmarked`); a line after `br` is no
        // new paragraph
        let unmarked = indent
            && context.style.loose
            && !context.style.indent
            && self.gap == 0.0
            && matches!(
                self.blocks
                    .iter()
                    .enumerate()
                    .rev()
                    .find(|(_, b)| !matches!(b, Block::Anchor { .. } | Block::Open(_) | Block::Close)),
                Some((at, Block::Paragraph { style, .. })) if style.loose && !style.code && at >= self.framed_at
            );
        self.push(Block::Paragraph {
            spans,
            style: Style {
                indent: context.style.indent && indent,
                unmarked,
                ..context.style.clone()
            },
        });
    }

    /// The children of a block element: text and inline elements gathered into paragraphs, block elements read in turn.
    pub(super) fn flow(&mut self, node: Node<'_, '_>, context: &Context<'_>, level: usize) {
        let mut run: Vec<Span> = Vec::new();
        let mut indent = true;
        let parent = context.computed.clone();
        // what the book's `::before` and `::after` give the element, at the start and the end of its text (`css::Cascade::generated`);
        // of an element that begins with a block, a line of its own before it, as a browser shows it (OpenStax's "Exercise:" above
        // the exercise's title), unless the book takes it out of the flow (Pro Git's marks of its lists floated beside the text, IDPF's
        // quotation mark placed in a corner): then at the start of that block's first paragraph, as a list's mark is
        if let Some(before) = &parent.before {
            if before.floats && begins_with_block(node, &parent, context) {
                let text = &before.text;
                let mark = if text.ends_with(char::is_whitespace) {
                    text.clone()
                } else {
                    format!("{text} ")
                };
                let mut prefix = self.prefix.take().unwrap_or_default();
                prefix.push(css::Generated {
                    text: mark,
                    ..before.clone()
                });
                self.prefix = Some(prefix);
            } else {
                add_text(&mut run, &before.text, &generated_look(&context.span, before));
            }
        }
        self.inline(node, (&context.span, &parent), &mut run, &mut indent, context, level);
        if let Some(after) = &parent.after {
            add_text(&mut run, &after.text, &generated_look(&context.span, after));
        }
        self.flush(&mut run, context, indent);
    }

    /// The children of `node` in the paragraph being gathered (`run`), in the style of the text `span` and the computed style of
    /// `node` (`parent`); a block element ends it.
    pub(super) fn inline(
        &mut self,
        node: Node<'_, '_>,
        (span, parent): (&Span, &Computed),
        run: &mut Vec<Span>,
        indent: &mut bool,
        context: &Context<'_>,
        level: usize,
    ) {
        for c in node.children() {
            if c.is_text() {
                if let Some(text) = c.text() {
                    // `text-transform`: a word starts after white space or at the start of the paragraph
                    let word_start = run
                        .last()
                        .and_then(|s| s.text.chars().last())
                        .is_none_or(char::is_whitespace);
                    let text = parent.transform.apply(text, word_start);
                    // `white-space: nowrap`: its spaces no place to break a line (`book::Unit::glue`), a run of them one
                    let text = if parent.nowrap { no_break(&text) } else { text };
                    // the block's first letter (`::first-letter`), with the marks before and after it, in its own look
                    if self.first_letter.is_some()
                        && let Some((lead, letter, rest)) = first_letter_of(&text)
                        && let Some((_, look)) = self.first_letter.take()
                    {
                        add_text(run, lead, span);
                        add_text(run, letter, &look);
                        add_text(run, rest, span);
                    } else {
                        add_text(run, &text, span);
                    }
                }
                continue;
            }
            if !c.is_element() {
                continue;
            }
            // the words before it counted only for an element with an id (a paragraph may hold thousands of elements)
            if attr(c, "id").is_some() {
                self.anchor_at(c, book::words_in_spans(run));
            }
            let name = c.tag_name().name();
            if level > MAX_DEPTH {
                add_text(run, &plain_text(c), span);
                continue;
            }
            let kind = kind(name);
            if kind == Kind::Skip {
                continue;
            }
            let computed = context.cascade.compute(c, parent);
            if computed.display == Some(Display::None) {
                continue;
            }
            // the book may make an inline element a block (`span { display: block }`) and a block inline (`div { display: inline }`)
            let block = match computed.display {
                _ if own_way(name) => kind == Kind::Block,
                Some(Display::Inline) => false,
                Some(Display::Block | Display::ListItem | Display::Table) => true,
                _ => kind == Kind::Block,
            };
            match name {
                "nav" if self.page => {}
                "br" => {
                    self.flush(run, context, *indent);
                    *indent = false;
                }
                // a picture in a sentence (text beside it in its paragraph): a piece of the line, as CSS lays an inline `img`
                // out; alone in its paragraph, a block between the text's blocks, centred, as before (a line holding only it)
                "img"
                    if !matches!(
                        computed.display,
                        Some(Display::Block | Display::ListItem | Display::Table)
                    ) && text_beside(c) =>
                {
                    if let Some(href) = attr(c, "src")
                        && let Some(image) = self.read_picture(context.path, href)
                    {
                        let fit = with_attributes(c, &computed.fit);
                        let size = crate::inline::font_of(span, &context.style).size;
                        match book::inline_picture_size(image.as_ref(), &fit) {
                            // a picture floated and taller than a line: a float beside several lines (CSS 2.1 §9.5)
                            Some((_, h)) if size > 0.0 && h / size > book::FLOAT_AT_MOST && self.floats(&computed) => {
                                self.flush(run, context, *indent);
                                self.floated_picture(c, context.path, &computed);
                            }
                            Some((w, h)) if size > 0.0 => {
                                let unaligned = computed.picture_align == crate::css::PictureAlign::Unset;
                                // its ink looked for only when the reader may align it by it
                                let ink = (unaligned && h / size <= book::ALIGNED_AT_MOST)
                                    .then(|| image.as_ref().and_then(ink_rows))
                                    .flatten();
                                run.push(Span {
                                    text: OBJECT.to_string(),
                                    picture: Some(std::sync::Arc::new(book::InlinePicture {
                                        image,
                                        width: w / size,
                                        height: h / size,
                                        rise: picture_rise(computed.picture_align, h, size),
                                        unaligned,
                                        ink,
                                    })),
                                    formula: None,
                                    ..span.clone()
                                })
                            }
                            _ => {
                                self.flush(run, context, *indent);
                                self.picture_of(c, context.path, &computed.fit);
                            }
                        }
                    }
                }
                "img" | "image" | "svg" => {
                    self.flush(run, context, *indent);
                    if self.floats(&computed) || (computed.flex_item && self.cells == 0) {
                        self.floated_picture(c, context.path, &computed);
                    } else {
                        self.picture_of(c, context.path, &computed.fit);
                    }
                }
                "math" => {
                    let style = inline_style(c, span, &computed, context.computed.size);
                    let style = self.with_face(style, &computed, &context.letters);
                    self.formula(c, &style, run, indent, context, block);
                }
                // EPUB 3.0's `epub:switch`: the case in MathML (which is read now), else the default; never both
                "switch" if c.tag_name().namespace() == Some(OPS) => {
                    if let Some(chosen) = switch_case(c) {
                        self.inline(chosen, (span, &computed), run, indent, context, level + 1);
                    }
                }
                _ if !block => {
                    let style = inline_style(c, span, &computed, context.computed.size);
                    let mut style = self.with_face(style, &computed, &context.letters);
                    if name == "a"
                        && let Some(link) = self.link_of(c, context.path)
                    {
                        style.link = Some(link);
                    }
                    // the room its margin, border and padding leave on its sides (CSS 2.1 §10.3.1), outside its ::before and ::after
                    let (start, end) = inline_room(&computed);
                    if start > 0.0 {
                        run.push(Span {
                            text: String::new(),
                            gap_before: start,
                            ..style.clone()
                        });
                    }
                    if let Some(before) = &computed.before {
                        add_text(run, &before.text, &generated_look(&style, before));
                    }
                    self.inline(c, (&style, &computed), run, indent, context, level + 1);
                    if let Some(after) = &computed.after {
                        add_text(run, &after.text, &generated_look(&style, after));
                    }
                    if end > 0.0 {
                        run.push(Span {
                            text: String::new(),
                            gap_after: end,
                            ..style.clone()
                        });
                    }
                }
                _ => {
                    self.flush(run, context, *indent);
                    *indent = true;
                    self.element(c, computed, context, level + 1);
                }
            }
        }
    }

    /// The formula of `node` (`math::formula`), made once for the same markup (`formulas`): it is read from the element alone, its
    /// attributes and its content, and the markup with its namespace is all of these.
    pub(super) fn formula_of(&mut self, node: Node<'_, '_>) -> crate::math::Formula {
        let markup = node
            .document()
            .input_text()
            .get(node.range())
            .filter(|m| m.len() <= FORMULA_KEPT_AT_MOST);
        let Some(markup) = markup else {
            return crate::math::formula(node);
        };
        let key = (
            node.tag_name().namespace().unwrap_or_default().to_string(),
            markup.to_string(),
        );
        if let Some(known) = self.formulas.get(&key) {
            return known.clone();
        }
        let formula = crate::math::formula(node);
        if self.formulas.len() >= KEEP_FORMULAS {
            self.formulas.clear();
        }
        self.formulas.insert(key, formula.clone());
        formula
    }

    /// A formula (`math`, `node`) in the paragraph being gathered, in the style of the text `span`: laid out (`crate::math`), a span
    /// that draws it; else its linear text, scripts as raised and lowered spans. One that is a block (`display="block"`, or made one by the book's
    /// style) is a centred paragraph of its own; a line break in it (between the rows of a table that is the whole formula)
    /// ends a paragraph as `br` does.
    pub(super) fn formula(
        &mut self,
        node: Node<'_, '_>,
        span: &Span,
        run: &mut Vec<Span>,
        indent: &mut bool,
        context: &Context<'_>,
        block: bool,
    ) {
        let formula = self.formula_of(node);
        let block = block || formula.block;
        let centred;
        let context = if block {
            self.flush(run, context, *indent);
            *indent = false;
            centred = Context {
                style: Style {
                    align: Align::Center,
                    loose: false,
                    indent: false,
                    indent_by: None,
                    ..context.style.clone()
                },
                ..context.clone()
            };
            &centred
        } else {
            context
        };
        let pieces = if let Some(laid) = formula.laid {
            run.push(Span {
                text: laid.text.clone(),
                formula: Some(laid),
                ..span.clone()
            });
            Vec::new()
        } else {
            formula.pieces
        };
        for piece in pieces {
            match piece {
                Piece::Break => {
                    self.flush(run, context, *indent);
                    *indent = false;
                }
                Piece::Text { text, position, look } => {
                    let style = Span {
                        raised: span.raised || position == Position::Raised,
                        lowered: span.lowered || position == Position::Lowered,
                        bold: span.bold || look.bold,
                        italic: span.italic || look.italic,
                        ..span.clone()
                    };
                    add_text(run, &text, &style);
                }
            }
        }
        if block {
            self.flush(run, context, false);
        }
    }

    /// A block element, `computed` its style from the cascade.
    pub(super) fn element(&mut self, node: Node<'_, '_>, computed: Computed, context: &Context<'_>, level: usize) {
        let name = node.tag_name().name();
        if computed.break_before {
            self.page_break();
        }
        // the element's box (`boxes`), not in a table's cell (its paragraphs are the cell's text)
        let boxed = self.cells == 0;
        self.gap = self.gap.max(computed.margin[0]);
        let mut style = block_style(&context.style, &computed, context.style.clone());
        if let Some(lang) = own_lang(node) {
            style.lang = Some(lang);
        }
        // a box its book draws lines round (OpenStax's notes): its frame opens after its margin and before its padding, and closes
        // after its padding below; not a table's lines, a line's, a picture's (their own), nor a block inside a table's cell (the
        // cell's paragraphs are its text, not blocks laid out)
        // its background under the whole box, its padding and the space between its blocks too, with lines or without (a block of
        // code keeps its backdrop as the reader asks for it, `book::set_code_backdrop`, not always)
        let fill = computed.background.filter(|_| name != "pre" && !computed.mono_own);
        let framed = self.styled
            && self.cells == 0
            && (computed.border.iter().any(Option::is_some) || fill.is_some())
            && !matches!(name, "table" | "hr" | "img" | "image" | "svg" | "html" | "body");
        if boxed {
            // its lines and background drawn by the layout round the box (`book::Builder::open_frame`) when it is framed
            let mut own = box_of(&computed);
            (own.edges, own.background) = if framed {
                (computed.border, fill)
            } else {
                ([None; 4], None)
            };
            self.push(Block::Open(Box::new(own)));
            if framed {
                self.framed_at = self.blocks.len();
            }
        }
        // a line above keeps the margins above it and inside it apart (CSS 2.1 §8.3.1); with none they still collapse
        if framed && computed.border[0].is_some() {
            self.gap = 0.0;
        }
        let inner_bottom_line = computed.border[2].is_some();
        // padding above and below: space that does not collapse with the margins
        if computed.padding[0] > 0.0 {
            self.gap = 0.0;
            self.push(Block::Space(computed.padding[0]));
        }
        let after = computed.margin[2];
        let (padding_after, break_after) = (computed.padding[2], computed.break_after);
        let letters = letters_of(node);
        let span = self.with_face(text_look(&computed, computed.size), &computed, &letters);
        // its first letter's look (`::first-letter`), for the first letter its text meets; not one already asked for above it
        if self.first_letter.is_none()
            && let Some(first) = computed.first_letter.as_deref()
        {
            let look = self.first_letter_look(first, &computed, &letters);
            self.first_letter = Some((level, look));
        }
        let inner = Context {
            style: style.clone(),
            insets: book::nested(&context.insets, &box_of(&computed)),
            span,
            computed,
            letters,
            ..context.clone()
        };
        let with = |style: Style| Context { style, ..inner.clone() };
        match name {
            // a heading of several lines (Standard Ebooks' chapters: the number an `h2`, the title a `p`): every line kept with what
            // follows it, as a heading is, so that the group is not parted from the text or the picture after it
            "hgroup" => self.flow(
                node,
                &with(Style {
                    keep: true,
                    ..style.clone()
                }),
                level,
            ),
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                let depth = match name {
                    "h1" => 1,
                    "h2" => 2,
                    _ => 3,
                };
                if self.page && matches!(name, "h1" | "h2" | "h3") {
                    let title: String = plain_text(node).chars().take(MAX_TITLE).collect();
                    if !title.is_empty() {
                        self.push(Block::Mark {
                            depth: depth - 1,
                            title,
                        });
                    }
                }
                // the heading's size, weight and keeping with the next line are ours; its alignment, indent, margins the cascade's
                let heading = Style {
                    before: 0.0,
                    after: 0.0,
                    loose: false,
                    // its language its own or its parent's, as any block's
                    lang: style.lang.clone(),
                    ..block_style(&context.style, &inner.computed, Style::heading(depth))
                };
                self.flow(node, &with(heading), level);
            }
            "ul" | "ol" => {
                // the mark of each item: `list-style-type` (our sheets: a disc, a number for `ol`), or an `ol`'s `type`; numbered from
                // `start`, down when `reversed`, an item's `value` setting its number
                let count = children(node, "li").count() as i64;
                let reversed = name == "ol" && node.has_attribute("reversed");
                let mut number: i64 = attr(node, "start")
                    .and_then(|s| s.trim().parse().ok())
                    .unwrap_or(if reversed { count } else { 1 });
                let typed = attr(node, "type").and_then(|t| match t.trim() {
                    "1" => Some(Marker::Decimal),
                    "a" => Some(Marker::LowerAlpha),
                    "A" => Some(Marker::UpperAlpha),
                    "i" => Some(Marker::LowerRoman),
                    "I" => Some(Marker::UpperRoman),
                    _ => None,
                });
                for item in children(node, "li") {
                    self.anchor(item);
                    let own = inner.cascade.compute(item, &inner.computed);
                    if own.display == Some(Display::None) {
                        continue;
                    }
                    self.gap = self.gap.max(own.margin[0]);
                    if self.cells == 0 {
                        self.push(Block::Open(Box::new(book::BoxStyle {
                            edges: [None; 4],
                            background: None,
                            ..box_of(&own)
                        })));
                    }
                    if let Some(value) = attr(item, "value").and_then(|v| v.trim().parse().ok()) {
                        number = value;
                    }
                    let mark = typed.unwrap_or(own.marker).of(number);
                    self.prefix = (!mark.is_empty()).then(|| {
                        vec![css::Generated {
                            text: mark,
                            bold: None,
                            italic: None,
                            floats: true,
                        }]
                    });
                    number += if reversed { -1 } else { 1 };
                    let style = Style {
                        loose: false,
                        ..block_style(&style, &own, style.clone())
                    };
                    let after = own.margin[2];
                    // the item's own look (its class may name a face, make it bold), not only the list's
                    let letters = letters_of(item);
                    let span = self.with_face(text_look(&own, own.size), &own, &letters);
                    self.flow(
                        item,
                        &Context {
                            style,
                            insets: book::nested(&inner.insets, &box_of(&own)),
                            span,
                            computed: own,
                            letters,
                            ..inner.clone()
                        },
                        level,
                    );
                    self.prefix = None;
                    if self.cells == 0 {
                        self.push(Block::Close);
                    }
                    self.gap = self.gap.max(after);
                }
            }
            "pre" => {
                let text = listing_text(node);
                self.code_lines(text.lines(), &inner);
            }
            // a listing that only the style sheet sets in a monospace font: a paragraph a line, or a block of lines broken by `br`
            "p" | "div" if inner.computed.mono_own => {
                let mut text = String::new();
                self.code_text_of(node, &mut text, level);
                let lines: Vec<String> = text
                    .split('\n')
                    .map(|line| {
                        // spaces in HTML's text run together, the book's no-break ones (its indents) stay
                        let mut joined = String::new();
                        for word in line.split([' ', '\t', '\r']).filter(|w| !w.is_empty()) {
                            if !joined.is_empty() {
                                joined.push(' ');
                            }
                            joined.push_str(word);
                        }
                        joined
                    })
                    .collect();
                // the line breaks put before and after inner blocks leave no empty line at the ends
                let first = lines.iter().position(|l| !l.is_empty()).unwrap_or(lines.len());
                let last = lines.iter().rposition(|l| !l.is_empty()).map_or(first, |l| l + 1);
                self.code_lines(lines[first..last].iter().map(String::as_str), &inner);
            }
            // a line in a book with style sheets (HTML's look); the space of before in one with none
            "hr" if self.styled => self.push(Block::Rule(style.clone())),
            "hr" => self.push(Block::Space(SIZE)),
            "table" => {
                // its caption above it, then the table as a grid
                if let Some(caption) = child(node, "caption") {
                    let own = inner.cascade.compute(caption, &inner.computed);
                    if own.display != Some(Display::None) {
                        self.element(caption, own, &inner, level + 1);
                    }
                }
                for c in node.descendants().filter(|n| n.is_element()) {
                    self.anchor(c);
                }
                self.keep_caption();
                let mut table = crate::fb2::table_of(node, inner.insets.left.max(0.0), |cell| {
                    self.cell_paragraphs(node, cell, &inner, level)
                });
                // its columns right to left when it is written so (its own `dir`, or the direction it stands in)
                table.rtl = match attr(node, "dir").map(str::trim) {
                    Some(d) if d.eq_ignore_ascii_case("rtl") => true,
                    Some(d) if d.eq_ignore_ascii_case("ltr") => false,
                    _ => inner.style.rtl,
                };
                // a book with style sheets draws the lines and backgrounds they give, as a browser does; HTML's `border="1"` puts
                // a line round the table and every cell that has none of its own
                if self.styled {
                    table.own_lines = true;
                    table.frame = inner.computed.border;
                    table.spacing = (!inner.computed.border_collapse).then_some(inner.computed.border_spacing);
                    let ruled = attr(node, "border")
                        .and_then(|b| b.trim().trim_end_matches("px").parse::<f32>().ok())
                        .filter(|b| *b > 0.0);
                    if let Some(width) = ruled {
                        let line = |width: f32| {
                            Some(book::Edge {
                                colour: ATTRIBUTE_LINE,
                                width: (width * 0.75).min(THICKEST_ATTRIBUTE_LINE),
                            })
                        };
                        for (side, frame) in table.frame.iter_mut().enumerate() {
                            *frame = frame.or(line(width));
                            for cell in table.rows.iter_mut().flat_map(|r| &mut r.cells) {
                                cell.edges[side] = cell.edges[side].or(line(1.0));
                            }
                        }
                    }
                }
                self.push(Block::Table(table));
            }
            "img" | "image" | "svg" => self.picture_of(node, context.path, &inner.computed.fit),
            "figcaption" | "caption" => self.flow(
                node,
                &with(Style {
                    loose: false,
                    ..style.clone()
                }),
                level,
            ),
            _ => self.flow(node, &inner, level),
        }
        if framed {
            // the padding below is inside the frame, and with a line below the margin of the last block inside too (with none it
            // collapses with the frame's own margin below, as above)
            if inner_bottom_line {
                self.gap = 0.0;
            }
            if padding_after > 0.0 {
                self.gap = 0.0;
                self.push(Block::Space(padding_after));
            }
        } else if padding_after > 0.0 {
            self.gap = 0.0;
            self.push(Block::Space(padding_after));
        }
        if boxed {
            self.push(Block::Close);
            if framed {
                self.framed_at = self.blocks.len();
            }
        }
        // a first letter asked for here and never met (a block with no letter) is not given to the next
        if self.first_letter.as_ref().is_some_and(|(at, _)| *at == level) {
            self.first_letter = None;
        }
        self.gap = self.gap.max(after);
        if break_after {
            self.page_break();
        }
    }

    /// The paragraphs of `cell`, a cell of `table` (whose context is `context`): read as the text of the book is, through the
    /// cascade from the table down to the cell (its row, the row's group), so that its spans have the looks of the book's (bold,
    /// italic, scripts, faces, a formula laid out); a block inside it a paragraph of it, a table inside it a paragraph a row (in
    /// `paragraphs`; `blocks` keeps them as made, a picture and a drawing among them). A cell the book hides has none; one in a table nested deeper than `MAX_TABLE_NESTING` is its
    /// plain text.
    pub(super) fn cell_paragraphs(
        &mut self,
        table: Node<'_, '_>,
        cell: Node<'_, '_>,
        context: &Context<'_>,
        level: usize,
    ) -> CellRead {
        if self.cells >= MAX_TABLE_NESTING || level > MAX_DEPTH {
            return CellRead::plain(vec![vec![Span {
                text: plain_text(cell),
                ..context.span.clone()
            }]]);
        }
        let mut path: Vec<Node<'_, '_>> = cell.ancestors().take_while(|a| *a != table).collect();
        path.reverse();
        let mut computed = context.computed.clone();
        // the lines and the background the cell, its row and its rows' group give (`cell_edges`)
        let (mut edges, mut shade) = ([None; 4], None);
        for node in path {
            computed = context.cascade.compute(node, &computed);
            if computed.display == Some(Display::None) {
                return CellRead::plain(Vec::new());
            }
            for (side, line) in cell_edges(node, cell, &computed.border).into_iter().enumerate() {
                edges[side] = line.or(edges[side]);
            }
            shade = computed.background.or(shade);
        }
        // a cell's width is the grid's to give
        computed.width = None;
        let mut style = block_style(&context.style, &computed, context.style.clone());
        if let Some(lang) = own_lang(cell) {
            style.lang = Some(lang);
        }
        let letters = letters_of(cell);
        let span = self.with_face(text_look(&computed, computed.size), &computed, &letters);
        let inner = Context {
            style,
            insets: book::nested(&context.insets, &box_of(&computed)),
            span,
            computed,
            letters,
            ..context.clone()
        };
        // what the cell makes is gathered apart from the book's blocks
        let blocks = std::mem::take(&mut self.blocks);
        let gap = std::mem::take(&mut self.gap);
        let prefix = self.prefix.take();
        self.cells += 1;
        self.flow(cell, &inner, level + 1);
        self.cells -= 1;
        let made = std::mem::replace(&mut self.blocks, blocks);
        self.gap = gap;
        self.prefix = prefix;
        // the blocks as made, kept for the cell's layout as a box (`book::Cell::blocks`); its paragraphs below as laid out today
        let kept = made.clone();
        let mut out = Vec::new();
        for block in made {
            match block {
                Block::Paragraph { spans, style } => out.push(
                    spans
                        .into_iter()
                        .map(|s| Span {
                            bold: s.bold || style.bold,
                            italic: s.italic != style.italic,
                            ..s
                        })
                        .collect(),
                ),
                Block::Table(table) => {
                    for row in table.rows {
                        let mut line: Vec<Span> = Vec::new();
                        for spans in row.cells.into_iter().flat_map(|c| c.paragraphs) {
                            if !line.is_empty() {
                                line.push(Span {
                                    text: " ".to_string(),
                                    ..context.span.clone()
                                });
                            }
                            line.extend(spans);
                        }
                        out.push(line);
                    }
                }
                _ => {}
            }
        }
        CellRead {
            paragraphs: out,
            blocks: kept,
            edges,
            shade,
        }
    }

    /// A page break the book's style asks for (`page-break-before: always`): a new page, unless nothing has been put on this one yet
    /// (a part starts on a page of its own already).
    pub(super) fn page_break(&mut self) {
        let shown = self
            .blocks
            .iter()
            .rev()
            .take_while(|b| !matches!(b, Block::NewPage | Block::Break))
            .any(|b| {
                matches!(
                    b,
                    Block::Paragraph { .. } | Block::Picture(..) | Block::Table(_) | Block::Cover(_)
                )
            });
        if shown {
            self.push(Block::Break);
        }
    }

    /// A short paragraph just before a table (its caption, which many books set as a paragraph of its own: "Table 14.1. ...") kept on
    /// a page with the table's start, as a heading is with its next line: it was left alone at the foot of a page once the book's
    /// margins made room above it.
    pub(super) fn keep_caption(&mut self) {
        let framed_at = self.framed_at;
        let last = self.blocks.iter_mut().enumerate().rev().find(|(_, b)| {
            !matches!(
                b,
                Block::Space(_) | Block::Mark { .. } | Block::Anchor { .. } | Block::Open(_) | Block::Close
            )
        });
        if let Some((at, Block::Paragraph { spans, style })) = last
            && at >= framed_at
            && spans.iter().map(|s| s.text.chars().count()).sum::<usize>() <= MAX_CAPTION
        {
            style.keep = true;
        }
    }

    /// One part of the order: a new page, the lines of the contents that lead to it, its text.
    pub(super) fn part(&mut self, path: &str, lines: Vec<TocLine>, cover: Option<&str>) {
        let Source::Archive(archive) = self.source else {
            return;
        };
        // a part begins as a reader that begins with it: what the last one left (the space after it, a list's mark, a frame, a first
        // letter's look) is let go, as the new page it begins on lets it go; so a part reads the same on whichever reader, after
        // whichever part (`read_parts`)
        self.fonts = self.fonts.for_next_part();
        self.written_pictures = 0;
        self.gap = 0.0;
        self.framed_at = 0;
        self.prefix = None;
        self.cells = 0;
        self.first_letter = None;
        let text = match part(archive, path) {
            Ok(text) => text,
            Err(_) => {
                self.missing(path, lines);
                return;
            }
        };
        let mut mended = None;
        let Ok((document, parsed)) = crate::xml::parse_or_mend(&text, &mut mended) else {
            self.missing(path, lines);
            return;
        };
        let root = document.root_element();
        // an SVG content document (EPUB 3): the whole page is the drawing
        if root.tag_name().name() == "svg" {
            self.svg_page(root, path, lines, parsed);
            return;
        }
        let body = descendant(root, "body").unwrap_or(root);
        // a page that only shows the cover, which is the book's first page already
        if let Some(cover) = cover
            && plain_text(body).is_empty()
        {
            let shows: Vec<String> = body
                .descendants()
                .filter_map(|n| match n.tag_name().name() {
                    "img" => attr(n, "src"),
                    "image" => attr(n, "href"),
                    _ => None,
                })
                .map(|h| target(path, h).0)
                .collect();
            if shows.iter().all(|s| s == cover) {
                self.marks(lines.into_iter().map(|l| (l.depth, l.title)));
                return;
            }
        }
        if !self.blocks.is_empty() || self.after_text {
            self.push(Block::NewPage);
        }
        let ids: HashSet<&str> = body.descendants().filter_map(|n| attr(n, "id")).collect();
        self.places.clear();
        let mut here = Vec::new();
        for line in lines {
            match line.fragment {
                Some(id) if ids.contains(id.as_str()) => {
                    self.places.entry(id).or_default().push((line.depth, line.title));
                }
                _ => here.push((line.depth, line.title)),
            }
        }
        self.marks(here.into_iter());
        if parsed != crate::xml::Parsed::Whole && book::show_mended() {
            // the markup did not parse and was mended (`xml::mend`): said when the reader asked for it (`book::set_show_mended`)
            self.push(book::mended_line());
        }
        self.read_body(root, body, path);
        if parsed == crate::xml::Parsed::Cut && book::show_cut() {
            self.push(book::cut_line());
        }
        // a place that was never met leads to the end of the part
        let left: Vec<(usize, String)> = self.places.drain().flat_map(|(_, lines)| lines).collect();
        self.marks(left.into_iter());
    }

    /// A part that is an SVG content document: a page of its own that is the drawing, as an inline `<svg>` is one (`drawing`), after the
    /// lines of the contents that name it.
    fn svg_page(&mut self, root: Node<'_, '_>, path: &str, lines: Vec<TocLine>, parsed: crate::xml::Parsed) {
        if !self.blocks.is_empty() || self.after_text {
            self.push(Block::NewPage);
        }
        self.marks(lines.into_iter().map(|l| (l.depth, l.title)));
        if parsed != crate::xml::Parsed::Whole && book::show_mended() {
            self.push(book::mended_line());
        }
        self.part_css.clear();
        self.drawing(root, path, &Fit::default());
    }

    pub(super) fn marks(&mut self, lines: impl Iterator<Item = (usize, String)>) {
        for (depth, title) in lines {
            self.push(Block::Mark { depth, title });
        }
    }

    /// A part that could not be read: said on its page, so the reader knows text is missing.
    pub(super) fn missing(&mut self, path: &str, lines: Vec<TocLine>) {
        if !self.blocks.is_empty() || self.after_text {
            self.push(Block::NewPage);
        }
        self.marks(lines.into_iter().map(|l| (l.depth, l.title)));
        self.push(Block::Paragraph {
            spans: vec![Span {
                text: format!("[a part of the book could not be read: {path}]"),
                italic: true,
                ..Span::default()
            }],
            style: Style::verse(),
        });
    }
}

/// Whether the first thing in an element (past white space) is a block (`<li><p>`, or an inline element the book's sheet makes one:
/// Pro Git's `<li><span class="principal">`), as `Reader::inline` tells one: by the cascade's `display`, else by its name.
pub(super) fn begins_with_block(node: Node<'_, '_>, computed: &Computed, context: &Context<'_>) -> bool {
    let Some(first) = node
        .children()
        .find(|c| c.is_element() || c.text().is_some_and(|t| !t.trim().is_empty()))
    else {
        return false;
    };
    if !first.is_element() {
        return false;
    }
    let name = first.tag_name().name();
    let kind = kind(name);
    match context.cascade.compute(first, computed).display {
        _ if own_way(name) => kind == Kind::Block,
        Some(Display::Inline) => false,
        Some(Display::Block | Display::ListItem | Display::Table) => true,
        _ => kind == Kind::Block,
    }
}

/// Whether an inline `svg` draws something of its own (a shape, text), and is not only the frame of a picture (`<image>`), as a
/// cover's page is.
pub(super) fn draws(svg: Node<'_, '_>) -> bool {
    svg.descendants().skip(1).filter(|n| n.is_element()).any(|n| {
        !matches!(
            n.tag_name().name(),
            "image" | "g" | "title" | "desc" | "metadata" | "defs" | "style"
        )
    })
}

/// Whether an element is a note: an `aside`, or one whose `epub:type` or `role` names a footnote, an endnote or a note.
pub(super) fn is_note(node: Node<'_, '_>) -> bool {
    node.tag_name().name() == "aside"
        || [attr(node, "type"), attr(node, "role")]
            .iter()
            .flatten()
            .flat_map(|k| k.split_whitespace())
            .any(|k| {
                matches!(
                    k,
                    "footnote" | "endnote" | "rearnote" | "note" | "doc-footnote" | "doc-endnote"
                )
            })
}

/// The text of an element as it is written (a style sheet), its spaces kept.
pub(super) fn plain_text_raw(node: Node<'_, '_>) -> String {
    node.descendants()
        .filter(|n| n.is_text())
        .filter_map(|n| n.text())
        .collect()
}
