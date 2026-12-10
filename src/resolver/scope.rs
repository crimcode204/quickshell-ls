use std::collections::HashSet;

use crate::{
    doc_state::{DocState, LocalInstance},
    qml::{QMLMethod, QMLProperty, QMLSignal},
    registry::ComponentRegistry,
    resolver::{
        ExpressionMember, ResolvableMember, collect_type_members, resolve_component_in_context,
        resolve_on_type,
    },
};

fn instance_path<'a>(
    instances: &'a [LocalInstance],
    byte_offset: usize,
    path: &mut Vec<&'a LocalInstance>,
) {
    for instance in instances {
        if instance.byte_range.contains(&byte_offset) {
            path.push(instance);
            instance_path(&instance.children, byte_offset, path);
            return;
        }
    }
}

pub fn innermost_instance_at<'a>(
    byte_offset: usize,
    doc_state: &'a DocState,
) -> Option<&'a LocalInstance> {
    let mut path = Vec::new();
    instance_path(&doc_state.instances, byte_offset, &mut path);
    path.pop()
}

pub fn effective_instance_at<'a>(
    byte_offset: usize,
    doc_state: &'a DocState,
    registry: &'a ComponentRegistry,
) -> Option<(&'a LocalInstance, Option<String>)> {
    resolve_instance_path(byte_offset, doc_state, registry).pop()
}

pub(super) fn resolve_parent_instance<'a>(
    byte_offset: usize,
    doc_state: &'a DocState,
) -> Option<&'a LocalInstance> {
    let mut path = Vec::new();
    instance_path(&doc_state.instances, byte_offset, &mut path);
    path.into_iter()
        .filter(|i| !i.is_grouped_property)
        .rev()
        .nth(1)
}

fn resolve_grouped_property_type(
    parent: &LocalInstance,
    parent_type: &str,
    prop_name: &str,
    doc_state: &DocState,
    registry: &ComponentRegistry,
) -> Option<String> {
    if let Some(prop) = parent.properties.iter().find(|p| p.name == prop_name) {
        let resolved = resolve_component_in_context(
            &prop.type_name,
            parent.registered_name.as_deref(),
            doc_state,
            registry,
        );
        return Some(resolved.map_or_else(|| prop.type_name.clone(), |c| c.name.clone()));
    }

    match resolve_on_type::<QMLProperty>(parent_type, prop_name, doc_state, registry)? {
        ExpressionMember::GlobalProperty {
            property,
            component,
        } => {
            let resolved = resolve_component_in_context(
                &property.type_name,
                Some(&component.name),
                doc_state,
                registry,
            );
            Some(resolved.map_or_else(|| property.type_name.clone(), |c| c.name.clone()))
        }
        _ => None,
    }
}

/// Walks the enclosing instance chain at `byte_offset`, resolving the effective type name
/// of each instance (for grouped property blocks, the type of the parent's property).
pub fn resolve_instance_path<'a>(
    byte_offset: usize,
    doc_state: &'a DocState,
    registry: &'a ComponentRegistry,
) -> Vec<(&'a LocalInstance, Option<String>)> {
    let mut path = Vec::new();
    instance_path(&doc_state.instances, byte_offset, &mut path);

    let mut resolved: Vec<(&'a LocalInstance, Option<String>)> = Vec::with_capacity(path.len());

    for instance in path {
        let effective_type = if instance.is_grouped_property {
            resolved.last().and_then(|(parent, parent_type)| {
                resolve_grouped_property_type(
                    parent,
                    parent_type.as_deref()?,
                    &instance.type_name,
                    doc_state,
                    registry,
                )
            })
        } else {
            Some(instance.type_name.clone())
        };

        resolved.push((instance, effective_type));
    }

    resolved
}

fn find_instance_by_id<'a>(
    instances: &'a [LocalInstance],
    target_id: &str,
) -> Option<&'a LocalInstance> {
    for instance in instances {
        if let Some(id) = &instance.id
            && id == target_id
        {
            return Some(instance);
        }

        if let Some(found) = find_instance_by_id(&instance.children, target_id) {
            return Some(found);
        }
    }
    None
}

pub fn resolve_id<'a>(id_name: &str, doc_state: &'a DocState) -> Option<&'a LocalInstance> {
    find_instance_by_id(&doc_state.instances, id_name)
}

/// Collects all `(id, type_name)` pairs defined in the current document.
pub fn collect_all_ids<'a>(doc_state: &'a DocState) -> Vec<(&'a str, &'a str)> {
    fn walk<'a>(instances: &'a [LocalInstance], ids: &mut Vec<(&'a str, &'a str)>) {
        instances.iter().for_each(|instance| {
            if let Some(id) = instance.id.as_deref() {
                ids.push((id, &instance.type_name));
            }
            walk(&instance.children, ids);
        });
    }

    let mut ids = Vec::new();
    walk(&doc_state.instances, &mut ids);
    ids
}

pub fn collect_scope_members<'a, M: ResolvableMember>(
    byte_offset: usize,
    doc_state: &'a DocState,
    registry: &'a ComponentRegistry,
) -> Vec<(&'a M, &'a str)> {
    let mut path = Vec::new();
    instance_path(&doc_state.instances, byte_offset, &mut path);

    let mut members = Vec::new();
    let mut seen = HashSet::new();

    for instance in path.into_iter().rev().filter(|i| !i.is_grouped_property) {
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
    }

    members
}

