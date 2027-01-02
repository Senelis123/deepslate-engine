//! Pistons: the first half, and an honest note about the second.
//!
//! What is implemented here is the part a piston's *state* decides: a piston extends when it is
//! powered and retracts when it is not, its head appears and disappears with it, and a head whose
//! piston is gone is removed. That is enough for a circuit to see the piston react on the right tick.
//!
//! What is **not** implemented yet, and is therefore not claimed: moving blocks. Pushing, pulling,
//! the twelve-block limit, slime and honey dragging, and quasi-connectivity (a piston reacting to
//! power two blocks above it) all change what the world looks like after a piston fires, and none of
//! them are here. A scenario that pushes a block will disagree with the game, and the parity harness
//! reports it as a difference rather than hiding it.

use crate::state::{Block, Dir, Pos, State};
use crate::world::Sim;

/// How far a piston can push.
pub const PUSH_LIMIT: usize = 12;

impl Sim {
    /// Whether a piston should be extended: it is powered by any neighbour, including the block two
    /// above it, which is the quasi-connectivity rule.
    #[must_use]
    pub fn piston_should_extend(&self, pos: Pos) -> bool {
        self.has_neighbor_signal(pos) || self.has_neighbor_signal(pos.offset(Dir::Up))
    }

    /// The block a piston's head occupies.
    #[must_use]
    pub fn piston_head_pos(pos: Pos, state: State) -> Pos {
        pos.offset(state.facing)
    }

    /// Neighbour update: ask to extend or retract if the piston disagrees with its power.
    pub(crate) fn piston_neighbor_changed(
        &mut self,
        pos: Pos,
        state: State,
        _source: Block,
        _from: Pos,
    ) {
        let should_extend = self.piston_should_extend(pos);
        if should_extend != state.extended && !self.has_scheduled(pos, state.block) {
            self.schedule(pos, state.block, 1);
        }
    }

    /// A piston set by the world (not by its own tick) takes its power into account immediately.
    pub(crate) fn piston_on_place(&mut self, pos: Pos, state: State) {
        let should_extend = self.piston_should_extend(pos);
        if should_extend != state.extended {
            self.schedule(pos, state.block, 1);
        }
    }

    /// The scheduled tick: extend or retract.
    pub(crate) fn piston_tick(&mut self, pos: Pos) {
        let state = self.get(pos);
        if !matches!(state.block, Block::Piston | Block::StickyPiston) {
            return;
        }
        let should_extend = self.piston_should_extend(pos);
        if should_extend == state.extended {
            return;
        }
        let mut new = state;
        new.extended = should_extend;
        self.set_block(pos, new, 3);
        let head_pos = Self::piston_head_pos(pos, new);
        if should_extend {
            if self.get(head_pos).is_air() {
                let mut head = State::of(Block::PistonHead);
                head.facing = new.facing;
                head.sticky = new.block == Block::StickyPiston;
                self.set_block(head_pos, head, 3);
            }
        } else if self.get(head_pos).block == Block::PistonHead {
            self.clear(head_pos);
        }
    }

    /// A piston keeps its facing; nothing about its shape depends on its neighbours.
    pub(crate) fn piston_update_shape(_pos: Pos, _state: State, _from: Dir) -> Option<State> {
        None
    }

    /// A head whose piston is no longer behind it is removed.
    pub(crate) fn piston_head_update_shape(
        &mut self,
        pos: Pos,
        state: State,
        from: Dir,
    ) -> Option<State> {
        if from != state.facing.opposite() {
            return None;
        }
        let behind = self.get(pos.offset(state.facing.opposite()));
        if behind.block == state.block
            || matches!(behind.block, Block::Piston | Block::StickyPiston)
        {
            None
        } else {
            Some(State::air())
        }
    }

    /// Called at the end of every tick. Piston movement is not modelled yet, so there is nothing to
    /// finish here.
    pub(crate) fn piston_after_tick() {}
}
