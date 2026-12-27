//! File roots can occupy a child slot in another document. Resolve ownership
//! once, leaving the source trees intact for formatting and editing.
use std::collections::{HashMap, HashSet};

use super::model::{Diagnostic, DiagnosticData, Node};
use super::syntax::MAX_DEPTH;

pub fn resolve<'a>(
    roots: impl Iterator<Item = &'a Node>,
) -> Result<Option<Vec<Node>>, Vec<Diagnostic>> {
    let roots: Vec<_> = roots.collect();
    let mut nodes = Vec::new();
    for root in &roots {
        root.walk(&mut nodes);
    }
    if !nodes
        .iter()
        .any(|node| node.children.iter().any(Node::is_child_link))
    {
        return Ok(None);
    }
    let error = |node: &Node, code: &str, message: String| {
        Diagnostic::error(code, message, &node.file)
            .at_span(node.header_span)
            .on_node(&node.id)
    };
    let mut by_id = HashMap::new();
    let mut parents = HashMap::new();
    for &node in &nodes {
        if by_id.insert(node.id.as_str(), node).is_some() {
            return Err(vec![error(
                node,
                "E-ID-DUPLICATE",
                format!("Duplicate ID '{}'", node.id),
            )]);
        }
        for child in &node.children {
            if let Some(old) = parents.insert(child.id.as_str(), node.id.as_str()) {
                return Err(vec![error(
                    child,
                    "E-CHILD-PARENT",
                    format!(
                        "Child '{}' has conflicting placements under '{old}' and '{}'",
                        child.id, node.id
                    ),
                )
                .with_details(DiagnosticData::ChildPlacements {
                    child: child.id.clone(),
                    parents: [old.into(), node.id.clone()],
                })]);
            }
        }
    }
    for &node in &nodes {
        for child in &node.children {
            if child.is_child_link() && !by_id.contains_key(child.id.as_str()) {
                return Err(vec![error(
                    child,
                    "E-CHILD-NOT-FOUND",
                    format!("Child '@{}' of '{}' does not exist", child.id, node.id),
                )
                .with_details(DiagnosticData::MissingChild {
                    parent: node.id.clone(),
                    target: child.id.clone(),
                })]);
            }
        }
    }
    // With one parent per node, a component unreachable from any root
    // contains a cycle. Check depth before building a potentially deep tree.
    let mut forest = Vec::new();
    let mut seen = HashSet::new();
    for root in roots
        .into_iter()
        .filter(|root| !parents.contains_key(root.id.as_str()))
    {
        let mut tree = root.clone();
        let mut pending = vec![(&mut tree, 1)];
        while let Some((node, depth)) = pending.pop() {
            if depth > MAX_DEPTH {
                return Err(vec![error(
                    node,
                    "E-DEPTH",
                    format!("Maximum nesting depth exceeded ({MAX_DEPTH})"),
                )]);
            }
            if node.is_child_link() {
                *node = by_id[node.id.as_str()].clone();
            }
            seen.insert(node.id.clone());
            pending.extend(node.children.iter_mut().map(|child| (child, depth + 1)));
        }
        forest.push(tree);
    }
    if let Some(node) = nodes.into_iter().find(|node| !seen.contains(&node.id)) {
        let mut path = Vec::new();
        let mut at = node.id.as_str();
        let mut positions = HashMap::new();
        loop {
            if let Some(start) = positions.insert(at, path.len()) {
                path.push(at);
                path[start..].reverse();
                return Err(vec![error(
                    by_id[at],
                    "E-CHILD-CYCLE",
                    format!("Containment cycle: {}", path[start..].join(" -> ")),
                )
                .with_details(DiagnosticData::ContainmentCycle {
                    cycle: path[start..].iter().map(|id| (*id).to_owned()).collect(),
                })]);
            }
            path.push(at);
            at = parents[at];
        }
    }
    Ok(Some(forest))
}