pub fn collect_instance_members_at<'a, M: ResolvableMember>(
    byte_offset: usize,
    doc_state: &'a DocState,
    registry: &'a ComponentRegistry,
) -> Vec<(&'a M, &'a str)> {
    let Some((instance, effective_type)) = effective_instance_at(byte_offset, doc_state, registry)
    else {
        return Vec::new();
    };

    let mut members = Vec::new();
    let mut seen = HashSet::new();

    if !instance.is_grouped_property {
        for member in M::on_instance(instance) {
            if seen.insert(member.name()) {
                members.push((member, instance.type_name.as_str()));
            }
        }
    }

    if let Some(type_name) = effective_type.as_deref() {
        for (member, comp) in collect_type_members::<M>(type_name, doc_state, registry) {
            if seen.insert(member.name()) {
                members.push((member, comp));
            }
        }
    }

    members
}

pub fn resolve_property_in_scope<'a>(
    byte_offset: usize,
    prop_name: &str,
    doc_state: &'a DocState,
    registry: &'a ComponentRegistry,
) -> Option<ExpressionMember<'a>> {
    let mut path = Vec::new();
    instance_path(&doc_state.instances, byte_offset, &mut path);

    for instance in path.into_iter().rev().filter(|i| !i.is_grouped_property) {
        if let Some(prop) = instance.properties.iter().find(|p| p.name == prop_name) {
            return Some(ExpressionMember::LocalProperty {
                property: prop,
                instance,
            });
        }

        if let Some(global_prop) =
            resolve_on_type::<QMLProperty>(&instance.type_name, prop_name, doc_state, registry)
        {
            return Some(global_prop);
        }
    }

    None
}

/// Resolves a signal handler (`onClicked` or `onWidthChanged`) on the innermost enclosing instance.
pub fn resolve_signal_handler_at<'a>(
    byte_offset: usize,
    handler_name: &str,
    doc_state: &'a DocState,
    registry: &'a ComponentRegistry,
) -> Option<ExpressionMember<'a>> {
    let sig_name = signal_name_from_handler(handler_name)?;
    let (instance, effective_type) = effective_instance_at(byte_offset, doc_state, registry)?;

    if !instance.is_grouped_property
        && let Some(signal) = instance.signals.iter().find(|s| s.name == sig_name)
    {
        return Some(ExpressionMember::LocalSignal { signal, instance });
    }

    if let Some(type_name) = effective_type.as_deref()
        && let Some(global_sig) =
            resolve_on_type::<QMLSignal>(type_name, &sig_name, doc_state, registry)
    {
        return Some(global_sig);
    }

    // For qml auto-generated signals on every property
    if let Some(prop_name) = sig_name.strip_suffix("Changed") {
        if !instance.is_grouped_property
            && let Some(property) = instance.properties.iter().find(|p| p.name == prop_name)
        {
            return Some(ExpressionMember::LocalProperty { property, instance });
        }
        if let Some(type_name) = effective_type.as_deref()
            && let Some(global_prop) =
                resolve_on_type::<QMLProperty>(type_name, prop_name, doc_state, registry)
        {
            return Some(global_prop);
        }
    }

    None
}

pub fn resolve_signal_or_method_in_scope<'a>(
    byte_offset: usize,
    name: &str,
    doc_state: &'a DocState,
    registry: &'a ComponentRegistry,
) -> Option<ExpressionMember<'a>> {
    let mut path = Vec::new();
    instance_path(&doc_state.instances, byte_offset, &mut path);

    for instance in path.into_iter().rev().filter(|i| !i.is_grouped_property) {
        if let Some(method) = instance.methods.iter().find(|m| m.name == name) {
            return Some(ExpressionMember::LocalMethod { method, instance });
        }
        if let Some(signal) = instance.signals.iter().find(|s| s.name == name) {
            return Some(ExpressionMember::LocalSignal { signal, instance });
        }
        if let Some(global_method) =
            resolve_on_type::<QMLMethod>(&instance.type_name, name, doc_state, registry)
        {
            return Some(global_method);
        }
        if let Some(global_signal) =
            resolve_on_type::<QMLSignal>(&instance.type_name, name, doc_state, registry)
        {
            return Some(global_signal);
        }
    }

    None
}

pub fn resolve_binding_property_at<'a>(
    byte_offset: usize,
    prop_name: &str,
    doc_state: &'a DocState,
    registry: &'a ComponentRegistry,
) -> Option<ExpressionMember<'a>> {
    let (instance, effective_type) = effective_instance_at(byte_offset, doc_state, registry)?;

    if !instance.is_grouped_property
        && let Some(property) = instance.properties.iter().find(|p| p.name == prop_name)
    {
        return Some(ExpressionMember::LocalProperty { property, instance });
    }

    resolve_on_type::<QMLProperty>(effective_type.as_deref()?, prop_name, doc_state, registry)
}

/// Converts a QML signal handler name (e.g. `onClicked`) to its signal name (`clicked`).
pub fn signal_name_from_handler(handler_name: &str) -> Option<String> {
    let rest = handler_name.strip_prefix("on")?;
    let mut chars = rest.chars();
    let first = chars.next()?;
    if !first.is_uppercase() {
        return None;
    }
    Some(format!("{}{}", first.to_lowercase(), chars.as_str()))
}

pub fn handler_name_from_signal(signal_name: &str) -> String {
    let mut chars = signal_name.chars();
    match chars.next() {
        Some(first) => format!("on{}{}", first.to_uppercase(), chars.as_str()),
        None => String::new(),
    }
}

pub fn changed_handler_from_property(prop_name: &str) -> String {
    format!("{}Changed", handler_name_from_signal(prop_name))
}
