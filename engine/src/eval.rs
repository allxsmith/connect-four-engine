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
use crate::nnue::Net;
use std::sync::Arc;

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

/// One of the four line directions: the shift between neighbouring cells of a
/// line and the cells where a window of four in that direction can start.
#[derive(Clone, Copy, Debug)]
struct Direction {
    shift: u32,
    starts: u128,
}

#[derive(Clone, Debug)]
pub struct Evaluator {
    geo: Geometry,
    /// Number of windows of four on the board (for reports).
    window_count: usize,
    /// The four directions, counted all at once with whole-board shifts.
    dirs: [Direction; 4],
    /// Cells grouped by centre weight: `(weight, cells)` for each distinct weight.
    centre_groups: Vec<(i32, u128)>,
    good: [u128; 2],
    pub weights: EvalWeights,
    /// When set, the network scores positions instead of the weights.
    net: Option<Arc<Net>>,
}

/// Bit-sliced count of four one-bit boards: masks of the cells where exactly
/// 1, 2, and 3 or more of them are set.
#[inline(always)]
fn count_of_four(a: u128, b: u128, c: u128, d: u128) -> (u128, u128, u128) {
    let (x0, x1) = (a ^ b, a & b);
    let (y0, y1) = (c ^ d, c & d);
    let z0 = x0 ^ y0;
    let carry = x0 & y0;
    let z1 = x1 ^ y1 ^ carry;
    let z2 = (x1 & y1) | (carry & (x1 ^ y1));
    (z0 & !z1 & !z2, z1 & !z0 & !z2, (z0 & z1) | z2)
}

#[inline(always)]
fn popcount(x: u128) -> i32 {
    x.count_ones() as i32
}

impl Evaluator {
    pub fn new(geo: Geometry, weights: EvalWeights) -> Evaluator {
        // (row step, column step) of each direction, and its bit shift in
        // the column-major layout (see crate::board).
        let stride = geo.stride();
        let steps: [(i32, i32, u32); 4] = [
            (0, 1, stride),
            (1, 0, 1),
            (1, 1, stride + 1),
            (-1, 1, stride - 1),
        ];
        let mut dirs = [Direction {
            shift: 0,
            starts: 0,
        }; 4];
        let mut window_count = 0;
        for (d, &(dr, dc, shift)) in dirs.iter_mut().zip(steps.iter()) {
            d.shift = shift;
            for r in 0..geo.rows as i32 {
                for c in 0..geo.cols as i32 {
                    let (er, ec) = (r + 3 * dr, c + 3 * dc);
                    if er >= 0 && ec >= 0 && er < geo.rows as i32 && ec < geo.cols as i32 {
                        d.starts |= geo.bit(r as usize, c as usize);
                        window_count += 1;
                    }
                }
            }
        }
        let mut centre_groups: Vec<(i32, u128)> = Vec::new();
        for c in 0..geo.cols {
            let d2 = (2 * c as i32 - (geo.cols as i32 - 1)).abs();
            let weight = geo.cols as i32 - d2;
            match centre_groups.iter_mut().find(|(w, _)| *w == weight) {
                Some(g) => g.1 |= geo.column_mask(c),
                None => centre_groups.push((weight, geo.column_mask(c))),
            }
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
            window_count,
            dirs,
            centre_groups,
            good,
            weights,
            net: None,
        }
    }

    /// Score with a network (`None`: with the weighted features).
    pub fn set_net(&mut self, net: Option<Arc<Net>>) {
        self.net = net.filter(|n| n.geo == self.geo);
    }

    pub fn net(&self) -> Option<&Arc<Net>> {
        self.net.as_ref()
    }

    pub fn geometry(&self) -> Geometry {
        self.geo
    }

