use std::ops::Range;
use tree_sitter::Node;

use crate::{
    qml::{QMLMethod, QMLProperty, QMLSignal},
    ts_kinds,
};

pub struct LocalInstance {
    pub(crate) type_name: String,
    pub(crate) registered_name: Option<String>,

    pub(crate) is_grouped_property: bool,

    pub(crate) id: Option<String>,
    pub(crate) properties: Vec<QMLProperty>,
    pub(crate) signals: Vec<QMLSignal>,
    pub(crate) methods: Vec<QMLMethod>,
    pub(crate) children: Vec<LocalInstance>,

    pub(crate) byte_range: Range<usize>,
}

impl LocalInstance {
    pub fn build_tree(node: Node, source: &[u8], doc_name: Option<&str>) -> Vec<LocalInstance> {
        Self::build_tree_inner(node, source, doc_name, true)
    }

    fn build_tree_inner(
        node: Node,
        source: &[u8],
        doc_name: Option<&str>,
        is_root: bool,
    ) -> Vec<LocalInstance> {
        let mut instances = Vec::new();
        let mut cursor = node.walk();

        for child in node.children(&mut cursor) {
            if child.kind() == ts_kinds::UI_OBJECT_DEFINITION
                || child.kind() == ts_kinds::UI_INLINE_COMPONENT
            {
                instances.push(Self::parse_object(child, source, doc_name, is_root));
            } else {
                instances.append(&mut Self::build_tree_inner(child, source, doc_name, false));
            }
        }

        instances
    }

    fn parse_object(
        node: Node,
        source: &[u8],
        doc_name: Option<&str>,
        is_root: bool,
    ) -> LocalInstance {
        let is_inline = node.kind() == ts_kinds::UI_INLINE_COMPONENT;

        let type_name = if is_inline {
            node.child_by_field_name("name")
                .and_then(|n| n.utf8_text(source).ok())
                .unwrap_or("Item")
                .to_string()
        } else if is_root && let Some(name) = doc_name {
            name.to_string()
        } else {
            node.child_by_field_name("type_name")
                .and_then(|n| n.utf8_text(source).ok())
                .unwrap_or("Item")
                .to_string()
        };

        let registered_name = if is_inline {
            doc_name.map(|doc| format!("{}.{}", doc, type_name))
        } else if is_root {
            doc_name.map(String::from)
        } else {
            None
        };

        let is_grouped_property =
            !is_inline && !is_root && type_name.chars().next().is_some_and(|c| c.is_lowercase());

        let target_node = if is_inline {
            node.child_by_field_name("component").unwrap_or(node)
        } else {
            node
        };

        let byte_range = node.byte_range();
        let mut properties = Vec::new();
        let mut signals = Vec::new();
        let mut methods = Vec::new();
        let mut children = Vec::new();
        let mut id = None;

        let mut cursor = target_node.walk();
        if let Some(initializer) = target_node
            .children(&mut cursor)
            .find(|n| n.kind() == ts_kinds::UI_OBJECT_INITIALIZER)
        {
            let mut init_cursor = initializer.walk();

            for item in initializer.children(&mut init_cursor) {
                match item.kind() {
                    ts_kinds::UI_PROPERTY => {
                        if let Some(prop) = crate::qml::extractors::extract_property(item, source) {
                            properties.push(prop);
                        }
                        children.append(&mut Self::build_tree_inner(item, source, doc_name, false));
                    }
                    ts_kinds::UI_SIGNAL => {
                        if let Some(sig) = crate::qml::extractors::extract_signal(item, source) {
                            signals.push(sig);
                        }
                    }
                    ts_kinds::FUNCTION_DECLARATION => {
                        if let Some(method) = crate::qml::extractors::extract_method(item, source) {
                            methods.push(method);
                        }
                    }
                    ts_kinds::UI_OBJECT_DEFINITION | ts_kinds::UI_INLINE_COMPONENT => {
                        children.push(Self::parse_object(item, source, doc_name, false));
                    }
                    ts_kinds::UI_BINDING => {
                        if let Some(name_node) = item.child_by_field_name("name")
                            && name_node.utf8_text(source).unwrap_or("") == "id"
                            && let Some(value_node) = item.child_by_field_name("value")
                        {
                            id = value_node
                                .utf8_text(source)
                                .ok()
                                .map(|s| s.trim().to_string());
                        }

                        children.append(&mut Self::build_tree_inner(item, source, doc_name, false));
                    }
                    _ => {
                        children.append(&mut Self::build_tree_inner(item, source, doc_name, false));
                    }
                }
            }
        }

        LocalInstance {
            byte_range,
            type_name,
            registered_name,
            is_grouped_property,
            id,
            properties,
            signals,
            methods,
            children,
        }
    }
}
