//! Reusable cached/incremental semantic-view helpers for generated applications.
//!
//! Generated code keeps a [`ViewCache`] in interior mutability (skipped by serde) and
//! implements [`crate::App::view_shared`] with [`ViewCache::shared_or_build`] and
//! [`crate::App::view_patch`] with [`ViewCache::patch_state`]. The cache stores the logical
//! view-state snapshot next to the last shared tree, so the runtime can:
//!
//! - reuse the same `Arc<SemanticTree>` when the view state did not change, and
//! - compute a targeted [`TreePatch`] from the previous view state to the current one.
//!
//! The cache is intentionally skipped by `serde`: snapshot/restore (undo, redo, checkpoint
//! restore, rollback and store reload) replaces the generated app state and therefore resets
//! the cache, never reusing a tree from a different logical timeline.
//!
//! The helper functions at the bottom of this module are the building blocks generated
//! patch code uses: path lookup, subtree enabled propagation, node-level update diffing and
//! child-list reconciliation by stable node id. All operations they emit are ordinary
//! [`NodePatch`] values validated and applied atomically by the runtime.

use std::collections::HashSet;
use std::fmt;
use std::sync::{Arc, Mutex, MutexGuard};
use trel_core::{Node, NodeFields, NodeLocation, NodePatch, SemanticTree, TreePatch};

/// Counters exposed by generated apps for tests and benchmarks.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ViewCacheStats {
    /// Full tree builds performed through [`ViewCache::shared_or_build`].
    pub full_builds: u64,
    /// Calls that reused a cached shared tree for an unchanged view state.
    pub shared_hits: u64,
    /// Incremental view calls where the logical view state was unchanged (empty patch).
    pub empty_patches: u64,
    /// Incremental patches computed and accepted for caching by the app.
    pub patch_hits: u64,
    /// Incremental patch attempts that declined or produced an invalid patch.
    pub patch_fallbacks: u64,
}

struct ViewCacheInner<S> {
    state: Option<S>,
    tree: Option<Arc<SemanticTree>>,
    stats: ViewCacheStats,
}

/// Interior-mutable cache of the last shared semantic tree and logical view state.
///
/// The cache is not logical application state: `Clone` starts empty, `PartialEq` ignores
/// the cache contents, `Debug` is redacted, and `serde` skips fields holding it. This keeps
/// generated app snapshots, state hashes and equality checks stable.
pub struct ViewCache<S> {
    inner: Mutex<ViewCacheInner<S>>,
}

impl<S> Default for ViewCache<S> {
    fn default() -> Self {
        Self::new()
    }
}

impl<S> Clone for ViewCache<S> {
    fn clone(&self) -> Self {
        Self::new()
    }
}

impl<S> fmt::Debug for ViewCache<S> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ViewCache(..)")
    }
}

impl<S> PartialEq for ViewCache<S> {
    fn eq(&self, _other: &Self) -> bool {
        true
    }
}

impl<S> ViewCache<S> {
    pub fn new() -> Self {
        Self {
            inner: Mutex::new(ViewCacheInner {
                state: None,
                tree: None,
                stats: ViewCacheStats::default(),
            }),
        }
    }

    fn lock(&self) -> MutexGuard<'_, ViewCacheInner<S>> {
        self.inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

impl<S: Clone + PartialEq> ViewCache<S> {
    /// Drops the cached state/tree without resetting statistics.
    pub fn reset(&self) {
        let mut inner = self.lock();
        inner.state = None;
        inner.tree = None;
    }

    /// Returns a copy of the cache counters.
    pub fn stats(&self) -> ViewCacheStats {
        self.lock().stats
    }

    /// Replaces the counter snapshot (generated `restore` preserves cumulative statistics
    /// while the deserialized app value resets the cached state/tree).
    pub fn set_stats(&self, stats: ViewCacheStats) {
        self.lock().stats = stats;
    }

