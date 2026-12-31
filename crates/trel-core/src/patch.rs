//! Stable-key incremental semantic tree patches.
//!
//! A [`TreePatch`] is an ordered list of [`NodePatch`] operations keyed by a node's
//! stable [`Node::id`] and an explicit child-index path from the root. Patches are
//! deterministic: [`SemanticTree::diff_patch`] always emits the same operations for
//! the same pair of trees, and [`SemanticTree::apply_patch`] replays them in order.
//! Applying a patch is atomic: on any [`PatchError`] the target tree is unchanged.
//!
//! # Addressing
//!
//! Every operation carries a [`NodeLocation`] (`path` + expected `id`) instead of a
//! global id lookup. Resolving a location walks only the path from the root, so a
//! single-field or single-state update costs `O(path depth)` rather than a full tree
//! scan. The expected `id` guards against applying a stale patch to a different tree
//! (a mismatch fails with [`PatchErrorKind::NodeMismatch`]). Paths are interpreted
//! against the tree as it exists immediately before each operation runs.
//!
//! Patch operation counts, payload node counts, payload depth and path depth are
//! bounded by [`MAX_PATCH_OPS`], [`MAX_PATCH_NODES`] and [`MAX_PATCH_DEPTH`] so a
//! malformed or hostile patch cannot make application unbounded.

use crate::{Action, Node, NodeState, Origin, Role, SemanticTree, Source};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fmt;

/// Maximum number of operations accepted in one [`TreePatch`].
pub const MAX_PATCH_OPS: usize = 100_000;
/// Maximum total number of nodes carried in patch payloads (`Insert`/`Replace`/`SetChildren`).
pub const MAX_PATCH_NODES: usize = 100_000;
/// Maximum path/payload depth accepted by a patch (root has depth `0`).
pub const MAX_PATCH_DEPTH: usize = 512;

/// Reason a [`TreePatch`] could not be applied.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PatchErrorKind {
    /// Patch is malformed (for example a `Replace` payload id mismatch or a root move).
    Malformed,
    /// Patch contains more than [`MAX_PATCH_OPS`] operations.
    TooManyOps,
    /// Patch payloads contain more than [`MAX_PATCH_NODES`] nodes.
    PayloadTooLarge,
    /// A path or payload exceeds [`MAX_PATCH_DEPTH`].
    TooDeep,
    /// The patch's expected base root id does not match the tree root id.
    RootMismatch,
    /// A path does not resolve to a node.
    MissingNode,
    /// A path resolves to a node whose id differs from the expected id.
    NodeMismatch,
    /// A child index is out of range.
    IndexOutOfRange,
    /// An inserted/replaced node id already exists in the tree or payload.
    DuplicateId,
    /// A move would make a node its own ancestor.
    Cycle,
    /// A reorder list is not a permutation of the target's current children.
    InvalidOrder,
}

/// Structured, serializable patch application error.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PatchError {
    pub kind: PatchErrorKind,
    pub message: String,
}

impl PatchError {
    pub fn new(kind: PatchErrorKind, message: impl Into<String>) -> Self {
        Self {
            kind,
            message: message.into(),
        }
    }

    pub fn kind(&self) -> PatchErrorKind {
        self.kind
    }

    pub fn message(&self) -> &str {
        &self.message
    }
}

impl fmt::Display for PatchError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:?}: {}", self.kind, self.message)
    }
}

impl std::error::Error for PatchError {}

/// Stable-identity address of a node: an index path from the root plus the expected
/// node id. `path == []` addresses the root.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NodeLocation {
    pub path: Vec<usize>,
    pub id: String,
}

impl NodeLocation {
    pub fn new(path: Vec<usize>, id: impl Into<String>) -> Self {
        Self {
            path,
            id: id.into(),
        }
    }

    pub fn root(id: impl Into<String>) -> Self {
        Self::new(Vec::new(), id)
    }

    pub fn child(&self, index: usize, id: impl Into<String>) -> Self {
        let mut path = self.path.clone();
        path.push(index);
        Self::new(path, id)
    }
}

/// Owned non-state, non-child fields of a [`Node`], carried by [`NodePatch::UpdateFields`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct NodeFields {
    pub role: Role,
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub style: Option<crate::NodeStyle>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub variant: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub actions: Vec<Action>,
    pub origin: Origin,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<Source>,
}

