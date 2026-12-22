//! The fonts a book brings with it (`@font-face` in the style sheets of an EPUB or of a page of HTML), used for the text whose
//! `font-family` names them (`docs/internal/css-cascade.md`, "The book's own fonts").
//!
//! A face is read when the text first asks for it: its file from the book (WOFF and WOFF2 unpacked, `unpack`; a font hidden by the
//! IDPF's or Adobe's obfuscation undone first, `Obfuscation`), checked by `skrifa` and `fontdb`, and kept here under a name of its own
//! made from its bytes (`PREFIX`, 16 hex digits of a hash of them and their length: `content_hash`). That name is what a page's text
//! names (`Span::face`), before the core's faces of its kind; so a book can only name the faces it brought, and two books that bring
//! the same file share it.
//!
//! The faces are not put into the fonts every drawing reads (`svg::fonts`): a page, and the measuring of its words (`measure`), use a
//! copy of those with only the faces the page names added (`database_for`). So a face of one book is never the fallback for a letter of
//! another.
//!
//! A book may be made to hurt: a file is read up to `MAX_FILE` bytes and unpacked up to `MAX_UNPACKED`, a book reads at most
//! `MAX_FACES` faces and `MAX_BOOK_BYTES` bytes of them, and the faces of all books kept here weigh at most `KEEP_BYTES` (the least
//! lately used let go first). A file that is not a font, or that `skrifa` or `fontdb` cannot read, is passed over, and the text keeps
//! the core's face.

use std::collections::HashMap;
use std::io::Read;
use std::sync::{Arc, Mutex};

use resvg::usvg::fontdb::{Database, FaceInfo, Language, Source};
use skrifa::{FontRef, MetadataProvider};

use crate::css::{FontFace, Slant};

/// How the name a book's face is kept under begins (letters and a hyphen: `page::family` keeps them).
pub(crate) const PREFIX: &str = "PeekelBookFont-";
/// The largest font file read from a book, as it is stored.
pub(crate) const MAX_FILE: usize = 16 * 1024 * 1024;
/// The largest font once unpacked (a WOFF's tables).
const MAX_UNPACKED: usize = 32 * 1024 * 1024;
/// The most faces one book reads, and the most bytes of them.
const MAX_FACES: usize = 32;
const MAX_BOOK_BYTES: usize = 48 * 1024 * 1024;
/// The most `@font-face` rules taken from one book.
const MAX_DECLARED: usize = 512;
/// What the faces of all books kept weigh at most: past it the least lately used is let go (the newest is kept whatever it weighs).
const KEEP_BYTES: usize = 64 * 1024 * 1024;
/// How many copies of the fonts with a page's faces added are kept (`database_for`).
const KEEP_DATABASES: usize = 4;

/// How a font of an EPUB is hidden (`META-INF/encryption.xml`): EPUB's own obfuscation (`http://www.idpf.org/2008/embedding`, the
/// first 1040 bytes XORed with the SHA-1 of the book's unique identifier) or Adobe's (`http://ns.adobe.com/pdf/enc#RC`, the first
/// 1024 bytes XORed with the 16 bytes of the UUID of its identifier).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Obfuscation {
    Idpf,
    Adobe,
}

impl Obfuscation {
    /// The obfuscation an `EncryptionMethod`'s `Algorithm` names; `None` for any other cipher.
    pub(crate) fn of(algorithm: &str) -> Option<Self> {
        match algorithm.trim() {
            "http://www.idpf.org/2008/embedding" => Some(Self::Idpf),
            "http://ns.adobe.com/pdf/enc#RC" => Some(Self::Adobe),
            _ => None,
        }
    }
}

/// The keys of a book's obfuscated fonts, from its identifiers.
#[derive(Debug, Clone, Default)]
pub(crate) struct Keys {
    idpf: Option<[u8; 20]>,
    adobe: Option<[u8; 16]>,
}

impl Keys {
    /// The keys of a book whose unique identifier is `unique` (the `dc:identifier` the package's `unique-identifier` names) and whose
    /// identifiers are `all`: EPUB's from the unique one with its white space taken out (OCF 3.3, 4.4.2); Adobe's from the first UUID
    /// among the unique one and then the others (`urn:uuid:...`, its hex digits).
    pub(crate) fn new(unique: Option<&str>, all: &[String]) -> Self {
        let idpf = unique.map(|id| {
            let compact: String = id.chars().filter(|c| !matches!(c, ' ' | '\t' | '\r' | '\n')).collect();
            crate::sha::sha1(compact.as_bytes())
        });
        let adobe = unique.into_iter().chain(all.iter().map(String::as_str)).find_map(uuid);
        Self { idpf, adobe }
    }

    /// `data` with its obfuscation undone; `None` when the book has no key for it.
    pub(crate) fn undo(&self, mut data: Vec<u8>, how: Obfuscation) -> Option<Vec<u8>> {
        let key: &[u8] = match how {
            Obfuscation::Idpf => self.idpf.as_ref()?,
            Obfuscation::Adobe => self.adobe.as_ref()?,
        };
        let length = match how {
            Obfuscation::Idpf => 1040,
            Obfuscation::Adobe => 1024,
        };
        for (byte, k) in data.iter_mut().take(length).zip(key.iter().cycle()) {
            *byte ^= k;
        }
        Some(data)
    }
}

