use std::collections::HashSet;

use tree_sitter::Node;

use crate::{
    doc_state::{DocState, LocalInstance},
    qml::{QMLMethod, QMLProperty, QMLSignal, QMLType},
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
            resolve_property_on_type(&instance.type_name, prop_name, doc_state, registry)
        {
            return Some(global_prop);
        }
    }

    None
}

pub fn resolve_signal_on_type<'a>(
    type_name: &str,
    signal_name: &str,
    doc_state: &'a DocState,
    registry: &'a ComponentRegistry,
) -> Option<ExpressionMember<'a>> {
    let mut found = None;
    walk_type_hierarchy(type_name, doc_state, registry, |comp, owner| {
        if let Some(signal) = comp.signals.iter().find(|s| s.name == signal_name) {
            found = Some(ExpressionMember::GlobalSignal {
                signal,
                component: owner,
            });
            return true;
        }
        false
    });
    found
}

pub fn resolve_method_on_type<'a>(
    type_name: &str,
    method_name: &str,
    doc_state: &'a DocState,
    registry: &'a ComponentRegistry,
) -> Option<ExpressionMember<'a>> {
    let mut found = None;
    walk_type_hierarchy(type_name, doc_state, registry, |comp, owner| {
        if let Some(method) = comp.methods.iter().find(|m| m.name == method_name) {
            found = Some(ExpressionMember::GlobalMethod {
                method,
                component: owner,
            });
            return true;
        }
        false
    });
    found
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
        && let Some(global_sig) = resolve_signal_on_type(type_name, &sig_name, doc_state, registry)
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
                resolve_property_on_type(type_name, prop_name, doc_state, registry)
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
            resolve_method_on_type(&instance.type_name, name, doc_state, registry)
        {
            return Some(global_method);
        }
        if let Some(global_signal) =
            resolve_signal_on_type(&instance.type_name, name, doc_state, registry)
        {
            return Some(global_signal);
        }
    }

    None
}

fn resolve_member_on_type<'a>(
    type_name: &str,
    member_name: &str,
    doc_state: &'a DocState,
    registry: &'a ComponentRegistry,
) -> Option<ExpressionMember<'a>> {
    resolve_property_on_type(type_name, member_name, doc_state, registry)
        .or_else(|| resolve_method_on_type(type_name, member_name, doc_state, registry))
        .or_else(|| resolve_signal_on_type(type_name, member_name, doc_state, registry))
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

pub fn resolve_property_on_type<'a>(
    type_name: &str,
    prop_name: &str,
    doc_state: &'a DocState,
    registry: &'a ComponentRegistry,
) -> Option<ExpressionMember<'a>> {
    let mut found = None;
    walk_type_hierarchy(type_name, doc_state, registry, |comp, owner| {
        if let Some(property) = comp.properties.iter().find(|p| p.name == prop_name) {
            found = Some(ExpressionMember::GlobalProperty {
                property,
                component: owner,
            });
            return true;
        }
        false
    });
    found
}

pub fn resolve_identifier<'a>(
    byte_offset: usize,
    name: &str,
    doc_state: &'a DocState,
    registry: &'a ComponentRegistry,
) -> Option<ExpressionMember<'a>> {
    if name == "parent" {
        let mut path = Vec::new();
        instance_path(&doc_state.instances, byte_offset, &mut path);
        let real_instances: Vec<_> = path
            .into_iter()
            .filter(|i| !i.is_grouped_property)
            .collect();

        if real_instances.len() >= 2 {
            return Some(ExpressionMember::IdReference(
                real_instances[real_instances.len() - 2],
            ));
        }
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
                        return resolve_property_on_type(parent_type, &name, doc_state, registry);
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

fn owner_file_prefix(owner_name: &str) -> &str {
    owner_name.split('.').next().unwrap_or(owner_name)
}

fn resolve_component_in_context<'a>(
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

    match resolve_property_on_type(parent_type, prop_name, doc_state, registry)? {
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

pub fn effective_instance_at<'a>(
    byte_offset: usize,
    doc_state: &'a DocState,
    registry: &'a ComponentRegistry,
) -> Option<(&'a LocalInstance, Option<String>)> {
    resolve_instance_path(byte_offset, doc_state, registry).pop()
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

    resolve_property_on_type(effective_type.as_deref()?, prop_name, doc_state, registry)
}

fn resolve_member_target_type<'a>(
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
    resolve_member_on_type(target_type, member_name, doc_state, registry)
}

