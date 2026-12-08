//! A small neural-network evaluation (issue #27), in the style of chess
//! engines' NNUE: a sparse input layer, one hidden layer with a clipped ReLU,
//! and a linear output, all in integers at play time.
//!
//! Inputs, one per cell and kind: a Red disc, a Yellow disc, a cell that
//! would complete four for Red, the same for Yellow (bit `i` of the board's
//! column-major layout is input `kind * 128 + i`), plus one for Red to move.
//! A position switches on 30 to 60 of them, so the hidden layer is the sum of
//! that many weight rows.
//!
//! The network gives Red's winning chances as `sigmoid(out)`, trained on the
//! self-play data of [`crate::tune`]. The search sees `out / k`, which puts
//! it on the scale of the classic evaluation (`k` is the fitted scale between
//! search scores and results).

use crate::board::{Board, Color, Geometry};

/// Inputs: four kinds of 128 cells, then Red to move.
pub const INPUTS: usize = 4 * 128 + 1;
const TEMPO: usize = 4 * 128;
/// Quantisation: hidden activations run from 0 to `QA` (1.0).
const QA: i32 = 127;
/// Quantisation of the output weights.
const QB: i32 = 64;
const MAGIC: &[u8; 8] = b"C4NNUE01";

/// The quantised network for one board size.
#[derive(Clone, Debug)]
pub struct Net {
    pub geo: Geometry,
    pub hidden: usize,
    /// `INPUTS x hidden`, row by row, scaled by `QA`.
    w1: Vec<i16>,
    b1: Vec<i16>,
    /// Scaled by `QB`.
    w2: Vec<i32>,
    /// Scaled by `QA * QB`.
    b2: i32,
    /// Search score = output (in units of `QA * QB`) / `div`.
    div: i32,
}

/// The active inputs of a position, given both sides' threat cells.
#[inline]
pub fn active(b: &Board, threats: [u128; 2], out: &mut Vec<u16>) {
    out.clear();
    let sets = [
        b.stones(Color::Red),
        b.stones(Color::Yellow),
        threats[0],
        threats[1],
    ];
    for (kind, mut bits) in sets.into_iter().enumerate() {
        while bits != 0 {
            out.push((kind * 128 + bits.trailing_zeros() as usize) as u16);
            bits &= bits - 1;
        }
    }
    if b.side_to_move() == Color::Red {
        out.push(TEMPO as u16);
    }
}

impl Net {
    /// Read a network saved by [`FloatNet::save_quantised`].
    pub fn from_bytes(raw: &[u8]) -> Result<Net, String> {
        if raw.len() < 24 || &raw[..8] != MAGIC {
            return Err("not a network file".into());
        }
        let geo = Geometry::new(raw[8] as usize, raw[9] as usize)?;
        let hidden = u16::from_le_bytes([raw[10], raw[11]]) as usize;
        let div = i32::from_le_bytes(raw[12..16].try_into().unwrap());
        let b2 = i32::from_le_bytes(raw[16..20].try_into().unwrap());
        let want = 20 + 2 * INPUTS * hidden + 2 * hidden + 4 * hidden;
        if raw.len() != want || hidden == 0 || hidden > MAX_HIDDEN || div <= 0 {
            return Err("network file has the wrong size".into());
        }
        let mut p = 20;
        let mut i16s = |n: usize| {
            let v: Vec<i16> = raw[p..p + 2 * n]
                .as_chunks::<2>()
                .0
                .iter()
                .map(|&c| i16::from_le_bytes(c))
                .collect();
            p += 2 * n;
            v
        };
        let w1 = i16s(INPUTS * hidden);
        let b1 = i16s(hidden);
        let w2 = raw[p..]
            .as_chunks::<4>()
            .0
            .iter()
            .map(|&c| i32::from_le_bytes(c))
            .collect();
        Ok(Net {
            geo,
            hidden,
            w1,
            b1,
            w2,
            b2,
            div,
        })
    }

