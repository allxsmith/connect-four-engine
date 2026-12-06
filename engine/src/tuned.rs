//! Self-play tuned evaluation weights, one set per BGA board size.
//!
//! Produced by `c4 tune` (see `docs/docs/how-it-works/tuning.md` for the exact runs). Feature order
//! is [`crate::eval::FEATURE_NAMES`].

use crate::board::Geometry;
use crate::eval::EvalWeights;

/// (rows, cols, weights). 9x9 and 10x10 have separate opening and endgame
/// weights, from a tapered Texel fit followed by SPSA on 9x9 game results;
/// the same set won on 10x10 too. The other sizes use one set throughout.
#[rustfmt::skip]
pub const TUNED: [(usize, usize, EvalWeights); 5] = [
    //                         w1   w2   w3  bad good u_bad u_good stk stk_u ctr frz  shd  tmp  zug near w2g
    (6, 7,   EvalWeights::flat([45, 107,  34,  65, 372,  -2, -110, 640, 94, -10, 160, -130, 132, 192, 0, 0])),
    (8, 9,   EvalWeights::flat([13,  59, -30, 226, 353,  43,   98, 615, 65,   1, 151, -163,  85, 149, 0, 0])),
    (9, 8,   EvalWeights::flat([13,  49, -14, 260, 226,  90,   66, 380,  4,   4, 145, -155,  81, 164, 0, 0])),
    (9, 9,   EvalWeights::split(
        [  14,   59,   -3,   27,  -74,  -70,  -96,  705,  -53,   19,  110,   49,  251,   92,  141,  -13],
        [ -10,    9,   -4,  695,  642,  230,  334,  261,   72,  -26,   92, -277, -135,  406, -253,   19])),
    (10, 10, EvalWeights::split(
        [  14,   59,   -3,   27,  -74,  -70,  -96,  705,  -53,   19,  110,   49,  251,   92,  141,  -13],
        [ -10,    9,   -4,  695,  642,  230,  334,  261,   72,  -26,   92, -277, -135,  406, -253,   19])),
];

/// The tuned weights for `geo`, or for the tuned size nearest to it in area.
pub fn weights_for(geo: Geometry) -> EvalWeights {
    let area = (geo.rows * geo.cols) as i64;
    TUNED
        .iter()
        .min_by_key(|(r, c, _)| {
            let exact = (*r == geo.rows && *c == geo.cols) as i64;
            ((r * c) as i64 - area).abs() * 2 + 1 - exact
        })
        .map(|t| t.2)
        .unwrap_or_else(EvalWeights::handmade)
}
