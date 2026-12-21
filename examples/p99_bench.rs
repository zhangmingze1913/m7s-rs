// A/B microbenchmark for the latency p99 algorithm (old: alloc + full sort;
// new: thread-local scratch + select_nth_unstable). Same synthetic samples,
// same process, 8000 streams per round, 5 rounds best; asserts equal result.
use std::time::Instant;

fn old_p99(samples: &[u32]) -> u64 {
    let mut sorted: Vec<u32> = samples.iter().copied().filter(|v| *v > 0).collect();
    if sorted.is_empty() {
        return 0;
    }
    sorted.sort_unstable();
    let idx = (sorted.len() * 99 / 100).min(sorted.len() - 1);
    sorted[idx] as u64
}

fn new_p99(samples: &[u32], scratch: &mut Vec<u32>) -> u64 {
    scratch.clear();
    scratch.extend(samples.iter().copied().filter(|v| *v > 0));
    if scratch.is_empty() {
        return 0;
    }
    let idx = (scratch.len() * 99 / 100).min(scratch.len() - 1);
    let (_, v, _) = scratch.select_nth_unstable(idx);
    *v as u64
}

fn main() {
    let streams = 8000usize;
    let rounds = 5usize;
    for &samples_n in &[2usize, 64, 256, 1024, 4096] {
        let data: Vec<Vec<u32>> = (0..streams)
            .map(|s| {
                (0..samples_n)
                    .map(|i| (((i * 7919 + s * 104_729) % 100_000) as u32).saturating_add(1))
                    .collect()
            })
            .collect();
        let mut best_old = f64::MAX;
        let mut best_new = f64::MAX;
        let mut result_old = 0u64;
        let mut result_new = 0u64;
        for r in 0..rounds {
            let t = Instant::now();
            result_old = data.iter().map(|s| old_p99(s)).sum();
            best_old = best_old.min(t.elapsed().as_secs_f64() * 1000.0);
            let mut scratch = Vec::with_capacity(samples_n);
            let t = Instant::now();
            result_new = data.iter().map(|s| new_p99(s, &mut scratch)).sum();
            best_new = best_new.min(t.elapsed().as_secs_f64() * 1000.0);
            if r == 0 {
                assert_eq!(result_old, result_new);
            }
        }
        assert_eq!(result_old, result_new);
        println!(
            "samples_per_stream={samples_n:4} streams={streams} old_sort_best_ms={best_old:.2} new_select_best_ms={best_new:.2} delta={:+.1}%",
            (best_new - best_old) / best_old * 100.0
        );
    }
}
