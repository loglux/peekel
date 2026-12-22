//! A picture file turned the way its EXIF says and scaled down to fit a box.
//!
//! Follows BlueEdit's `Renderer.Decode` (`src/MathImages/Renderer.cs`): PNG, JPEG, GIF's first frame, WebP, BMP, TIFF;
//! the eight EXIF orientations; scaled down, never up, so a large photo does not alias. Skia (BlueEdit) shrinks with
//! mipmaps; here the picture is halved by 2 × 2 averages while it is at least twice the target, then the last step is a
//! linear resize. The two are not the same filter, so pixels can differ a little from BlueEdit's.

use std::fmt;
use std::path::Path;

use crate::guard::unreadable;
use image::{DynamicImage, ImageDecoder, ImageReader, RgbaImage};

/// More pixels than this are refused before they are decoded: 100 megapixels is 400 MB.
const MAX_PIXELS: u64 = 100_000_000;

/// A decoded picture: `0xAARRGGBB` pixels, row after row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Picture {
    pub width: usize,
    pub height: usize,
    pub argb: Vec<u32>,
}

/// Why a file did not become a [`Picture`].
#[derive(Debug)]
pub enum DecodeError {
    /// The box to fit it in has no area.
    NoRoom,
    /// More than 100 megapixels.
    TooLarge,
    /// A file bigger than its kind is read up to (this many bytes): refused before it is read.
    FileTooLarge(u64),
    /// Not there, not a picture this program reads, or damaged; the text says which.
    Unreadable(String),
    /// A file that is no picture, which a viewer skips (a font, an archive, a program): not an error to report.
    NotAPicture,
}

impl fmt::Display for DecodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoRoom => f.write_str("no room"),
            Self::TooLarge => f.write_str("too large (over 100 megapixels)"),
            Self::FileTooLarge(limit) => write!(f, "the file is too large (over {} MB)", limit / (1024 * 1024)),
            Self::Unreadable(why) => f.write_str(why),
            Self::NotAPicture => f.write_str("not a picture"),
        }
    }
}

impl std::error::Error for DecodeError {}

/// Reads `path`, turns it upright and scales it down to fit `max_width` × `max_height` (never up).
pub fn decode(path: &Path, max_width: usize, max_height: usize) -> Result<Picture, DecodeError> {
    if max_width == 0 || max_height == 0 {
        return Err(DecodeError::NoRoom);
    }
    Ok(to_picture(&fit(
        decode_for_room(path, max_width, max_height)?,
        max_width,
        max_height,
    )))
}

/// A format that the `image` crate does not read, with its own module: how its name is recognised and how a file of it
/// is drawn. A new format is one more line here and a module of its own.
struct Special {
    is: fn(&Path) -> bool,
    draw: fn(&Path) -> Result<RgbaImage, DecodeError>,
    /// The endings of the names `is` takes (without the dot), for the masks of file managers (`peekel --masks`); a test
    /// holds them to `is`.
    endings: &'static [&'static str],
}

const SPECIAL: [Special; 15] = [
    Special {
        is: crate::raw::is_raw,
        draw: crate::raw::render,
        endings: &crate::raw::EXTENSIONS,
    },
    Special {
        is: crate::dds::is_dds,
        draw: crate::dds::render,
        endings: &["dds"],
    },
    Special {
        is: crate::jxl::is_jxl,
        draw: crate::jxl::render,
        endings: &["jxl"],
    },
    Special {
        is: crate::svg::is_svg,
        draw: crate::svg::render,
        endings: &["svg", "svgz"],
    },
    Special {
        is: crate::pdf::is_pdf,
        draw: crate::pdf::render_first_page,
        endings: &["pdf"],
    },
    Special {
        is: crate::djvu::is_djvu,
        draw: crate::djvu::render_first_page,
        endings: &["djvu", "djv"],
    },
    Special {
        is: crate::fb2::is_fb2,
        draw: crate::fb2::render_first_page,
        endings: &["fb2", "fb2.zip", "fbz"],
    },
    Special {
        is: crate::epub::is_epub,
        draw: crate::epub::render_first_page,
        endings: &["epub"],
    },
    Special {
        is: crate::html::is_html,
        draw: crate::html::render_first_page,
        endings: &["html", "htm", "xhtml"],
    },
    Special {
        is: crate::docx::is_docx,
        draw: crate::docx::render_first_page,
        endings: &["docx"],
    },
    Special {
        is: crate::odt::is_odt,
        draw: crate::odt::render_first_page,
        endings: &["odt"],
    },
    Special {
        is: crate::ods::is_ods,
        draw: crate::ods::render_first_page,
        endings: &["ods"],
    },
    Special {
        is: crate::odp::is_odp,
        draw: crate::odp::render_first_page,
        endings: &["odp"],
    },
    Special {
        is: crate::pptx::is_pptx,
        draw: crate::pptx::render_first_page,
        endings: &["pptx"],
    },
    Special {
        is: crate::xlsx::is_xlsx,
        draw: crate::xlsx::render_first_page,
        endings: &["xlsx"],
    },
];

/// The endings of the names of the special formats (without the dot, small letters): what [`is_special`] takes, for the masks of
/// file managers.
pub fn special_endings() -> impl Iterator<Item = &'static str> {
    SPECIAL.iter().flat_map(|s| s.endings.iter().copied())
}

/// Whether the name says a format of its own (SVG, PDF, ...) and not one of the pictures `image` reads.
pub fn is_special(path: &Path) -> bool {
    SPECIAL.iter().any(|s| (s.is)(path))
}

