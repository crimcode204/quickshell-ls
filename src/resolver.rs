use std::collections::HashSet;
use tree_sitter::Node;

mod references;
mod scope;
mod types;

pub use references::*;
pub use scope::*;
pub use types::*;

use crate::{
    doc_state::{DocState, LocalInstance},
    qml::{QMLMember, QMLMethod, QMLProperty, QMLSignal, QMLType},
    registry::ComponentRegistry,
    ts_kinds,
};

pub enum ExpressionMember<'a> {
    LocalProperty {
        property: &'a QMLProperty,
        instance: &'a LocalInstance,
    },
    GlobalProperty {
        property: &'a QMLProperty,
        component: &'a QMLType,
    },
    LocalSignal {
        signal: &'a QMLSignal,
        instance: &'a LocalInstance,
    },
    GlobalSignal {
        signal: &'a QMLSignal,
        component: &'a QMLType,
    },
    LocalMethod {
        method: &'a QMLMethod,
        instance: &'a LocalInstance,
    },
    GlobalMethod {
        method: &'a QMLMethod,
        component: &'a QMLType,
    },
    Component(&'a QMLType),
    IdReference(&'a LocalInstance),
}

impl<'a> PartialEq for ExpressionMember<'a> {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (
                Self::LocalProperty { property: p1, .. },
                Self::LocalProperty { property: p2, .. },
            ) => std::ptr::eq(*p1, *p2),
            (
                Self::GlobalProperty { property: p1, .. },
                Self::GlobalProperty { property: p2, .. },
            ) => std::ptr::eq(*p1, *p2),
            (
                Self::LocalProperty {
                    property: lp,
                    instance,
                },
                Self::GlobalProperty {
                    property: gp,
                    component,
                },
            )
            | (
                Self::GlobalProperty {
                    property: gp,
                    component,
                },
                Self::LocalProperty {
                    property: lp,
                    instance,
                },
            ) => {
                lp.name == gp.name
                    && instance.registered_name.as_deref() == Some(component.name.as_str())
            }
            (Self::LocalSignal { signal: s1, .. }, Self::LocalSignal { signal: s2, .. }) => {
                std::ptr::eq(*s1, *s2)
            }
            (Self::GlobalSignal { signal: s1, .. }, Self::GlobalSignal { signal: s2, .. }) => {
                std::ptr::eq(*s1, *s2)
            }
            (
                Self::LocalSignal {
                    signal: ls,
                    instance,
                },
                Self::GlobalSignal {
                    signal: gs,
                    component,
                },
            )
            | (
                Self::GlobalSignal {
                    signal: gs,
                    component,
                },
                Self::LocalSignal {
                    signal: ls,
                    instance,
                },
            ) => {
                ls.name == gs.name
                    && instance.registered_name.as_deref() == Some(component.name.as_str())
            }
            (Self::LocalMethod { method: m1, .. }, Self::LocalMethod { method: m2, .. }) => {
                std::ptr::eq(*m1, *m2)
            }
            (Self::GlobalMethod { method: m1, .. }, Self::GlobalMethod { method: m2, .. }) => {
                std::ptr::eq(*m1, *m2)
            }
            (
                Self::LocalMethod {
                    method: lm,
                    instance,
                },
                Self::GlobalMethod {
                    method: gm,
                    component,
                },
            )
            | (
                Self::GlobalMethod {
                    method: gm,
                    component,
                },
                Self::LocalMethod {
                    method: lm,
                    instance,
                },
            ) => {
                lm.name == gm.name
                    && instance.registered_name.as_deref() == Some(component.name.as_str())
            }
            (Self::Component(c1), Self::Component(c2)) => std::ptr::eq(*c1, *c2),
            (Self::IdReference(i1), Self::IdReference(i2)) => std::ptr::eq(*i1, *i2),
            _ => false,
        }
    }
}

impl<'a> Eq for ExpressionMember<'a> {}

pub trait ResolvableMember: QMLMember + Sized {
    fn on_type(ty: &QMLType) -> &[Self];
    fn on_instance(inst: &LocalInstance) -> &[Self];
    fn into_local<'a>(member: &'a Self, instance: &'a LocalInstance) -> ExpressionMember<'a>;
    fn into_global<'a>(member: &'a Self, component: &'a QMLType) -> ExpressionMember<'a>;
}

