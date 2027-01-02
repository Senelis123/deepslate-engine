//! Redstone torches: inversion, the two attachment kinds, and burnout.
//!
//! A torch is the simplest component and the one with the most surprising rule. It does not react to
//! its input immediately: a neighbour update only makes it *ask* to be ticked two ticks later, and the
//! tick decides. That delay is what every torch-based clock is built on, so it is modelled here as
//! the game's scheduled tick rather than as an immediate state change.
//!
//! Burnout is the second rule, and it is the one that makes a fast clock stop instead of running: a
//! torch that turns off eight times within sixty ticks stays off for a hundred and sixty ticks.

use crate::state::{Block, Dir, Pos, State};
use crate::world::Sim;

/// How long a torch's recent toggles are remembered.
pub const TOGGLE_WINDOW: u64 = 60;
/// How many times a torch may turn off inside the window before it burns out.
pub const MAX_TOGGLES: usize = 8;
/// How long a burned-out torch stays off.
pub const RESTART_DELAY: u64 = 160;
/// The delay between a torch's input changing and the torch reacting.
pub const TORCH_DELAY: u64 = 2;

impl Sim {
    /// Whether a torch at `pos` should be off, which is exactly when a neighbour powers it.
    #[must_use]
    pub fn torch_should_turn_off(&self, pos: Pos) -> bool {
        self.has_neighbor_signal(pos)
    }

    /// Neighbour update: if the torch's state disagrees with its input, ask to be ticked.
    pub(crate) fn torch_neighbor_changed(&mut self, pos: Pos, state: State, _recursion: u32) {
        let should_turn_off = self.torch_should_turn_off(pos);
        if state.lit == should_turn_off {
            self.schedule(pos, state.block, TORCH_DELAY);
        }
    }

    /// A standing torch needs a solid block below it.
    pub(crate) fn torch_update_shape(
        &mut self,
        pos: Pos,
        _state: State,
        from: Dir,
    ) -> Option<State> {
        if from != Dir::Down {
            return None;
        }
        if self.get(pos.offset(Dir::Down)).block.is_solid_cube() {
            None
        } else {
            Some(State::air())
        }
    }

    /// A wall torch needs the block it is attached to.
    pub(crate) fn wall_torch_update_shape(
        &mut self,
        pos: Pos,
        state: State,
        from: Dir,
    ) -> Option<State> {
        if from != state.facing {
            return None;
        }
        if self.get(pos.offset(state.facing)).block.is_solid_cube() {
            None
        } else {
            Some(State::air())
        }
    }

    /// The scheduled tick: turn on or off, and count towards burnout.
    pub(crate) fn torch_tick(&mut self, pos: Pos) {
        let state = self.get(pos);
        if !matches!(state.block, Block::RedstoneTorch | Block::RedstoneWallTorch) {
            return;
        }
        let should_turn_off = self.torch_should_turn_off(pos);
        let now = self.time();
        if state.lit && should_turn_off {
            let mut new = state;
            new.lit = false;
            self.set_block(pos, new, 3);
            let history = self.torch_history.entry(pos).or_default();
            history.push((now, false));
            history.retain(|(at, _)| now.saturating_sub(*at) <= TOGGLE_WINDOW);
            let offs = history.iter().filter(|(_, lit)| !*lit).count();
            if offs >= MAX_TOGGLES {
                self.burnout_until.insert(pos, now + RESTART_DELAY);
                self.schedule(pos, state.block, RESTART_DELAY);
            }
        } else if !state.lit && !should_turn_off {
            if let Some(until) = self.burnout_until.get(&pos).copied() {
                if until > now {
                    self.schedule(pos, state.block, until - now);
                    return;
                }
                self.burnout_until.remove(&pos);
            }
            let mut new = state;
            new.lit = true;
            self.set_block(pos, new, 3);
            self.torch_history.entry(pos).or_default().push((now, true));
        }
    }

    /// Whether a torch at `pos` is currently burned out.
    #[must_use]
    pub fn is_burned_out(&self, pos: Pos) -> bool {
        self.burnout_until
            .get(&pos)
            .is_some_and(|until| *until > self.time())
    }
}