    /// Returns the cached shared tree for `state`, or builds and caches one.
    ///
    /// The comparison is against the logical view state, so transitions that do not alter
    /// anything the view renders share the previous `Arc` instead of rebuilding the tree.
    pub fn shared_or_build<F>(&self, state: S, build: F) -> Arc<SemanticTree>
    where
        F: FnOnce() -> SemanticTree,
    {
        let mut inner = self.lock();
        if inner.state.as_ref() == Some(&state) {
            if let Some(tree) = inner.tree.as_ref() {
                let tree = Arc::clone(tree);
                inner.stats.shared_hits += 1;
                return tree;
            }
        }
        let tree = Arc::new(build());
        inner.state = Some(state);
        inner.tree = Some(Arc::clone(&tree));
        inner.stats.full_builds += 1;
        tree
    }

    /// Computes the next view as a patch from the cached previous view state.
    ///
    /// - If the cached state equals `state`, returns an empty patch (the runtime reuses the
    ///   previous tree `Arc` without diffing).
    /// - Otherwise calls `compute(&previous_state)`; a `None` result, or a patch whose base
    ///   root does not match `previous`, leaves the cache tree invalidated so the runtime's
    ///   fallback to `view_shared` rebuilds the full view and refreshes the cache.
    /// - On success updates the cached state and marks the cached tree as patched (the
    ///   runtime owns the new tree; the next fallback rebuilds and caches it).
    pub fn patch_state<F>(
        &self,
        previous: &SemanticTree,
        state: &S,
        compute: F,
    ) -> Option<TreePatch>
    where
        F: FnOnce(&S) -> Option<TreePatch>,
    {
        let mut inner = self.lock();
        match inner.state.as_ref() {
            Some(old) if old == state => {
                inner.stats.empty_patches += 1;
                return Some(TreePatch::empty(previous.root.id.clone()));
            }
            Some(_) => {}
            None => return None,
        }
        let patch = {
            let old = inner.state.as_ref().expect("cache state checked above");
            compute(old)
        };
        let Some(patch) = patch else {
            inner.stats.patch_fallbacks += 1;
            return None;
        };
        if patch.root != previous.root.id {
            inner.stats.patch_fallbacks += 1;
            return None;
        }
        inner.state = Some(state.clone());
        inner.tree = None;
        inner.stats.patch_hits += 1;
        Some(patch)
    }
}

/// Resolves a child-index path from the semantic tree root.
pub fn node_at_path<'a>(tree: &'a SemanticTree, path: &[usize]) -> Option<&'a Node> {
    let mut node = &tree.root;
    for &index in path {
        node = node.children.get(index)?;
    }
    Some(node)
}

/// Builds a new path by appending `suffix` to `parent`.
pub fn child_path(parent: &[usize], suffix: &[usize]) -> Vec<usize> {
    let mut path = Vec::with_capacity(parent.len() + suffix.len());
    path.extend_from_slice(parent);
    path.extend_from_slice(suffix);
    path
}

/// Checks that `children` carry exactly `expected` node ids in order.
pub fn children_ids_match(children: &[Node], expected: &[String]) -> bool {
    children.len() == expected.len()
        && children
            .iter()
            .zip(expected)
            .all(|(child, expected_id)| child.id == *expected_id)
}

/// Pushes `UpdateState` for `node` when its enabled flag differs from `enabled`.
pub fn push_node_enabled(ops: &mut Vec<NodePatch>, path: &[usize], node: &Node, enabled: bool) {
    if node.state.enabled == enabled {
        return;
    }
    push_enabled_override(ops, path, node, enabled);
}

/// Pushes `UpdateState` setting `node.state.enabled` to `enabled`, even when the previous
/// tree already had that value. Used after a subtree enabled pass when a node's effective
/// enabled state differs from its parent's (for example selection-dependent bulk buttons).
pub fn push_enabled_override(ops: &mut Vec<NodePatch>, path: &[usize], node: &Node, enabled: bool) {
    let mut state = node.state.clone();
    state.enabled = enabled;
    ops.push(NodePatch::UpdateState {
        target: NodeLocation::new(path.to_vec(), node.id.clone()),
        state,
    });
}

