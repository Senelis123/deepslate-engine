//! Running one scenario on the real server.
//!
//! Every operation becomes a command the game already has: `setblock`, `fill`, `tick step`. Reading is
//! the interesting part. The game has no "print this block state" command, so a position is read by
//! asking the game a sequence of yes/no questions: first which block is there, then, for each property
//! of that block, which of its values matches. A property the game answers with "no" to every value is
//! reported as an error rather than silently skipped, because that would mean the engine's idea of the
//! block's properties is wrong.

use ds_redstone::scenario::{Op, Reading, Run, Scenario, Snapshot};
use ds_redstone::state::{Block, Pos, State};

use crate::server::Server;

/// The blocks a probe can report, in the order they are tested. Air is first because an empty
/// position is the most common answer while a circuit is being built.
const CANDIDATES: [Block; 22] = [
    Block::Air,
    Block::Stone,
    Block::Glass,
    Block::SlimeBlock,
    Block::HoneyBlock,
    Block::RedstoneBlock,
    Block::RedstoneWire,
    Block::RedstoneTorch,
    Block::RedstoneWallTorch,
    Block::Repeater,
    Block::Comparator,
    Block::Observer,
    Block::Lever,
    Block::StoneButton,
    Block::OakButton,
    Block::StonePressurePlate,
    Block::OakPressurePlate,
    Block::RedstoneLamp,
    Block::Piston,
    Block::StickyPiston,
    Block::PistonHead,
    Block::MovingPiston,
];

/// Run one scenario and return what the game did.
pub fn run_scenario(server: &mut Server, scenario: &Scenario) -> Result<Run, String> {
    force_load(server, scenario)?;
    let mut tick = 0u64;
    let mut snapshots = Vec::new();
    for op in &scenario.ops {
        match op {
            Op::Set { pos, state } => {
                let answer = server.command(&format!(
                    "setblock {} {} {} {}",
                    pos.x,
                    pos.y,
                    pos.z,
                    state.command()
                ))?;
                if !answer.contains("Changed the block") {
                    return Err(format!(
                        "{}: setblock at ({pos}) answered {answer:?}",
                        scenario.name
                    ));
                }
            }
            Op::Fill { from, to, block } => {
                let answer = server.command(&format!(
                    "fill {} {} {} {} {} {} {}",
                    from.x,
                    from.y,
                    from.z,
                    to.x,
                    to.y,
                    to.z,
                    block.id()
                ))?;
                if !answer.contains("Successfully filled")
                    && !answer.contains("No blocks were filled")
                {
                    return Err(format!(
                        "{}: fill from ({from}) to ({to}) answered {answer:?}",
                        scenario.name
                    ));
                }
            }
            Op::Step { ticks } => {
                let answer = server.command(&format!("tick step {ticks}"))?;
                if !answer.contains("Stepping") {
                    return Err(format!(
                        "{}: tick step {ticks} answered {answer:?}",
                        scenario.name
                    ));
                }
                tick += ticks;
            }
            Op::Probe { positions } => {
                let mut readings = Vec::new();
                for pos in positions {
                    readings.push(Reading {
                        pos: *pos,
                        state: read_state(server, *pos)?,
                    });
                }
                snapshots.push(Snapshot { tick, readings });
            }
        }
    }
    if !scenario.probes.is_empty() {
        let mut readings = Vec::new();
        for pos in &scenario.probes {
            readings.push(Reading {
                pos: *pos,
                state: read_state(server, *pos)?,
            });
        }
        snapshots.push(Snapshot { tick, readings });
    }
    Ok(Run {
        name: scenario.name.clone(),
        snapshots,
    })
}

/// Freeze the game and force-load every chunk the scenario touches.
fn force_load(server: &mut Server, scenario: &Scenario) -> Result<(), String> {
    let frozen = server.command("tick freeze")?;
    if !frozen.contains("frozen") {
        return Err(format!("tick freeze answered {frozen:?}"));
    }
    let mut min = Pos::new(i32::MAX, 0, i32::MAX);
    let mut max = Pos::new(i32::MIN, 0, i32::MIN);
    let mut include = |pos: Pos| {
        min.x = min.x.min(pos.x);
        min.z = min.z.min(pos.z);
        max.x = max.x.max(pos.x);
        max.z = max.z.max(pos.z);
    };
    for op in &scenario.ops {
        match op {
            Op::Set { pos, .. } => include(*pos),
            Op::Fill { from, to, .. } => {
                include(*from);
                include(*to);
            }
            Op::Probe { positions } => {
                for pos in positions {
                    include(*pos);
                }
            }
            Op::Step { .. } => {}
        }
    }
    for pos in &scenario.probes {
        include(*pos);
    }
    let answer = server.command(&format!(
        "forceload add {} {} {} {}",
        min.x - 2,
        min.z - 2,
        max.x + 2,
        max.z + 2
    ))?;
    if answer.contains("Unknown") || answer.contains("error") {
        return Err(format!("{}: forceload answered {answer:?}", scenario.name));
    }
    Ok(())
}

/// Read one position's block state.
pub fn read_state(server: &mut Server, pos: Pos) -> Result<State, String> {
    for block in CANDIDATES {
        if !matches(server, pos, &block.id())? {
            continue;
        }
        let mut state = State::of(block);
        for name in block.property_names() {
            let values = block
                .property_values(name)
                .ok_or_else(|| format!("{} has no values for {name}", block.id()))?;
            let mut found = None;
            for value in values {
                if matches(server, pos, &format!("{}[{name}={value}]", block.id()))? {
                    found = Some(*value);
                    break;
                }
            }
            let Some(value) = found else {
                return Err(format!(
                    "at ({pos}) the game has {} but reports no value for {name}",
                    block.id()
                ));
            };
            state = state
                .with_prop(name, value)
                .ok_or_else(|| format!("{} cannot take {name}={value}", block.id()))?;
        }
        return Ok(state);
    }
    Err(format!(
        "at ({pos}) the game has a block this engine does not model"
    ))
}

/// Whether the block at `pos` matches a predicate.
fn matches(server: &mut Server, pos: Pos, predicate: &str) -> Result<bool, String> {
    let answer = server.command(&format!(
        "execute if block {} {} {} {predicate}",
        pos.x, pos.y, pos.z
    ))?;
    if answer.contains("Test passed") {
        return Ok(true);
    }
    if answer.contains("Test failed") {
        return Ok(false);
    }
    Err(format!(
        "probing ({pos}) with {predicate} answered {answer:?}"
    ))
}
