//! Self-play tuned evaluation weights, one set per BGA board size.
//!
//! Produced by `c4 tune` (see `TUNING.md` for the exact runs). Feature order
//! is [`crate::eval::FEATURE_NAMES`].

use crate::board::Geometry;
use crate::eval::EvalWeights;

/// (rows, cols, weights)
///          w1   w2   w3  bad good u_bad u_good stk stk_u ctr frz  shd tmp  zug
pub const TUNED: [(usize, usize, EvalWeights); 5] = [
    (
        6,
        7,
        EvalWeights([
            45, 107, 34, 65, 372, -2, -110, 640, 94, -10, 160, -130, 132, 192,
        ]),
    ),
    (
        8,
        9,
        EvalWeights([
            13, 59, -30, 226, 353, 43, 98, 615, 65, 1, 151, -163, 85, 149,
        ]),
    ),
    (
        9,
        8,
        EvalWeights([13, 49, -14, 260, 226, 90, 66, 380, 4, 4, 145, -155, 81, 164]),
    ),
    (
        9,
        9,
        EvalWeights([11, 45, -8, 280, 244, 88, 73, 481, 19, 5, 161, -135, 81, 74]),
    ),
    (
        10,
        10,
        EvalWeights([
            10, 49, -19, 277, 329, 61, 127, 731, 50, 2, 126, -165, 81, 197,
        ]),
    ),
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
