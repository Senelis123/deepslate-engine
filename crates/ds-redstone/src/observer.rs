//! Observers: a pulse when the block in front of them changes.
//!
//! An observer's `facing` is the direction it outputs, and it watches the block behind it. When that
//! block changes, the observer asks to be ticked two ticks later; the tick turns the output on and
//! schedules the same two-tick wait again, and the second tick turns it off. So the pulse is two ticks
//! long, and it starts two ticks after the change it saw.

use crate::state::{Block, Dir, Pos, State};
use crate::world::Sim;

/// How long an observer's pulse lasts, and how long it waits before starting.
pub const OBSERVER_DELAY: u64 = 2;

impl Sim {
    /// The block an observer watches: the one behind the face it outputs from.
    #[must_use]
    pub fn observed_pos(pos: Pos, state: State) -> Pos {
        pos.offset(state.facing.opposite())
    }

    /// Neighbour update: the watched block changed, if the update came from the watched side.
    pub(crate) fn observer_neighbor_changed(&mut self, pos: Pos, state: State, from: Pos) {
        if state.powered || from != Self::observed_pos(pos, state) {
            return;
        }
        self.schedule(pos, Block::Observer, OBSERVER_DELAY);
    }

    /// Shape update: the watched block changed shape, which is how the game reports most changes to an
    /// observer.
    pub(crate) fn observer_update_shape(
        &mut self,
        pos: Pos,
        state: State,
        from: Dir,
    ) -> Option<State> {
        if state.powered || from != state.facing.opposite() {
            return None;
        }
        self.schedule(pos, Block::Observer, OBSERVER_DELAY);
        None
    }

    /// The scheduled tick: turn the output on, wait, turn it off.
    pub(crate) fn observer_tick(&mut self, pos: Pos) {
        let state = self.get(pos);
        if state.block != Block::Observer {
            return;
        }
        let mut new = state;
        new.powered = !state.powered;
        self.set_block(pos, new, 3);
        if new.powered {
            self.schedule(pos, Block::Observer, OBSERVER_DELAY);
        }
    }
}
