//! The measurement: every scenario, run on the official server and on this engine, compared.
//!
//! The test is data-gated the way the worldgen fixtures are: without a server jar it cannot decide
//! anything, so it says so and passes. With `DS_REQUIRE_ORACLE=1` set, a missing jar is a failure
//! instead, which is how CI proves the comparison actually ran rather than being skipped.

use std::path::PathBuf;
use std::process::Command;

use ds_redstone::scenario::{Difference, Scenario, compare, runs_from_json};
use ds_redstone::state::Pos;

fn scenarios_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("ds-redstone")
        .join("scenarios")
}

#[test]
fn every_scenario_agrees_with_the_game() {
    if std::env::var("DS_MC_JAR").is_err() {
        assert!(
            std::env::var("DS_REQUIRE_ORACLE").is_err(),
            "DS_REQUIRE_ORACLE is set but DS_MC_JAR is not: the comparison cannot run"
        );
        eprintln!("skipped: DS_MC_JAR is not set, so the game cannot be asked");
        return;
    }
    let out = std::env::temp_dir().join(format!("ds-redstone-parity-{}.json", std::process::id()));
    let status = Command::new(env!("CARGO_BIN_EXE_ds-redstone-oracle"))
        .arg("--scenarios")
        .arg(scenarios_dir())
        .arg("--out")
        .arg(&out)
        .status()
        .expect("running the oracle");
    assert!(status.success(), "the oracle exited with {status}");
    let text = std::fs::read_to_string(&out).expect("reading the oracle report");
    let runs = runs_from_json(&text).expect("parsing the oracle report");

    let mut differences = Vec::new();
    let mut checked = 0usize;
    let mut entries: Vec<PathBuf> = std::fs::read_dir(scenarios_dir())
        .expect("listing the scenarios")
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "json"))
        .collect();
    entries.sort();
    for path in entries {
        let scenario =
            Scenario::parse(&std::fs::read_to_string(&path).expect("reading a scenario"))
                .expect("parsing a scenario");
        let Some(expected) = runs.iter().find(|run| run.name == scenario.name) else {
            differences.push(Difference {
                scenario: scenario.name.clone(),
                snapshot: 0,
                tick: 0,
                pos: Pos::default(),
                property: "run".to_owned(),
                expected: "the game ran it".to_owned(),
                actual: "no run in the report".to_owned(),
            });
            continue;
        };
        let actual = scenario.run();
        checked += expected
            .snapshots
            .iter()
            .map(|snapshot| snapshot.readings.len())
            .sum::<usize>();
        differences.extend(compare(expected, &actual));
    }
    let _ = std::fs::remove_file(&out);
    for difference in &differences {
        eprintln!("{difference}");
    }
    eprintln!(
        "{checked} positions compared, {} differences",
        differences.len()
    );
    assert!(differences.is_empty(), "{} differences", differences.len());
}
