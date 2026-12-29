//! The differential harness.
//!
//! The rule this crate enforces is the one that matters most in the whole project: a difference
//! between our server and the reference is a failure unless it is written down, with a reason, in
//! `known-differences.json`. A difference that is written down but no longer happens is also
//! reported, because a stale exemption silently widens over time.
//!
//! Observations are plain `path = value` pairs so that any scenario can produce them: a block
//! state after a redstone pulse, a packet's bytes, a chunk's hash, an entity's position.

use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

/// One observed fact: a stable path and the value seen there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Observation {
    pub path: String,
    pub value: String,
}

impl Observation {
    /// Convenience constructor.
    #[must_use]
    pub fn new(path: impl Into<String>, value: impl Into<String>) -> Self {
        Self {
            path: path.into(),
            value: value.into(),
        }
    }
}

/// An accepted difference, with the reason it is accepted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KnownDifference {
    pub path: String,
    pub reason: String,
}

/// A difference between the reference and us.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mismatch {
    pub path: String,
    pub reference: String,
    pub ours: String,
}

/// What the comparison found.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DiffReport {
    pub compared: usize,
    pub matched: usize,
    /// Differences that are not in the known list: these fail the run.
    pub undocumented: Vec<Mismatch>,
    /// Differences that are in the known list: these are reported but do not fail the run.
    pub documented: Vec<Mismatch>,
    /// Paths in the known list that no longer differ: the exemption is stale.
    pub stale: Vec<String>,
}

impl DiffReport {
    /// Whether the run passes. Only undocumented differences fail it.
    #[must_use]
    pub fn passes(&self) -> bool {
        self.undocumented.is_empty()
    }

    /// A one-line summary for CI output.
    #[must_use]
    pub fn summary(&self) -> String {
        format!(
            "compared {} observations, {} matched, {} undocumented differences, {} documented, {} stale exemptions",
            self.compared,
            self.matched,
            self.undocumented.len(),
            self.documented.len(),
            self.stale.len()
        )
    }
}

/// Read `known-differences.json`. The file is a list of objects with `path` and `reason`.
pub fn parse_known_differences(json: &str) -> Result<Vec<KnownDifference>, String> {
    let value: Value = serde_json::from_str(json).map_err(|e| format!("invalid JSON: {e}"))?;
    let entries = value
        .as_array()
        .ok_or_else(|| "expected a JSON array".to_owned())?;
    let mut out = Vec::new();
    for (index, entry) in entries.iter().enumerate() {
        let path = entry
            .get("path")
            .and_then(Value::as_str)
            .ok_or_else(|| format!("entry {index} has no string `path`"))?;
        let reason = entry
            .get("reason")
            .and_then(Value::as_str)
            .ok_or_else(|| format!("entry {index} has no string `reason`"))?;
        if reason.trim().is_empty() {
            return Err(format!("entry {index} has an empty reason"));
        }
        out.push(KnownDifference {
            path: path.to_owned(),
            reason: reason.to_owned(),
        });
    }
    Ok(out)
}

/// Compare the reference observations with ours.
#[must_use]
pub fn diff(
    reference: &[Observation],
    ours: &[Observation],
    known: &[KnownDifference],
) -> DiffReport {
    let ours_by_path: BTreeMap<&str, &str> = ours
        .iter()
        .map(|o| (o.path.as_str(), o.value.as_str()))
        .collect();
    let reference_paths: BTreeSet<&str> = reference.iter().map(|o| o.path.as_str()).collect();
    let known_paths: BTreeMap<&str, &str> = known
        .iter()
        .map(|k| (k.path.as_str(), k.reason.as_str()))
        .collect();

    let mut report = DiffReport::default();
    let mut differing: BTreeSet<String> = BTreeSet::new();

    for observation in reference {
        report.compared += 1;
        match ours_by_path.get(observation.path.as_str()) {
            Some(actual) if *actual == observation.value => report.matched += 1,
            Some(actual) => {
                differing.insert(observation.path.clone());
                let mismatch = Mismatch {
                    path: observation.path.clone(),
                    reference: observation.value.clone(),
                    ours: (*actual).to_owned(),
                };
                if known_paths.contains_key(observation.path.as_str()) {
                    report.documented.push(mismatch);
                } else {
                    report.undocumented.push(mismatch);
                }
            }
            None => {
                differing.insert(observation.path.clone());
                let mismatch = Mismatch {
                    path: observation.path.clone(),
                    reference: observation.value.clone(),
                    ours: "<missing>".to_owned(),
                };
                if known_paths.contains_key(observation.path.as_str()) {
                    report.documented.push(mismatch);
                } else {
                    report.undocumented.push(mismatch);
                }
            }
        }
    }

    // A path we observed that the reference did not is also a difference: it means we invented
    // something the reference does not do.
    for observation in ours {
        if !reference_paths.contains(observation.path.as_str()) {
            let mismatch = Mismatch {
                path: observation.path.clone(),
                reference: "<missing>".to_owned(),
                ours: observation.value.clone(),
            };
            if known_paths.contains_key(observation.path.as_str()) {
                report.documented.push(mismatch);
            } else {
                report.undocumented.push(mismatch);
            }
        }
    }

    for known_difference in known {
        if !differing.contains(known_difference.path.as_str()) {
            report.stale.push(known_difference.path.clone());
        }
    }
    report
}
