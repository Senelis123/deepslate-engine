//! Scenarios: one circuit description that both this engine and the real server can run.
//!
//! A scenario is a list of operations - place, fill, step ticks, probe - and a set of positions to
//! read. The same file drives [`Sim`] here and a vanilla server in `ds-redstone-oracle`, and the two
//! results are compared property by property. Nothing in a scenario may be engine-specific: if it
//! cannot be expressed as the game's own commands, it does not belong here.

use std::fmt;

use ds_json::Value;

use crate::state::{Block, Pos, State};
use crate::world::Sim;

/// One operation in a scenario.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Op {
    /// Place one block.
    Set {
        /// Where.
        pos: Pos,
        /// What.
        state: State,
    },
    /// Fill a box with one block.
    Fill {
        /// One corner.
        from: Pos,
        /// The other corner.
        to: Pos,
        /// What.
        block: Block,
    },
    /// Advance the game by this many ticks.
    Step {
        /// Ticks to run.
        ticks: u64,
    },
    /// Record the state of these positions now.
    Probe {
        /// Positions to record.
        positions: Vec<Pos>,
    },
}

/// A circuit to run on both engines.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Scenario {
    /// The name, used in reports and as the scenario's identity.
    pub name: String,
    /// What the scenario does.
    pub ops: Vec<Op>,
    /// Positions to record at the end, if the last operation is not a probe.
    pub probes: Vec<Pos>,
}

/// What one position held at one moment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reading {
    /// Where.
    pub pos: Pos,
    /// What.
    pub state: State,
}

/// One moment of a run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Snapshot {
    /// The game tick the snapshot was taken at.
    pub tick: u64,
    /// The states, in the order the scenario asked for them.
    pub readings: Vec<Reading>,
}

/// The result of running a scenario on one engine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Run {
    /// The scenario name.
    pub name: String,
    /// The snapshots, in order.
    pub snapshots: Vec<Snapshot>,
}

/// A difference between the two engines at one position.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Difference {
    /// The scenario.
    pub scenario: String,
    /// Which snapshot.
    pub snapshot: usize,
    /// The tick.
    pub tick: u64,
    /// Where.
    pub pos: Pos,
    /// The property that differs, or `block` for the block itself.
    pub property: String,
    /// What the game had.
    pub expected: String,
    /// What this engine had.
    pub actual: String,
}

impl fmt::Display for Difference {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} snapshot {} tick {} at ({}) {}: game {}, engine {}",
            self.scenario,
            self.snapshot,
            self.tick,
            self.pos,
            self.property,
            self.expected,
            self.actual
        )
    }
}

/// What can go wrong reading a scenario.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScenarioError {
    /// A message saying what is wrong and where.
    pub message: String,
}

impl fmt::Display for ScenarioError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.message)
    }
}

impl std::error::Error for ScenarioError {}

fn err(message: impl Into<String>) -> ScenarioError {
    ScenarioError {
        message: message.into(),
    }
}

fn parse_pos(value: &Value) -> Result<Pos, ScenarioError> {
    let items = value
        .as_array()
        .ok_or_else(|| err("a position must be an array of three numbers"))?;
    if items.len() != 3 {
        return Err(err(format!(
            "a position must have three numbers, got {}",
            items.len()
        )));
    }
    let mut out = [0i32; 3];
    for (i, item) in items.iter().enumerate() {
        let n = item
            .as_i64()
            .ok_or_else(|| err("a position component must be an integer"))?;
        out[i] = i32::try_from(n).map_err(|_| err("a position component is out of range"))?;
    }
    Ok(Pos::new(out[0], out[1], out[2]))
}

fn parse_block(name: &str) -> Result<Block, ScenarioError> {
    Block::from_name(name).ok_or_else(|| err(format!("unknown block `{name}`")))
}

fn parse_state(value: &Value) -> Result<State, ScenarioError> {
    let object = value
        .as_object()
        .ok_or_else(|| err("a block must be an object"))?;
    let block_name = object
        .get("block")
        .and_then(Value::as_str)
        .ok_or_else(|| err("a block must have a `block` name"))?;
    let block = parse_block(block_name)?;
    let mut state = State::of(block);
    if let Some(props) = object.get("properties") {
        let props = props
            .as_object()
            .ok_or_else(|| err("`properties` must be an object"))?;
        for (name, value) in props {
            let value = value
                .as_str()
                .ok_or_else(|| err("a property value must be a string"))?;
            state = state
                .with_prop(name, value)
                .ok_or_else(|| err(format!("{block_name} has no property `{name}={value}`")))?;
        }
    }
    Ok(state)
}

