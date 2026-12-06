//! Zobrist keys, generated at compile time with SplitMix64 so builds are reproducible.

/// Highest bit index a 10x10 board uses (10 columns x 11 bits).
pub const MAX_BITS: usize = 110;

const fn splitmix(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^ (x >> 31)
}

const fn build() -> [[u64; MAX_BITS]; 2] {
    let mut t = [[0u64; MAX_BITS]; 2];
    let mut seed: u64 = 0xC0FF_EE00_C4C4_C4C4;
    let mut s = 0;
    while s < 2 {
        let mut i = 0;
        while i < MAX_BITS {
            seed = splitmix(seed);
            t[s][i] = seed;
            i += 1;
        }
        s += 1;
    }
    t
}

static KEYS: [[u64; MAX_BITS]; 2] = build();

/// Key for a disc of colour index `side` (0 = red, 1 = yellow) on bit `index`.
#[inline]
pub fn key(side: usize, index: usize) -> u64 {
    KEYS[side][index]
}