/// As [`decode_full`], but a DjVu page (a scan of 10 to 20 million pixels) is made at a size not smaller than the box when the box is
/// at least twice as small, which is far less work than the page whole; the caller shrinks the picture to the box (see [`fit`]).
/// An SVG is drawn as large as fits in the box, and not drawn large and shrunk. Any other file is read at its own size.
pub fn decode_for_room(path: &Path, max_width: usize, max_height: usize) -> Result<RgbaImage, DecodeError> {
    if crate::djvu::is_djvu(path) {
        return crate::djvu::render_within(path, max_width, max_height);
    }
    if crate::svg::is_svg(path) {
        return crate::svg::render_within(path, max_width, max_height);
    }
    decode_full(path)
}

/// As [`decode_for_room`], with a line saying what the file holds that was not drawn, when something was not (an SVG's linked
/// files, drawings inside refused by the limits, pictures over them: [`crate::svg::Skipped`]).
pub fn decode_for_room_noted(
    path: &Path,
    max_width: usize,
    max_height: usize,
) -> Result<(RgbaImage, Option<String>), DecodeError> {
    if crate::svg::is_svg(path) {
        let drawing = crate::svg::Drawing::open(path)?;
        let image = drawing.render_within(max_width, max_height)?;
        return Ok((image, drawing.skipped().note()));
    }
    decode_for_room(path, max_width, max_height).map(|image| (image, None))
}

/// Reads `path` and turns it upright, at its own size.
pub fn decode_full(path: &Path) -> Result<RgbaImage, DecodeError> {
    if let Some(special) = SPECIAL.iter().find(|s| (s.is)(path)) {
        return (special.draw)(path);
    }
    decode_reader(ImageReader::open(path).map_err(unreadable)?, MAX_PIXELS, 1)
}

/// A line of the contents of a book: how deep it is (0 for the top level), its title, and the page (from 0) it leads to, if it leads to
/// one of the book's pages.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContentsItem {
    pub depth: usize,
    pub title: String,
    pub page: Option<usize>,
}

/// The contents of a book (its bookmarks), for a list to jump from: `Some` for a DjVu book or a PDF that has them and an FB2 or EPUB book with contents; `None` for a book with
/// none and for the kinds of file that have no contents.
pub fn contents(path: &Path) -> Result<Option<Vec<ContentsItem>>, DecodeError> {
    if crate::djvu::is_djvu(path) {
        return crate::djvu::contents(path);
    }
    if crate::pdf::is_pdf(path) {
        return crate::pdf_outline::contents(path);
    }
    if crate::fb2::is_fb2(path) {
        return crate::fb2::contents(path);
    }
    if crate::epub::is_epub(path) {
        return crate::epub::contents(path);
    }
    if crate::html::is_html(path) {
        return crate::html::contents(path);
    }
    if crate::docx::is_docx(path) {
        return crate::docx::contents(path);
    }
    Ok(None)
}

/// The cover picture of an EPUB or FB2 book, taken from the book's own picture without laying the book out (Peekel TV, #235: a
/// library's covers had waited for each book to be laid out whole, 25 s for a long one on a tablet): `epub::cover`, `fb2::cover`.
/// The picture as it is, within the pixels of one picture of a book. `None` for a book with no cover picture, one that cannot be read,
/// and every other kind of file (a PDF or DjVu: its first page is its cover).
pub fn cover(path: &Path) -> Option<RgbaImage> {
    if crate::fb2::is_fb2(path) {
        return crate::fb2::cover(path);
    }
    if crate::epub::is_epub(path) {
        return crate::epub::cover(path);
    }
    None
}

/// The text of each page of a book, for a search: `Some` for a DjVu file that has a text layer, a PDF that has text, or an FB2 or EPUB
/// book (an empty string for a page without); `None` for a book with none (a scan) and for any other file.
pub fn page_texts(path: &Path) -> Result<Option<Vec<String>>, DecodeError> {
    if crate::djvu::is_djvu(path) {
        return crate::djvu::page_texts(path);
    }
    if crate::pdf::is_pdf(path) {
        return crate::pdf_text::page_texts(path);
    }
    if crate::fb2::is_fb2(path) {
        return crate::fb2::page_texts(path);
    }
    if crate::epub::is_epub(path) {
        return crate::epub::page_texts(path);
    }
    if crate::html::is_html(path) {
        return crate::html::page_texts(path);
    }
    if crate::docx::is_docx(path) {
        return crate::docx::page_texts(path);
    }
    Ok(None)
}

/// Marks on `image` (page `page` of the file as `decode_page` gave it) the words that `needle` (made by `djvu::normalise`) is in: for a
/// DjVu book with the zones of its text layer, a PDF with text and an FB2 or EPUB book; nothing is marked in any other file. How many words were marked.
pub fn mark_words(path: &Path, page: usize, needle: &str, image: &mut RgbaImage) -> Result<usize, DecodeError> {
    if crate::djvu::is_djvu(path) {
        return crate::djvu::mark_words(path, page, needle, image);
    }
    if crate::pdf::is_pdf(path) {
        return crate::pdf_text::mark_words(path, page, needle, image);
    }
    if crate::fb2::is_fb2(path) {
        return crate::fb2::mark_words(path, page, needle, image);
    }
    if crate::epub::is_epub(path) {
        return crate::epub::mark_words(path, page, needle, image);
    }
    if crate::html::is_html(path) {
        return crate::html::mark_words(path, page, needle, image);
    }
    if crate::docx::is_docx(path) {
        return crate::docx::mark_words(path, page, needle, image);
    }
    Ok(0)
}

/// Whether the file is a book whose text flows (FB2, EPUB, an HTML page, a Word document read whole): laid out into pages
/// here, at the size of text the reader chose (`book::set_text_size`).
pub fn text_flows(path: &Path) -> bool {
    crate::fb2::is_fb2(path) || crate::epub::is_epub(path) || crate::html::is_html(path) || crate::docx::is_docx(path)
}

