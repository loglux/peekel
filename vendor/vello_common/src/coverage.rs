//! PEEKEL: a curve over the coverage of a pixel at the edge of a shape, set by the program (`set_edge_gamma`).
//!
//! A pixel that a letter or a line covers in part is given that part of its colour; a thin stroke (the stem of a letter of 11 px,
//! a hairline of a table) falls between two pixels and comes out as two grey ones. Windows' renderer draws such text darker. With
//! a gamma above 1 a coverage `c` becomes `1 - (1 - c)^gamma`: none stays none and whole stays whole, so the inside of a shape
//! and a picture's pixels do not change; only the pixels of an edge are darker. Off (gamma 1) until set.

#[cfg(not(feature = "std"))]
use peniko::kurbo::common::FloatFuncs as _;
use core::sync::atomic::{AtomicBool, AtomicU8, Ordering};

static ON: AtomicBool = AtomicBool::new(false);
static CURVE: [AtomicU8; 256] = [const { AtomicU8::new(0) }; 256];

/// The gamma of the edges of every shape drawn from now on: 1 leaves them as they are (the default); 1.6 makes a pixel covered 40
/// per cent 56 per cent. Values below 1 or not finite are taken as 1.
pub fn set_edge_gamma(gamma: f32) {
    if !gamma.is_finite() || gamma <= 1.0 {
        ON.store(false, Ordering::Release);
        return;
    }
    for (i, slot) in CURVE.iter().enumerate() {
        let c = i as f32 / 255.0;
        let v = 1.0 - (1.0 - c).powf(gamma);
        slot.store((v * 255.0 + 0.5).clamp(0.0, 255.0) as u8, Ordering::Relaxed);
    }
    ON.store(true, Ordering::Release);
}

/// The curve now set, read once for a shape (or a glyph hayro caches); `None` when it is off.
pub fn curve() -> Option<[u8; 256]> {
    if !ON.load(Ordering::Acquire) {
        return None;
    }
    let mut table = [0u8; 256];
    for (slot, out) in CURVE.iter().zip(table.iter_mut()) {
        *out = slot.load(Ordering::Relaxed);
    }
    Some(table)
}

/// Coverages through the curve.
#[inline(always)]
pub(crate) fn apply(values: &mut [u8], table: &[u8; 256]) {
    for v in values {
        *v = table[*v as usize];
    }
}
