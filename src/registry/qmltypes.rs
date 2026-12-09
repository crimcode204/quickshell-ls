use std::sync::LazyLock;

use tree_sitter::{Node, Parser, Query, QueryCursor, StreamingIterator};

use crate::{
    qml::{
        QMLMethod, QMLParameter, QMLProperty, QMLPropertyModifier, QMLSignal, QMLType, QMLTypeKind,
    },
    ts_kinds,
};

static QMLTYPES_QUERY: LazyLock<Query> = LazyLock::new(|| {
    let language = tree_sitter_qmljs::LANGUAGE.into();
    let query_string = r#"
        (ui_object_definition
            type_name: (identifier) @obj_type
        ) @object"#;

    Query::new(&language, query_string).expect("Failed to compile qml types query")
});

pub fn parse_qmltypes_file(source: &str) -> Vec<QMLType> {
    let mut components = Vec::new();
    let mut parser = Parser::new();
    parser
        .set_language(&tree_sitter_qmljs::LANGUAGE.into())
        .unwrap();

    let tree = parser.parse(source, None).unwrap();
    let text_bytes = source.as_bytes();

    let mut cursor = QueryCursor::new();
    cursor
        .captures(&QMLTYPES_QUERY, tree.root_node(), text_bytes)
        .for_each(|(capture_match, idx)| {
            let capture = capture_match.captures().get(*idx).unwrap();

            if QMLTYPES_QUERY.capture_names()[capture.index as usize] == "obj_type" {
                let type_name = capture.node.utf8_text(text_bytes).unwrap_or("");
                if type_name != "Component" {
                    return;
                }

                let component_node = capture.node.parent().unwrap();
                components.extend(extract_components(component_node, text_bytes));
            }
        });

    components
}

pub fn extract_components(node: Node, source: &[u8]) -> Vec<QMLType> {
    let Some(cpp_name) = find_binding_value(node, "name", source) else {
        return Vec::new();
    };
    let prototype = find_binding_value(node, "prototype", source);
    let extension = find_binding_value(node, "extension", source);
    let exports = resolve_exports(find_binding_value(node, "exports", source));
    let default_prop_name = find_binding_value(node, "defaultProperty", source);

    let access_semantics = find_binding_value(node, "accessSemantics", source);
    let is_value_type = access_semantics.as_deref() == Some("value");
    let creatable = access_semantics.as_deref() != Some("none")
        && find_binding_value(node, "isCreatable", source).is_none_or(|val| val != "false");

    let mut properties = Vec::new();
    let mut signals = Vec::new();
    let mut methods = Vec::new();

    let mut cursor = node.walk();
    node.children(&mut cursor).for_each(|child| {
        if child.kind() != ts_kinds::UI_OBJECT_INITIALIZER {
            return;
        }
        let mut init_cursor = child.walk();
        child.children(&mut init_cursor).for_each(|inner_child| {
            let Some(type_node) = inner_child.child_by_field_name("type_name") else {
                return;
            };
            match type_node.utf8_text(source).unwrap_or("") {
                "Property" => {
                    if let Some(mut prop) = extract_property(inner_child, source) {
                        if Some(&prop.name) == default_prop_name.as_ref() {
                            prop.modifier = QMLPropertyModifier::Default;
                        }
                        properties.push(prop);
                    }
                }
                "Signal" => {
                    if let Some(sig) = extract_signal(inner_child, source) {
                        signals.push(sig);
                    }
                }
                "Method" => {
                    if let Some(method) = extract_method(inner_child, source) {
                        methods.push(method);
                    }
                }
                _ => return,
            }
        });
    });

    if exports.is_empty() {
        return vec![QMLType {
            name: cpp_name.clone(),
            cpp_name: Some(cpp_name),
            kind: QMLTypeKind::Anonymous,
            prototype,
            module: None,
            extension,
            properties,
            signals,
            methods,
            location: None,
        }];
    }

    let kind = if is_value_type {
        QMLTypeKind::ValueType
    } else {
        QMLTypeKind::Object { creatable }
    };

    let last_idx = exports.len() - 1;
    let mut base = Some(QMLType {
        name: String::new(),
        cpp_name: Some(cpp_name),
        kind,
        prototype,
        module: None,
        extension,
        properties,
        signals,
        methods,
        location: None,
    });

    exports
        .into_iter()
        .enumerate()
        .map(|(i, (name, module))| {
            let mut ty = if i == last_idx {
                base.take().unwrap()
            } else {
                base.as_ref().unwrap().clone()
            };
            ty.name = name;
            ty.module = module;
            ty
        })
        .collect()
}

