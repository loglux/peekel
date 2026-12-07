# Crates of other projects, kept here with a change for Peekel

Not members of the workspace (`exclude` in `Cargo.toml`), so our lints do not judge their code; `hayro`, `hayro-syntax`, `hayro-interpret`,
`hayro-font` and `vello_common` take the place of the crates.io ones through `[patch.crates-io]`. Each keeps its own licence files. Every change of ours is marked `PEEKEL`.

| Folder | What | From | Licence |
|---|---|---|---|
| `hayro` | hayro's renderer, 0.9.0 | crates.io, `hayro` 0.9.0 (github.com/LaurenzV/hayro); its example left out | MIT OR Apache-2.0 |
| `hayro-syntax` | hayro's PDF reader, 0.9.0 | crates.io, `hayro-syntax` 0.9.0 (github.com/LaurenzV/hayro) | MIT OR Apache-2.0 |
| `hayro-interpret` | hayro's interpreter, 0.9.0 | crates.io, `hayro-interpret` 0.9.0 (github.com/LaurenzV/hayro); its examples left out | MIT OR Apache-2.0 |
| `hayro-font` | hayro's fonts, 0.5.0, with the standard fonts it carries (Foxit's from PDFium, a BSD-style licence: `assets/LICENSE_FOXIT`; in the program before, from crates.io) | crates.io, `hayro-font` 0.5.0 (github.com/LaurenzV/hayro) | MIT OR Apache-2.0 |
| `vello_common` | what hayro's rasterizer (vello_cpu) is built on, 0.3.0 | crates.io, `vello_common` 0.3.0 (github.com/linebender/vello) | MIT OR Apache-2.0 |
| `zune-jpeg` | the JPEG decoder, 0.5.16-rc4 | github.com/etemesi254/zune-image, branch `dev`, commit `b077e9badc9257e7e9b206f0a3f3f2fc7ad64227` (27 November 2026), `crates/zune-jpeg` | MIT OR Apache-2.0 OR Zlib |
| `zune-core` | what zune-jpeg is built on, 0.5.4 | the same commit, `crates/zune-core` | MIT OR Apache-2.0 OR Zlib |