impl NodeFields {
    pub fn from_node(node: &Node) -> Self {
        Self {
            role: node.role,
            label: node.label.clone(),
            value: node.value.clone(),
            description: node.description.clone(),
            style: node.style.clone(),
            variant: node.variant.clone(),
            size: node.size.clone(),
            actions: node.actions.clone(),
            origin: node.origin.clone(),
            source: node.source.clone(),
        }
    }

    /// Writes these fields onto `node`, leaving `id`, `state` and `children` untouched.
    pub fn apply_to(&self, node: &mut Node) {
        node.role = self.role;
        node.label = self.label.clone();
        node.value = self.value.clone();
        node.description = self.description.clone();
        node.style = self.style.clone();
        node.variant = self.variant.clone();
        node.size = self.size.clone();
        node.actions = self.actions.clone();
        node.origin = self.origin.clone();
        node.source = self.source.clone();
    }
}

/// One incremental operation against a semantic tree.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum NodePatch {
    /// Insert `node` (with its subtree) as a child of `parent` at `index` (`0..=len`).
    Insert {
        parent: NodeLocation,
        index: usize,
        node: Node,
    },
    /// Remove the child at `parent`/`index`, which must currently have id `id`.
    Remove {
        parent: NodeLocation,
        index: usize,
        id: String,
    },
    /// Replace the node at `target` (fields, state and children). `node.id` may differ
    /// from `target.id` (used for root replacement); all ids in the new subtree must
    /// remain unique in the resulting tree.
    Replace { target: NodeLocation, node: Node },
    /// Update the non-state, non-child fields of the node at `target`.
    UpdateFields {
        target: NodeLocation,
        fields: NodeFields,
    },
    /// Replace `NodeState` (including transient semantic mirror fields) at `target`.
    UpdateState {
        target: NodeLocation,
        state: NodeState,
    },
    /// Replace the full child list of the node at `target`.
    SetChildren {
        target: NodeLocation,
        children: Vec<Node>,
    },
    /// Reorder the children of `target` to exactly `order` (a permutation of their ids).
    Reorder {
        target: NodeLocation,
        order: Vec<String>,
    },
    /// Move the node at `target` to be a child of `destination` at `index`. `destination`
    /// is resolved before the move; `index` is the insertion index in the destination's
    /// child list *after* the node has been removed from its old position.
    Move {
        target: NodeLocation,
        destination: NodeLocation,
        index: usize,
    },
}

/// Ordered incremental patch from one semantic tree to another.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TreePatch {
    /// Expected id of the tree root before the patch is applied.
    pub root: String,
    pub ops: Vec<NodePatch>,
}

