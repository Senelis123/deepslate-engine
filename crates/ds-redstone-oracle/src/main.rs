//! The oracle: run redstone scenarios on the official server and record what it did.
//!
//! This crate exists so that no behaviour in `ds-redstone` has to be taken on trust. It boots the
//! official server jar for the target version in a throwaway directory, freezes the game, applies each
//! scenario's operations as the game's own commands, and reads back the state of every probed position
//! property by property. The result is a JSON file that `tests/parity.rs` compares against the engine.
//!
//! Two details make this deterministic rather than approximate:
//!
//! - **The game is frozen.** `tick freeze` stops time, and every `step` in a scenario is a `tick step`,
//!   so "three ticks later" means three ticks on both engines.
//! - **Reading is by predicate.** The game has no command that prints a block state, so each property
//!   is read by asking whether the block is in each of its possible states. A property the game does
//!   not report therefore cannot silently pass: the probe finds no matching state and says so.
//!
//! The server is never left running: it is stopped over RCON and killed if it does not stop.

mod rcon;
mod server;
mod vanilla;

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use ds_redstone::scenario::Scenario;

fn usage() -> &'static str {
    "usage: ds-redstone-oracle --scenarios <dir> --out <file> [--only <name>]\n\
     \n\
     environment:\n\
     \x20 DS_JAVA      the java binary to run (default: java)\n\
     \x20 DS_MC_JAR    the official server jar for the target version (required)\n\
     \x20 DS_MC_PORT   game port (default 25599)\n\
     \x20 DS_RCON_PORT rcon port (default 25575)"
}

fn main() -> ExitCode {
    let mut scenarios_dir: Option<PathBuf> = None;
    let mut out: Option<PathBuf> = None;
    let mut only: Option<String> = None;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--scenarios" => scenarios_dir = args.next().map(PathBuf::from),
            "--out" => out = args.next().map(PathBuf::from),
            "--only" => only = args.next(),
            "--help" | "-h" => {
                println!("{}", usage());
                return ExitCode::SUCCESS;
            }
            other => {
                eprintln!("unknown argument: {other}\n{}", usage());
                return ExitCode::FAILURE;
            }
        }
    }
    let (Some(scenarios_dir), Some(out)) = (scenarios_dir, out) else {
        eprintln!("{}", usage());
        return ExitCode::FAILURE;
    };
    match run(&scenarios_dir, &out, only.as_deref()) {
        Ok(count) => {
            println!("wrote {count} runs to {}", out.display());
            ExitCode::SUCCESS
        }
        Err(message) => {
            eprintln!("oracle failed: {message}");
            ExitCode::FAILURE
        }
    }
}

fn run(dir: &Path, out: &Path, only: Option<&str>) -> Result<usize, String> {
    let mut scenarios = Vec::new();
    let entries = std::fs::read_dir(dir).map_err(|e| format!("reading {}: {e}", dir.display()))?;
    let mut paths: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "json"))
        .collect();
    paths.sort();
    for path in paths {
        let text =
            std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        let scenario = Scenario::parse(&text).map_err(|e| format!("{}: {e}", path.display()))?;
        if only.is_some_and(|name| name != scenario.name) {
            continue;
        }
        scenarios.push(scenario);
    }
    if scenarios.is_empty() {
        return Err(format!("no scenarios in {}", dir.display()));
    }

    let mut server = server::Server::start()?;
    let mut runs = Vec::new();
    for scenario in &scenarios {
        let run = vanilla::run_scenario(&mut server, scenario).map_err(|message| {
            format!(
                "{message}\n--- server log tail ---\n{}",
                server.log_tail(15)
            )
        })?;
        runs.push(run);
    }
    server.stop();

    let mut text = String::from("{\"version\":");
    text.push_str(&ds_redstone::scenario::json_string(server.version()));
    text.push_str(",\"runs\":[");
    for (i, run) in runs.iter().enumerate() {
        if i > 0 {
            text.push(',');
        }
        text.push_str(&run.to_json());
    }
    text.push_str("]}");
    std::fs::write(out, text).map_err(|e| format!("writing {}: {e}", out.display()))?;
    Ok(runs.len())
}