impl Scenario {
    /// Read a scenario from JSON.
    pub fn parse(text: &str) -> Result<Self, ScenarioError> {
        let root = ds_json::parse(text).map_err(|e| err(format!("invalid JSON: {e}")))?;
        let object = root
            .as_object()
            .ok_or_else(|| err("a scenario must be a JSON object"))?;
        let name = object
            .get("name")
            .and_then(Value::as_str)
            .ok_or_else(|| err("a scenario must have a `name`"))?
            .to_owned();
        let ops_value = object
            .get("ops")
            .and_then(Value::as_array)
            .ok_or_else(|| err("a scenario must have an `ops` array"))?;
        let mut ops = Vec::new();
        if let Some(platform) = object.get("platform") {
            let p = platform
                .as_object()
                .ok_or_else(|| err("`platform` must be an object"))?;
            let from = parse_pos(
                p.get("from")
                    .ok_or_else(|| err("`platform` needs `from`"))?,
            )?;
            let to = parse_pos(p.get("to").ok_or_else(|| err("`platform` needs `to`"))?)?;
            let block = parse_block(
                p.get("block")
                    .and_then(Value::as_str)
                    .ok_or_else(|| err("`platform` needs `block`"))?,
            )?;
            ops.push(Op::Fill { from, to, block });
        }
        for (index, op) in ops_value.iter().enumerate() {
            let entry = op
                .as_object()
                .ok_or_else(|| err(format!("op {index} must be an object")))?;
            let parsed = if let Some(set) = entry.get("set") {
                let set = set
                    .as_object()
                    .ok_or_else(|| err(format!("op {index} `set` must be an object")))?;
                Op::Set {
                    pos: parse_pos(
                        set.get("pos")
                            .ok_or_else(|| err(format!("op {index} `set` needs `pos`")))?,
                    )?,
                    state: parse_state(
                        set.get("state")
                            .ok_or_else(|| err(format!("op {index} `set` needs `state`")))?,
                    )?,
                }
            } else if let Some(fill) = entry.get("fill") {
                let fill = fill
                    .as_object()
                    .ok_or_else(|| err(format!("op {index} `fill` must be an object")))?;
                Op::Fill {
                    from: parse_pos(
                        fill.get("from")
                            .ok_or_else(|| err(format!("op {index} `fill` needs `from`")))?,
                    )?,
                    to: parse_pos(
                        fill.get("to")
                            .ok_or_else(|| err(format!("op {index} `fill` needs `to`")))?,
                    )?,
                    block: parse_block(
                        fill.get("block")
                            .and_then(Value::as_str)
                            .ok_or_else(|| err(format!("op {index} `fill` needs `block`")))?,
                    )?,
                }
            } else if let Some(step) = entry.get("step") {
                Op::Step {
                    ticks: step
                        .as_i64()
                        .and_then(|n| u64::try_from(n).ok())
                        .ok_or_else(|| {
                            err(format!("op {index} `step` must be a positive integer"))
                        })?,
                }
            } else if let Some(probe) = entry.get("probe") {
                let list = probe
                    .as_array()
                    .ok_or_else(|| err(format!("op {index} `probe` must be an array")))?;
                let mut positions = Vec::new();
                for item in list {
                    positions.push(parse_pos(item)?);
                }
                Op::Probe { positions }
            } else {
                return Err(err(format!("op {index} is not a set, fill, step or probe")));
            };
            ops.push(parsed);
        }
        let mut probes = Vec::new();
        if let Some(list) = object.get("probes") {
            let list = list
                .as_array()
                .ok_or_else(|| err("`probes` must be an array"))?;
            for item in list {
                probes.push(parse_pos(item)?);
            }
        }
        Ok(Self { name, ops, probes })
    }

    /// Every position the scenario reads, so the oracle knows what to query.
    #[must_use]
    pub fn probed_positions(&self) -> Vec<Pos> {
        let mut out: Vec<Pos> = Vec::new();
        for op in &self.ops {
            if let Op::Probe { positions } = op {
                for pos in positions {
                    if !out.contains(pos) {
                        out.push(*pos);
                    }
                }
            }
        }
        for pos in &self.probes {
            if !out.contains(pos) {
                out.push(*pos);
            }
        }
        out
    }

    /// Run the scenario on this engine.
    #[must_use]
    pub fn run(&self) -> Run {
        let mut sim = Sim::new();
        let mut snapshots = Vec::new();
        for op in &self.ops {
            match op {
                Op::Set { pos, state } => sim.place(*pos, *state),
                Op::Fill { from, to, block } => {
                    for x in from.x.min(to.x)..=from.x.max(to.x) {
                        for y in from.y.min(to.y)..=from.y.max(to.y) {
                            for z in from.z.min(to.z)..=from.z.max(to.z) {
                                sim.place(Pos::new(x, y, z), State::of(*block));
                            }
                        }
                    }
                }
                Op::Step { ticks } => sim.run(*ticks),
                Op::Probe { positions } => snapshots.push(Snapshot {
                    tick: sim.time(),
                    readings: positions
                        .iter()
                        .map(|pos| Reading {
                            pos: *pos,
                            state: sim.get(*pos),
                        })
                        .collect(),
                }),
            }
        }
        if !self.probes.is_empty() {
            snapshots.push(Snapshot {
                tick: sim.time(),
                readings: self
                    .probes
                    .iter()
                    .map(|pos| Reading {
                        pos: *pos,
                        state: sim.get(*pos),
                    })
                    .collect(),
            });
        }
        Run {
            name: self.name.clone(),
            snapshots,
        }
    }
}