/// The place of page `page` in the text of a book whose text flows (how many words come before it), which stays when the size of the
/// text changes; `None` for any other file.
pub fn place_of(path: &Path, page: usize) -> Result<Option<usize>, DecodeError> {
    if crate::fb2::is_fb2(path) {
        return crate::fb2::place_of(path, page).map(Some);
    }
    if crate::epub::is_epub(path) {
        return crate::epub::place_of(path, page).map(Some);
    }
    if crate::html::is_html(path) {
        return crate::html::place_of(path, page).map(Some);
    }
    if crate::docx::is_docx(path) {
        return crate::docx::place_of(path, page).map(Some);
    }
    Ok(None)
}

/// The page of a book whose text flows (FB2, EPUB, HTML) that place `place` ([`place_of`], kept by the reader) is on, drawn for the
/// box `max_width` x `max_height`, as soon as the part of the book it is in is laid out (a chapter: the rest is laid out when it is
/// turned to, or by any call that needs the whole book, such as [`page_count`] on a thread of the reader's own); with the pages before
/// and after it ([`turn_to`]) and its number and the number of pages once they are known (Peekel TV, #235). `None` for any other file.
pub fn open_at(
    path: &Path,
    place: usize,
    max_width: usize,
    max_height: usize,
) -> Result<Option<crate::book::Shown>, DecodeError> {
    let Some(read) = blocks_of(path) else {
        return Ok(None);
    };
    // a book opened at its start reads its start first, the rest after it on a thread of its own (an EPUB's)
    // one opened again inside it reads the items around its place first, when its index is kept (`book::set_index_dir`)
    let start = if place == 0 { start_of(path) } else { None };
    let window = if place == 0 { None } else { window_of(path) };
    crate::book::open_at(path, (read, start, window), place, max_width, max_height).map(Some)
}

/// The page `spot` names (the `previous` or `next` of a page [`open_at`] or this gave), drawn for the box; `None` for a file whose text
/// does not flow.
pub fn turn_to(
    path: &Path,
    spot: crate::book::Spot,
    max_width: usize,
    max_height: usize,
) -> Result<Option<crate::book::Shown>, DecodeError> {
    let Some(read) = blocks_of(path) else {
        return Ok(None);
    };
    crate::book::turn_to(path, read, spot, max_width, max_height).map(Some)
}

/// The number of pages of a book whose text flows, the whole of it laid out (what [`open_at`] leaves for later); `None` for any other
/// file.
pub fn page_count(path: &Path) -> Result<Option<usize>, DecodeError> {
    let Some(read) = blocks_of(path) else {
        return Ok(None);
    };
    Ok(Some(crate::book::laid(path, read)?.pages.len()))
}

/// The reader of the blocks of a book whose text flows, by its kind.
type ReadBlocks = fn(&Path) -> Result<Vec<crate::book::Block>, DecodeError>;

/// The reader of the start of a book of a format that reads by parts (`crate::epub::start_blocks`): its blocks, and whether they are
/// all of it.
pub type ReadStart = fn(&Path) -> Result<(Vec<crate::book::Block>, bool), DecodeError>;

/// The reader of a book's start, for a format that has one.
fn start_of(path: &Path) -> Option<ReadStart> {
    crate::epub::is_epub(path).then_some(crate::epub::start_blocks as ReadStart)
}

/// The reader of some items of a book's spine alone (`crate::epub::window_blocks`): their blocks, as the whole book has them.
pub type ReadWindow = fn(&Path, std::ops::Range<usize>) -> Result<Vec<crate::book::Block>, DecodeError>;

/// The reader of items of a book's spine, for a format that reads by parts.
fn window_of(path: &Path) -> Option<ReadWindow> {
    crate::epub::is_epub(path).then_some(crate::epub::window_blocks as ReadWindow)
}
fn blocks_of(path: &Path) -> Option<ReadBlocks> {
    if crate::fb2::is_fb2(path) {
        Some(crate::fb2::blocks)
    } else if crate::epub::is_epub(path) {
        Some(crate::epub::blocks)
    } else if crate::html::is_html(path) {
        Some(crate::html::blocks)
    } else if crate::docx::is_docx(path) {
        Some(crate::docx::blocks)
    } else {
        None
    }
}

/// The page that place `place` (from [`place_of`]) is on at the size of the text now; `None` for a file whose text does not flow.
pub fn page_at(path: &Path, place: usize) -> Result<Option<usize>, DecodeError> {
    if crate::fb2::is_fb2(path) {
        return crate::fb2::page_at(path, place).map(Some);
    }
    if crate::epub::is_epub(path) {
        return crate::epub::page_at(path, place).map(Some);
    }
    if crate::html::is_html(path) {
        return crate::html::page_at(path, place).map(Some);
    }
    if crate::docx::is_docx(path) {
        return crate::docx::page_at(path, place).map(Some);
    }
    Ok(None)
}

/// Page `page` (counted from 0) of the file at `path` and the number of pages it has: a PDF, a DjVu file or an FB2 or EPUB book has many, anything else one
/// (and `page` is not looked at). A page past the end is the last.
pub fn decode_page(path: &Path, page: usize) -> Result<(RgbaImage, usize), DecodeError> {
    if crate::pdf::is_pdf(path) {
        return crate::pdf::render_page(path, page);
    }
    if crate::djvu::is_djvu(path) {
        return crate::djvu::render_page(path, page);
    }
    if crate::fb2::is_fb2(path) {
        return crate::fb2::render_page(path, page);
    }
    if crate::epub::is_epub(path) {
        return crate::epub::render_page(path, page);
    }
    if crate::html::is_html(path) {
        return crate::html::render_page(path, page);
    }
    if crate::docx::is_docx(path) {
        return crate::docx::render_page(path, page);
    }
    decode_full(path).map(|image| (image, 1))
}

