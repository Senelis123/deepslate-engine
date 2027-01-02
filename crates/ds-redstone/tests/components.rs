//! What the components do, asserted without a server.
//!
//! These are the rules the engine's own code has to get right before the oracle is worth running:
//! if a wire does not decay by one per block here, the comparison against the game would only be
//! measuring the same mistake twice.

use ds_redstone::Sim;
use ds_redstone::scenario::Scenario;
use ds_redstone::state::{Block, Conn, Dir, Mode, Pos, State};

fn platform(sim: &mut Sim, y: i32, from: i32, to: i32) {
    for x in from..=to {
        for z in -1..=1 {
            sim.place(Pos::new(x, y, z), State::of(Block::Stone));
        }
    }
}

#[test]
fn a_wire_line_loses_one_level_per_block() {
    let mut sim = Sim::new();
    platform(&mut sim, 100, -1, 10);
    sim.place(Pos::new(0, 101, 0), State::of(Block::RedstoneBlock));
    for x in 1..=8 {
        sim.place(Pos::new(x, 101, 0), State::wire(0));
    }
    sim.run(2);
    assert_eq!(sim.get(Pos::new(1, 101, 0)).power, 15);
    assert_eq!(sim.get(Pos::new(2, 101, 0)).power, 14);
    assert_eq!(sim.get(Pos::new(8, 101, 0)).power, 8);
}

#[test]
fn wire_powers_the_block_above_but_not_the_block_below() {
    let mut sim = Sim::new();
    platform(&mut sim, 100, -1, 6);
    sim.place(Pos::new(0, 101, 0), State::of(Block::RedstoneBlock));
    sim.place(Pos::new(1, 101, 0), State::wire(0));
    sim.run(2);
    assert_eq!(sim.get_signal(Pos::new(1, 101, 0), Dir::Up), 15);
    assert_eq!(sim.get_signal(Pos::new(1, 101, 0), Dir::Down), 0);
}

#[test]
fn a_torch_turns_off_two_ticks_after_it_is_powered() {
    let mut sim = Sim::new();
    platform(&mut sim, 100, -1, 6);
    sim.place(
        Pos::new(0, 101, 0),
        State::of(Block::Lever).with_prop("face", "floor").unwrap(),
    );
    sim.place(Pos::new(1, 101, 0), State::of(Block::RedstoneTorch));
    sim.place(Pos::new(2, 101, 0), State::of(Block::RedstoneLamp));
    sim.run(2);
    assert!(sim.get(Pos::new(1, 101, 0)).lit, "unpowered torch is lit");
    assert!(
        !sim.get(Pos::new(2, 101, 0)).lit,
        "a lamp placed into a running circuit waits for a neighbour change, as in the game"
    );
    sim.set_lever(Pos::new(0, 101, 0), true);
    sim.run(1);
    assert!(sim.get(Pos::new(1, 101, 0)).lit, "one tick is too early");
    sim.run(1);
    assert!(!sim.get(Pos::new(1, 101, 0)).lit, "two ticks is the delay");
    sim.set_lever(Pos::new(0, 101, 0), false);
    sim.run(2);
    assert!(sim.get(Pos::new(1, 101, 0)).lit, "and it comes back");
    assert!(
        sim.get(Pos::new(2, 101, 0)).lit,
        "the lamp follows the torch it saw change"
    );
}

#[test]
fn a_repeater_reacts_after_two_game_ticks_per_delay_step() {
    let mut sim = Sim::new();
    platform(&mut sim, 100, -1, 6);
    sim.place(
        Pos::new(0, 101, 0),
        State::of(Block::Lever)
            .with_prop("face", "floor")
            .unwrap()
            .with_prop("powered", "true")
            .unwrap(),
    );
    sim.place(Pos::new(1, 101, 0), State::wire(0));
    let repeater = State::of(Block::Repeater)
        .with_prop("facing", "east")
        .unwrap()
        .with_prop("delay", "1")
        .unwrap();
    sim.place(Pos::new(2, 101, 0), repeater);
    sim.place(Pos::new(3, 101, 0), State::of(Block::RedstoneLamp));
    sim.run(1);
    assert!(!sim.get(Pos::new(2, 101, 0)).powered, "not yet");
    sim.run(1);
    assert!(sim.get(Pos::new(2, 101, 0)).powered, "delay 1 is two ticks");
    sim.run(1);
    assert!(sim.get(Pos::new(3, 101, 0)).lit, "and it lights the lamp");
}