impl TreePatch {
    pub fn empty(root: impl Into<String>) -> Self {
        Self {
            root: root.into(),
            ops: Vec::new(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.ops.is_empty()
    }
}

fn err(kind: PatchErrorKind, message: impl Into<String>) -> PatchError {
    PatchError::new(kind, message)
}

fn check_path_depth(path: &[usize], context: &str) -> Result<(), PatchError> {
    if path.len() > MAX_PATCH_DEPTH {
        return Err(err(
            PatchErrorKind::TooDeep,
            format!(
                "{context} path length {} exceeds limit {MAX_PATCH_DEPTH}",
                path.len()
            ),
        ));
    }
    Ok(())
}

struct PayloadStats {
    /// Number of node levels in the subtree (a leaf has height `1`).
    height: usize,
}

/// Iteratively validates a payload subtree for depth and node-count budget.
fn payload_stats(node: &Node, budget: &mut usize) -> Result<PayloadStats, PatchError> {
    let mut stack: Vec<(&Node, usize)> = vec![(node, 1)];
    let mut height = 1usize;
    while let Some((current, depth)) = stack.pop() {
        if depth > MAX_PATCH_DEPTH {
            return Err(err(
                PatchErrorKind::TooDeep,
                format!("patch payload depth exceeds {MAX_PATCH_DEPTH}"),
            ));
        }
        if *budget == 0 {
            return Err(err(
                PatchErrorKind::PayloadTooLarge,
                format!("patch payloads exceed {MAX_PATCH_NODES} nodes"),
            ));
        }
        *budget -= 1;
        height = height.max(depth);
        for child in current.children.iter().rev() {
            stack.push((child, depth + 1));
        }
    }
    Ok(PayloadStats { height })
}

fn validate_limits(patch: &TreePatch) -> Result<(), PatchError> {
    if patch.root.len() > MAX_PATCH_DEPTH.saturating_mul(1024) {
        // Defensive bound for hostile root ids; normal ids are far shorter.
        return Err(err(
            PatchErrorKind::Malformed,
            "patch root id is unreasonably long",
        ));
    }
    if patch.ops.len() > MAX_PATCH_OPS {
        return Err(err(
            PatchErrorKind::TooManyOps,
            format!(
                "patch has {} operations, exceeding limit {MAX_PATCH_OPS}",
                patch.ops.len()
            ),
        ));
    }
    let mut budget = MAX_PATCH_NODES;
    for (index, op) in patch.ops.iter().enumerate() {
        match op {
            NodePatch::Insert { parent, node, .. } => {
                check_path_depth(&parent.path, "insert parent")?;
                let stats = payload_stats(node, &mut budget)?;
                if parent.path.len() + stats.height > MAX_PATCH_DEPTH {
                    return Err(err(
                        PatchErrorKind::TooDeep,
                        format!("insert at op {index} would exceed tree depth {MAX_PATCH_DEPTH}"),
                    ));
                }
            }
            NodePatch::Remove { parent, .. } => {
                check_path_depth(&parent.path, "remove parent")?;
                if parent.path.len() + 1 > MAX_PATCH_DEPTH {
                    return Err(err(
                        PatchErrorKind::TooDeep,
                        format!(
                            "remove at op {index} targets a path beyond depth {MAX_PATCH_DEPTH}"
                        ),
                    ));
                }
            }
            NodePatch::Replace { target, node } => {
                check_path_depth(&target.path, "replace target")?;
                let stats = payload_stats(node, &mut budget)?;
                if target.path.len() + stats.height > MAX_PATCH_DEPTH {
                    return Err(err(
                        PatchErrorKind::TooDeep,
                        format!("replace at op {index} would exceed tree depth {MAX_PATCH_DEPTH}"),
                    ));
                }
            }
            NodePatch::UpdateFields { target, .. } | NodePatch::UpdateState { target, .. } => {
                check_path_depth(&target.path, "update target")?;
            }
            NodePatch::SetChildren { target, children } => {
                check_path_depth(&target.path, "set_children target")?;
                let mut max_height = 0usize;
                for child in children {
                    let stats = payload_stats(child, &mut budget)?;
                    max_height = max_height.max(stats.height);
                }
                if !children.is_empty() && target.path.len() + 1 + max_height > MAX_PATCH_DEPTH {
                    return Err(err(
                        PatchErrorKind::TooDeep,
                        format!(
                            "set_children at op {index} would exceed tree depth {MAX_PATCH_DEPTH}"
                        ),
                    ));
                }
            }
            NodePatch::Reorder { target, .. } => {
                check_path_depth(&target.path, "reorder target")?;
            }
            NodePatch::Move {
                target,
                destination,
                ..
            } => {
                check_path_depth(&target.path, "move target")?;
                check_path_depth(&destination.path, "move destination")?;
            }
        }
    }
    Ok(())
}

fn node_at_path<'a>(root: &'a Node, path: &[usize]) -> Option<&'a Node> {
    let mut current = root;
    for &index in path {
        current = current.children.get(index)?;
    }
    Some(current)
}

fn node_at_path_mut<'a>(root: &'a mut Node, path: &[usize]) -> Option<&'a mut Node> {
    let mut current = root;
    for &index in path {
        current = current.children.get_mut(index)?;
    }
    Some(current)
}

fn resolve<'a>(root: &'a Node, location: &NodeLocation) -> Result<&'a Node, PatchError> {
    let node = node_at_path(root, &location.path).ok_or_else(|| {
        err(
            PatchErrorKind::MissingNode,
            format!("path {:?} does not resolve to a node", location.path),
        )
    })?;
    if node.id != location.id {
        return Err(err(
            PatchErrorKind::NodeMismatch,
            format!(
                "path {:?} resolves to id `{}`, expected `{}`",
                location.path, node.id, location.id
            ),
        ));
    }
    Ok(node)
}

fn resolve_mut<'a>(
    root: &'a mut Node,
    location: &NodeLocation,
) -> Result<&'a mut Node, PatchError> {
    let node = node_at_path_mut(root, &location.path).ok_or_else(|| {
        err(
            PatchErrorKind::MissingNode,
            format!("path {:?} does not resolve to a node", location.path),
        )
    })?;
    if node.id != location.id {
        return Err(err(
            PatchErrorKind::NodeMismatch,
            format!(
                "path {:?} resolves to id `{}`, expected `{}`",
                location.path, node.id, location.id
            ),
        ));
    }
    Ok(node)
}

