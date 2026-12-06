//! Opening book: precomputed moves and scores for early positions, so the
//! engine plays its first moves (and makes its pie or swap decision) from deep
//! offline searches instead of a short search on the clock.
//!
//! # Format
//!
//! One file holds a section per board size. Positions are keyed by their
//! Zobrist hash in canonical orientation: a position and its left-right mirror
//! image share one entry, keyed by the smaller of the two hashes, and the move
//! is stored for that orientation. The file is little-endian:
//!
//! ```text
//! magic        8 bytes  "C4BOOK01"
//! fingerprint  u64      checks the Zobrist keys the book was built with
//! sections     u32
//! per section:
//!   rows u8, cols u8, entries u32
//!   entries sorted by key, 13 bytes each:
//!     key u64, score i16, move u8, depth u8 (top bit: proven), ply u8
//! ```
//!
//! Scores are from the side to move's point of view. An unproven score is
//! the search's evaluation. A proven score is 0 for a draw, or plus or minus
//! (30000 - plies to the end) for a win or loss, or plus or minus 29000 when
//! the distance is not known (weak solver results).
//!
//! The book is rebuilt or extended with `c4 book build`; see the Opening book pages of the docs site (`docs/docs/opening-book/`).

use crate::board::{Board, Geometry};
use crate::opening::OpeningRule;
use crate::search::{mate_distance, MATE};
use crate::zobrist;
use std::sync::{Arc, OnceLock};

pub const MAGIC: &[u8; 8] = b"C4BOOK01";
const ENTRY_BYTES: usize = 13;
const PROVEN: u8 = 0x80;
const WIN_UNKNOWN: i16 = 29_000;
const WIN_BASE: i16 = 30_000;
const EVAL_CLAMP: i32 = 20_000;

/// Fingerprint of the Zobrist key table. A book built with other keys would
/// look up the wrong positions, so loading it fails instead.
pub fn key_fingerprint() -> u64 {
    zobrist::key(0, 0) ^ zobrist::key(1, 109).rotate_left(17) ^ zobrist::key(0, 57).rotate_left(41)
}

/// A book score, from the side to move's point of view.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BookScore {
    /// Heuristic evaluation from a depth-limited search.
    Eval(i32),
    /// Proven win, with the number of plies to the end when known.
    Win(Option<u32>),
    /// Proven loss, with the number of plies to the end when known.
    Loss(Option<u32>),
    /// Proven draw.
    Draw,
}

impl BookScore {
    pub fn is_proven(self) -> bool {
        !matches!(self, BookScore::Eval(_))
    }

    /// The same score from the other side's point of view.
    pub fn flip(self) -> BookScore {
        match self {
            BookScore::Eval(s) => BookScore::Eval(-s),
            BookScore::Win(d) => BookScore::Loss(d),
            BookScore::Loss(d) => BookScore::Win(d),
            BookScore::Draw => BookScore::Draw,
        }
    }

    /// A number that orders scores: proven wins above every evaluation.
    pub fn rank(self) -> i32 {
        match self {
            BookScore::Eval(s) => s,
            BookScore::Draw => 0,
            BookScore::Win(d) => MATE - d.unwrap_or(500) as i32,
            BookScore::Loss(d) => -(MATE - d.unwrap_or(500) as i32),
        }
    }

    /// Book score from an engine score at a position with `plies` discs.
    pub fn from_search(score: i32, plies: u32, proven: bool) -> BookScore {
        match mate_distance(score, plies) {
            Some(d) if score > 0 => BookScore::Win(Some(d)),
            Some(d) => BookScore::Loss(Some(d)),
            None if proven => BookScore::Draw,
            None => BookScore::Eval(score),
        }
    }

    fn encode(self) -> (i16, bool) {
        match self {
            BookScore::Eval(s) => (s.clamp(-EVAL_CLAMP, EVAL_CLAMP) as i16, false),
            BookScore::Draw => (0, true),
            BookScore::Win(None) => (WIN_UNKNOWN, true),
            BookScore::Loss(None) => (-WIN_UNKNOWN, true),
            BookScore::Win(Some(d)) => (WIN_BASE - d.min(255) as i16, true),
            BookScore::Loss(Some(d)) => (-(WIN_BASE - d.min(255) as i16), true),
        }
    }