#[test]
fn a_comparator_carries_the_signal_it_reads() {
    let mut sim = Sim::new();
    platform(&mut sim, 100, -1, 14);
    sim.place(Pos::new(0, 101, 0), State::of(Block::RedstoneBlock));
    for x in 1..=8 {
        sim.place(Pos::new(x, 101, 0), State::wire(0));
    }
    sim.place(
        Pos::new(9, 101, 0),
        State::of(Block::Comparator)
            .with_prop("facing", "east")
            .unwrap(),
    );
    sim.place(Pos::new(10, 101, 0), State::wire(0));
    sim.run(6);
    assert_eq!(sim.get(Pos::new(8, 101, 0)).power, 8);
    assert_eq!(sim.get(Pos::new(10, 101, 0)).power, 8, "the value, not 15");
}

#[test]
fn a_comparator_in_subtract_mode_takes_the_side_input_away() {
    let mut sim = Sim::new();
    platform(&mut sim, 100, -1, 14);
    sim.place(Pos::new(0, 101, 0), State::of(Block::RedstoneBlock));
    for x in 1..=8 {
        sim.place(Pos::new(x, 101, 0), State::wire(0));
    }
    sim.place(
        Pos::new(9, 101, 0),
        State::of(Block::Comparator)
            .with_prop("facing", "east")
            .unwrap()
            .with_prop("mode", "subtract")
            .unwrap(),
    );
    sim.place(Pos::new(9, 101, 1), State::of(Block::RedstoneBlock));
    sim.place(Pos::new(10, 101, 0), State::wire(0));
    sim.run(6);
    assert_eq!(
        Sim::comparator_output_value(8, 15, Mode::Subtract, 0),
        0,
        "8 minus 15 clamps at zero"
    );
    assert_eq!(sim.get(Pos::new(10, 101, 0)).power, 0);
}

#[test]
fn wire_connections_climb_a_block_and_point_at_an_observer() {
    let mut sim = Sim::new();
    platform(&mut sim, 100, -1, 8);
    sim.place(Pos::new(3, 101, 0), State::of(Block::Stone));
    sim.place(Pos::new(1, 101, 0), State::wire(0));
    sim.place(Pos::new(2, 101, 0), State::wire(0));
    sim.place(Pos::new(3, 102, 0), State::wire(0));
    sim.run(1);
    assert_eq!(sim.get(Pos::new(2, 101, 0)).conn(Dir::East), Conn::Up);
    let mut sim = Sim::new();
    platform(&mut sim, 100, -1, 8);
    sim.place(
        Pos::new(2, 101, 0),
        State::of(Block::Observer)
            .with_prop("facing", "east")
            .unwrap(),
    );
    sim.place(Pos::new(3, 101, 0), State::wire(0));
    sim.run(1);
    assert_eq!(sim.get(Pos::new(3, 101, 0)).conn(Dir::West), Conn::Side);
}

#[test]
fn a_scenario_runs_the_way_its_operations_say() {
    let scenario = Scenario::parse(
        r#"{
          "name": "two-wires",
          "platform": {"from": [0, 0, 0], "to": [4, 0, 0], "block": "minecraft:stone"},
          "ops": [
            {"set": {"pos": [0, 1, 0], "state": {"block": "minecraft:redstone_block"}}},
            {"set": {"pos": [1, 1, 0], "state": {"block": "minecraft:redstone_wire"}}},
            {"set": {"pos": [2, 1, 0], "state": {"block": "minecraft:redstone_wire"}}},
            {"step": 2}
          ],
          "probes": [[1, 1, 0], [2, 1, 0]]
        }"#,
    )
    .expect("the scenario parses");
    let run = scenario.run();
    assert_eq!(run.snapshots.len(), 1);
    assert_eq!(run.snapshots[0].tick, 2);
    assert_eq!(run.snapshots[0].readings[0].state.power, 15);
    assert_eq!(run.snapshots[0].readings[1].state.power, 14);
}

#[test]
fn a_property_the_block_does_not_have_cannot_be_set() {
    let stone = State::of(Block::Stone);
    assert!(stone.with_prop("power", "7").is_none());
    let wire = State::wire(0);
    assert!(wire.with_prop("power", "16").is_none());
    assert_eq!(wire.with_prop("power", "7").unwrap().power, 7);
}