/// The 16 bytes of the UUID in an identifier (`urn:uuid:6ba7b810-9dad-11d1-80b4-00c04fd430c8`), as Adobe's obfuscation takes them.
fn uuid(id: &str) -> Option<[u8; 16]> {
    let id = id.trim();
    let rest = id
        .get(..9)
        .filter(|head| head.eq_ignore_ascii_case("urn:uuid:"))
        .map_or(id, |_| &id[9..]);
    let digits: Vec<u8> = rest
        .chars()
        .filter(|c| *c != '-' && *c != ':')
        .map(|c| c.to_digit(16).and_then(|d| u8::try_from(d).ok()))
        .collect::<Option<Vec<u8>>>()?;
    if digits.len() != 32 {
        return None;
    }
    let mut out = [0u8; 16];
    for (i, [high, low]) in digits.as_chunks::<2>().0.iter().enumerate() {
        out[i] = high << 4 | low;
    }
    Some(out)
}

/// A font file as TrueType or OpenType: WOFF and WOFF2 unpacked (`wuff`, MIT), each within `MAX_UNPACKED`, the rest taken as it is
/// when it begins as a font does; `None` for anything else, or one that cannot be unpacked.
pub(crate) fn unpack(data: Vec<u8>) -> Option<Vec<u8>> {
    let head = data.get(..4)?;
    match head {
        b"wOFF" | b"wOF2" => {
            // what the header says the font will be; the unpacking checks each table against the limit too
            let total = u32::from_be_bytes(data.get(16..20)?.try_into().ok()?) as usize;
            if total > MAX_UNPACKED {
                return None;
            }
            let mut left = MAX_UNPACKED;
            let out = if head == b"wOFF" {
                wuff::decompress_woff1_with_custom_z(&data, &mut |packed, size| {
                    left = left.checked_sub(size).ok_or("too large")?;
                    inflate(packed, size)
                })
            } else {
                wuff::decompress_woff2_with_custom_brotli(&data, &mut |packed, size| {
                    left = left.checked_sub(size).ok_or("too large")?;
                    unbrotli(packed, size)
                })
            }
            .ok()?;
            (out.len() <= MAX_UNPACKED).then_some(out)
        }
        [0, 1, 0, 0] | b"OTTO" | b"true" | b"ttcf" => (data.len() <= MAX_UNPACKED).then_some(data),
        _ => None,
    }
}

type Unpacked = Result<Vec<u8>, Box<dyn std::error::Error>>;

/// A table of a WOFF unpacked (zlib): exactly `size` bytes, or an error.
fn inflate(packed: &[u8], size: usize) -> Unpacked {
    let mut out = Vec::with_capacity(size);
    flate2::read::ZlibDecoder::new(packed)
        .take(size as u64 + 1)
        .read_to_end(&mut out)?;
    if out.len() != size {
        return Err("not the size the WOFF gives".into());
    }
    Ok(out)
}

/// The tables of a WOFF2 unpacked (Brotli): exactly `size` bytes, or an error.
fn unbrotli(packed: &[u8], size: usize) -> Unpacked {
    let mut out = Vec::with_capacity(size);
    brotli_decompressor::Decompressor::new(packed, 4096)
        .take(size as u64 + 1)
        .read_to_end(&mut out)?;
    if out.len() != size {
        return Err("not the size the WOFF2 gives".into());
    }
    Ok(out)
}

/// A face kept: the name it is known by, what `fontdb` read of it (its family made that name), its size, and when it was last used.
struct Kept {
    name: Arc<str>,
    info: FaceInfo,
    kind: Option<FaceKind>,
    bytes: usize,
    used: u64,
}

/// The kind of a book's face (`face_kind`): what text of a kind takes when it names none of the book's faces (`BookFonts::face_for`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum FaceKind {
    Serif,
    Sans,
    Mono,
}

/// The kind of a face: as its tables tell it (`kind_by_tables`), else by a word of its family's name (mono, sans, serif). `None` for a
/// face of none of them (a script face such as Lobster, a decorative or symbol one): it never stands for a kind.
fn face_kind(by_tables: Option<FaceKind>, family: &str) -> Option<FaceKind> {
    if by_tables.is_some() {
        return by_tables;
    }
    let name = family.to_lowercase();
    if name.contains("mono") {
        Some(FaceKind::Mono)
    } else if name.contains("sans") {
        Some(FaceKind::Sans)
    } else if name.contains("serif") {
        Some(FaceKind::Serif)
    } else {
        None
    }
}

/// The kind of a face by its own tables: monospace when `post` says its glyphs are of one width; else, when its PANOSE says it is a
/// face for text (family type 2), serif or sans by its serif style (2 to 10 the kinds of serif, 11 to 15 the kinds of sans); else by
/// the class of OS/2 (1 to 5 and 7 serif, 8 sans).
fn kind_by_tables(font: &FontRef<'_>) -> Option<FaceKind> {
    use skrifa::raw::TableProvider;
    if font.post().is_ok_and(|post| post.is_fixed_pitch() != 0) {
        return Some(FaceKind::Mono);
    }
    if let Ok(os2) = font.os2() {
        let panose = os2.panose_10();
        if panose.first() == Some(&2) {
            match panose.get(1) {
                Some(2..=10) => return Some(FaceKind::Serif),
                Some(11..=15) => return Some(FaceKind::Sans),
                _ => {}
            }
        }
        match os2.s_family_class() >> 8 {
            1..=5 | 7 => return Some(FaceKind::Serif),
            8 => return Some(FaceKind::Sans),
            _ => {}
        }
    }
    None
}

/// The kind of a book's face kept (`face_kind`); `None` for one of no kind or not kept.
pub(crate) fn kind_of(name: &str) -> Option<FaceKind> {
    let kept = KEPT.lock().ok()?;
    kept.faces.iter().find(|f| *f.name == *name)?.kind
}

