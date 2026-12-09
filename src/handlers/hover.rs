use tower_lsp::lsp_types::{Hover, HoverContents, MarkupContent, MarkupKind};

use crate::{
    doc_state::DocState,
    handlers::{
        QT_DOCS,
        resolver::{ExpressionMember, resolve_expression},
    },
    qml::{QMLMember, QMLType},
    registry::ComponentRegistry,
};

pub fn hover(
    position: tower_lsp::lsp_types::Position,
    doc_state: &DocState,
    registry: &ComponentRegistry,
) -> Option<Hover> {
    let node = doc_state.node_at(position)?;

    match resolve_expression(node, doc_state, registry)? {
        ExpressionMember::LocalProperty { property, instance } => {
            return Some(member_hover_info(property, &instance.type_name, registry));
        }
        ExpressionMember::GlobalProperty {
            property,
            component,
        } => return Some(member_hover_info(property, &component.name, registry)),
        ExpressionMember::LocalSignal { signal, instance } => {
            return Some(member_hover_info(signal, &instance.type_name, registry));
        }
        ExpressionMember::GlobalSignal { signal, component } => {
            return Some(member_hover_info(signal, &component.name, registry));
        }
        ExpressionMember::LocalMethod { method, instance } => {
            return Some(member_hover_info(method, &instance.type_name, registry));
        }
        ExpressionMember::GlobalMethod { method, component } => {
            return Some(member_hover_info(method, &component.name, registry));
        }
        ExpressionMember::Component(component) => {
            return Some(component_hover_info(&component, &registry));
        }
        ExpressionMember::IdReference(instance) => {
            let signature = format!("id {}: {}", doc_state.node_text(&node), instance.type_name);
            let mut builder = HoverBuilder::new().signature(signature);

            if let Some(docs) = QT_DOCS.get(&instance.type_name) {
                builder = builder.docs(&docs.description);
            }

            return Some(builder.build());
        }
    }
}

fn component_hover_info(component: &QMLType, registry: &ComponentRegistry) -> Hover {
    let module_str = component.module.as_deref().unwrap_or("");
    let proto_str = component
        .prototype
        .as_deref()
        .map(|p| registry.display_type_name(p))
        .unwrap_or("");

    let module = if module_str.is_empty() {
        String::new()
    } else {
        format!("import {}\n\n", module_str)
    };
    let keyword = if component.is_value_type() {
        "value type"
    } else {
        "component"
    };
    let prototype = if proto_str.is_empty() {
        String::new()
    } else {
        format!(" : {}", proto_str)
    };

    let signature = format!("{}{} {}{}", module, keyword, component.name, prototype);

    let mut builder = HoverBuilder::new().signature(signature);

    if let Some(docs) = QT_DOCS.get(&component.name) {
        builder = builder.docs(&docs.description);
    }

    builder.build()
}

fn member_hover_info(member: &impl QMLMember, owner: &str, registry: &ComponentRegistry) -> Hover {
    let mut builder = HoverBuilder::new()
        .signature(member.format_signature(registry))
        .prop_owner(owner);

    if let Some(desc) = QT_DOCS
        .get(owner)
        .and_then(|docs| docs.members.get(member.name()))
    {
        builder = builder.docs(desc)
    }

    builder.build()
}

#[derive(Default)]
struct HoverBuilder {
    signature: String,
    prop_owner: Option<String>,
    docs: Option<String>,
}

impl HoverBuilder {
    fn new() -> Self {
        Self::default()
    }

    fn signature(mut self, sig: impl Into<String>) -> Self {
        self.signature = sig.into();
        self
    }

    fn prop_owner(mut self, owner: impl Into<String>) -> Self {
        self.prop_owner = Some(owner.into());
        self
    }

    fn docs(mut self, docs: impl Into<String>) -> Self {
        self.docs = Some(docs.into());
        self
    }

    fn build(self) -> Hover {
        let mut markdown = String::with_capacity(32);

        if let Some(owner) = self.prop_owner {
            markdown.push_str(&format!("**{}**\n\n", owner));
        }

        markdown.push_str(&format!("```qml\n{}\n```", self.signature));

        if let Some(docs) = self.docs {
            markdown.push_str(&format!("\n\n{}", docs));
        }

        Hover {
            contents: HoverContents::Markup(MarkupContent {
                kind: MarkupKind::Markdown,
                value: markdown,
            }),
            range: None,
        }
    }
}