    fn decode(v: i16, proven: bool) -> BookScore {
        if !proven {
            return BookScore::Eval(v as i32);
        }
        match v {
            0 => BookScore::Draw,
            WIN_UNKNOWN => BookScore::Win(None),
            v if v == -WIN_UNKNOWN => BookScore::Loss(None),
            v if v > 0 => BookScore::Win(Some((WIN_BASE - v) as u32)),
            v => BookScore::Loss(Some((WIN_BASE + v) as u32)),
        }
    }
}

impl std::fmt::Display for BookScore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            BookScore::Eval(s) => write!(f, "{s:+}"),
            BookScore::Draw => f.write_str("draw (proven)"),
            BookScore::Win(Some(d)) => write!(f, "win in {d} plies (proven)"),
            BookScore::Loss(Some(d)) => write!(f, "loss in {d} plies (proven)"),
            BookScore::Win(None) => f.write_str("win (proven)"),
            BookScore::Loss(None) => f.write_str("loss (proven)"),
        }
    }
}

/// One stored position, in canonical orientation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Entry {
    pub key: u64,
    pub score: BookScore,
    /// Best move (0-based column) in canonical orientation.
    pub col: u8,
    /// Search depth behind the move (127 for solver results).
    pub depth: u8,
    pub ply: u8,
}

/// What the book says about a position, in the position's own orientation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BookMove {
    pub col: usize,
    pub score: BookScore,
    pub depth: u8,
}

#[derive(Clone, Debug)]
pub struct Section {
    pub geo: Geometry,
    /// Sorted by key.
    pub entries: Vec<Entry>,
}

impl Section {
    fn find(&self, key: u64) -> Option<&Entry> {
        self.entries
            .binary_search_by_key(&key, |e| e.key)
            .ok()
            .map(|i| &self.entries[i])
    }
}

/// Canonical key of a position and whether the position is the mirror image
/// of the canonical orientation.
pub fn canonical_key(b: &Board) -> (u64, bool) {
    let h = b.hash();
    let hm = b.mirrored().hash();
    if h <= hm {
        (h, false)
    } else {
        (hm, true)
    }
}

#[derive(Clone, Debug, Default)]
pub struct Book {
    sections: Vec<Section>,
}

static BUILTIN: OnceLock<Arc<Book>> = OnceLock::new();
static BUILTIN_BYTES: &[u8] = include_bytes!("../book/opening.c4b");

impl Book {
    pub fn new() -> Book {
        Book::default()
    }

    /// The book compiled into the binary (`book/opening.c4b`).
    pub fn builtin() -> Arc<Book> {
        BUILTIN
            .get_or_init(|| {
                Arc::new(Book::from_bytes(BUILTIN_BYTES).expect("built-in opening book is valid"))
            })
            .clone()
    }

    pub fn sections(&self) -> &[Section] {
        &self.sections
    }

    pub fn section(&self, geo: Geometry) -> Option<&Section> {
        self.sections.iter().find(|s| s.geo == geo)
    }

    /// Replace this book's section for `geo` with `other`'s (or drop it if
    /// `other` has none), for rebuilding one board size at a time.
    pub fn copy_section(&mut self, other: &Book, geo: Geometry) {
        self.sections.retain(|s| s.geo != geo);
        if let Some(s) = other.section(geo) {
            self.sections.push(s.clone());
            self.sections
                .sort_by_key(|s| (s.geo.rows * s.geo.cols, s.geo.rows));
        }
    }

