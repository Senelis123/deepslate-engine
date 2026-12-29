//! The property this whole design rests on: the same world, the same inputs, the same result at any
//! worker count. These tests would fail immediately if a phase read live neighbour state, if a worker
//! wrote state it did not own, or if transfers were applied in arrival order.

use ds_world::World;

fn hashes(workers: usize, ticks: usize, regions: i32) -> Vec<u64> {
    let mut world = World::new(0xdead_beef, regions);
    let mut out = Vec::with_capacity(ticks);
    for _ in 0..ticks {
        world.tick_with(workers);
        out.push(world.state_hash());
    }
    out
}

#[test]
fn one_worker_and_many_workers_produce_the_same_state() {
    let serial = hashes(1, 40, 4);
    for workers in [2, 3, 4, 8, 16] {
        assert_eq!(
            hashes(workers, 40, 4),
            serial,
            "{workers} workers diverged from a single thread"
        );
    }
}

#[test]
fn a_second_run_is_identical_to_the_first() {
    // Determinism across runs, not only across thread counts: no clock, no address, no hash order.
    assert_eq!(hashes(4, 20, 3), hashes(4, 20, 3));
}

#[test]
fn transfers_are_the_same_regardless_of_worker_count() {
    let mut serial = World::new(7, 3);
    let mut parallel = World::new(7, 3);
    for _ in 0..20 {
        serial.tick_with(1);
        parallel.tick_with(6);
    }
    assert_eq!(parallel.last_transfers, serial.last_transfers);
    assert!(
        !serial.last_transfers.is_empty(),
        "the scenario should move entities across borders"
    );
}

#[test]
fn transfers_are_sorted_by_destination_then_id() {
    let mut world = World::new(11, 3);
    for _ in 0..10 {
        world.tick_with(4);
    }
    let mut sorted = world.last_transfers.clone();
    sorted.sort();
    assert_eq!(
        world.last_transfers, sorted,
        "the barrier must apply transfers in a total order"
    );
}

#[test]
fn no_entity_is_lost_or_duplicated_inside_the_mapped_area() {
    let mut world = World::new(3, 4);
    let initial: usize = world.regions.values().map(|r| r.entities.len()).sum();
    for _ in 0..30 {
        world.tick_with(4);
    }
    let present: usize = world.regions.values().map(|r| r.entities.len()).sum();
    assert_eq!(
        present as u64 + world.dropped_out_of_world,
        initial as u64,
        "entities either stayed, moved, or were counted as dropped"
    );
    let mut ids: Vec<u64> = world
        .regions
        .values()
        .flat_map(|r| r.entities.iter().map(|e| e.id))
        .collect();
    let count = ids.len();
    ids.sort_unstable();
    ids.dedup();
    assert_eq!(ids.len(), count, "an entity was duplicated by a transfer");
}

#[test]
fn the_state_hash_notices_a_single_changed_cell() {
    // Without this, the determinism tests could pass on a hash that ignores everything.
    let mut world = World::new(5, 2);
    world.tick();
    let before = world.state_hash();
    let key = *world.regions.keys().next().expect("a region");
    world.regions.get_mut(&key).expect("region").cells[0] ^= 1;
    assert_ne!(world.state_hash(), before);
}

#[test]
fn a_zero_worker_count_still_runs() {
    let mut world = World::new(1, 2);
    world.tick_with(0);
    assert_eq!(world.tick, 1);
}