/// A copy of the fonts with some of the books' faces added: the names added, the fonts it was copied from, and the copy.
type WithFaces = (Vec<Arc<str>>, Arc<Database>, Arc<Database>);

/// The faces of the books kept, and the copies of the fonts made with some of them.
struct Store {
    faces: Vec<Kept>,
    clock: u64,
    databases: Vec<WithFaces>,
}

static KEPT: Mutex<Store> = Mutex::new(Store {
    faces: Vec::new(),
    clock: 0,
    databases: Vec::new(),
});

/// A hash of a font file that names its face while the program runs: SipHash (std's) with keys drawn at random once a process, so
/// a book cannot make a file that takes the name of another book's face; with the file's length in the name too. SHA-256 took 15 ms
/// for FreeSerif's 3.7 MB, for each face a book reads.
fn content_hash(data: &[u8]) -> u64 {
    use std::hash::BuildHasher;
    static KEYS: std::sync::OnceLock<std::collections::hash_map::RandomState> = std::sync::OnceLock::new();
    KEYS.get_or_init(std::collections::hash_map::RandomState::new)
        .hash_one(data)
}

/// Keeps the font in `data` (TrueType or OpenType, the first face of a collection) and gives the name its face is known by; `None`
/// when it is not a font `skrifa` and `fontdb` can read, or has no letters.
pub(crate) fn keep(data: Vec<u8>) -> Option<Arc<str>> {
    let name: Arc<str> = Arc::from(format!("{PREFIX}{:016x}{:x}", content_hash(&data), data.len()).as_str());
    {
        let mut kept = KEPT.lock().ok()?;
        kept.clock += 1;
        let clock = kept.clock;
        if let Some(face) = kept.faces.iter_mut().find(|f| f.name == name) {
            face.used = clock;
            return Some(name);
        }
    }
    let font = FontRef::from_index(&data, 0).ok()?;
    font.charmap().mappings().next()?;
    let by_tables = kind_by_tables(&font);
    let bytes = data.len();
    let source = Source::Binary(Arc::new(data));
    let mut read = Database::new();
    let id = *read.load_font_source(source).first()?;
    let mut info = read.face(id)?.clone();
    if info.index != 0 {
        return None;
    }
    let kind = face_kind(by_tables, info.families.first().map_or("", |(f, _)| f.as_str()));
    info.families = vec![(name.to_string(), Language::English_UnitedStates)];
    info.post_script_name = name.to_string();
    let let_go = {
        let mut kept = KEPT.lock().ok()?;
        let used = kept.clock;
        if kept.faces.iter().any(|f| f.name == name) {
            // kept meanwhile by another thread reading the same file
            return Some(name);
        }
        kept.faces.push(Kept {
            name: Arc::clone(&name),
            info,
            kind,
            bytes,
            used,
        });
        let mut let_go = Vec::new();
        while kept.faces.len() > 1 && kept.faces.iter().map(|f| f.bytes).sum::<usize>() > KEEP_BYTES {
            let Some(oldest) = kept
                .faces
                .iter()
                .enumerate()
                .filter(|(_, f)| f.name != name)
                .min_by_key(|(_, f)| f.used)
                .map(|(i, _)| i)
            else {
                break;
            };
            let gone = kept.faces.remove(oldest).name;
            kept.databases.retain(|(names, _, _)| !names.contains(&gone));
            let_go.push(gone);
        }
        let_go
    };
    // the words measured in a face let go are measured again in the one that stands for it (no lock of `KEPT` is held here: the
    // measuring takes its own and then this one)
    for gone in let_go {
        crate::measure::forget_face(&gone);
    }
    Some(name)
}

/// Whether a family is a book's own face kept here (its name begins with `PREFIX`).
pub(crate) fn is_book_face(family: &str) -> bool {
    family.starts_with(PREFIX)
}

/// The names of the book's faces a family list (`PeekelBookFont-..., Georgia, serif`) names.
pub(crate) fn faces_in(families: &str) -> Vec<&str> {
    families.split(',').map(str::trim).filter(|n| is_book_face(n)).collect()
}

/// The most names of one `font-family` list looked at (`family_list`): a book may write a list of thousands.
pub(crate) const MAX_NAMES: usize = 16;

/// The families text whose `font-family` is `families` (lower case) is set in, in the order a browser tries them (CSS Fonts 4, 5): for
/// each name up to the first generic family, the book's own face of that family (`book_face`), else the installed family of that
/// name as the fonts spell it (`installed`; `fontdb` compares names as they are, CSS does not mind capitals), else the free stand-ins
/// for it (`fontset::analogues`: Carlito for Calibri, Tinos for Times New Roman; those not installed are passed over when drawn and
/// measured, as any family). A name had in none of these ways is passed over, as a browser passes it. At most `MAX_NAMES` names are
/// looked at; one spelt as a book's face kept (`PREFIX`) is not taken from a book, nor an installed one a page could not carry
/// (`page::family` keeps letters, digits, spaces and hyphens).
///
/// An installed family or a stand-in is taken only when it has every letter and digit of the text it is for (`covers`: those of the
/// block the text is in, `BookFonts::families_for`); else the next name is tried, for the whole block. Caladea, which has no
/// Cyrillic, standing for Cambria in a Russian book set its digits and Latin words in Caladea and its Russian words in the next face,
/// the faces alternating word by word (Peekel TV's run with Caladea and no Cambria, 10 December 2026). A book's own face is taken
/// whatever it has, as before; a rare letter a face taken has not is still drawn in another face, its word whole (`letters`).
#[cfg(test)]
pub(crate) fn family_list(
    families: &str,
    book_face: impl FnMut(&str) -> Option<Arc<str>>,
    installed: impl Fn(&str) -> Option<String>,
    covers: impl Fn(&str) -> bool,
) -> Vec<String> {
    list_of_plan(&family_plan(families, book_face, installed), covers)
}