pub fn resolve_member_properties<'a>(
    base_node: Node,
    doc_state: &'a DocState,
    registry: &'a ComponentRegistry,
) -> Vec<(&'a QMLProperty, &'a str)> {
    let Some(base) = resolve_expression(base_node, doc_state, registry) else {
        return Vec::new();
    };

    if let ExpressionMember::IdReference(instance) = base {
        let mut props = Vec::new();
        let mut seen = HashSet::new();

        for prop in &instance.properties {
            if seen.insert(prop.name.as_str()) {
                props.push((prop, instance.type_name.as_str()));
            }
        }
        for (prop, owner) in collect_type_properties(&instance.type_name, doc_state, registry) {
            if seen.insert(prop.name.as_str()) {
                props.push((prop, owner));
            }
        }
        return props;
    }

    resolve_member_target_type(&base, doc_state, registry).map_or_else(Vec::new, |t| {
        collect_type_properties(t, doc_state, registry)
    })
}

pub fn resolve_member_signals<'a>(
    base_node: Node,
    doc_state: &'a DocState,
    registry: &'a ComponentRegistry,
) -> Vec<(&'a QMLSignal, &'a str)> {
    let Some(base) = resolve_expression(base_node, doc_state, registry) else {
        return Vec::new();
    };

    if let ExpressionMember::IdReference(instance) = base {
        let mut signals = Vec::new();
        let mut seen = HashSet::new();

        for prop in &instance.signals {
            if seen.insert(prop.name.as_str()) {
                signals.push((prop, instance.type_name.as_str()));
            }
        }
        for (sig, owner) in collect_type_signals(&instance.type_name, doc_state, registry) {
            if seen.insert(sig.name.as_str()) {
                signals.push((sig, owner));
            }
        }
        return signals;
    }

    resolve_member_target_type(&base, doc_state, registry)
        .map_or_else(Vec::new, |t| collect_type_signals(t, doc_state, registry))
}

pub fn resolve_member_methods<'a>(
    base_node: Node,
    doc_state: &'a DocState,
    registry: &'a ComponentRegistry,
) -> Vec<(&'a QMLMethod, &'a str)> {
    let Some(base) = resolve_expression(base_node, doc_state, registry) else {
        return Vec::new();
    };

    if let ExpressionMember::IdReference(instance) = base {
        let mut methods = Vec::new();
        let mut seen = HashSet::new();

        for prop in &instance.methods {
            if seen.insert(prop.name.as_str()) {
                methods.push((prop, instance.type_name.as_str()));
            }
        }
        for (method, owner) in collect_type_methods(&instance.type_name, doc_state, registry) {
            if seen.insert(method.name.as_str()) {
                methods.push((method, owner));
            }
        }
        return methods;
    }

    resolve_member_target_type(&base, doc_state, registry)
        .map_or_else(Vec::new, |t| collect_type_methods(t, doc_state, registry))
}

/// Walks the prototype chain of a `type_name` and collects all properties.
pub fn collect_type_properties<'a>(
    type_name: &str,
    doc_state: &'a DocState,
    registry: &'a ComponentRegistry,
) -> Vec<(&'a QMLProperty, &'a str)> {
    let mut properties = Vec::new();
    let mut seen = HashSet::new();

    walk_type_hierarchy(type_name, doc_state, registry, |comp, owner| {
        let owner_name = owner.name.as_str();
        for prop in &comp.properties {
            if seen.insert(prop.name.as_str()) {
                properties.push((prop, owner_name));
            }
        }
        false
    });

    properties
}

