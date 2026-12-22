# Crates of other projects, kept here with a change for Peekel

Not members of the workspace (`exclude` in `Cargo.toml`), so our lints do not judge their code; `hayro`, `hayro-syntax`, `hayro-interpret`,
`hayro-font`, `vello_common` and `parley_engine` take the place of the crates.io ones through `[patch.crates-io]`. Each keeps its own licence files. Every change of ours is marked `PEEKEL`.

| Folder | What | From | Licence |
|---|---|---|---|
| `hayro` | hayro's renderer, 0.10.0 | crates.io, `hayro` 0.10.0 (github.com/LaurenzV/hayro); its example left out | MIT OR Apache-2.0 |
| `hayro-syntax` | hayro's PDF reader, 0.10.0 | crates.io, `hayro-syntax` 0.10.0 (github.com/LaurenzV/hayro) | MIT OR Apache-2.0 |
| `hayro-interpret` | hayro's interpreter, 0.10.0 | crates.io, `hayro-interpret` 0.10.0 (github.com/LaurenzV/hayro); its examples left out | MIT OR Apache-2.0 |
| `hayro-font` | hayro's fonts, 0.6.0, with the standard fonts it carries (Foxit's from PDFium, a BSD-style licence: `assets/LICENSE_FOXIT`; in the program before, from crates.io) | crates.io, `hayro-font` 0.6.0 (github.com/LaurenzV/hayro) | MIT OR Apache-2.0 |
| `vello_common` | what hayro's rasterizer (vello_cpu) is built on, 0.4.0 | crates.io, `vello_common` 0.4.0 (github.com/linebender/vello) | MIT OR Apache-2.0 |
| `zune-jpeg` | the JPEG decoder, 0.5.16-rc4 | github.com/etemesi254/zune-image, branch `dev`, commit `b077e9badc9257e7e9b206f0a3f3f2fc7ad64227` (27 November 2026), `crates/zune-jpeg` | MIT OR Apache-2.0 OR Zlib |
| `zune-core` | what zune-jpeg is built on, 0.5.4 | the same commit, `crates/zune-core` | MIT OR Apache-2.0 OR Zlib |
| `parley_engine` | parley's text engine, 0.14.0, lines broken by ICU's rules of Unicode 17 (`src/analysis.rs`, `line_segmenter_impl`; `icu_segmenter`'s `unstable` feature in its `Cargo.toml`), not of Unicode 15.1; peekel-core's docs/internal/layout.md, "Line breaking by Unicode 17's rules". Guard: `inline::lines::tests::parley_breaks_lines_by_unicode_17s_rules` | crates.io, `parley_engine` 0.14.0 (github.com/linebender/parley); its `Cargo.lock` left out | Apache-2.0 OR MIT |

## To go with hayro 0.11 (21 December 2026)

Three changes of ours were offered to hayro (LaurenzV/hayro#1953, #1954, #1963) and hayro's maintainer fixed all three his own way, so none was
sent as a pull request of ours; the fixes are in hayro's `main` and in no release yet (0.10.0 of 7 December 2026 is the latest). **When hayro
0.11 is out, these copies go**, each after its test (the one named in "Every change", below) passes on the new version without it:

| Ours | Fixed there by | Our test that must pass without the copy |
|---|---|---|
| A TrueType font with a broken `loca` (`hayro-font`: `program/mod.rs`; #1953) | #1975 (12 December 2026) | `a_font_whose_table_of_glyphs_is_broken_is_drawn` (and `issue2537r.pdf`, `issue11131_reduced.pdf`) |
| The fixed-pitch flag read from the descriptor (`hayro-font`: `lib.rs`; #1954) | #1977 (12 December 2026: the flag trusted only when the widths are all one) | `a_monospace_font_not_in_the_file_is_asked_for_as_monospace` (and `issue11915.pdf`, Consolas) |
| Vertical forms of a CJK font not in the file (`hayro-font`: `cid.rs`, `program/mod.rs`; #1963) | #1991 (15 December 2026) | `vertical_japanese_in_a_font_not_in_the_file_takes_the_vertical_forms` (and `vertical_rotated_fallback_glyphs.pdf`) |

Taking 0.11 is done as below ("Taking a newer hayro"); the other changes in the list stay until hayro does them. The ToUnicode copy of
`Identity-H` (issue5801) is not of these: it is not fixed in hayro's `main` (see its own section, and the issue).

## Taking a newer hayro (8 December 2026: 0.9 to 0.10)

How it was done, to be done so again: each file we changed merged three ways (`git merge-file`: our copy, the crates.io file of
the version we had as the base, the new version's file), the new crate otherwise taken whole (its `Cargo.lock` and examples left
out, as before); the files that did not merge by themselves (RunLength, `cid.rs`, `hayro-font`'s `lib.rs`) done by hand; then the
`PEEKEL` marks counted in the old copy and the new one, file by file (only those 0.10 makes itself may go). Checked: the core's
tests (469; the golden pictures unchanged), this PC's and pdf.js's pages drawn again against PDFium and pdf.js (none further; two
JPEG 2000 pages nearer, `jpx_subsampling.pdf` now as pdf.js draws it, which PDFium does not), `shrink` and `colours` on the
SM-T580, and the time on the SM-T580 over pdf.js's files (1250 pages: 159 s with 0.9, 127 s with 0.10; a page of 50 ms or more
about as fast, median 0.96; the slowest much faster, 6.8 s to 0.6 s; a few light ones 10 to 50 ms slower; measured by hand with `pdf_draw_survey` built for ARM, where Peekel TV's
`probe.ps1` and `probe-run.sh` were the written way: the next newer hayro is timed by them). Gone with 0.10: the
query of a composite font built with its descendant font's descriptor, and `FontName` read from the descriptor (0.10 does both).
The core needed one change: `Device::push_transparency_group` takes two more flags (isolated, knockout).

## Every change, and what guards it (7 December 2026)

Found by comparing each copy with its crates.io original file by file (`diff -r`, Cargo files and docs left aside): every file
that differs has a `PEEKEL` mark; there are no other changes. zune-jpeg and zune-core are taken whole from their `dev` branch (no
change of ours). "Guard": what fails if the change is lost, as when a newer version of the crate is taken. The crates' own
`#[test]`s here run only from their folder (`cargo test` in `vendor/<crate>`), not in `tasks check`.
"Needs a device": what only 32-bit ARM shows (the switch `cfg!(target_arch = "arm")`, the speed): the core's tests built for
`armv7-linux-androideabi` and run on the Samsung SM-T580 by adb, and the timings measured there.
How, and the core timed there before and after a change: Peekel TV's `docs/development.md`, "On a device" (its
`tools/device/probe.ps1 core-tests shrink colours` and `probe.ps1 build before|after` with `probe-run.sh`, from the checkout
`..\sixview-work`; the two tablets' differences in a table there). One procedure, written once: not a second one here. Done 7 and 8
December 2026: `shrink` 5 passed, `colours` 3 passed on the SM-T580 (built with NEON). Tests that read the test files (`env!` of
the folder on this PC) cannot run there as they are.

| Change | Files | Guard on any machine | Needs a device | Offer upstream |
|---|---|---|---|---|
| A JPEG drawn smaller decoded at 1/8, 1/4 or 1/2 (zune-jpeg's reduced IDCT); the slack the program allows | `hayro-syntax`: `filter/dct.rs`, `filter/mod.rs` | `core/tests/pdf.rs` `a_scan_drawn_small_is_its_picture_decoded_smaller`; `core/tests/jpeg_slack.rs` | the speed: a JPEG page on the 32-bit tablet (0.57 s before) | yes, with the numbers, once zune-jpeg releases the reduced IDCT |
| A picture shrunk by an area average on 32-bit ARM | `hayro`: `image.rs`, `shrink.rs`, `lib.rs` | `core/tests/shrink.rs` (the function, built everywhere) | that 32-bit ARM calls it, and the speed | no: kept ours (the author, 8 December 2026) |
| A picture's colours converted once each on 32-bit ARM | `hayro-interpret`: `color/icc.rs`, `color/mod.rs`, `color/remembered.rs` | `core/tests/colours.rs` (the function) | as above | no: kept ours (the author, 8 December 2026) |
| A RunLength stream with no end byte | `hayro-syntax`: `filter/run_length.rs` | page 9 of `features.pdf` (`core/tests/pdf_golden.rs`); `run_length_without_its_end` in the crate | no | only with a real public file |
| A page the file lost keeps its place | `hayro-syntax`: `page.rs` | `core/tests/pdf.rs` `a_page_the_file_lost_keeps_its_place` | no | only with a real public file |
| A font not in the file when the standard one lacks its letters (`lacking`, `named_only`) | `hayro-font`: `standard_font.rs`, `lib.rs` | `pdf_fonts::tests` (`not-embedded*.pdf`) | no | no: the core's resolver answers a standard font with a full one (8 December 2026); this is for a machine with none of them (Android before Tinos is fetched) |
| The fixed-pitch flag read from the descriptor | `hayro-font`: `lib.rs` | `pdf_fonts::tests` `a_monospace_font_not_in_the_file_is_asked_for_as_monospace` | no | offered as LaurenzV/hayro#1954 with `pick_standard_font` trusting the flag for a monospace name only (the flag alone makes Calibri of `issue11915.pdf` monospace); fixed there by #1977 (merged 12 December 2026, another way: the flag trusted only when the widths are all one; not in a release yet): try the next version on issue11915 and Consolas, then drop this copy |
| A `ToUnicode` that is an identity map (told by its content) does not choose the glyphs of a font not in the file | `hayro-font`: `cid.rs` | `pdf_fonts::tests` `an_identity_map_as_to_unicode_does_not_choose_the_letters` (`not-embedded-glyph-ids.pdf`) | no | yes: pdf.js's `issue5801.pdf`; not asked yet (the author's yes); offered as a compatibility with pdf.js: LaurenzV/hayro#2145 (21 December 2026; reproduced on their `main` `6010815`, 0.10.0 is their latest release) |
| A TrueType font with a broken `loca` | `hayro-font`: `program/mod.rs` | `pdf_fonts::tests` `a_font_whose_table_of_glyphs_is_broken_is_drawn` | no | yes: pdf.js's `issue2537r.pdf`, `issue11131_reduced.pdf`; offered as LaurenzV/hayro#1953, fixed there by #1975 (merged 12 December 2026, not in a release yet): this copy goes with the next version |
| Vertical forms (`vert`) in vertical text of a CJK font not in the file | `hayro-font`: `cid.rs`, `program/mod.rs` | `pdf_fonts::tests` `vertical_japanese_in_a_font_not_in_the_file_takes_the_vertical_forms` | no | offered as LaurenzV/hayro#1963 (the author, 8 December 2026): pdf.js's `vertical_rotated_fallback_glyphs.pdf`, `pattern_text_rotated_fallback_glyphs.pdf` (not in hayro's tests); fixed there the same way by LaurenzV/hayro#1991 (merged 15 December 2026, not in a release yet: 0.10.0 is the latest): this copy goes with the next version |
| Text shown to clip by whose glyphs have no outline clips everything | `hayro-interpret`: `interpret/state.rs`, `interpret/text.rs`, `interpret/mod.rs` | `core/tests/pdf.rs` `text_that_clips_by_glyphs_with_no_outline_lets_nothing_through` | no | not yet asked: pdf.js's `recursiveCompositGlyf.pdf` (not in hayro's tests) |
| A tiling step of nearly nothing taken as the cell's size | `hayro-interpret`: `pattern.rs` | `core/tests/pdf.rs` `a_tiling_pattern_of_a_step_of_nearly_nothing_fills_its_area` | no | not yet asked: pdf.js's `tiling-pattern-tiny-steps.pdf` (not in hayro's tests) |
| A transfer function applied to tiling patterns; `/Identity` in a `TR` array | `hayro-interpret`: `pattern.rs`, `function/mod.rs`, `interpret/state.rs` | `core/tests/pdf.rs` `a_transfer_function_turns_the_colours_of_tiling_patterns_and_reads_identity_in_an_array` | no | not yet asked: pdf.js's `transfer_maps.pdf` (not in hayro's tests) |
| A transparency group that is not isolated, of full opacity, no mask, normal blend, drawn on the page itself | `hayro`: `lib.rs` | `core/tests/pdf.rs` `a_group_that_is_not_isolated_blends_with_the_page_beneath` | no | not yet asked: pdf.js's `knockout_blend_multiply.pdf`, `knockout_inner_backdrop.pdf` |
| An annotation with no appearance (no `/AP`) drawn from its dictionary: square, circle, ink, line, polygon, polyline | `hayro-interpret`: `interpret/appearance.rs` (new), `interpret/mod.rs` | `core/tests/pdf.rs` `annotations_with_no_appearance_of_their_own_are_drawn_from_their_dictionaries` | no | not yet asked: pdf.js's `annotation-*-without-appearance.pdf`, `issue17904.pdf`, `issue20062.pdf` |
| The edges of what a PDF draws darker (gamma 1.4) | `vello_common`: `coverage.rs`, `strip.rs`, `rect.rs`, `lib.rs`; `hayro`: `glyph_cache.rs` | page 11 of `features.pdf` (`core/tests/pdf_golden.rs`) | the look, on a tablet | no: Peekel's choice of look |
| `unsafe` denied, not forbidden (for the NEON of `shrink.rs`) | `hayro`: `lib.rs` | builds | the NEON build on 32-bit ARM | no |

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
Since 10 December 2026 `core` takes the same `zune-jpeg` from `vendor/zune-jpeg` too, for the large JPEGs of a book decoded smaller
(`decode::reduced_jpeg`, docs/internal/formats.md "No limit of pixels for a whole book"); crates.io had 0.5.15 as its newest
stable release and 0.5.16-rc3 (19 October 2026) as its newest that day; the vendored copy stays until a release holds the reduced
IDCT (the rule below).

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

**`hayro-syntax`: a page the file lost keeps its place (7 December 2026).** `src/page.rs` left out a kid of the page tree whose
object cannot be read, and every page after it moved up a place: a damaged copy of a book (two runs of 4 MB of zeros where 112 of
its 293 pages were) had 181 pages, its page 180 the book's 280th, where PDFium and pdf.js count 293 (found by drawing this PC's
PDFs with four renderers, the core's backlog item 21). Such a kid is an empty page now, of the size its parent gives, else of the
page before it, marked (`Page::is_missing`, new). A kid that is a part of the tree (a `Pages` node) and lost keeps one place only:
how many pages it held is not known. Tested by `core/tests/pdf/missing-page.pdf` (`core/tests/pdf.rs`; fails without the change).

**When to drop it.** When hayro-syntax keeps the place of a page it cannot read (the change is to be offered).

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

**`hayro-font`: a composite font the file does not hold, named as a standard one (7 December 2026; dropped 8 December 2026 but for
its first line).** Now the core answers the standard font itself with a full one (`core/src/pdf_fonts.rs`, `standard`), and
`src/cid.rs` asks as hayro does; what stayed, the query of a composite font not named as a standard one built with its
descendant font's descriptor, went with hayro 0.10, which builds it so itself. What it was: `src/cid.rs` drew a Type0
font not in the file whose name is a standard font's (`TimesNewRoman,Bold`, `Arial,Bold`: Word's names) with that standard font,
which has Latin letters only, and never asked the core: Polish, Czech and Russian text came out with most letters missing or as
other glyphs (pdf.js's `issue5244.pdf`, `issue2840.pdf`, `issue19550.pdf`, `issue13916.pdf`). It is asked of the resolver now, as
any other font not in the file, of the kind the standard font is (serif, monospace, bold, italic), its descriptor read from the
descendant font (`FallbackFontQuery::described`, new in `src/lib.rs`: a Type0 font's descriptor is not in its own dictionary); the
standard font only if the resolver gives none, and Symbol and ZapfDingbats keep theirs. The ToUnicode map then gives each code its
letter in the font found. Tested by `core/tests/pdf/not-embedded-cid.pdf` (`pdf_fonts::tests`; fails without the change).

**`hayro-font`: a `ToUnicode` that is an identity map (21 December 2026).** A composite font not in the file is drawn by Unicode: the
`ToUnicode` map gives each code its letter, the letter its glyph in the font found (`Type0Font::map_code`, `map_via_unicode`). pdf.js's
`issue5801.pdf` (a Polish timetable written by a converter) has `/ToUnicode` a copy of the predefined `Identity-H` CMap, `<0000> <FFFF>`
to the CIDs 0 on, which holds no letters; hayro took the code for the letter's Unicode value, so the codes, which are the glyphs'
numbers in the writer's Arial Black (a letter's is its Unicode value less 29), drew "1" for "N" and "6R" for "So". With no `ToUnicode` at
all hayro takes the code for the glyph's number in the font found; `Type0Font::to_unicode_is_identity` (new, `src/cid.rs`,
`is_identity_map`) makes it so for an identity map, for glyphs only (the text of the page, `char_code_to_unicode`, keeps the map, as
pdf.js's 11915 wants). An identity map is told by what it holds, not by its name: its only mapping one `cidrange <0000> <FFFF> 0`, no base
map, no `bfchar` or `bfrange` (pdf.js asks the name as well; a copy under another name says as little about letters). Tested by
`core/tests/pdf/not-embedded-glyph-ids.pdf` (`pdf_fonts::tests`; four lines: the copy, no `ToUnicode`, a copy under another name, which
come out alike, and a copy with `bfchar` entries that name letters, which is used; fails without the change).

What is left is a limit of the file, not a fault of the reader: the font is not in the file, and with it there is no table of its
glyphs' names (`post`), so a glyph's number says nothing beyond what the writer's font alone knows. The first 258 glyphs of a Microsoft
font stand in the Macintosh standard order, so the Latin letters and figures come out right in any Arial; past 258 every font has its
own order, and no renderer can recover a Polish letter ("ą", "ł", "ś") from its number without that very font. The page of
`issue5801.pdf` as drawn here: "PLAN_LATO_2014_2015", "czwartek", "Grupa" right, and the Polish letters as the glyphs of those numbers in
the font found (Arial Bold here, the file's is Arial Black: "piÐtek" for "piątek").

**Upstream (21 December 2026).** Not fixed in hayro's `main` (`6010815`, 20 December 2026): `hayro-font/src/cid.rs`'s `lookup_unicode`
still takes the code of a `cidrange` for a letter. Reproduced there with the renderer's own example and the Liberation fonts of its
`tests/assets` on the first version of `not-embedded-glyph-ids.pdf` (two lines): the line whose font has the copy is drawn "3/$1 /$72
12:<", the line of the same codes without a `ToUnicode` "PLAN LATO NOWY". pdf.js (`fee7cd0`) leaves such a map out: `src/core/cmap.js`
`isIdentityCMap` (the name and all 0x10000 codes to themselves), `src/core/evaluator.js` `readToUnicode` (an `IdentityToUnicodeMap`), and
`src/core/fonts.js`, which does not use one to choose glyphs (`if (!(this.toUnicode instanceof IdentityToUnicodeMap))`);
`issue5801.pdf` is its own test (`test_manifest.json`). Offered to hayro as a compatibility with pdf.js, not as a fault, with the
change in outline and an offer of a pull request: **LaurenzV/hayro#2145** (21 December 2026).

**When to drop it.** When hayro leaves out an identity CMap given as `ToUnicode` (offered: LaurenzV/hayro#2145).

**`hayro-font`: a TrueType font with a broken table of glyphs (7 December 2026).** A font in the file whose `loca` is broken was
not drawn, or only in part: `head` naming its format 256 (pdf.js's `issue2537r.pdf`; each letter a box), or the glyphs stored out
of order (`issue11131_reduced.pdf`, made by FOP 0.20.4; a glyph ended where the next begins, so most were empty). PDFium and pdf.js
draw both. `src/program/mod.rs`'s `mended_glyph_table` (new) rebuilds such a font in a copy: the format told by the size of `loca`,
each glyph ending where the nearest offset after its own begins (empty where the next offset is its own), `glyf` and `loca`
written anew. A sound font is used as it is. Tested by `core/tests/pdf/broken-loca.pdf` (both kinds, and that a space stays empty).


**`hayro-font`: vertical forms in vertical text of a font the file does not hold (8 December 2026).** A composite font not in the
file is drawn by Unicode with an installed one (`Type0Font::map_code`, through `map_via_unicode`): the CID of a vertical CMap
(`UniJIS-UCS2-V`) is mapped to the character's horizontal form, so in a column of Japanese the wave dash, the long vowel mark
and the dashes lay across it (pdf.js's `vertical_rotated_fallback_glyphs.pdf`, `pattern_text_rotated_fallback_glyphs.pdf`).
`FontProgram::vertical_glyph` (new) takes the font's vertical form, by its `vert` single substitutions, and `map_code`
uses it where the vertical CMap asks for a vertical form: where its CID differs from its horizontal twin's (`UniJIS-UCS2-V`
against `UniJIS-UCS2-H`). Not for every glyph `vert` covers: Noto Sans CJK's moves the kana too, which the CMap leaves as they
are (pdf.js's `issue11555.pdf`, in hayro's tests, changed by the first version). Windows' renderer draws these forms across
the column too, cut short; PDFium and pdf.js draw no CJK font not in the file here. Tested by
`core/tests/pdf/not-embedded-vertical.pdf` (あ〜あーあ in a column: the wave dash and the long vowel mark higher than wide; 34.6
points wide and 7.6 high without the change).


**`hayro-interpret`: text that clips by glyphs with no outline (8 December 2026).** Text shown in a clipping mode (`7 Tr`) adds
its glyphs' outlines to a clip set at `ET`; when none had an outline, no clip was set at all, so what was meant to show through
the letters covered the whole page (pdf.js's `recursiveCompositGlyf.pdf`: its only glyph is a composite that names itself, not
drawn; the page came out red, PDFium's and pdf.js's are white but for pdf.js's small boxes). `TextState::clip_used` (new) records
that text was shown to clip by, and `ET` then sets the clip even if empty: nothing is drawn through it until `Q`. Tested by
`core/tests/pdf/clip-by-spaces.pdf` (spaces in mode 7, then a red fill: white; red without the change).

**`hayro-interpret`: a tiling step of nearly nothing (8 December 2026).** A tiling pattern whose `XStep` or `YStep` is under
1/256 was dropped, and the area it filled left white (pdf.js's `tiling-pattern-tiny-steps.pdf`: a cell of 10 stepping by 0.001,
black in pdf.js and Windows' renderer). The copies of such a step overlap into one area: the step is taken as the cell's own size
(`pattern.rs`), so the cell repeats with no gap, as many times as the area needs. A larger step is drawn as before (one far smaller
than its cell would mean very many copies; left as it is, as a cell may name a bounding box larger than what it draws). Tested by
`core/tests/pdf/tiling-tiny-step.pdf` (a blue cell stepping by 0.001: blue; white without the change).

Drawn again against PDFium: pdf.js's pages, one changed (`recursiveCompositGlyf.pdf`, 178.75 to 0); this PC's 4794 pages
unchanged (`C:\peekel-testbooks\pdf-references\results\clip-tiling-*`).

**`hayro-interpret`: transfer functions and tiling patterns (8 December 2026).** A transfer function (`TR`, `TR2`) was applied
to plain colours, pictures and shading patterns, not to tiling patterns: their cells kept their colours, and an uncoloured
pattern the colour it was painted with. PDFium and pdf.js turn both (pdf.js's `transfer_maps.pdf`; Windows' renderer applies
no transfer function at all). `TilingPattern` now holds the function in force where it paints: the cell is drawn with it in
its graphics state, an uncoloured pattern's colour goes through it, and it is part of the pattern's cache key. And a `TR`
array of four functions with `/Identity` among them was dropped as a whole, the function before it kept: an entry `/Identity`
is now the identity (`TransferFunction::identity`). Tested by `core/tests/pdf/transfer-patterns.pdf` (under 1 - x: a pattern
of blue cells yellow, an uncoloured pattern painted red cyan, red under `[/Identity f /Identity /Identity]` yellow). Drawn again
against PDFium: two of pdf.js's pages nearer (`perf_structure_transfer_functions.pdf` 6.09 to 1.18, `transfer_maps.pdf` 34.76
to 16.08, the rest where PDFium and pdf.js differ), nothing else changed; this PC's pages unchanged
(`C:\peekel-testbooks\pdf-references\results\transfer-*`).

**`hayro`: a transparency group that is not isolated (8 December 2026).** The renderer drew every group on a layer of its own,
so what a group not isolated (`/I false`) holds blended with nothing rather than with the page beneath it (pdf.js's
`knockout_blend_multiply.pdf`: a cyan square multiplied over yellow, cyan where PDFium, pdf.js and Windows' renderer draw it
green). Such a group of full opacity, with no soft mask and the normal blend mode is the same as its contents drawn on the page
itself, and is now so drawn (`Renderer::flat_groups` records which groups had no layer, for the pop). A group with an opacity,
a mask or a blend mode of its own keeps its layer. hayro also wraps a picture in such a group, so a plain picture is now drawn on
the page directly too. Tested by `core/tests/pdf/group-not-isolated.pdf` (green; cyan without the change). Drawn again against
PDFium: 9 of pdf.js's pages moved by 0.1 or more, all nearer (`knockout_inner_backdrop.pdf` 38.97 to 0, `knockout_blend_multiply.pdf`
10.90 to 0, `issue13242.pdf` 3.65 to 1.47, `nonisolated_blend_smask.pdf` 1.62 to 0.63, `bug1873345.pdf` 1.50 to 0.81) and one of
this PC's (1.40 to 1.26); the rest moved less than 0.1, the rounding of a layer
(`C:\peekel-testbooks\pdf-references\results\group-*`).

**`hayro-interpret`: annotations with no appearance of their own (8 December 2026).** hayro drew an annotation by its appearance
stream only, so one with none (no `/AP`) was not drawn: squares, circles and ink written so by Okular (pdf.js's
`annotation-square-circle-without-appearance.pdf`, `annotation-ink-without-appearance.pdf`), which PDFium, pdf.js and Windows'
renderer all draw. `interpret/appearance.rs` (new) makes the appearance from the dictionary, as a content stream in the page's
space: the border colour `/C`, the inside colour `/IC`, the width from `/BS /W` or `/Border`, a dash from `/BS /D` when `/S` is
`/D`, `/RD`, and the opacity `/CA`; for squares, circles, ink (round joins), lines (`/L`), polygons and polylines (`/Vertices`).
Not line endings (`/LE`), clouds (`/BE`) or text annotations. Tested by `core/tests/pdf/annotations-without-appearance.pdf` (a
square, a circle and ink; nothing drawn without the change). Drawn again: 8 of pdf.js's pages changed, every one nearer pdf.js
(`annotation-square-circle-without-appearance.pdf` 7.32 to 0.24 against pdf.js, 7.38 to 0.14 against PDFium;
`issue20062.pdf`, a polygon with no appearance, 4.38 to 0.06 against pdf.js). PDFium draws no line, polygon or polyline
without an appearance, so against it 6 of them are further; Windows' renderer draws polygons and polylines, not lines. This
PC's pages unchanged (`C:\peekel-testbooks\pdf-references\results\annot-*`).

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
