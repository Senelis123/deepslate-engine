//! Comparators: a diode that carries a value, in two modes.
//!
//! A comparator is the only component whose output is not 15. It reads the signal behind it, compares
//! it with the strongest signal at its sides, and outputs either the back signal (compare) or the
//! difference (subtract). The output is stored, because the block in front reads the stored value and
//! not a constant: that is what lets a comparator carry a signal strength, and what makes it the
//! component a hopper or a chest is read through.
//!
//! The stored value is also what the game's equality rule uses. When the back signal equals the side
//! signal, a comparator in compare mode stays on if it was already on from a container. That rule is
//! implemented here as it applies to signals; the container half of it needs block entities, which
//! this crate does not model yet.

use crate::state::{Block, Dir, Mode, Pos, State};
use crate::world::{Sim, UPDATE_CLIENTS};

impl Sim {
    /// The signal a comparator reads from the block behind it, including a wire's own power.
    #[must_use]
    pub fn comparator_input(&self, pos: Pos, state: State) -> u8 {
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

    /// The strongest signal reaching either side of a comparator.
    #[must_use]
    pub fn comparator_side(&self, pos: Pos, state: State) -> u8 {
        let facing = state.facing;
        let mut best = 0;
        for dir in Dir::HORIZONTAL {
            if dir.axis() == facing.axis() {
                continue;
            }
            best = best.max(self.get_signal(pos.offset(dir), dir.opposite()));
        }
        best
    }

    /// The value a comparator outputs, given its two inputs and its stored value.
    #[must_use]
    pub fn comparator_output_value(input: u8, side: u8, mode: Mode, stored: u8) -> u8 {
        match mode {
            Mode::Compare => {
                if input > side || (input == side && stored > 0) {
                    input
                } else {
                    0
                }
            }
            Mode::Subtract => input.saturating_sub(side),
        }
    }

    /// The stored output value of the comparator at `pos`.
    #[must_use]
    pub fn stored_output(&self, pos: Pos) -> u8 {
        self.comparator_output.get(&pos).copied().unwrap_or(0)
    }

    /// Neighbour update: schedule the delayed reaction if the output disagrees.
    pub(crate) fn comparator_neighbor_changed(&mut self, pos: Pos, state: State, _recursion: u32) {
        let input = self.comparator_input(pos, state);
        let side = self.comparator_side(pos, state);
        let stored = self.stored_output(pos);
        let output = Self::comparator_output_value(input, side, state.mode, stored);
        if (output > 0) != state.powered && !self.has_scheduled(pos, Block::Comparator) {
            self.schedule(pos, Block::Comparator, 1);
        }
    }

    /// Shape update: a comparator does not change shape, but a change at its side can change its
    /// output, which the neighbour update already handles. Nothing to do.
    pub(crate) fn comparator_update_shape(_pos: Pos, _state: State, _from: Dir) -> Option<State> {
        None
    }

    /// The scheduled tick: recompute the stored value and the powered property.
    pub(crate) fn comparator_tick(&mut self, pos: Pos) {
        let state = self.get(pos);
        if state.block != Block::Comparator {
            return;
        }
        let input = self.comparator_input(pos, state);
        let side = self.comparator_side(pos, state);
        let stored = self.stored_output(pos);
        let output = Self::comparator_output_value(input, side, state.mode, stored);
        if output == stored && (output > 0) == state.powered {
            return;
        }
        self.comparator_output.insert(pos, output);
        let mut new = state;
        new.powered = output > 0;
        self.set_block(pos, new, UPDATE_CLIENTS);
        let mut positions = vec![pos];
        for dir in Dir::ALL {
            positions.push(pos.offset(dir));
        }
        for p in positions {
            self.update_neighbors_at(p, Block::Comparator, crate::world::RECURSION_LIMIT);
        }
    }
}
