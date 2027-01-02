//! Items and recipes against the game's own reports.
//!
//! The count checks are the link between this crate and the version it claims to model. The matching checks
//! are stronger: every one of the 1,223 crafting recipes is given a grid built from its own pattern and must
//! match it, which is a test of the offset arithmetic, the mirroring and the "every other cell is empty" rule
//! at once, on the game's own data rather than on a recipe written to fit the code.

use std::path::PathBuf;

use ds_item::{CraftingGrid, Ingredient, ItemRegistry, Recipe, RecipeBook};
use ds_tag::TagSet;

fn fixtures() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/vanilla-26.4.1")
}

fn items() -> ItemRegistry {
    ItemRegistry::load(&fixtures()).expect("the item report loads")
}

fn tags() -> TagSet {
    TagSet::load(&fixtures().join("tags/item"), "minecraft").expect("the item tags load")
}

fn book() -> RecipeBook {
    RecipeBook::load(&fixtures().join("recipes")).expect("the recipes load")
}

#[test]
#[ignore = "needs the generated vanilla fixtures: bash scripts/fetch-vanilla-fixtures.sh"]
fn the_item_count_and_ids_are_the_games() {
    let registry = items();
    assert_eq!(registry.len(), 1686, "the item registry changed size");
    assert_eq!(
        registry
            .item_by_id(ds_item::ItemId::new(0))
            .map(ds_item::Item::name),
        Some("minecraft:air"),
        "air is item zero"
    );
    for (index, item) in registry.items().enumerate() {
        assert_eq!(
            item.protocol_id() as usize,
            index,
            "{} is out of order",
            item.name()
        );
    }
}

#[test]
#[ignore = "needs the generated vanilla fixtures: bash scripts/fetch-vanilla-fixtures.sh"]
fn the_components_that_decide_how_a_stack_behaves_are_the_games() {
    let registry = items();
    let mut sizes = std::collections::BTreeMap::new();
    let mut damage = 0;
    let mut food = 0;
    let mut tools = 0;
    let mut equippable = 0;
    let mut remainders = 0;
    for item in registry.items() {
        *sizes.entry(item.max_stack_size()).or_insert(0) += 1;
        damage += usize::from(item.max_damage().is_some());
        food += usize::from(item.food().is_some());
        tools += usize::from(item.tool().is_some());
        equippable += usize::from(item.equippable().is_some());
        remainders += usize::from(item.use_remainder().is_some());
    }
    assert_eq!(
        sizes,
        [(1, 249), (16, 69), (64, 1368)].into_iter().collect(),
        "the stack sizes changed"
    );
    assert_eq!(damage, 84, "the number of items that take damage changed");
    assert_eq!(food, 44, "the number of foods changed");
    assert_eq!(tools, 38, "the number of tools changed");
    assert_eq!(equippable, 84, "the number of equippable items changed");
    assert_eq!(
        remainders, 7,
        "the number of items with a use remainder changed"
    );
}

#[test]
#[ignore = "needs the generated vanilla fixtures: bash scripts/fetch-vanilla-fixtures.sh"]
fn the_items_a_player_notices_have_the_numbers_the_game_gives_them() {
    let registry = items();
    assert_eq!(
        registry
            .item("minecraft:ender_pearl")
            .expect("a pearl")
            .max_stack_size(),
        16
    );
    assert_eq!(
        registry
            .item("minecraft:diamond_pickaxe")
            .expect("a pickaxe")
            .max_damage(),
        Some(1561)
    );
    let apple = registry.item("minecraft:apple").expect("an apple");
    assert_eq!(apple.food().expect("food").nutrition, 4);
    assert_eq!(
        registry
            .item("minecraft:water_bucket")
            .expect("a bucket")
            .max_stack_size(),
        1
    );
    assert_eq!(
        registry
            .item("minecraft:elytra")
            .expect("an elytra")
            .equippable(),
        Some("chest")
    );
    assert_eq!(
        registry
            .item("minecraft:honey_bottle")
            .expect("a bottle")
            .use_remainder(),
        Some("minecraft:glass_bottle")
    );
    assert_eq!(
        registry
            .item("minecraft:golden_apple")
            .expect("an apple")
            .max_stack_size(),
        64
    );
}

#[test]
#[ignore = "needs the generated vanilla fixtures: bash scripts/fetch-vanilla-fixtures.sh"]
fn every_recipe_parses_and_the_kinds_are_the_games() {
    let book = book();
    assert_eq!(book.len(), 2107, "the recipe count changed");
    let counts = book.kind_counts();
    assert_eq!(counts.len(), 22, "the number of recipe types changed");
    assert_eq!(counts["minecraft:crafting_shaped"], 848);
    assert_eq!(counts["minecraft:crafting_shapeless"], 375);
    assert_eq!(counts["minecraft:stonecutting"], 382);
    assert_eq!(counts["minecraft:smelting"], 73);
    assert_eq!(counts["minecraft:brewing"], 292);
    let matchable = book
        .recipes()
        .filter(|recipe| matches!(recipe, Recipe::Shaped(_) | Recipe::Shapeless(_)))
        .count();
    assert_eq!(
        matchable, 1223,
        "the number of recipes this crate can match changed"
    );
}

