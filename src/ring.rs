//! Lock-free SPMC ring buffer with `Arc` frames.
//!
//! One writer appends frames; any number of readers hold independent cursors
//! and clone `Arc`s without copying frame data. Old frames are overwritten.
//!
//! Each slot uses `ArcSwapOption` for safe concurrent Arc replacement and an
//! `AtomicU64` sequence for publication/order.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};

use arc_swap::ArcSwapOption;

struct Slot<T> {
    seq: AtomicU64,
    data: ArcSwapOption<T>,
}

pub struct RingBuffer<T> {
    slots: OnceLock<Box<[Slot<T>]>>,
    mask: usize,
    write: AtomicU64,
    dropped: AtomicU64,
}

pub struct RingReader<T> {
    ring: Arc<RingBuffer<T>>,
    cursor: u64,
}

impl<T: Send + Sync + 'static> RingBuffer<T> {
    pub fn new(capacity: usize) -> Arc<Self> {
        let capacity = capacity.max(2).next_power_of_two();
        // Slots are allocated on the first push. Idle/never-published streams
        // (common in directories and debug endpoints) keep only this header.
        Arc::new(Self {
            slots: OnceLock::new(),
            mask: capacity - 1,
            write: AtomicU64::new(0),
            dropped: AtomicU64::new(0),
        })
    }

    fn ensure_slots(&self) -> &[Slot<T>] {
        self.slots.get_or_init(|| {
            (0..self.mask + 1)
                .map(|_| Slot {
                    seq: AtomicU64::new(0),
                    data: ArcSwapOption::empty(),
                })
                .collect::<Vec<_>>()
                .into_boxed_slice()
        })
    }

    pub fn capacity(&self) -> usize {
        self.mask + 1
    }

    pub fn write_pos(&self) -> u64 {
        self.write.load(Ordering::Acquire)
    }

    pub fn dropped(&self) -> u64 {
        self.dropped.load(Ordering::Relaxed)
    }

    /// Number of frames currently retained (bounded by capacity).
    pub fn len(&self) -> usize {
        if self.slots.get().is_none() {
            return 0;
        }
        self.write
            .load(Ordering::Acquire)
            .min(self.capacity() as u64) as usize
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// reader. Slots that are overwritten concurrently are skipped, so the
    /// result may be slightly shorter than `limit` while the writer is active.
    pub fn snapshot(&self, limit: usize) -> Vec<Arc<T>> {
        let Some(slots) = self.slots.get() else {
            return Vec::new();
        };
        let write = self.write.load(Ordering::Acquire);
        let cap = self.capacity() as u64;
        let want = (limit as u64).min(cap);
        if want == 0 || write == 0 {
            return Vec::new();
        }
        let mut out = Vec::with_capacity(want as usize);
        let first = write.saturating_sub(want) + 1;
        let oldest = write.saturating_sub(cap);
        for pos in first..=write {
            if pos <= oldest {
                continue;
            }
            let slot = &slots[(pos as usize) & self.mask];
            if slot.seq.load(Ordering::Acquire) != pos {
                continue;
            }
            if let Some(data) = slot.data.load_full() {
                out.push(data);
            }
        }
        out
    }

    /// Visit the most recent retained frames without allocating or cloning
    /// `Arc`s. Used by hot-path checks (e.g. HTTP-FLV cached video/keyframe
    /// flags) that previously cloned the whole GOP snapshot per viewer.
    pub fn for_each_recent<F: FnMut(&T)>(&self, limit: usize, mut f: F) {
        let Some(slots) = self.slots.get() else {
            return;
        };
        let write = self.write.load(Ordering::Acquire);
        let cap = self.capacity() as u64;
        let want = (limit as u64).min(cap);
        if want == 0 || write == 0 {
            return;
        }
        let first = write.saturating_sub(want) + 1;
        let oldest = write.saturating_sub(cap);
        for pos in first..=write {
            if pos <= oldest {
                continue;
            }
            let slot = &slots[(pos as usize) & self.mask];
            if slot.seq.load(Ordering::Acquire) != pos {
                continue;
            }
            if let Some(data) = &*slot.data.load() {
                f(data);
            }
        }
    }

    /// Append one frame. Never blocks readers; overwrites the oldest slot.
    pub fn push(&self, frame: Arc<T>) {
        let slots = self.ensure_slots();
        let pos = self.write.fetch_add(1, Ordering::AcqRel) + 1;
        let slot = &slots[(pos as usize) & self.mask];
        slot.data.store(Some(frame));
        slot.seq.store(pos, Ordering::Release);
        if pos > self.capacity() as u64 {
            self.dropped.fetch_add(1, Ordering::Relaxed);
        }
    }

    /// Register a reader starting at the oldest still-reachable frame.
    pub fn subscribe(self: &Arc<Self>) -> RingReader<T> {
        let write = self.write.load(Ordering::Acquire);
        let start = write.saturating_sub(self.capacity() as u64);
        RingReader {
            ring: self.clone(),
            cursor: start,
        }
    }

    /// Register a reader starting at the current write position (live only).
    pub fn subscribe_latest(self: &Arc<Self>) -> RingReader<T> {
        RingReader {
            ring: self.clone(),
            cursor: self.write.load(Ordering::Acquire),
        }
    }

    fn try_read(&self, cursor: &mut u64) -> Option<Arc<T>> {
        let write = self.write.load(Ordering::Acquire);
        if *cursor >= write {
            return None;
        }
        let cap = self.capacity() as u64;
        if write - *cursor > cap {
            *cursor = write - cap;
        }
        let pos = *cursor + 1;
        let slots = self.slots.get()?;
        let slot = &slots[(pos as usize) & self.mask];
        if slot.seq.load(Ordering::Acquire) != pos {
            return None;
        }
        let data = slot.data.load_full()?;
        *cursor = pos;
        Some(data)
    }
}

