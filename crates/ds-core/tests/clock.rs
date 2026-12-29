use ds_core::{RegionKey, TICK_NANOS, TickClock, TickClockConfig, percentiles};

fn clock(max_catch_up: u32) -> TickClock {
    TickClock::new(TickClockConfig { max_catch_up })
}

#[test]
fn one_tick_per_fifty_milliseconds() {
    let mut c = clock(5);
    assert_eq!(c.advance(0).count, 0);
    assert_eq!(c.advance(TICK_NANOS).count, 1);
    assert_eq!(c.advance(TICK_NANOS * 3).count, 3);
    assert_eq!(c.next_tick(), 4);
    assert_eq!(c.skipped_total(), 0);
}

#[test]
fn partial_time_accumulates_instead_of_being_lost() {
    let mut c = clock(5);
    // 20 calls of 49 ms: 980 ms of wall time, which is 19 whole ticks and 30 ms left over
    let mut ticks = 0;
    for _ in 0..20 {
        ticks += c.advance(49_000_000).count;
    }
    assert_eq!(ticks, 19);
    // the leftover 30 ms plus 20 ms is one more tick
    assert_eq!(c.advance(20_000_000).count, 1);
}

#[test]
fn a_stall_drops_the_backlog_instead_of_replaying_it() {
    let mut c = clock(5);
    let due = c.advance(TICK_NANOS * 100);
    assert_eq!(due.count, 5, "runs at most max_catch_up ticks");
    assert_eq!(due.skipped, 95, "the rest is reported as skipped");
    assert_eq!(c.skipped_total(), 95);
    assert_eq!(
        c.next_tick(),
        100,
        "tick ids stay honest about time that passed"
    );
}

#[test]
fn tick_ids_are_contiguous_across_calls() {
    let mut c = clock(5);
    let mut seen = Vec::new();
    for _ in 0..10 {
        let due = c.advance(TICK_NANOS * 2);
        seen.extend(due.iter());
    }
    assert_eq!(seen, (0..20).collect::<Vec<u64>>());
}

#[test]
fn no_drift_over_a_long_run() {
    let mut c = clock(5);
    let mut ticks = 0;
    // 10 000 calls of 17 ms is 170 s of wall time, exactly 3400 ticks
    for _ in 0..10_000 {
        ticks += c.advance(17_000_000).count;
    }
    assert_eq!(ticks, 3400);
    assert_eq!(c.skipped_total(), 0);
}

#[test]
fn percentiles_use_nearest_rank() {
    let samples: Vec<u64> = (1..=100).collect();
    let p = percentiles(&samples).expect("non-empty");
    assert_eq!(p.count, 100);
    assert_eq!(p.p50, 50);
    assert_eq!(p.p95, 95);
    assert_eq!(p.p99, 99);
    assert_eq!(p.max, 100);
    assert_eq!(percentiles(&[]), None);
}

#[test]
fn a_single_slow_tick_shows_up_in_the_tail_not_the_median() {
    let mut samples = vec![5u64; 999];
    samples.push(250);
    let p = percentiles(&samples).expect("non-empty");
    assert_eq!(p.p50, 5);
    assert_eq!(p.max, 250);
    assert!(p.p99 >= 5);
}

#[test]
fn regions_floor_for_negative_chunks() {
    assert_eq!(RegionKey::of(0, 0), RegionKey { x: 0, z: 0 });
    assert_eq!(RegionKey::of(31, 31), RegionKey { x: 0, z: 0 });
    assert_eq!(RegionKey::of(32, 0), RegionKey { x: 1, z: 0 });
    assert_eq!(RegionKey::of(-1, -1), RegionKey { x: -1, z: -1 });
    assert_eq!(RegionKey::of(-32, -32), RegionKey { x: -1, z: -1 });
    assert_eq!(RegionKey::of(-33, 0), RegionKey { x: -2, z: 0 });
}

#[test]
fn a_region_owns_exactly_its_own_chunks() {
    let key = RegionKey::of(-5, 40);
    let (ox, oz) = key.origin();
    assert_eq!((ox, oz), (-32, 32));
    for (cx, cz) in [(ox, oz), (ox + 31, oz + 31), (ox + 7, oz - 1 + 1)] {
        assert!(key.contains(cx, cz), "{cx},{cz} should be in the region");
    }
    assert!(!key.contains(ox + 32, oz));
    assert!(!key.contains(ox, oz - 1));
}