    pub fn len(&self) -> usize {
        self.sections.iter().map(|s| s.entries.len()).sum()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// The raw entry for a position, if any.
    pub fn entry(&self, b: &Board) -> Option<Entry> {
        let s = self.section(b.geometry())?;
        let (key, _) = canonical_key(b);
        s.find(key).copied()
    }

    /// The book move and score for a position, in its own orientation.
    pub fn probe(&self, b: &Board) -> Option<BookMove> {
        let s = self.section(b.geometry())?;
        if b.is_over() {
            return None;
        }
        let (key, mirrored) = canonical_key(b);
        let e = s.find(key)?;
        let cols = b.geometry().cols;
        let col = if mirrored {
            cols - 1 - e.col as usize
        } else {
            e.col as usize
        };
        if !b.can_play(col) {
            return None;
        }
        Some(BookMove {
            col,
            score: e.score,
            depth: e.depth,
        })
    }

    /// Add or update a position. An existing entry is replaced only by a
    /// proven result or a deeper search, unless `force` is set.
    /// Returns true if the book changed.
    pub fn insert(
        &mut self,
        b: &Board,
        col: usize,
        score: BookScore,
        depth: u32,
        force: bool,
    ) -> bool {
        let geo = b.geometry();
        let (key, mirrored) = canonical_key(b);
        let col = if mirrored { geo.cols - 1 - col } else { col } as u8;
        let entry = Entry {
            key,
            score,
            col,
            depth: depth.min(127) as u8,
            ply: b.plies().min(255) as u8,
        };
        let idx = match self.sections.iter().position(|s| s.geo == geo) {
            Some(i) => i,
            None => {
                self.sections.push(Section {
                    geo,
                    entries: vec![],
                });
                self.sections
                    .sort_by_key(|s| (s.geo.rows * s.geo.cols, s.geo.rows));
                self.sections.iter().position(|s| s.geo == geo).unwrap()
            }
        };
        let entries = &mut self.sections[idx].entries;
        match entries.binary_search_by_key(&key, |e| e.key) {
            Ok(i) => {
                let old = entries[i];
                let better = force
                    || (score.is_proven() && !old.score.is_proven())
                    || (score.is_proven() == old.score.is_proven() && entry.depth > old.depth);
                if better && old != entry {
                    entries[i] = entry;
                    true
                } else {
                    false
                }
            }
            Err(i) => {
                entries.insert(i, entry);
                true
            }
        }
    }

    /// True when the book already has this position at least `depth` deep (or proven).
    pub fn has(&self, b: &Board, depth: u32) -> bool {
        match self.entry(b) {
            Some(e) => e.score.is_proven() || e.depth as u32 >= depth,
            None => false,
        }
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(20 + self.len() * ENTRY_BYTES);
        out.extend_from_slice(MAGIC);
        out.extend_from_slice(&key_fingerprint().to_le_bytes());
        out.extend_from_slice(&(self.sections.len() as u32).to_le_bytes());
        for s in &self.sections {
            out.push(s.geo.rows as u8);
            out.push(s.geo.cols as u8);
            out.extend_from_slice(&(s.entries.len() as u32).to_le_bytes());
            for e in &s.entries {
                let (v, proven) = e.score.encode();
                out.extend_from_slice(&e.key.to_le_bytes());
                out.extend_from_slice(&v.to_le_bytes());
                out.push(e.col);
                out.push(e.depth.min(127) | if proven { PROVEN } else { 0 });
                out.push(e.ply);
            }
        }
        out
    }

    pub fn from_bytes(data: &[u8]) -> Result<Book, String> {
        if data.is_empty() {
            return Ok(Book::new());
        }
        let mut r = Reader { data, pos: 0 };
        if r.take(8)? != MAGIC {
            return Err("not a Connect Four opening book (bad magic)".into());
        }
        let fp = u64::from_le_bytes(r.take(8)?.try_into().unwrap());
        if fp != key_fingerprint() {
            return Err("opening book was built with different Zobrist keys; rebuild it".into());
        }
        let n = r.u32()?;
        let mut sections = Vec::with_capacity(n as usize);
        for _ in 0..n {
            let rows = r.take(1)?[0] as usize;
            let cols = r.take(1)?[0] as usize;
            let geo = Geometry::new(rows, cols)?;
            let count = r.u32()? as usize;
            let mut entries = Vec::with_capacity(count);
            for _ in 0..count {
                let raw = r.take(ENTRY_BYTES)?;
                let key = u64::from_le_bytes(raw[0..8].try_into().unwrap());
                let v = i16::from_le_bytes(raw[8..10].try_into().unwrap());
                let col = raw[10];
                if col as usize >= cols {
                    return Err(format!("book entry with column {col} on a {geo} board"));
                }
                entries.push(Entry {
                    key,
                    score: BookScore::decode(v, raw[11] & PROVEN != 0),
                    col,
                    depth: raw[11] & !PROVEN,
                    ply: raw[12],
                });
            }
            if entries.windows(2).any(|w| w[0].key >= w[1].key) {
                return Err(format!("{geo} section of the book is not sorted"));
            }
            sections.push(Section { geo, entries });
        }
        if r.pos != data.len() {
            return Err("trailing bytes after the opening book".into());
        }
        Ok(Book { sections })
    }

    pub fn load(path: &str) -> Result<Book, String> {
        let data = std::fs::read(path).map_err(|e| format!("cannot read {path}: {e}"))?;
        Book::from_bytes(&data).map_err(|e| format!("{path}: {e}"))
    }

    pub fn save(&self, path: &str) -> Result<(), String> {
        let tmp = format!("{path}.tmp");
        std::fs::write(&tmp, self.to_bytes()).map_err(|e| format!("cannot write {tmp}: {e}"))?;
        std::fs::rename(&tmp, path).map_err(|e| format!("cannot write {path}: {e}"))
    }

    /// For the first player under pie or swap: of every way to place the
    /// remaining opening discs, the one the book scores closest to even
    /// (the opponent will take whichever colour is better). Returns `None`
    /// unless the book has every resulting position.
    ///
    /// The score returned is from Red's point of view.
    pub fn balanced_plan(&self, b: &Board, drops_left: u32) -> Option<(Vec<usize>, BookScore)> {
        self.section(b.geometry())?;
        let mut best: Option<(i32, Vec<usize>, BookScore)> = None;
        let mut stack: Vec<(Vec<usize>, Board)> = vec![(vec![], *b)];
        while let Some((seq, pos)) = stack.pop() {
            if seq.len() as u32 == drops_left {
                let e = self.entry(&pos)?;
                // Score is for the side to move at the end of the opening.
                let red = if pos.side_to_move() == crate::board::Color::Red {
                    e.score
                } else {
                    e.score.flip()
                };
                let key = red.rank().abs();
                let better = match &best {
                    None => true,
                    Some((k, s, _)) => key < *k || (key == *k && seq < *s),
                };
                if better {
                    best = Some((key, seq, red));
                }
                continue;
            }
            for c in pos.legal_moves() {
                if pos.is_winning_move(c) {
                    continue;
                }
                let mut p = pos;
                p.play(c);
                let mut s = seq.clone();
                s.push(c);
                stack.push((s, p));
            }
        }
        best.map(|(_, seq, score)| (seq, score))
    }

    /// The opening the first player would choose from the empty board under `rule`.
    pub fn opening_plan(
        &self,
        geo: Geometry,
        rule: OpeningRule,
    ) -> Option<(Vec<usize>, BookScore)> {
        match rule.opening_drops() {
            0 => None,
            n => self.balanced_plan(&Board::new(geo), n),
        }
    }
}

struct Reader<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], String> {
        if self.pos + n > self.data.len() {
            return Err("opening book is truncated".into());
        }
        let s = &self.data[self.pos..self.pos + n];
        self.pos += n;
        Ok(s)
    }
    fn u32(&mut self) -> Result<u32, String> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into().unwrap()))
    }
}

/// Convert a book score to the engine's score scale at a position with `plies` discs.
pub fn engine_score(score: BookScore, plies: u32) -> i32 {
    match score {
        BookScore::Eval(s) => s,
        BookScore::Draw => 0,
        BookScore::Win(d) => MATE - (plies + d.unwrap_or(500)) as i32,
        BookScore::Loss(d) => -(MATE - (plies + d.unwrap_or(500)) as i32),
    }
}