/// The families of a [`family_plan`] for text whose letters `covers` tells of ([`family_list`]): each once, in order.
fn list_of_plan(plan: &[(String, bool)], covers: impl Fn(&str) -> bool) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for (name, if_covers) in plan {
        if (!if_covers || covers(name)) && !out.iter().any(|o| o.eq_ignore_ascii_case(name)) {
            out.push(name.clone());
        }
    }
    out
}

/// What [`family_list`] makes of `families` before the letters of the text are known: each family in order, and whether it is taken
/// only when it has the text's letters. It is the same for every block of a book whose text has that `font-family`, the letters
/// apart (`BookFonts::plans`).
fn family_plan(
    families: &str,
    mut book_face: impl FnMut(&str) -> Option<Arc<str>>,
    installed: impl Fn(&str) -> Option<String>,
) -> Vec<(String, bool)> {
    let prefix = PREFIX.to_lowercase();
    let carried = |name: &str| {
        !name.is_empty()
            && name.chars().all(|c| c.is_alphanumeric() || c == ' ' || c == '-')
            && !name.to_lowercase().starts_with(&prefix)
    };
    let mut plan: Vec<(String, bool)> = Vec::new();
    for name in crate::css::family_names(families).into_iter().take(MAX_NAMES) {
        if crate::css::generic_family(&name) {
            break;
        }
        if name.starts_with(&prefix) {
            continue;
        }
        if let Some(face) = book_face(&name) {
            plan.push((face.to_string(), false));
        } else if let Some(family) = installed(&name).filter(|f| carried(f)) {
            plan.push((family, true));
        } else {
            plan.extend(
                crate::fontset::analogues(&name)
                    .iter()
                    .map(|free| (free.to_string(), true)),
            );
        }
    }
    plan
}

/// The fonts to draw and measure text whose family lists are `lists` in: those every drawing reads (`svg::fonts`), with the book's
/// faces the lists name added, when they name any that is kept.
pub(crate) fn database_for<'l>(lists: impl IntoIterator<Item = &'l str>) -> Arc<Database> {
    let fonts = crate::svg::fonts();
    let mut names: Vec<&str> = lists.into_iter().flat_map(faces_in).collect();
    if names.is_empty() {
        return fonts;
    }
    names.sort_unstable();
    names.dedup();
    let Ok(mut kept) = KEPT.lock() else {
        return fonts;
    };
    kept.clock += 1;
    let clock = kept.clock;
    let mut found: Vec<Arc<str>> = Vec::new();
    for face in kept.faces.iter_mut().filter(|f| names.contains(&&*f.name)) {
        face.used = clock;
        found.push(Arc::clone(&face.name));
    }
    if found.is_empty() {
        return fonts;
    }
    found.sort_unstable();
    if let Some(at) = kept
        .databases
        .iter()
        .position(|(key, from, _)| *key == found && Arc::ptr_eq(from, &fonts))
    {
        let entry = kept.databases.remove(at);
        let database = Arc::clone(&entry.2);
        kept.databases.insert(0, entry);
        return database;
    }
    let mut database = (*fonts).clone();
    for face in kept.faces.iter().filter(|f| found.contains(&f.name)) {
        database.push_face_info(face.info.clone());
    }
    let database = Arc::new(database);
    kept.databases.insert(0, (found, fonts, Arc::clone(&database)));
    kept.databases.truncate(KEEP_DATABASES);
    database
}

/// The fonts of one book, as its style sheets declare them and as far as they have been read.
#[derive(Default)]
pub(crate) struct BookFonts {
    declared: Vec<Declared>,
    /// The book's obfuscated files (paths from the root of the archive) and how each is hidden, and the keys.
    hidden: HashMap<String, Obfuscation>,
    keys: Keys,
    /// The faces of the book read so far, by their files, with the limits of a book: shared by the readers of its parts
    /// (`for_next_part`), so that a face is read once a book.
    store: Arc<Mutex<FaceStore>>,
    /// The face chosen for a family list, bold and italic.
    chosen: HashMap<(String, bool, bool), Option<Arc<str>>>,
    /// The book's face of a kind, bold and italic (`face_of_kind`), and the kind of each family it declares, as far as read.
    of_kind: HashMap<(FaceKind, bool, bool), Option<Arc<str>>>,
    family_kinds: HashMap<String, Option<FaceKind>>,
    /// The families of text by its `font-family`, kind, bold, italic and the letters of its block (`families_for`), at most
    /// `KEEP_LISTS`.
    lists: HashMap<ListKey, Option<Arc<str>>>,
    /// What does not hang on the letters (`families_for`): by `font-family`, kind, bold and italic, the plan of the families
    /// (`family_plan`) and the book's face of the kind; and the list itself when no family of the plan hangs on the letters.
    plans: HashMap<PlanKey, Plan>,
}

/// The families of text by its `plan` (`BookFonts::families_for`), `covers` telling of its letters: those of the plan
/// (`list_of_plan`), then the book's face of the kind if not among them, joined into a list.
fn list_of(plan: &Plan, covers: impl Fn(&str) -> bool) -> Option<Arc<str>> {
    let mut list = list_of_plan(&plan.families, covers);
    if let Some(of_kind) = &plan.of_kind
        && !list.iter().any(|f| **f == **of_kind)
    {
        list.push(of_kind.to_string());
    }
    (!list.is_empty()).then(|| Arc::from(list.join(", ").as_str()))
}