/// As [`decode_page`], but a page of a DjVu file or a PDF is drawn at about the size at which it fits the box `max_width` x
/// `max_height`, never smaller ([`render_page_scaled`]): a scan of 10 to 20 million pixels shown on a screen needs a small part of that.
/// A box as large as the page gives the page as [`decode_page`] does (a DjVu page: a box more than half as large). A page of a book
/// whose text flows (FB2, EPUB, HTML) is drawn anew at the size at which it fits the box, smaller or larger than [`decode_page`] gives it
/// (`book::page_within`). Any other file is as [`decode_page`] gives it.
pub fn decode_page_within(
    path: &Path,
    page: usize,
    max_width: usize,
    max_height: usize,
) -> Result<(RgbaImage, usize), DecodeError> {
    match page_size(path, page) {
        Some(size) => {
            let ((w, h), _) = size?;
            let scale = crate::view::fit_scale((w, h), (max_width, max_height)).min(1.0);
            render_page_scaled(path, page, scale)
        }
        None if crate::fb2::is_fb2(path) => crate::fb2::render_page_within(path, page, max_width, max_height),
        None if crate::epub::is_epub(path) => crate::epub::render_page_within(path, page, max_width, max_height),
        None if crate::html::is_html(path) => crate::html::render_page_within(path, page, max_width, max_height),
        None if crate::docx::is_docx(path) => crate::docx::render_page_within(path, page, max_width, max_height),
        None => decode_page(path, page),
    }
}

/// For a book whose text flows ([`text_flows`]): the part `part` of page `page` as laid out last (x, y, width, height in fractions
/// of the page, 0 to 1) drawn alone, exactly `width` x `height` pixels, and how many pages there are: a reader's loupe, the text
/// drawn anew at that size, nothing else of the page drawn. `None` for any other file.
pub fn render_text_part(
    path: &Path,
    page: usize,
    part: [f64; 4],
    width: u32,
    height: u32,
) -> Option<Result<(RgbaImage, usize), DecodeError>> {
    if crate::fb2::is_fb2(path) {
        Some(crate::fb2::render_page_part(path, page, part, width, height))
    } else if crate::epub::is_epub(path) {
        Some(crate::epub::render_page_part(path, page, part, width, height))
    } else if crate::html::is_html(path) {
        Some(crate::html::render_page_part(path, page, part, width, height))
    } else if crate::docx::is_docx(path) {
        Some(crate::docx::render_page_part(path, page, part, width, height))
    } else {
        None
    }
}

/// The size of a page in pixels (width, height) and how many pages the file has.
pub type PageSize = ((u32, u32), usize);

/// For a file whose pages can be drawn smaller than [`decode_page`] gives them (a DjVu file, a PDF): the size of page `page` as
/// [`decode_page`] gives it, and how many pages there are; `None` for any other file.
pub fn page_size(path: &Path, page: usize) -> Option<Result<PageSize, DecodeError>> {
    if crate::djvu::is_djvu(path) {
        Some(crate::djvu::page_size(path, page))
    } else if crate::pdf::is_pdf(path) {
        Some(crate::pdf::page_size(path, page))
    } else {
        None
    }
}

/// The part of its size (0 to 1) up to which a page of `path` is made directly smaller by [`render_page_scaled`]; above it the whole
/// page is made (a DjVu page is put together from layers at most halved; a PDF is drawn at any scale). `None` for a file whose pages
/// are not drawn smaller.
pub fn smaller_up_to(path: &Path) -> Option<f64> {
    if crate::djvu::is_djvu(path) {
        Some(0.5)
    } else if crate::pdf::is_pdf(path) {
        Some(0.999)
    } else {
        None
    }
}

/// Page `page` of a DjVu file or a PDF drawn at about `scale` (0 to 1) of the size [`decode_page`] gives it, never smaller, and how many
/// pages there are; any other file as [`decode_page`] gives it.
pub fn render_page_scaled(path: &Path, page: usize, scale: f64) -> Result<(RgbaImage, usize), DecodeError> {
    if crate::djvu::is_djvu(path) {
        return crate::djvu::render_page_scaled(path, page, scale);
    }
    if crate::pdf::is_pdf(path) {
        return crate::pdf::render_page_scaled(path, page, scale);
    }
    decode_page(path, page)
}

/// The part `part` of page `page` (in the pixels of the page as [`decode_page`] gives it, as `content::content_box` finds it) made
/// exactly `width` x `height` pixels, each side scaled on its own. A DjVu page is made at the size at which the part is that size and
/// the part is cut out, with no shrinking after (the part may be up to a pixel off where it starts); a part to be made bigger than it
/// is, and any other file, is cut from the page as [`render_page_scaled`] draws it and resized to the size. A PDF draws only the part,
/// at the size asked for, larger than the page too (`pdf::render_part`; past its limits, as any other file); a DjVu part of a quarter
/// of the page or less is put together alone (`djvu::render_part`). With how many pages
/// there are.
pub fn render_page_part(
    path: &Path,
    page: usize,
    part: crate::content::PageBox,
    width: u32,
    height: u32,
) -> Result<(RgbaImage, usize), DecodeError> {
    let (width, height) = (width.max(1), height.max(1));
    if crate::pdf::is_pdf(path) {
        match crate::pdf::render_part(path, page, part, width, height) {
            Err(DecodeError::TooLarge) => {}
            drawn => return drawn,
        }
    }
    let Some(size) = page_size(path, page) else {
        let (image, count) = decode_page(path, page)?;
        return Ok((
            cut_to(&image, part, (image.width(), image.height()), width, height),
            count,
        ));
    };
    let ((page_w, page_h), _) = size?;
    let (part_w, part_h) = (part.width.max(1), part.height.max(1));
    // a small part of a DjVu page (a quarter of it or less: a loupe's place, not a page cropped to its print) is put together alone,
    // about its own size in memory where the page is some 20 MB (`djvu::render_part`)
    if crate::djvu::is_djvu(path) && u64::from(part_w) * u64::from(part_h) * 4 <= u64::from(page_w) * u64::from(page_h)
    {
        return crate::djvu::render_part(path, page, part, width, height);
    }
    // the size of the whole page at which the part is `width` x `height`
    let whole = |page: u32, out: u32, part: u32| (f64::from(page) * f64::from(out) / f64::from(part)).round() as u32;
    let (out_w, out_h) = (whole(page_w, width, part_w), whole(page_h, height, part_h));
    if crate::djvu::is_djvu(path) && (width..=page_w).contains(&out_w) && (height..=page_h).contains(&out_h) {
        let (image, count) = crate::djvu::render_page_exact(path, page, out_w as usize, out_h as usize)?;
        if image.dimensions() == (out_w, out_h) {
            let at = |start: u32, out: u32, page: u32, side: u32| {
                ((f64::from(start) * f64::from(out) / f64::from(page)).round() as u32).min(out.saturating_sub(side))
            };
            let (x, y) = (at(part.x, out_w, page_w, width), at(part.y, out_h, page_h, height));
            return Ok((image::imageops::crop_imm(&image, x, y, width, height).to_image(), count));
        }
    }
    let scale = (f64::from(out_w) / f64::from(page_w)).max(f64::from(out_h) / f64::from(page_h));
    let (image, count) = render_page_scaled(path, page, scale.min(1.0))?;
    Ok((cut_to(&image, part, (page_w, page_h), width, height), count))
}

