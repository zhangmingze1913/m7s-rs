//! Atomic port bitmap for GB28181 media port allocation.

use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};

pub struct PortBitmap {
    base: u16,
    size: u16,
    words: Vec<AtomicU64>,
    cursor: AtomicU32,
}

impl PortBitmap {
    pub fn new(base: u16, size: u16) -> Self {
        let words = (size as u32).div_ceil(64) as usize;
        Self {
            base,
            size,
            words: (0..words).map(|_| AtomicU64::new(0)).collect(),
            cursor: AtomicU32::new(0),
        }
    }

    pub fn parse(range: &str) -> Option<Self> {
        let (a, b) = range.split_once('-')?;
        let base: u16 = a.trim().parse().ok()?;
        let end: u16 = b.trim().parse().ok()?;
        if end < base {
            return None;
        }
        Some(Self::new(base, end - base + 1))
    }

    pub fn allocate(&self) -> Option<u16> {
        if self.size == 0 || self.words.is_empty() {
            return None;
        }
        let words = self.words.len();
        let start = self.cursor.load(Ordering::Relaxed) as usize % words;
        for i in 0..words {
            let widx = (start + i) % words;
            loop {
                let old = self.words[widx].load(Ordering::Acquire);
                let free = !old;
                if free == 0 {
                    break;
                }
                let pick = free & free.wrapping_neg();
                if self.words[widx]
                    .compare_exchange(old, old | pick, Ordering::AcqRel, Ordering::Acquire)
                    .is_err()
                {
                    continue;
                }
                let bit = pick.trailing_zeros() as u64;
                let idx = widx as u64 * 64 + bit;
                if idx >= self.size as u64 {
                    self.words[widx].fetch_and(!pick, Ordering::AcqRel);
                    break;
                }
                self.cursor.store(widx as u32, Ordering::Relaxed);
                return Some(self.base + idx as u16);
            }
        }
        None
    }

    pub fn release(&self, port: u16) -> bool {
        if port < self.base {
            return false;
        }
        let idx = (port - self.base) as u64;
        if idx >= self.size as u64 {
            return false;
        }
        let widx = (idx / 64) as usize;
        let mask = 1u64 << (idx % 64);
        let old = self.words[widx].fetch_and(!mask, Ordering::AcqRel);
        old & mask != 0
    }

    pub fn available(&self) -> usize {
        let used: u32 = self
            .words
            .iter()
            .map(|w| w.load(Ordering::Relaxed).count_ones())
            .sum();
        self.size as usize - used as usize
    }

    pub fn used(&self) -> usize {
        self.size as usize - self.available()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allocates_unique_and_releases() {
        let pb = PortBitmap::new(30000, 4);
        let a = pb.allocate().unwrap();
        let b = pb.allocate().unwrap();
        let c = pb.allocate().unwrap();
        let d = pb.allocate().unwrap();
        assert_eq!([a, b, c, d], [30000, 30001, 30002, 30003]);
        assert!(pb.allocate().is_none());
        assert!(pb.release(b));
        assert!(!pb.release(b));
        assert_eq!(pb.allocate(), Some(30001));
        assert_eq!(pb.used(), 4);
    }

    #[test]
    fn parses_range() {
        assert_eq!(PortBitmap::parse("30000-30100").unwrap().available(), 101);
        assert!(PortBitmap::parse("30100-30000").is_none());
        assert!(PortBitmap::parse("bad").is_none());
    }
}