/// What the plans of families are kept by (`BookFonts::plans`): `font-family`, kind, bold, italic.
type PlanKey = (Option<String>, FaceKind, bool, bool);

/// A plan of families (`BookFonts::plans`): the families of the `font-family` (`family_plan`), the book's face of the kind
/// (`face_of_kind`), and the list made of them when no family of the plan hangs on the letters.
struct Plan {
    families: Vec<(String, bool)>,
    of_kind: Option<Arc<str>>,
    list: Option<Option<Arc<str>>>,
}

/// What the families of text are kept by (`BookFonts::lists`): its `font-family`, kind, bold, italic, and the letters of its block.
type ListKey = (Option<String>, FaceKind, bool, bool, String);

/// The most family lists of text one book keeps (`BookFonts::families_for`); past it they are made again.
const KEEP_LISTS: usize = 4096;

/// The faces a book has read (`BookFonts::store`): the name each list of files gave (`None`: none could be read), and how many faces
/// and bytes of them were read, for `MAX_FACES` and `MAX_BOOK_BYTES`.
#[derive(Default)]
struct FaceStore {
    read: HashMap<Vec<String>, Option<Arc<str>>>,
    faces: usize,
    bytes: usize,
}

/// A face declared, its files resolved to paths of the book, and its name once read (`None` inside: it could not be).
struct Declared {
    face: FontFace,
    read: Option<Option<Arc<str>>>,
}

impl BookFonts {
    /// The fonts of a book whose obfuscated files are `hidden`, with the keys to them.
    pub(crate) fn new(hidden: HashMap<String, Obfuscation>, keys: Keys) -> Self {
        Self {
            hidden,
            keys,
            ..Self::default()
        }
    }

    /// The fonts for the next part of the book: none declared yet (a part takes the faces its own sheets declare, as a document of a
    /// browser does, CSS Fonts 4, 4.1), the faces read so far and the limits of the book shared (`store`).
    pub(crate) fn for_next_part(&self) -> Self {
        Self {
            hidden: self.hidden.clone(),
            keys: self.keys.clone(),
            store: Arc::clone(&self.store),
            ..Self::default()
        }
    }

    /// Adds the faces of the `@font-face` rules `bodies` of a style sheet, its files named by `resolve` (from where the sheet is).
    pub(crate) fn declare(&mut self, bodies: &[String], resolve: impl Fn(&str) -> String) {
        for body in bodies {
            let Some(mut face) = crate::css::font_face(body) else {
                continue;
            };
            for source in &mut face.sources {
                if !source.trim_start().starts_with("data:") {
                    *source = resolve(source);
                }
            }
            if self.declared.len() < MAX_DECLARED && !self.declared.iter().any(|d| d.face == face) {
                self.declared.push(Declared { face, read: None });
            }
        }
    }

    /// The name of the book's face for text whose `font-family` is `families` (lower case), bold or not, italic or not: of the first
    /// family of the list the book declares a face of (before a generic family, which ends the search), the face that matches best
    /// (`order`) and can be read; its file read by `read` (a path of the book, at most so many bytes).
    pub(crate) fn face_for(
        &mut self,
        families: &str,
        bold: bool,
        italic: bool,
        read: &mut dyn FnMut(&str, usize) -> Option<Vec<u8>>,
    ) -> Option<Arc<str>> {
        if self.declared.is_empty() {
            return None;
        }
        let key = (families.to_string(), bold, italic);
        if let Some(chosen) = self.chosen.get(&key) {
            return chosen.clone();
        }
        let mut chosen = None;
        for name in crate::css::family_names(families).into_iter().take(MAX_NAMES) {
            if crate::css::generic_family(&name) {
                break;
            }
            let faces: Vec<usize> = (0..self.declared.len())
                .filter(|&i| self.declared[i].face.family == name)
                .collect();
            if faces.is_empty() {
                continue;
            }
            chosen = order(&self.declared, faces, bold, italic)
                .into_iter()
                .find_map(|i| self.read(i, read));
            if chosen.is_some() {
                break;
            }
        }
        self.chosen.insert(key, chosen.clone());
        chosen
    }

    /// The families text whose `font-family` is `families` (lower case), of `kind`, bold or not, italic or not, is set in before the
    /// core's faces of its kind (`Span::face`): the names of its list as a browser takes them (`family_list`: the book's face of a
    /// name, else the installed family, else its free stand-ins), then the book's own face of the kind (`face_of_kind`), which text
    /// naming nothing it has takes and which is the first of the book's to stand in for a word a face has not whole (`letters`).
    /// `None`: the core's faces alone.
    pub(crate) fn families_for(
        &mut self,
        families: Option<&str>,
        kind: FaceKind,
        (bold, italic): (bool, bool),
        letters: &str,
        read: &mut dyn FnMut(&str, usize) -> Option<Vec<u8>>,
    ) -> Option<Arc<str>> {
        let plan_key = (families.map(str::to_string), kind, bold, italic);
        if !self.plans.contains_key(&plan_key) {
            let planned = match families {
                Some(families) => family_plan(
                    families,
                    |name| self.face_for(name, bold, italic, read),
                    crate::svg::installed_family,
                ),
                None => Vec::new(),
            };
            let of_kind = self.face_of_kind(kind, bold, italic, read);
            let mut plan = Plan {
                families: planned,
                of_kind,
                list: None,
            };
            if plan.families.iter().all(|(_, if_covers)| !if_covers) {
                plan.list = Some(list_of(&plan, |_| true));
            }
            if self.plans.len() >= KEEP_LISTS {
                self.plans.clear();
            }
            self.plans.insert(plan_key.clone(), plan);
        }
        let plan = self.plans.get(&plan_key)?;
        if let Some(list) = &plan.list {
            return list.clone();
        }
        let key = (plan_key.0, kind, bold, italic, letters.to_string());
        if let Some(known) = self.lists.get(&key) {
            return known.clone();
        }
        let list = list_of(plan, |family| crate::letters::has_all(family, bold, italic, letters));
        if self.lists.len() >= KEEP_LISTS {
            self.lists.clear();
        }
        self.lists.insert(key, list.clone());
        list
    }

