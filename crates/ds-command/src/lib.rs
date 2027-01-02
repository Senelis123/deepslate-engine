//! The vanilla command tree: parsing, argument types, selectors and suggestions.
//!
//! The game's commands are not a list of strings with a switch in front of them. They are a tree of
//! literal and argument nodes, parsed by a separate library (Brigadier) that walks the tree, tries every
//! node that could match the next token, keeps the deepest failure when none of them completes, and asks
//! the argument types for suggestions when the player presses tab. Every one of those behaviours is
//! visible to a player: the exact error, the exact cursor position under the error, and the exact order of
//! the suggestions.
//!
//! So this crate is a port of that parser rather than an approximation of it, and the shape of the tree is
//! not written here at all: `crates/ds-command/tests/tree.rs` builds it from the game's own
//! `reports/commands.json`, which the data generator writes from the server jar. The tree in the game and
//! the tree in this crate are the same 2475 nodes, and the test fails if they ever stop being.
//!
//! What is deliberately not here yet, stated so that no test can quietly imply otherwise:
//!
//! - **Execution.** This crate parses and suggests; it does not run commands. Each executable node is
//!   marked executable exactly as the game marks it, and a `CommandHandler` registry is where the running
//!   server will hang the implementations.
//! - **Registry-backed argument types.** `minecraft:resource` and `minecraft:resource_or_tag` parse the
//!   resource location syntax here; whether the id names something that exists is a question only a
//!   loaded registry can answer, so it is left to execution.
//! - **NBT and component arguments.** `nbt_path`, `nbt_tag`, `component`, `item_stack` and friends are
//!   parsed by their own crates' codecs. Until they are wired in they are `ArgumentType::Unsupported`,
//!   which is a parse failure with a named reason rather than a wrong parse, and `coverage()` counts them
//!   so the number is measured instead of assumed.

pub mod args;
pub mod dispatcher;
pub mod error;
pub mod node;
pub mod reader;
pub mod report;
pub mod source;

pub use args::{ArgumentType, Value};
pub use dispatcher::{ParseOutcome, Parsed};
pub use error::{ErrorKind, SyntaxError};
pub use node::{Node, NodeId, NodeKind, Permission, Tree};
pub use reader::Reader;
pub use report::ReportTree;
pub use source::CommandSource;
