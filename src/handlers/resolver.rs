use std::collections::HashSet;

use tree_sitter::Node;

use crate::{
    doc_state::{DocState, LocalInstance},
    qml::{QMLComponent, QMLMethod, QMLProperty, QMLPropertyType, QMLSignal},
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
        component: &'a QMLComponent,
    },
    LocalSignal {
        signal: &'a QMLSignal,
        instance: &'a LocalInstance,
    },
    GlobalSignal {
        signal: &'a QMLSignal,
        component: &'a QMLComponent,
    },
    LocalMethod {
        method: &'a QMLMethod,
        instance: &'a LocalInstance,
    },
    GlobalMethod {
        method: &'a QMLMethod,
        component: &'a QMLComponent,
    },
    Component(&'a QMLComponent),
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
                lp.name == gp.name && instance.registered_name.as_deref() == Some(component.name())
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
                ls.name == gs.name && instance.registered_name.as_deref() == Some(component.name())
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
                lm.name == gm.name && instance.registered_name.as_deref() == Some(component.name())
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
) -> Option<&'a QMLComponent> {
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

    for instance in path.into_iter().rev() {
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
    let mut current_proto = Some(type_name);

    while let Some(proto_name) = current_proto {
        let comp = resolve_component(proto_name, doc_state, registry)?;
        if let Some(signal) = comp.signals.iter().find(|s| s.name == signal_name) {
            return Some(ExpressionMember::GlobalSignal {
                signal,
                component: comp,
            });
        }
        current_proto = comp.prototype.as_deref();
    }
    None
}