pub fn collect_type_signals<'a>(
    type_name: &str,
    doc_state: &'a DocState,
    registry: &'a ComponentRegistry,
) -> Vec<(&'a QMLSignal, &'a str)> {
    let mut signals = Vec::new();
    let mut seen = HashSet::new();

    walk_type_hierarchy(type_name, doc_state, registry, |comp, owner| {
        let owner_name = owner.name.as_str();
        for sig in &comp.signals {
            if seen.insert(sig.name.as_str()) {
                signals.push((sig, owner_name));
            }
        }
        false
    });

    signals
}

pub fn collect_type_methods<'a>(
    type_name: &str,
    doc_state: &'a DocState,
    registry: &'a ComponentRegistry,
) -> Vec<(&'a QMLMethod, &'a str)> {
    let mut methods = Vec::new();
    let mut seen = HashSet::new();

    walk_type_hierarchy(type_name, doc_state, registry, |comp, owner| {
        let owner_name = owner.name.as_str();
        for method in &comp.methods {
            if seen.insert(method.name.as_str()) {
                methods.push((method, owner_name));
            }
        }
        false
    });

    methods
}

/// Collects properties belonging to the innermost enclosing `LocalInstance` at `byte_offset`.
pub fn collect_instance_properties_at<'a>(
    byte_offset: usize,
    doc_state: &'a DocState,
    registry: &'a ComponentRegistry,
) -> Vec<(&'a QMLProperty, &'a str)> {
    let Some((instance, effective_type)) = effective_instance_at(byte_offset, doc_state, registry)
    else {
        return Vec::new();
    };

    let mut properties = Vec::new();
    let mut seen = HashSet::new();

    if !instance.is_grouped_property {
        for prop in &instance.properties {
            if seen.insert(prop.name.as_str()) {
                properties.push((prop, instance.type_name.as_str()));
            }
        }
    }

    if let Some(type_name) = effective_type.as_deref() {
        for (prop, comp) in collect_type_properties(type_name, doc_state, registry) {
            if seen.insert(prop.name.as_str()) {
                properties.push((prop, comp));
            }
        }
    }

    properties
}

pub fn collect_instance_signals_at<'a>(
    byte_offset: usize,
    doc_state: &'a DocState,
    registry: &'a ComponentRegistry,
) -> Vec<(&'a QMLSignal, &'a str)> {
    let Some((instance, effective_type)) = effective_instance_at(byte_offset, doc_state, registry)
    else {
        return Vec::new();
    };

    let mut signals = Vec::new();
    let mut seen = HashSet::new();

    if !instance.is_grouped_property {
        for sig in &instance.signals {
            if seen.insert(sig.name.as_str()) {
                signals.push((sig, instance.type_name.as_str()));
            }
        }
    }

    if let Some(type_name) = effective_type.as_deref() {
        for (sig, owner) in collect_type_signals(type_name, doc_state, registry) {
            if seen.insert(sig.name.as_str()) {
                signals.push((sig, owner));
            }
        }
    }

    signals
}

pub fn collect_scope_signals<'a>(
    byte_offset: usize,
    doc_state: &'a DocState,
    registry: &'a ComponentRegistry,
) -> Vec<(&'a QMLSignal, &'a str)> {
    let mut path = Vec::new();
    instance_path(&doc_state.instances, byte_offset, &mut path);

    let mut signals = Vec::new();
    let mut seen = HashSet::new();

    for instance in path.into_iter().rev().filter(|i| !i.is_grouped_property) {
        for sig in &instance.signals {
            if seen.insert(sig.name.as_str()) {
                signals.push((sig, instance.type_name.as_str()));
            }
        }
        for (sig, owner) in collect_type_signals(&instance.type_name, doc_state, registry) {
            if seen.insert(sig.name.as_str()) {
                signals.push((sig, owner));
            }
        }
    }

    signals
}

