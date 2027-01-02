//! Routing: which component's rules answer for a block.
//!
//! Every update the engine delivers arrives here first and is handed to the module that owns the
//! block, or ignored if the block has no behaviour. Keeping the routing in one place is what lets the
//! component modules stay about one block each, and it makes the set of behaviours the engine claims
//! a single list that can be read.

use crate::state::{Block, Dir, Pos, State};
use crate::world::Sim;

impl Sim {
    /// Deliver a neighbour update to the block at `pos`.
    pub(crate) fn block_neighbor_changed(
        &mut self,
        pos: Pos,
        state: State,
        source: Block,
        from: Pos,
        recursion: u32,
    ) {
        match state.block {
            Block::RedstoneWire => self.wire_neighbor_changed(pos, recursion),
            Block::RedstoneTorch | Block::RedstoneWallTorch => {
                self.torch_neighbor_changed(pos, state, recursion);
            }
            Block::RedstoneLamp => self.lamp_neighbor_changed(pos, state, recursion),
            Block::Repeater => self.repeater_neighbor_changed(pos, state, recursion),
            Block::Comparator => self.comparator_neighbor_changed(pos, state, recursion),
            Block::Observer => self.observer_neighbor_changed(pos, state, from),
            Block::Piston | Block::StickyPiston => {
                self.piston_neighbor_changed(pos, state, source, from);
            }
            _ => {}
        }
    }

    /// Ask the block at `pos` whether its own state still fits next to a neighbour that changed.
    /// Returns the state it should have, or `None` if it does not care.
    pub(crate) fn block_update_shape(
        &mut self,
        pos: Pos,
        state: State,
        from: Dir,
    ) -> Option<State> {
        match state.block {
            Block::RedstoneWire => self.wire_update_shape(pos, state, from),
            Block::RedstoneTorch => self.torch_update_shape(pos, state, from),
            Block::RedstoneWallTorch => self.wall_torch_update_shape(pos, state, from),
            Block::Repeater => self.repeater_update_shape(pos, state, from),
            Block::Comparator => Self::comparator_update_shape(pos, state, from),
            Block::Observer => self.observer_update_shape(pos, state, from),
            Block::Lever => self.lever_update_shape(pos, state, from),
            Block::StoneButton | Block::OakButton => self.button_update_shape(pos, state, from),
            Block::Piston | Block::StickyPiston => Self::piston_update_shape(pos, state, from),
            Block::PistonHead => self.piston_head_update_shape(pos, state, from),
            _ => None,
        }
    }

    /// Run the scheduled tick a block asked for.
    pub(crate) fn block_tick(&mut self, pos: Pos, block: Block) {
        match block {
            Block::RedstoneTorch | Block::RedstoneWallTorch => self.torch_tick(pos),
            Block::Repeater => self.repeater_tick(pos),
            Block::Comparator => self.comparator_tick(pos),
            Block::StoneButton | Block::OakButton => self.button_tick(pos),
            Block::Observer => self.observer_tick(pos),
            Block::Piston | Block::StickyPiston | Block::MovingPiston => self.piston_tick(pos),
            _ => {}
        }
    }

    /// Called by a block right after it is set, the way the game calls `onPlace`.
    pub(crate) fn block_on_place(&mut self, pos: Pos, _old: State, recursion: u32) {
        let state = self.get(pos);
        match state.block {
            Block::RedstoneWire => {
                let shaped = self.wire_shape(pos, state);
                if shaped != state {
                    self.set_block(pos, shaped, crate::world::UPDATE_CLIENTS);
                }
                self.wire_update_power(pos, recursion);
            }
            // A lamp, repeater or comparator that is placed into a circuit that is already running
            // does nothing until something next to it changes. The game sends neighbour updates to
            // the six neighbours of a placed block, never to the block itself, and these three only
            // react to a neighbour update. The harness caught the engine lighting a lamp at
            // placement that the game leaves dark.
            Block::Piston | Block::StickyPiston => self.piston_on_place(pos, state),
            Block::Observer => {}
            _ => {}
        }
    }

    /// Called at the end of every game tick, after every scheduled tick has run.
    pub(crate) fn after_ticks() {
        Sim::piston_after_tick();
    }
}
