//! Redstone: the update model, the components, and the harness that checks them against the game.
//!
//! Redstone is the part of a Minecraft server where "close enough" is worthless. Players build
//! machines out of update order, one-tick pulses, quasi-connectivity and burnout, so a component
//! that behaves sensibly but not exactly turns every machine built on it into a different machine.
//! This crate therefore does not aim at a redstone-like simulation: it aims at the game's own
//! sequence of updates, and it is judged by running the same circuit on the real server and
//! comparing the block states tick by tick.
//!
//! Three layers, kept apart on purpose:
//!
//! - [`state`] is the data: block states with the property sets the game's own block report lists.
//! - [`world`] is the machine: block storage, scheduled ticks, and the two update paths (neighbour
//!   updates and shape updates) in the game's order.
//! - the component modules (`wire`, `torch`, `repeater`, `comparator`, `source`, `observer`,
//!   `piston`) are the behaviour: one file per component, each implementing the game's rules for
//!   that block and nothing else.
//!
//! The measurement lives beside the code: `ds-redstone-oracle` drives the official server over RCON
//! with the same scenario, and `tests/parity.rs` compares the two states position by position. A
//! behaviour in this crate without a scenario behind it is an untested belief, and the crate's
//! documentation says which ones those are.

// Two lints are turned off for the whole crate, and both are style rather than correctness:
// a block state legitimately carries several booleans (lit, powered, locked, extended, short), and
// several components answer an update the same way for different reasons, which reads better as
// separate arms than as one merged arm.
#![allow(clippy::struct_excessive_bools)]
#![allow(clippy::match_same_arms)]
#![allow(clippy::format_push_string)]

pub mod comparator;
pub mod dispatch;
pub mod observer;
pub mod piston;
pub mod repeater;
pub mod scenario;
pub mod source;
pub mod state;
pub mod torch;
pub mod wire;
pub mod world;

pub use state::{Block, Conn, Dir, Face, Mode, Pos, State};
pub use world::{Event, Sim, UPDATE_CLIENTS, UPDATE_KNOWN_SHAPE, UPDATE_NEIGHBORS};