/// The part `part` (in the pixels of a page of `page` size) of `image` (that page drawn at any size), resized to `width` x `height`.
fn cut_to(image: &RgbaImage, part: crate::content::PageBox, page: (u32, u32), width: u32, height: u32) -> RgbaImage {
    let (iw, ih) = image.dimensions();
    let fx = f64::from(iw) / f64::from(page.0.max(1));
    let fy = f64::from(ih) / f64::from(page.1.max(1));
    let x = ((f64::from(part.x) * fx).round() as u32).min(iw.saturating_sub(1));
    let y = ((f64::from(part.y) * fy).round() as u32).min(ih.saturating_sub(1));
    let w = ((f64::from(part.width) * fx).round() as u32).clamp(1, iw - x);
    let h = ((f64::from(part.height) * fy).round() as u32).clamp(1, ih - y);
    let cut = image::imageops::crop_imm(image, x, y, w, h).to_image();
    if cut.dimensions() == (width, height) {
        return cut;
    }
    crate::resize::triangle(&cut, width, height)
}

/// A picture held in memory (one inside a document), turned upright, at its own size.
/// One that claims more than `max_pixels` is refused before it is decoded.
pub fn decode_bytes(bytes: &[u8], max_pixels: u64) -> Result<RgbaImage, DecodeError> {
    decode_reader(ImageReader::new(std::io::Cursor::new(bytes)), max_pixels, 1)
}

/// The size of the picture in `bytes` as `decode_bytes` gives it (turned as its EXIF says), read from its header only; the same error
/// as `decode_bytes` for one that is not a picture or has more than `max_pixels`.
pub(crate) fn picture_size(bytes: &[u8], max_pixels: u64) -> Result<(u32, u32), DecodeError> {
    let mut decoder = ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .map_err(unreadable)?
        .into_decoder()
        .map_err(unreadable)?;
    let (w, h) = decoder.dimensions();
    if u64::from(w) * u64::from(h) > max_pixels.min(MAX_PIXELS) {
        return Err(DecodeError::TooLarge);
    }
    use image::metadata::Orientation::{Rotate90, Rotate90FlipH, Rotate270, Rotate270FlipH};
    let turned = matches!(
        decoder.orientation().map_err(unreadable)?,
        Rotate90 | Rotate90FlipH | Rotate270 | Rotate270FlipH
    );
    Ok(if turned { (h, w) } else { (w, h) })
}

/// zune-jpeg's decoder of a JPEG in memory.
type JpegOf<'b> = zune_jpeg::JpegDecoder<zune_jpeg::zune_core::bytestream::ZCursor<&'b [u8]>>;

/// The JPEG in `bytes`, when it is one that zune-jpeg's reduced IDCT decodes smaller (sequential, not progressive: a progressive one
/// keeps every coefficient of the whole picture; of luma, YCbCr or RGB), and its size as coded (before it is turned).
fn reducible_jpeg(bytes: &[u8]) -> Option<(JpegOf<'_>, u32, u32)> {
    use zune_jpeg::zune_core::bytestream::ZCursor;
    use zune_jpeg::zune_core::colorspace::ColorSpace;
    use zune_jpeg::zune_core::options::DecoderOptions;
    if !bytes.starts_with(&[0xFF, 0xD8]) {
        return None;
    }
    let options = DecoderOptions::default()
        .set_max_width(usize::from(u16::MAX))
        .set_max_height(usize::from(u16::MAX));
    let mut decoder = zune_jpeg::JpegDecoder::new_with_options(ZCursor::new(bytes), options);
    decoder.decode_headers().ok()?;
    let info = decoder.info()?;
    if !info.sof.is_sequential_dct() {
        return None;
    }
    let out = match decoder.input_colorspace()? {
        ColorSpace::YCbCr | ColorSpace::RGB => ColorSpace::RGB,
        ColorSpace::Luma => ColorSpace::Luma,
        _ => return None,
    };
    decoder.set_options(
        DecoderOptions::default()
            .set_max_width(usize::from(u16::MAX))
            .set_max_height(usize::from(u16::MAX))
            .jpeg_set_out_colorspace(out),
    );
    Some((decoder, u32::from(info.width), u32::from(info.height)))
}

/// Whether the picture in `bytes` is a JPEG that `reduced_jpeg` decodes smaller.
pub(crate) fn is_reducible_jpeg(bytes: &[u8]) -> bool {
    reducible_jpeg(bytes).is_some()
}

