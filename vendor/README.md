# Crates of other projects, kept here with a change for Peekel

Not members of the workspace (`exclude` in `Cargo.toml`), so our lints do not judge their code; `hayro`, `hayro-syntax` and `hayro-interpret`
take the place of the crates.io ones through `[patch.crates-io]`. Each keeps its own licence files. Every change of ours is marked `PEEKEL`.

| Folder | What | From | Licence |
|---|---|---|---|
| `hayro` | hayro's renderer, 0.9.0 | crates.io, `hayro` 0.9.0 (github.com/LaurenzV/hayro); its example left out | MIT OR Apache-2.0 |
| `hayro-syntax` | hayro's PDF reader, 0.9.0 | crates.io, `hayro-syntax` 0.9.0 (github.com/LaurenzV/hayro) | MIT OR Apache-2.0 |
| `hayro-interpret` | hayro's interpreter, 0.9.0 | crates.io, `hayro-interpret` 0.9.0 (github.com/LaurenzV/hayro); its examples left out | MIT OR Apache-2.0 |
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
