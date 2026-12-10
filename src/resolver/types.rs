use std::collections::HashSet;

use crate::{
    doc_state::DocState,
    qml::QMLType,
    registry::ComponentRegistry,
    resolver::{ExpressionMember, ResolvableMember},
};

pub fn resolve_component<'a>(
    name: &str,
    doc_state: &DocState,
    registry: &'a ComponentRegistry,
) -> Option<&'a QMLType> {
    let local_name = format!("{}.{}", doc_state.name, name);
    if let Some(comp) = registry.component(&local_name) {
        return Some(comp);
    }

    if let Some(comp) = registry.component(name) {
        return Some(comp);
    }

    registry.resolve_by_cpp_name(name)
}

fn owner_file_prefix(owner_name: &str) -> &str {
    owner_name.split('.').next().unwrap_or(owner_name)
}

pub(super) fn resolve_component_in_context<'a>(
    name: &str,
    owner_name: Option<&str>,
    doc_state: &'a DocState,
    registry: &'a ComponentRegistry,
) -> Option<&'a QMLType> {
    if let Some(owner) = owner_name {
        let owner_scoped = format!("{}.{}", owner_file_prefix(owner), name);
        if let Some(comp) = registry.component(&owner_scoped) {
            return Some(comp);
        }
    }

    resolve_component(name, doc_state, registry)
}

pub(super) fn walk_type_hierarchy<'a, F>(
    type_name: &str,
    doc_state: &'a DocState,
    registry: &'a ComponentRegistry,
    mut visit: F,
) where
    F: FnMut(&'a QMLType, &'a QMLType) -> bool,
{
    let mut visited = HashSet::new();
    let mut stack: Vec<(&str, Option<&'a QMLType>)> = vec![(type_name, None)];

    while let Some((name, owner_override)) = stack.pop() {
        let Some(comp) = resolve_component(name, doc_state, registry) else {
            continue;
        };
        if !visited.insert(comp.name.as_str()) {
            continue;
        }
        let owner = owner_override.unwrap_or(comp);
        if visit(comp, owner) {
            return;
        }

        if let Some(proto) = comp.prototype.as_deref() {
            stack.push((proto, None));
        }
        if let Some(ext) = comp.extension.as_deref() {
            stack.push((ext, Some(owner)));
        }
    }
}

pub(super) fn resolve_member_target_type<'a>(
    member: &ExpressionMember<'a>,
    doc_state: &'a DocState,
    registry: &'a ComponentRegistry,
) -> Option<&'a str> {
    match member {
        ExpressionMember::LocalProperty { property, .. } => {
            resolve_component(&property.type_name, doc_state, registry).map(|c| c.name.as_str())
        }
        ExpressionMember::GlobalProperty {
            property,
            component,
        } => resolve_component_in_context(
            &property.type_name,
            Some(&component.name),
            doc_state,
            registry,
        )
        .map(|c| c.name.as_str()),
        ExpressionMember::LocalSignal { .. } | ExpressionMember::GlobalSignal { .. } => None,
        ExpressionMember::LocalMethod { method, .. } => method
            .return_type
            .as_deref()
            .and_then(|t| resolve_component(t, doc_state, registry))
            .map(|c| c.name.as_str()),
        ExpressionMember::GlobalMethod { method, component } => method
            .return_type
            .as_deref()
            .and_then(|t| {
                resolve_component_in_context(t, Some(&component.name), doc_state, registry)
            })
            .map(|c| c.name.as_str()),
        ExpressionMember::Component(component) => Some(component.name.as_str()),
        ExpressionMember::IdReference(instance) => Some(instance.type_name.as_str()),
    }
}

pub fn resolve_on_type<'a, M: ResolvableMember + 'a>(
    type_name: &str,
    member_name: &str,
    doc_state: &'a DocState,
    registry: &'a ComponentRegistry,
) -> Option<ExpressionMember<'a>> {
    let mut found = None;
    walk_type_hierarchy(type_name, doc_state, registry, |comp, owner| {
        if let Some(member) = M::on_type(comp).iter().find(|m| m.name() == member_name) {
            found = Some(M::into_global(member, owner));
            return true;
        }
        false
    });
    found
}

pub fn collect_type_members<'a, M: ResolvableMember>(
    type_name: &str,
    doc_state: &'a DocState,
    registry: &'a ComponentRegistry,
) -> Vec<(&'a M, &'a str)> {
    let mut members = Vec::new();
    let mut seen = HashSet::new();

    walk_type_hierarchy(type_name, doc_state, registry, |comp, owner| {
        let owner_name = owner.name.as_str();
        for member in M::on_type(comp) {
            if seen.insert(member.name()) {
                members.push((member, owner_name));
            }
        }
        false
    });

    members
}