    /// Red's score on the search's scale.
    #[inline]
    pub fn evaluate_red(&self, b: &Board, threats: [u128; 2]) -> i32 {
        let h = self.hidden;
        let mut acc = [0i32; MAX_HIDDEN];
        let acc = &mut acc[..h];
        for (a, &x) in acc.iter_mut().zip(&self.b1) {
            *a = x as i32;
        }
        let sets = [
            b.stones(Color::Red),
            b.stones(Color::Yellow),
            threats[0],
            threats[1],
        ];
        for (kind, mut bits) in sets.into_iter().enumerate() {
            while bits != 0 {
                let i = kind * 128 + bits.trailing_zeros() as usize;
                bits &= bits - 1;
                add_row(acc, &self.w1[i * h..(i + 1) * h]);
            }
        }
        if b.side_to_move() == Color::Red {
            add_row(acc, &self.w1[TEMPO * h..(TEMPO + 1) * h]);
        }
        let mut out = self.b2;
        for (a, &w) in acc.iter().zip(&self.w2) {
            out += (*a).clamp(0, QA) * w;
        }
        out / self.div
    }
}

/// Largest hidden layer the integer inference handles.
pub const MAX_HIDDEN: usize = 256;

#[inline(always)]
fn add_row(acc: &mut [i32], row: &[i16]) {
    for (a, &w) in acc.iter_mut().zip(row) {
        *a += w as i32;
    }
}

/// The networks built into the engine, one per board size that has one.
pub fn builtin(geo: Geometry) -> Option<&'static Net> {
    use std::sync::OnceLock;
    static NETS: OnceLock<Vec<Net>> = OnceLock::new();
    NETS.get_or_init(|| {
        BUILTIN
            .iter()
            .filter_map(|raw| Net::from_bytes(raw).ok())
            .collect()
    })
    .iter()
    .find(|n| n.geo == geo)
}

/// Embedded network files (see `engine/nets/`).
const BUILTIN: &[&[u8]] = &[
    include_bytes!("../nets/9x9.net"),
    include_bytes!("../nets/10x10.net"),
];

/// The network in floating point, for training.
#[derive(Clone, Debug)]
pub struct FloatNet {
    pub geo: Geometry,
    pub hidden: usize,
    pub w1: Vec<f32>,
    pub b1: Vec<f32>,
    pub w2: Vec<f32>,
    pub b2: f32,
}

impl FloatNet {
    /// Small random weights (a fixed generator, so runs repeat).
    pub fn new(geo: Geometry, hidden: usize, seed: u64) -> FloatNet {
        let mut rng = crate::selfplay::Rng::new(seed);
        let mut r =
            |scale: f32| ((rng.next_u64() >> 11) as f32 / (1u64 << 53) as f32 * 2.0 - 1.0) * scale;
        FloatNet {
            geo,
            hidden,
            w1: (0..INPUTS * hidden).map(|_| r(0.05)).collect(),
            b1: (0..hidden).map(|_| 0.25 + r(0.05)).collect(),
            w2: (0..hidden).map(|_| r(0.3)).collect(),
            b2: 0.0,
        }
    }

    /// Output (logit of Red's chances) and the hidden activations.
    pub fn forward(&self, inputs: &[u16], hid: &mut [f32]) -> f32 {
        let h = self.hidden;
        hid.copy_from_slice(&self.b1);
        for &i in inputs {
            let row = &self.w1[i as usize * h..(i as usize + 1) * h];
            for (a, w) in hid.iter_mut().zip(row) {
                *a += w;
            }
        }
        let mut out = self.b2;
        for (a, w) in hid.iter().zip(&self.w2) {
            out += a.clamp(0.0, 1.0) * w;
        }
        out
    }

    pub fn params(&self) -> usize {
        self.w1.len() + self.b1.len() + self.w2.len() + 1
    }

    /// Save in the integer format [`Net::from_bytes`] reads. `k` is the scale
    /// between search scores and the output: score = output / k.
    pub fn save_quantised(&self, k: f64) -> Vec<u8> {
        let h = self.hidden;
        let q16 = |x: f32| {
            (x * QA as f32)
                .round()
                .clamp(i16::MIN as f32, i16::MAX as f32) as i16
        };
        let div = ((QA * QB) as f64 * k).round().max(1.0) as i32;
        let mut buf = Vec::new();
        buf.extend_from_slice(MAGIC);
        buf.push(self.geo.rows as u8);
        buf.push(self.geo.cols as u8);
        buf.extend_from_slice(&(h as u16).to_le_bytes());
        buf.extend_from_slice(&div.to_le_bytes());
        let b2 = (self.b2 as f64 * (QA * QB) as f64).round() as i32;
        buf.extend_from_slice(&b2.to_le_bytes());
        for &w in &self.w1 {
            buf.extend_from_slice(&q16(w).to_le_bytes());
        }
        for &w in &self.b1 {
            buf.extend_from_slice(&q16(w).to_le_bytes());
        }
        for &w in &self.w2 {
            let q = (w * QB as f32).round() as i32;
            buf.extend_from_slice(&q.to_le_bytes());
        }
        buf
    }
}

