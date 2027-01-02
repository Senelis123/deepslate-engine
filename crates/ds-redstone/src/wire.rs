//! Redstone wire: power propagation and the connection shape that decides what it powers.
//!
//! Wire is the only component whose power is not a boolean, and the only one whose *shape* changes
//! what its power does. Three rules, all of them the game's:
//!
//! - A wire takes the strongest signal reaching it, and loses one level for each block it travels
//!   through another wire.
//! - A wire powers the block above it, and the blocks it points at. It never powers the block below.
//! - A wire climbs: a wire next to a solid block with a wire on top of it points up at that wire, and
//!   the two are connected without losing a level through the block.
//!
//! The power update is the game's `updatePowerStrength`, including its odd part: the wire sets itself
//! with the "no neighbour updates" flag and then sends neighbour updates to itself *and* to all six of
//! its neighbours, which is why a wire change reaches further than one block in a single pass.

use crate::state::{Block, Conn, Dir, Pos, State};
use crate::world::{Sim, UPDATE_CLIENTS};

impl Sim {
    /// The power a wire at `pos` should have, given its neighbours.
    #[must_use]
    pub fn wire_target_power(&self, pos: Pos) -> u8 {
        let best = self.best_neighbor_signal_ignoring_wire(pos);
        if best >= 15 {
            return 15;
        }
        let mut carried = 0;
        for dir in Dir::HORIZONTAL {
            let neighbour = pos.offset(dir);
            let state = self.get(neighbour);
            carried = carried.max(wire_power_of(state));
            if state.block.is_conductor() {
                if !self.is_conductor(pos.offset(Dir::Up)) {
                    carried = carried.max(wire_power_of(self.get(neighbour.offset(Dir::Up))));
                }
            } else {
                carried = carried.max(wire_power_of(self.get(neighbour.offset(Dir::Down))));
            }
        }
        best.max(carried.saturating_sub(1))
    }

    /// Recompute a wire's power and, if it changed, tell the world the way the game does.
    pub(crate) fn wire_update_power(&mut self, pos: Pos, recursion: u32) {
        let state = self.get(pos);
        if state.block != Block::RedstoneWire {
            return;
        }
        let target = self.wire_target_power(pos);
        if state.power == target {
            return;
        }
        let mut new = state;
        new.power = target;
        self.set_block(pos, new, UPDATE_CLIENTS);
        let mut positions = vec![pos];
        for dir in Dir::ALL {
            positions.push(pos.offset(dir));
        }
        for p in positions {
            self.update_neighbors_at(p, Block::RedstoneWire, recursion);
        }
    }

    /// A wire's connection shape from its neighbours.
    #[must_use]
    pub fn wire_shape(&self, pos: Pos, state: State) -> State {
        let mut shaped = state;
        for dir in Dir::HORIZONTAL {
            shaped = shaped.with_conn(dir, self.wire_connection(pos, dir));
        }
        shaped
    }

    fn wire_connection(&self, pos: Pos, dir: Dir) -> Conn {
        if self.block(pos.offset(Dir::Up)) == Block::RedstoneWire {
            return Conn::Up;
        }
        let beside = pos.offset(dir);
        let beside_state = self.get(beside);
        if wire_should_connect(beside_state, dir) {
            return Conn::Side;
        }
        if beside_state.block.is_conductor()
            && self.block(beside.offset(Dir::Up)) == Block::RedstoneWire
        {
            return Conn::Up;
        }
        Conn::None
    }

    /// Recompute the shape of every wire touching `pos`, including the diagonal ones.
    ///
    /// A wire that climbs a block only learns that the block above its neighbour now holds a wire
    /// through a shape update from a diagonal position, which the six-neighbour walk never reaches.
    /// The game reaches it with its indirect shape updates; this is the same reach, spelled out.
    pub fn wire_refresh_around(&mut self, pos: Pos) {
        for dx in -1..=1 {
            for dy in -1..=1 {
                for dz in -1..=1 {
                    if dx == 0 && dy == 0 && dz == 0 {
                        continue;
                    }
                    let other = Pos::new(pos.x + dx, pos.y + dy, pos.z + dz);
                    let state = self.get(other);
                    if state.block != Block::RedstoneWire {
                        continue;
                    }
                    let shaped = self.wire_shape(other, state);
                    if shaped != state {
                        self.set_block(other, shaped, UPDATE_CLIENTS);
                    }
                }
            }
        }
    }

    /// Neighbour update for a wire: the power may have changed.
    pub(crate) fn wire_neighbor_changed(&mut self, pos: Pos, recursion: u32) {
        self.wire_update_power(pos, recursion);
    }

    /// Shape update for a wire: it recomputes its connections, and it falls off when the block it
    /// stands on is no longer solid.
    pub(crate) fn wire_update_shape(&mut self, pos: Pos, state: State, from: Dir) -> Option<State> {
        if from == Dir::Down {
            let below = self.get(pos.offset(Dir::Down));
            if !below.block.is_solid_cube() {
                return Some(State::air());
            }
            return None;
        }
        let shaped = self.wire_shape(pos, state);
        if shaped == state { None } else { Some(shaped) }
    }
}

/// The power a neighbouring state carries into a wire: only wire carries power along wire.
const fn wire_power_of(state: State) -> u8 {
    if matches!(state.block, Block::RedstoneWire) {
        state.power
    } else {
        0
    }
}

/// Whether a wire connects to this neighbour, before the "wire on top of it" case is considered.
///
/// Wire connects to wire, to a repeater's or comparator's output side, and to the side an observer
/// watches. It does not visually connect to torches, levers or blocks, which is why a wire running
/// past a torch does not point at it even though it takes power from it.
#[must_use]
pub fn wire_should_connect(neighbour: State, dir: Dir) -> bool {
    match neighbour.block {
        Block::RedstoneWire => true,
        Block::Repeater | Block::Comparator => {
            neighbour.facing.axis() == dir.axis() && neighbour.facing != dir
        }
        Block::Observer => neighbour.facing == dir.opposite(),
        _ => false,
    }
}
