//! Booting and stopping the official server for a measurement run.
//!
//! The server runs in a throwaway directory with a flat void world, no players, no structures and the
//! watchdog disabled (a frozen game must not look like a hung one). The EULA is accepted inside that
//! throwaway directory only; nothing here writes an `eula.txt` anywhere that outlives the run, and the
//! acceptance is the repository owner's, given for test servers and recorded in the project's CI
//! configuration.

use std::io::{Read, Write};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use crate::rcon::Rcon;

/// How long to wait for the server to open its console.
const STARTUP_TIMEOUT: Duration = Duration::from_secs(120);

/// A running server with an open console.
#[derive(Debug)]
pub struct Server {
    process: Child,
    rcon: Rcon,
    dir: PathBuf,
    version: String,
    log: PathBuf,
}

impl Server {
    /// Start a server and wait for its console.
    pub fn start() -> Result<Self, String> {
        let jar = std::env::var("DS_MC_JAR")
            .map_err(|_| "DS_MC_JAR is not set: point it at the official server jar".to_owned())?;
        if !std::path::Path::new(&jar).is_file() {
            return Err(format!("DS_MC_JAR is not a file: {jar}"));
        }
        let java = std::env::var("DS_JAVA").unwrap_or_else(|_| "java".to_owned());
        let port = std::env::var("DS_MC_PORT").unwrap_or_else(|_| "25599".to_owned());
        let rcon_port: u16 = std::env::var("DS_RCON_PORT")
            .ok()
            .and_then(|value| value.parse().ok())
            .unwrap_or(25575);
        let password = "deepslate-redstone-oracle";

        let dir = std::env::temp_dir().join(format!("ds-redstone-oracle-{}", std::process::id()));
        if dir.exists() {
            std::fs::remove_dir_all(&dir)
                .map_err(|e| format!("clearing {}: {e}", dir.display()))?;
        }
        std::fs::create_dir_all(&dir).map_err(|e| format!("creating {}: {e}", dir.display()))?;
        let eula = dir.join("eula.txt");
        let mut file = std::fs::File::create(&eula).map_err(|e| format!("writing eula: {e}"))?;
        writeln!(file, "eula=true").map_err(|e| format!("writing eula: {e}"))?;
        let properties = format!(
            "online-mode=false\n\
             server-port={port}\n\
             rcon.port={rcon_port}\n\
             rcon.password={password}\n\
             enable-rcon=true\n\
             level-name=world\n\
             level-type=minecraft:flat\n\
             spawn-protection=0\n\
             max-players=1\n\
             view-distance=2\n\
             simulation-distance=2\n\
             sync-chunk-writes=true\n\
             max-tick-time=-1\n\
             allow-nether=false\n\
             enable-command-block=true\n\
             gamemode=creative\n\
             difficulty=peaceful\n\
             spawn-monsters=false\n\
             spawn-npcs=false\n\
             spawn-animals=false\n\
             generate-structures=false\n"
        );
        std::fs::write(dir.join("server.properties"), properties)
            .map_err(|e| format!("writing server.properties: {e}"))?;
        let log = dir.join("server.log");
        let out = std::fs::File::create(&log).map_err(|e| format!("creating the log: {e}"))?;
        let err = out
            .try_clone()
            .map_err(|e| format!("duplicating the log: {e}"))?;
        let process = Command::new(&java)
            .arg("-Xms384M")
            .arg("-Xmx700M")
            .arg("-jar")
            .arg(&jar)
            .arg("nogui")
            .current_dir(&dir)
            .stdin(Stdio::null())
            .stdout(Stdio::from(out))
            .stderr(Stdio::from(err))
            .spawn()
            .map_err(|e| format!("starting {java}: {e}"))?;

        let deadline = Instant::now() + STARTUP_TIMEOUT;
        let mut rcon = None;
        while Instant::now() < deadline {
            if let Ok(client) = Rcon::connect(rcon_port, password) {
                rcon = Some(client);
                break;
            }
            std::thread::sleep(Duration::from_millis(400));
        }
        let Some(rcon) = rcon else {
            let tail = std::fs::read_to_string(&log).unwrap_or_default();
            return Err(format!(
                "the server did not open its console in time; log tail:\n{}",
                tail.lines().rev().take(20).collect::<Vec<_>>().join("\n")
            ));
        };
        let mut server = Self {
            process,
            rcon,
            dir,
            version: String::new(),
            log,
        };
        let version = server.command("version").unwrap_or_default();
        server.version = parse_version(&version);
        Ok(server)
    }

    /// Send one command and return its answer.
    pub fn command(&mut self, command: &str) -> Result<String, String> {
        self.rcon.command(command)
    }

    /// The server's version string, as the `version` command reports it.
    #[must_use]
    pub fn version(&self) -> &str {
        &self.version
    }

    /// The last lines of the server log, for a failure report.
    #[must_use]
    pub fn log_tail(&self, lines: usize) -> String {
        let mut text = String::new();
        if let Ok(mut file) = std::fs::File::open(&self.log) {
            let _ = file.read_to_string(&mut text);
        }
        text.lines()
            .rev()
            .take(lines)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// Stop the server: ask it to shut down, then make sure it did.
    pub fn stop(&mut self) {
        let _ = self.rcon.command("stop");
        let deadline = Instant::now() + Duration::from_secs(30);
        while Instant::now() < deadline {
            match self.process.try_wait() {
                Ok(Some(_)) => return,
                Ok(None) => std::thread::sleep(Duration::from_millis(200)),
                Err(_) => break,
            }
        }
        let _ = self.process.kill();
        let _ = self.process.wait();
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.stop();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// The version out of the `version` command's answer, e.g. `26.4.1`.
fn parse_version(answer: &str) -> String {
    // "Starting minecraft server version 26.4.1" or "This server is running Minecraft server version 26.4.1".
    for line in answer.lines() {
        for word in line.split_whitespace() {
            let word = word.trim_matches(|c: char| !c.is_ascii_digit() && c != '.');
            let mut parts = word.split('.');
            if parts.clone().count() >= 2
                && parts.all(|part| !part.is_empty() && part.chars().all(|c| c.is_ascii_digit()))
            {
                return word.to_owned();
            }
        }
    }
    answer.trim().to_owned()
}