/// Training settings.
#[derive(Clone, Debug)]
pub struct TrainConfig {
    pub hidden: usize,
    pub epochs: u32,
    pub batch: usize,
    pub lr: f32,
    /// Weight of the search score in the target (see [`crate::tune::Sample::blended_target`]).
    pub lambda: f64,
    pub threads: usize,
    pub seed: u64,
}

/// One training example: active inputs (plain and mirrored) and the target.
#[cfg(not(target_arch = "wasm32"))]
struct Example {
    inputs: [Vec<u16>; 2],
    target: f32,
}

#[cfg(not(target_arch = "wasm32"))]
fn examples(geo: Geometry, samples: &[crate::tune::Sample], lambda: f64, ks: f64) -> Vec<Example> {
    samples
        .iter()
        .map(|s| {
            let b = s.board(geo);
            let m = b.mirrored();
            let mut a = Vec::new();
            let mut am = Vec::new();
            active(
                &b,
                [b.threats(Color::Red), b.threats(Color::Yellow)],
                &mut a,
            );
            active(
                &m,
                [m.threats(Color::Red), m.threats(Color::Yellow)],
                &mut am,
            );
            Example {
                inputs: [a, am],
                target: s.blended_target(lambda, ks) as f32,
            }
        })
        .collect()
}

#[cfg(not(target_arch = "wasm32"))]
#[inline]
fn sigmoid(x: f32) -> f32 {
    1.0 / (1.0 + (-x).exp())
}

/// Mean squared error of `sigmoid(output)` against the targets (plain positions).
#[cfg(not(target_arch = "wasm32"))]
fn error(net: &FloatNet, data: &[Example]) -> f64 {
    let mut hid = vec![0.0; net.hidden];
    let mut e = 0.0;
    for x in data {
        let p = sigmoid(net.forward(&x.inputs[0], &mut hid));
        e += ((p - x.target) as f64).powi(2);
    }
    e / data.len().max(1) as f64
}

/// Gradients of the squared error for a slice of a batch.
#[cfg(not(target_arch = "wasm32"))]
fn gradients(net: &FloatNet, batch: &[(&Example, usize)], g: &mut FloatNet) {
    let h = net.hidden;
    let mut hid = vec![0.0; h];
    for &(x, side) in batch {
        let inputs = &x.inputs[side];
        let out = net.forward(inputs, &mut hid);
        let p = sigmoid(out);
        let d_out = 2.0 * (p - x.target) * p * (1.0 - p);
        g.b2 += d_out;
        for (j, &a) in hid.iter().enumerate() {
            if a > 0.0 && a < 1.0 {
                g.w2[j] += d_out * a;
                let d_h = d_out * net.w2[j];
                g.b1[j] += d_h;
                for &i in inputs {
                    g.w1[i as usize * h + j] += d_h;
                }
            } else if a >= 1.0 {
                g.w2[j] += d_out;
            }
        }
    }
}

/// What a training run reports after each epoch.
#[derive(Clone, Debug)]
pub struct EpochReport {
    pub epoch: u32,
    pub train_error: f64,
    pub valid_error: f64,
}