fn subtree_ids(node: &Node) -> Vec<String> {
    let mut ids = Vec::new();
    let mut stack: Vec<&Node> = vec![node];
    while let Some(current) = stack.pop() {
        ids.push(current.id.clone());
        for child in current.children.iter().rev() {
            stack.push(child);
        }
    }
    ids
}

fn collect_tree_ids(root: &Node) -> Result<HashSet<String>, PatchError> {
    let mut ids = HashSet::new();
    let mut stack: Vec<(&Node, usize)> = vec![(root, 0)];
    while let Some((current, depth)) = stack.pop() {
        if depth > MAX_PATCH_DEPTH {
            return Err(err(
                PatchErrorKind::TooDeep,
                format!("tree depth exceeds {MAX_PATCH_DEPTH}"),
            ));
        }
        if !ids.insert(current.id.clone()) {
            return Err(err(
                PatchErrorKind::DuplicateId,
                format!("tree contains duplicate node id `{}`", current.id),
            ));
        }
        for child in current.children.iter().rev() {
            stack.push((child, depth + 1));
        }
    }
    Ok(ids)
}

fn payload_ids(node: &Node) -> Result<Vec<String>, PatchError> {
    let mut seen = HashSet::new();
    let mut ids = Vec::new();
    let mut stack: Vec<&Node> = vec![node];
    while let Some(current) = stack.pop() {
        if !seen.insert(current.id.as_str()) {
            return Err(err(
                PatchErrorKind::DuplicateId,
                format!("patch payload contains duplicate node id `{}`", current.id),
            ));
        }
        ids.push(current.id.clone());
        for child in current.children.iter().rev() {
            stack.push(child);
        }
    }
    Ok(ids)
}

fn apply_update_only(root: &mut Node, patch: &TreePatch) -> Result<(), PatchError> {
    // Validate every operation before mutating anything; update ops never change paths.
    for op in &patch.ops {
        match op {
            NodePatch::UpdateFields { target, .. } | NodePatch::UpdateState { target, .. } => {
                resolve(root, target)?;
            }
            _ => {
                return Err(err(
                    PatchErrorKind::Malformed,
                    "internal error: structural op on update-only path",
                ));
            }
        }
    }
    for op in &patch.ops {
        match op {
            NodePatch::UpdateFields { target, fields } => {
                let node = resolve_mut(root, target)?;
                fields.apply_to(node);
            }
            NodePatch::UpdateState { target, state } => {
                let node = resolve_mut(root, target)?;
                node.state = state.clone();
            }
            _ => unreachable!("validated update-only patch"),
        }
    }
    Ok(())
}

fn apply_insert(
    root: &mut Node,
    parent: &NodeLocation,
    index: usize,
    node: Node,
    ids: &mut HashSet<String>,
) -> Result<(), PatchError> {
    let new_ids = payload_ids(&node)?;
    for id in &new_ids {
        if ids.contains(id) {
            return Err(err(
                PatchErrorKind::DuplicateId,
                format!("insert id `{id}` already exists in the tree"),
            ));
        }
    }
    // Validate parent/index before mutating.
    {
        let parent_node = resolve(root, parent)?;
        if index > parent_node.children.len() {
            return Err(err(
                PatchErrorKind::IndexOutOfRange,
                format!(
                    "insert index {index} exceeds parent `{}` child count {}",
                    parent.id,
                    parent_node.children.len()
                ),
            ));
        }
    }
    let parent_node = resolve_mut(root, parent)?;
    parent_node.children.insert(index, node);
    for id in new_ids {
        ids.insert(id);
    }
    Ok(())
}

fn apply_remove(
    root: &mut Node,
    parent: &NodeLocation,
    index: usize,
    expected_id: &str,
    ids: &mut HashSet<String>,
) -> Result<(), PatchError> {
    {
        let parent_node = resolve(root, parent)?;
        let child = parent_node.children.get(index).ok_or_else(|| {
            err(
                PatchErrorKind::IndexOutOfRange,
                format!(
                    "remove index {index} exceeds parent `{}` child count {}",
                    parent.id,
                    parent_node.children.len()
                ),
            )
        })?;
        if child.id != expected_id {
            return Err(err(
                PatchErrorKind::NodeMismatch,
                format!(
                    "remove expected id `{expected_id}` at `{}`/index {index}, found `{}`",
                    parent.id, child.id
                ),
            ));
        }
    }
    let parent_node = resolve_mut(root, parent)?;
    let removed = parent_node.children.remove(index);
    for id in subtree_ids(&removed) {
        ids.remove(&id);
    }
    Ok(())
}