/// Pushes `UpdateState` for every node in `node`'s subtree whose enabled flag differs from
/// `enabled`. Used when a modal dialog opens/closes and disables/enables the screen behind it.
pub fn push_subtree_enabled(ops: &mut Vec<NodePatch>, node: &Node, path: &[usize], enabled: bool) {
    if node.state.enabled != enabled {
        let mut state = node.state.clone();
        state.enabled = enabled;
        ops.push(NodePatch::UpdateState {
            target: NodeLocation::new(path.to_vec(), node.id.clone()),
            state,
        });
    }
    for (index, child) in node.children.iter().enumerate() {
        let mut child_path = path.to_vec();
        child_path.push(index);
        push_subtree_enabled(ops, child, &child_path, enabled);
    }
}

/// Recursively diffs two structurally identical nodes. Fields/state differences become
/// `UpdateFields`/`UpdateState` operations at `path`; unchanged nodes emit nothing.
///
/// Returns `false` (after possibly pushing earlier operations) when ids or child counts
/// diverge. Callers discard the operation list and return `None` from `view_patch`, causing
/// the runtime to fall back to the full shared view.
pub fn push_node_updates(ops: &mut Vec<NodePatch>, old: &Node, new: &Node, path: &[usize]) -> bool {
    if old.id != new.id || old.children.len() != new.children.len() {
        return false;
    }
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
    for (index, (old_child, new_child)) in old.children.iter().zip(&new.children).enumerate() {
        let mut child_path = path.to_vec();
        child_path.push(index);
        if !push_node_updates(ops, old_child, new_child, &child_path) {
            return false;
        }
    }
    true
}

