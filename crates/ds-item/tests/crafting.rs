//! Recipes: parsing, and the two ways a grid can match one.

use ds_item::{CraftingGrid, ItemError, Recipe, RecipeBook};
use ds_tag::TagSet;

fn tags() -> TagSet {
    TagSet::from_files([
        (
            "minecraft:planks",
            r#"{"values": ["minecraft:oak_planks", "minecraft:birch_planks"]}"#,
        ),
        (
            "minecraft:logs",
            r#"{"values": ["minecraft:oak_log", "minecraft:birch_log"]}"#,
        ),
    ])
    .expect("the tags resolve")
}

fn book() -> RecipeBook {
    RecipeBook::from_files([
        (
            "stick",
            r##"{"type": "minecraft:crafting_shaped", "group": "sticks",
                 "key": {"#": "#minecraft:planks"}, "pattern": ["#", "#"],
                 "result": {"count": 4, "id": "minecraft:stick"}}"##,
        ),
        (
            "oak_planks",
            r##"{"type": "minecraft:crafting_shapeless", "group": "planks",
                 "ingredients": ["#minecraft:logs"],
                 "result": {"count": 4, "id": "minecraft:oak_planks"}}"##,
        ),
        (
            "oak_stairs",
            r####"{"type": "minecraft:crafting_shaped", "group": "wooden_stairs",
                 "key": {"#": "minecraft:oak_planks"},
                 "pattern": ["#  ", "## ", "###"],
                 "result": {"count": 4, "id": "minecraft:oak_stairs"}}"####,
        ),
        (
            "smelt_stone",
            r#"{"type": "minecraft:smelting", "ingredient": "minecraft:cobblestone",
                 "result": {"id": "minecraft:stone"}}"#,
        ),
    ])
    .expect("the recipes parse")
}

#[test]
fn the_book_parses_every_recipe_and_names_what_it_cannot_match() {
    let book = book();
    assert_eq!(book.len(), 4);
    let counts = book.kind_counts();
    assert_eq!(counts["minecraft:crafting_shaped"], 2);
    assert_eq!(counts["minecraft:crafting_shapeless"], 1);
    assert_eq!(counts["minecraft:smelting"], 1);
    let names: Vec<&str> = book.recipes().map(Recipe::name).collect();
    assert_eq!(names, ["stick", "oak_planks", "oak_stairs", "smelt_stone"]);
}

#[test]
fn a_shaped_recipe_matches_where_its_pattern_is() {
    let book = book();
    let tags = tags();
    let grid = CraftingGrid::from_names(
        3,
        3,
        &[
            "",
            "",
            "",
            "minecraft:oak_planks",
            "",
            "",
            "minecraft:oak_planks",
            "",
            "",
        ],
    )
    .expect("a grid");
    let recipe = book
        .matches(&grid, &tags)
        .expect("the sticks recipe matches");
    assert_eq!(recipe.name(), "stick");
    assert_eq!(recipe.result().expect("a result").count(), 4);
}

#[test]
fn a_shaped_recipe_matches_through_a_tag() {
    let book = book();
    let tags = tags();
    let grid = CraftingGrid::from_names(
        3,
        3,
        &[
            "",
            "",
            "",
            "minecraft:birch_planks",
            "",
            "",
            "minecraft:oak_planks",
            "",
            "",
        ],
    )
    .expect("a grid");
    assert_eq!(
        book.matches(&grid, &tags).map(Recipe::name),
        Some("stick"),
        "the tag brings the birch planks in"
    );
}

#[test]
fn an_item_outside_the_pattern_stops_a_shaped_match() {
    let book = book();
    let tags = tags();
    let grid = CraftingGrid::from_names(
        3,
        3,
        &[
            "minecraft:stone",
            "",
            "",
            "minecraft:oak_planks",
            "",
            "",
            "minecraft:oak_planks",
            "",
            "",
        ],
    )
    .expect("a grid");
    assert!(
        book.matches(&grid, &tags).is_none(),
        "a one-wide pattern in a three-wide grid must leave the other columns empty"
    );
}

#[test]
fn a_shaped_recipe_matches_mirrored() {
    let book = book();
    let tags = tags();
    let grid = CraftingGrid::from_names(
        3,
        3,
        &[
            "",
            "",
            "minecraft:oak_planks",
            "",
            "minecraft:oak_planks",
            "minecraft:oak_planks",
            "minecraft:oak_planks",
            "minecraft:oak_planks",
            "minecraft:oak_planks",
        ],
    )
    .expect("a grid");
    assert_eq!(
        book.matches(&grid, &tags).map(Recipe::name),
        Some("oak_stairs"),
        "the staircase laid the other way round is the same recipe"
    );
}

#[test]
fn a_shapeless_recipe_matches_in_any_order_and_needs_every_slot() {
    let book = book();
    let tags = tags();
    let one = CraftingGrid::from_names(2, 2, &["minecraft:oak_log", "", "", ""]).expect("a grid");
    assert_eq!(
        book.matches(&one, &tags).map(Recipe::name),
        Some("oak_planks")
    );
    let two = CraftingGrid::from_names(2, 2, &["minecraft:oak_log", "minecraft:oak_log", "", ""])
        .expect("a grid");
    assert!(
        book.matches(&two, &tags).is_none(),
        "two logs are not one log"
    );
}

#[test]
fn an_empty_grid_matches_nothing() {
    let book = book();
    let tags = tags();
    let empty = CraftingGrid::from_names(3, 3, &[""; 9]).expect("a grid");
    assert!(empty.is_empty());
    assert!(book.matches(&empty, &tags).is_none());
}

#[test]
fn a_grid_that_is_not_the_shape_it_claims_is_refused() {
    assert!(CraftingGrid::from_names(3, 3, &[""; 8]).is_err());
    assert!(CraftingGrid::from_names(0, 3, &[]).is_err());
}

#[test]
fn a_pattern_character_with_no_key_is_refused() {
    let result = RecipeBook::from_files([(
        "bad",
        r###"{"type": "minecraft:crafting_shaped", "key": {"#": "minecraft:oak_planks"},
             "pattern": ["##", "#X"], "result": {"id": "minecraft:stick"}}"###,
    )]);
    assert!(matches!(result, Err(ItemError::Shape { .. })));
}

#[test]
fn a_key_the_pattern_never_uses_is_refused() {
    let result = RecipeBook::from_files([(
        "bad",
        r###"{"type": "minecraft:crafting_shaped",
             "key": {"#": "minecraft:oak_planks", "X": "minecraft:stick"},
             "pattern": ["##"], "result": {"id": "minecraft:stick"}}"###,
    )]);
    assert!(matches!(result, Err(ItemError::Shape { .. })));
}

#[test]
fn a_recipe_with_no_result_is_refused() {
    let result = RecipeBook::from_files([(
        "bad",
        r#"{"type": "minecraft:crafting_shapeless", "ingredients": ["minecraft:oak_log"]}"#,
    )]);
    assert!(matches!(result, Err(ItemError::Shape { .. })));
}

#[test]
fn a_recipe_with_no_type_is_refused() {
    let result = RecipeBook::from_files([("bad", r#"{"ingredients": []}"#)]);
    assert!(matches!(result, Err(ItemError::Shape { .. })));
}
