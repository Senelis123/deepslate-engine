//! Sources and sinks: the redstone block, the lever, buttons, pressure plates and the lamp.
//!
//! These are the blocks a player touches. They are small, but they are where the engine's signal rules
//! are pinned down: which directions a block powers weakly, which one it powers strongly, and which
//! direction a wall-mounted thing sends its strength through.

use crate::state::{Block, Dir, Face, Pos, State};
use crate::world::Sim;

/// How long a stone button stays pressed.
pub const STONE_BUTTON_TICKS: u64 = 20;
/// How long a wooden button stays pressed.
pub const OAK_BUTTON_TICKS: u64 = 30;

impl Sim {
    /// Turn a lever on or off, as a player's click does.
    pub fn set_lever(&mut self, pos: Pos, powered: bool) {
        let state = self.get(pos);
        if state.block != Block::Lever || state.powered == powered {
            return;
        }
        let mut new = state;
        new.powered = powered;
        self.set_block(pos, new, 3);
    }

    /// Press a button, as a player's click does.
    pub fn press_button(&mut self, pos: Pos) {
        let state = self.get(pos);
        let ticks = match state.block {
            Block::StoneButton => STONE_BUTTON_TICKS,
            Block::OakButton => OAK_BUTTON_TICKS,
            _ => return,
        };
        if state.powered {
            return;
        }
        let mut new = state;
        new.powered = true;
        self.set_block(pos, new, 3);
        self.schedule(pos, state.block, ticks);
    }

    /// Set a pressure plate's pressed state, as an entity standing on it would.
    pub fn set_pressure_plate(&mut self, pos: Pos, powered: bool) {
        let state = self.get(pos);
        if !matches!(
            state.block,
            Block::StonePressurePlate | Block::OakPressurePlate
        ) || state.powered == powered
        {
            return;
        }
        let mut new = state;
        new.powered = powered;
        self.set_block(pos, new, 3);
    }

    /// The block a lever or button is mounted on, which is the direction it strongly powers.
    #[must_use]
    pub fn mount_dir(state: State) -> Dir {
        match state.face {
            Face::Floor => Dir::Down,
            Face::Ceiling => Dir::Up,
            Face::Wall => state.facing,
        }
    }

    /// Whether the block a lever or button is mounted on is still there.
    #[must_use]
    pub fn mount_survives(&self, pos: Pos, state: State) -> bool {
        self.get(pos.offset(Self::mount_dir(state)))
            .block
            .is_solid_cube()
    }

    /// A lever falls off when its mounting block is removed.
    pub(crate) fn lever_update_shape(
        &mut self,
        pos: Pos,
        state: State,
        _from: Dir,
    ) -> Option<State> {
        if self.mount_survives(pos, state) {
            None
        } else {
            Some(State::air())
        }
    }

    /// A button falls off when its mounting block is removed.
    pub(crate) fn button_update_shape(
        &mut self,
        pos: Pos,
        state: State,
        _from: Dir,
    ) -> Option<State> {
        if self.mount_survives(pos, state) {
            None
        } else {
            Some(State::air())
        }
    }

    /// The scheduled tick that releases a button.
    pub(crate) fn button_tick(&mut self, pos: Pos) {
        let state = self.get(pos);
        if !matches!(state.block, Block::StoneButton | Block::OakButton) || !state.powered {
            return;
        }
        let mut new = state;
        new.powered = false;
        self.set_block(pos, new, 3);
    }

    /// A lamp lights when a neighbour powers it, and goes dark when nothing does.
    pub(crate) fn lamp_neighbor_changed(&mut self, pos: Pos, state: State, _recursion: u32) {
        let lit = self.has_neighbor_signal(pos);
        if lit == state.lit {
            return;
        }
        let mut new = state;
        new.lit = lit;
        self.set_block(pos, new, 3);
    }
}
