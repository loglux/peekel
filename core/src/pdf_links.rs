//! The links of a page of a PDF: its `Link` annotations, each with the box it covers and where it leads, an address of the web (an
//! `URI` action) or a page of the document (a `GoTo` action, or a `/Dest`, an array or a name looked up as the outline's are:
//! `pdf_outline::Resolver`).
//!
//! Made after ISO 32000-1:2008, 12.5.6.5 Link Annotations (`/Rect`, `/A`, `/Dest`, flag 2 hidden), 12.6.4.7 URI Actions, 12.6.4.2
//! Go-To Actions. A link to another file (`GoToR`), a launch, a named action (`NextPage`) and the rest lead nowhere here and are left out,
//! as an address that is not of the web (`file:`, `javascript:`): the core never opens one. The box is turned to the pixels of the page
//! drawn at a scale of one, the origin at the top left, by the page's own transform (its crop box and turn), as the words of its text are
//! (`pdf_text`), so that a link is found by a point as a word is.
//!
//! A file made to hurt: at most `MAX_LINKS` annotations of a page are read, an address longer than `MAX_ADDRESS` is left out, and the
//! work is on a thread with a time limit, as the text's.

use std::path::Path;
use std::time::Duration;

use hayro::hayro_interpret::TransformExt;
use hayro::hayro_syntax::object::String as PdfString;
use hayro::hayro_syntax::object::{Array, Dict, Name, Object};
use hayro::kurbo::Point;
use peekel_djvu::text::Rect;

use crate::decode::DecodeError;
use crate::guard::unreadable;
use crate::pdf::on_thread;

/// The annotations of a page that are read, and the longest address kept, in bytes.
const MAX_LINKS: usize = 2_000;
const MAX_ADDRESS: usize = 2_048;
const TIME: Duration = Duration::from_secs(10);

/// Where a link of a page leads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Goes {
    /// A page of the document, counted from 0.
    Page(usize),
    /// An address of the web.
    Web(String),
}

/// A link of a page and the box it covers, in the pixels of the page at a scale of one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PdfLink {
    pub rect: Rect,
    pub goes: Goes,
}

/// The links of page `page` (counted from 0; past the end, the last), in the order the file gives them, and the page's size in pixels
/// at a scale of one.
pub(crate) fn page_links(path: &Path, page: usize) -> Result<(Vec<PdfLink>, (u32, u32)), DecodeError> {
    let data = crate::pdf_text::read(path)?;
    on_thread(TIME, move || {
        let pdf = crate::pdf_text::open(data)?;
        let pages = pdf.pages();
        let page = pages
            .get(page.min(pages.len().saturating_sub(1)))
            .ok_or_else(|| unreadable("no such page"))?;
        let (width, height) = page.render_dimensions();
        let size = (width.max(0.0) as u32, height.max(0.0) as u32);
        let xref = pdf.xref();
        let Some(root) = xref.get::<Dict<'_>>(xref.root_id()) else {
            return Ok((Vec::new(), size));
        };
        let resolver = crate::pdf_outline::Resolver::new(&pdf, root);
        let transform = page.initial_transform(true).to_kurbo();
        let Some(annots) = page.raw().get::<Array<'_>>(b"Annots".as_slice()) else {
            return Ok((Vec::new(), size));
        };
        let mut links = Vec::new();
        for annot in annots.iter::<Dict<'_>>().take(MAX_LINKS) {
            if let Some(link) = link_of(&annot, &resolver, &transform, size) {
                links.push(link);
            }
        }
        Ok((links, size))
    })?
}

/// The link an annotation is, if it is one that leads somewhere and has a box.
fn link_of(
    annot: &Dict<'_>,
    resolver: &crate::pdf_outline::Resolver<'_>,
    transform: &hayro::kurbo::Affine,
    size: (u32, u32),
) -> Option<PdfLink> {
    let kind = annot.get::<Name<'_>>(b"Subtype".as_slice())?;
    if <Name<'_> as AsRef<[u8]>>::as_ref(&kind) != b"Link" {
        return None;
    }
    // flag bit 2: hidden
    if annot.get::<u32>(b"F".as_slice()).is_some_and(|f| f & 2 != 0) {
        return None;
    }
    let [x0, y0, x1, y1] = annot.get::<[f64; 4]>(b"Rect".as_slice())?;
    let corners = [
        *transform * Point::new(x0, y0),
        *transform * Point::new(x1, y0),
        *transform * Point::new(x0, y1),
        *transform * Point::new(x1, y1),
    ];
    let edge = |v: f64, limit: u32| v.round().clamp(0.0, f64::from(limit)) as i32;
    let (left, right) = corners
        .iter()
        .fold((f64::MAX, f64::MIN), |(lo, hi), p| (lo.min(p.x), hi.max(p.x)));
    let (top, bottom) = corners
        .iter()
        .fold((f64::MAX, f64::MIN), |(lo, hi), p| (lo.min(p.y), hi.max(p.y)));
    if !(left.is_finite() && right.is_finite() && top.is_finite() && bottom.is_finite()) {
        return None;
    }
    let rect = Rect {
        left: edge(left, size.0),
        top: edge(top, size.1),
        right: edge(right, size.0),
        bottom: edge(bottom, size.1),
    };
    if rect.right <= rect.left || rect.bottom <= rect.top {
        return None;
    }
    let goes = match annot.get::<Dict<'_>>(b"A".as_slice()) {
        Some(action) => action_goes(&action, resolver)?,
        None => Goes::Page(resolver.page_of(annot.get::<Object<'_>>(b"Dest".as_slice())?)?),
    };
    Some(PdfLink { rect, goes })
}