/// Train a network with Adam on `train`, keeping the weights with the best
/// error on `valid`. `ks` is the fitted scale of the search scores (for the
/// blended targets).
#[cfg(not(target_arch = "wasm32"))]
pub fn train(
    geo: Geometry,
    train: &[crate::tune::Sample],
    valid: &[crate::tune::Sample],
    ks: f64,
    cfg: &TrainConfig,
    report: &mut dyn FnMut(&EpochReport),
) -> FloatNet {
    let tr = examples(geo, train, cfg.lambda, ks);
    let va = examples(geo, valid, cfg.lambda, ks);
    let mut net = FloatNet::new(geo, cfg.hidden, cfg.seed);
    let n = net.params();
    let (mut m, mut v) = (vec![0f32; n], vec![0f32; n]);
    let (b1, b2, eps) = (0.9f32, 0.999f32, 1e-8f32);
    let mut t = 0i32;
    let mut rng = crate::selfplay::Rng::new(cfg.seed ^ 0x9E37_79B9);
    let mut order: Vec<usize> = (0..tr.len()).collect();
    let mut best = (error(&net, &va), net.clone());
    for epoch in 1..=cfg.epochs {
        for i in (1..order.len()).rev() {
            order.swap(i, rng.below(i + 1));
        }
        for chunk in order.chunks(cfg.batch) {
            let items: Vec<(&Example, usize)> =
                chunk.iter().map(|&i| (&tr[i], rng.below(2))).collect();
            let parts = cfg.threads.max(1);
            let per = items.len().div_ceil(parts);
            let grads: Vec<FloatNet> = std::thread::scope(|s| {
                let hs: Vec<_> = items
                    .chunks(per.max(1))
                    .map(|part| {
                        let net = &net;
                        s.spawn(move || {
                            let mut g = zero_like(net);
                            gradients(net, part, &mut g);
                            g
                        })
                    })
                    .collect();
                hs.into_iter().map(|h| h.join().unwrap()).collect()
            });
            let scale = 1.0 / items.len() as f32;
            t += 1;
            let c1 = 1.0 - b1.powi(t);
            let c2 = 1.0 - b2.powi(t);
            let mut k = 0;
            let lr = cfg.lr;
            let mut step = |p: &mut f32, gsum: f32, k: &mut usize| {
                let gk = gsum * scale;
                if gk != 0.0 || m[*k] != 0.0 {
                    m[*k] = b1 * m[*k] + (1.0 - b1) * gk;
                    v[*k] = b2 * v[*k] + (1.0 - b2) * gk * gk;
                    *p -= lr * (m[*k] / c1) / ((v[*k] / c2).sqrt() + eps);
                }
                *k += 1;
            };
            for idx in 0..net.w1.len() {
                let gsum: f32 = grads.iter().map(|g| g.w1[idx]).sum();
                step(&mut net.w1[idx], gsum, &mut k);
            }
            for idx in 0..net.b1.len() {
                let gsum: f32 = grads.iter().map(|g| g.b1[idx]).sum();
                step(&mut net.b1[idx], gsum, &mut k);
            }
            for idx in 0..net.w2.len() {
                let gsum: f32 = grads.iter().map(|g| g.w2[idx]).sum();
                step(&mut net.w2[idx], gsum, &mut k);
            }
            let gsum: f32 = grads.iter().map(|g| g.b2).sum();
            step(&mut net.b2, gsum, &mut k);
        }
        let r = EpochReport {
            epoch,
            train_error: error(&net, &tr[..tr.len().min(200_000)]),
            valid_error: error(&net, &va),
        };
        report(&r);
        if r.valid_error < best.0 {
            best = (r.valid_error, net.clone());
        }
    }
    best.1
}

#[cfg(not(target_arch = "wasm32"))]
fn zero_like(net: &FloatNet) -> FloatNet {
    FloatNet {
        geo: net.geo,
        hidden: net.hidden,
        w1: vec![0.0; net.w1.len()],
        b1: vec![0.0; net.b1.len()],
        w2: vec![0.0; net.w2.len()],
        b2: 0.0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quantised_net_matches_the_float_net() {
        let geo = Geometry::new(9, 9).unwrap();
        let f = FloatNet::new(geo, 32, 5);
        let k = 0.004;
        let q = Net::from_bytes(&f.save_quantised(k)).unwrap();
        let b = Board::from_moves(geo, &[4, 4, 3, 5, 2, 2, 6]).unwrap();
        let t = [b.threats(Color::Red), b.threats(Color::Yellow)];
        let mut a = vec![];
        active(&b, t, &mut a);
        let mut hid = vec![0.0; 32];
        let want = f.forward(&a, &mut hid) as f64 / k;
        let got = q.evaluate_red(&b, t) as f64;
        assert!(
            (want - got).abs() < 0.05 * want.abs().max(20.0),
            "{want} vs {got}"
        );
    }
}
