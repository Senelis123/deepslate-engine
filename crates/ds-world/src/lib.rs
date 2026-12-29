//! Region-owned world state, and the prototype that proves the central architectural bet.
//!
//! The bet: a tick can run regions in parallel and still produce exactly the result a single thread
//! would produce, provided three rules hold.
//!
//! 1. **A region is owned by one worker for the duration of a phase.** No lock, no shared mutable
//!    reference, no interior mutability. Ownership is the concurrency control.
//! 2. **A phase reads a snapshot, never another region's live state.** Neighbour influence comes from
//!    the copy taken at the start of the phase, so the order in which workers finish cannot matter.
//! 3. **Cross-region effects are queued and applied at the barrier in a total order.** The order is
//!    derived from the data (target region, then entity id), never from thread timing.
//!
//! The simulation here is deliberately simple - cells that evolve from their neighbours, and entities
//! that walk and sometimes leave their region - because the point is the model, not the gameplay. It is
//! small enough to reason about and real enough to fail if any of the three rules is broken: the tests
//! run the same world with different worker counts and compare a hash of the whole state.

use std::collections::BTreeMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use ds_core::RegionKey;

/// Cells along one side of a region in this prototype. The real world uses 32x32 chunks per region;
/// what matters here is that a region is a fixed-size block of state.
pub const CELLS_PER_SIDE: i64 = 16;

/// An entity in the prototype: a position inside its region, and a velocity that can take it out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Entity {
    pub id: u64,
    pub x: i64,
    pub z: i64,
    pub vx: i64,
    pub vz: i64,
}

/// One region's state. Owned by exactly one worker during a phase.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Region {
    pub key: RegionKey,
    pub cells: Vec<u32>,
    pub entities: Vec<Entity>,
}

/// A queued cross-region effect, applied at the barrier.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Transfer {
    /// Target region, first in the sort order so the queue is grouped by destination.
    pub to: (i32, i32),
    /// Entity id, second in the sort order so the grouping is stable inside a destination.
    pub entity_id: u64,
    /// The entity in its new region's coordinates.
    pub entity: Entity,
}

/// The world: a sorted map of regions, so iteration order never depends on hashing.
#[derive(Debug, Clone)]
pub struct World {
    pub seed: u64,
    pub tick: u64,
    pub regions: BTreeMap<(i32, i32), Region>,
    /// Transfers applied at the last barrier, kept for inspection and for the tests.
    pub last_transfers: Vec<Transfer>,
    /// Entities that walked off the mapped area and were therefore dropped. Counted, not ignored:
    /// a silent loss is indistinguishable from a bug.
    pub dropped_out_of_world: u64,
}

impl World {
    /// Build a square of regions, each with a fixed cell grid and a few entities.
    #[must_use]
    pub fn new(seed: u64, regions_per_side: i32) -> Self {
        let mut regions = BTreeMap::new();
        for rx in 0..regions_per_side {
            for rz in 0..regions_per_side {
                let mut cells = Vec::with_capacity((CELLS_PER_SIDE * CELLS_PER_SIDE) as usize);
                for i in 0..CELLS_PER_SIDE * CELLS_PER_SIDE {
                    cells.push(
                        (seed as u32)
                            .wrapping_add((rx as u32) << 16)
                            .wrapping_add((rz as u32) << 8)
                            .wrapping_add(i as u32),
                    );
                }
                let entities = (0..8)
                    .map(|e| Entity {
                        id: (u64::from(rx as u32) << 40)
                            | (u64::from(rz as u32) << 20)
                            | (e as u64),
                        x: i64::from(e) * 2,
                        z: i64::from(e),
                        vx: 1,
                        vz: if e % 2 == 0 { 1 } else { -1 },
                    })
                    .collect();
                regions.insert(
                    (rx, rz),
                    Region {
                        key: RegionKey { x: rx, z: rz },
                        cells,
                        entities,
                    },
                );
            }
        }
        Self {
            seed,
            tick: 0,
            regions,
            last_transfers: Vec::new(),
            dropped_out_of_world: 0,
        }
    }

    /// Run one tick with `workers` threads. One worker means "on this thread", and the result must be
    /// identical for every worker count: that is the property the tests pin.
    pub fn tick_with(&mut self, workers: usize) {
        let keys: Vec<(i32, i32)> = self.regions.keys().copied().collect();
        let snapshot: BTreeMap<(i32, i32), Vec<u32>> = self
            .regions
            .iter()
            .map(|(key, region)| (*key, region.cells.clone()))
            .collect();
        let tick = self.tick;
        let seed = self.seed;
        let regions = &self.regions;

        let results: Vec<Step> = if workers <= 1 {
            keys.iter()
                .map(|key| step_region(*key, &snapshot, &regions[key], tick, seed))
                .collect()
        } else {
            run_parallel(&keys, workers, |key| {
                step_region(key, &snapshot, &regions[&key], tick, seed)
            })
        };

        // Barrier: install the new state, then apply transfers in their total order.
        let mut transfers = Vec::new();
        for step in results {
            let region = self.regions.get_mut(&step.key).expect("region exists");
            region.cells = step.cells;
            region.entities = step.entities;
            transfers.extend(step.outgoing);
        }
        transfers.sort();
        for transfer in &transfers {
            match self.regions.get_mut(&transfer.to) {
                Some(region) => region.entities.push(transfer.entity),
                None => self.dropped_out_of_world += 1,
            }
        }
        // A canonical entity order, so the next tick reads the same state whatever order transfers
        // arrived in.
        for region in self.regions.values_mut() {
            region.entities.sort_by_key(|entity| entity.id);
        }
        self.last_transfers = transfers;
        self.tick += 1;
    }