/// Where an action leads: `URI` an address of the web, `GoTo` a page of this document.
fn action_goes(action: &Dict<'_>, resolver: &crate::pdf_outline::Resolver<'_>) -> Option<Goes> {
    let kind = action.get::<Name<'_>>(b"S".as_slice())?;
    match <Name<'_> as AsRef<[u8]>>::as_ref(&kind) {
        b"URI" => {
            let uri = action.get::<PdfString<'_>>(b"URI".as_slice())?;
            let bytes = uri.as_bytes();
            if bytes.len() > MAX_ADDRESS {
                return None;
            }
            let address = String::from_utf8_lossy(bytes).trim().to_string();
            let link = crate::book::Link {
                to: address.as_str().into(),
                note: false,
            };
            link.is_web().then_some(Goes::Web(address))
        }
        b"GoTo" => Some(Goes::Page(
            resolver.page_of(action.get::<Object<'_>>(b"D".as_slice())?)?,
        )),
        _ => None,
    }
}

#[cfg(test)]
#[allow(clippy::expect_used)] // a test that cannot read its own fixture should stop at once
mod tests {
    use super::*;
    use crate::reading::{Target, follow, link_at, links};

    fn fixture() -> std::path::PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/pdf/links.pdf")
    }

    fn rect(left: i32, top: i32, right: i32, bottom: i32) -> Rect {
        Rect {
            left,
            top,
            right,
            bottom,
        }
    }

    /// Page 1: the address, the `GoTo` and the `/Dest` are links, in the file's order, their boxes in the page's pixels, the top left
    /// the origin; the `file:` address, the link to another file, the hidden one and the text note are not.
    #[test]
    fn a_pages_links_are_read_with_their_boxes_and_where_they_lead() {
        let (found, size) = page_links(&fixture(), 0).expect("reads");
        assert_eq!(size, (300, 200));
        assert_eq!(
            found,
            vec![
                PdfLink {
                    rect: rect(20, 30, 120, 50),
                    goes: Goes::Web("https://example.org/a?b=1".to_string())
                },
                PdfLink {
                    rect: rect(20, 80, 120, 100),
                    goes: Goes::Page(2)
                },
                PdfLink {
                    rect: rect(20, 120, 120, 140),
                    goes: Goes::Page(1)
                },
            ]
        );
    }

    /// A turned page: the link at the bottom left of the page's own space is at the top left of the page as it is drawn.
    #[test]
    fn a_turned_pages_link_is_where_the_page_is_drawn() {
        let (found, size) = page_links(&fixture(), 1).expect("reads");
        assert_eq!(size, (200, 300));
        assert_eq!(
            found,
            vec![PdfLink {
                rect: rect(0, 0, 50, 100),
                goes: Goes::Page(0)
            }]
        );
        assert!(page_links(&fixture(), 2).expect("reads").0.is_empty());
    }

    /// What the app asks: the boxes in the pixels of a picture twice the page's, the link a point is in, and where following one goes.
    #[test]
    fn links_are_found_by_a_point_and_followed() {
        let path = fixture();
        let found = links(&path, 0, (600, 400)).expect("links");
        assert_eq!(found.len(), 3);
        assert!(found[0].web && found[0].to == "https://example.org/a?b=1");
        assert_eq!(
            (
                found[1].drawn.x,
                found[1].drawn.y,
                found[1].drawn.width,
                found[1].drawn.height
            ),
            (40, 160, 200, 40)
        );
        assert_eq!(found[1].to, "#page=2");
        let at = link_at(&path, 0, (600, 400), 100, 180)
            .expect("reads")
            .expect("a link there");
        assert_eq!(at.to, "#page=2");
        assert!(
            link_at(&path, 0, (600, 400), 500, 20).expect("reads").is_none(),
            "far from any link"
        );
        assert_eq!(
            follow(&path, "#page=2", false).expect("follows"),
            Some(Target::Page { page: 2, place: 0 })
        );
        assert_eq!(
            follow(&path, "#page=3", false).expect("follows"),
            None,
            "the book has three pages"
        );
        assert_eq!(follow(&path, "#chapter", false).expect("follows"), None);
        assert_eq!(
            follow(&path, "https://example.org/a?b=1", false).expect("follows"),
            Some(Target::Web("https://example.org/a?b=1".to_string()))
        );
    }

    /// A file with no annotations, a scan, and a damaged one are no trouble.
    #[test]
    fn a_pdf_with_no_links_has_none_and_a_damaged_file_is_an_error() {
        let plain = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/pdf/text.pdf");
        assert!(page_links(&plain, 0).expect("reads").0.is_empty());
        let dir = std::env::temp_dir().join(format!("peekel-pdf-links-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("a folder");
        let broken = dir.join("broken.pdf");
        std::fs::write(&broken, b"%PDF-1.4\nnot a document").expect("written");
        assert!(page_links(&broken, 0).is_err());
        std::fs::remove_dir_all(&dir).expect("removed");
    }
}
