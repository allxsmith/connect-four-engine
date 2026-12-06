//! The evaluation: a weighted sum of features, tuned by self-play.
//!
//! Every feature is counted for Red minus the same count for Yellow, so the
//! evaluation is linear in the weights. That is what lets [`crate::tune`] fit
//! the weights to game results with a logistic regression (Texel's method).
//!
//! The features:
//! * **Windows** (`w1`, `w2`, `w3`): every line of four cells holding discs
//!   of only one colour, by how many discs it holds.
//! * **Threats**: empty cells that would complete four, split four ways: on a
//!   row of the owner's good parity or not (zugzwang control, see
//!   [`red_good_parity`]), and with an opponent threat lower in the same
//!   column (`under_*`, mostly worthless, because the opponent gets there
//!   first) or not.
//! * **Stacked** threats: two own threats directly on top of each other,
//!   again split by whether an opponent threat sits lower in the column.
//! * **Centre**: discs near the middle column take part in more lines.
//! * **Frozen** columns: a threat directly above the playable cell, so the
//!   opponent cannot play in that column.
//! * **Shadowed** threats: another own threat lower in the column (not
//!   directly below), so this one only matters if the lower one is blocked.
//! * **Tempo**: a constant for the side to move.
//! * **Zugzwang**: one side has a free threat on its good parity and the
//!   other side has none.
//! * **Near** threats: one empty cell between the playable cell and the
//!   threat, so the column is one move from freezing.
//! * **Good empties** (`w2_good`): empty cells on the owner's good rows in
//!   windows holding two of its discs, the raw material for good threats.
//!
//! Every feature has two weights, one for the opening and one for the
//! endgame, blended by how full the board is (a "tapered" evaluation): with
//! `n` discs on a board of `c` cells the score is
//! `(open . f * (c - n) + end . f * n) / c`.

use crate::board::{Board, Color, Geometry};

/// Number of features.
pub const NF: usize = 16;
/// Number of weights: an opening and an endgame weight per feature.
pub const NW: usize = 2 * NF;

/// Feature names, also the keys of [`EvalWeights::from_spec`].
pub const FEATURE_NAMES: [&str; NF] = [
    "w1",
    "w2",
    "w3",
    "threat_bad",
    "threat_good",
    "under_bad",
    "under_good",
    "stacked",
    "stacked_under",
    "centre",
    "frozen",
    "shadowed",
    "tempo",
    "zugzwang",
    "near",
    "w2_good",
];

pub const F_W1: usize = 0;
pub const F_W2: usize = 1;
pub const F_W3: usize = 2;
pub const F_THREAT_BAD: usize = 3;
pub const F_THREAT_GOOD: usize = 4;
pub const F_UNDER_BAD: usize = 5;
pub const F_UNDER_GOOD: usize = 6;
pub const F_STACKED: usize = 7;
pub const F_STACKED_UNDER: usize = 8;
pub const F_CENTRE: usize = 9;
pub const F_FROZEN: usize = 10;
pub const F_SHADOWED: usize = 11;
pub const F_TEMPO: usize = 12;
pub const F_ZUGZWANG: usize = 13;
pub const F_NEAR: usize = 14;
pub const F_W2_GOOD: usize = 15;

/// Two weights per feature: `0[i]` for the opening and `0[NF + i]` for the
/// endgame. The evaluation blends the two dot products with the feature
/// counts by how full the board is, scored for Red and flipped for Yellow.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EvalWeights(pub [i32; NW]);

impl Default for EvalWeights {
    /// The hand-made weights of the first engine. The engine itself plays
    /// with [`EvalWeights::tuned`] (see [`crate::search::Engine::with_defaults`]).
    fn default() -> Self {
        EvalWeights::handmade()
    }
}

impl EvalWeights {
    /// The same weights in the opening and the endgame.
    pub const fn flat(w: [i32; NF]) -> Self {
        EvalWeights::split(w, w)
    }

