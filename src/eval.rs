//! Hand-made evaluation. Every number lives in [`EvalWeights`] so that
//! self-play tuning (roadmap stage 2) can adjust them without code changes.
//!
//! Terms, all scored for Red and then flipped to the side to move:
//! * **Windows**: every line of four cells holding discs of only one colour
//!   scores by how many discs it holds (open twos and threes).
//! * **Threats**: empty cells that would complete four. A threat on a row of
//!   the "right" parity for its owner scores extra (zugzwang control, see
//!   [`red_good_parity`]). A threat sitting above an opponent threat in the
//!   same column is mostly worthless, because the opponent gets there first.
//!   Two own threats stacked directly on top of each other score a big bonus.
//! * **Centre**: discs near the middle column take part in more lines.

use crate::board::{Board, Color, Geometry};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EvalWeights {
    /// Score of a four-cell window holding 0, 1, 2 or 3 discs of one colour only.
    pub window: [i32; 4],
    /// Base score of each threat cell.
    pub threat: i32,
    /// Extra score of a threat on a row of the owner's good parity.
    pub good_parity: i32,
    /// Extra score when two own threats sit directly on top of each other.
    pub stacked: i32,
    /// Divisor applied to a threat that has an opponent threat below it.
    pub undercut_divisor: i32,
    /// Per-disc score multiplier for column centrality.
    pub centre: i32,
}

impl Default for EvalWeights {
    fn default() -> Self {
        EvalWeights {
            window: [0, 1, 4, 0],
            threat: 20,
            good_parity: 45,
            stacked: 150,
            undercut_divisor: 4,
            centre: 2,
        }
    }
}

impl EvalWeights {
    /// A plain baseline with no threat or parity knowledge, used to measure
    /// what the threat terms are worth in engine-vs-engine matches.
    pub fn plain() -> Self {
        EvalWeights {
            window: [0, 1, 4, 16],
            threat: 0,
            good_parity: 0,
            stacked: 0,
            undercut_divisor: 1,
            centre: 2,
        }
    }
}

impl EvalWeights {
    /// Parse "default", "plain", or either followed by overrides, for example
    /// "default,centre=4,good_parity=60" or "w2=6,stacked=200".
    /// Keys: w1, w2, w3, threat, good_parity, stacked, undercut, centre.
    pub fn from_spec(spec: &str) -> Result<EvalWeights, String> {
        let mut w = EvalWeights::default();
        for part in spec.split(',').map(str::trim).filter(|p| !p.is_empty()) {
            match part {
                "default" => w = EvalWeights::default(),
                "plain" => w = EvalWeights::plain(),
                kv => {
                    let (k, v) = kv
                        .split_once('=')
                        .ok_or_else(|| format!("bad weight '{kv}'"))?;
                    let v: i32 = v
                        .trim()
                        .parse()
                        .map_err(|_| format!("bad number in '{kv}'"))?;
                    match k.trim() {
                        "w1" => w.window[1] = v,
                        "w2" => w.window[2] = v,
                        "w3" => w.window[3] = v,
                        "threat" => w.threat = v,
                        "good_parity" => w.good_parity = v,
                        "stacked" => w.stacked = v,
                        "undercut" => w.undercut_divisor = v,
                        "centre" | "center" => w.centre = v,
                        other => return Err(format!("unknown weight '{other}'")),
                    }
                }
            }
        }
        Ok(w)
    }
}

/// Rows (0-based from the bottom) where a threat helps Red in a zugzwang ending.
///
/// Argument: suppose every other column is full and only one column is left,
/// filled from row `k` upward. Red is to move when the number of discs on the
/// board is even, so Red gets row `r` exactly when
/// `rows * (cols - 1) + r` is even. On the classic 6x7 board that gives Red
/// the odd rows counted from 1 (the usual rule) and Yellow the even rows. On
/// 9 rows x 8 columns the parity flips. It is a heuristic, not a proof, and
/// self-play tuning will check it per size.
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
    pub fn evaluate_red(&self, b: &Board) -> i32 {
        let w = &self.weights;
        let red = b.stones(Color::Red);
        let yel = b.stones(Color::Yellow);
        let mut s = 0i32;

        for &win in &self.windows {
            let r = (red & win).count_ones() as usize;
            let y = (yel & win).count_ones() as usize;
            if r > 0 && y == 0 {
                s += w.window[r.min(3)];
            } else if y > 0 && r == 0 {
                s -= w.window[y.min(3)];
            }
        }

        let tr = b.threats(Color::Red);
        let ty = b.threats(Color::Yellow);
        s += self.threat_score(tr, ty, 0);
        s -= self.threat_score(ty, tr, 1);

        if w.centre != 0 {
            for c in 0..self.geo.cols {
                let cm = self.geo.column_mask(c);
                let diff = (red & cm).count_ones() as i32 - (yel & cm).count_ones() as i32;
                s += diff * self.col_weight[c] * w.centre;
            }
        }
        s
    }

    #[inline]
    fn threat_score(&self, own: u128, opp: u128, side: usize) -> i32 {
        let w = &self.weights;
        if w.threat == 0 && w.good_parity == 0 && w.stacked == 0 {
            return 0;
        }
        let mut s = 0;
        let mut bits = own;
        while bits != 0 {
            let i = bits.trailing_zeros() as usize;
            let cell = 1u128 << i;
            bits &= bits - 1;
            let col = self.geo.col_of(i);
            let below = self.geo.column_mask(col) & (cell - 1);
            let mut v = w.threat;
            if self.good[side] & cell != 0 {
                v += w.good_parity;
            }
            if (cell >> 1) & own & below != 0 {
                v += w.stacked;
            }
            if opp & below != 0 {
                v /= w.undercut_divisor.max(1);
            }
            s += v;
        }
        s
    }
}