/// Compare two runs of the same scenario and list every difference.
///
/// Only the properties a block actually has are compared: a stone block's unused `power` field is not
/// a difference, but a wire's power is.
#[must_use]
pub fn compare(expected: &Run, actual: &Run) -> Vec<Difference> {
    let mut out = Vec::new();
    if expected.snapshots.len() != actual.snapshots.len() {
        out.push(Difference {
            scenario: expected.name.clone(),
            snapshot: 0,
            tick: 0,
            pos: Pos::default(),
            property: "snapshots".to_owned(),
            expected: expected.snapshots.len().to_string(),
            actual: actual.snapshots.len().to_string(),
        });
        return out;
    }
    for (index, (e, a)) in expected
        .snapshots
        .iter()
        .zip(actual.snapshots.iter())
        .enumerate()
    {
        for (er, ar) in e.readings.iter().zip(a.readings.iter()) {
            if er.state.block != ar.state.block {
                out.push(Difference {
                    scenario: expected.name.clone(),
                    snapshot: index,
                    tick: e.tick,
                    pos: er.pos,
                    property: "block".to_owned(),
                    expected: er.state.block.id(),
                    actual: ar.state.block.id(),
                });
                continue;
            }
            for (name, value) in er.state.properties() {
                let actual_value = ar.state.prop(name).unwrap_or_default();
                if value != actual_value {
                    out.push(Difference {
                        scenario: expected.name.clone(),
                        snapshot: index,
                        tick: e.tick,
                        pos: er.pos,
                        property: name.to_owned(),
                        expected: value,
                        actual: actual_value,
                    });
                }
            }
        }
    }
    out
}

impl Run {
    /// The run as JSON, for handing a result to another process or to a report.
    #[must_use]
    pub fn to_json(&self) -> String {
        let mut out = String::from("{\"name\":");
        out.push_str(&json_string(&self.name));
        out.push_str(",\"snapshots\":[");
        for (i, snapshot) in self.snapshots.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            out.push_str(&format!("{{\"tick\":{},\"readings\":[", snapshot.tick));
            for (j, reading) in snapshot.readings.iter().enumerate() {
                if j > 0 {
                    out.push(',');
                }
                out.push_str(&format!(
                    "{{\"pos\":[{},{},{}],\"block\":{},\"properties\":{{",
                    reading.pos.x,
                    reading.pos.y,
                    reading.pos.z,
                    json_string(&reading.state.block.id())
                ));
                for (k, (name, value)) in reading.state.properties().iter().enumerate() {
                    if k > 0 {
                        out.push(',');
                    }
                    out.push_str(&format!("{}:{}", json_string(name), json_string(value)));
                }
                out.push_str("}}");
            }
            out.push_str("]}");
        }
        out.push_str("]}");
        out
    }
}

/// A JSON string literal, escaped.
#[must_use]
pub fn json_string(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for ch in text.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// Read the runs out of an oracle report.
pub fn runs_from_json(text: &str) -> Result<Vec<Run>, ScenarioError> {
    let root = ds_json::parse(text).map_err(|e| err(format!("invalid JSON: {e}")))?;
    let runs = root
        .get("runs")
        .and_then(Value::as_array)
        .ok_or_else(|| err("an oracle report must have a `runs` array"))?;
    let mut out = Vec::new();
    for run in runs {
        let name = run
            .get("name")
            .and_then(Value::as_str)
            .ok_or_else(|| err("a run must have a `name`"))?
            .to_owned();
        let snapshots_value = run
            .get("snapshots")
            .and_then(Value::as_array)
            .ok_or_else(|| err(format!("run {name} has no `snapshots`")))?;
        let mut snapshots = Vec::new();
        for snapshot in snapshots_value {
            let tick = snapshot
                .get("tick")
                .and_then(Value::as_i64)
                .and_then(|n| u64::try_from(n).ok())
                .ok_or_else(|| err(format!("run {name} has a snapshot with no tick")))?;
            let readings_value = snapshot
                .get("readings")
                .and_then(Value::as_array)
                .ok_or_else(|| err(format!("run {name} has a snapshot with no readings")))?;
            let mut readings = Vec::new();
            for reading in readings_value {
                let pos = parse_pos(
                    reading
                        .get("pos")
                        .ok_or_else(|| err("a reading must have a `pos`"))?,
                )?;
                let block_name = reading
                    .get("block")
                    .and_then(Value::as_str)
                    .ok_or_else(|| err("a reading must have a `block`"))?;
                let block = parse_block(block_name)?;
                let mut state = State::of(block);
                if let Some(properties) = reading.get("properties").and_then(Value::as_object) {
                    for (property, value) in properties {
                        let value = value
                            .as_str()
                            .ok_or_else(|| err("a property value must be a string"))?;
                        state = state.with_prop(property, value).ok_or_else(|| {
                            err(format!("{block_name} has no property `{property}={value}`"))
                        })?;
                    }
                }
                readings.push(Reading { pos, state });
            }
            snapshots.push(Snapshot { tick, readings });
        }
        out.push(Run { name, snapshots });
    }
    Ok(out)
}
