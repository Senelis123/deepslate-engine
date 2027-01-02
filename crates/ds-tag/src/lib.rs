//! The game's tags: a named set of blocks or items, including tags that name other tags.
//!
//! A tag is a closure, not a list. `#minecraft:planks` holds every plank, and its file names other tags
//! rather than only blocks, so the set a tag stands for can only be answered once every reference has
//! been followed. This crate reads the files, follows the references, refuses a cycle instead of
//! recursing forever, and reports every reference that points at a tag no file defines - which in the
//! game is a broken data pack, not an empty set.
//!
//! The tag path is the file's path under the kind directory: `mineable/pickaxe.json` is
//! `minecraft:mineable/pickaxe`, because the game's tag ids carry slashes and a loader that flattened
//! them would silently merge two tags into one.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::path::{Path, PathBuf};

/// What can go wrong reading a tag directory.
#[derive(Debug)]
pub enum TagError {
    /// A file could not be read.
    Io {
        /// The file.
        path: String,
        /// Why it could not be read.
        source: std::io::Error,
    },
    /// A file was not JSON.
    Json {
        /// The file.
        path: String,
        /// The parser's message.
        message: String,
    },
    /// A file parsed but was not a tag.
    Shape {
        /// The file.
        path: String,
        /// What was wrong with it.
        message: String,
    },
    /// Two tags name each other, directly or through a chain.
    Cycle {
        /// The references that close the loop, in order, starting and ending with the same tag.
        cycle: Vec<String>,
    },
}

impl fmt::Display for TagError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            TagError::Io { path, source } => write!(f, "{path}: {source}"),
            TagError::Json { path, message } | TagError::Shape { path, message } => {
                write!(f, "{path}: {message}")
            }
            TagError::Cycle { cycle } => {
                write!(f, "a tag cycle: {}", cycle.join(" -> "))
            }
        }
    }
}

impl std::error::Error for TagError {}

/// One entry in a tag file.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Entry {
    /// The name, without the `#` that marks a tag reference.
    name: String,
    /// Whether the entry names a tag rather than a block or an item.
    is_tag: bool,
    /// Whether a missing tag is an error; `required: false` makes the entry optional.
    required: bool,
}

/// A tag file as it was read, kept so a cycle can name the files it went through.
#[derive(Debug, Clone)]
struct TagFile {
    entries: Vec<Entry>,
}

/// The resolved tags of one kind - blocks, or items.
#[derive(Debug, Clone, Default)]
pub struct TagSet {
    /// Tag name to the names it holds, nested tags already expanded, in sorted order.
    members: BTreeMap<String, BTreeSet<String>>,
    /// Tags that a file references but no file defines.
    missing: BTreeSet<String>,
}

impl TagSet {
    /// Read every `.json` file under `dir`, naming them `namespace:<path without .json>`.
    pub fn load(dir: &Path, namespace: &str) -> Result<Self, TagError> {
        let mut files = BTreeMap::new();
        let mut paths = Vec::new();
        collect_json(dir, &mut paths)?;
        paths.sort();
        for path in paths {
            let relative = path
                .strip_prefix(dir)
                .map_err(|_| TagError::Shape {
                    path: path.display().to_string(),
                    message: "the file is not under the tag directory".to_owned(),
                })?
                .with_extension("");
            let name = format!(
                "{namespace}:{}",
                relative.to_string_lossy().replace('\\', "/")
            );
            let text = std::fs::read_to_string(&path).map_err(|source| TagError::Io {
                path: path.display().to_string(),
                source,
            })?;
            files.insert(name, parse_file(&path.display().to_string(), &text)?);
        }
        Self::resolve(&files)
    }

    /// Build a set from tag name and file text, for tests and for a data pack held in memory.
    pub fn from_files<I, S, T>(files: I) -> Result<Self, TagError>
    where
        I: IntoIterator<Item = (S, T)>,
        S: Into<String>,
        T: Into<String>,
    {
        let mut parsed = BTreeMap::new();
        for (name, text) in files {
            let name = name.into();
            let text = text.into();
            parsed.insert(name.clone(), parse_file(&name, &text)?);
        }
        Self::resolve(&parsed)
    }

    /// Follow every reference in every tag.
    fn resolve(files: &BTreeMap<String, TagFile>) -> Result<Self, TagError> {
        let mut members: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        let mut missing: BTreeSet<String> = BTreeSet::new();
        let mut stack: Vec<String> = Vec::new();
        let names: Vec<String> = files.keys().cloned().collect();
        for name in names {
            resolve_one(&name, files, &mut members, &mut missing, &mut stack)?;
        }
        Ok(Self { members, missing })
    }

    /// How many tags there are.
    #[must_use]
    pub fn len(&self) -> usize {
        self.members.len()
    }

