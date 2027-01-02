//! Items, stacks and inventories, on a registry small enough to check by hand.

use std::collections::BTreeMap;

use ds_item::{Inventory, ItemError, ItemRegistry, ItemStack};

const REGISTRIES: &str = r#"{
  "minecraft:item": {
    "entries": {
      "minecraft:air": {"protocol_id": 0},
      "minecraft:stone": {"protocol_id": 1},
      "minecraft:oak_planks": {"protocol_id": 2},
      "minecraft:stick": {"protocol_id": 3},
      "minecraft:oak_log": {"protocol_id": 4},
      "minecraft:ender_pearl": {"protocol_id": 5},
      "minecraft:diamond_pickaxe": {"protocol_id": 6},
      "minecraft:apple": {"protocol_id": 7}
    }
  }
}"#;

fn registry() -> ItemRegistry {
    let mut components = BTreeMap::new();
    let plain = [
        ("air", 64),
        ("stone", 64),
        ("oak_planks", 64),
        ("stick", 64),
        ("oak_log", 64),
    ];
    for (name, size) in plain {
        components.insert(
            name.to_owned(),
            format!(r#"{{"components": {{"minecraft:max_stack_size": {size}}}}}"#),
        );
    }
    components.insert(
        "ender_pearl".to_owned(),
        r#"{"components": {"minecraft:max_stack_size": 16}}"#.to_owned(),
    );
    components.insert(
        "diamond_pickaxe".to_owned(),
        r##"{"components": {"minecraft:max_stack_size": 1, "minecraft:max_damage": 1561,
             "minecraft:tool": {"rules": [{"blocks": "#minecraft:mineable/pickaxe"}], "damage_per_block": 1}}}"##
            .to_owned(),
    );
    components.insert(
        "apple".to_owned(),
        r#"{"components": {"minecraft:max_stack_size": 64, "minecraft:food": {"nutrition": 4, "saturation": 2.4},
             "minecraft:use_remainder": {"id": "minecraft:bowl"}}}"#
            .to_owned(),
    );
    ItemRegistry::from_reports(REGISTRIES, &components).expect("the item report loads")
}

#[test]
fn every_item_is_addressable_by_name_and_by_id() {
    let registry = registry();
    assert_eq!(registry.len(), 8);
    assert_eq!(
        registry
            .item("minecraft:stone")
            .expect("stone")
            .protocol_id(),
        1
    );
    assert_eq!(
        registry.item("stone").expect("stone").name(),
        "minecraft:stone"
    );
    assert_eq!(registry.id("oak_planks"), Some(ds_item::ItemId::new(2)));
    assert!(registry.item("minecraft:bedrock").is_none());
    assert_eq!(
        registry
            .item_by_id(ds_item::ItemId::new(7))
            .map(ds_item::Item::name),
        Some("minecraft:apple")
    );
}

#[test]
fn the_components_decide_what_a_stack_does() {
    let registry = registry();
    assert_eq!(registry.item("stone").expect("stone").max_stack_size(), 64);
    assert!(registry.item("stone").expect("stone").is_stackable());
    assert_eq!(
        registry
            .item("ender_pearl")
            .expect("a pearl")
            .max_stack_size(),
        16
    );
    let pickaxe = registry.item("diamond_pickaxe").expect("a pickaxe");
    assert_eq!(pickaxe.max_stack_size(), 1);
    assert!(!pickaxe.is_stackable());
    assert_eq!(pickaxe.max_damage(), Some(1561));
    assert_eq!(pickaxe.tool().map(|tool| tool.rules), Some(1));
    let apple = registry.item("apple").expect("an apple");
    let food = apple.food().expect("it is food");
    assert_eq!(food.nutrition, 4);
    assert!((food.saturation - 2.4).abs() < 1e-5);
    assert_eq!(apple.use_remainder(), Some("minecraft:bowl"));
}

#[test]
fn a_stack_refuses_more_than_the_item_allows() {
    let registry = registry();
    assert!(registry.stack("stone", 64).is_ok());
    assert!(registry.stack("stone", 65).is_err());
    assert!(registry.stack("ender_pearl", 16).is_ok());
    assert!(registry.stack("ender_pearl", 17).is_err());
    assert!(registry.stack("diamond_pickaxe", 1).is_ok());
    assert!(registry.stack("diamond_pickaxe", 2).is_err());
    assert!(matches!(
        registry.stack("minecraft:bedrock", 1),
        Err(ItemError::UnknownItem(_))
    ));
}

