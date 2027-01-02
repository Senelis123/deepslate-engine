//! A crafting grid, and the two ways a recipe can match one.
//!
//! A shaped recipe is matched by sliding its pattern over the grid and checking every cell: the pattern's
//! cells must hold what the pattern says, and every other cell of the grid must be empty. That second half
//! is the part that is easy to miss - without it a two-by-two recipe matches inside a three-by-three grid
//! with an unrelated item in the corner. The pattern is also tried mirrored, which is how the game lets a
//! staircase pattern be laid out either way round.
//!
//! A shapeless recipe is a multiset: the grid's items must be exactly its ingredients in some order, so the
//! match is a search over which ingredient each item satisfies, not a comparison of positions.

use ds_tag::TagSet;

use crate::error::ItemError;
use crate::recipe::{Recipe, ShapedRecipe, ShapelessRecipe};

/// A crafting grid: a width, a height, and an item name or nothing in each cell.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CraftingGrid<'a> {
    width: usize,
    height: usize,
    cells: Vec<Option<&'a str>>,
}

impl<'a> CraftingGrid<'a> {
    /// A grid from cells in row-major order.
    pub fn new(
        width: usize,
        height: usize,
        cells: Vec<Option<&'a str>>,
    ) -> Result<Self, ItemError> {
        if width == 0 || height == 0 {
            return Err(ItemError::Shape {
                path: "crafting grid".to_owned(),
                message: "a grid needs a width and a height".to_owned(),
            });
        }
        if cells.len() != width * height {
            return Err(ItemError::Shape {
                path: "crafting grid".to_owned(),
                message: format!("{} cells for a {width} by {height} grid", cells.len()),
            });
        }
        Ok(Self {
            width,
            height,
            cells,
        })
    }

    /// A grid from item names in row-major order, where the empty string is an empty cell.
    pub fn from_names(width: usize, height: usize, names: &[&'a str]) -> Result<Self, ItemError> {
        let cells = names
            .iter()
            .map(|name| (!name.is_empty()).then_some(*name))
            .collect();
        Self::new(width, height, cells)
    }

    /// The grid's width.
    #[must_use]
    pub fn width(&self) -> usize {
        self.width
    }

    /// The grid's height.
    #[must_use]
    pub fn height(&self) -> usize {
        self.height
    }

    /// What is in a cell, or `None` if it is empty or outside the grid.
    #[must_use]
    pub fn cell(&self, x: usize, y: usize) -> Option<&'a str> {
        if x >= self.width || y >= self.height {
            return None;
        }
        self.cells[y * self.width + x]
    }

    /// Every item in the grid, in row-major order, with the empty cells left out.
    pub fn items(&self) -> impl Iterator<Item = &'a str> + '_ {
        self.cells.iter().filter_map(|cell| *cell)
    }

    /// Whether every cell is empty.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.cells.iter().all(Option::is_none)
    }
}

/// Whether a recipe matches a grid.
#[must_use]
pub fn matches(recipe: &Recipe, grid: &CraftingGrid<'_>, tags: &TagSet) -> bool {
    match recipe {
        Recipe::Shaped(shaped) => matches_shaped(shaped, grid, tags),
        Recipe::Shapeless(shapeless) => matches_shapeless(shapeless, grid, tags),
        Recipe::Other { .. } => false,
    }
}

/// Whether a shaped recipe matches the grid at any offset, either way round.
pub(crate) fn matches_shaped(
    recipe: &ShapedRecipe,
    grid: &CraftingGrid<'_>,
    tags: &TagSet,
) -> bool {
    if grid.width() < recipe.width() || grid.height() < recipe.height() {
        return false;
    }
    for mirrored in [false, true] {
        for y in 0..=(grid.height() - recipe.height()) {
            for x in 0..=(grid.width() - recipe.width()) {
                if fits(recipe, grid, tags, x, y, mirrored) {
                    return true;
                }
            }
        }
    }
    false
}

/// Whether the pattern, laid over the grid at an offset, is exactly the grid.
fn fits(
    recipe: &ShapedRecipe,
    grid: &CraftingGrid<'_>,
    tags: &TagSet,
    offset_x: usize,
    offset_y: usize,
    mirrored: bool,
) -> bool {
    for y in 0..grid.height() {
        for x in 0..grid.width() {
            let inside = x >= offset_x
                && y >= offset_y
                && x - offset_x < recipe.width()
                && y - offset_y < recipe.height();
            let pattern = if inside {
                recipe.char_at(x - offset_x, y - offset_y, mirrored)
            } else {
                ' '
            };
            let cell = grid.cell(x, y);
            if pattern == ' ' {
                if cell.is_some() {
                    return false;
                }
                continue;
            }
            let Some(item) = cell else {
                return false;
            };
            let Some(ingredient) = recipe.ingredient(pattern) else {
                return false;
            };
            if !ingredient.matches(item, tags) {
                return false;
            }
        }
    }
    true
}

/// Whether the grid's items are exactly the recipe's ingredients, in some order.
pub(crate) fn matches_shapeless(
    recipe: &ShapelessRecipe,
    grid: &CraftingGrid<'_>,
    tags: &TagSet,
) -> bool {
    let items: Vec<&str> = grid.items().collect();
    if items.len() != recipe.ingredients().len() {
        return false;
    }
    let mut used = vec![false; items.len()];
    assign(recipe.ingredients(), 0, &items, &mut used, tags)
}

/// Try to give every ingredient one of the items that is not spoken for.
fn assign(
    ingredients: &[crate::ingredient::Ingredient],
    index: usize,
    items: &[&str],
    used: &mut [bool],
    tags: &TagSet,
) -> bool {
    if index == ingredients.len() {
        return true;
    }
    for (position, item) in items.iter().enumerate() {
        if used[position] || !ingredients[index].matches(item, tags) {
            continue;
        }
        used[position] = true;
        if assign(ingredients, index + 1, items, used, tags) {
            return true;
        }
        used[position] = false;
    }
    false
}