fn apply_replace(
    root: &mut Node,
    target: &NodeLocation,
    node: Node,
    ids: &mut HashSet<String>,
) -> Result<(), PatchError> {
    let new_ids = payload_ids(&node)?;
    let old_ids = {
        let old = resolve(root, target)?;
        subtree_ids(old)
    };
    // The replacement may reuse the old subtree's ids, but nothing else.
    let old_set: HashSet<&str> = old_ids.iter().map(String::as_str).collect();
    let mut remaining: HashSet<&str> = ids
        .iter()
        .map(String::as_str)
        .filter(|id| !old_set.contains(id))
        .collect();
    for id in &new_ids {
        if !remaining.insert(id.as_str()) {
            return Err(err(
                PatchErrorKind::DuplicateId,
                format!("replace id `{id}` already exists outside the replaced subtree"),
            ));
        }
    }
    *resolve_mut(root, target)? = node;
    for id in old_ids {
        ids.remove(&id);
    }
    for id in new_ids {
        ids.insert(id);
    }
    Ok(())
}

fn apply_set_children(
    root: &mut Node,
    target: &NodeLocation,
    children: Vec<Node>,
    ids: &mut HashSet<String>,
) -> Result<(), PatchError> {
    let mut new_ids = Vec::new();
    let mut seen_new = HashSet::new();
    for child in &children {
        for id in payload_ids(child)? {
            if !seen_new.insert(id.clone()) {
                return Err(err(
                    PatchErrorKind::DuplicateId,
                    format!("set_children payload repeats node id `{id}`"),
                ));
            }
            new_ids.push(id);
        }
    }
    let old_ids = {
        let old = resolve(root, target)?;
        let mut collected = Vec::new();
        for child in &old.children {
            collected.extend(subtree_ids(child));
        }
        collected
    };
    let old_set: HashSet<&str> = old_ids.iter().map(String::as_str).collect();
    let mut remaining: HashSet<&str> = ids
        .iter()
        .map(String::as_str)
        .filter(|id| !old_set.contains(id))
        .collect();
    for id in &new_ids {
        if !remaining.insert(id.as_str()) {
            return Err(err(
                PatchErrorKind::DuplicateId,
                format!("set_children id `{id}` already exists outside the node"),
            ));
        }
    }
    resolve_mut(root, target)?.children = children;
    for id in old_ids {
        ids.remove(&id);
    }
    for id in new_ids {
        ids.insert(id);
    }
    Ok(())
}

fn apply_reorder(
    root: &mut Node,
    target: &NodeLocation,
    order: &[String],
) -> Result<(), PatchError> {
    let target_node = resolve(root, target)?;
    if order.len() != target_node.children.len() {
        return Err(err(
            PatchErrorKind::InvalidOrder,
            format!(
                "reorder for `{}` expects {} child ids, got {}",
                target.id,
                target_node.children.len(),
                order.len()
            ),
        ));
    }
    let mut by_id: HashMap<&str, usize> = HashMap::new();
    for (index, child) in target_node.children.iter().enumerate() {
        by_id.insert(child.id.as_str(), index);
    }
    let mut seen = HashSet::new();
    let mut permutation = Vec::with_capacity(order.len());
    for id in order {
        if !seen.insert(id.as_str()) {
            return Err(err(
                PatchErrorKind::InvalidOrder,
                format!("reorder for `{}` repeats child id `{id}`", target.id),
            ));
        }
        let Some(&index) = by_id.get(id.as_str()) else {
            return Err(err(
                PatchErrorKind::InvalidOrder,
                format!("reorder for `{}` lists unknown child id `{id}`", target.id),
            ));
        };
        permutation.push(index);
    }
    let target_node = resolve_mut(root, target)?;
    let old_children = std::mem::take(&mut target_node.children);
    let mut slots: Vec<Option<Node>> = old_children.into_iter().map(Some).collect();
    let mut reordered = Vec::with_capacity(permutation.len());
    for index in permutation {
        reordered.push(slots[index].take().expect("validated permutation"));
    }
    target_node.children = reordered;
    Ok(())
}

