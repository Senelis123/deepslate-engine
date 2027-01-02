//! The simulation: block storage, scheduled ticks, and the two update paths the game has.
//!
//! A redstone circuit is not a spreadsheet evaluated until it settles; it is a sequence of updates,
//! and the sequence is what players build machines out of. The game has two separate update paths
//! and this module keeps them apart the way the game does:
//!
//! - **Neighbour updates** (`neighborChanged`) fire immediately, depth first, for the six neighbours
//!   in the game's fixed order, and they can set blocks, which fires more neighbour updates. This is
//!   the path a wire's power change takes.
//! - **Shape updates** (`updateShape`) fire after the neighbour updates of the same `setBlock`, for
//!   the six neighbours in a different fixed order, and they only answer "does my own state still
//!   look right next to you". This is the path a wire's connection shape takes, and the path a torch
//!   takes when the block it hangs on is removed.
//!
//! Scheduled ticks are a separate mechanism again: a block asks to be ticked later, and the tick
//! fires on its own turn. Torches, repeaters and observers are all scheduled-tick machines, and
//! getting the delay wrong shifts every circuit they are part of by a tick.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BinaryHeap, HashSet};

use crate::state::{Block, Dir, Pos, State};

/// Update flag: send neighbour updates. The game's `UPDATE_NEIGHBORS`.
pub const UPDATE_NEIGHBORS: u32 = 1;
/// Update flag: tell clients. The game's `UPDATE_CLIENTS`.
pub const UPDATE_CLIENTS: u32 = 2;
/// Update flag: this change is part of a known shape update, so do not recurse into shapes.
/// The game's `UPDATE_KNOWN_SHAPE`.
pub const UPDATE_KNOWN_SHAPE: u32 = 16;

/// How deep a chain of updates may recurse before the engine stops, the way the game stops.
pub const RECURSION_LIMIT: u32 = 512;

/// A tick the game has been asked to run later.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Tick {
    /// The game tick it fires on.
    at: u64,
    /// The game's tick priority: lower runs first.
    priority: i8,
    /// Insertion order, so two ticks with the same time and priority keep the order they were made.
    seq: u64,
    /// Where it fires.
    pos: Pos,
    /// The block that asked for it.
    block: Block,
}

/// One entry in the engine's trace of what happened, for tests that have to assert on the order of
/// updates rather than only on the final state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    /// A block was set.
    Set {
        /// Where.
        pos: Pos,
        /// What it became.
        state: State,
    },
    /// A neighbour update was delivered.
    Neighbor {
        /// The block receiving it.
        pos: Pos,
        /// The block that changed, as far as the receiver is told.
        source: Block,
        /// Where the change was.
        from: Pos,
    },
    /// A shape update was delivered.
    Shape {
        /// The block receiving it.
        pos: Pos,
        /// The direction the changed neighbour is in.
        from: Dir,
    },
    /// A scheduled tick ran.
    Tick {
        /// Where.
        pos: Pos,
        /// The block.
        block: Block,
    },
}

/// The world a circuit lives in.
#[derive(Debug, Clone)]
pub struct Sim {
    time: u64,
    blocks: BTreeMap<Pos, State>,
    ticks: BinaryHeap<Reverse<Tick>>,
    scheduled: HashSet<(Pos, Block)>,
    seq: u64,
    /// Comparator output strengths, the value a comparator's block entity holds.
    pub comparator_output: BTreeMap<Pos, u8>,
    /// Per-torch history of on/off toggles, for the burnout rule.
    pub torch_history: BTreeMap<Pos, Vec<(u64, bool)>>,
    /// When a burned-out torch may light again.
    pub burnout_until: BTreeMap<Pos, u64>,
    /// A trace of every update, when tracing is on.
    pub trace: Option<Vec<Event>>,
    /// Set when the update chain hit [`RECURSION_LIMIT`], which the game also treats as a hard stop.
    pub recursion_exhausted: bool,
}

