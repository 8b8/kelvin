// Port of KiCad 10.0.8 eeschema/sch_sheet.cpp and sch_sheet.h (Get/SetDNP, Get/SetExcludedFromSim, …BOM, the fixed
// board exclusion, GetFieldText, SetFieldText, AddVariant, DeleteVariant, RenameVariant, CopyVariant) and
// eeschema/sch_sheet_path.cpp (SCH_SHEET_VARIANT::InitializeAttributes, HasDifferentials).

use super::Attribute;
use crate::sch::common::KiidPath;
use crate::sch::field::FieldId;
use crate::sch::sheet::{Sheet, SheetInstance};
use crate::sch::symbol::Variant;

impl Sheet {
    fn base_attribute(&self, attribute: Attribute) -> bool {
        match attribute {
            Attribute::Dnp => self.dnp,
            Attribute::ExcludedFromBom => self.excluded_from_bom,
            Attribute::ExcludedFromSim => self.excluded_from_sim,
            Attribute::ExcludedFromBoard => self.excluded_from_board,
            Attribute::ExcludedFromPosFiles => false,
        }
    }

    fn instance_mut(&mut self, path: &KiidPath) -> Option<&mut SheetInstance> {
        self.instances.iter_mut().find(|instance| &instance.path == path)
    }

    fn instance(&self, path: &KiidPath) -> Option<&SheetInstance> {
        self.instances.iter().find(|instance| &instance.path == path)
    }

    pub fn new_variant(&self, name: &str) -> Variant {
        Variant {
            name: name.to_string(),
            dnp: self.dnp,
            excluded_from_bom: self.excluded_from_bom,
            excluded_from_sim: self.excluded_from_sim,
            excluded_from_board: self.excluded_from_board,
            excluded_from_pos_files: false,
            fields: Default::default(),
        }
    }

    pub fn get_attribute(&self, attribute: Attribute, path: Option<&KiidPath>, variant: &str) -> bool {
        if matches!(attribute, Attribute::ExcludedFromBoard | Attribute::ExcludedFromPosFiles) {
            return self.base_attribute(attribute);
        }
        let Some(path) = path.filter(|_| !variant.is_empty()) else { return self.base_attribute(attribute) };
        match self.instance(path).and_then(|instance| instance.variants.get(variant)) {
            Some(found) => found.get(attribute),
            None => self.base_attribute(attribute),
        }
    }

    pub fn set_attribute(&mut self, attribute: Attribute, enable: bool, path: Option<&KiidPath>, variant: &str) -> bool {
        match attribute {
            Attribute::ExcludedFromPosFiles => return false,
            Attribute::ExcludedFromBoard => {
                self.excluded_from_board = enable;
                return true;
            }
            _ => {}
        }
        let Some(path) = path.filter(|_| !variant.is_empty()) else {
            match attribute {
                Attribute::Dnp => self.dnp = enable,
                Attribute::ExcludedFromBom => self.excluded_from_bom = enable,
                _ => self.excluded_from_sim = enable,
            }
            return true;
        };
        let base = self.base_attribute(attribute);
        let mut created = self.new_variant(variant);
        created.set(attribute, enable);
        let Some(instance) = self.instance_mut(path) else { return false };
        if let Some(existing) = instance.variants.get_mut(variant) {
            existing.set(attribute, enable);
        } else if enable != base {
            instance.variants.insert(variant.to_string(), created);
        }
        true
    }

    fn field_index(&self, name: &str) -> Option<usize> {
        self.fields.iter().position(|field| field.display_name() == name)
    }

    pub fn get_field_text(&self, name: &str, path: Option<&KiidPath>, variant: &str) -> Option<String> {
        let field = &self.fields[self.field_index(name)?];
        if !variant.is_empty()
            && let Some(value) = path.and_then(|path| self.instance(path)).and_then(|instance| instance.variants.get(variant)?.fields.get(name))
        {
            return Some(value.clone());
        }
        Some(field.text.text.clone())
    }

    pub fn set_field_text(&mut self, name: &str, text: &str, path: Option<&KiidPath>, variant: &str) -> bool {
        let Some(at) = self.field_index(name) else { return false };
        match self.fields[at].id {
            FieldId::SheetFilename => {
                self.fields[at].set_text(&text.replace('\\', "/"));
                return true;
            }
            FieldId::SheetName => {
                self.fields[at].set_text(text);
                return true;
            }
            _ => {}
        }
        let default_text = self.fields[at].text.text.clone();
        if variant.is_empty() {
            if text != default_text {
                self.fields[at].set_text(text);
            }
            return true;
        }
        let mut created = self.new_variant(variant);
        created.fields.insert(name.to_string(), text.to_string());
        let Some(instance) = path.and_then(|path| self.instance_mut(path)) else { return false };
        if let Some(existing) = instance.variants.get_mut(variant) {
            if text != default_text {
                existing.fields.insert(name.to_string(), text.to_string());
            } else {
                existing.fields.remove(name);
            }
        } else if text != default_text {
            instance.variants.insert(variant.to_string(), created);
        }
        true
    }

    pub fn add_variant(&mut self, path: &KiidPath, variant: Variant) {
        if let Some(instance) = self.instance_mut(path) {
            instance.variants.entry(variant.name.clone()).or_insert(variant);
        }
    }

    pub fn delete_variant(&mut self, path: &KiidPath, name: &str) {
        if let Some(instance) = self.instance_mut(path) {
            instance.variants.remove(name);
        }
    }

    pub fn rename_variant(&mut self, path: &KiidPath, old: &str, new: &str) {
        let Some(instance) = self.instance_mut(path) else { return };
        let Some(mut variant) = instance.variants.remove(old) else { return };
        variant.name = new.to_string();
        instance.variants.entry(new.to_string()).or_insert(variant);
    }

    pub fn copy_variant(&mut self, path: &KiidPath, source: &str, new: &str) {
        let Some(instance) = self.instance_mut(path) else { return };
        let Some(mut variant) = instance.variants.get(source).cloned() else { return };
        variant.name = new.to_string();
        instance.variants.entry(new.to_string()).or_insert(variant);
    }
}
