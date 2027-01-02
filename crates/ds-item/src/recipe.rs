//! The crafting recipes the game ships, parsed from the data pack's own files.
//!
//! Two shapes matter for matching: the shaped recipe, whose pattern and keys say exactly where each item
//! goes, and the shapeless one, whose ingredients go anywhere. The rest of the pack's recipes - smelting,
//! stonecutting, brewing, smithing, the special crafters - are counted and named but not matched here,
//! because each is a different mechanic and pretending otherwise would be a match that means nothing.

use std::collections::BTreeMap;
use std::path::Path;

use ds_tag::TagSet;

use crate::error::ItemError;
use crate::grid::{CraftingGrid, matches};
use crate::ingredient::Ingredient;

/// What a recipe makes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecipeResult {
    item: String,
    count: u8,
}

impl RecipeResult {
    /// The item's name.
    #[must_use]
    pub fn item(&self) -> &str {
        &self.item
    }

    /// How many are made.
    #[must_use]
    pub fn count(&self) -> u8 {
        self.count
    }
}

/// A recipe whose pattern decides where the ingredients go.
#[derive(Debug, Clone)]
pub struct ShapedRecipe {
    name: String,
    pattern: Vec<String>,
    width: usize,
    height: usize,
    keys: BTreeMap<char, Ingredient>,
    result: RecipeResult,
    group: Option<String>,
}

impl ShapedRecipe {
    /// The recipe's name, which is its file's path in the data pack.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The pattern's width, which is the longest row.
    #[must_use]
    pub fn width(&self) -> usize {
        self.width
    }

    /// The pattern's height, which is how many rows it has.
    #[must_use]
    pub fn height(&self) -> usize {
        self.height
    }

    /// The pattern, row by row.
    #[must_use]
    pub fn pattern(&self) -> &[String] {
        &self.pattern
    }

    /// What one pattern character accepts.
    #[must_use]
    pub fn ingredient(&self, key: char) -> Option<&Ingredient> {
        self.keys.get(&key)
    }

    /// The keys and what they accept.
    #[must_use]
    pub fn keys(&self) -> &BTreeMap<char, Ingredient> {
        &self.keys
    }

    /// What the recipe makes.
    #[must_use]
    pub fn result(&self) -> &RecipeResult {
        &self.result
    }

    /// The recipe's group, which is how the game groups similar recipes in the book.
    #[must_use]
    pub fn group(&self) -> Option<&str> {
        self.group.as_deref()
    }

    /// Whether the recipe matches a grid.
    #[must_use]
    pub fn matches(&self, grid: &CraftingGrid<'_>, tags: &TagSet) -> bool {
        crate::grid::matches_shaped(self, grid, tags)
    }

    /// The pattern character at a position, with anything past a row's end read as a space.
    #[must_use]
    pub fn char_at(&self, x: usize, y: usize, mirrored: bool) -> char {
        let Some(row) = self.pattern.get(y) else {
            return ' ';
        };
        let characters: Vec<char> = row.chars().collect();
        let position = if mirrored {
            self.width
                .checked_sub(1)
                .and_then(|last| last.checked_sub(x))
        } else {
            Some(x)
        };
        position
            .and_then(|position| characters.get(position).copied())
            .unwrap_or(' ')
    }
}

/// A recipe whose ingredients go anywhere in the grid.
#[derive(Debug, Clone)]
pub struct ShapelessRecipe {
    name: String,
    ingredients: Vec<Ingredient>,
    result: RecipeResult,
    group: Option<String>,
}

impl ShapelessRecipe {
    /// The recipe's name, which is its file's path in the data pack.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// What the recipe accepts, one entry per item in the grid.
    #[must_use]
    pub fn ingredients(&self) -> &[Ingredient] {
        &self.ingredients
    }

    /// What the recipe makes.
    #[must_use]
    pub fn result(&self) -> &RecipeResult {
        &self.result
    }

    /// The recipe's group.
    #[must_use]
    pub fn group(&self) -> Option<&str> {
        self.group.as_deref()
    }

    /// Whether the recipe matches a grid.
    #[must_use]
    pub fn matches(&self, grid: &CraftingGrid<'_>, tags: &TagSet) -> bool {
        crate::grid::matches_shapeless(self, grid, tags)
    }
}

/// One recipe from the data pack.
#[derive(Debug, Clone)]
pub enum Recipe {
    /// A recipe with a pattern.
    Shaped(ShapedRecipe),
    /// A recipe without one.
    Shapeless(ShapelessRecipe),
    /// A recipe of another kind, kept by name and type so the pack can be counted whole.
    Other {
        /// The recipe's name.
        name: String,
        /// Its type, for example `minecraft:smelting`.
        kind: String,
    },
}