pub fn resolve_method_on_type<'a>(
    type_name: &str,
    method_name: &str,
    doc_state: &'a DocState,
    registry: &'a ComponentRegistry,
) -> Option<ExpressionMember<'a>> {
    let mut current_proto = Some(type_name);

    while let Some(proto_name) = current_proto {
        let comp = resolve_component(proto_name, doc_state, registry)?;
        if let Some(method) = comp.methods.iter().find(|m| m.name == method_name) {
            return Some(ExpressionMember::GlobalMethod {
                method,
                component: comp,
            });
        }
        current_proto = comp.prototype.as_deref();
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
    let instance = innermost_instance_at(byte_offset, doc_state)?;

    if let Some(signal) = instance.signals.iter().find(|s| s.name == sig_name) {
        return Some(ExpressionMember::LocalSignal { signal, instance });
    }
    if let Some(global_sig) =
        resolve_signal_on_type(&instance.type_name, &sig_name, doc_state, registry)
    {
        return Some(global_sig);
    }

    // For qml auto-generated signals on every property
    if let Some(prop_name) = sig_name.strip_suffix("Changed") {
        if let Some(property) = instance.properties.iter().find(|p| p.name == prop_name) {
            return Some(ExpressionMember::LocalProperty { property, instance });
        }
        if let Some(global_prop) =
            resolve_property_on_type(&instance.type_name, prop_name, doc_state, registry)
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

    for instance in path.into_iter().rev() {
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
        if let Some(id) = &instance.id {
            if id == target_id {
                return Some(instance);
            }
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
    let mut current_proto = Some(type_name);

    while let Some(proto_name) = current_proto {
        let comp = resolve_component(proto_name, doc_state, registry)?;
        if let Some(property) = comp.properties.iter().find(|p| p.name == prop_name) {
            return Some(ExpressionMember::GlobalProperty {
                property,
                component: comp,
            });
        }
        current_proto = comp.prototype.as_deref();
    }

    None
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

        if path.len() >= 2 {
            let parent_instance = path[path.len() - 2];

            return Some(ExpressionMember::IdReference(parent_instance));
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
                                resolve_property_in_scope(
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

pub fn resolve_member_access<'a>(
    object_node: Node,
    member_name: &str,
    doc_state: &'a DocState,
    registry: &'a ComponentRegistry,
) -> Option<ExpressionMember<'a>> {
    match resolve_expression(object_node, doc_state, registry)? {
        ExpressionMember::LocalProperty { property, .. }
        | ExpressionMember::GlobalProperty { property, .. } => match &property.p_type {
            QMLPropertyType::BuiltIn(_) => None,
            QMLPropertyType::Custom(type_name) => {
                resolve_member_on_type(type_name, member_name, doc_state, registry)
            }
        },
        ExpressionMember::LocalSignal { .. } | ExpressionMember::GlobalSignal { .. } => None,
        ExpressionMember::LocalMethod { method, .. }
        | ExpressionMember::GlobalMethod { method, .. } => match &method.return_type {
            Some(QMLPropertyType::Custom(type_name)) => {
                resolve_member_on_type(type_name, member_name, doc_state, registry)
            }
            _ => None,
        },
        ExpressionMember::Component(component) => {
            resolve_member_on_type(component.name(), member_name, doc_state, registry)
        }
        ExpressionMember::IdReference(instance) => {
            if let Some(property) = instance.properties.iter().find(|p| p.name == member_name) {
                return Some(ExpressionMember::LocalProperty { property, instance });
            }
            if let Some(method) = instance.methods.iter().find(|m| m.name == member_name) {
                return Some(ExpressionMember::LocalMethod { method, instance });
            }
            if let Some(signal) = instance.signals.iter().find(|s| s.name == member_name) {
                return Some(ExpressionMember::LocalSignal { signal, instance });
            }

            resolve_member_on_type(&instance.type_name, member_name, doc_state, registry)
        }
    }
}

pub fn resolve_member_properties<'a>(
    base_node: Node,
    doc_state: &'a DocState,
    registry: &'a ComponentRegistry,
) -> Vec<(&'a QMLProperty, &'a str)> {
    let Some(base) = resolve_expression(base_node, doc_state, registry) else {
        return Vec::new();
    };

    match base {
        ExpressionMember::IdReference(instance) => {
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
            props
        }
        ExpressionMember::LocalProperty { property, .. }
        | ExpressionMember::GlobalProperty { property, .. } => match &property.p_type {
            QMLPropertyType::Custom(type_name) => {
                collect_type_properties(type_name, doc_state, registry)
            }
            QMLPropertyType::BuiltIn(_) => Vec::new(),
        },
        ExpressionMember::LocalMethod { method, .. }
        | ExpressionMember::GlobalMethod { method, .. } => match &method.return_type {
            Some(QMLPropertyType::Custom(type_name)) => {
                collect_type_properties(type_name, doc_state, registry)
            }
            _ => Vec::new(),
        },
        ExpressionMember::Component(comp) => {
            collect_type_properties(comp.name(), doc_state, registry)
        }
        ExpressionMember::LocalSignal { .. } | ExpressionMember::GlobalSignal { .. } => Vec::new(),
    }
}

pub fn resolve_member_signals<'a>(
    base_node: Node,
    doc_state: &'a DocState,
    registry: &'a ComponentRegistry,
) -> Vec<(&'a QMLSignal, &'a str)> {
    let Some(base) = resolve_expression(base_node, doc_state, registry) else {
        return Vec::new();
    };

    match base {
        ExpressionMember::IdReference(instance) => {
            let mut signals = Vec::new();
            let mut seen = HashSet::new();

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
            signals
        }
        ExpressionMember::LocalProperty { property, .. }
        | ExpressionMember::GlobalProperty { property, .. } => match &property.p_type {
            QMLPropertyType::Custom(type_name) => {
                collect_type_signals(type_name, doc_state, registry)
            }
            QMLPropertyType::BuiltIn(_) => Vec::new(),
        },
        ExpressionMember::LocalMethod { method, .. }
        | ExpressionMember::GlobalMethod { method, .. } => match &method.return_type {
            Some(QMLPropertyType::Custom(type_name)) => {
                collect_type_signals(type_name, doc_state, registry)
            }
            _ => Vec::new(),
        },
        ExpressionMember::Component(comp) => collect_type_signals(comp.name(), doc_state, registry),
        ExpressionMember::LocalSignal { .. } | ExpressionMember::GlobalSignal { .. } => Vec::new(),
    }
}

pub fn resolve_member_methods<'a>(
    base_node: Node,
    doc_state: &'a DocState,
    registry: &'a ComponentRegistry,
) -> Vec<(&'a QMLMethod, &'a str)> {
    let Some(base) = resolve_expression(base_node, doc_state, registry) else {
        return Vec::new();
    };

    match base {
        ExpressionMember::IdReference(instance) => {
            let mut methods = Vec::new();
            let mut seen = HashSet::new();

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
            methods
        }
        ExpressionMember::LocalProperty { property, .. }
        | ExpressionMember::GlobalProperty { property, .. } => match &property.p_type {
            QMLPropertyType::Custom(type_name) => {
                collect_type_methods(type_name, doc_state, registry)
            }
            QMLPropertyType::BuiltIn(_) => Vec::new(),
        },
        ExpressionMember::LocalMethod { method, .. }
        | ExpressionMember::GlobalMethod { method, .. } => match &method.return_type {
            Some(QMLPropertyType::Custom(type_name)) => {
                collect_type_methods(type_name, doc_state, registry)
            }
            _ => Vec::new(),
        },
        ExpressionMember::Component(comp) => collect_type_methods(comp.name(), doc_state, registry),
        ExpressionMember::LocalSignal { .. } | ExpressionMember::GlobalSignal { .. } => Vec::new(),
    }
}

/// Walks the prototype chain of a `type_name` and collects all properties.
pub fn collect_type_properties<'a>(
    type_name: &str,
    doc_state: &'a DocState,
    registry: &'a ComponentRegistry,
) -> Vec<(&'a QMLProperty, &'a str)> {
    let mut properties = Vec::new();
    let mut seen = HashSet::new();
    let mut current_proto = Some(type_name);

    while let Some(proto_name) = current_proto {
        let Some(comp) = resolve_component(&proto_name, doc_state, registry) else {
            break;
        };
        let owner_name = comp.name();

        comp.properties.iter().for_each(|prop| {
            if seen.insert(prop.name.as_str()) {
                properties.push((prop, owner_name));
            }
        });

        current_proto = comp.prototype.as_deref();
    }

    properties
}