fn apply_move(
    root: &mut Node,
    target: &NodeLocation,
    destination: &NodeLocation,
    index: usize,
) -> Result<(), PatchError> {
    if target.path.is_empty() {
        return Err(err(PatchErrorKind::Malformed, "cannot move the tree root"));
    }
    // Validate both endpoints and forbid moving a node into its own subtree.
    let height = {
        let target_node = resolve(root, target)?;
        let mut deepest = 0usize;
        let mut stack: Vec<(&Node, usize)> = vec![(target_node, 0)];
        while let Some((current, depth)) = stack.pop() {
            deepest = deepest.max(depth);
            for child in &current.children {
                stack.push((child, depth + 1));
            }
        }
        deepest + 1
    };
    resolve(root, destination)?;
    if destination.path.starts_with(&target.path) {
        return Err(err(
            PatchErrorKind::Cycle,
            format!(
                "cannot move `{}` into its own subtree at {:?}",
                target.id, destination.path
            ),
        ));
    }
    let target_len = target.path.len();
    let parent_path = target.path[..target_len - 1].to_vec();
    let target_index = target.path[target_len - 1];
    let parent_id = node_at_path(root, &parent_path)
        .ok_or_else(|| {
            err(
                PatchErrorKind::MissingNode,
                format!("move target parent path {:?} does not exist", parent_path),
            )
        })?
        .id
        .clone();

    // Removing the target can shift a destination that lives under the same parent.
    let mut destination_path = destination.path.clone();
    if destination_path.len() > parent_path.len()
        && destination_path.starts_with(&parent_path)
        && destination_path[parent_path.len()] > target_index
    {
        destination_path[parent_path.len()] -= 1;
    }
    if destination_path.len() + height > MAX_PATCH_DEPTH {
        return Err(err(
            PatchErrorKind::TooDeep,
            format!("move would exceed tree depth {MAX_PATCH_DEPTH}"),
        ));
    }
    // Remove the node from its old parent.
    let parent_location = NodeLocation::new(parent_path, parent_id);
    let moved = {
        let parent_node = resolve_mut(root, &parent_location)?;
        parent_node.children.remove(target_index)
    };
    if moved.id != target.id {
        return Err(err(
            PatchErrorKind::NodeMismatch,
            format!(
                "move expected `{}` at {:?}, found `{}`",
                target.id, target.path, moved.id
            ),
        ));
    }
    // Resolve destination after removal and verify its identity.
    let destination_node = node_at_path_mut(root, &destination_path).ok_or_else(|| {
        err(
            PatchErrorKind::MissingNode,
            format!(
                "move destination path {:?} does not exist after removal",
                destination_path
            ),
        )
    })?;
    if destination_node.id != destination.id {
        return Err(err(
            PatchErrorKind::NodeMismatch,
            format!(
                "move destination {:?} resolves to id `{}`, expected `{}`",
                destination_path, destination_node.id, destination.id
            ),
        ));
    }
    if index > destination_node.children.len() {
        return Err(err(
            PatchErrorKind::IndexOutOfRange,
            format!(
                "move index {index} exceeds destination `{}` child count {}",
                destination.id,
                destination_node.children.len()
            ),
        ));
    }
    destination_node.children.insert(index, moved);
    Ok(())
}

fn apply_structural_op(
    root: &mut Node,
    op: &NodePatch,
    ids: &mut HashSet<String>,
) -> Result<(), PatchError> {
    match op {
        NodePatch::Insert {
            parent,
            index,
            node,
        } => apply_insert(root, parent, *index, node.clone(), ids),
        NodePatch::Remove { parent, index, id } => apply_remove(root, parent, *index, id, ids),
        NodePatch::Replace { target, node } => apply_replace(root, target, node.clone(), ids),
        NodePatch::UpdateFields { target, fields } => {
            let node = resolve_mut(root, target)?;
            fields.apply_to(node);
            Ok(())
        }
        NodePatch::UpdateState { target, state } => {
            let node = resolve_mut(root, target)?;
            node.state = state.clone();
            Ok(())
        }
        NodePatch::SetChildren { target, children } => {
            apply_set_children(root, target, children.clone(), ids)
        }
        NodePatch::Reorder { target, order } => apply_reorder(root, target, order),
        NodePatch::Move {
            target,
            destination,
            index,
        } => apply_move(root, target, destination, *index),
    }
}