**Why (27 November 2026).** A page of a PDF that is one large JPEG (a magazine, a scan in colour) was slow on a 32-bit ARM
tablet: about 0.57 s at any size drawn, since hayro decodes the picture whole and shrinks it after, and zune-jpeg's NEON code is
for 64-bit ARM only. `hayro-syntax`'s JPEG filter (`src/filter/dct.rs`) now decodes a picture drawn smaller than it is coded at
1/8, 1/4 or 1/2 of its size, the least that still covers the size it is drawn at, with the reduced IDCT that zune-jpeg has on its
`dev` branch only (`decode_scaled_into`, zune-image PR #498); MuPDF does the same with libjpeg's `scale_num`. The interpreter
already scales a smaller result back (`scale_factors`), as for JPEG 2000. Anything that fails falls back to the whole picture.
The other ratios (3/8, 5/8, 3/4, 7/8) are left out: they were slower than the whole picture. `set_reduced_jpeg_slack` lets a
picture fall a little below the size drawn (0 per cent by default). Measured: docs/development.md, "A JPEG decoded smaller".

Changes besides `dct.rs`: `src/filter/mod.rs` exports `set_reduced_jpeg_slack`; `hayro-syntax/Cargo.toml` takes `zune-jpeg` from
`../zune-jpeg`; the two zune crates allow two warnings of their own in their `Cargo.toml` (`unused_attributes`, `dead_code`).

**When to drop it.** When zune-jpeg publishes the reduced IDCT (0.5.16 or later), `zune-jpeg` and `zune-core` go and
`hayro-syntax` takes zune-jpeg from crates.io; when hayro decodes a JPEG at a reduced size itself, `hayro-syntax` goes too (the
change is to be offered to hayro). A newer hayro is taken by copying its `hayro-syntax` here again and making the change again.

**`hayro`: a picture shrunk by an area average on 32-bit ARM (27 November 2026).** hayro shrinks a picture drawn smaller than it
is with `pic-scale`, whose NEON is for `aarch64` only (Rust's NEON intrinsics for 32-bit ARM are unstable): a magazine page's
picture took 275 ms of a page's 570 ms on a 32-bit tablet. `src/shrink.rs` shrinks an RGB picture without alpha to no less than
half by an area average in 16-bit numbers, in loops the compiler makes NEON of, and `src/image.rs` calls it on 32-bit ARM only;
anything else goes to `pic-scale` as before. 116 ms, or 52 ms with the feature `nightly-neon`: the pass across a row in NEON
written by hand, the same bytes. That feature needs `RUSTC_BOOTSTRAP=1` (the intrinsics are unstable), so it is off by default
and only a 32-bit ARM build that sets both turns it on; `src/lib.rs` denies unsafe code instead of forbidding it so that the
NEON module may allow it. `shrink_rgb` is public (hidden) for `core/tests/shrink.rs`. Measured: docs/development.md, "Where a
page with a whole picture spends its time on 32-bit ARM". Other changes: `Cargo.toml` without the example, with the feature.

Since 29 November 2026 `src/shrink.rs` shrinks a picture of one byte a pixel too (`luma`: grey, and the colour and alpha of a
picture with alpha, which hayro shrinks apart, premultiplied), with its own NEON for the pass across, and `resize_image_data`
in `src/image.rs` tries it for every RGB and one-byte shrink on 32-bit ARM (pictures with alpha, grey scans included). The rows
go one at a time through a buffer of one row. A textbook's picture with alpha of 1877 x 2389 on the tablet: colour 211 -> 31 ms,
alpha 67 -> 13.5 ms. `shrink_luma` is public (hidden) for `core/tests/shrink.rs`. Measured: docs/development.md, "Pictures with
alpha shrunk by our own area average".

**When to drop it.** When `pic-scale` has SIMD on 32-bit ARM (once Rust makes the intrinsics stable, rust-lang/rust#111800), or
hayro shrinks another way that is as fast there. A newer hayro is taken by copying it here again and making the change again.

**`hayro-interpret`: the colours of a picture converted once each on 32-bit ARM (29 November 2026).** hayro-interpret turns a
picture in CMYK (or grey, or of an ICC profile) into RGB with `moxcms`, whose SIMD is for `aarch64` only: on a 32-bit tablet a
textbook's scheme in CMYK of 1324 x 1339 took 607 ms of its page's 920. Such a picture has few colours (508 there).
`src/color/remembered.rs` converts each colour met by moxcms once and keeps the answer in a table of 4096 slots, so the bytes are
moxcms's own; a stretch of 16 384 pixels of which more than a quarter asked moxcms (a photograph) has the rest converted in one
call, as before. `src/color/icc.rs` calls it for pictures of 65 536 pixels or more on 32-bit ARM only; anything else goes to
moxcms in one call as before. 18 ms there; the page 920 -> 361 ms. `each_colour` is public (hidden) for
`core/tests/colours.rs`, which compares it with moxcms. Measured: docs/development.md, "The colours of a picture converted once".
Other changes: `Cargo.toml` without the examples and their dev-dependency.

**When to drop it.** When moxcms has SIMD on 32-bit ARM, or converts few colours fast by itself. A newer hayro is taken by copying
it here again and making the change again.

**`hayro-syntax`: a RunLength stream with no end byte (6 December 2026).** `src/filter/run_length.rs` gave nothing for a stream
that ends without the end-of-data byte (128), or whose last run is cut off, and the picture was left out: a scanned page whose
picture is a 1-bit mask so coded drew white, where Windows' own PDF renderer draws it (found by drawing the PDFs of this PC,
the core's backlog item 21; the stream held exactly the picture's bytes, with no 128). The end of the data now ends the stream as
128 does. Tested in the file (`run_length_without_its_end`) and by page 9 of `core/tests/pdf/features.pdf` against its picture.

**When to drop it.** When hayro-syntax takes the end of the data as the end of a RunLength stream (the change is to be offered).

**`hayro-font`: a font the file does not hold, when the standard one lacks its letters (6 December 2026).** hayro draws a font
that is not in the file with one of the 14 standard fonts it carries (Foxit's), which have Latin letters only. A Times New Roman
whose encoding names Russian letters (`Acyrillic`, `Becyrillic`...), as converters write it, lost every Russian letter: a page of a
book drew its punctuation and Latin words only, where Windows' own renderer draws it whole (found by drawing the PDFs of this PC
against it, `docs/internal/pdf.md`). `src/standard_font.rs` (marked `PEEKEL`): when the standard font lacks letters the encoding
names, the font resolver is asked with `FontQuery::Fallback` (the font's names, weight, slant, serif or not), and the font it gives
is taken if it lacks fewer; the widths of the file are kept, each letter fitted to them. A font whose letters the standard one has
is drawn as before, so the pictures of `core/tests/golden/pdf` are unchanged. The core answers the query (`core/src/pdf_fonts.rs`:
the family named, its free analogue, a system font of its kind). Tested by `core/tests/pdf/not-embedded.pdf`
(`pdf_fonts::tests`, Latin, Russian, Latvian and Polish lines): without the change its Russian line has no ink.

**When to drop it.** When hayro asks the resolver for a font that is not in the file by its names before it takes a standard one
(the change is to be offered).

**`hayro-font`: a monospace font the file does not hold (7 December 2026).** `FallbackFontQuery::new` (`src/lib.rs`) did not read
the fixed-pitch flag of the font's descriptor, and read `FontName` from the font instead of its descriptor (so never found it). A
monospace font not in the file whose name is none of the standard fonts' (Consolas, Menlo, Monaco: the code of a book) was then
taken for a sans serif: drawn with Helvetica, each letter stretched to the file's even width (an i 2.7 times wider, looking bold,
an m narrower; on Android a line of code came out bold and plain by turns). Both read now (marked `PEEKEL`), and such a font is
drawn with Courier, or the monospace font the core finds. And `src/standard_font.rs`'s `lacking` (ours, the change above) counted
every code of the encoding: Courier lacks the no-break space and the soft hyphen of WinAnsi, so a Latin monospace font not in the
file was taken from the system for them; on Android that font has no bold, and bold code came out plain. Only the codes the file
gives a width now (the ones it uses), and not those two. A font not named as a standard one is still asked for when the standard
font has every letter, but by its name only (`FallbackFontQuery::named_only`, new): the core answers with the font named or its
analogue, installed, of the style asked (Consolas on Windows; Tinos for Times New Roman once fetched on Android), or with none, and
the standard font stays (Courier-Bold for a bold monospace font Android has not). Tested by `core/tests/pdf/not-embedded-mono.pdf` (`pdf_fonts::tests`:
what hayro asks the resolver; it fails without either change); the pictures of `core/tests/golden/pdf` are unchanged.

**When to drop it.** When hayro reads both (the change is to be offered).

**`hayro-font`: a composite font the file does not hold, named as a standard one (7 December 2026).** `src/cid.rs` drew a Type0
font not in the file whose name is a standard font's (`TimesNewRoman,Bold`, `Arial,Bold`: Word's names) with that standard font,
which has Latin letters only, and never asked the core: Polish, Czech and Russian text came out with most letters missing or as
other glyphs (pdf.js's `issue5244.pdf`, `issue2840.pdf`, `issue19550.pdf`, `issue13916.pdf`). It is asked of the resolver now, as
any other font not in the file, of the kind the standard font is (serif, monospace, bold, italic), its descriptor read from the
descendant font (`FallbackFontQuery::described`, new in `src/lib.rs`: a Type0 font's descriptor is not in its own dictionary); the
standard font only if the resolver gives none, and Symbol and ZapfDingbats keep theirs. The ToUnicode map then gives each code its
letter in the font found. Tested by `core/tests/pdf/not-embedded-cid.pdf` (`pdf_fonts::tests`; fails without the change).

**`hayro-font`: a TrueType font with a broken table of glyphs (7 December 2026).** A font in the file whose `loca` is broken was
not drawn, or only in part: `head` naming its format 256 (pdf.js's `issue2537r.pdf`; each letter a box), or the glyphs stored out
of order (`issue11131_reduced.pdf`, made by FOP 0.20.4; a glyph ended where the next begins, so most were empty). PDFium and pdf.js
draw both. `src/program/mod.rs`'s `mended_glyph_table` (new) rebuilds such a font in a copy: the format told by the size of `loca`,
each glyph ending where the nearest offset after its own begins (empty where the next offset is its own), `glyf` and `loca`
written anew. A sound font is used as it is. Tested by `core/tests/pdf/broken-loca.pdf` (both kinds, and that a space stays empty).

**When to drop them.** When hayro does the same (the changes are to be offered).

**`vello_common` and `hayro`: the edges of what a PDF draws darker (7 December 2026).** Peekel's text looked lighter than Windows'
renderer's: as much ink, but the stems of small letters grey, falling between two pixels (hayro's light hinting snaps to pixels
vertically only). `vello_common/src/coverage.rs` (new) holds a curve the program sets (`set_edge_gamma`, off until set): a pixel
covered `c` in part becomes `1 - (1 - c)^gamma`, so none stays none and whole stays whole; `src/strip.rs` (any shape) and
`src/rect.rs` (the fast path of rectangles) put the alphas they make through it. `hayro/src/glyph_cache.rs` draws the glyphs it caches
with a rasterizer of its own and puts them through the same curve (`hayro/Cargo.toml` takes `vello_common` for it). The core sets
1.4 (`core/src/pdf.rs`, `EDGE_GAMMA`); measured and chosen in `docs/internal/pdf.md`, "Text drawn lighter than Windows'". Page 11 of
`core/tests/pdf/features.pdf` pins it. Other changes: `vello_common/src/lib.rs` declares the module.

**When to drop it.** When vello offers a gamma (or a contrast) over the coverage of text and shapes; a newer vello_cpu is taken by
copying its `vello_common` here again and making the change again.
