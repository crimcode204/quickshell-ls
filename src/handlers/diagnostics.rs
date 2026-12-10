use tower_lsp::lsp_types::{Diagnostic, DiagnosticSeverity, NumberOrString, Range};
use tree_sitter::Node;

use crate::{
    doc_state::DocState,
    qml::{QMLProperty, node_to_lsp_range},
    registry::ComponentRegistry,
    resolver::{
        effective_instance_at, resolve_component, resolve_expression, resolve_instance_path,
        resolve_on_type,
    },
    ts_kinds,
};

pub struct QMLDiagnostic {
    range: Range,
    kind: DiagnosticKind,
}

pub enum DiagnosticKind {
    SyntaxError,
    MissingToken(String),
    UnknownComponent(String),
    UnknownProperty {
        prop_name: String,
        owner_name: String,
    },
}

impl QMLDiagnostic {
    fn new(node: Node, kind: DiagnosticKind) -> Self {
        Self {
            range: node_to_lsp_range(node),
            kind,
        }
    }
}

impl DiagnosticKind {
    fn severity(&self) -> DiagnosticSeverity {
        match self {
            Self::SyntaxError | Self::MissingToken(_) | Self::UnknownComponent(_) => {
                DiagnosticSeverity::ERROR
            }
            Self::UnknownProperty { .. } => DiagnosticSeverity::WARNING,
        }
    }

    fn code(&self) -> &'static str {
        match self {
            Self::SyntaxError => "syntax-error",
            Self::MissingToken(_) => "missing-token",
            Self::UnknownComponent(_) => "unknown-component",
            Self::UnknownProperty { .. } => "unknown-property",
        }
    }

    fn message(&self) -> String {
        match self {
            Self::SyntaxError => "Syntax error".to_string(),
            Self::MissingToken(token) => format!("Missing `{token}`"),
            Self::UnknownComponent(comp_name) => format!("Unknown component `{comp_name}`"),
            Self::UnknownProperty {
                prop_name,
                owner_name,
            } => {
                format!("Unknown property `{prop_name}` on `{owner_name}`")
            }
        }
    }
}

impl From<QMLDiagnostic> for Diagnostic {
    fn from(diag: QMLDiagnostic) -> Self {
        Self {
            range: diag.range,
            severity: Some(diag.kind.severity()),
            code: Some(NumberOrString::String(diag.kind.code().to_string())),
            source: Some("quickshell-lsp".to_string()),
            message: diag.kind.message(),
            ..Default::default()
        }
    }
}

pub fn diagnostics(doc_state: &DocState, registry: &ComponentRegistry) -> Vec<Diagnostic> {
    collect_diagnostics(doc_state, registry)
        .into_iter()
        .map(Into::into)
        .collect()
}

fn collect_diagnostics(doc_state: &DocState, registry: &ComponentRegistry) -> Vec<QMLDiagnostic> {
    let mut results = Vec::new();
    let mut stack = vec![doc_state.tree.root_node()];
    let mut cursor = doc_state.tree.walk();

    while let Some(node) = stack.pop() {
        if node.is_error() {
            results.push(QMLDiagnostic::new(node, DiagnosticKind::SyntaxError));
            continue;
        }

        if node.is_missing() {
            results.push(QMLDiagnostic::new(
                node,
                DiagnosticKind::MissingToken(node.kind().to_string()),
            ));
            continue;
        }

        match node.kind() {
            ts_kinds::UI_OBJECT_DEFINITION => {
                check_object_type(node, doc_state, registry, &mut results);
            }
            ts_kinds::UI_BINDING => {
                check_binding(node, doc_state, registry, &mut results);
            }
            _ => {}
        }

        node.children(&mut cursor)
            .for_each(|child| stack.push(child));
    }

    results
}

fn check_object_type(
    node: Node,
    doc_state: &DocState,
    registry: &ComponentRegistry,
    out: &mut Vec<QMLDiagnostic>,
) {
    let Some(type_node) = node.child_by_field_name("type_name") else {
        return;
    };

    if type_node.kind() != ts_kinds::IDENTIFIER {
        return;
    }

    let type_name = doc_state.node_text(&type_node);
    if type_name.chars().next().is_some_and(|c| c.is_lowercase()) {
        let path = resolve_instance_path(type_node.start_byte(), doc_state, registry);
        if path.len() >= 2 {
            let (_, parent_type) = &path[path.len() - 2];
            let (_, grouped_type) = &path[path.len() - 1];
            if let Some(owner_name) = parent_type
                && resolve_component(owner_name, doc_state, registry).is_some()
                && grouped_type.is_none()
            {
                out.push(QMLDiagnostic::new(
                    type_node,
                    DiagnosticKind::UnknownProperty {
                        prop_name: type_name,
                        owner_name: registry.display_type_name(owner_name).to_string(),
                    },
                ));
            }
        }
        return;
    }

    if resolve_component(&type_name, doc_state, registry).is_none() {
        out.push(QMLDiagnostic::new(
            type_node,
            DiagnosticKind::UnknownComponent(type_name),
        ));
    }
}

fn check_binding(
    node: Node,
    doc_state: &DocState,
    registry: &ComponentRegistry,
    out: &mut Vec<QMLDiagnostic>,
) {
    let Some(name_node) = node.child_by_field_name("name") else {
        return;
    };

    match name_node.kind() {
        ts_kinds::IDENTIFIER => {
            let prop_name = doc_state.node_text(&name_node);
            if prop_name == "id" || is_signal_handler(&prop_name) {
                return;
            }

            let Some((instance, Some(effective_type))) =
                effective_instance_at(name_node.start_byte(), doc_state, registry)
            else {
                return;
            };

            if resolve_component(&effective_type, doc_state, registry).is_none() {
                return;
            }

            let exists_locally = !instance.is_grouped_property
                && instance.properties.iter().any(|p| p.name == prop_name);
            if !exists_locally
                && resolve_on_type::<QMLProperty>(&effective_type, &prop_name, doc_state, registry)
                    .is_none()
            {
                out.push(QMLDiagnostic::new(
                    name_node,
                    DiagnosticKind::UnknownProperty {
                        prop_name,
                        owner_name: registry.display_type_name(&effective_type).to_string(),
                    },
                ));
            }
        }
        ts_kinds::NESTED_IDENTIFIER => {
            let (Some(object_node), Some(right_node)) = (name_node.child(0), name_node.child(2))
            else {
                return;
            };

            let base_name = doc_state.node_text(&object_node);
            if base_name.chars().next().is_some_and(|c| c.is_uppercase()) {
                return;
            }

            let prop_name = doc_state.node_text(&right_node);
            if is_signal_handler(&prop_name) {
                return;
            }

            if resolve_expression(object_node, doc_state, registry).is_some()
                && resolve_expression(right_node, doc_state, registry).is_none()
            {
                out.push(QMLDiagnostic::new(
                    right_node,
                    DiagnosticKind::UnknownProperty {
                        prop_name,
                        owner_name: base_name,
                    },
                ));
            }
        }
        _ => {}
    }
}

fn is_signal_handler(name: &str) -> bool {
    name.strip_prefix("on")
        .and_then(|rest| rest.chars().next())
        .is_some_and(|c| c.is_uppercase())
}