fn is_structural(op: &NodePatch) -> bool {
    !matches!(
        op,
        NodePatch::UpdateFields { .. } | NodePatch::UpdateState { .. }
    )
}

impl SemanticTree {
    /// Computes a deterministic incremental patch that transforms `self` into `new`.
    ///
    /// Nodes are matched by stable [`Node::id`]. Unchanged subtrees produce no operations;
    /// field/state changes produce `UpdateFields`/`UpdateState`; top-most removals and
    /// cross-parent moves are emitted first in reverse preorder, then inserts, reorders
    /// and in-place updates follow the new tree's preorder. If the root id changes (or
    /// either tree contains duplicate ids) the patch is a single root `Replace`.
    ///
    /// Round-trip: `self.apply_patch_to(&self.diff_patch(new)) == Ok(new)` whenever
    /// both trees are well formed and within [`MAX_PATCH_DEPTH`]/[`MAX_PATCH_OPS`].
    pub fn diff_patch(&self, new: &SemanticTree) -> TreePatch {
        diff_patch(self, new)
    }

    /// Applies `patch` atomically. On error `self` is left completely unchanged.
    ///
    /// Patches containing only `UpdateFields`/`UpdateState` operations are validated and
    /// applied by walking the paths directly (`O(ops * depth)`), without cloning the
    /// tree. Any patch with structural operations validates and applies on a working
    /// copy and commits it only on success.
    pub fn apply_patch(&mut self, patch: &TreePatch) -> Result<(), PatchError> {
        validate_limits(patch)?;
        if patch.root != self.root.id {
            return Err(err(
                PatchErrorKind::RootMismatch,
                format!(
                    "patch expects root id `{}`, tree root is `{}`",
                    patch.root, self.root.id
                ),
            ));
        }
        if !patch.ops.iter().any(is_structural) {
            return apply_update_only(&mut self.root, patch);
        }
        let mut candidate = self.clone();
        let mut ids = collect_tree_ids(&candidate.root)?;
        for op in &patch.ops {
            apply_structural_op(&mut candidate.root, op, &mut ids)?;
        }
        *self = candidate;
        Ok(())
    }

    /// Convenience: returns a patched copy of `self`, leaving `self` untouched.
    pub fn apply_patch_to(&self, patch: &TreePatch) -> Result<SemanticTree, PatchError> {
        let mut tree = self.clone();
        tree.apply_patch(patch)?;
        Ok(tree)
    }
}

struct OldNode<'a> {
    node: &'a Node,
    parent_id: &'a str,
    parent_path: Vec<usize>,
    index: usize,
    topmost_removed: bool,
}

#[allow(clippy::too_many_arguments)]
fn index_old<'a>(
    node: &'a Node,
    parent_id: &'a str,
    parent_path: Vec<usize>,
    index: usize,
    parent_removed: bool,
    new_ids: &HashSet<&'a str>,
    new_parent: &HashMap<&'a str, &'a str>,
    out: &mut Vec<OldNode<'a>>,
    removed_descendants: &mut HashSet<&'a str>,
) {
    let removed = parent_removed
        || !new_ids.contains(node.id.as_str())
        || new_parent.get(node.id.as_str()).copied() != Some(parent_id);
    out.push(OldNode {
        node,
        parent_id,
        parent_path: parent_path.clone(),
        index,
        topmost_removed: removed && !parent_removed,
    });
    if removed {
        removed_descendants.insert(node.id.as_str());
    }
    let mut path = parent_path;
    path.push(index);
    for (i, child) in node.children.iter().enumerate() {
        index_old(
            child,
            node.id.as_str(),
            path.clone(),
            i,
            removed,
            new_ids,
            new_parent,
            out,
            removed_descendants,
        );
    }
}

fn collect_new_parents<'a>(
    node: &'a Node,
    parent_id: Option<&'a str>,
    new_ids: &mut HashSet<&'a str>,
    new_parent: &mut HashMap<&'a str, &'a str>,
) -> bool {
    let mut unique = new_ids.insert(node.id.as_str());
    if let Some(parent) = parent_id {
        // Insert only once; duplicate ids make the map unreliable and trigger fallback.
        if new_parent.insert(node.id.as_str(), parent).is_some() {
            unique = false;
        }
    }
    for child in &node.children {
        unique &= collect_new_parents(child, Some(node.id.as_str()), new_ids, new_parent);
    }
    unique
}