    pub fn window_count(&self) -> usize {
        self.window_count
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

    /// [`Evaluator::evaluate`] for a search that has already worked out each
    /// side's threats ([`Board::threats`]), so they are not computed twice.
    #[inline]
    pub fn evaluate_with_threats(&self, b: &Board, threats: [u128; 2]) -> i32 {
        let s = match &self.net {
            Some(n) => n.evaluate_red(b, threats),
            None => self.score(b, &self.features_with_threats(b, threats)),
        };
        if b.side_to_move() == Color::Red {
            s
        } else {
            -s
        }
    }

    /// Static score from Red's point of view.
    #[inline]
    pub fn evaluate_red(&self, b: &Board) -> i32 {
        match &self.net {
            Some(n) => n.evaluate_red(b, [b.threats(Color::Red), b.threats(Color::Yellow)]),
            None => self.score(b, &self.features(b)),
        }
    }

    /// Blend the opening and endgame dot products, from Red's point of view.
    #[inline]
    fn score(&self, b: &Board, f: &[i32; NF]) -> i32 {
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
        self.features_with_threats(b, [b.threats(Color::Red), b.threats(Color::Yellow)])
    }

    /// [`Evaluator::features`] with Red's and Yellow's threats already known.
    #[inline]
    pub fn features_with_threats(&self, b: &Board, threats: [u128; 2]) -> [i32; NF] {
        let mut f = [0i32; NF];
        let red = b.stones(Color::Red);
        let yel = b.stones(Color::Yellow);

        // Windows of four, counted for every window at once: for each
        // direction, the windows free of the opponent's discs and holding
        // exactly 1, 2 or 3+ own discs are bit masks of their start cells.
        let good_empty = [self.good[0] & !red, self.good[1] & !yel];
        let mut n = [[0i32; 4]; 2];
        let mut w2_good = [0i32; 2];
        for d in &self.dirs {
            let s = d.shift;
            let (r1, r2, r3) = (red >> s, red >> (2 * s), red >> (3 * s));
            let (y1, y2, y3) = (yel >> s, yel >> (2 * s), yel >> (3 * s));
            let no_yel = d.starts & !(yel | y1 | y2 | y3);
            let no_red = d.starts & !(red | r1 | r2 | r3);
            for (side, (free, (a, b, c, e))) in
                [(no_yel, (red, r1, r2, r3)), (no_red, (yel, y1, y2, y3))]
                    .into_iter()
                    .enumerate()
            {
                let (one, two, three) = count_of_four(a, b, c, e);
                let two = two & free;
                n[side][1] += popcount(one & free);
                n[side][2] += popcount(two);
                n[side][3] += popcount(three & free);
                if two != 0 {
                    let g = good_empty[side];
                    w2_good[side] += popcount(two & g)
                        + popcount(two & (g >> s))
                        + popcount(two & (g >> (2 * s)))
                        + popcount(two & (g >> (3 * s)));
                }
            }
        }
        f[F_W2_GOOD] = w2_good[0] - w2_good[1];
        f[F_W1] = n[0][1] - n[1][1];
        f[F_W2] = n[0][2] - n[1][2];
        f[F_W3] = n[0][3] - n[1][3];

        let [tr, ty] = threats;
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
        for &(weight, cells) in &self.centre_groups {
            centre += weight * (popcount(red & cells) - popcount(yel & cells));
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::board::Board;

    /// The original evaluation: every window of four checked one by one.
    /// The bit-sliced [`Evaluator::features`] must give exactly the same counts.
    fn reference_features(ev: &Evaluator, b: &Board) -> [i32; NF] {
        let geo = ev.geo;
        let mut windows = Vec::new();
        for r in 0..geo.rows as i32 {
            for c in 0..geo.cols as i32 {
                for (dr, dc) in [(0, 1), (1, 0), (1, 1), (-1, 1)] {
                    let mut w = 0u128;
                    let mut ok = true;
                    for k in 0..4 {
                        let (rr, cc) = (r + dr * k, c + dc * k);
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
        let red = b.stones(Color::Red);
        let yel = b.stones(Color::Yellow);
        let mut n = [[0i32; 4]; 2];
        let mut w2_good = [0i32; 2];
        for &win in &windows {
            let r = (red & win).count_ones() as usize;
            let y = (yel & win).count_ones() as usize;
            if y == 0 {
                n[0][r.min(3)] += 1;
                if r == 2 {
                    w2_good[0] += (win & !red & ev.good[0]).count_ones() as i32;
                }
            } else if r == 0 {
                n[1][y.min(3)] += 1;
                if y == 2 {
                    w2_good[1] += (win & !yel & ev.good[1]).count_ones() as i32;
                }
            }
        }
        let mut f = ev.features(b);
        f[F_W2_GOOD] = w2_good[0] - w2_good[1];
        f[F_W1] = n[0][1] - n[1][1];
        f[F_W2] = n[0][2] - n[1][2];
        f[F_W3] = n[0][3] - n[1][3];
        let mut centre = 0;
        for c in 0..geo.cols {
            let cm = geo.column_mask(c);
            let diff = (red & cm).count_ones() as i32 - (yel & cm).count_ones() as i32;
            centre += diff * (geo.cols as i32 - (2 * c as i32 - (geo.cols as i32 - 1)).abs());
        }
        f[F_CENTRE] = centre;
        assert_eq!(windows.len(), ev.window_count());
        f
    }

    #[test]
    fn bit_sliced_windows_match_the_reference() {
        let mut seed = 0x2545_F491_4F6C_DD1Du64;
        let mut next = move || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };
        for rows in 4..=10 {
            for cols in 4..=10 {
                let geo = Geometry::new(rows, cols).unwrap();
                let ev = Evaluator::new(geo, EvalWeights::tuned(geo));
                for _ in 0..300 {
                    let mut b = Board::new(geo);
                    let len = next() as usize % geo.cells();
                    for _ in 0..len {
                        let legal = b.legal_moves();
                        if legal.is_empty() || b.winner().is_some() {
                            break;
                        }
                        b.play(legal[next() as usize % legal.len()]);
                        assert_eq!(ev.features(&b), reference_features(&ev, &b), "{geo}");
                    }
                }
            }
        }
    }
}