fn extract_property(node: Node, source: &[u8]) -> Option<QMLProperty> {
    let name = find_binding_value(node, "name", source)?;
    let type_name = find_binding_value(node, "type", source).unwrap_or_else(|| "var".to_string());
    let is_readonly =
        find_binding_value(node, "isReadonly", source).is_some_and(|val| val == "true");

    Some(QMLProperty {
        name,
        type_name: type_name.into(),
        modifier: if is_readonly {
            QMLPropertyModifier::Readonly
        } else {
            QMLPropertyModifier::None
        },
        range: None,
    })
}

fn extract_parameters(node: Node, source: &[u8]) -> Vec<QMLParameter> {
    let Some(init) = node
        .children(&mut node.walk())
        .find(|c| c.kind() == ts_kinds::UI_OBJECT_INITIALIZER)
    else {
        return Vec::new();
    };

    init.children(&mut init.walk())
        .filter(|child| {
            child
                .child_by_field_name("type_name")
                .and_then(|n| n.utf8_text(source).ok())
                == Some("Parameter")
        })
        .filter_map(|param_node| {
            let name =
                find_binding_value(param_node, "name", source).unwrap_or_else(|| "arg".to_string());
            let p_type = find_binding_value(param_node, "type", source).map(Into::into);
            Some(QMLParameter {
                name,
                type_name: p_type,
            })
        })
        .collect()
}

fn extract_signal(node: Node, source: &[u8]) -> Option<QMLSignal> {
    let name = find_binding_value(node, "name", source)?;
    let parameters = extract_parameters(node, source);
    Some(QMLSignal {
        name,
        parameters,
        range: None,
    })
}

fn extract_method(node: Node, source: &[u8]) -> Option<QMLMethod> {
    let name = find_binding_value(node, "name", source)?;
    let return_type = find_binding_value(node, "type", source).map(Into::into);
    let parameters = extract_parameters(node, source);
    Some(QMLMethod {
        name,
        return_type,
        parameters,
        range: None,
    })
}

fn find_binding_value(node: Node, key: &str, source: &[u8]) -> Option<String> {
    let mut cursor = node.walk();
    node.children(&mut cursor).find_map(|child| {
        if child.kind() != ts_kinds::UI_OBJECT_INITIALIZER {
            return None;
        }
        let mut init_cursor = child.walk();
        child.children(&mut init_cursor).find_map(|inner_child| {
            if inner_child.kind() != ts_kinds::UI_BINDING {
                return None;
            }
            let name_node = inner_child.child_by_field_name("name")?;
            if name_node.utf8_text(source).unwrap_or("") != key {
                return None;
            }
            let value_node = inner_child.child_by_field_name("value")?;
            let raw_string = value_node.utf8_text(source).unwrap_or("");
            return Some(
                raw_string
                    .trim_matches(&['"', '\'', ';', '“', ' ', '\n'])
                    .to_string(),
            );
        })
    })
}

/// Extracts all unique `(qml_name, module)` pairs from an `exports` list
/// When the same QML name appears across multiple versions, the latest entry wins
fn resolve_exports(raw_exports: Option<String>) -> Vec<(String, Option<String>)> {
    let Some(binding) = raw_exports else {
        return Vec::new();
    };

    let mut resolved: Vec<_> = Vec::new();

    for export in binding.split('"').skip(1).step_by(2) {
        let Some(name_and_module) = export.split_whitespace().next() else {
            continue;
        };

        let (name, module) = match name_and_module.split_once('/') {
            Some((module, name)) => (name.to_string(), Some(module.to_string())),
            None if !name_and_module.is_empty() => (name_and_module.to_string(), None),
            None => continue,
        };

        if let Some(existing) = resolved.iter_mut().find(|(n, _)| n == &name) {
            existing.1 = module;
        } else {
            resolved.push((name, module));
        }
    }

    resolved
}
