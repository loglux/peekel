//! An EPUB's package: whether a file is one, its container and OPF, its manifest and spine, its contents (nav or NCX), its cover,
//! title and author, the direction its pages turn, the fonts it hides.

#[allow(unused_imports)]
use super::*;

/// Whether the name says EPUB, or, for a file with no extension, its first bytes (`sniff`).
pub fn is_epub(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("epub"))
        || crate::sniff::sniffed(path) == Some(crate::sniff::Sniffed::Epub)
}

/// Whether an archive is an EPUB: its `mimetype` says so.
pub fn is_epub_archive(archive: &Archive<'_>) -> bool {
    archive
        .text("mimetype", 64)
        .is_some_and(|m| m.trim().starts_with("application/epub+zip"))
}

/// A line of the book's contents: the part it leads to, the place in it (an id), its depth and its title.
#[derive(Clone)]
pub(super) struct TocLine {
    pub(super) path: String,
    pub(super) fragment: Option<String>,
    pub(super) depth: usize,
    pub(super) title: String,
}

/// What the package says: the order of the parts, the cover, where the contents are, and the description of the book.
pub(super) struct Package {
    pub(super) spine: Vec<String>,
    pub(super) cover: Option<String>,
    pub(super) nav: Option<String>,
    pub(super) ncx: Option<String>,
    /// Title, authors, language, publisher, date, identifier.
    pub(super) rows: Vec<(String, String)>,
    pub(super) pictures: usize,
    /// The book's unique identifier (the `dc:identifier` the package's `unique-identifier` names) and all its identifiers, as
    /// written: the keys to its obfuscated fonts (`book_fonts::Keys`).
    pub(super) unique_id: Option<String>,
    pub(super) identifiers: Vec<String>,
    /// Its first `dc:language` (a BCP 47 tag).
    pub(super) lang: Option<String>,
    /// Its pages turn from right to left (the spine's `page-progression-direction="rtl"`: a book in Arabic, Hebrew, vertical
    /// Japanese).
    pub(super) rtl: bool,
}