impl ResolvableMember for QMLProperty {
    fn on_type(ty: &QMLType) -> &[Self] {
        &ty.properties
    }

    fn on_instance(inst: &LocalInstance) -> &[Self] {
        &inst.properties
    }

    fn into_local<'a>(member: &'a Self, instance: &'a LocalInstance) -> ExpressionMember<'a> {
        ExpressionMember::LocalProperty {
            property: member,
            instance,
        }
    }

    fn into_global<'a>(member: &'a Self, component: &'a QMLType) -> ExpressionMember<'a> {
        ExpressionMember::GlobalProperty {
            property: member,
            component,
        }
    }
}

impl ResolvableMember for QMLSignal {
    fn on_type(ty: &QMLType) -> &[Self] {
        &ty.signals
    }

    fn on_instance(inst: &LocalInstance) -> &[Self] {
        &inst.signals
    }

    fn into_local<'a>(member: &'a Self, instance: &'a LocalInstance) -> ExpressionMember<'a> {
        ExpressionMember::LocalSignal {
            signal: member,
            instance,
        }
    }

    fn into_global<'a>(member: &'a Self, component: &'a QMLType) -> ExpressionMember<'a> {
        ExpressionMember::GlobalSignal {
            signal: member,
            component,
        }
    }
}

impl ResolvableMember for QMLMethod {
    fn on_type(ty: &QMLType) -> &[Self] {
        &ty.methods
    }

    fn on_instance(inst: &LocalInstance) -> &[Self] {
        &inst.methods
    }

    fn into_local<'a>(member: &'a Self, instance: &'a LocalInstance) -> ExpressionMember<'a> {
        ExpressionMember::LocalMethod {
            method: member,
            instance,
        }
    }

    fn into_global<'a>(member: &'a Self, component: &'a QMLType) -> ExpressionMember<'a> {
        ExpressionMember::GlobalMethod {
            method: member,
            component,
        }
    }
}

pub fn resolve_expression<'a>(
    node: tree_sitter::Node<'_>,
    doc_state: &'a DocState,
    registry: &'a ComponentRegistry,
) -> Option<ExpressionMember<'a>> {
    match node.kind() {
        ts_kinds::IDENTIFIER | ts_kinds::TYPE_IDENTIFIER => {
            let name = doc_state.node_text(&node);

            if let Some(parent) = node.parent() {
                if parent.kind() == ts_kinds::UI_OBJECT_DEFINITION
                    && let Some(type_node) = parent.child_by_field_name("type_name")
                    && type_node.id() == node.id()
                    && name.chars().next().is_some_and(|c| c.is_lowercase())
                {
                    let path = resolve_instance_path(node.start_byte(), doc_state, registry);
                    if path.len() >= 2
                        && let (parent_inst, Some(parent_type)) = &path[path.len() - 2]
                    {
                        if let Some(property) =
                            parent_inst.properties.iter().find(|p| p.name == name)
                        {
                            return Some(ExpressionMember::LocalProperty {
                                property,
                                instance: parent_inst,
                            });
                        }
                        return resolve_on_type::<QMLProperty>(
                            parent_type,
                            &name,
                            doc_state,
                            registry,
                        );
                    }
                }

                if parent.kind() == ts_kinds::UI_INLINE_COMPONENT
                    && let Some(name_node) = parent.child_by_field_name("name")
                    && name_node.id() == node.id()
                    && let Some(comp) = resolve_component(&name, doc_state, registry)
                {
                    return Some(ExpressionMember::Component(comp));
                }

                if parent.kind() == ts_kinds::NESTED_IDENTIFIER
                    && let Some(right_node) = parent.child(2)
                    && right_node.id() == node.id()
                    && let Some(object_node) = parent.child(0)
                {
                    return resolve_member_access(object_node, &name, doc_state, registry);
                }

                if let Some(name_node) = parent.child_by_field_name("name")
                    && name_node.id() == node.id()
                {
                    match parent.kind() {
                        ts_kinds::UI_PROPERTY => {
                            return resolve_property_in_scope(
                                node.start_byte(),
                                &name,
                                doc_state,
                                registry,
                            );
                        }
                        ts_kinds::UI_SIGNAL | ts_kinds::FUNCTION_DECLARATION => {
                            return resolve_signal_or_method_in_scope(
                                node.start_byte(),
                                &name,
                                doc_state,
                                registry,
                            );
                        }
                        ts_kinds::UI_BINDING => {
                            return resolve_signal_handler_at(
                                node.start_byte(),
                                &name,
                                doc_state,
                                registry,
                            )
                            .or_else(|| {
                                resolve_binding_property_at(
                                    node.start_byte(),
                                    &name,
                                    doc_state,
                                    registry,
                                )
                            });
                        }
                        _ => {}
                    }
                }
            }

            resolve_identifier(node.start_byte(), &name, doc_state, registry)
        }
        ts_kinds::PROPERTY_IDENTIFIER => {
            if let Some(parent) = node.parent() {
                let object_node = parent.child_by_field_name("object")?;
                let prop_name = doc_state.node_text(&node);
                return resolve_member_access(object_node, &prop_name, doc_state, registry);
            }
            None
        }
        ts_kinds::MEMBER_EXPRESSION | ts_kinds::NESTED_IDENTIFIER => {
            let object_node = node
                .child_by_field_name("object")
                .or_else(|| node.child(0))?;
            let property_node = node
                .child_by_field_name("property")
                .or_else(|| node.child(2))?;

            let property_name = doc_state.node_text(&property_node);

            resolve_member_access(object_node, &property_name, doc_state, registry)
        }
        _ => None,
    }
}

