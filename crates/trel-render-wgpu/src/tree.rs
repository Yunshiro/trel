//! Deterministic semantic-tree reconciliation and fingerprinting.
//!
//! Layout and paint caches key on semantic node ids (`Node.id`) rather than
//! pointers or memory addresses. [`TreeReconciler`] walks the semantic tree in
//! pre-order and reports how many nodes were created, reused, updated or
//! removed since the previous reconcile pass.

use std::collections::HashMap;

use trel_core::{Node, SemanticTree};

/// Counters describing one reconcile pass over a [`SemanticTree`].
///
/// `reused` counts existing semantic ids that are still present (including
/// nodes whose content changed); `updated` is the subset of reused nodes whose
/// content/style or direct child list/order changed. `created` counts new ids,
/// and `removed` counts ids that disappeared. `created + reused == nodes`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TreeStats {
    pub nodes: usize,
    pub created: usize,
    pub reused: usize,
    pub updated: usize,
    pub removed: usize,
    pub dirty: bool,
}

#[derive(Clone, Debug)]
struct Entry {
    fingerprint: u64,
}

/// Reconciles semantic trees by stable node id, tracking per-node layout
/// fingerprints and the whole-tree fingerprint.
#[derive(Clone, Debug, Default)]
pub struct TreeReconciler {
    entries: HashMap<String, Entry>,
    stats: TreeStats,
    fingerprint: u64,
}

impl TreeReconciler {
    pub fn new() -> Self {
        Self::default()
    }

    /// Records the new tree shape/content and returns stats for this pass.
    pub fn reconcile(&mut self, tree: &SemanticTree) -> TreeStats {
        let snapshots = flatten_tree(tree);
        let mut next_entries = HashMap::with_capacity(snapshots.len());
        let mut created = 0usize;
        let mut reused = 0usize;
        let mut updated = 0usize;

        for snapshot in &snapshots {
            match self.entries.get(&snapshot.key) {
                Some(previous) => {
                    reused += 1;
                    if previous.fingerprint != snapshot.entry_fingerprint {
                        updated += 1;
                    }
                }
                None => {
                    created += 1;
                }
            }
            next_entries.insert(
                snapshot.key.clone(),
                Entry {
                    fingerprint: snapshot.entry_fingerprint,
                },
            );
        }

        let removed = self
            .entries
            .keys()
            .filter(|key| !next_entries.contains_key(*key))
            .count();

        self.fingerprint = tree_fingerprint(&snapshots);
        self.stats = TreeStats {
            nodes: snapshots.len(),
            created,
            reused,
            updated,
            removed,
            dirty: created + updated + removed > 0,
        };
        self.entries = next_entries;
        self.stats.clone()
    }

    /// Stats from the most recent [`TreeReconciler::reconcile`] pass.
    pub fn stats(&self) -> &TreeStats {
        &self.stats
    }

    /// Deterministic fingerprint of the whole semantic tree (all node content
    /// and structure). Stable for identical trees across calls.
    pub fn fingerprint(&self) -> u64 {
        self.fingerprint
    }
}

/// One pre-order node view shared by reconciliation and layout.
#[derive(Clone, Debug)]
pub(crate) struct TreeSnapshot<'a> {
    /// Stable lookup key; equals the node id for unique ids and adds an
    /// occurrence suffix if an id is duplicated in the tree.
    pub(crate) key: String,
    pub(crate) node: &'a Node,
    /// Index of the parent in the pre-order snapshot vector.
    pub(crate) parent: Option<usize>,
    /// Indices of direct children in the pre-order snapshot vector.
    pub(crate) children: Vec<usize>,
    /// Content fingerprint combined with the ordered direct child keys.
    pub(crate) entry_fingerprint: u64,
}

/// Flattens a semantic tree into pre-order snapshots with unique lookup keys.
pub(crate) fn flatten_tree(tree: &SemanticTree) -> Vec<TreeSnapshot<'_>> {
    fn walk<'a>(
        node: &'a Node,
        parent: Option<usize>,
        occurrences: &mut HashMap<&'a str, usize>,
        out: &mut Vec<TreeSnapshot<'a>>,
    ) -> usize {
        let occurrence = occurrences.entry(node.id.as_str()).or_insert(0);
        let key = if *occurrence == 0 {
            node.id.clone()
        } else {
            format!("{}\u{1}{}", node.id, *occurrence)
        };
        *occurrence += 1;

        let index = out.len();
        let content_fingerprint = node_content_fingerprint(node);
        out.push(TreeSnapshot {
            key,
            node,
            parent,
            children: Vec::new(),
            entry_fingerprint: 0,
        });

        let mut children = Vec::with_capacity(node.children.len());
        for child in &node.children {
            children.push(walk(child, Some(index), occurrences, out));
        }

        let mut hasher = Fnv::new();
        hasher.write_u64(content_fingerprint);
        for &child_index in &children {
            hash_str(&mut hasher, &out[child_index].key);
        }
        let entry_fingerprint = hasher.finish();

        out[index].children = children;
        out[index].entry_fingerprint = entry_fingerprint;
        index
    }

    let mut out = Vec::new();
    let mut occurrences: HashMap<&str, usize> = HashMap::new();
    walk(&tree.root, None, &mut occurrences, &mut out);
    out
}