/// A path in a link with its `%20` and the like decoded.
pub(super) fn unescape(href: &str) -> String {
    let bytes = href.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && let Some(value) = bytes
                .get(i + 1..i + 3)
                .and_then(|h| std::str::from_utf8(h).ok())
                .and_then(|h| u8::from_str_radix(h, 16).ok())
        {
            out.push(value);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// A link (`text/ch1.xhtml#p5`) from the part at `from`: the path of the part it leads to and the place in it.
pub(super) fn target(from: &str, href: &str) -> (String, Option<String>) {
    let (file, fragment) = match href.split_once('#') {
        Some((file, fragment)) => (file, Some(fragment.to_string()).filter(|f| !f.is_empty())),
        None => (href, None),
    };
    let path = if file.is_empty() {
        from.to_string()
    } else {
        resolve(from, &unescape(file))
    };
    (path, fragment)
}

/// The named entities of HTML that books use, as their letters (XML knows only five).
pub(super) fn entity(name: &str) -> Option<char> {
    let code = match name {
        "nbsp" => 0xA0,
        "shy" => 0xAD,
        "mdash" => 0x2014,
        "ndash" => 0x2013,
        "hellip" => 0x2026,
        "laquo" => 0xAB,
        "raquo" => 0xBB,
        "lsaquo" => 0x2039,
        "rsaquo" => 0x203A,
        "ldquo" => 0x201C,
        "rdquo" => 0x201D,
        "lsquo" => 0x2018,
        "rsquo" => 0x2019,
        "bdquo" => 0x201E,
        "sbquo" => 0x201A,
        "copy" => 0xA9,
        "reg" => 0xAE,
        "trade" => 0x2122,
        "thinsp" => 0x2009,
        "ensp" => 0x2002,
        "emsp" => 0x2003,
        "zwnj" => 0x200C,
        "zwj" => 0x200D,
        "middot" => 0xB7,
        "bull" => 0x2022,
        "deg" => 0xB0,
        "times" => 0xD7,
        "divide" => 0xF7,
        "minus" => 0x2212,
        "plusmn" => 0xB1,
        "para" => 0xB6,
        "sect" => 0xA7,
        "dagger" => 0x2020,
        "Dagger" => 0x2021,
        "prime" => 0x2032,
        "Prime" => 0x2033,
        "frac12" => 0xBD,
        "frac14" => 0xBC,
        "frac34" => 0xBE,
        "euro" => 0x20AC,
        "pound" => 0xA3,
        "cent" => 0xA2,
        "yen" => 0xA5,
        "iexcl" => 0xA1,
        "iquest" => 0xBF,
        "szlig" => 0xDF,
        "agrave" => 0xE0,
        "aacute" => 0xE1,
        "acirc" => 0xE2,
        "auml" => 0xE4,
        "ccedil" => 0xE7,
        "egrave" => 0xE8,
        "eacute" => 0xE9,
        "ecirc" => 0xEA,
        "euml" => 0xEB,
        "iacute" => 0xED,
        "icirc" => 0xEE,
        "iuml" => 0xEF,
        "ntilde" => 0xF1,
        "oacute" => 0xF3,
        "ocirc" => 0xF4,
        "ouml" => 0xF6,
        "uacute" => 0xFA,
        "ucirc" => 0xFB,
        "uuml" => 0xFC,
        "Eacute" => 0xC9,
        "Agrave" => 0xC0,
        "Ouml" => 0xD6,
        "Uuml" => 0xDC,
        "Auml" => 0xC4,
        _ => return None,
    };
    char::from_u32(code)
}

/// An XHTML or XML part made ready for the XML parser: the DOCTYPE cut out, HTML's named entities put as letters (an unknown one is
/// shown as it was written).
pub fn prepare(text: &str) -> String {
    let text = text.trim_start_matches('\u{FEFF}');
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    // the DOCTYPE, with or without a subset in brackets
    if let Some(at) = rest.find("<!DOCTYPE").or_else(|| rest.find("<!doctype")) {
        out.push_str(&rest[..at]);
        let after = &rest[at..];
        let close = after.find('>').unwrap_or(after.len());
        let end = match after[..close].find('[') {
            Some(_) => after.find("]>").map_or(after.len(), |e| e + 2),
            None => (close + 1).min(after.len()),
        };
        rest = &after[end..];
    }
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        let after = &rest[at + 1..];
        let name_end = after
            .char_indices()
            .take(12)
            .find(|(_, c)| !c.is_ascii_alphanumeric() && *c != '#');
        match name_end {
            Some((i, ';')) if i > 0 => {
                let name = &after[..i];
                if name.starts_with('#') || matches!(name, "amp" | "lt" | "gt" | "quot" | "apos") {
                    out.push('&');
                    out.push_str(name);
                    out.push(';');
                } else if let Some(c) = entity(name) {
                    out.push(c);
                } else {
                    out.push_str("&amp;");
                    out.push_str(name);
                    out.push(';');
                }
                rest = &after[i + 1..];
            }
            _ => {
                out.push_str("&amp;");
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

/// A part of the archive as text ready for the parser.
pub(super) fn part(archive: &Archive<'_>, name: &str) -> Result<String, DecodeError> {
    Ok(prepare(&decode_text(&archive.read(name, MAX_PART)?)?))
}

/// Whether the book is locked by DRM: Adobe's `rights.xml`, or an encrypted part whose cipher is not one of the two that only hide
/// fonts (IDPF's and Adobe's obfuscation, which every reader undoes).
pub(super) fn protected(archive: &Archive<'_>) -> bool {
    if archive.contains("META-INF/rights.xml") {
        return true;
    }
    let Ok(text) = part(archive, "META-INF/encryption.xml") else {
        return false;
    };
    let Ok(document) = crate::xml::parse(&text) else {
        return true;
    };
    document
        .descendants()
        .filter(|n| n.is_element() && n.tag_name().name() == "EncryptionMethod")
        .filter_map(|n| attr(n, "Algorithm"))
        .any(|a| a != "http://www.idpf.org/2008/embedding" && a != "http://ns.adobe.com/pdf/enc#RC")
}

/// The package of the book: found by `META-INF/container.xml`, read.
/// The texts of the elements `name` (`title`, `creator`, ...) of the package's metadata, each cut to `MAX_TITLE` characters.
pub(super) fn values(metadata: Node<'_, '_>, name: &str) -> Vec<String> {
    children(metadata, name)
        .map(plain_text)
        .filter(|t| !t.is_empty())
        .map(|t| t.chars().take(MAX_TITLE).collect())
        .collect()
}

/// The path of the package (the OPF) that `container.xml` names.
pub(super) fn package_path(container: &str) -> Result<String, DecodeError> {
    let container = crate::xml::parse(container)?;
    descendant(container.root_element(), "rootfile")
        .and_then(|r| attr(r, "full-path"))
        .map(|p| resolve("", &unescape(p)))
        .ok_or_else(|| unreadable("the EPUB names no package"))
}

/// The title and the authors of the EPUB at `path` (either may be `None`), from its package alone: `container.xml` and the OPF are
/// read where they lie in the file (`archive::OnDisk`), not the whole book; `None` when they cannot be read.
pub fn title_and_author(path: &Path) -> Option<(Option<String>, Option<String>)> {
    let mut zip = crate::archive::OnDisk::open(path).ok()?;
    let mut part =
        |name: &str| -> Option<String> { Some(prepare(&decode_text(&zip.read(name, MAX_PART).ok()?).ok()?)) };
    let opf = package_path(&part("META-INF/container.xml")?).ok()?;
    let text = part(&opf)?;
    let mut mended = None;
    let (document, _) = crate::xml::parse_or_mend(&text, &mut mended).ok()?;
    let metadata = child(document.root_element(), "metadata")?;
    let title = values(metadata, "title").into_iter().next();
    let authors = values(metadata, "creator").join(", ");
    Some((title, Some(authors).filter(|a| !a.is_empty())))
}

/// The book's description (`dc:description` of its package, EPUB 3.3 §5.5.4.2 "OPTIONAL elements"), as written there: plain text,
/// or HTML escaped into it, as Calibre and most shops write it (`title::description` makes either paragraphs). `None` when it has
/// none or the package cannot be read.
pub fn description(path: &Path) -> Option<String> {
    let mut zip = crate::archive::OnDisk::open(path).ok()?;
    let mut part =
        |name: &str| -> Option<String> { Some(prepare(&decode_text(&zip.read(name, MAX_PART).ok()?).ok()?)) };
    let opf = package_path(&part("META-INF/container.xml")?).ok()?;
    let text = part(&opf)?;
    let mut mended = None;
    let (document, _) = crate::xml::parse_or_mend(&text, &mut mended).ok()?;
    let metadata = child(document.root_element(), "metadata")?;
    children(metadata, "description")
        .map(|d| {
            d.descendants()
                .filter(|n| n.is_text())
                .filter_map(|n| n.text())
                .collect::<String>()
        })
        .find(|t| !t.trim().is_empty())
}

/// The manifest of a package: id -> (path from the root of the archive, media type, properties).
pub(super) type Manifest<'d> = HashMap<&'d str, (String, &'d str, &'d str)>;

pub(super) fn manifest<'d>(opf: &str, root: Node<'d, '_>) -> Manifest<'d> {
    let mut manifest = HashMap::new();
    if let Some(list) = child(root, "manifest") {
        for item in children(list, "item") {
            if let (Some(id), Some(href)) = (attr(item, "id"), attr(item, "href")) {
                manifest.insert(
                    id,
                    (
                        target(opf, href).0,
                        attr(item, "media-type").unwrap_or(""),
                        attr(item, "properties").unwrap_or(""),
                    ),
                );
            }
        }
    }
    manifest
}

/// The path of the cover the package names: EPUB 3's property `cover-image`, EPUB 2's `<meta name="cover">`, or an image whose id
/// says cover.
pub(super) fn cover_of(root: Node<'_, '_>, manifest: &Manifest<'_>) -> Option<String> {
    let metadata = child(root, "metadata");
    manifest
        .values()
        .find(|(_, _, properties)| properties.split_whitespace().any(|p| p == "cover-image"))
        .or_else(|| {
            let id = metadata
                .into_iter()
                .flat_map(|m| children(m, "meta"))
                .find(|m| attr(*m, "name") == Some("cover"))
                .and_then(|m| attr(m, "content"))?;
            manifest.get(id)
        })
        .or_else(|| {
            manifest
                .iter()
                .find(|(id, (_, media, _))| media.starts_with("image/") && id.to_ascii_lowercase().contains("cover"))
                .map(|(_, item)| item)
        })
        .filter(|(_, media, _)| media.starts_with("image/"))
        .map(|(path, _, _)| path.clone())
}

/// The cover picture of the EPUB at `path`, reading only the package, perhaps the first part of the order, and the picture where
/// they lie in the file (`archive::OnDisk`), not the book: the picture the package names (`cover_of`), else the first picture of the
/// first part (a page that shows the cover). `None` when there is none, or it cannot be read, or the limits of a picture are met.
pub fn cover(path: &Path) -> Option<RgbaImage> {
    let mut zip = crate::archive::OnDisk::open(path).ok()?;
    let container = prepare(&decode_text(&zip.read("META-INF/container.xml", MAX_PART).ok()?).ok()?);
    let opf = package_path(&container).ok()?;
    let text = prepare(&decode_text(&zip.read(&opf, MAX_PART).ok()?).ok()?);
    let mut mended = None;
    let (document, _) = crate::xml::parse_or_mend(&text, &mut mended).ok()?;
    let root = document.root_element();
    let manifest = manifest(&opf, root);
    let picture = cover_of(root, &manifest).or_else(|| {
        let first = child(root, "spine")
            .into_iter()
            .flat_map(|s| children(s, "itemref"))
            .find_map(|r| manifest.get(attr(r, "idref")?))
            .map(|(path, _, _)| path.clone())?;
        let page = prepare(&decode_text(&zip.read(&first, MAX_PART).ok()?).ok()?);
        let mut mended_page = None;
        let (page, _) = crate::xml::parse_or_mend(&page, &mut mended_page).ok()?;
        // a page that shows a picture, not a page of text with a picture in it (a title page with the publisher's sign)
        let words: usize = page
            .descendants()
            .filter(|n| n.is_text())
            .filter_map(|n| n.text())
            .map(|t| t.chars().filter(|c| !c.is_whitespace()).count())
            .sum();
        if words > MAX_COVER_TEXT {
            return None;
        }
        let href = page
            .descendants()
            .filter(|n| n.is_element())
            .find_map(|n| match n.tag_name().name() {
                "img" => attr(n, "src"),
                "image" => attr(n, "href"),
                _ => None,
            })?;
        Some(target(&first, href).0)
    })?;
    let bytes = zip.read(&picture, MAX_PICTURE).ok()?;
    book::cover_picture(&bytes)
}

/// Whether a manifest item is a content document the reader reads: XHTML (HTML), or an SVG content document (EPUB 3: `image/svg+xml`;
/// the whole page is the drawing).
fn is_content(path: &str, media: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    media.contains("html")
        || media.eq_ignore_ascii_case("image/svg+xml")
        || lower.ends_with(".xhtml")
        || lower.ends_with(".html")
        || lower.ends_with(".htm")
        || lower.ends_with(".svg")
}

/// The path of the content document a spine item stands for: the item itself when it is one, else the first of its fallbacks (the
/// manifest's `fallback`, from item to item) that is, as EPUB 3 section 3.1 says (a foreign resource in the spine: "a reading system that
/// does not support it uses its fallback"); a chain that loops, or leads to nothing, is no content.
fn content_of(id: &str, manifest: &Manifest<'_>, fallbacks: &HashMap<&str, &str>) -> Option<String> {
    let mut id = id;
    for _ in 0..MAX_FALLBACKS {
        let (path, media, _) = manifest.get(id)?;
        if is_content(path, media) {
            return Some(path.clone());
        }
        id = fallbacks.get(id)?;
    }
    None
}

/// The most fallbacks followed from one item of the spine: a chain longer than this, or one that loops, is none.
const MAX_FALLBACKS: usize = 8;

pub(super) fn package(archive: &Archive<'_>) -> Result<Package, DecodeError> {
    let opf = package_path(&part(archive, "META-INF/container.xml")?)?;
    let text = part(archive, &opf)?;
    let mut mended = None;
    let (document, _) = crate::xml::parse_or_mend(&text, &mut mended)?;
    let root = document.root_element();
    let manifest = manifest(&opf, root);
    let spine_node = child(root, "spine");
    let fallbacks: HashMap<&str, &str> = child(root, "manifest")
        .into_iter()
        .flat_map(|m| children(m, "item"))
        .filter_map(|item| Some((attr(item, "id")?, attr(item, "fallback")?)))
        .collect();
    let spine: Vec<String> = spine_node
        .into_iter()
        .flat_map(|s| children(s, "itemref"))
        .filter_map(|r| content_of(attr(r, "idref")?, &manifest, &fallbacks))
        .take(MAX_SPINE)
        .collect();
    let nav = manifest
        .values()
        .find(|(_, _, properties)| properties.split_whitespace().any(|p| p == "nav"))
        .map(|(path, _, _)| path.clone());
    let ncx = spine_node
        .and_then(|s| attr(s, "toc"))
        .and_then(|id| manifest.get(id))
        .or_else(|| {
            manifest
                .values()
                .find(|(_, media, _)| *media == "application/x-dtbncx+xml")
        })
        .map(|(path, _, _)| path.clone());
    let metadata = child(root, "metadata");
    let identifiers: Vec<(Option<&str>, String)> = metadata
        .into_iter()
        .flat_map(|m| children(m, "identifier"))
        .map(|n| (attr(n, "id"), plain_text_raw(n)))
        .take(MAX_TOC)
        .collect();
    let unique_id = attr(root, "unique-identifier").and_then(|id| {
        identifiers
            .iter()
            .find(|(own, _)| *own == Some(id))
            .map(|(_, value)| value.trim().to_string())
    });
    let identifiers: Vec<String> = identifiers
        .into_iter()
        .map(|(_, value)| value.trim().to_string())
        .collect();
    let cover = cover_of(root, &manifest);
    let mut rows: Vec<(String, String)> = Vec::new();
    if let Some(metadata) = metadata {
        let all = |name: &str| values(metadata, name);
        let mut push = |label: &str, values: Vec<String>| {
            if !values.is_empty() {
                rows.push((label.to_string(), values.join(", ")));
            }
        };
        push("Title", all("title").into_iter().take(1).collect());
        let authors = all("creator");
        push(if authors.len() > 1 { "Authors" } else { "Author" }, authors);
        push("Language", all("language"));
        push("Publisher", all("publisher"));
        push(
            "Date",
            all("date")
                .into_iter()
                .take(1)
                .map(|d| d.chars().take(10).collect())
                .collect(),
        );
        let identifiers = all("identifier");
        let isbn: Vec<String> = identifiers
            .iter()
            .filter(|i| i.to_ascii_lowercase().contains("isbn") || i.chars().filter(char::is_ascii_digit).count() == 13)
            .map(|i| {
                i.trim_start_matches("urn:isbn:")
                    .trim_start_matches("isbn:")
                    .to_string()
            })
            .take(1)
            .collect();
        push("ISBN", isbn);
    }
    rows.push(("Parts".to_string(), spine.len().to_string()));
    let pictures = manifest
        .values()
        .filter(|(_, media, _)| media.starts_with("image/"))
        .count();
    Ok(Package {
        spine,
        cover,
        nav,
        ncx,
        rows,
        pictures,
        unique_id,
        identifiers,
        lang: metadata
            .and_then(|m| values(m, "language").into_iter().find(|l| !l.trim().is_empty()))
            .map(|l| l.trim().to_string()),
        rtl: spine_node
            .and_then(|s| s.attribute("page-progression-direction"))
            .is_some_and(|d| d.trim().eq_ignore_ascii_case("rtl")),
    })
}

/// Whether the pages of the EPUB book at `path` turn from right to left (its spine's `page-progression-direction="rtl"`): the
/// next page on the left, a spread's first page on the right. Only the package is read; false for a book that cannot be read.
pub fn pages_right_to_left(path: &Path) -> bool {
    let Ok(archive) = Archive::open(path) else {
        return false;
    };
    package(&archive).is_ok_and(|p| p.rtl)
}

/// The book's obfuscated fonts (`META-INF/encryption.xml`): the path of each from the root of the archive, and how it is hidden.
pub(super) fn hidden_fonts(archive: &Archive<'_>) -> HashMap<String, book_fonts::Obfuscation> {
    let mut out = HashMap::new();
    let Ok(text) = part(archive, "META-INF/encryption.xml") else {
        return out;
    };
    let Ok(document) = crate::xml::parse(&text) else {
        return out;
    };
    for data in document
        .descendants()
        .filter(|n| n.is_element() && n.tag_name().name() == "EncryptedData")
        .take(MAX_TOC)
    {
        let how = descendant(data, "EncryptionMethod")
            .and_then(|m| attr(m, "Algorithm"))
            .and_then(book_fonts::Obfuscation::of);
        let path = descendant(data, "CipherReference").and_then(|r| attr(r, "URI"));
        if let (Some(how), Some(path)) = (how, path) {
            out.insert(resolve("", &unescape(path)), how);
        }
    }
    out
}

/// The contents of the book: from `nav.xhtml` (EPUB 3) or else `toc.ncx` (EPUB 2).
pub(super) fn toc(archive: &Archive<'_>, package: &Package) -> Vec<TocLine> {
    let mut out = Vec::new();
    let (mut nav_text, mut mended) = (None, None);
    if let Some(nav) = &package.nav
        && let Ok(text) = part(archive, nav)
        && let Ok((document, _)) = crate::xml::parse_or_mend(nav_text.insert(text), &mut mended)
    {
        let navs: Vec<Node<'_, '_>> = document
            .descendants()
            .filter(|n| n.is_element() && n.tag_name().name() == "nav")
            .collect();
        let toc = navs
            .iter()
            .find(|n| attr(**n, "type") == Some("toc"))
            .or_else(|| navs.first());
        if let Some(list) = toc.and_then(|n| descendant(*n, "ol")) {
            nav_list(list, nav, 0, &mut out);
        }
    }
    let (mut ncx_text, mut ncx_mended) = (None, None);
    if out.is_empty()
        && let Some(ncx) = &package.ncx
        && let Ok(text) = part(archive, ncx)
        && let Ok((document, _)) = crate::xml::parse_or_mend(ncx_text.insert(text), &mut ncx_mended)
        && let Some(map) = descendant(document.root_element(), "navMap")
    {
        ncx_points(map, ncx, 0, &mut out);
    }
    out
}

pub(super) fn nav_list(list: Node<'_, '_>, from: &str, depth: usize, out: &mut Vec<TocLine>) {
    for item in children(list, "li") {
        if out.len() >= MAX_TOC || depth > MAX_DEPTH {
            return;
        }
        let label = child(item, "a").or_else(|| child(item, "span"));
        let title: String = label
            .map(plain_text)
            .unwrap_or_default()
            .chars()
            .take(MAX_TITLE)
            .collect();
        if let Some(href) = label.and_then(|a| attr(a, "href"))
            && !title.is_empty()
        {
            let (path, fragment) = target(from, href);
            out.push(TocLine {
                path,
                fragment,
                depth,
                title,
            });
        }
        if let Some(sub) = child(item, "ol") {
            nav_list(sub, from, depth + 1, out);
        }
    }
}

pub(super) fn ncx_points(node: Node<'_, '_>, from: &str, depth: usize, out: &mut Vec<TocLine>) {
    for point in children(node, "navPoint") {
        if out.len() >= MAX_TOC || depth > MAX_DEPTH {
            return;
        }
        let title: String = child(point, "navLabel")
            .map(plain_text)
            .unwrap_or_default()
            .chars()
            .take(MAX_TITLE)
            .collect();
        if let Some(src) = child(point, "content").and_then(|c| attr(c, "src"))
            && !title.is_empty()
        {
            let (path, fragment) = target(from, src);
            out.push(TocLine {
                path,
                fragment,
                depth,
                title,
            });
        }
        ncx_points(point, from, depth + 1, out);
    }
}
