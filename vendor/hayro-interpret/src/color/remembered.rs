//! PEEKEL: the colours of a picture converted to RGB once each, on 32-bit ARM.
//!
//! On 32-bit ARM moxcms converts with no SIMD (its NEON is for `aarch64` only), and a picture in CMYK of 1324 x 1339 (a scheme in a
//! textbook) took 607 ms on a 32-bit tablet. Such a picture has few colours (508 there): each one met is converted by moxcms and
//! kept, and a pixel of a colour kept takes the answer kept, the same bytes as moxcms gives. 18 ms there. A picture of many colours
//! (a photograph) would lose by it, about a fifth: when too many pixels of a stretch ask moxcms, the rest is converted in one call,
//! as without this. Measured 29 November 2026 (vendor/README.md).

use moxcms::Transform8BitExecutor;

/// The least pixels of a picture converted so: a smaller one, or a single colour, goes to moxcms in one call.
const LEAST_PIXELS: usize = 1 << 16;
/// The colours kept: a slot for each of a hash of the colour.
const SLOTS: usize = 1 << 12;
/// The pixels of a stretch counted.
const STRETCH: usize = 1 << 14;
/// The most pixels of a stretch that may ask moxcms before the rest is converted in one call.
const MOST_ASKED: usize = STRETCH / 4;

/// `input`, of `components` bytes a pixel, converted to RGB in `output` by `transform`: on 32-bit ARM each colour once
/// ([`each_colour`]), elsewhere (or for a small picture) in one call.
pub(super) fn convert(
    transform: &Transform8BitExecutor,
    components: usize,
    input: &[u8],
    output: &mut [u8],
) -> Option<()> {
    if cfg!(target_arch = "arm") && input.len() >= LEAST_PIXELS * components {
        each_colour(transform, components, input, output)
    } else {
        transform.transform(input, output).ok()
    }
}

/// `input`, of `components` bytes a pixel (one to four), converted to RGB in `output` by `transform`, each colour once while
/// the colours are few; the same bytes as `transform` gives. None when `transform` fails, or the sizes do not agree.
pub fn each_colour(
    transform: &Transform8BitExecutor,
    components: usize,
    input: &[u8],
    output: &mut [u8],
) -> Option<()> {
    let pixels = input.len().checked_div(components)?;
    if !(1..=4).contains(&components) || input.len() != pixels * components || output.len() != pixels * 3 {
        return None;
    }
    // a colour as a number; u64::MAX is none, as no colour of four bytes or fewer reaches it, so a slot of it is empty
    let key = |pixel: &[u8]| pixel.iter().fold(0_u64, |key, byte| key << 8 | u64::from(*byte));
    let mut keys = vec![u64::MAX; SLOTS];
    let mut kept = vec![[0_u8; 3]; SLOTS];
    let mut asked = 0;
    for (n, (pixel, out)) in input
        .chunks_exact(components)
        .zip(output.chunks_exact_mut(3))
        .enumerate()
    {
        if n % STRETCH == 0 {
            if asked > MOST_ASKED {
                // many colours: the rest in one call
                return transform
                    .transform(&input[n * components..], &mut output[n * 3..])
                    .ok();
            }
            asked = 0;
        }
        let colour = key(pixel);
        // Fibonacci hashing: the top bits of the colour times 2^64 over the golden ratio
        let slot = (colour.wrapping_mul(0x9E37_79B9_7F4A_7C15) >> (64 - SLOTS.trailing_zeros())) as usize;
        if keys[slot] != colour {
            transform.transform(pixel, &mut kept[slot]).ok()?;
            keys[slot] = colour;
            asked += 1;
        }
        out.copy_from_slice(&kept[slot]);
    }
    Some(())
}