    /// The book's own face of `kind` for text bold or not, italic or not: of the first family the book declares whose upright face of a
    /// normal weight is of that kind (`face_kind`), the face that matches best (`order`) and can be read. Text whose `font-family`
    /// names none of the book's faces takes it (Onegin's headings, `cambria, serif`, take FreeSerif), and so does a letter the face it
    /// names has not, before the core's faces (`Span::face`).
    pub(crate) fn face_of_kind(
        &mut self,
        kind: FaceKind,
        bold: bool,
        italic: bool,
        read: &mut dyn FnMut(&str, usize) -> Option<Vec<u8>>,
    ) -> Option<Arc<str>> {
        if self.declared.is_empty() {
            return None;
        }
        if let Some(known) = self.of_kind.get(&(kind, bold, italic)) {
            return known.clone();
        }
        let mut families: Vec<String> = Vec::new();
        for declared in &self.declared {
            if !families.contains(&declared.face.family) {
                families.push(declared.face.family.clone());
            }
        }
        let mut found = None;
        for family in families {
            let faces: Vec<usize> = (0..self.declared.len())
                .filter(|&i| self.declared[i].face.family == family)
                .collect();
            let family_kind = match self.family_kinds.get(&family) {
                Some(known) => *known,
                None => {
                    let plain = order(&self.declared, faces.clone(), false, false)
                        .into_iter()
                        .find_map(|i| self.read(i, read));
                    let known = plain.and_then(|name| kind_of(&name));
                    self.family_kinds.insert(family.clone(), known);
                    known
                }
            };
            if family_kind == Some(kind) {
                found = order(&self.declared, faces, bold, italic)
                    .into_iter()
                    .find_map(|i| self.read(i, read));
                if found.is_some() {
                    break;
                }
            }
        }
        self.of_kind.insert((kind, bold, italic), found.clone());
        found
    }

    /// Face `index` read, once: the first of its files that gives a font, within the limits of a book.
    fn read(&mut self, index: usize, read: &mut dyn FnMut(&str, usize) -> Option<Vec<u8>>) -> Option<Arc<str>> {
        if let Some(done) = &self.declared[index].read {
            return done.clone();
        }
        let sources = self.declared[index].face.sources.clone();
        let Ok(mut store) = self.store.lock() else {
            return None;
        };
        if let Some(known) = store.read.get(&sources) {
            let known = known.clone();
            self.declared[index].read = Some(known.clone());
            return known;
        }
        let mut got = None;
        for source in &sources {
            if store.faces >= MAX_FACES || store.bytes >= MAX_BOOK_BYTES {
                break;
            }
            let Some(mut data) = read(source, MAX_FILE) else {
                continue;
            };
            if let Some(how) = self.hidden.get(source) {
                match self.keys.undo(data, *how) {
                    Some(undone) => data = undone,
                    None => continue,
                }
            }
            let Some(font) = unpack(data) else {
                continue;
            };
            if store.bytes + font.len() > MAX_BOOK_BYTES {
                continue;
            }
            let size = font.len();
            if let Some(name) = keep(font) {
                store.faces += 1;
                store.bytes += size;
                got = Some(name);
                break;
            }
        }
        store.read.insert(sources, got.clone());
        self.declared[index].read = Some(got.clone());
        got
    }
}

/// The faces `faces` of one family in the order CSS matches them for text bold or not and italic or not (CSS Fonts 4, 5.2, for the
/// two weights the core sets, 400 and 700): the slant first (italic, then oblique, then upright for italic text; upright, oblique,
/// italic for upright text), then the weight (for 400: 400 to 500, then lighter, the nearest first, then heavier; for 700: 700 and
/// heavier, the nearest first, then lighter).
fn order(declared: &[Declared], mut faces: Vec<usize>, bold: bool, italic: bool) -> Vec<usize> {
    let slant = |s: Slant| match (s, italic) {
        (Slant::Italic, true) | (Slant::Normal, false) => 0,
        (Slant::Oblique, _) => 1,
        _ => 2,
    };
    let weight = |(low, high): (u16, u16)| -> u32 {
        let want: u16 = if bold { 700 } else { 400 };
        if (low..=high).contains(&want) {
            return 0;
        }
        // the nearest weight of the face's range
        let w = if want < low { low } else { high };
        let (w, want) = (u32::from(w), u32::from(want));
        if bold {
            if w > want { w - want } else { 1000 + want - w }
        } else if w <= 500 && w >= want {
            w - want
        } else if w < want {
            1000 + want - w
        } else {
            2000 + w - want
        }
    };
    faces.sort_by_key(|&i| {
        let face = &declared[i].face;
        (slant(face.slant), weight(face.weight))
    });
    faces
}

#[cfg(test)]
#[allow(clippy::expect_used)] // a test that cannot make its fixture should stop at once
pub(crate) mod tests {
    use super::*;