/// The JPEG in `bytes` decoded at 1/8, 1/4 or 1/2 of its size, the smallest that still covers `target` (its size once turned as its
/// EXIF says), turned and in sRGB as `decode_bytes` gives it; `None` when it is not such a JPEG (`reducible_jpeg`), no reduced size
/// covers `target`, or its data are spoilt. A picture of 100 million pixels so takes a quarter of them or less in memory.
pub(crate) fn reduced_jpeg(bytes: &[u8], max_pixels: u64, target: (u32, u32)) -> Option<RgbaImage> {
    use zune_jpeg::zune_core::options::JpegScale;
    let (mut decoder, w, h) = reducible_jpeg(bytes)?;
    if u64::from(w) * u64::from(h) > max_pixels.min(MAX_PIXELS) {
        return None;
    }
    let orientation = ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .ok()?
        .into_decoder()
        .ok()?
        .orientation()
        .ok()?;
    use image::metadata::Orientation::{Rotate90, Rotate90FlipH, Rotate270, Rotate270FlipH};
    let turned = matches!(orientation, Rotate90 | Rotate90FlipH | Rotate270 | Rotate270FlipH);
    let (tw, th) = if turned { (target.1, target.0) } else { target };
    let scale = [JpegScale::Eighth, JpegScale::Quarter, JpegScale::Half]
        .into_iter()
        .find(|&scale| {
            decoder
                .scaled_dimensions(scale)
                .is_some_and(|(sw, sh)| sw as u64 >= u64::from(tw) && sh as u64 >= u64::from(th))
        })?;
    let (sw, sh) = decoder.scaled_dimensions(scale)?;
    let mut out = vec![0u8; decoder.scaled_output_buffer_size(scale)?];
    decoder.decode_scaled_into(scale, &mut out).ok()?;
    let (sw, sh) = (u32::try_from(sw).ok()?, u32::try_from(sh).ok()?);
    let mut picture = if out.len() == sw as usize * sh as usize {
        DynamicImage::ImageLuma8(image::GrayImage::from_raw(sw, sh, out)?)
    } else {
        DynamicImage::ImageRgb8(image::RgbImage::from_raw(sw, sh, out)?)
    };
    picture.apply_orientation(orientation);
    let mut rgba = picture.into_rgba8();
    if let Some(profile) = decoder.icc_profile() {
        crate::icc::to_srgb(&mut rgba, &profile);
    }
    Some(rgba)
}

/// The same for a picture that is a part of another file (the preview of a RAW photograph), which says in its own EXIF
/// how it is turned, if it does; when it does not, `fallback` is the EXIF orientation (1 to 8) of the file it is in.
pub(crate) fn decode_bytes_oriented(bytes: &[u8], max_pixels: u64, fallback: u16) -> Result<RgbaImage, DecodeError> {
    decode_reader(ImageReader::new(std::io::Cursor::new(bytes)), max_pixels, fallback)
}

fn decode_reader<R: std::io::BufRead + std::io::Seek>(
    reader: ImageReader<R>,
    max_pixels: u64,
    fallback: u16,
) -> Result<RgbaImage, DecodeError> {
    let mut decoder = reader
        .with_guessed_format()
        .map_err(unreadable)?
        .into_decoder()
        .map_err(unreadable)?;
    let (w, h) = decoder.dimensions();
    if u64::from(w) * u64::from(h) > max_pixels.min(MAX_PIXELS) {
        return Err(DecodeError::TooLarge);
    }
    let mut orientation = decoder.orientation().map_err(unreadable)?;
    if orientation == image::metadata::Orientation::NoTransforms
        && let Some(from_file) = u8::try_from(fallback)
            .ok()
            .and_then(image::metadata::Orientation::from_exif)
    {
        orientation = from_file;
    }
    let profile = decoder.icc_profile().ok().flatten();
    let mut picture = DynamicImage::from_decoder(decoder).map_err(unreadable)?;
    picture.apply_orientation(orientation);
    let mut rgba = picture.into_rgba8();
    if let Some(profile) = profile {
        crate::icc::to_srgb(&mut rgba, &profile);
    }
    Ok(rgba)
}

/// `img` scaled down to fit the box, keeping its proportions; it is returned as it is when it fits already.
pub fn fit(img: RgbaImage, max_width: usize, max_height: usize) -> RgbaImage {
    let (w, h) = img.dimensions();
    if w == 0 || h == 0 {
        return img;
    }
    let scale = (max_width as f64 / f64::from(w))
        .min(max_height as f64 / f64::from(h))
        .min(1.0);
    // Math.Round of the C# rounds halves to even
    let target = |side: u32| ((f64::from(side) * scale).round_ties_even() as u32).max(1);
    let (tw, th) = (target(w), target(h));
    if (tw, th) == (w, h) {
        return img;
    }
    let mut current = img;
    while current.width() / 2 >= tw && current.height() / 2 >= th {
        current = halve(&current);
    }
    if current.dimensions() == (tw, th) {
        return current;
    }
    crate::resize::triangle(&current, tw, th)
}

