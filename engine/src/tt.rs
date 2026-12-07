//! Transposition table keyed by the Zobrist hash.
//!
//! Each slot is two 64-bit words, the packed entry and the key XORed with it,
//! read and written with relaxed atomics. That lets several search threads
//! share one table (lazy SMP, [`crate::search::SearchOptions::threads`])
//! without locks: a slot torn by two threads writing at once fails the key
//! check and reads as empty. With one thread it behaves exactly like a plain
//! table.

use std::sync::atomic::{AtomicBool, AtomicU64, AtomicU8, Ordering::Relaxed};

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

impl Entry {
    /// Score in bits 0-31, depth 32-39, best move 40-47, age 48-55, bound 56-57.
    fn pack(&self) -> u64 {
        let bound = match self.bound {
            Bound::Exact => 0u64,
            Bound::Lower => 1,
            Bound::Upper => 2,
        };
        (self.score as u32 as u64)
            | (self.depth as u64) << 32
            | (self.best as u64) << 40
            | (self.age as u64) << 48
            | bound << 56
    }

    fn unpack(key: u64, data: u64) -> Entry {
        Entry {
            key,
            score: data as u32 as i32,
            depth: (data >> 32) as u8,
            best: (data >> 40) as u8,
            age: (data >> 48) as u8,
            bound: match (data >> 56) & 3 {
                0 => Bound::Exact,
                1 => Bound::Lower,
                _ => Bound::Upper,
            },
        }
    }
}

struct Slot {
    /// The key XORed with `data`; both words zero for an empty slot.
    check: AtomicU64,
    data: AtomicU64,
}

impl Slot {
    #[inline]
    fn load(&self) -> Entry {
        let data = self.data.load(Relaxed);
        let key = self.check.load(Relaxed) ^ data;
        if key == 0 {
            return Entry::unpack(0, EMPTY_DATA);
        }
        Entry::unpack(key, data)
    }

    #[inline]
    fn save(&self, e: &Entry) {
        let data = e.pack();
        self.data.store(data, Relaxed);
        self.check.store(e.key ^ data, Relaxed);
    }

    fn clear(&self) {
        self.data.store(0, Relaxed);
        self.check.store(0, Relaxed);
    }
}

/// What an empty slot reads as: no key, upper bound, no move, depth 0, age 0.
const EMPTY_DATA: u64 = (NO_MOVE as u64) << 40 | 2u64 << 56;

pub struct TranspositionTable {
    entries: Vec<Slot>,
    mask: usize,
    age: AtomicU8,
    /// Two entries per bucket: one kept for the deepest result, one always
    /// replaced. Off, every key has a single slot (the original table).
    two_way: AtomicBool,
}

impl TranspositionTable {
    /// A table using roughly `megabytes` of memory (rounded down to a power of two of entries).
    pub fn new(megabytes: usize) -> TranspositionTable {
        let bytes = megabytes.max(1) * 1024 * 1024;
        let want = bytes / std::mem::size_of::<Slot>();
        let mut n = 1usize;
        while n * 2 <= want {
            n *= 2;
        }
        TranspositionTable {
            entries: (0..n)
                .map(|_| Slot {
                    check: AtomicU64::new(0),
                    data: AtomicU64::new(0),
                })
                .collect(),
            mask: n - 1,
            age: AtomicU8::new(0),
            two_way: AtomicBool::new(false),
        }
    }

    /// Use buckets of two entries (see [`TranspositionTable`]). Clears the table.
    pub fn set_two_way(&self, on: bool) {
        if self.two_way.load(Relaxed) != on {
            self.two_way.store(on, Relaxed);
            self.clear();
        }
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn clear(&self) {
        self.entries.iter().for_each(Slot::clear);
        self.age.store(0, Relaxed);
    }

    /// Mark the start of a new search, so stale entries get replaced first.
    pub fn new_search(&self) {
        self.age
            .store(self.age.load(Relaxed).wrapping_add(1), Relaxed);
    }

    #[inline]
    pub fn probe(&self, key: u64) -> Option<Entry> {
        if key == 0 {
            return None;
        }
        if self.two_way.load(Relaxed) {
            let i = (key as usize) & self.mask & !1;
            let (a, b) = (self.entries[i].load(), self.entries[i + 1].load());
            return if a.key == key {
                Some(a)
            } else if b.key == key {
                Some(b)
            } else {
                None
            };
        }
        let e = self.entries[(key as usize) & self.mask].load();
        if e.key == key {
            Some(e)
        } else {
            None
        }
    }

    #[inline]
    pub fn store(&self, key: u64, score: i32, depth: u32, bound: Bound, best: Option<usize>) {
        if self.two_way.load(Relaxed) {
            self.store_two_way(key, score, depth, bound, best);
            return;
        }
        let cell = &self.entries[(key as usize) & self.mask];
        let slot = cell.load();
        let age = self.age.load(Relaxed);
        let depth = depth.min(255) as u8;
        let replace = slot.key == key || slot.age != age || depth >= slot.depth || slot.key == 0;
        if !replace {
            return;
        }
        let best = match best {
            Some(m) => m as u8,
            None if slot.key == key => slot.best,
            None => NO_MOVE,
        };
        cell.save(&Entry {
            key,
            score,
            depth,
            bound,
            best,
            age,
        });
    }

    /// Bucket of two: the first slot keeps the deepest result of the current
    /// search, the second takes whatever the first turns away.
    fn store_two_way(&self, key: u64, score: i32, depth: u32, bound: Bound, best: Option<usize>) {
        let i = (key as usize) & self.mask & !1;
        let depth = depth.min(255) as u8;
        let age = self.age.load(Relaxed);
        let (first, second) = (self.entries[i].load(), self.entries[i + 1].load());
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
                self.entries[i + 1].save(&first);
            }
            self.entries[i].save(&entry);
        } else {
            self.entries[i + 1].save(&entry);
        }
    }

    /// Share of slots used by the current search, in per mille (like UCI hashfull).
    pub fn hashfull(&self) -> usize {
        let sample = self.entries.len().min(1000);
        let age = self.age.load(Relaxed);
        self.entries[..sample]
            .iter()
            .map(Slot::load)
            .filter(|e| e.key != 0 && e.age == age)
            .count()
            * 1000
            / sample
    }
}