impl Default for Sim {
    fn default() -> Self {
        Self::new()
    }
}

impl Sim {
    /// An empty world at game time zero.
    #[must_use]
    pub fn new() -> Self {
        Self {
            time: 0,
            blocks: BTreeMap::new(),
            ticks: BinaryHeap::new(),
            scheduled: HashSet::new(),
            seq: 0,
            comparator_output: BTreeMap::new(),
            torch_history: BTreeMap::new(),
            burnout_until: BTreeMap::new(),
            trace: None,
            recursion_exhausted: false,
        }
    }

    /// The current game time in ticks.
    #[must_use]
    pub const fn time(&self) -> u64 {
        self.time
    }

    /// The block state at a position. Air where nothing was placed.
    #[must_use]
    pub fn get(&self, pos: Pos) -> State {
        self.blocks.get(&pos).copied().unwrap_or_else(State::air)
    }

    /// The block at a position.
    #[must_use]
    pub fn block(&self, pos: Pos) -> Block {
        self.get(pos).block
    }

    /// Whether the block at a position is a redstone conductor.
    #[must_use]
    pub fn is_conductor(&self, pos: Pos) -> bool {
        self.block(pos).is_conductor()
    }

    /// Whether anything is scheduled to tick at this position and block.
    #[must_use]
    pub fn has_scheduled(&self, pos: Pos, block: Block) -> bool {
        self.scheduled.contains(&(pos, block))
    }