/// Half the size: each pixel the mean of a 2 × 2 block, weighted by alpha so a transparent pixel's colour does not
/// leak into its neighbours. An odd last row or column is dropped.
///
/// Rows are shared out among the cores (a 20 MP photo is halved twice, and one core took about 100 ms of the 150 the
/// shrink needs). A block of four opaque pixels, which is every pixel of a JPEG, is a plain mean: the same bytes the
/// weighted formula gives for it (the unit tests check that against the formula on random pictures).
pub(crate) fn halve(img: &RgbaImage) -> RgbaImage {
    /// Below this many output pixels the threads cost more than they save.
    const PARALLEL_FROM: usize = 1 << 16;

    let (w, h) = (img.width() as usize / 2, img.height() as usize / 2);
    let mut out = vec![0u8; w * h * 4];
    if w > 0 && h > 0 {
        let src = img.as_raw();
        let src_stride = img.width() as usize * 4;
        let threads = if w * h < PARALLEL_FROM {
            1
        } else {
            crate::guard::threads(h)
        };
        let rows_per_thread = h.div_ceil(threads);
        std::thread::scope(|scope| {
            for (n, chunk) in out.chunks_mut(rows_per_thread * w * 4).enumerate() {
                scope.spawn(move || halve_rows(src, src_stride, w, n * rows_per_thread, chunk));
            }
        });
    }
    RgbaImage::from_raw(w as u32, h as u32, out).unwrap_or_else(|| RgbaImage::new(w as u32, h as u32))
}

/// The output rows `first_row..` that fit in `out`, each pixel from a 2 × 2 block of `src` (rows `src_stride` bytes).
fn halve_rows(src: &[u8], src_stride: usize, width: usize, first_row: usize, out: &mut [u8]) {
    for (r, row) in out.chunks_mut(width * 4).enumerate() {
        let y = first_row + r;
        let top = &src[2 * y * src_stride..];
        let bottom = &src[(2 * y + 1) * src_stride..];
        for (x, pixel) in row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let at = x * 8;
            let block = [
                &top[at..at + 4],
                &top[at + 4..at + 8],
                &bottom[at..at + 4],
                &bottom[at + 4..at + 8],
            ];
            let alpha: u32 = block.iter().map(|p| u32::from(p[3])).sum();
            if alpha == 4 * 255 {
                for ch in 0..3 {
                    let sum: u32 = block.iter().map(|p| u32::from(p[ch])).sum();
                    pixel[ch] = ((sum + 2) / 4) as u8;
                }
                pixel[3] = 255;
            } else {
                for ch in 0..3 {
                    let sum: u32 = block.iter().map(|p| u32::from(p[ch]) * u32::from(p[3])).sum();
                    pixel[ch] = (sum + alpha / 2).checked_div(alpha).unwrap_or(0) as u8;
                }
                pixel[3] = ((alpha + 2) / 4) as u8;
            }
        }
    }
}

/// The pixels of `img` as a [`Picture`].
pub fn to_picture(img: &RgbaImage) -> Picture {
    let argb = img
        .pixels()
        .map(|p| u32::from(p[3]) << 24 | u32::from(p[0]) << 16 | u32::from(p[1]) << 8 | u32::from(p[2]))
        .collect();
    Picture {
        width: img.width() as usize,
        height: img.height() as usize,
        argb,
    }
}

/// Lays the pixels (`0xAARRGGBB`) over `background`: each becomes opaque, a half clear one half its own colour and half the
/// background's. A Sixel picture has no half-clear pixel, so this is what makes a soft shadow or a half-clear shape look as
/// it should.
pub fn composite_over(argb: &mut [u32], background: [u8; 3]) {
    let [br, bg, bb] = background;
    for p in argb {
        let a = *p >> 24;
        if a < 255 {
            let mix = |shift: u32, back: u8| (((*p >> shift) & 255) * a + u32::from(back) * (255 - a) + 127) / 255;
            *p = 0xFF00_0000 | mix(16, br) << 16 | mix(8, bg) << 8 | mix(0, bb);
        }
    }
}

#[cfg(test)]
#[allow(clippy::expect_used)] // a test that cannot decode its own fixture should stop at once
mod tests {
    use super::*;
    use image::Rgba;

    #[test]
    fn the_endings_given_for_the_masks_are_those_each_format_takes() {
        for special in &SPECIAL {
            assert!(!special.endings.is_empty());
            for ending in special.endings {
                assert_eq!(*ending, ending.to_ascii_lowercase());
                for name in [format!("a.{ending}"), format!("A.{}", ending.to_ascii_uppercase())] {
                    assert!((special.is)(Path::new(&name)), "{name}");
                }
            }
        }
        assert!(special_endings().any(|e| e == "fb2.zip"));
        assert!(special_endings().all(|e| is_special(Path::new(&format!("x.{e}")))));
    }

    #[test]
    fn composite_over_mixes_by_the_alpha_and_leaves_an_opaque_pixel_alone() {
        let mut pixels = [0xFF11_2233, 0x0000_0000, 0x80FF_0000, 0x00FF_FFFF];
        composite_over(&mut pixels, [0, 0, 128]);
        assert_eq!(pixels[0], 0xFF11_2233, "opaque: as it was");
        assert_eq!(pixels[1], 0xFF00_0080, "clear: the background");
        assert_eq!(pixels[2], 0xFF80_0040, "half clear red over blue: half and half");
        assert_eq!(pixels[3], 0xFF00_0080, "clear whatever its colour");
    }

