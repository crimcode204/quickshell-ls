use std::str::FromStr;

use tree_sitter::Node;

use crate::{
    qml::{
        QMLMethod, QMLParameter, QMLProperty, QMLPropertyModifier, QMLSignal, node_to_lsp_range,
    },
    ts_kinds,
};

pub fn extract_property(node: Node, source: &[u8]) -> Option<QMLProperty> {
    let name = node
        .child_by_field_name("name")?
        .utf8_text(source)
        .ok()?
        .to_string();
    let type_name = node
        .child_by_field_name("type")
        .or_else(|| node.child_by_field_name("type_name"))
        .and_then(|n| n.utf8_text(source).ok())
        .unwrap_or("var")
        .to_string();
    let modifier = node
        .children(&mut node.walk())
        .find(|inner_child| inner_child.kind() == ts_kinds::UI_PROPERTY_MODIFIER)
        .and_then(|inner_child| inner_child.utf8_text(source).ok())
        .and_then(|text| QMLPropertyModifier::from_str(text).ok())
        .unwrap_or_default();

    Some(QMLProperty {
        name,
        type_name: type_name,
        modifier,
        range: Some(node_to_lsp_range(node)),
    })
}

pub fn extract_signal(node: Node, source: &[u8]) -> Option<QMLSignal> {
    let name = node
        .child_by_field_name("name")?
        .utf8_text(source)
        .ok()?
        .to_string();

    let mut parameters = Vec::new();
    let mut stack = vec![node];
    let mut cursor = node.walk();

    while let Some(current) = stack.pop() {
        if current.kind() == ts_kinds::UI_SIGNAL_PARAMETER {
            let p_name = current
                .child_by_field_name("name")
                .or_else(|| current.named_child(1))
                .or_else(|| current.named_child(0))
                .and_then(|n| n.utf8_text(source).ok())
                .unwrap_or_default()
                .to_string();
            let type_name = current
                .child_by_field_name("type")
                .and_then(|n| n.utf8_text(source).ok())
                .map(|t| t.to_string().into());
            if !p_name.is_empty() {
                parameters.push(QMLParameter {
                    name: p_name,
                    type_name,
                });
            }
        }
        current.children(&mut cursor).for_each(|c| stack.push(c));
    }

    parameters.reverse();

    Some(QMLSignal {
        name,
        parameters,
        range: Some(node_to_lsp_range(node)),
    })
}

pub fn extract_method(node: Node, source: &[u8]) -> Option<QMLMethod> {
    let name = node
        .child_by_field_name("name")?
        .utf8_text(source)
        .ok()?
        .to_string();

    let parameters = node
        .child_by_field_name("parameters")
        .map(|params_node| {
            let mut cursor = params_node.walk();
            params_node
                .named_children(&mut cursor)
                .filter_map(|param| {
                    let p_name = param
                        .child_by_field_name("pattern")
                        .unwrap_or(param)
                        .utf8_text(source)
                        .ok()?
                        .to_string();
                    let type_name = param
                        .child_by_field_name("type")
                        .and_then(|n| n.utf8_text(source).ok())
                        .map(|t| t.trim_start_matches(':').trim().to_string().into());
                    Some(QMLParameter {
                        name: p_name,
                        type_name,
                    })
                })
                .collect()
        })
        .unwrap_or_default();

    let return_type = node
        .child_by_field_name("return_type")
        .and_then(|t| t.utf8_text(source).ok())
        .map(|t| t.trim_start_matches(':').trim().to_string().into());

    Some(QMLMethod {
        name,
        return_type,
        parameters,
        range: Some(node_to_lsp_range(node)),
    })
}

pub fn extract_members(
    init_node: Node,
    source: &[u8],
) -> (Vec<QMLProperty>, Vec<QMLSignal>, Vec<QMLMethod>) {
    let mut properties = Vec::new();
    let mut signals = Vec::new();
    let mut methods = Vec::new();
    let mut cursor = init_node.walk();

    for child in init_node.children(&mut cursor) {
        match child.kind() {
            ts_kinds::UI_PROPERTY => {
                if let Some(prop) = extract_property(child, source) {
                    properties.push(prop);
                }
            }
            ts_kinds::UI_SIGNAL => {
                if let Some(sig) = extract_signal(child, source) {
                    signals.push(sig);
                }
            }
            ts_kinds::FUNCTION_DECLARATION => {
                if let Some(method) = extract_method(child, source) {
                    methods.push(method);
                }
            }
            _ => {}
        }
    }

    (properties, signals, methods)
}