    /// Whether there are no tags at all.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.members.is_empty()
    }

    /// The tag names, sorted.
    pub fn names(&self) -> impl Iterator<Item = &String> {
        self.members.keys()
    }

    /// Everything one tag holds, with nested tags expanded, or `None` if there is no such tag.
    #[must_use]
    pub fn members(&self, tag: &str) -> Option<&BTreeSet<String>> {
        self.members.get(tag)
    }

    /// Whether a tag holds a name.
    #[must_use]
    pub fn contains(&self, tag: &str, name: &str) -> bool {
        self.members.get(tag).is_some_and(|set| set.contains(name))
    }

    /// Tags referenced by a file that no file defines.
    #[must_use]
    pub fn missing(&self) -> &BTreeSet<String> {
        &self.missing
    }

    /// The total number of memberships across every tag, nested entries counted once per tag.
    #[must_use]
    pub fn total_members(&self) -> usize {
        self.members.values().map(BTreeSet::len).sum()
    }
}

/// Follow one tag's references, memoising the answer.
fn resolve_one(
    name: &str,
    files: &BTreeMap<String, TagFile>,
    members: &mut BTreeMap<String, BTreeSet<String>>,
    missing: &mut BTreeSet<String>,
    stack: &mut Vec<String>,
) -> Result<BTreeSet<String>, TagError> {
    if let Some(done) = members.get(name) {
        return Ok(done.clone());
    }
    if let Some(position) = stack.iter().position(|entry| entry == name) {
        let mut cycle: Vec<String> = stack[position..].to_vec();
        cycle.push(name.to_owned());
        return Err(TagError::Cycle { cycle });
    }
    let Some(file) = files.get(name) else {
        missing.insert(name.to_owned());
        return Ok(BTreeSet::new());
    };
    stack.push(name.to_owned());
    let mut set: BTreeSet<String> = BTreeSet::new();
    for entry in &file.entries {
        if entry.is_tag {
            match files.get(&entry.name) {
                Some(_) => set.extend(resolve_one(&entry.name, files, members, missing, stack)?),
                None => {
                    if entry.required {
                        missing.insert(entry.name.clone());
                    }
                }
            }
        } else {
            set.insert(entry.name.clone());
        }
    }
    stack.pop();
    members.insert(name.to_owned(), set.clone());
    Ok(set)
}

/// Parse one tag file.
fn parse_file(path: &str, text: &str) -> Result<TagFile, TagError> {
    let value: serde_json::Value = serde_json::from_str(text).map_err(|e| TagError::Json {
        path: path.to_owned(),
        message: e.to_string(),
    })?;
    let values = value
        .get("values")
        .and_then(serde_json::Value::as_array)
        .ok_or_else(|| TagError::Shape {
            path: path.to_owned(),
            message: "no values list".to_owned(),
        })?;
    let mut entries = Vec::with_capacity(values.len());
    for value in values {
        entries.push(parse_entry(path, value)?);
    }
    Ok(TagFile { entries })
}

/// Parse one entry: a bare name, `#name` for a tag, or an object with `id` and `required`.
fn parse_entry(path: &str, value: &serde_json::Value) -> Result<Entry, TagError> {
    if let Some(text) = value.as_str() {
        return entry_from_name(path, text, true);
    }
    let object = value.as_object().ok_or_else(|| TagError::Shape {
        path: path.to_owned(),
        message: format!("a tag entry that is neither a string nor an object: {value}"),
    })?;
    let id = object
        .get("id")
        .and_then(serde_json::Value::as_str)
        .ok_or_else(|| TagError::Shape {
            path: path.to_owned(),
            message: "a tag entry with no id".to_owned(),
        })?;
    let required = object
        .get("required")
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(true);
    entry_from_name(path, id, required)
}

/// Split the `#` that marks a tag reference, and insist on a namespace.
fn entry_from_name(path: &str, text: &str, required: bool) -> Result<Entry, TagError> {
    let (is_tag, name) = match text.strip_prefix('#') {
        Some(rest) => (true, rest),
        None => (false, text),
    };
    if !name.contains(':') {
        return Err(TagError::Shape {
            path: path.to_owned(),
            message: format!("{name} has no namespace"),
        });
    }
    Ok(Entry {
        name: name.to_owned(),
        is_tag,
        required,
    })
}

/// Collect every `.json` file under a directory, recursively.
fn collect_json(dir: &Path, out: &mut Vec<PathBuf>) -> Result<(), TagError> {
    let entries = std::fs::read_dir(dir).map_err(|source| TagError::Io {
        path: dir.display().to_string(),
        source,
    })?;
    for entry in entries {
        let entry = entry.map_err(|source| TagError::Io {
            path: dir.display().to_string(),
            source,
        })?;
        let path = entry.path();
        if path.is_dir() {
            collect_json(&path, out)?;
        } else if path
            .extension()
            .is_some_and(|extension| extension == "json")
        {
            out.push(path);
        }
    }
    Ok(())
}
