//! Bitboard representation for any Connect Four board up to 10 rows x 10 columns.
//!
//! Layout (column-major, the classic Tromp / Pons layout generalised to any size):
//! each column uses `rows + 1` bits, bottom cell first, with one always-empty
//! sentinel bit on top. Bit index of (row, col) is `col * (rows + 1) + row`.
//! A 10x10 board needs 10 * 11 = 110 bits, so every bitboard is a `u128`.
//!
//! With that layout the four line directions are plain shifts:
//! vertical = 1, horizontal = rows + 1, the two diagonals = rows and rows + 2.
//! The sentinel row stops lines from wrapping between columns.

use crate::zobrist;
use std::fmt;

pub const MAX_ROWS: usize = 10;
pub const MAX_COLS: usize = 10;
pub const MIN_SIZE: usize = 4;

/// The two disc colours. Red always drops first, as on BGA.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Color {
    Red = 0,
    Yellow = 1,
}

impl Color {
    #[inline]
    pub fn other(self) -> Color {
        match self {
            Color::Red => Color::Yellow,
            Color::Yellow => Color::Red,
        }
    }
    #[inline]
    pub fn index(self) -> usize {
        self as usize
    }
    pub fn name(self) -> &'static str {
        match self {
            Color::Red => "Red",
            Color::Yellow => "Yellow",
        }
    }
}

/// Board size, written the BGA way: rows x columns ("6x7" is the classic board).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Geometry {
    pub rows: usize,
    pub cols: usize,
}

impl Geometry {
    pub fn new(rows: usize, cols: usize) -> Result<Geometry, String> {
        if !(MIN_SIZE..=MAX_ROWS).contains(&rows) || !(MIN_SIZE..=MAX_COLS).contains(&cols) {
            return Err(format!(
                "board must be between {MIN_SIZE}x{MIN_SIZE} and {MAX_ROWS}x{MAX_COLS}, got {rows}x{cols}"
            ));
        }
        Ok(Geometry { rows, cols })
    }

    /// Parse "RxC", for example "6x7" or "9x9". Rows come first, as on BGA's 6x7.
    pub fn parse(s: &str) -> Result<Geometry, String> {
        let lower = s.to_ascii_lowercase();
        let (r, c) = lower
            .split_once('x')
            .ok_or_else(|| format!("size must look like 6x7 (rows x columns), got {s}"))?;
        let rows = r
            .trim()
            .parse::<usize>()
            .map_err(|e| format!("bad rows in {s}: {e}"))?;
        let cols = c
            .trim()
            .parse::<usize>()
            .map_err(|e| format!("bad columns in {s}: {e}"))?;
        Geometry::new(rows, cols)
    }

    /// The five sizes Board Game Arena offers (rows x columns).
    pub fn bga_sizes() -> [Geometry; 5] {
        [
            Geometry { rows: 6, cols: 7 },
            Geometry { rows: 8, cols: 9 },
            Geometry { rows: 9, cols: 8 },
            Geometry { rows: 9, cols: 9 },
            Geometry { rows: 10, cols: 10 },
        ]
    }

    pub fn classic() -> Geometry {
        Geometry { rows: 6, cols: 7 }
    }

    #[inline]
    pub fn stride(&self) -> u32 {
        (self.rows + 1) as u32
    }
    #[inline]
    pub fn cells(&self) -> usize {
        self.rows * self.cols
    }
    #[inline]
    pub fn bit_index(&self, row: usize, col: usize) -> usize {
        col * (self.rows + 1) + row
    }
    #[inline]
    pub fn bit(&self, row: usize, col: usize) -> u128 {
        1u128 << self.bit_index(row, col)
    }
    #[inline]
    pub fn bottom_mask(&self) -> u128 {
        let mut m = 0u128;
        for c in 0..self.cols {
            m |= self.bit(0, c);
        }
        m
    }
    #[inline]
    pub fn column_mask(&self, col: usize) -> u128 {
        ((1u128 << self.rows) - 1) << (col * (self.rows + 1))
    }
    #[inline]
    pub fn top_bit(&self, col: usize) -> u128 {
        self.bit(self.rows - 1, col)
    }
    pub fn full_mask(&self) -> u128 {
        let mut m = 0u128;
        for c in 0..self.cols {
            m |= self.column_mask(c);
        }
        m
    }
    /// Column of a bit index.
    #[inline]
    pub fn col_of(&self, bit_index: usize) -> usize {
        bit_index / (self.rows + 1)
    }
    /// Row of a bit index.
    #[inline]
    pub fn row_of(&self, bit_index: usize) -> usize {
        bit_index % (self.rows + 1)
    }
}

impl fmt::Display for Geometry {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}x{}", self.rows, self.cols)
    }
}

/// True when `p` holds four in a row in any direction.
#[inline]
pub fn has_four(p: u128, stride: u32) -> bool {
    for s in [1, stride, stride - 1, stride + 1] {
        let m = p & (p >> s);
        if m & (m >> (2 * s)) != 0 {
            return true;
        }
    }
    false
}

