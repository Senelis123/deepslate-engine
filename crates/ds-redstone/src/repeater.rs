//! Repeaters: a diode with a delay, and a lock that freezes it.
//!
//! The delay is in redstone ticks and the engine's ticks are game ticks, so a repeater set to 1
//! reacts in 2 game ticks, not 1. That factor of two is the whole reason a repeater is worth having
//! and getting it wrong makes every clock built on one run at double speed.
//!
//! The lock is the second rule: a powered repeater or comparator pointing into a repeater's side
//! freezes it, holding whatever it was outputting. A locked repeater ignores its input entirely until
//! the side signal goes away.

use crate::state::{Block, Dir, Pos, State};
use crate::world::Sim;

impl Sim {
    /// The signal a repeater reads from the block behind it.
    ///
    /// A wire behind a repeater does not point at it, so the wire's own power is read directly as
    /// well as the signal the block sends; without that, a repeater would never see the wire that
    /// feeds it.
    #[must_use]
    pub fn repeater_input(&self, pos: Pos, state: State) -> u8 {
        let behind = pos.offset(state.facing.opposite());
        let signal = self.get_signal(behind, state.facing);
        if signal >= 15 {
            return 15;
        }
        let behind_state = self.get(behind);
        let wire = if behind_state.block == Block::RedstoneWire {
            behind_state.power
        } else {
            0
        };
        signal.max(wire)
    }

    /// Whether a repeater or comparator at `pos` is pointing into a repeater's side and powered.
    #[must_use]
    pub fn repeater_locked(&self, pos: Pos, state: State) -> bool {
        let facing = state.facing;
        for dir in Dir::HORIZONTAL {
            if dir.axis() == facing.axis() {
                continue;
            }
            let side = pos.offset(dir);
            let side_state = self.get(side);
            if matches!(side_state.block, Block::Repeater | Block::Comparator)
                && side_state.powered
                && side_state.facing == dir
            {
                return true;
            }
        }
        false
    }

    /// Neighbour update: schedule the delayed reaction if the input disagrees with the output.
    pub(crate) fn repeater_neighbor_changed(&mut self, pos: Pos, state: State, _recursion: u32) {
        let mut current = state;
        let locked = self.repeater_locked(pos, current);
        if locked != current.locked {
            current.locked = locked;
            self.set_block(pos, current, crate::world::UPDATE_CLIENTS);
        }
        if locked {
            return;
        }
        let powered = self.repeater_input(pos, current) > 0;
        if powered != current.powered && !self.has_scheduled(pos, Block::Repeater) {
            self.schedule(pos, Block::Repeater, u64::from(current.delay) * 2);
        }
    }

    /// Shape update: a change at the side can lock or unlock the repeater.
    pub(crate) fn repeater_update_shape(
        &mut self,
        pos: Pos,
        state: State,
        _from: Dir,
    ) -> Option<State> {
        let locked = self.repeater_locked(pos, state);
        if locked == state.locked {
            None
        } else {
            let mut new = state;
            new.locked = locked;
            Some(new)
        }
    }

    /// The scheduled tick: apply the delayed change.
    pub(crate) fn repeater_tick(&mut self, pos: Pos) {
        let state = self.get(pos);
        if state.block != Block::Repeater {
            return;
        }
        if self.repeater_locked(pos, state) {
            return;
        }
        let powered = self.repeater_input(pos, state) > 0;
        if state.powered && !powered {
            let mut new = state;
            new.powered = false;
            self.set_block(pos, new, 3);
        } else if !state.powered {
            let mut new = state;
            new.powered = true;
            self.set_block(pos, new, 3);
            if !powered {
                self.schedule(pos, Block::Repeater, u64::from(state.delay) * 2);
            }
        }
    }
}
