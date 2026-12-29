//! Tick-time statistics. A single average hides exactly the ticks that players notice, so every
//! performance claim in this project is reported as a distribution.

/// A tick-time distribution in milliseconds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Percentiles {
    pub count: usize,
    pub p50: u64,
    pub p95: u64,
    pub p99: u64,
    pub max: u64,
}

/// Nearest-rank percentiles over a sample. Returns `None` for an empty sample rather than a
/// comforting zero.
#[must_use]
pub fn percentiles(samples: &[u64]) -> Option<Percentiles> {
    if samples.is_empty() {
        return None;
    }
    let mut sorted = samples.to_vec();
    sorted.sort_unstable();
    let rank = |p: usize| {
        let n = sorted.len();
        let index = (p * n).div_ceil(100).max(1) - 1;
        sorted[index.min(n - 1)]
    };
    Some(Percentiles {
        count: sorted.len(),
        p50: rank(50),
        p95: rank(95),
        p99: rank(99),
        max: *sorted.last().expect("non-empty"),
    })
}