/// Empty cells that would complete four in a row for the stones `p`.
/// `mask` is every occupied cell, `full` every cell on the board.
#[inline]
pub fn winning_cells(p: u128, mask: u128, full: u128, stride: u32) -> u128 {
    // Vertical: only upward is possible.
    let mut r = (p << 1) & (p << 2) & (p << 3);
    for s in [stride, stride - 1, stride + 1] {
        let mut t = (p << s) & (p << (2 * s));
        r |= t & (p << (3 * s));
        r |= t & (p >> s);
        t = (p >> s) & (p >> (2 * s));
        r |= t & (p << s);
        r |= t & (p >> (3 * s));
    }
    r & (full ^ mask)
}

/// A Connect Four position. Small and `Copy`, so search uses copy-make.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Board {
    geo: Geometry,
    bottom: u128,
    full: u128,
    stones: [u128; 2],
    mask: u128,
    plies: u32,
    hash: u64,
}

impl Board {
    pub fn new(geo: Geometry) -> Board {
        Board {
            geo,
            bottom: geo.bottom_mask(),
            full: geo.full_mask(),
            stones: [0, 0],
            mask: 0,
            plies: 0,
            hash: 0,
        }
    }

    /// Build a position from 0-based columns played alternately from Red.
    pub fn from_moves(geo: Geometry, moves: &[usize]) -> Result<Board, String> {
        let mut b = Board::new(geo);
        for (i, &c) in moves.iter().enumerate() {
            if b.winner().is_some() {
                return Err(format!(
                    "move {} played after the game was already won",
                    i + 1
                ));
            }
            b.play_checked(c)
                .map_err(|e| format!("move {}: {e}", i + 1))?;
        }
        Ok(b)
    }

    /// Build a position from the two colours' discs, checking that it could
    /// arise in play (discs stacked from the bottom, Red never behind and at
    /// most one disc ahead).
    pub fn from_stones(geo: Geometry, red: u128, yellow: u128) -> Result<Board, String> {
        let mut b = Board::new(geo);
        let mask = red | yellow;
        if red & yellow != 0 {
            return Err("a cell holds both colours".into());
        }
        if mask & !geo.full_mask() != 0 {
            return Err("discs off the board".into());
        }
        for c in 0..geo.cols {
            let col = mask & geo.column_mask(c);
            let low = geo.bit(0, c);
            if (col + low) & col != 0 {
                return Err(format!("column {} has a gap", c + 1));
            }
        }
        let (r, y) = (red.count_ones(), yellow.count_ones());
        if r != y && r != y + 1 {
            return Err(format!("{r} red and {y} yellow discs"));
        }
        for (side, bits) in [(0, red), (1, yellow)] {
            let mut x = bits;
            while x != 0 {
                b.hash ^= zobrist::key(side, x.trailing_zeros() as usize);
                x &= x - 1;
            }
        }
        b.stones = [red, yellow];
        b.mask = mask;
        b.plies = r + y;
        Ok(b)
    }

    #[inline]
    pub fn geometry(&self) -> Geometry {
        self.geo
    }
    #[inline]
    pub fn plies(&self) -> u32 {
        self.plies
    }
    #[inline]
    pub fn hash(&self) -> u64 {
        self.hash
    }
    #[inline]
    pub fn mask(&self) -> u128 {
        self.mask
    }
    #[inline]
    pub fn full(&self) -> u128 {
        self.full
    }
    #[inline]
    pub fn bottom(&self) -> u128 {
        self.bottom
    }
    #[inline]
    pub fn stride(&self) -> u32 {
        self.geo.stride()
    }
    #[inline]
    pub fn stones(&self, c: Color) -> u128 {
        self.stones[c.index()]
    }
    #[inline]
    pub fn side_to_move(&self) -> Color {
        if self.plies.is_multiple_of(2) {
            Color::Red
        } else {
            Color::Yellow
        }
    }
    #[inline]
    pub fn is_full(&self) -> bool {
        self.mask == self.full
    }
    #[inline]
    pub fn can_play(&self, col: usize) -> bool {
        col < self.geo.cols && self.mask & self.geo.top_bit(col) == 0
    }
    /// Cells where the next disc of each non-full column would land.
    #[inline]
    pub fn playable_cells(&self) -> u128 {
        (self.mask + self.bottom) & self.full
    }
    /// The cell a disc dropped in `col` would occupy (0 if the column is full).
    #[inline]
    pub fn drop_cell(&self, col: usize) -> u128 {
        self.playable_cells() & self.geo.column_mask(col)
    }
    pub fn legal_moves(&self) -> Vec<usize> {
        (0..self.geo.cols).filter(|&c| self.can_play(c)).collect()
    }
    /// Height (number of discs) of a column.
    pub fn height(&self, col: usize) -> usize {
        (self.mask & self.geo.column_mask(col)).count_ones() as usize
    }