    /// Separate opening and endgame weights.
    pub const fn split(open: [i32; NF], end: [i32; NF]) -> Self {
        let mut o = [0; NW];
        let mut i = 0;
        while i < NF {
            o[i] = open[i];
            o[NF + i] = end[i];
            i += 1;
        }
        EvalWeights(o)
    }

    /// The hand-made weights of the stage 1 engine. They give exactly the
    /// stage 1 evaluation (a threat with an opponent threat below it used to
    /// be divided by 4; that is now its own feature).
    pub const fn handmade() -> Self {
        //                 w1 w2 w3 bad good u_bad u_good stk stk_u ctr frz shd tmp zug near w2g
        EvalWeights::flat([1, 4, 0, 20, 65, 5, 16, 150, 37, 2, 0, 0, 0, 0, 0, 0])
    }

    /// A plain baseline with no threat or parity knowledge, used to measure
    /// what the threat terms are worth in engine-vs-engine matches.
    pub const fn plain() -> Self {
        EvalWeights::flat([1, 4, 16, 0, 0, 0, 0, 0, 0, 2, 0, 0, 0, 0, 0, 0])
    }

    /// The self-play tuned weights for a board size (see `docs/docs/how-it-works/tuning.md`). A size
    /// that was not tuned gets the weights of the nearest tuned size.
    pub fn tuned(geo: Geometry) -> Self {
        crate::tuned::weights_for(geo)
    }

    /// The opening and endgame weights of a feature.
    pub fn get(&self, name: &str) -> Option<(i32, i32)> {
        FEATURE_NAMES
            .iter()
            .position(|&n| n == name)
            .map(|i| (self.0[i], self.0[NF + i]))
    }

    /// True when every feature has the same opening and endgame weight.
    pub fn is_flat(&self) -> bool {
        (0..NF).all(|i| self.0[i] == self.0[NF + i])
    }

    /// Parse a preset (`tuned`, `default` (the same as tuned), `handmade`,
    /// `plain`), optionally followed by overrides, for example
    /// "handmade,centre=4,threat_good=60" or "w2=6,stacked=200/300". A single
    /// number sets both weights of a feature, `open/end` sets them apart.
    /// `geo` picks the tuned weights.
    pub fn from_spec(spec: &str, geo: Geometry) -> Result<EvalWeights, String> {
        let mut w = EvalWeights::tuned(geo);
        for part in spec.split(',').map(str::trim).filter(|p| !p.is_empty()) {
            match part {
                "tuned" | "default" => w = EvalWeights::tuned(geo),
                "handmade" => w = EvalWeights::handmade(),
                "plain" => w = EvalWeights::plain(),
                kv => {
                    let (k, v) = kv
                        .split_once('=')
                        .ok_or_else(|| format!("bad weight '{kv}'"))?;
                    let num = |x: &str| {
                        x.trim()
                            .parse::<i32>()
                            .map_err(|_| format!("bad number in '{kv}'"))
                    };
                    let (open, end) = match v.split_once('/') {
                        Some((a, b)) => (num(a)?, num(b)?),
                        None => (num(v)?, num(v)?),
                    };
                    let k = match k.trim() {
                        "center" => "centre",
                        k => k,
                    };
                    let i = FEATURE_NAMES.iter().position(|&n| n == k).ok_or_else(|| {
                        format!("unknown weight '{k}' (known: {})", FEATURE_NAMES.join(", "))
                    })?;
                    w.0[i] = open;
                    w.0[NF + i] = end;
                }
            }
        }
        Ok(w)
    }

    /// The weights as a spec string that [`EvalWeights::from_spec`] reads back.
    pub fn to_spec(&self) -> String {
        FEATURE_NAMES
            .iter()
            .enumerate()
            .map(|(i, n)| {
                let (a, b) = (self.0[i], self.0[NF + i]);
                if a == b {
                    format!("{n}={a}")
                } else {
                    format!("{n}={a}/{b}")
                }
            })
            .collect::<Vec<_>>()
            .join(",")
    }
}

