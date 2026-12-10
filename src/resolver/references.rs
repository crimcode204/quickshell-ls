use tree_sitter::Node;

use crate::{
    doc_state::DocState,
    registry::ComponentRegistry,
    resolver::{
        ExpressionMember, changed_handler_from_property, handler_name_from_signal,
        resolve_expression,
    },
    ts_kinds,
};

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
                && resolve_expression(node, doc_state, registry).as_ref() == Some(target_member)
            {
                matches.push(node);
            }
        }

        node.children(&mut cursor)
            .for_each(|child| stack.push(child));
    }

    matches
}