    /// A font of this machine (the serif face `svg::fonts` takes), or `None` on one with none.
    pub(crate) fn a_font() -> Option<Vec<u8>> {
        use resvg::usvg::fontdb::{Family, Query};
        let all = crate::svg::fonts();
        let id = all.query(&Query {
            families: &[Family::Serif],
            ..Query::default()
        })?;
        all.with_face_data(id, |data, index| (index == 0).then(|| data.to_vec()))?
    }

    fn face(family: &str, weight: (u16, u16), slant: Slant) -> Declared {
        Declared {
            face: FontFace {
                family: family.to_string(),
                weight,
                slant,
                sources: vec![family.to_string()],
            },
            read: None,
        }
    }

    #[test]
    fn the_names_of_a_list_are_taken_in_order_as_a_book_face_an_installed_family_or_its_stand_ins() {
        let book = |name: &str| (name == "free serif").then(|| Arc::from("PeekelBookFont-1"));
        let installed = |name: &str| {
            [
                ("cambria", "Cambria"),
                ("times new roman", "Times New Roman"),
                ("weird.font", "Weird.Font"),
            ]
            .iter()
            .find(|(lower, _)| *lower == name)
            .map(|(_, family)| family.to_string())
        };
        let all = |_: &str| true;
        let list = |families: &str| family_list(families, book, installed, all);
        // Wikisource's list on Windows: Cambria first, the book's face where it names it; Times is not installed and has no
        // stand-in; nothing after the generic family
        assert_eq!(
            list("cambria, times new roman, times, \"free serif\", noto serif, serif, monomakh unicode"),
            vec!["Cambria", "Times New Roman", "PeekelBookFont-1"]
        );
        // capitals as the fonts spell them; a family not installed by its stand-ins, each once
        assert_eq!(list("TIMES NEW ROMAN"), vec!["Times New Roman"]);
        assert_eq!(
            list("calibri, arial, 'segoe ui', sans-serif"),
            vec!["Carlito", "Liberation Sans", "Arimo", "Selawik"]
        );
        // the book's face of a name before an installed family of that name
        let shadowed = family_list("cambria", |_| Some(Arc::from("PeekelBookFont-2")), installed, |_| false);
        assert_eq!(shadowed, vec!["PeekelBookFont-2"]);
        // a family that has not every letter of the text (Caladea, no Cyrillic, for a Russian book) is passed over for the next
        let latin_only = |family: &str| family != "Caladea" && family != "Cambria";
        assert_eq!(
            family_list(
                "cambria, times new roman, \"free serif\", serif",
                book,
                |_| None,
                latin_only
            ),
            vec!["Liberation Serif", "Tinos", "PeekelBookFont-1"]
        );
        assert_eq!(
            family_list("cambria, \"free serif\"", book, installed, latin_only),
            vec!["PeekelBookFont-1"]
        );
        // nothing for: a generic family first, a name spelt as a kept face, an installed name a page cannot carry, a name unknown
        for nothing in ["serif, cambria", "peekelbookfont-0123", "weird.font", "no such face"] {
            assert!(list(nothing).is_empty(), "{nothing}");
        }
        // a list of a thousand names: only the first `MAX_NAMES` are looked at
        let long: Vec<String> = (0..1000)
            .map(|i| format!("f{i}"))
            .chain(["cambria".to_string()])
            .collect();
        let asked = std::cell::Cell::new(0);
        let counted = |name: &str| {
            asked.set(asked.get() + 1);
            installed(name)
        };
        assert!(family_list(&long.join(", "), |_| None, counted, all).is_empty());
        assert_eq!(asked.get(), MAX_NAMES);
    }

    #[test]
    fn the_face_that_matches_best_comes_first() {
        let faces = vec![
            face("f", (400, 400), Slant::Normal),
            face("f", (800, 800), Slant::Normal),
            face("f", (400, 400), Slant::Italic),
            face("f", (800, 800), Slant::Italic),
            face("f", (300, 300), Slant::Normal),
        ];
        let first = |bold, italic| order(&faces, (0..faces.len()).collect(), bold, italic)[0];
        assert_eq!(first(false, false), 0);
        // bold takes the heavier face, 800 for 700
        assert_eq!(first(true, false), 1);
        assert_eq!(first(false, true), 2);
        assert_eq!(first(true, true), 3);
        // with no italic face an italic text takes the upright one of its weight
        let upright = vec![
            face("f", (300, 300), Slant::Normal),
            face("f", (400, 400), Slant::Normal),
        ];
        assert_eq!(order(&upright, vec![0, 1], false, true)[0], 1);
        // a range covers the weight; bold with only lighter faces takes the heaviest of them
        let range = vec![face("f", (100, 900), Slant::Normal)];
        assert_eq!(order(&range, vec![0], true, false), vec![0]);
        let light = vec![
            face("f", (300, 300), Slant::Normal),
            face("f", (500, 500), Slant::Normal),
        ];
        assert_eq!(order(&light, vec![0, 1], true, false)[0], 1);
    }