/// Rows (0-based from the bottom) where a threat helps Red in a zugzwang ending.
///
/// Argument: suppose every other column is full and only one column is left,
/// filled from row `k` upward. Red is to move when the number of discs on the
/// board is even, so Red gets row `r` exactly when
/// `rows * (cols - 1) + r` is even. On the classic 6x7 board that gives Red
/// the odd rows counted from 1 (the usual rule) and Yellow the even rows. On
/// 9 rows x 8 columns the parity flips. It is a heuristic, not a proof; the
/// tuned weights say how much it is worth on each size.
pub fn red_good_parity(geo: Geometry, row: usize) -> bool {
    (geo.rows * (geo.cols - 1) + row).is_multiple_of(2)
}

#[derive(Clone, Debug)]
pub struct Evaluator {
    geo: Geometry,
    windows: Vec<u128>,
    col_weight: [i32; 10],
    good: [u128; 2],
    pub weights: EvalWeights,
}

impl Evaluator {
    pub fn new(geo: Geometry, weights: EvalWeights) -> Evaluator {
        let mut windows = Vec::new();
        let dirs: [(i32, i32); 4] = [(0, 1), (1, 0), (1, 1), (-1, 1)];
        for r in 0..geo.rows as i32 {
            for c in 0..geo.cols as i32 {
                for &(dr, dc) in &dirs {
                    let mut w = 0u128;
                    let mut ok = true;
                    for k in 0..4 {
                        let rr = r + dr * k;
                        let cc = c + dc * k;
                        if rr < 0 || cc < 0 || rr >= geo.rows as i32 || cc >= geo.cols as i32 {
                            ok = false;
                            break;
                        }
                        w |= geo.bit(rr as usize, cc as usize);
                    }
                    if ok {
                        windows.push(w);
                    }
                }
            }
        }
        let mut col_weight = [0i32; 10];
        for (c, cw) in col_weight.iter_mut().enumerate().take(geo.cols) {
            let d2 = (2 * c as i32 - (geo.cols as i32 - 1)).abs();
            *cw = geo.cols as i32 - d2;
        }
        let mut good = [0u128; 2];
        for r in 0..geo.rows {
            for c in 0..geo.cols {
                if red_good_parity(geo, r) {
                    good[0] |= geo.bit(r, c);
                } else {
                    good[1] |= geo.bit(r, c);
                }
            }
        }
        Evaluator {
            geo,
            windows,
            col_weight,
            good,
            weights,
        }
    }

    pub fn geometry(&self) -> Geometry {
        self.geo
    }

    pub fn window_count(&self) -> usize {
        self.windows.len()
    }

    /// Static score from the point of view of the side to move.
    #[inline]
    pub fn evaluate(&self, b: &Board) -> i32 {
        let s = self.evaluate_red(b);
        if b.side_to_move() == Color::Red {
            s
        } else {
            -s
        }
    }

    /// Static score from Red's point of view.
    #[inline]
    pub fn evaluate_red(&self, b: &Board) -> i32 {
        let f = self.features(b);
        let w = &self.weights.0;
        let (mut open, mut end) = (0i32, 0i32);
        for i in 0..NF {
            open += f[i] * w[i];
            end += f[i] * w[NF + i];
        }
        if open == end {
            return open;
        }
        let c = self.geo.cells() as i64;
        let n = b.plies() as i64;
        ((open as i64 * (c - n) + end as i64 * n) / c) as i32
    }

    /// The features scaled for the opening and endgame weights: the
    /// evaluation is the dot product of these with all [`NW`] weights (before
    /// rounding). This is what [`crate::tune`] fits.
    pub fn tuning_features(&self, b: &Board) -> [f64; NW] {
        let f = self.features(b);
        let c = self.geo.cells() as f64;
        let late = b.plies() as f64 / c;
        let mut x = [0.0; NW];
        for i in 0..NF {
            x[i] = f[i] as f64 * (1.0 - late);
            x[NF + i] = f[i] as f64 * late;
        }
        x
    }