pub fn collect_type_signals<'a>(
    type_name: &str,
    doc_state: &'a DocState,
    registry: &'a ComponentRegistry,
) -> Vec<(&'a QMLSignal, &'a str)> {
    let mut signals = Vec::new();
    let mut seen = HashSet::new();
    let mut current_proto = Some(type_name);

    while let Some(proto_name) = current_proto {
        let Some(comp) = resolve_component(&proto_name, doc_state, registry) else {
            break;
        };
        let owner_name = comp.name();

        comp.signals.iter().for_each(|sig| {
            if seen.insert(sig.name.as_str()) {
                signals.push((sig, owner_name));
            }
        });

        current_proto = comp.prototype.as_deref();
    }

    signals
}

pub fn collect_type_methods<'a>(
    type_name: &str,
    doc_state: &'a DocState,
    registry: &'a ComponentRegistry,
) -> Vec<(&'a QMLMethod, &'a str)> {
    let mut methods = Vec::new();
    let mut seen = HashSet::new();
    let mut current_proto = Some(type_name);

    while let Some(proto_name) = current_proto {
        let Some(comp) = resolve_component(&proto_name, doc_state, registry) else {
            break;
        };
        let owner_name = comp.name();

        comp.methods.iter().for_each(|method| {
            if seen.insert(method.name.as_str()) {
                methods.push((method, owner_name));
            }
        });

        current_proto = comp.prototype.as_deref();
    }

    methods
}

/// Collects properties belonging to the innermost enclosing `LocalInstance` at `byte_offset`.
pub fn collect_instance_properties_at<'a>(
    byte_offset: usize,
    doc_state: &'a DocState,
    registry: &'a ComponentRegistry,
) -> Vec<(&'a QMLProperty, &'a str)> {
    let mut path = Vec::new();
    instance_path(&doc_state.instances, byte_offset, &mut path);

    let Some(&instance) = path.last() else {
        return Vec::new();
    };

    let mut properties = Vec::new();
    let mut seen = HashSet::new();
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

    properties
}

pub fn collect_instance_signals_at<'a>(
    byte_offset: usize,
    doc_state: &'a DocState,
    registry: &'a ComponentRegistry,
) -> Vec<(&'a QMLSignal, &'a str)> {
    let Some(instance) = innermost_instance_at(byte_offset, doc_state) else {
        return Vec::new();
    };

    let mut signals = Vec::new();
    let mut seen = HashSet::new();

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

    for instance in path.into_iter().rev() {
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

    for instance in path.into_iter().rev() {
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

    path.into_iter().rev().for_each(|instance| {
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
    });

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