    #[test]
    fn obfuscation_is_undone_with_the_books_key() {
        let Some(font) = a_font() else {
            return;
        };
        let keys = Keys::new(
            Some(" urn:uuid:6ba7b810-9dad-11d1-80b4-00c04fd430c8\n"),
            &["urn:isbn:9780000000002".to_string()],
        );
        for how in [Obfuscation::Idpf, Obfuscation::Adobe] {
            // the same XOR hides and shows
            let hidden = keys.undo(font.clone(), how).expect("a key");
            assert_ne!(hidden[..64], font[..64]);
            let length = if how == Obfuscation::Idpf { 1040 } else { 1024 };
            assert_eq!(hidden[length..], font[length..]);
            assert_eq!(keys.undo(hidden, how).as_ref(), Some(&font));
        }
        // the IDPF key is the SHA-1 of the identifier without its white space
        assert_eq!(
            keys.idpf,
            Some(crate::sha::sha1(b"urn:uuid:6ba7b810-9dad-11d1-80b4-00c04fd430c8"))
        );
        assert_eq!(
            uuid("urn:uuid:6ba7b810-9dad-11d1-80b4-00c04fd430c8").map(|u| u[..3].to_vec()),
            Some(vec![0x6b, 0xa7, 0xb8])
        );
        // a book with no UUID has no Adobe key, and its Adobe-hidden fonts are not read
        let plain = Keys::new(Some("isbn"), &[]);
        assert!(plain.undo(font, Obfuscation::Adobe).is_none());
        assert_eq!(
            Obfuscation::of("http://www.idpf.org/2008/embedding"),
            Some(Obfuscation::Idpf)
        );
        assert_eq!(Obfuscation::of("http://www.w3.org/2001/04/xmlenc#aes128-cbc"), None);
    }

    /// `font` packed as a WOFF (each table zlib'ed), as the format says.
    pub(crate) fn woff(font: &[u8]) -> Vec<u8> {
        use std::io::Write;
        let u16_at = |at: usize| u16::from_be_bytes([font[at], font[at + 1]]);
        let u32_at = |at: usize| u32::from_be_bytes([font[at], font[at + 1], font[at + 2], font[at + 3]]);
        let tables = usize::from(u16_at(4));
        let mut directory = Vec::new();
        let mut body = Vec::new();
        let start = 44 + 20 * tables;
        for t in 0..tables {
            let entry = 12 + 16 * t;
            let (tag, checksum, offset, length) = (
                u32_at(entry),
                u32_at(entry + 4),
                u32_at(entry + 8) as usize,
                u32_at(entry + 12) as usize,
            );
            let data = &font[offset..offset + length];
            let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
            z.write_all(data).expect("written");
            let packed = z.finish().expect("packed");
            let stored = if packed.len() < data.len() {
                packed
            } else {
                data.to_vec()
            };
            let at = start + body.len();
            for v in [tag, (at) as u32, stored.len() as u32, length as u32, checksum] {
                directory.extend_from_slice(&v.to_be_bytes());
            }
            body.extend_from_slice(&stored);
            while body.len() % 4 != 0 {
                body.push(0);
            }
        }
        let mut out = Vec::new();
        out.extend_from_slice(b"wOFF");
        out.extend_from_slice(&font[..4]);
        out.extend_from_slice(&((start + body.len()) as u32).to_be_bytes());
        out.extend_from_slice(&(tables as u16).to_be_bytes());
        out.extend_from_slice(&[0, 0]);
        out.extend_from_slice(&(font.len() as u32).to_be_bytes());
        out.extend_from_slice(&[0; 24]);
        out.extend_from_slice(&directory);
        out.extend_from_slice(&body);
        out
    }

    #[test]
    fn a_woff_is_unpacked_and_what_is_no_font_or_too_large_is_not() {
        let Some(font) = a_font() else {
            return;
        };
        if font.starts_with(b"ttcf") {
            return;
        }
        let unpacked = unpack(woff(&font)).expect("unpacked");
        assert!(FontRef::new(&unpacked).is_ok());
        assert_eq!(unpack(font.clone()).as_ref(), Some(&font));
        // not a font; a header that says the font is too large; a WOFF cut short
        assert!(unpack(b"<html>not a font</html>".to_vec()).is_none());
        let mut large = woff(&font);
        large[16..20].copy_from_slice(&u32::MAX.to_be_bytes());
        assert!(unpack(large).is_none());
        let mut cut = woff(&font);
        cut.truncate(cut.len() / 2);
        assert!(unpack(cut).is_none());
        // a WOFF2 that is only a header, and one whose tables would be too large
        let mut woff2 = b"wOF2".to_vec();
        woff2.extend_from_slice(&[0; 44]);
        assert!(unpack(woff2).is_none());
    }

    #[test]
    fn a_kept_face_is_known_by_its_own_name_only_where_it_is_named() {
        let Some(font) = a_font() else {
            return;
        };
        let name = keep(font.clone()).expect("kept");
        assert!(name.starts_with(PREFIX));
        // the machine's serif face is told serif by its own tables or name
        assert_eq!(kind_of(&name), Some(FaceKind::Serif));
        assert_eq!(face_kind(None, "Ubuntu Mono"), Some(FaceKind::Mono));
        assert_eq!(face_kind(None, "Lobster"), None);
        // the same bytes, the same name
        assert_eq!(keep(font), Some(Arc::clone(&name)));
        let list = format!("{name}, Georgia, serif");
        assert_eq!(faces_in(&list), vec![&*name]);
        let with = database_for([list.as_str()]);
        let family = resvg::usvg::fontdb::Family::Name(&name);
        let query = resvg::usvg::fontdb::Query {
            families: &[family],
            ..Default::default()
        };
        assert!(with.query(&query).is_some());
        // the fonts of a page that names none of the book's faces do not have it
        assert!(crate::svg::fonts().query(&query).is_none());
        assert!(database_for(["Georgia, serif"]).query(&query).is_none());
        // what is not a font is not kept, nor a spoilt one
        assert!(keep(b"not a font at all".to_vec()).is_none());
        let mut spoilt = vec![0u8; 4096];
        spoilt[..4].copy_from_slice(&[0, 1, 0, 0]);
        spoilt[4] = 0xff;
        assert!(keep(spoilt).is_none());
    }
}