pub fn collect_scope_methods<'a>(
    byte_offset: usize,
    doc_state: &'a DocState,
    registry: &'a ComponentRegistry,
) -> Vec<(&'a QMLMethod, &'a str)> {
    let mut path = Vec::new();
    instance_path(&doc_state.instances, byte_offset, &mut path);

    let mut methods = Vec::new();
    let mut seen = HashSet::new();

    for instance in path.into_iter().rev().filter(|i| !i.is_grouped_property) {
        for method in &instance.methods {
            if seen.insert(method.name.as_str()) {
                methods.push((method, instance.type_name.as_str()));
            }
        }
        for (method, owner) in collect_type_methods(&instance.type_name, doc_state, registry) {
            if seen.insert(method.name.as_str()) {
                methods.push((method, owner));
            }
        }
    }

    methods
}

/// Collects all unique properties accessible in the lexical scope chain at `byte_offset`.
pub fn collect_scope_properties<'a>(
    byte_offset: usize,
    doc_state: &'a DocState,
    registry: &'a ComponentRegistry,
) -> Vec<(&'a QMLProperty, &'a str)> {
    let mut path = Vec::new();
    instance_path(&doc_state.instances, byte_offset, &mut path);

    let mut properties = Vec::new();
    let mut seen = HashSet::new();

    for instance in path.into_iter().rev().filter(|i| !i.is_grouped_property) {
        let component_name = instance.type_name.as_str();

        instance.properties.iter().for_each(|prop| {
            if seen.insert(prop.name.as_str()) {
                properties.push((prop, component_name));
            }
        });
        collect_type_properties(&instance.type_name, doc_state, registry)
            .iter()
            .for_each(|(prop, comp)| {
                if seen.insert(prop.name.as_str()) {
                    properties.push((prop, comp));
                }
            });
    }

    properties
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

pub fn find_all_references_in_doc<'a>(
    target_node: Node<'a>,
    doc_state: &'a DocState,
    registry: &'a ComponentRegistry,
) -> Option<(ExpressionMember<'a>, Vec<Node<'a>>)> {
    let target_member = resolve_expression(target_node, doc_state, registry)?;
    let target_text = match target_member {
        ExpressionMember::LocalSignal { signal, .. }
        | ExpressionMember::GlobalSignal { signal, .. } => signal.name.clone(),
        ExpressionMember::LocalProperty { property, .. }
        | ExpressionMember::GlobalProperty { property, .. } => property.name.clone(),
        _ => doc_state.node_text(&target_node),
    };
    let matches = find_member_references_in_doc(&target_member, &target_text, doc_state, registry);
    Some((target_member, matches))
}

pub fn find_member_references_in_doc<'a>(
    target_member: &ExpressionMember,
    target_text: &str,
    doc_state: &'a DocState,
    registry: &'a ComponentRegistry,
) -> Vec<Node<'a>> {
    let handler_text = match target_member {
        ExpressionMember::LocalSignal { .. } | ExpressionMember::GlobalSignal { .. } => {
            Some(handler_name_from_signal(target_text))
        }
        ExpressionMember::LocalProperty { .. } | ExpressionMember::GlobalProperty { .. } => {
            Some(changed_handler_from_property(target_text))
        }
        _ => None,
    };

    let mut matches = Vec::new();
    let mut stack = vec![doc_state.tree.root_node()];
    let mut cursor = doc_state.tree.walk();

    while let Some(node) = stack.pop() {
        if matches!(
            node.kind(),
            ts_kinds::IDENTIFIER | ts_kinds::TYPE_IDENTIFIER | ts_kinds::PROPERTY_IDENTIFIER
        ) {
            let text = doc_state.node_text(&node);
            let text_matches =
                text == target_text || handler_text.as_deref() == Some(text.as_str());

            if text_matches
                && resolve_expression(node, doc_state, registry).as_ref() == Some(&target_member)
            {
                matches.push(node);
            }
        }

        node.children(&mut cursor)
            .for_each(|child| stack.push(child));
    }

    matches
}

fn walk_type_hierarchy<'a, F>(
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
