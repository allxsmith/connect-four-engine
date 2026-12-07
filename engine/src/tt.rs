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
    /// Two entries per bucket: one kept for the deepest result, one always
    /// replaced. Off, every key has a single slot (the original table).
    two_way: bool,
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
            two_way: false,
        }
    }

    /// Use buckets of two entries (see [`TranspositionTable`]). Clears the table.
    pub fn set_two_way(&mut self, on: bool) {
        if self.two_way != on {
            self.two_way = on;
            self.clear();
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
        if key == 0 {
            return None;
        }
        if self.two_way {
            let i = (key as usize) & self.mask & !1;
            let (a, b) = (self.entries[i], self.entries[i + 1]);
            return if a.key == key {
                Some(a)
            } else if b.key == key {
                Some(b)
            } else {
                None
            };
        }
        let e = self.entries[(key as usize) & self.mask];
        if e.key == key {
            Some(e)
        } else {
            None
        }
    }

    #[inline]
    pub fn store(&mut self, key: u64, score: i32, depth: u32, bound: Bound, best: Option<usize>) {
        if self.two_way {
            self.store_two_way(key, score, depth, bound, best);
            return;
        }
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

    /// Bucket of two: the first slot keeps the deepest result of the current
    /// search, the second takes whatever the first turns away.
    fn store_two_way(
        &mut self,
        key: u64,
        score: i32,
        depth: u32,
        bound: Bound,
        best: Option<usize>,
    ) {
        let i = (key as usize) & self.mask & !1;
        let depth = depth.min(255) as u8;
        let age = self.age;
        let (first, second) = (self.entries[i], self.entries[i + 1]);
        let old_best = if first.key == key {
            first.best
        } else if second.key == key {
            second.best
        } else {
            NO_MOVE
        };
        let entry = Entry {
            key,
            score,
            depth,
            bound,
            best: best.map_or(old_best, |m| m as u8),
            age,
        };
        if first.key == key || first.key == 0 || first.age != age || depth >= first.depth {
            // Deep slot. The entry it held, if another position's, moves
            // down to the second slot.
            if first.key != key && first.key != 0 {
                self.entries[i + 1] = first;
            }
            self.entries[i] = entry;
        } else {
            self.entries[i + 1] = entry;
        }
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