/// Computes the whole-tree fingerprint from flattened snapshots.
pub(crate) fn tree_fingerprint(snapshots: &[TreeSnapshot<'_>]) -> u64 {
    let mut hasher = Fnv::new();
    hasher.write_u64(snapshots.len() as u64);
    for snapshot in snapshots {
        hash_str(&mut hasher, &snapshot.key);
        match snapshot.parent {
            Some(parent) => hash_str(&mut hasher, &snapshots[parent].key),
            None => hash_str(&mut hasher, ""),
        }
        hasher.write_u64(snapshot.entry_fingerprint);
    }
    hasher.finish()
}

fn node_content_fingerprint(node: &Node) -> u64 {
    let shallow = node.without_children();
    let bytes =
        serde_json::to_vec(&shallow).unwrap_or_else(|_| format!("{shallow:?}").into_bytes());
    let mut hasher = Fnv::new();
    hasher.write(&bytes);
    hasher.finish()
}

/// Small deterministic FNV-1a 64-bit hasher (stable across processes/platforms).
pub(crate) struct Fnv(u64);

impl Fnv {
    pub(crate) fn new() -> Self {
        Self(0xcbf2_9ce4_8422_2325)
    }

    pub(crate) fn write(&mut self, bytes: &[u8]) {
        for &byte in bytes {
            self.0 ^= u64::from(byte);
            self.0 = self.0.wrapping_mul(0x0000_0100_0000_01b3);
        }
    }

    pub(crate) fn write_u64(&mut self, value: u64) {
        self.write(&value.to_le_bytes());
    }

    pub(crate) fn finish(&self) -> u64 {
        self.0
    }
}

pub(crate) fn hash_str(hasher: &mut Fnv, value: &str) {
    hasher.write_u64(value.len() as u64);
    hasher.write(value.as_bytes());
}

#[cfg(test)]
mod tests {
    use super::*;
    use trel_core::{Node, Role};

    fn tree(label: &str) -> SemanticTree {
        SemanticTree::new(Node::new("root", Role::Window, "Root").children(vec![
            Node::new("a", Role::Text, label),
            Node::new("b", Role::Button, "Save"),
        ]))
    }

    #[test]
    fn reconcile_reports_created_reused_updated_removed_and_reorder() {
        let mut reconciler = TreeReconciler::new();
        let first = reconciler.reconcile(&tree("Hello"));
        assert_eq!(first.nodes, 3);
        assert_eq!(first.created, 3);
        assert_eq!(first.reused, 0);
        assert_eq!(first.updated, 0);
        assert_eq!(first.removed, 0);
        assert!(first.dirty);
        let fp1 = reconciler.fingerprint();

        let same = reconciler.reconcile(&tree("Hello"));
        assert_eq!(same.reused, 3);
        assert_eq!(same.created + same.updated + same.removed, 0);
        assert!(!same.dirty);
        assert_eq!(reconciler.fingerprint(), fp1);

        let changed = reconciler.reconcile(&tree("Changed"));
        assert_eq!(changed.reused, 3);
        assert_eq!(changed.updated, 1);
        assert_eq!(changed.created, 0);
        assert_eq!(changed.removed, 0);
        assert!(changed.dirty);
        assert_ne!(reconciler.fingerprint(), fp1);

        let replaced = SemanticTree::new(Node::new("root", Role::Window, "Root").children(vec![
            Node::new("a", Role::Text, "Changed"),
            Node::new("c", Role::Text, "New"),
        ]));
        let stats = reconciler.reconcile(&replaced);
        assert_eq!(stats.nodes, 3);
        assert_eq!(stats.created, 1);
        assert_eq!(stats.removed, 1);
        assert_eq!(stats.reused, 2);
        assert_eq!(stats.updated, 1);

        let reordered = SemanticTree::new(Node::new("root", Role::Window, "Root").children(vec![
            Node::new("c", Role::Text, "New"),
            Node::new("a", Role::Text, "Changed"),
        ]));
        let stats = reconciler.reconcile(&reordered);
        assert_eq!(stats.created, 0);
        assert_eq!(stats.removed, 0);
        assert_eq!(stats.reused, 3);
        assert_eq!(stats.updated, 1, "parent child order changed");
        assert!(stats.dirty);
    }
}