    fn image_path(name: &str) -> std::path::PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests")
            .join("images")
            .join(name)
    }

    fn rgb(p: u32) -> (u32, u32, u32) {
        ((p >> 16) & 255, (p >> 8) & 255, p & 255)
    }

    #[test]
    fn a_photo_is_turned_the_way_its_exif_says() {
        // each file is stored turned some way and says so: all show 40 x 20, red left, blue right, green top left
        for orientation in 1..=8 {
            let got = decode(&image_path(&format!("exif-{orientation}.jpg")), 400, 400).expect("decodes");
            assert_eq!((got.width, got.height), (40, 20), "exif-{orientation}");
            let at = |x: usize, y: usize| rgb(got.argb[y * got.width + x]);
            let (r, g, b) = at(2, 2);
            assert!(
                g > 150 && r < 80,
                "exif-{orientation}: green at the top left, got {:?}",
                (r, g, b)
            );
            let (r, _, b) = at(12, 10);
            assert!(r > 150 && b < 80, "exif-{orientation}: red on the left");
            let (r, _, b) = at(30, 10);
            assert!(b > 150 && r < 80, "exif-{orientation}: blue on the right");
        }
    }

    #[test]
    fn a_picture_is_scaled_down_to_fit_and_never_up() {
        let small = decode(&image_path("exif-1.jpg"), 20, 20).expect("decodes");
        assert_eq!((small.width, small.height), (20, 10), "proportions kept");
        let roomy = decode(&image_path("exif-1.jpg"), 4000, 4000).expect("decodes");
        assert_eq!((roomy.width, roomy.height), (40, 20), "not scaled up");
    }

    #[test]
    fn nothing_decodes_into_no_room() {
        assert!(matches!(
            decode(&image_path("exif-1.jpg"), 0, 10),
            Err(DecodeError::NoRoom)
        ));
        assert!(matches!(
            decode(&image_path("exif-1.jpg"), 10, 0),
            Err(DecodeError::NoRoom)
        ));
    }

    #[test]
    fn a_missing_file_and_a_file_that_is_no_picture_are_errors_not_panics() {
        assert!(matches!(
            decode(&image_path("nothing.png"), 10, 10),
            Err(DecodeError::Unreadable(_))
        ));
        let not_a_picture = Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml");
        assert!(matches!(
            decode(&not_a_picture, 10, 10),
            Err(DecodeError::Unreadable(_))
        ));
    }

    #[test]
    fn halving_averages_a_checkerboard_to_grey_and_keeps_a_flat_colour() {
        let board = RgbaImage::from_fn(8, 8, |x, y| {
            if (x + y) % 2 == 0 {
                Rgba([0, 0, 0, 255])
            } else {
                Rgba([255, 255, 255, 255])
            }
        });
        let grey = fit(board, 4, 4);
        assert!(
            grey.pixels().all(|p| (126..=129).contains(&p[0]) && p[3] == 255),
            "{:?}",
            grey.get_pixel(0, 0)
        );
        let flat = fit(RgbaImage::from_pixel(64, 48, Rgba([10, 200, 30, 255])), 8, 6);
        assert_eq!((flat.width(), flat.height()), (8, 6));
        assert!(flat.pixels().all(|p| p.0 == [10, 200, 30, 255]));
    }

    /// The first version, one pixel at a time through `get_pixel`: what `halve` must give the same bytes as.
    fn halve_reference(img: &RgbaImage) -> RgbaImage {
        let (w, h) = (img.width() / 2, img.height() / 2);
        RgbaImage::from_fn(w, h, |x, y| {
            let mut sum = [0u32; 3];
            let mut alpha = 0u32;
            for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                let p = img.get_pixel(x * 2 + dx, y * 2 + dy).0;
                let a = u32::from(p[3]);
                for ch in 0..3 {
                    sum[ch] += u32::from(p[ch]) * a;
                }
                alpha += a;
            }
            let mean = |s: u32| (s + alpha / 2).checked_div(alpha).unwrap_or(0) as u8;
            Rgba([mean(sum[0]), mean(sum[1]), mean(sum[2]), ((alpha + 2) / 4) as u8])
        })
    }

    /// A picture of pseudo-random pixels; `alpha`: how each pixel's opacity is chosen.
    fn random_picture(width: u32, height: u32, alpha: impl Fn(u32, u8) -> u8) -> RgbaImage {
        let mut state = 0x2545_F491u32;
        RgbaImage::from_fn(width, height, |x, y| {
            let mut next = || {
                state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                (state >> 24) as u8
            };
            let (r, g, b, a) = (next(), next(), next(), next());
            Rgba([r, g, b, alpha(x + y, a)])
        })
    }

    #[test]
    fn the_fast_halving_gives_the_same_bytes_as_the_formula() {
        // odd sizes (the last row and column are dropped), every kind of opacity, small (one thread) and large (several)
        for (w, h) in [(2, 2), (3, 5), (37, 23), (64, 64), (701, 503)] {
            for (name, picture) in [
                ("opaque", random_picture(w, h, |_, _| 255)),
                ("random alpha", random_picture(w, h, |_, a| a)),
                (
                    "mostly opaque",
                    random_picture(w, h, |n, a| if n % 7 == 0 { a } else { 255 }),
                ),
                ("fully transparent", random_picture(w, h, |_, _| 0)),
            ] {
                assert_eq!(halve(&picture), halve_reference(&picture), "{w} x {h}, {name}");
            }
        }
    }

    #[test]
    fn a_transparent_pixel_does_not_tint_its_neighbours_when_halved() {
        let mut img = RgbaImage::from_pixel(2, 2, Rgba([0, 0, 255, 255]));
        img.put_pixel(1, 1, Rgba([255, 0, 0, 0])); // red, but fully transparent
        let halved = halve(&img);
        assert_eq!(
            halved.get_pixel(0, 0).0,
            [0, 0, 255, 191],
            "still blue, a quarter less opaque"
        );
    }

    #[test]
    fn a_target_size_rounds_halves_to_even_as_the_original_does() {
        // 2 x 5 into a width of 1: the scale is 0.5 and the height 2.5. Math.Round(2.5) is 2 in C# (to even), 3 away from zero
        let out = fit(RgbaImage::from_pixel(2, 5, Rgba([1, 2, 3, 255])), 1, 1000);
        assert_eq!(out.dimensions(), (1, 2));
        // 2 x 7: 3.5 is 4, the even one
        let out = fit(RgbaImage::from_pixel(2, 7, Rgba([1, 2, 3, 255])), 1, 1000);
        assert_eq!(out.dimensions(), (1, 4));
    }

    #[test]
    fn a_picture_that_fits_is_returned_as_it_is() {
        let out = fit(RgbaImage::from_pixel(5, 5, Rgba([1, 2, 3, 255])), 1000, 1000);
        assert_eq!(out.dimensions(), (5, 5));
    }
}
