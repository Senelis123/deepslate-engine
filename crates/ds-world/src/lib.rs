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

/// A region's state as it is handed to a worker: the key, its cell buffer, its entities.
type RegionJob = ((i32, i32), Vec<u32>, Vec<Entity>);

/// The world: a sorted map of regions, so iteration order never depends on hashing.
#[derive(Debug)]
pub struct World {
    pub seed: u64,
    pub tick: u64,
    pub regions: BTreeMap<(i32, i32), Region>,
    /// Transfers applied at the last barrier, kept for inspection and for the tests.
    pub last_transfers: Vec<Transfer>,
    /// Entities that walked off the mapped area and were therefore dropped. Counted, not ignored:
    /// a silent loss is indistinguishable from a bug.
    pub dropped_out_of_world: u64,
    /// The pool, kept across ticks and recreated only when the worker count changes.
    pool: Option<WorkerPool>,
    pool_workers: usize,
}

impl Clone for World {
    /// A copy of the state without the pool: the clone starts its own when it next needs one.
    fn clone(&self) -> Self {
        Self {
            seed: self.seed,
            tick: self.tick,
            regions: self.regions.clone(),
            last_transfers: self.last_transfers.clone(),
            dropped_out_of_world: self.dropped_out_of_world,
            pool: None,
            pool_workers: 0,
        }
    }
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
            pool: None,
            pool_workers: 0,
        }
    }

    /// Run one tick with `workers` threads. One worker means "on this thread", and the result must be
    /// identical for every worker count: that is the property the tests pin.
    ///
    /// State is handed to the workers and handed back rather than borrowed: each region's cell and
    /// entity vectors are moved into a job and returned with the new values, so a tick allocates
    /// almost nothing and no thread ever touches another region's memory.
    pub fn tick_with(&mut self, workers: usize) {
        let keys: Vec<(i32, i32)> = self.regions.keys().copied().collect();
        let side = CELLS_PER_SIDE;
        let cells_per_region = (side * side) as usize;

        // One flat snapshot of every cell, plus a map from region to its offset. Sixteen kilobytes
        // for a 4x4 world: copying that is cheaper than any locking scheme, and it is what makes a
        // phase's reads independent of the order workers finish in.
        let mut snapshot = Vec::with_capacity(keys.len() * cells_per_region);
        let mut offsets: BTreeMap<(i32, i32), usize> = BTreeMap::new();
        for key in &keys {
            offsets.insert(*key, snapshot.len());
            snapshot.extend_from_slice(&self.regions[key].cells);
        }
        let snapshot = std::sync::Arc::new(snapshot);

        // Move each region's state into a job. Nothing is cloned and nothing is shared mutably.
        let mut jobs_state = Vec::with_capacity(keys.len());
        for key in &keys {
            let region = self.regions.get_mut(key).expect("region exists");
            let cells = std::mem::take(&mut region.cells);
            let entities = std::mem::take(&mut region.entities);
            jobs_state.push((*key, cells, entities));
        }

        let tick = self.tick;
        let seed = self.seed;
        let results: Vec<Step> = if workers <= 1 {
            jobs_state
                .into_iter()
                .map(|(key, cells, entities)| {
                    step_region(key, &snapshot, &offsets, cells, entities, tick, seed)
                })
                .collect()
        } else {
            if self.pool.is_none() || self.pool_workers != workers {
                self.pool = Some(WorkerPool::new(workers));
                self.pool_workers = workers;
            }
            // One job per worker, not per region. A job carries a batch of regions and returns their
            // results together, because the channel round trip costs more than a region's work at
            // this size: sixteen tiny messages per tick measured 1.7x slower than a single thread.
            let offsets = std::sync::Arc::new(offsets);
            let mut batches: Vec<Vec<RegionJob>> = (0..workers).map(|_| Vec::new()).collect();
            for (index, state) in jobs_state.into_iter().enumerate() {
                batches[index % workers].push(state);
            }
            let jobs = batches
                .into_iter()
                .map(|batch| {
                    let snapshot = std::sync::Arc::clone(&snapshot);
                    let offsets = std::sync::Arc::clone(&offsets);
                    move || {
                        batch
                            .into_iter()
                            .map(|(key, cells, entities)| {
                                step_region(key, &snapshot, &offsets, cells, entities, tick, seed)
                            })
                            .collect::<Vec<Step>>()
                    }
                })
                .collect::<Vec<_>>();
            let mut steps: Vec<Step> = self
                .pool
                .as_ref()
                .expect("pool just created")
                .dispatch(jobs)
                .into_iter()
                .flatten()
                .collect();
            steps.sort_by_key(|step| step.key);
            steps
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
///
/// The cell vector arrives by value and is written in place, so a tick reuses the allocation instead
/// of making a new one.
fn step_region(
    key: (i32, i32),
    snapshot: &[u32],
    offsets: &BTreeMap<(i32, i32), usize>,
    mut cells: Vec<u32>,
    entities: Vec<Entity>,
    tick: u64,
    seed: u64,
) -> Step {
    let side = CELLS_PER_SIDE;
    let base = offsets[&key];
    let own = &snapshot[base..base + (side * side) as usize];
    cells.resize(own.len(), 0);
    for z in 0..side {
        for x in 0..side {
            let index = (z * side + x) as usize;
            // Neighbours come from the snapshot, including across the border, so a region's result
            // never depends on whether a neighbour has already run this tick.
            let north = sample(snapshot, offsets, key, x, z - 1, side);
            let south = sample(snapshot, offsets, key, x, z + 1, side);
            let west = sample(snapshot, offsets, key, x - 1, z, side);
            let east = sample(snapshot, offsets, key, x + 1, z, side);
            let mixed = north
                .wrapping_add(south)
                .wrapping_add(west)
                .wrapping_add(east)
                .wrapping_add((seed as u32) ^ (tick as u32));
            // Write straight into the output buffer: `own` is the snapshot, a different allocation,
            // so there is nothing to stage through.
            cells[index] = own[index].wrapping_mul(31).wrapping_add(mixed);
        }
    }
    let capacity = entities.len();
    let mut staying = Vec::with_capacity(capacity);
    let mut outgoing = Vec::new();
    for entity in entities {
        let mut moved = entity;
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
    snapshot: &[u32],
    offsets: &BTreeMap<(i32, i32), usize>,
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
    match offsets.get(&target) {
        Some(base) => snapshot[base + (sz * side + sx) as usize],
        // The edge of the world behaves like a wall of zeroes, and says so.
        None => 0,
    }
}

/// A pool of threads that lives across ticks.
///
/// The first prototype spawned a scope per tick, which cost more than the work it parallelised. A
/// server ticks twenty times a second for months; the pool is created once and the threads park on a
/// channel between ticks. Jobs are `'static` and own their data, which keeps the whole thing in safe
/// Rust: nothing is borrowed across a thread boundary, state is moved in and moved back.
#[derive(Debug)]
pub struct WorkerPool {
    sender: std::sync::mpsc::Sender<Box<dyn FnOnce() + Send>>,
    handles: Vec<std::thread::JoinHandle<()>>,
}

impl WorkerPool {
    /// Start `workers` threads.
    #[must_use]
    pub fn new(workers: usize) -> Self {
        let (sender, receiver) = std::sync::mpsc::channel::<Box<dyn FnOnce() + Send>>();
        let receiver = std::sync::Arc::new(std::sync::Mutex::new(receiver));
        let mut handles = Vec::with_capacity(workers);
        for _ in 0..workers.max(1) {
            let receiver = std::sync::Arc::clone(&receiver);
            handles.push(std::thread::spawn(move || {
                loop {
                    let job = {
                        let guard = receiver.lock().expect("job queue");
                        guard.recv()
                    };
                    match job {
                        Ok(job) => job(),
                        Err(_) => return,
                    }
                }
            }));
        }
        Self { sender, handles }
    }

    /// How many threads the pool has.
    #[must_use]
    pub fn workers(&self) -> usize {
        self.handles.len()
    }

    /// Run every job and collect the results in the order the jobs were given.
    ///
    /// # Panics
    /// Panics if a worker dies without sending a result, which would be a bug in the pool.
    pub fn dispatch<T, F>(&self, jobs: Vec<F>) -> Vec<T>
    where
        T: Send + 'static,
        F: FnOnce() -> T + Send + 'static,
    {
        let count = jobs.len();
        let (results_tx, results_rx) = std::sync::mpsc::channel::<(usize, T)>();
        for (index, job) in jobs.into_iter().enumerate() {
            let results_tx = results_tx.clone();
            let wrapped = move || {
                let value = job();
                let _ = results_tx.send((index, value));
            };
            self.sender.send(Box::new(wrapped)).expect("pool is alive");
        }
        drop(results_tx);
        let mut collected: Vec<(usize, T)> = Vec::with_capacity(count);
        for _ in 0..count {
            collected.push(results_rx.recv().expect("a worker result"));
        }
        collected.sort_by_key(|(index, _)| *index);
        collected.into_iter().map(|(_, value)| value).collect()
    }
}

impl Drop for WorkerPool {
    fn drop(&mut self) {
        // Dropping the sender ends every worker's `recv`, and joining means no thread outlives the
        // pool.
        let (sender, _) = std::sync::mpsc::channel();
        let _ = std::mem::replace(&mut self.sender, sender);
        for handle in self.handles.drain(..) {
            let _ = handle.join();
        }
    }
}
