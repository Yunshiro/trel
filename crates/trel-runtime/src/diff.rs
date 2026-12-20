use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use trel_core::{Node, SemanticTree};

fn signature(node: &Node, ignore_enabled: bool) -> String {
    let mut copy = node.without_children();
    if ignore_enabled {
        copy.state.enabled = true;
    }
    serde_json::to_string(&copy).unwrap_or_default()
}

struct NodeInfo<'a> {
    sig: String,
    sig_no_enabled: String,
    ancestors: Vec<&'a str>,
}

fn walk<'a>(
    node: &'a Node,
    ancestors: &mut Vec<&'a str>,
    order: &mut Vec<&'a str>,
    map: &mut HashMap<&'a str, NodeInfo<'a>>,
) {
    let id = node.id.as_str();
    order.push(id);
    map.insert(
        id,
        NodeInfo {
            sig: signature(node, false),
            sig_no_enabled: signature(node, true),
            ancestors: ancestors.clone(),
        },
    );
    ancestors.push(id);
    for child in &node.children {
        walk(child, ancestors, order, map);
    }
    ancestors.pop();
}

fn index<'a>(tree: &'a SemanticTree) -> (Vec<&'a str>, HashMap<&'a str, NodeInfo<'a>>) {
    let mut order = Vec::new();
    let mut map = HashMap::new();
    let mut ancestors = Vec::new();
    walk(&tree.root, &mut ancestors, &mut order, &mut map);
    (order, map)
}

/// Diff of two semantic trees by stable node id.
///
/// A node's own fields are compared without its children, so a leaf change does not mark all
/// ancestors as changed. Inherited-only changes are collapsed: when an ancestor changed and a
/// descendant's only difference is `state.enabled` (for example everything behind a modal
/// dialog being disabled), the descendant is not reported again.
pub fn tree_diff(before: &SemanticTree, after: &SemanticTree) -> Value {
    let (before_order, before_map) = index(before);
    let (after_order, after_map) = index(after);

    let mut added = Vec::new();
    let mut changed_candidates: Vec<&str> = Vec::new();
    for id in &after_order {
        match before_map.get(id) {
            None => added.push((*id).to_string()),
            Some(old) => {
                if old.sig != after_map[id].sig {
                    changed_candidates.push(id);
                }
            }
        }
    }
    let candidate_set: HashSet<&str> = changed_candidates.iter().copied().collect();
    let mut changed = Vec::new();
    for id in changed_candidates {
        let old = &before_map[id];
        let new = &after_map[id];
        let only_enabled_changed = old.sig_no_enabled == new.sig_no_enabled;
        let ancestor_changed = new.ancestors.iter().any(|a| candidate_set.contains(a));
        if only_enabled_changed && ancestor_changed {
            continue;
        }
        changed.push(id.to_string());
    }

    let mut removed = Vec::new();
    for id in &before_order {
        if !after_map.contains_key(id) {
            removed.push((*id).to_string());
        }
    }

    json!({ "added": added, "removed": removed, "changed": changed })
}

/// Merges an application-provided domain delta (e.g. `rows_added`) into the generic tree delta.
pub fn merge_delta(mut tree_delta: Value, extra: Option<Value>) -> Value {
    if let (Some(map), Some(Value::Object(extra))) = (tree_delta.as_object_mut(), extra) {
        for (k, v) in extra {
            map.insert(k, v);
        }
    }
    tree_delta
}

/// Rough token estimate: serialized bytes / 4, rounded up.
pub fn estimate_tokens(value: &Value) -> usize {
    let bytes = serde_json::to_string(value).map(|s| s.len()).unwrap_or(0);
    bytes.div_ceil(4)
}

/// Short deterministic hash of the logical state.
pub fn hash_state(state: &Value) -> String {
    let bytes = serde_json::to_string(state).unwrap_or_default();
    let mut hasher = Sha256::new();
    hasher.update(bytes.as_bytes());
    let digest = hasher.finalize();
    let mut out = String::with_capacity(16);
    for b in &digest[..8] {
        out.push_str(&format!("{b:02x}"));
    }
    out
}

/// Attaches `rev` to a delta object, producing the shape returned by `observe`.
pub fn observe_json(delta: Value, rev: u64) -> Value {
    let mut map = match delta {
        Value::Object(m) => m,
        _ => Map::new(),
    };
    map.insert("rev".into(), json!(rev));
    Value::Object(map)
}