#[test]
fn the_empty_stack_is_air_with_no_count() {
    let registry = registry();
    let air = registry.stack("air", 0).expect("air");
    assert!(ItemStack::EMPTY.is_empty());
    assert!(air.is_empty());
    assert!(!registry.stack("stone", 1).expect("stone").is_empty());
}

#[test]
fn a_split_takes_part_of_a_stack() {
    let registry = registry();
    let mut stack = registry.stack("stone", 10).expect("stone");
    let taken = stack.split(4);
    assert_eq!(taken.count(), 4);
    assert_eq!(stack.count(), 6);
    let all = stack.split(9);
    assert_eq!(all.count(), 6, "a split takes no more than there is");
    assert!(stack.is_empty());
}

#[test]
fn two_stacks_merge_only_with_the_same_item_and_damage() {
    let registry = registry();
    let stone = registry.stack("stone", 1).expect("stone");
    let more = registry.stack("stone", 2).expect("stone");
    let planks = registry.stack("oak_planks", 1).expect("planks");
    assert!(stone.same_item_as(&more));
    assert!(!stone.same_item_as(&planks));
    let damaged = ItemStack::with_damage(stone.item(), 1, 3);
    assert!(!stone.same_item_as(&damaged));
}

#[test]
fn adding_tops_up_existing_stacks_before_it_uses_empty_slots() {
    let registry = registry();
    let mut inventory = Inventory::new(3);
    assert!(inventory.is_all_empty());
    let leftover = inventory.add(registry.stack("stone", 60).expect("stone"), &registry);
    assert!(leftover.is_empty());
    assert_eq!(inventory.slot(0).map(ItemStack::count), Some(60));
    inventory.add(registry.stack("stone", 10).expect("stone"), &registry);
    assert_eq!(
        inventory.slot(0).map(ItemStack::count),
        Some(64),
        "the existing stack is topped up first"
    );
    assert_eq!(
        inventory.slot(1).map(ItemStack::count),
        Some(6),
        "the rest goes into the next slot"
    );
    assert_eq!(inventory.count(registry.id("stone").expect("stone")), 70);
}

#[test]
fn adding_stops_at_the_item_maximum_and_returns_what_did_not_fit() {
    let registry = registry();
    let mut inventory = Inventory::new(1);
    let leftover = inventory.add(
        registry.stack("ender_pearl", 16).expect("pearls"),
        &registry,
    );
    assert!(leftover.is_empty());
    let leftover = inventory.add(registry.stack("ender_pearl", 4).expect("pearls"), &registry);
    assert_eq!(leftover.count(), 4, "a full slot takes nothing");
    assert_eq!(inventory.slot(0).map(ItemStack::count), Some(16));
}

#[test]
fn a_full_inventory_returns_the_whole_stack() {
    let registry = registry();
    let mut inventory = Inventory::new(1);
    inventory.set_slot(0, registry.stack("stone", 64).expect("stone"));
    let leftover = inventory.add(registry.stack("oak_planks", 5).expect("planks"), &registry);
    assert_eq!(leftover.count(), 5);
    assert_eq!(leftover.item(), registry.id("oak_planks").expect("planks"));
}

#[test]
fn removing_takes_from_the_first_slots_and_reports_how_much_it_took() {
    let registry = registry();
    let stone = registry.id("stone").expect("stone");
    let mut inventory = Inventory::new(3);
    inventory.add(registry.stack("stone", 64).expect("stone"), &registry);
    inventory.add(registry.stack("stone", 6).expect("stone"), &registry);
    assert_eq!(inventory.remove(stone, 10), 10);
    assert_eq!(inventory.slot(0).map(ItemStack::count), Some(54));
    assert_eq!(inventory.count(stone), 60);
    assert_eq!(
        inventory.remove(stone, 100),
        60,
        "it takes only what is there"
    );
    assert!(inventory.is_all_empty());
}
