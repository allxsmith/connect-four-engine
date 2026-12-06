//! Transposition table keyed by the Zobrist hash.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bound {
    Exact,
    Lower,
    Upper,
}

#[derive(Clone, Copy, Debug)]
pub struct Entry {
    pub key: u64,
    pub score: i32,
    pub depth: u8,
    pub bound: Bound,
    pub best: u8,
    pub age: u8,
}

pub const NO_MOVE: u8 = u8::MAX;

const EMPTY: Entry = Entry {
    key: 0,
    score: 0,
    depth: 0,
    bound: Bound::Upper,
    best: NO_MOVE,
    age: 0,
};

pub struct TranspositionTable {
    entries: Vec<Entry>,
    mask: usize,
    age: u8,
}

impl TranspositionTable {
    /// A table using roughly `megabytes` of memory (rounded down to a power of two of entries).
    pub fn new(megabytes: usize) -> TranspositionTable {
        let bytes = megabytes.max(1) * 1024 * 1024;
        let want = bytes / std::mem::size_of::<Entry>();
        let mut n = 1usize;
        while n * 2 <= want {
            n *= 2;
        }
        TranspositionTable {
            entries: vec![EMPTY; n],
            mask: n - 1,
            age: 0,
        }
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn clear(&mut self) {
        self.entries.iter_mut().for_each(|e| *e = EMPTY);
        self.age = 0;
    }

    /// Mark the start of a new search, so stale entries get replaced first.
    pub fn new_search(&mut self) {
        self.age = self.age.wrapping_add(1);
    }

    #[inline]
    pub fn probe(&self, key: u64) -> Option<Entry> {
        let e = self.entries[(key as usize) & self.mask];
        if e.key == key && key != 0 {
            Some(e)
        } else {
            None
        }
    }

    #[inline]
    pub fn store(&mut self, key: u64, score: i32, depth: u32, bound: Bound, best: Option<usize>) {
        let slot = &mut self.entries[(key as usize) & self.mask];
        let depth = depth.min(255) as u8;
        let replace =
            slot.key == key || slot.age != self.age || depth >= slot.depth || slot.key == 0;
        if !replace {
            return;
        }
        let best = match best {
            Some(m) => m as u8,
            None if slot.key == key => slot.best,
            None => NO_MOVE,
        };
        *slot = Entry {
            key,
            score,
            depth,
            bound,
            best,
            age: self.age,
        };
    }

    /// Share of slots used by the current search, in per mille (like UCI hashfull).
    pub fn hashfull(&self) -> usize {
        let sample = self.entries.len().min(1000);
        self.entries[..sample]
            .iter()
            .filter(|e| e.key != 0 && e.age == self.age)
            .count()
            * 1000
            / sample
    }
}
