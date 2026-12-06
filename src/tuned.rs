//! Self-play tuned evaluation weights, one set per BGA board size.
//!
//! Produced by `c4 tune` (see `TUNING.md` for the exact runs). Feature order
//! is [`crate::eval::FEATURE_NAMES`].

use crate::board::Geometry;
use crate::eval::EvalWeights;

/// (rows, cols, weights)
pub const TUNED: [(usize, usize, EvalWeights); 0] = [];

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