fn diff_node(
    old: &Node,
    new: &Node,
    path: &[usize],
    removed_ids: &HashSet<&str>,
    ops: &mut Vec<NodePatch>,
) {
    let old_fields = NodeFields::from_node(old);
    let new_fields = NodeFields::from_node(new);
    if old_fields != new_fields {
        ops.push(NodePatch::UpdateFields {
            target: NodeLocation::new(path.to_vec(), new.id.clone()),
            fields: new_fields,
        });
    }
    if old.state != new.state {
        ops.push(NodePatch::UpdateState {
            target: NodeLocation::new(path.to_vec(), new.id.clone()),
            state: new.state.clone(),
        });
    }

    let surviving_old: Vec<&Node> = old
        .children
        .iter()
        .filter(|child| !removed_ids.contains(child.id.as_str()))
        .collect();
    let old_by_id: HashMap<&str, &Node> = surviving_old
        .iter()
        .map(|child| (child.id.as_str(), *child))
        .collect();
    let new_ids: Vec<&str> = new.children.iter().map(|c| c.id.as_str()).collect();
    let mut current_ids: Vec<String> = surviving_old.iter().map(|child| child.id.clone()).collect();
    let parent_target = NodeLocation::new(path.to_vec(), new.id.clone());

    // Append newly inserted children (whole subtrees), then reorder to the target order.
    for child in &new.children {
        if !old_by_id.contains_key(child.id.as_str()) {
            ops.push(NodePatch::Insert {
                parent: parent_target.clone(),
                index: current_ids.len(),
                node: child.clone(),
            });
            current_ids.push(child.id.clone());
        }
    }
    let current_refs: Vec<&str> = current_ids.iter().map(String::as_str).collect();
    if current_refs != new_ids {
        ops.push(NodePatch::Reorder {
            target: parent_target,
            order: new_ids.iter().map(|id| (*id).to_string()).collect(),
        });
    }

    // Recurse into matched children using their final paths.
    for (index, child) in new.children.iter().enumerate() {
        if let Some(old_child) = old_by_id.get(child.id.as_str()) {
            let mut child_path = path.to_vec();
            child_path.push(index);
            diff_node(old_child, child, &child_path, removed_ids, ops);
        }
    }
}

fn diff_patch(before: &SemanticTree, after: &SemanticTree) -> TreePatch {
    let base = before.root.id.clone();
    // Collect old nodes and check uniqueness of both trees.
    let mut old_ids = HashSet::new();
    let mut old_unique = true;
    fn collect_unique<'a>(node: &'a Node, set: &mut HashSet<&'a str>) -> bool {
        let mut unique = set.insert(node.id.as_str());
        for child in &node.children {
            unique &= collect_unique(child, set);
        }
        unique
    }
    old_unique &= collect_unique(&before.root, &mut old_ids);
    let mut new_ids_set = HashSet::new();
    let new_unique = collect_unique(&after.root, &mut new_ids_set);
    if !old_unique || !new_unique || before.root.id != after.root.id {
        return TreePatch {
            root: base.clone(),
            ops: vec![NodePatch::Replace {
                target: NodeLocation::root(base),
                node: after.root.clone(),
            }],
        };
    }

    let mut new_parent: HashMap<&str, &str> = HashMap::new();
    let mut new_ids: HashSet<&str> = HashSet::new();
    collect_new_parents(&after.root, None, &mut new_ids, &mut new_parent);

    // Index old nodes and identify top-most removed/moved subtrees.
    let mut old_nodes = Vec::new();
    let mut removed_ids = HashSet::new();
    // Root is always matched (same id); walk its children so the root is not tested for
    // parent changes.
    for (index, child) in before.root.children.iter().enumerate() {
        index_old(
            child,
            before.root.id.as_str(),
            Vec::new(),
            index,
            false,
            &new_ids,
            &new_parent,
            &mut old_nodes,
            &mut removed_ids,
        );
    }

    let mut ops = Vec::new();
    // Emit top-most removals in reverse preorder so earlier paths stay valid.
    for record in old_nodes.iter().rev() {
        if record.topmost_removed {
            ops.push(NodePatch::Remove {
                parent: NodeLocation::new(record.parent_path.clone(), record.parent_id),
                index: record.index,
                id: record.node.id.clone(),
            });
        }
    }

    // Diff from the (unchanged) root; removed ids are treated as absent.
    diff_node(&before.root, &after.root, &[], &removed_ids, &mut ops);
    TreePatch { root: base, ops }
}
