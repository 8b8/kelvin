// Port of KiCad 10.0.8 eeschema/symbol_import_manager.cpp.

use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, Default)]
pub struct SymbolImportInfo {
    pub name: String,
    pub parent_name: String,
    pub is_power: bool,
    pub exists_in_dest: bool,
    pub checked: bool,
    pub auto_selected: bool,
}

#[derive(Debug, Default)]
pub struct SymbolImportManager {
    symbols: BTreeMap<String, SymbolImportInfo>,
    parent_map: BTreeMap<String, String>,
    derivatives_map: BTreeMap<String, Vec<String>>,
}

impl SymbolImportManager {
    pub fn clear(&mut self) {
        self.symbols.clear();
        self.parent_map.clear();
        self.derivatives_map.clear();
    }

    pub fn add_symbol(&mut self, name: &str, parent_name: &str, is_power: bool) {
        let info = SymbolImportInfo { name: name.to_string(), parent_name: parent_name.to_string(), is_power, ..SymbolImportInfo::default() };
        self.symbols.insert(name.to_string(), info);
    }

    pub fn check_existing_symbols(&mut self, exists: impl Fn(&str) -> bool) {
        for (name, info) in &mut self.symbols {
            info.exists_in_dest = exists(name);
        }
    }

    pub fn build_dependency_maps(&mut self) {
        self.parent_map.clear();
        self.derivatives_map.clear();
        for (name, info) in &self.symbols {
            if !info.parent_name.is_empty() {
                self.parent_map.insert(name.clone(), info.parent_name.clone());
                self.derivatives_map.entry(info.parent_name.clone()).or_default().push(name.clone());
            }
        }
    }

    pub fn get_symbol_count(&self) -> usize {
        self.symbols.len()
    }

    pub fn get_symbol_info(&self, name: &str) -> Option<&SymbolImportInfo> {
        self.symbols.get(name)
    }

    pub fn get_ancestors(&self, symbol_name: &str) -> BTreeSet<String> {
        let mut ancestors = BTreeSet::new();
        let mut current = symbol_name;
        while let Some(parent) = self.parent_map.get(current).filter(|parent| !parent.is_empty()) {
            if !self.symbols.contains_key(parent) {
                break;
            }
            if !ancestors.insert(parent.clone()) {
                break;
            }
            current = parent;
        }
        ancestors
    }

    pub fn get_descendants(&self, symbol_name: &str) -> BTreeSet<String> {
        let mut descendants = BTreeSet::new();
        let mut to_process = vec![symbol_name.to_string()];
        while let Some(current) = to_process.pop() {
            for child in self.derivatives_map.get(&current).into_iter().flatten() {
                if descendants.insert(child.clone()) {
                    to_process.push(child.clone());
                }
            }
        }
        descendants
    }

    pub fn get_parent(&self, symbol_name: &str) -> String {
        self.parent_map.get(symbol_name).cloned().unwrap_or_default()
    }

    pub fn get_direct_derivatives(&self, symbol_name: &str) -> Vec<String> {
        self.derivatives_map.get(symbol_name).cloned().unwrap_or_default()
    }

    pub fn is_derived(&self, symbol_name: &str) -> bool {
        self.parent_map.get(symbol_name).is_some_and(|parent| !parent.is_empty())
    }

    pub fn set_symbol_selected(&mut self, symbol_name: &str, selected: bool) -> Vec<String> {
        let mut changed = Vec::new();
        let Some(info) = self.symbols.get_mut(symbol_name) else { return changed };
        if selected {
            info.checked = true;
            info.auto_selected = false;
            for ancestor in self.get_ancestors(symbol_name) {
                if let Some(ancestor_info) = self.symbols.get_mut(&ancestor).filter(|info| !info.checked && !info.auto_selected) {
                    ancestor_info.auto_selected = true;
                    changed.push(ancestor);
                }
            }
        } else {
            info.checked = false;
            info.auto_selected = false;
            self.recalculate_auto_selections();
            changed.extend(self.symbols.keys().filter(|name| name.as_str() != symbol_name).cloned());
        }
        changed
    }

    pub fn get_selected_descendants(&self, symbol_name: &str) -> Vec<String> {
        self.get_descendants(symbol_name).into_iter().filter(|name| self.symbols.get(name).is_some_and(|info| info.checked)).collect()
    }

    pub fn deselect_with_descendants(&mut self, symbol_name: &str) {
        let mut names = self.get_descendants(symbol_name);
        names.insert(symbol_name.to_string());
        for name in names {
            if let Some(info) = self.symbols.get_mut(&name) {
                info.checked = false;
                info.auto_selected = false;
            }
        }
        self.recalculate_auto_selections();
    }

    pub fn select_all(&mut self, filter: Option<&dyn Fn(&str) -> bool>) {
        for (name, info) in &mut self.symbols {
            if filter.is_none_or(|filter| filter(name)) {
                info.checked = true;
                info.auto_selected = false;
            }
        }
        self.recalculate_auto_selections();
    }

    pub fn deselect_all(&mut self, filter: Option<&dyn Fn(&str) -> bool>) {
        for (name, info) in &mut self.symbols {
            if filter.is_none_or(|filter| filter(name)) {
                info.checked = false;
                info.auto_selected = false;
            }
        }
        self.recalculate_auto_selections();
    }

    pub fn get_symbols_to_import(&self) -> Vec<String> {
        self.symbols.iter().filter(|(_, info)| info.checked || info.auto_selected).map(|(name, _)| name.clone()).collect()
    }

    pub fn get_manual_selection_count(&self) -> usize {
        self.symbols.values().filter(|info| info.checked).count()
    }

    pub fn get_auto_selection_count(&self) -> usize {
        self.symbols.values().filter(|info| info.auto_selected && !info.checked).count()
    }

    pub fn get_conflicts(&self) -> Vec<String> {
        self.symbols.iter().filter(|(_, info)| (info.checked || info.auto_selected) && info.exists_in_dest).map(|(name, _)| name.clone()).collect()
    }

    pub fn matches_filter(symbol_name: &str, filter: &str) -> bool {
        filter.is_empty() || symbol_name.to_lowercase().contains(&filter.to_lowercase())
    }

    fn recalculate_auto_selections(&mut self) {
        for info in self.symbols.values_mut() {
            info.auto_selected = false;
        }
        let checked: Vec<String> = self.symbols.iter().filter(|(_, info)| info.checked).map(|(name, _)| name.clone()).collect();
        for name in checked {
            for ancestor in self.get_ancestors(&name) {
                if let Some(info) = self.symbols.get_mut(&ancestor).filter(|info| !info.checked) {
                    info.auto_selected = true;
                }
            }
        }
    }
}