pub fn resolve_identifier<'a>(
    byte_offset: usize,
    name: &str,
    doc_state: &'a DocState,
    registry: &'a ComponentRegistry,
) -> Option<ExpressionMember<'a>> {
    if name == "parent"
        && let Some(parent_instance) = resolve_parent_instance(byte_offset, doc_state)
    {
        return Some(ExpressionMember::IdReference(parent_instance));
    }

    if let Some(instance) = resolve_id(name, doc_state) {
        return Some(ExpressionMember::IdReference(instance));
    }

    if let Some(resolved) = resolve_property_in_scope(byte_offset, name, doc_state, registry)
        .or_else(|| resolve_signal_or_method_in_scope(byte_offset, name, doc_state, registry))
    {
        return Some(resolved);
    }

    if let Some(component) = resolve_component(name, doc_state, registry) {
        return Some(ExpressionMember::Component(component));
    }

    None
}

pub fn resolve_member_access<'a>(
    object_node: Node,
    member_name: &str,
    doc_state: &'a DocState,
    registry: &'a ComponentRegistry,
) -> Option<ExpressionMember<'a>> {
    let base = resolve_expression(object_node, doc_state, registry)?;

    if let ExpressionMember::IdReference(instance) = base {
        if let Some(property) = instance.properties.iter().find(|p| p.name == member_name) {
            return Some(ExpressionMember::LocalProperty { property, instance });
        }
        if let Some(method) = instance.methods.iter().find(|m| m.name == member_name) {
            return Some(ExpressionMember::LocalMethod { method, instance });
        }
        if let Some(signal) = instance.signals.iter().find(|s| s.name == member_name) {
            return Some(ExpressionMember::LocalSignal { signal, instance });
        }
    }

    let target_type = resolve_member_target_type(&base, doc_state, registry)?;
    resolve_on_type::<QMLProperty>(target_type, member_name, doc_state, registry)
        .or_else(|| resolve_on_type::<QMLMethod>(target_type, member_name, doc_state, registry))
        .or_else(|| resolve_on_type::<QMLSignal>(target_type, member_name, doc_state, registry))
}

pub fn resolve_member_list<'a, M: ResolvableMember>(
    base_node: Node,
    doc_state: &'a DocState,
    registry: &'a ComponentRegistry,
) -> Vec<(&'a M, &'a str)> {
    let Some(base) = resolve_expression(base_node, doc_state, registry) else {
        return Vec::new();
    };

    if let ExpressionMember::IdReference(instance) = base {
        let mut members = Vec::new();
        let mut seen = HashSet::new();

        for member in M::on_instance(instance) {
            if seen.insert(member.name()) {
                members.push((member, instance.type_name.as_str()));
            }
        }
        for (member, owner) in collect_type_members::<M>(&instance.type_name, doc_state, registry) {
            if seen.insert(member.name()) {
                members.push((member, owner));
            }
        }
        return members;
    }

    resolve_member_target_type(&base, doc_state, registry).map_or_else(Vec::new, |t| {
        collect_type_members::<M>(t, doc_state, registry)
    })
}