/// Reconciles a parent's children to `desired_ids` using `Remove`/`Insert`/`Reorder`
/// operations addressed from the parent's current children.
///
/// `inserts` must supply a node for every desired id missing from `current`. Existing child
/// nodes are never rebuilt; they are moved/reordered by id. Returns `false` on duplicate
/// desired ids or a missing insert payload.
pub fn push_reconcile_children(
    ops: &mut Vec<NodePatch>,
    parent: &NodeLocation,
    current: &[Node],
    desired_ids: &[String],
    inserts: &[(String, Node)],
) -> bool {
    let mut desired_set: HashSet<&str> = HashSet::with_capacity(desired_ids.len());
    for id in desired_ids {
        if !desired_set.insert(id.as_str()) {
            return false;
        }
    }
    let mut working: Vec<String> = current.iter().map(|child| child.id.clone()).collect();
    // Remove children that are not part of the desired list, walking backwards so earlier
    // indices stay valid as the list shrinks.
    let mut index = working.len();
    while index > 0 {
        index -= 1;
        if !desired_set.contains(working[index].as_str()) {
            let id = working.remove(index);
            ops.push(NodePatch::Remove {
                parent: parent.clone(),
                index,
                id,
            });
        }
    }
    // Insert newly desired children at their target positions.
    let mut present: HashSet<String> = working.iter().cloned().collect();
    for (desired_index, id) in desired_ids.iter().enumerate() {
        if present.contains(id) {
            continue;
        }
        let Some((_, node)) = inserts.iter().find(|(insert_id, _)| insert_id == id) else {
            return false;
        };
        if desired_index > working.len() {
            return false;
        }
        ops.push(NodePatch::Insert {
            parent: parent.clone(),
            index: desired_index,
            node: node.clone(),
        });
        working.insert(desired_index, id.clone());
        present.insert(id.clone());
    }
    if working.len() != desired_ids.len() {
        return false;
    }
    if working
        .iter()
        .zip(desired_ids)
        .any(|(left, right)| left != right)
    {
        ops.push(NodePatch::Reorder {
            target: parent.clone(),
            order: desired_ids.to_vec(),
        });
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use trel_core::{NodeFields, NodeLocation, NodePatch, Role, SemanticTree};

    fn row(id: &str, title: &str) -> Node {
        Node::new(id, Role::Row, title).children(vec![
            Node::new(format!("{id}/title"), Role::Cell, "Title").value(title),
            Node::new(format!("{id}/done"), Role::Checkbox, "Done").checked(false),
        ])
    }

    fn tree(ids: &[&str]) -> SemanticTree {
        SemanticTree::new(
            Node::new("app", Role::Window, "Test").children(vec![Node::new(
                "table",
                Role::Table,
                "Table",
            )
            .children(ids.iter().map(|id| row(id, id)).collect::<Vec<_>>())]),
        )
    }

    #[test]
    fn shared_cache_reuses_same_state_and_rebuilds_on_change() {
        let cache: ViewCache<u32> = ViewCache::new();
        let first = cache.shared_or_build(1, || tree(&["a"]));
        let second = cache.shared_or_build(1, || panic!("must reuse cached tree"));
        assert!(Arc::ptr_eq(&first, &second));
        let third = cache.shared_or_build(2, || tree(&["b"]));
        assert!(!Arc::ptr_eq(&first, &third));
        assert_eq!(
            cache.stats(),
            ViewCacheStats {
                full_builds: 2,
                shared_hits: 1,
                empty_patches: 0,
                patch_hits: 0,
                patch_fallbacks: 0,
            }
        );
    }

    #[test]
    fn patch_state_handles_equal_changed_and_declined_patches() {
        let cache: ViewCache<u32> = ViewCache::new();
        let base = tree(&["a"]);
        // Empty cache declines patching until a shared tree is established.
        assert!(cache
            .patch_state(&base, &1, |_| Some(TreePatch::empty("app")))
            .is_none());
        let shared = cache.shared_or_build(1, || tree(&["a"]));
        let empty = cache
            .patch_state(&shared, &1, |_| panic!("equal state must not compute"))
            .unwrap();
        assert!(empty.is_empty());
        let declined = cache.patch_state(&shared, &2, |_| None);
        assert!(declined.is_none());
        let wrong_root = cache.patch_state(&shared, &2, |_| Some(TreePatch::empty("other-root")));
        assert!(wrong_root.is_none());
        let patched = cache
            .patch_state(&shared, &2, |old| {
                assert_eq!(*old, 1);
                Some(TreePatch {
                    root: "app".into(),
                    ops: vec![NodePatch::UpdateFields {
                        target: NodeLocation::new(vec![0], "table"),
                        fields: NodeFields::from_node(&shared.root.children[0]),
                    }],
                })
            })
            .unwrap();
        assert_eq!(patched.root, "app");
        let stats = cache.stats();
        assert_eq!(stats.empty_patches, 1);
        assert_eq!(stats.patch_fallbacks, 2);
        assert_eq!(stats.patch_hits, 1);
    }

    #[test]
    fn reconcile_reorders_inserts_and_removes_children() {
        let before = tree(&["a", "b", "d"]);
        let target = tree(&["c", "a", "d", "e"]);
        let parent = NodeLocation::new(vec![0], "table");
        let mut ops = Vec::new();
        let inserts = vec![
            ("c".to_string(), row("c", "c")),
            ("e".to_string(), row("e", "e")),
        ];
        let desired: Vec<String> = ["c", "a", "d", "e"].iter().map(|s| s.to_string()).collect();
        assert!(push_reconcile_children(
            &mut ops,
            &parent,
            &before.root.children[0].children,
            &desired,
            &inserts,
        ));
        let patch = TreePatch {
            root: before.root.id.clone(),
            ops,
        };
        let applied = before.apply_patch_to(&patch).unwrap();
        assert_eq!(applied, target);
    }

    #[test]
    fn node_updates_and_subtree_enabled_apply_cleanly() {
        let before = tree(&["a", "b"]);
        let mut new_row = row("a", "changed");
        new_row.state.enabled = false;
        let mut ops = Vec::new();
        assert!(push_node_updates(
            &mut ops,
            &before.root.children[0].children[0],
            &new_row,
            &[0, 0],
        ));
        assert!(ops.len() >= 2);
        let patch = TreePatch {
            root: before.root.id.clone(),
            ops,
        };
        let applied = before.apply_patch_to(&patch).unwrap();
        assert_eq!(applied.root.children[0].children[0].label, "changed");
        assert!(!applied.root.children[0].children[0].state.enabled);

        let mut ops = Vec::new();
        push_subtree_enabled(&mut ops, &before.root, &[], false);
        let patch = TreePatch {
            root: before.root.id.clone(),
            ops,
        };
        let disabled = before.apply_patch_to(&patch).unwrap();
        assert!(disabled
            .flatten()
            .iter()
            .all(|(node, _)| !node.state.enabled));
    }
}