    /// Drop a disc for the side to move. Panics in debug builds if illegal.
    #[inline]
    pub fn play(&mut self, col: usize) {
        debug_assert!(self.can_play(col));
        let cell = self.drop_cell(col);
        self.play_cell(cell);
    }

    /// Place the side to move's disc on `cell` (a single playable bit).
    #[inline]
    pub fn play_cell(&mut self, cell: u128) {
        let side = self.side_to_move().index();
        self.stones[side] |= cell;
        self.mask |= cell;
        self.hash ^= zobrist::key(side, cell.trailing_zeros() as usize);
        self.plies += 1;
    }

    pub fn play_checked(&mut self, col: usize) -> Result<(), String> {
        if col >= self.geo.cols {
            return Err(format!("column {} is off the board", col + 1));
        }
        if !self.can_play(col) {
            return Err(format!("column {} is full", col + 1));
        }
        self.play(col);
        Ok(())
    }

    #[inline]
    pub fn has_won(&self, c: Color) -> bool {
        has_four(self.stones[c.index()], self.stride())
    }

    pub fn winner(&self) -> Option<Color> {
        if self.has_won(Color::Red) {
            Some(Color::Red)
        } else if self.has_won(Color::Yellow) {
            Some(Color::Yellow)
        } else {
            None
        }
    }

    pub fn is_over(&self) -> bool {
        self.winner().is_some() || self.is_full()
    }

    /// Empty cells that would win for `c` if `c` could place a disc there.
    #[inline]
    pub fn threats(&self, c: Color) -> u128 {
        winning_cells(self.stones[c.index()], self.mask, self.full, self.stride())
    }

    /// True if the side to move wins by dropping in `col`.
    #[inline]
    pub fn is_winning_move(&self, col: usize) -> bool {
        self.threats(self.side_to_move()) & self.drop_cell(col) != 0
    }

    pub fn cell(&self, row: usize, col: usize) -> Option<Color> {
        let b = self.geo.bit(row, col);
        if self.stones[0] & b != 0 {
            Some(Color::Red)
        } else if self.stones[1] & b != 0 {
            Some(Color::Yellow)
        } else {
            None
        }
    }

    /// The left-right mirror image of this position.
    pub fn mirrored(&self) -> Board {
        let g = self.geo;
        let mut b = *self;
        b.stones = [0, 0];
        b.mask = 0;
        b.hash = 0;
        for c in 0..g.cols {
            let shift_from = c * (g.rows + 1);
            let shift_to = (g.cols - 1 - c) * (g.rows + 1);
            for s in 0..2 {
                let col_bits = (self.stones[s] & g.column_mask(c)) >> shift_from;
                b.stones[s] |= col_bits << shift_to;
            }
        }
        b.mask = b.stones[0] | b.stones[1];
        for s in 0..2 {
            let mut bits = b.stones[s];
            while bits != 0 {
                let i = bits.trailing_zeros() as usize;
                b.hash ^= zobrist::key(s, i);
                bits &= bits - 1;
            }
        }
        b
    }

    /// Hash that is the same for a position and its mirror image.
    pub fn symmetric_hash(&self) -> u64 {
        self.hash.min(self.mirrored().hash)
    }
}

impl fmt::Debug for Board {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{self}")
    }
}

impl fmt::Display for Board {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let g = self.geo;
        for row in (0..g.rows).rev() {
            write!(f, "|")?;
            for col in 0..g.cols {
                let ch = match self.cell(row, col) {
                    Some(Color::Red) => 'X',
                    Some(Color::Yellow) => 'O',
                    None => '.',
                };
                write!(f, " {ch}")?;
            }
            writeln!(f, " |")?;
        }
        write!(f, " ")?;
        for col in 0..g.cols {
            write!(f, "{:>2}", col + 1)?;
        }
        writeln!(f)?;
        Ok(())
    }
}

/// Parse a move list. With commas or spaces each token is a 1-based column
/// ("4,4,5,10"); without them each digit is one column ("4455"), which only
/// works up to 9 columns. Returns 0-based columns.
pub fn parse_moves(s: &str) -> Result<Vec<usize>, String> {
    let s = s.trim();
    if s.is_empty() {
        return Ok(vec![]);
    }
    let tokens: Vec<&str> = if s.contains(',') || s.contains(' ') {
        s.split(|c: char| c == ',' || c.is_whitespace())
            .filter(|t| !t.is_empty())
            .collect()
    } else {
        s.char_indices().map(|(i, _)| &s[i..i + 1]).collect()
    };
    tokens
        .iter()
        .map(|t| {
            let n: usize = t.parse().map_err(|_| format!("bad column '{t}'"))?;
            if n == 0 {
                return Err("columns are numbered from 1".to_string());
            }
            Ok(n - 1)
        })
        .collect()
}
