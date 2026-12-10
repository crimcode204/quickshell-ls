use std::path::Path;

use tower_lsp::lsp_types::{Location, Url};
use tree_sitter::{Node, Parser};

use crate::{qml::QMLType, ts_kinds};

pub fn parse_qml_file(source: &str, file_path: &Path, root_path: &Path) -> Vec<QMLType> {
    let mut parser = Parser::new();
    parser
        .set_language(&tree_sitter_qmljs::LANGUAGE.into())
        .unwrap();

    let tree = parser.parse(source, None).unwrap();
    extract_qml_file_components(tree.root_node(), source.as_bytes(), file_path, root_path)
}

pub fn extract_qml_file_components(
    root_node: Node,
    text_bytes: &[u8],
    file_path: &Path,
    root_path: &Path,
) -> Vec<QMLType> {
    let mut components = Vec::new();

    let file_url = Url::from_file_path(file_path).ok();

    let file_name = file_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or_default();

    let module_name = file_path
        .parent()
        .and_then(|p| p.strip_prefix(&root_path).ok())
        .and_then(|p| p.to_str())
        .map(|p| {
            if p.is_empty() {
                "qs".to_string()
            } else {
                format!("qs.{}", p).replace("/", ".")
            }
        })
        .unwrap_or_else(|| "Local Project".to_string());

    let mut cursor = root_node.walk();

    // Main component
    if let Some(root_object) = root_node
        .children(&mut cursor)
        .find(|n| n.kind() == ts_kinds::UI_OBJECT_DEFINITION)
    {
        let prototype = root_object
            .child_by_field_name("type_name")
            .and_then(|n| n.utf8_text(text_bytes).ok())
            .map(String::from);

        let (properties, signals, methods) = root_object
            .children(&mut root_object.walk())
            .find(|node| node.kind() == ts_kinds::UI_OBJECT_INITIALIZER)
            .map(|init| crate::qml::extractors::extract_members(init, text_bytes))
            .unwrap_or_default();

        let location = file_url.clone().map(|uri| Location {
            uri,
            range: crate::qml::node_to_lsp_range(root_object),
        });

        let component = QMLType {
            name: file_name.to_string(),
            cpp_name: None,
            kind: crate::qml::QMLTypeKind::Object { creatable: true },
            prototype,
            module: Some(module_name.clone()),
            extension: None,
            properties,
            signals,
            methods,
            location,
        };
        components.push(component);
    }

    let mut nodes_to_visit = vec![root_node];
    let mut cursor = root_node.walk();

    // Inline components
    while let Some(node) = nodes_to_visit.pop() {
        if node.kind() == ts_kinds::UI_INLINE_COMPONENT
            && let Some(comp_node) = node.child_by_field_name("component")
        {
            let name = node
                .child_by_field_name("name")
                .and_then(|n| n.utf8_text(text_bytes).ok())
                .unwrap_or_default();

            let prototype = comp_node
                .child_by_field_name("type_name")
                .and_then(|n| n.utf8_text(text_bytes).ok())
                .map(String::from);

            let (properties, signals, methods) = comp_node
                .children(&mut comp_node.walk())
                .find(|node| node.kind() == ts_kinds::UI_OBJECT_INITIALIZER)
                .map(|init| crate::qml::extractors::extract_members(init, text_bytes))
                .unwrap_or_default();

            let composite_name = format!("{}.{}", file_name, name);

            let location = file_url.clone().map(|uri| Location {
                uri,
                range: crate::qml::node_to_lsp_range(node),
            });

            let component = QMLType {
                name: composite_name,
                cpp_name: None,
                kind: crate::qml::QMLTypeKind::Object { creatable: true },
                prototype,
                module: Some(module_name.clone()),
                extension: None,
                properties,
                signals,
                methods,
                location,
            };

            components.push(component);
        }

        for child in node.children(&mut cursor) {
            nodes_to_visit.push(child);
        }
    }

    components
}