impl<T: Send + Sync + 'static> RingReader<T> {
    /// Non-blocking read.
    pub fn try_next(&mut self) -> Option<Arc<T>> {
        self.ring.try_read(&mut self.cursor)
    }

    /// Block briefly until a frame is available or the writer stalls.
    pub fn read(&mut self) -> Option<Arc<T>> {
        for _ in 0..10_000 {
            if let Some(frame) = self.try_next() {
                return Some(frame);
            }
            std::hint::spin_loop();
        }
        None
    }

    pub fn cursor(&self) -> u64 {
        self.cursor
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn write_read() {
        let ring = RingBuffer::new(4);
        let mut reader = ring.subscribe();
        ring.push(Arc::new(1u64));
        ring.push(Arc::new(2u64));
        assert_eq!(*reader.try_next().unwrap(), 1);
        assert_eq!(*reader.try_next().unwrap(), 2);
        assert!(reader.try_next().is_none());
    }

    #[test]
    fn overwrite_oldest() {
        let ring = RingBuffer::new(4);
        let mut reader = ring.subscribe();
        for i in 0..10u64 {
            ring.push(Arc::new(i));
        }
        assert_eq!(*reader.try_next().unwrap(), 6);
        assert_eq!(*reader.try_next().unwrap(), 7);
        assert_eq!(*reader.try_next().unwrap(), 8);
        assert_eq!(*reader.try_next().unwrap(), 9);
        assert!(reader.try_next().is_none());
        assert_eq!(ring.dropped(), 6);
    }

    #[test]
    fn multiple_readers() {
        let ring = RingBuffer::new(8);
        let mut a = ring.subscribe();
        let mut b = ring.subscribe();
        ring.push(Arc::new("x"));
        assert_eq!(*a.try_next().unwrap(), "x");
        assert_eq!(*b.try_next().unwrap(), "x");
    }

    #[test]
    fn concurrent_arc_sharing() {
        let ring = RingBuffer::new(1024);
        let mut reader = ring.subscribe();
        let handle = {
            let ring = ring.clone();
            std::thread::spawn(move || {
                for i in 0..100_000u64 {
                    ring.push(Arc::new(i));
                }
            })
        };
        handle.join().unwrap();
        let mut count = 0;
        while reader.try_next().is_some() {
            count += 1;
        }
        assert!(count > 0);
    }
}