#[test]
#[ignore = "needs the generated vanilla fixtures: bash scripts/fetch-vanilla-fixtures.sh"]
fn every_ingredient_and_every_result_is_something_the_game_has() {
    let registry = items();
    let tags = tags();
    let book = book();
    let mut unknown_items = Vec::new();
    let mut unknown_tags = Vec::new();
    for recipe in book.recipes() {
        if let Some(result) = recipe.result()
            && registry.item(result.item()).is_none()
        {
            unknown_items.push(result.item().to_owned());
        }
        let ingredients: Vec<&Ingredient> = match recipe {
            Recipe::Shaped(shaped) => shaped.keys().values().collect(),
            Recipe::Shapeless(shapeless) => shapeless.ingredients().iter().collect(),
            Recipe::Other { .. } => Vec::new(),
        };
        for ingredient in ingredients {
            for item in ingredient.items() {
                if registry.item(item).is_none() {
                    unknown_items.push(item.to_owned());
                }
            }
            for tag in ingredient.tags() {
                if tags.members(tag).is_none() {
                    unknown_tags.push(tag.to_owned());
                }
            }
        }
    }
    unknown_items.sort_unstable();
    unknown_items.dedup();
    unknown_tags.sort_unstable();
    unknown_tags.dedup();
    assert!(
        unknown_items.is_empty(),
        "recipes name items that do not exist: {unknown_items:?}"
    );
    assert!(
        unknown_tags.is_empty(),
        "recipes name tags that do not exist: {unknown_tags:?}"
    );
}

#[test]
#[ignore = "needs the generated vanilla fixtures: bash scripts/fetch-vanilla-fixtures.sh"]
fn every_shaped_recipe_matches_a_grid_built_from_its_own_pattern() {
    let tags = tags();
    let book = book();
    let mut checked = 0;
    for recipe in book.recipes() {
        let Recipe::Shaped(shaped) = recipe else {
            continue;
        };
        assert!(
            shaped.width() <= 3 && shaped.height() <= 3,
            "{} does not fit a crafting grid",
            shaped.name()
        );
        let mut cells: Vec<&str> = vec![""; 9];
        for y in 0..shaped.height() {
            for x in 0..shaped.width() {
                let key = shaped.char_at(x, y, false);
                if key == ' ' {
                    continue;
                }
                let ingredient = shaped.ingredient(key).expect("the key exists");
                cells[y * 3 + x] = concrete(ingredient, &tags);
            }
        }
        let grid = CraftingGrid::from_names(3, 3, &cells).expect("a grid");
        assert!(
            shaped.matches(&grid, &tags),
            "{} does not match its own pattern",
            shaped.name()
        );
        checked += 1;
    }
    assert_eq!(checked, 848);
}

#[test]
#[ignore = "needs the generated vanilla fixtures: bash scripts/fetch-vanilla-fixtures.sh"]
fn every_shapeless_recipe_matches_a_grid_of_its_own_ingredients() {
    let tags = tags();
    let book = book();
    let mut checked = 0;
    for recipe in book.recipes() {
        let Recipe::Shapeless(shapeless) = recipe else {
            continue;
        };
        assert!(
            shapeless.ingredients().len() <= 9,
            "{} needs more than nine items",
            shapeless.name()
        );
        let mut items: Vec<&str> = vec![""; 9];
        for (position, ingredient) in shapeless.ingredients().iter().enumerate() {
            items[position] = concrete(ingredient, &tags);
        }
        let grid = CraftingGrid::from_names(3, 3, &items).expect("a grid");
        assert!(
            shapeless.matches(&grid, &tags),
            "{} does not match its own ingredients",
            shapeless.name()
        );
        checked += 1;
    }
    assert_eq!(checked, 375);
}

#[test]
#[ignore = "needs the generated vanilla fixtures: bash scripts/fetch-vanilla-fixtures.sh"]
fn the_recipes_a_player_crafts_first_make_what_they_make() {
    let registry = items();
    let tags = tags();
    let book = book();
    let planks =
        CraftingGrid::from_names(3, 3, &["minecraft:oak_log", "", "", "", "", "", "", "", ""])
            .expect("a grid");
    let recipe = book
        .matches(&planks, &tags)
        .expect("a log crafts something");
    assert_eq!(recipe.name(), "oak_planks");
    let result = recipe.result().expect("a result");
    assert_eq!(result.item(), "minecraft:oak_planks");
    assert_eq!(result.count(), 4);

    let sticks = CraftingGrid::from_names(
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
        .matches(&sticks, &tags)
        .expect("two planks craft something");
    assert_eq!(recipe.name(), "stick");
    assert_eq!(recipe.result().expect("a result").count(), 4);

    let table = CraftingGrid::from_names(
        3,
        3,
        &[
            "minecraft:oak_planks",
            "minecraft:oak_planks",
            "",
            "minecraft:oak_planks",
            "minecraft:oak_planks",
            "",
            "",
            "",
            "",
        ],
    )
    .expect("a grid");
    let recipe = book
        .matches(&table, &tags)
        .expect("four planks craft something");
    assert_eq!(recipe.name(), "crafting_table");
    assert_eq!(
        registry
            .item("minecraft:crafting_table")
            .expect("a table")
            .max_stack_size(),
        64
    );
}

#[test]
#[ignore = "needs the generated vanilla fixtures: bash scripts/fetch-vanilla-fixtures.sh"]
fn a_grid_that_is_not_a_recipe_matches_nothing() {
    let tags = tags();
    let book = book();
    let nonsense = CraftingGrid::from_names(
        3,
        3,
        &[
            "minecraft:stone",
            "minecraft:dirt",
            "",
            "",
            "minecraft:apple",
            "",
            "",
            "",
            "minecraft:stick",
        ],
    )
    .expect("a grid");
    assert!(book.matches(&nonsense, &tags).is_none());
}

/// One item an ingredient accepts, preferring the item it names outright.
fn concrete<'a>(ingredient: &'a Ingredient, tags: &'a TagSet) -> &'a str {
    if let Some(item) = ingredient.items().first() {
        return item;
    }
    for tag in ingredient.tags() {
        if let Some(item) = tags.members(tag).and_then(|members| members.iter().next()) {
            return item;
        }
    }
    panic!("an ingredient with no item and no member: {ingredient:?}");
}