impl Recipe {
    /// The recipe's name.
    #[must_use]
    pub fn name(&self) -> &str {
        match self {
            Recipe::Shaped(recipe) => recipe.name(),
            Recipe::Shapeless(recipe) => recipe.name(),
            Recipe::Other { name, .. } => name,
        }
    }

    /// The recipe's type.
    #[must_use]
    pub fn kind(&self) -> &str {
        match self {
            Recipe::Shaped(_) => "minecraft:crafting_shaped",
            Recipe::Shapeless(_) => "minecraft:crafting_shapeless",
            Recipe::Other { kind, .. } => kind,
        }
    }

    /// What the recipe makes, if it makes anything this crate models.
    #[must_use]
    pub fn result(&self) -> Option<&RecipeResult> {
        match self {
            Recipe::Shaped(recipe) => Some(recipe.result()),
            Recipe::Shapeless(recipe) => Some(recipe.result()),
            Recipe::Other { .. } => None,
        }
    }

    /// Whether the recipe matches a grid.
    #[must_use]
    pub fn matches(&self, grid: &CraftingGrid<'_>, tags: &TagSet) -> bool {
        matches(self, grid, tags)
    }
}

/// Every recipe in the data pack.
#[derive(Debug, Clone, Default)]
pub struct RecipeBook {
    recipes: Vec<Recipe>,
}

impl RecipeBook {
    /// Read every recipe file under a directory, naming each by its path.
    pub fn load(dir: &Path) -> Result<Self, ItemError> {
        let mut paths = Vec::new();
        collect_json(dir, &mut paths)?;
        paths.sort();
        let mut files = Vec::with_capacity(paths.len());
        for path in paths {
            let name = path
                .strip_prefix(dir)
                .map_err(|_| ItemError::Shape {
                    path: path.display().to_string(),
                    message: "the recipe is not under the recipe directory".to_owned(),
                })?
                .with_extension("")
                .to_string_lossy()
                .replace('\\', "/");
            let text = std::fs::read_to_string(&path).map_err(|source| ItemError::Io {
                path: path.display().to_string(),
                source,
            })?;
            files.push((name, text));
        }
        Self::from_files(files)
    }

    /// Build a book from recipe names and their text.
    pub fn from_files<I, S, T>(files: I) -> Result<Self, ItemError>
    where
        I: IntoIterator<Item = (S, T)>,
        S: Into<String>,
        T: Into<String>,
    {
        let mut recipes = Vec::new();
        for (name, text) in files {
            recipes.push(parse_recipe(&name.into(), &text.into())?);
        }
        Ok(Self { recipes })
    }

    /// How many recipes there are.
    #[must_use]
    pub fn len(&self) -> usize {
        self.recipes.len()
    }

    /// Whether the book is empty.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.recipes.is_empty()
    }

    /// The recipes.
    pub fn recipes(&self) -> impl Iterator<Item = &Recipe> {
        self.recipes.iter()
    }

    /// How many recipes of each type there are.
    #[must_use]
    pub fn kind_counts(&self) -> BTreeMap<String, usize> {
        let mut counts = BTreeMap::new();
        for recipe in &self.recipes {
            *counts.entry(recipe.kind().to_owned()).or_insert(0) += 1;
        }
        counts
    }

    /// The first recipe the grid matches.
    #[must_use]
    pub fn matches(&self, grid: &CraftingGrid<'_>, tags: &TagSet) -> Option<&Recipe> {
        self.recipes
            .iter()
            .find(|recipe| recipe.matches(grid, tags))
    }
}

/// Parse one recipe file.
fn parse_recipe(name: &str, text: &str) -> Result<Recipe, ItemError> {
    let value: serde_json::Value = serde_json::from_str(text).map_err(|error| ItemError::Json {
        path: name.to_owned(),
        message: error.to_string(),
    })?;
    let kind = value
        .get("type")
        .and_then(serde_json::Value::as_str)
        .ok_or_else(|| ItemError::Shape {
            path: name.to_owned(),
            message: "no type".to_owned(),
        })?;
    let group = value
        .get("group")
        .and_then(serde_json::Value::as_str)
        .map(str::to_owned);
    match kind {
        "minecraft:crafting_shaped" => Ok(Recipe::Shaped(parse_shaped(name, &value, group)?)),
        "minecraft:crafting_shapeless" => {
            Ok(Recipe::Shapeless(parse_shapeless(name, &value, group)?))
        }
        other => Ok(Recipe::Other {
            name: name.to_owned(),
            kind: other.to_owned(),
        }),
    }
}