    /// Every position holding a block other than air, in position order.
    pub fn positions(&self) -> impl Iterator<Item = Pos> + '_ {
        self.blocks
            .iter()
            .filter(|(_, state)| !state.is_air())
            .map(|(pos, _)| *pos)
    }

    /// Turn tracing on: every update is recorded in [`Sim::trace`].
    pub fn trace_on(&mut self) {
        self.trace = Some(Vec::new());
    }

    fn record(&mut self, event: Event) {
        if let Some(trace) = self.trace.as_mut() {
            trace.push(event);
        }
    }

    /// Set a block the way a player's placement does: neighbour updates and shape updates.
    pub fn place(&mut self, pos: Pos, state: State) {
        self.set_block(pos, state, UPDATE_NEIGHBORS | UPDATE_CLIENTS);
    }

    /// Remove whatever is at a position.
    pub fn clear(&mut self, pos: Pos) {
        self.set_block(pos, State::air(), UPDATE_NEIGHBORS | UPDATE_CLIENTS);
    }

    /// The game's `setBlock`, with its flags and its recursion budget.
    pub fn set_block(&mut self, pos: Pos, state: State, flags: u32) {
        self.set_block_rec(pos, state, flags, RECURSION_LIMIT);
    }

    fn set_block_rec(&mut self, pos: Pos, state: State, flags: u32, recursion: u32) {
        let old = self.get(pos);
        if old == state {
            return;
        }
        if recursion == 0 {
            self.recursion_exhausted = true;
            return;
        }
        if state.is_air() {
            self.blocks.remove(&pos);
        } else {
            self.blocks.insert(pos, state);
        }
        if old.block == Block::Comparator && state.block != Block::Comparator {
            self.comparator_output.remove(&pos);
        }
        self.record(Event::Set { pos, state });
        if old.block == Block::RedstoneWire || state.block == Block::RedstoneWire {
            self.wire_refresh_around(pos);
        }
        self.block_on_place(pos, old, recursion);

        if flags & UPDATE_NEIGHBORS != 0 {
            self.update_neighbors_at(pos, old.block, recursion);
        }
        if flags & UPDATE_KNOWN_SHAPE == 0 {
            let shape_flags = flags & !(UPDATE_CLIENTS | UPDATE_KNOWN_SHAPE);
            self.update_neighbour_shapes(pos, shape_flags, recursion - 1);
        }
    }

    /// The game's `updateNeighborsAt`: six neighbour updates, in the game's order.
    pub fn update_neighbors_at(&mut self, pos: Pos, source: Block, recursion: u32) {
        for dir in Dir::NEIGHBOR_UPDATE_ORDER {
            let target = pos.offset(dir);
            self.neighbor_changed(target, source, pos, recursion);
        }
    }

    /// Deliver a neighbour update to one position.
    pub fn neighbor_changed(&mut self, pos: Pos, source: Block, from: Pos, recursion: u32) {
        if recursion == 0 {
            self.recursion_exhausted = true;
            return;
        }
        self.record(Event::Neighbor { pos, source, from });
        let state = self.get(pos);
        self.block_neighbor_changed(pos, state, source, from, recursion);
    }

    /// The game's `updateNeighbourShapes`: six shape updates, in the game's order.
    fn update_neighbour_shapes(&mut self, pos: Pos, flags: u32, recursion: u32) {
        for dir in Dir::UPDATE_SHAPE_ORDER {
            let target = pos.offset(dir);
            self.shape_update(target, dir.opposite(), flags, recursion);
        }
    }

    fn shape_update(&mut self, pos: Pos, from: Dir, flags: u32, recursion: u32) {
        if recursion == 0 {
            self.recursion_exhausted = true;
            return;
        }
        self.record(Event::Shape { pos, from });
        let state = self.get(pos);
        match self.block_update_shape(pos, state, from) {
            Some(new_state) if new_state != state => {
                self.set_block_rec(pos, new_state, flags, recursion);
            }
            _ => {}
        }
    }

    /// Ask a block to be ticked after `delay` ticks.
    pub fn schedule(&mut self, pos: Pos, block: Block, delay: u64) {
        self.schedule_with_priority(pos, block, delay, 0);
    }

    /// Ask a block to be ticked after `delay` ticks, at a given priority. Lower priorities run first
    /// when two ticks land on the same tick; the game derives the priority from the distance to the
    /// nearest player, which is 0 with no players in the world.
    pub fn schedule_with_priority(&mut self, pos: Pos, block: Block, delay: u64, priority: i8) {
        if !self.scheduled.insert((pos, block)) {
            return;
        }
        self.seq += 1;
        self.ticks.push(Reverse(Tick {
            at: self.time + delay,
            priority,
            seq: self.seq,
            pos,
            block,
        }));
    }

    /// Advance one game tick: fire every scheduled tick that is due, in order.
    pub fn step(&mut self) {
        self.time += 1;
        loop {
            let due = match self.ticks.peek() {
                Some(Reverse(tick)) if tick.at <= self.time => *tick,
                _ => break,
            };
            self.ticks.pop();
            self.scheduled.remove(&(due.pos, due.block));
            let state = self.get(due.pos);
            if state.block == due.block {
                self.record(Event::Tick {
                    pos: due.pos,
                    block: due.block,
                });
                self.block_tick(due.pos, due.block);
            }
        }
        Sim::after_ticks();
    }

    /// Advance `ticks` game ticks.
    pub fn run(&mut self, ticks: u64) {
        for _ in 0..ticks {
            self.step();
        }
    }

    // --- signals ---------------------------------------------------------------------------

    /// The weak signal the block at `pos` emits toward `dir`: what a neighbour reads to decide
    /// whether it is powered. This is the game's `getSignal`.
    #[must_use]
    pub fn get_signal(&self, pos: Pos, dir: Dir) -> u8 {
        let state = self.get(pos);
        match state.block {
            Block::RedstoneBlock => 15,
            Block::RedstoneWire => wire_signal_to(state, dir),
            Block::RedstoneTorch => {
                if state.lit && dir != Dir::Down {
                    15
                } else {
                    0
                }
            }
            Block::RedstoneWallTorch => {
                if state.lit && dir != state.facing {
                    15
                } else {
                    0
                }
            }
            Block::Repeater => {
                if state.powered && dir == state.facing {
                    15
                } else {
                    0
                }
            }
            Block::Comparator => {
                if dir == state.facing {
                    self.stored_output(pos)
                } else {
                    0
                }
            }
            Block::Observer => {
                if state.powered && dir == state.facing {
                    15
                } else {
                    0
                }
            }
            Block::Lever | Block::StoneButton | Block::OakButton => {
                if state.powered {
                    15
                } else {
                    0
                }
            }
            Block::StonePressurePlate | Block::OakPressurePlate if state.powered => 15,
            _ => 0,
        }
    }

    /// The strong signal the block at `pos` emits toward `dir`: what powers the block on the other
    /// side of a solid block. This is the game's `getDirectSignal`.
    #[must_use]
    pub fn get_direct_signal(&self, pos: Pos, dir: Dir) -> u8 {
        let state = self.get(pos);
        match state.block {
            Block::RedstoneTorch => {
                if state.lit && dir == Dir::Up {
                    15
                } else {
                    0
                }
            }
            Block::RedstoneWallTorch => {
                if state.lit && dir == state.facing {
                    15
                } else {
                    0
                }
            }
            Block::Repeater | Block::Comparator | Block::Observer => {
                if state.powered && dir == state.facing {
                    15
                } else {
                    0
                }
            }
            Block::Lever | Block::StoneButton | Block::OakButton => {
                if state.powered && dir == lever_output_dir(state) {
                    15
                } else {
                    0
                }
            }
            Block::StonePressurePlate | Block::OakPressurePlate
                if state.powered && dir == Dir::Down =>
            {
                15
            }
            _ => 0,
        }
    }

    /// The strongest weak signal reaching `pos` from its six neighbours: the game's
    /// `getBestNeighborSignal`, which is what decides whether a component is powered.
    #[must_use]
    pub fn best_neighbor_signal(&self, pos: Pos) -> u8 {
        let mut best = 0;
        for dir in Dir::ALL {
            let signal = self.get_signal(pos.offset(dir), dir.opposite());
            if signal >= 15 {
                return 15;
            }
            if signal > best {
                best = signal;
            }
        }
        best
    }

    /// The strongest signal reaching `pos` from a neighbour, ignoring other wires.
    ///
    /// The game suppresses a wire's own signal while it computes its target power, so that a wire
    /// takes only one level per block from its neighbours instead of reading their power as a full
    /// input. Without this the first wire in a line gives every other wire 15.
    #[must_use]
    pub fn best_neighbor_signal_ignoring_wire(&self, pos: Pos) -> u8 {
        let mut best = 0;
        for dir in Dir::ALL {
            let neighbour = pos.offset(dir);
            if self.block(neighbour) == Block::RedstoneWire {
                continue;
            }
            let signal = self.get_signal(neighbour, dir.opposite());
            if signal >= 15 {
                return 15;
            }
            if signal > best {
                best = signal;
            }
        }
        best
    }

    /// Whether any neighbour powers this position.
    #[must_use]
    pub fn has_neighbor_signal(&self, pos: Pos) -> bool {
        self.best_neighbor_signal(pos) > 0
    }

    /// The signal reaching `pos` from a block at `from`: weak, plus the strong signal a component
    /// sends through a conductor. This is the game's `getSignal(pos, dir)` as blocks read it.
    #[must_use]
    pub fn signal_from(&self, pos: Pos, from: Dir) -> u8 {
        self.get_signal(pos, from)
    }
}

/// The power a redstone wire sends toward `dir`: a wire powers the blocks it points at, and always
/// the block above it.
fn wire_signal_to(state: State, dir: Dir) -> u8 {
    if dir == Dir::Down || state.power == 0 {
        return 0;
    }
    if dir == Dir::Up || state.conn(dir) != crate::state::Conn::None {
        state.power
    } else {
        0
    }
}

/// The direction a lever or button strongly powers: the block it is mounted on.
fn lever_output_dir(state: State) -> Dir {
    match state.face {
        crate::state::Face::Floor => Dir::Down,
        crate::state::Face::Ceiling => Dir::Up,
        crate::state::Face::Wall => state.facing,
    }
}
