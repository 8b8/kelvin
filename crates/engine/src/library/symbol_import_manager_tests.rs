use std::collections::BTreeSet;
use std::path::PathBuf;

use super::symbol_import_manager::SymbolImportManager;
use crate::sch::legacy_lib::LegacyLibCache;
use crate::sch::lib_symbol::{PowerKind, SymbolLib};
use crate::sch::parse_symbol_lib;

fn libs(file: &str) -> PathBuf {
    PathBuf::from(std::env::var("KELVIN_REF").expect("KELVIN_REF names the reference directory")).join("kicad/qa/data/eeschema/libs").join(file)
}

fn loaded(lib: &SymbolLib) -> SymbolImportManager {
    let mut manager = SymbolImportManager::default();
    for symbol in &lib.symbols {
        let parent = if symbol.is_derived { symbol.parent_name.as_str() } else { "" };
        manager.add_symbol(&symbol.name, parent, symbol.power != PowerKind::Normal);
    }
    manager.build_dependency_maps();
    manager
}

fn kicad_manager() -> SymbolImportManager {
    loaded(&parse_symbol_lib(&std::fs::read_to_string(libs("4xxx.kicad_sym")).unwrap()).unwrap())
}

fn set(values: &[&str]) -> BTreeSet<String> {
    values.iter().map(|value| value.to_string()).collect()
}

#[test]
fn the_kicad_and_the_legacy_library_load_with_their_symbol_counts() {
    assert_eq!(kicad_manager().get_symbol_count(), 51);
    let legacy = LegacyLibCache::load(&libs("4xxx.lib")).unwrap().symbol_lib();
    assert_eq!(loaded(&legacy).get_symbol_count(), 48);
}

#[test]
fn the_dependency_maps_give_parents_derivatives_ancestors_and_descendants() {
    let manager = kicad_manager();
    for derived in ["14528", "14538", "4528", "4066"] {
        assert!(manager.is_derived(derived), "{derived}");
    }
    for base in ["4538", "4016", "4001"] {
        assert!(!manager.is_derived(base), "{base}");
    }
    assert_eq!(manager.get_parent("14528"), "4538");
    assert_eq!(manager.get_parent("4066"), "4016");
    assert_eq!(manager.get_parent("4538"), "");
    assert_eq!(manager.get_direct_derivatives("4538").len(), 3);
    assert_eq!(manager.get_direct_derivatives("4016"), ["4066"]);
    assert_eq!(manager.get_ancestors("4066"), set(&["4016"]));
    assert!(manager.get_ancestors("4016").is_empty());
    assert_eq!(manager.get_descendants("4538"), set(&["14528", "14538", "4528"]));
    assert_eq!(manager.get_descendants("4016"), set(&["4066"]));
    assert!(manager.get_descendants("4066").is_empty());
}

#[test]
fn selecting_a_derived_symbol_selects_its_ancestors_and_selecting_a_parent_does_not_select_descendants() {
    let mut manager = kicad_manager();
    manager.set_symbol_selected("4066", true);
    let derived = manager.get_symbol_info("4066").unwrap();
    assert!(derived.checked && !derived.auto_selected);
    let parent = manager.get_symbol_info("4016").unwrap();
    assert!(!parent.checked && parent.auto_selected);
    assert_eq!(manager.get_symbols_to_import().len(), 2);

    let mut manager = kicad_manager();
    manager.set_symbol_selected("4538", true);
    assert!(manager.get_symbol_info("4538").unwrap().checked);
    let child = manager.get_symbol_info("14528").unwrap();
    assert!(!child.checked && !child.auto_selected);
    assert_eq!(manager.get_symbols_to_import().len(), 1);
}

#[test]
fn the_selected_descendants_are_those_that_a_deselected_parent_would_orphan_and_deselect_cascades() {
    let mut manager = kicad_manager();
    manager.set_symbol_selected("14528", true);
    manager.set_symbol_selected("4528", true);
    assert!(manager.get_symbol_info("4538").unwrap().auto_selected);
    assert_eq!(manager.get_selected_descendants("4538").len(), 2);

    let mut manager = kicad_manager();
    for name in ["4538", "14528", "14538", "4528"] {
        manager.set_symbol_selected(name, true);
    }
    assert_eq!(manager.get_symbols_to_import().len(), 4);
    manager.deselect_with_descendants("4538");
    assert!(manager.get_symbols_to_import().is_empty());
}

#[test]
fn select_all_with_and_without_a_filter_and_deselect_all_and_clear() {
    let mut manager = kicad_manager();
    manager.select_all(None);
    assert_eq!(manager.get_symbols_to_import().len(), manager.get_symbol_count());
    assert_eq!(manager.get_manual_selection_count(), manager.get_symbol_count());
    manager.deselect_all(None);
    assert!(manager.get_symbols_to_import().is_empty());

    manager.select_all(Some(&|name: &str| name.starts_with("40")));
    let selected = manager.get_manual_selection_count() + manager.get_auto_selection_count();
    assert!(selected > 0 && selected < manager.get_symbol_count(), "{selected}");

    manager.select_all(None);
    manager.clear();
    assert_eq!(manager.get_symbol_count(), 0);
    assert!(manager.get_symbols_to_import().is_empty());
}

#[test]
fn symbols_that_exist_in_the_destination_are_conflicts_once_they_are_selected() {
    let mut manager = kicad_manager();
    let existing = ["4001", "4011", "4538"];
    manager.check_existing_symbols(|name| existing.contains(&name));
    assert!(manager.get_symbol_info("4001").unwrap().exists_in_dest);
    assert!(!manager.get_symbol_info("4002").unwrap().exists_in_dest);
    manager.set_symbol_selected("4001", true);
    manager.set_symbol_selected("4002", true);
    assert_eq!(manager.get_conflicts(), ["4001"]);
}

#[test]
fn the_selection_counts_follow_manual_and_automatic_selection() {
    let mut manager = kicad_manager();
    assert_eq!((manager.get_manual_selection_count(), manager.get_auto_selection_count()), (0, 0));
    manager.set_symbol_selected("4066", true);
    assert_eq!((manager.get_manual_selection_count(), manager.get_auto_selection_count()), (1, 1));
    manager.set_symbol_selected("14528", true);
    assert_eq!((manager.get_manual_selection_count(), manager.get_auto_selection_count()), (2, 2));
    manager.set_symbol_selected("4538", true);
    assert_eq!((manager.get_manual_selection_count(), manager.get_auto_selection_count()), (3, 1));
}
