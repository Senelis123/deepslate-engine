//! Fixed-timestep clock.

/// One tick, in nanoseconds: 20 ticks per second.
pub const TICK_NANOS: u64 = 50_000_000;

/// How the clock behaves when the server falls behind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TickClockConfig {
    /// The most ticks run back to back after a stall. Anything past this is dropped rather than
    /// replayed, because replaying a backlog makes a stall worse: the world has to catch up on
    /// work that is already late.
    pub max_catch_up: u32,
}

impl Default for TickClockConfig {
    fn default() -> Self {
        Self { max_catch_up: 5 }
    }
}

/// The ticks that became due on one call to [`TickClock::advance`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TicksDue {
    /// Id of the first tick to run. Ids are monotonic and never reused.
    pub first: u64,
    /// How many ticks to run, at most `max_catch_up`.
    pub count: u32,
    /// Ticks that were due but dropped.
    pub skipped: u64,
}

impl TicksDue {
    /// Iterate the tick ids to run.
    pub fn iter(&self) -> impl Iterator<Item = u64> {
        (0..u64::from(self.count)).map(move |i| self.first + i)
    }
}

/// A fixed-timestep clock that never drifts and never spins.
#[derive(Debug)]
pub struct TickClock {
    config: TickClockConfig,
    /// Time left over after the last whole tick, always below one tick.
    remainder: u64,
    next_tick: u64,
    skipped_total: u64,
}

impl TickClock {
    /// A clock starting at tick 0.
    #[must_use]
    pub fn new(config: TickClockConfig) -> Self {
        Self {
            config,
            remainder: 0,
            next_tick: 0,
            skipped_total: 0,
        }
    }

    /// Ticks dropped since the clock was created.
    #[must_use]
    pub fn skipped_total(&self) -> u64 {
        self.skipped_total
    }

    /// The id the next tick will have.
    #[must_use]
    pub fn next_tick(&self) -> u64 {
        self.next_tick
    }

    /// Add elapsed wall time and report which ticks to run.
    ///
    /// Time is accumulated as a remainder smaller than one tick, so 20 calls of 49 ms produce
    /// 19 ticks with 30 ms left over, not 0 and not 20. The fractional time is never thrown away,
    /// which is what keeps a long run from drifting.
    pub fn advance(&mut self, elapsed_nanos: u64) -> TicksDue {
        self.remainder = self.remainder.saturating_add(elapsed_nanos);
        let due = self.remainder / TICK_NANOS;
        self.remainder %= TICK_NANOS;
        let due = u64::min(due, u64::from(u32::MAX));
        let run = u32::try_from(due)
            .unwrap_or(u32::MAX)
            .min(self.config.max_catch_up);
        let skipped = due - u64::from(run);
        let first = self.next_tick;
        self.next_tick += due;
        self.skipped_total += skipped;
        TicksDue {
            first,
            count: run,
            skipped,
        }
    }
}