    /// Feature counts, Red's minus Yellow's (tempo: +1 when Red is to move).
    pub fn features(&self, b: &Board) -> [i32; NF] {
        let mut f = [0i32; NF];
        let red = b.stones(Color::Red);
        let yel = b.stones(Color::Yellow);

        let mut n = [[0i32; 4]; 2];
        let mut w2_good = [0i32; 2];
        for &win in &self.windows {
            let r = (red & win).count_ones() as usize;
            let y = (yel & win).count_ones() as usize;
            if y == 0 {
                n[0][r.min(3)] += 1;
                if r == 2 {
                    w2_good[0] += (win & !red & self.good[0]).count_ones() as i32;
                }
            } else if r == 0 {
                n[1][y.min(3)] += 1;
                if y == 2 {
                    w2_good[1] += (win & !yel & self.good[1]).count_ones() as i32;
                }
            }
        }
        f[F_W2_GOOD] = w2_good[0] - w2_good[1];
        f[F_W1] = n[0][1] - n[1][1];
        f[F_W2] = n[0][2] - n[1][2];
        f[F_W3] = n[0][3] - n[1][3];

        let tr = b.threats(Color::Red);
        let ty = b.threats(Color::Yellow);
        let playable = b.playable_cells();
        let fr = self.threat_features(tr, ty, playable, 0);
        let fy = self.threat_features(ty, tr, playable, 1);
        f[F_THREAT_BAD] = fr[0] - fy[0];
        f[F_THREAT_GOOD] = fr[1] - fy[1];
        f[F_UNDER_BAD] = fr[2] - fy[2];
        f[F_UNDER_GOOD] = fr[3] - fy[3];
        f[F_STACKED] = fr[4] - fy[4];
        f[F_STACKED_UNDER] = fr[5] - fy[5];
        f[F_FROZEN] = fr[6] - fy[6];
        f[F_SHADOWED] = fr[7] - fy[7];
        f[F_NEAR] = fr[8] - fy[8];
        f[F_ZUGZWANG] = (fr[1] > 0) as i32 - (fy[1] > 0) as i32;

        let mut centre = 0;
        for c in 0..self.geo.cols {
            let cm = self.geo.column_mask(c);
            let diff = (red & cm).count_ones() as i32 - (yel & cm).count_ones() as i32;
            centre += diff * self.col_weight[c];
        }
        f[F_CENTRE] = centre;
        f[F_TEMPO] = if b.side_to_move() == Color::Red {
            1
        } else {
            -1
        };
        f
    }

    /// Threat counts for one side, in this order: free threats on a bad row,
    /// free on a good row, under an opponent threat on a bad row, the same on
    /// a good row, stacked (free), stacked (under), frozen, shadowed, near.
    #[inline]
    fn threat_features(&self, own: u128, opp: u128, playable: u128, side: usize) -> [i32; 9] {
        let mut out = [0i32; 9];
        let mut bits = own;
        while bits != 0 {
            let i = bits.trailing_zeros() as usize;
            let cell = 1u128 << i;
            bits &= bits - 1;
            let col = self.geo.col_of(i);
            let below = self.geo.column_mask(col) & (cell - 1);
            let good = self.good[side] & cell != 0;
            let under = opp & below != 0;
            out[good as usize + 2 * under as usize] += 1;
            let just_below = (cell >> 1) & below;
            if just_below & own != 0 {
                out[4 + under as usize] += 1;
            }
            if just_below & playable != 0 {
                out[6] += 1;
            }
            if own & below & !just_below != 0 {
                out[7] += 1;
            }
            if (cell >> 2) & below & playable != 0 {
                out[8] += 1;
            }
        }
        out
    }
}
