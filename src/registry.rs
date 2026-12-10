use std::{collections::HashMap, path::Path, sync::RwLock};

use tokio::fs;

use crate::qml::QMLType;

mod qml_file;
mod qmltypes;

pub use qml_file::{extract_qml_file_components, parse_qml_file};

pub struct ComponentRegistry {
    components: HashMap<String, QMLType>,
    cpp_to_qml: HashMap<String, String>,
}

impl ComponentRegistry {
    /// Returns a new workspace state
    pub fn new() -> Self {
        Self {
            components: HashMap::new(),
            cpp_to_qml: HashMap::new(),
        }
    }

    /// Returns the component with a given QML name
    /// For looking up a type by its C++ name use [`resolve_by_cpp_name()`]
    pub fn component(&self, name: &str) -> Option<&QMLType> {
        self.components.get(name)
    }

    /// Returns an iterator visiting all registered types in arbitrary order
    pub fn components(&self) -> impl Iterator<Item = &QMLType> {
        self.components.values()
    }

    /// Adds a type to the registry
    /// If it already exists, merges any new properties, signals and methods into it.
    pub fn add_component(&mut self, component: QMLType) {
        if let Some(registered) = self.components.get_mut(&component.name) {
            for prop in component.properties {
                if !registered.properties.iter().any(|p| p.name == prop.name) {
                    registered.properties.push(prop);
                }
            }
            for sig in component.signals {
                if !registered.signals.iter().any(|s| s.name == sig.name) {
                    registered.signals.push(sig);
                }
            }
            for method in component.methods {
                if !registered.methods.iter().any(|m| m.name == method.name) {
                    registered.methods.push(method);
                }
            }
        } else {
            if let Some(cpp_name) = &component.cpp_name
                && cpp_name != &component.name
            {
                self.cpp_to_qml
                    .entry(cpp_name.clone())
                    .or_insert_with(|| component.name.clone());
            }
            self.components.insert(component.name.clone(), component);
        }
    }

    /// Removes a component along with it's inline components
    pub fn remove_component(&mut self, name: &str) {
        if let Some(comp) = self.components.remove(name)
            && let Some(cpp_name) = &comp.cpp_name
        {
            self.cpp_to_qml.remove(cpp_name);
        }
        let inline_prefix = format!("{}.", name);
        self.components.retain(|name, comp| {
            if name.starts_with(&inline_prefix) {
                if let Some(cpp_name) = &comp.cpp_name {
                    self.cpp_to_qml.remove(cpp_name);
                }
                false
            } else {
                true
            }
        });
    }

    pub fn rename_property(&mut self, comp_name: &str, old_prop_name: &str, new_prop_name: &str) {
        if let Some(comp) = self.components.get_mut(comp_name)
            && let Some(prop) = comp.properties.iter_mut().find(|p| p.name == old_prop_name)
        {
            prop.name = new_prop_name.to_string();
        }
    }

    pub fn rename_signal(&mut self, comp_name: &str, old_sig_name: &str, new_sig_name: &str) {
        if let Some(comp) = self.components.get_mut(comp_name)
            && let Some(sig) = comp.signals.iter_mut().find(|s| s.name == old_sig_name)
        {
            sig.name = new_sig_name.to_string();
        }
    }

    pub fn rename_method(&mut self, comp_name: &str, old_method_name: &str, new_method_name: &str) {
        if let Some(comp) = self.components.get_mut(comp_name)
            && let Some(method) = comp.methods.iter_mut().find(|m| m.name == old_method_name)
        {
            method.name = new_method_name.to_string();
        }
    }

    pub fn rename_inline_component(&mut self, old_composite_name: &str, new_short_name: &str) {
        let Some((file_prefix, _)) = old_composite_name.split_once('.') else {
            return;
        };
        let new_composite = format!("{}.{}", file_prefix, new_short_name);

        if let Some(mut comp) = self.components.remove(old_composite_name) {
            comp.name = new_composite.clone();
            self.components.insert(new_composite, comp);
        }
    }

    pub fn resolve_by_cpp_name(&self, cpp_name: &str) -> Option<&QMLType> {
        if let Some(translated_qml_name) = self.cpp_to_qml.get(cpp_name) {
            return self.components.get(translated_qml_name);
        }
        self.components.get(cpp_name)
    }

    pub fn display_type_name<'a>(&'a self, raw_type: &'a str) -> &'a str {
        self.cpp_to_qml
            .get(raw_type)
            .map(String::as_str)
            .unwrap_or(raw_type)
    }

    pub async fn index_directory(registry: &RwLock<Self>, root_path: impl AsRef<Path>) {
        let mut dirs_to_visit = vec![root_path.as_ref().to_path_buf()];

        while let Some(dir) = dirs_to_visit.pop() {
            let Ok(mut entries) = fs::read_dir(dir).await else {
                continue;
            };

            while let Ok(Some(entry)) = entries.next_entry().await {
                let path = entry.path();
                let Ok(file_type) = entry.file_type().await else {
                    continue;
                };
                if file_type.is_dir() {
                    dirs_to_visit.push(path);
                    continue;
                }

                let Some(extension) = path.extension().and_then(|ext| ext.to_str()) else {
                    continue;
                };
                if extension == "qmltypes" {
                    if let Ok(content) = fs::read_to_string(&path).await {
                        let components = qmltypes::parse_qmltypes_file(&content);
                        if let Ok(mut guard) = registry.write() {
                            components
                                .into_iter()
                                .for_each(|comp| guard.add_component(comp));
                        }
                    }
                } else if extension == "qml" {
                    if let Some(file_stem) = path.file_stem().and_then(|s| s.to_str())
                        && file_stem.chars().next().map_or(false, |c| c.is_uppercase())
                        && let Ok(content) = tokio::fs::read_to_string(&path).await
                    {
                        let components =
                            qml_file::parse_qml_file(&content, &path, root_path.as_ref());
                        if let Ok(mut guard) = registry.write() {
                            components
                                .into_iter()
                                .for_each(|comp| guard.add_component(comp));
                        }
                    }
                }
            }
        }
    }
}

impl crate::qml::TypeNameResolver for ComponentRegistry {
    fn resolve_type_name<'a>(&'a self, raw: &'a str) -> &'a str {
        self.display_type_name(raw)
    }
}
