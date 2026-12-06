//! Self-play tuned evaluation weights, one set per BGA board size.
//!
//! Produced by `c4 tune` (see `TUNING.md` for the exact runs). Feature order
//! is [`crate::eval::FEATURE_NAMES`].

use crate::board::Geometry;
use crate::eval::EvalWeights;

/// (rows, cols, weights)
#[rustfmt::skip]
pub const TUNED: [(usize, usize, EvalWeights); 5] = [
    //                         w1   w2   w3  bad good u_bad u_good stk stk_u ctr frz  shd  tmp  zug near w2g
    (6, 7,   EvalWeights::flat([45, 107,  34,  65, 372,  -2, -110, 640, 94, -10, 160, -130, 132, 192, 0, 0])),
    (8, 9,   EvalWeights::flat([13,  59, -30, 226, 353,  43,   98, 615, 65,   1, 151, -163,  85, 149, 0, 0])),
    (9, 8,   EvalWeights::flat([13,  49, -14, 260, 226,  90,   66, 380,  4,   4, 145, -155,  81, 164, 0, 0])),
    (9, 9,   EvalWeights::flat([11,  45,  -8, 280, 244,  88,   73, 481, 19,   5, 161, -135,  81,  74, 0, 0])),
    (10, 10, EvalWeights::flat([11,  48, -21, 297, 342,  54,  114, 790, 52,   1, 105, -155,  80, 199, 0, 0])),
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