    /// Run one tick on a single thread. Equivalent to [`World::tick_with`] with one worker.
    pub fn tick(&mut self) {
        self.tick_with(1);
    }

    /// A hash of the whole state. Any difference in any cell or entity changes it, which is what makes
    /// "identical" checkable instead of assumed.
    #[must_use]
    pub fn state_hash(&self) -> u64 {
        let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
        let mut mix = |value: u64| {
            hash ^= value;
            hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        };
        for (key, region) in &self.regions {
            mix(key.0 as u64);
            mix(key.1 as u64);
            for cell in &region.cells {
                mix(u64::from(*cell));
            }
            for entity in &region.entities {
                mix(entity.id);
                mix(entity.x as u64);
                mix(entity.z as u64);
            }
        }
        mix(self.tick);
        hash
    }
}

/// One region's result for a tick.
struct Step {
    key: (i32, i32),
    cells: Vec<u32>,
    entities: Vec<Entity>,
    outgoing: Vec<Transfer>,
}

/// One region's step: new cells from the snapshot, entities moved, transfers requested.
fn step_region(
    key: (i32, i32),
    snapshot: &BTreeMap<(i32, i32), Vec<u32>>,
    region: &Region,
    tick: u64,
    seed: u64,
) -> Step {
    let side = CELLS_PER_SIDE;
    let own = &snapshot[&key];
    let mut cells = vec![0u32; own.len()];
    for z in 0..side {
        for x in 0..side {
            let index = (z * side + x) as usize;
            // Neighbours come from the snapshot, including across the border, so a region's result
            // never depends on whether a neighbour has already run this tick.
            let north = sample(snapshot, key, x, z - 1, side);
            let south = sample(snapshot, key, x, z + 1, side);
            let west = sample(snapshot, key, x - 1, z, side);
            let east = sample(snapshot, key, x + 1, z, side);
            let mixed = north
                .wrapping_add(south)
                .wrapping_add(west)
                .wrapping_add(east)
                .wrapping_add((seed as u32) ^ (tick as u32));
            cells[index] = own[index].wrapping_mul(31).wrapping_add(mixed);
        }
    }

    let mut staying = Vec::with_capacity(region.entities.len());
    let mut outgoing = Vec::new();
    for entity in &region.entities {
        let mut moved = *entity;
        moved.x += moved.vx;
        moved.z += moved.vz;
        let mut target = key;
        if moved.x < 0 {
            moved.x += side;
            target.0 -= 1;
        } else if moved.x >= side {
            moved.x -= side;
            target.0 += 1;
        }
        if moved.z < 0 {
            moved.z += side;
            target.1 -= 1;
        } else if moved.z >= side {
            moved.z -= side;
            target.1 += 1;
        }
        if target == key {
            staying.push(moved);
        } else {
            outgoing.push(Transfer {
                to: target,
                entity_id: moved.id,
                entity: moved,
            });
        }
    }
    staying.sort_by_key(|entity| entity.id);
    Step {
        key,
        cells,
        entities: staying,
        outgoing,
    }
}

/// Sample a cell, following the snapshot across region borders.
fn sample(
    snapshot: &BTreeMap<(i32, i32), Vec<u32>>,
    key: (i32, i32),
    x: i64,
    z: i64,
    side: i64,
) -> u32 {
    let mut target = key;
    let mut sx = x;
    let mut sz = z;
    if sx < 0 {
        sx += side;
        target.0 -= 1;
    } else if sx >= side {
        sx -= side;
        target.0 += 1;
    }
    if sz < 0 {
        sz += side;
        target.1 -= 1;
    } else if sz >= side {
        sz -= side;
        target.1 += 1;
    }
    match snapshot.get(&target) {
        Some(cells) => cells[(sz * side + sx) as usize],
        // The edge of the world behaves like a wall of zeroes, and says so.
        None => 0,
    }
}

/// Run `body` over `keys` on `workers` threads, returning results in the order of `keys`.
///
/// `std::thread::scope` rather than a pool: the scope guarantees no thread outlives the borrow of the
/// world, which is what makes the ownership model safe without a lock around the state itself. Workers
/// take the next index from an atomic counter, so uneven regions do not need static partitioning, and
/// results are re-sorted by index so thread timing cannot reach the state.
fn run_parallel<T, F>(keys: &[(i32, i32)], workers: usize, body: F) -> Vec<T>
where
    T: Send,
    F: Fn((i32, i32)) -> T + Sync,
{
    let next = AtomicUsize::new(0);
    let collected: Mutex<Vec<(usize, T)>> = Mutex::new(Vec::with_capacity(keys.len()));
    std::thread::scope(|scope| {
        for _ in 0..workers.max(1) {
            let next = &next;
            let body = &body;
            let collected = &collected;
            scope.spawn(move || {
                loop {
                    let index = next.fetch_add(1, Ordering::Relaxed);
                    if index >= keys.len() {
                        return;
                    }
                    let value = body(keys[index]);
                    collected.lock().expect("result lock").push((index, value));
                }
            });
        }
    });
    let mut pairs = collected.into_inner().expect("result lock");
    pairs.sort_by_key(|(index, _)| *index);
    pairs.into_iter().map(|(_, value)| value).collect()
}
