//! The pieces every other crate needs and none of them should own: the tick clock, the tick-time
//! statistics that make a performance claim checkable, and region addressing.
//!
//! The clock is the whole design in miniature. A server that runs "as fast as it can" and a server
//! that keeps a fixed 20 ticks per second are different programs; this one keeps a fixed rate,
//! never runs more than a bounded number of catch-up ticks after a stall, and counts the ticks it
//! dropped instead of hiding them.

mod clock;
mod region;
mod stats;

pub use clock::{TICK_NANOS, TickClock, TickClockConfig, TicksDue};
pub use region::{CHUNKS_PER_REGION, REGION_SHIFT, RegionKey};
pub use stats::{Percentiles, percentiles};