/// Parse a shaped recipe, checking that every key is used by the pattern.
fn parse_shaped(
    name: &str,
    value: &serde_json::Value,
    group: Option<String>,
) -> Result<ShapedRecipe, ItemError> {
    let rows = value
        .get("pattern")
        .and_then(serde_json::Value::as_array)
        .ok_or_else(|| ItemError::Shape {
            path: name.to_owned(),
            message: "no pattern".to_owned(),
        })?;
    let mut pattern = Vec::with_capacity(rows.len());
    for row in rows {
        pattern.push(
            row.as_str()
                .ok_or_else(|| ItemError::Shape {
                    path: name.to_owned(),
                    message: "a pattern row that is not a string".to_owned(),
                })?
                .to_owned(),
        );
    }
    if pattern.is_empty() {
        return Err(ItemError::Shape {
            path: name.to_owned(),
            message: "an empty pattern".to_owned(),
        });
    }
    let width = pattern.iter().map(String::len).max().unwrap_or(0);
    let height = pattern.len();
    let key_map = value
        .get("key")
        .and_then(serde_json::Value::as_object)
        .ok_or_else(|| ItemError::Shape {
            path: name.to_owned(),
            message: "no key".to_owned(),
        })?;
    let mut keys = BTreeMap::new();
    for (key, ingredient) in key_map {
        let mut characters = key.chars();
        let character = characters.next().ok_or_else(|| ItemError::Shape {
            path: name.to_owned(),
            message: "an empty key".to_owned(),
        })?;
        if characters.next().is_some() {
            return Err(ItemError::Shape {
                path: name.to_owned(),
                message: format!("the key {key} is more than one character"),
            });
        }
        keys.insert(character, Ingredient::parse(ingredient)?);
    }
    for character in pattern.iter().flat_map(|row| row.chars()) {
        if character != ' ' && !keys.contains_key(&character) {
            return Err(ItemError::Shape {
                path: name.to_owned(),
                message: format!("the pattern uses {character}, which has no key"),
            });
        }
    }
    for key in keys.keys() {
        let used = pattern.iter().any(|row| row.contains(*key));
        if !used {
            return Err(ItemError::Shape {
                path: name.to_owned(),
                message: format!("the key {key} is never used by the pattern"),
            });
        }
    }
    Ok(ShapedRecipe {
        name: name.to_owned(),
        pattern,
        width,
        height,
        keys,
        result: parse_result(name, value)?,
        group,
    })
}

/// Parse a shapeless recipe.
fn parse_shapeless(
    name: &str,
    value: &serde_json::Value,
    group: Option<String>,
) -> Result<ShapelessRecipe, ItemError> {
    let list = value
        .get("ingredients")
        .and_then(serde_json::Value::as_array)
        .ok_or_else(|| ItemError::Shape {
            path: name.to_owned(),
            message: "no ingredients".to_owned(),
        })?;
    let mut ingredients = Vec::with_capacity(list.len());
    for entry in list {
        ingredients.push(Ingredient::parse(entry)?);
    }
    if ingredients.is_empty() {
        return Err(ItemError::Shape {
            path: name.to_owned(),
            message: "no ingredients".to_owned(),
        });
    }
    Ok(ShapelessRecipe {
        name: name.to_owned(),
        ingredients,
        result: parse_result(name, value)?,
        group,
    })
}

/// Parse what a crafting recipe makes.
fn parse_result(name: &str, value: &serde_json::Value) -> Result<RecipeResult, ItemError> {
    let result = value.get("result").ok_or_else(|| ItemError::Shape {
        path: name.to_owned(),
        message: "no result".to_owned(),
    })?;
    let item = result
        .get("id")
        .and_then(serde_json::Value::as_str)
        .ok_or_else(|| ItemError::Shape {
            path: name.to_owned(),
            message: "the result has no id".to_owned(),
        })?;
    let count = result
        .get("count")
        .and_then(serde_json::Value::as_u64)
        .unwrap_or(1);
    Ok(RecipeResult {
        item: item.to_owned(),
        count: count as u8,
    })
}

/// Collect every `.json` file under a directory, recursively.
fn collect_json(dir: &Path, out: &mut Vec<std::path::PathBuf>) -> Result<(), ItemError> {
    let entries = std::fs::read_dir(dir).map_err(|source| ItemError::Io {
        path: dir.display().to_string(),
        source,
    })?;
    for entry in entries {
        let entry = entry.map_err(|source| ItemError::Io {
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
