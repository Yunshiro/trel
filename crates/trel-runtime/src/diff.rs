use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::io::{self, Write};
use trel_core::{Node, NodeState, SemanticTree};

fn state_eq(a: &NodeState, b: &NodeState, ignore_enabled: bool) -> bool {
    (ignore_enabled || a.enabled == b.enabled)
        && a.focused == b.focused
        && a.selected == b.selected
        && a.checked == b.checked
        && a.expanded == b.expanded
        && a.required == b.required
        && a.read_only == b.read_only
        && a.busy == b.busy
        && a.invalid == b.invalid
}

/// Compares a node's own fields without its children. When `ignore_enabled` is true the
/// `state.enabled` flag is ignored, which lets callers detect inherited-only enablement
/// changes.
fn same_node(a: &Node, b: &Node, ignore_enabled: bool) -> bool {
    a.id == b.id
        && a.role == b.role
        && a.label == b.label
        && a.value == b.value
        && a.description == b.description
        && state_eq(&a.state, &b.state, ignore_enabled)
        && a.actions == b.actions
        && a.origin == b.origin
        && a.source == b.source
}

fn walk<'a>(node: &'a Node, order: &mut Vec<&'a str>, map: &mut HashMap<&'a str, &'a Node>) {
    let id = node.id.as_str();
    order.push(id);
    map.insert(id, node);
    for child in &node.children {
        walk(child, order, map);
    }
}

fn index(tree: &SemanticTree) -> (Vec<&str>, HashMap<&str, &Node>) {
    let mut order = Vec::new();
    let mut map = HashMap::new();
    walk(&tree.root, &mut order, &mut map);
    (order, map)
}

fn collect_changed(
    node: &Node,
    candidates: &HashSet<&str>,
    before: &HashMap<&str, &Node>,
    ancestor_candidate: bool,
    changed: &mut Vec<String>,
) {
    let id = node.id.as_str();
    let candidate = candidates.contains(id);
    if candidate {
        let old = before
            .get(id)
            .copied()
            .expect("changed candidate exists in before tree");
        // Only changed nodes need the normalized comparison; most nodes are unchanged.
        let only_enabled_changed = same_node(old, node, true);
        if !(only_enabled_changed && ancestor_candidate) {
            changed.push(id.to_string());
        }
    }
    // The candidate set contains every changed node, even ones collapsed above, matching
    // the historical inheritance rule for deeper descendants.
    let next_ancestor = ancestor_candidate || candidate;
    for child in &node.children {
        collect_changed(child, candidates, before, next_ancestor, changed);
    }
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
    let mut changed_candidates: HashSet<&str> = HashSet::new();
    for id in &after_order {
        match before_map.get(id) {
            None => added.push((*id).to_string()),
            Some(old) => {
                if !same_node(old, after_map[id], false) {
                    changed_candidates.insert(id);
                }
            }
        }
    }
    let mut changed = Vec::new();
    collect_changed(
        &after.root,
        &changed_candidates,
        &before_map,
        false,
        &mut changed,
    );

    let mut removed = Vec::new();
    for id in &before_order {
        if !after_map.contains_key(id) {
            removed.push((*id).to_string());
        }
    }

    json!({ "added": added, "removed": removed, "changed": changed })
}

/// Tree-owned keys that application domain deltas may never replace.
const TREE_DELTA_KEYS: [&str; 3] = ["added", "removed", "changed"];

fn is_tree_delta_key(key: &str) -> bool {
    TREE_DELTA_KEYS.contains(&key)
}

/// Merges two values for the same domain-delta key: arrays append in order, every other
/// value (objects, scalars, mixed types) is replaced by the later value.
fn merge_domain_value(existing: Option<Value>, incoming: Value) -> Value {
    match (existing, incoming) {
        (Some(Value::Array(mut left)), Value::Array(right)) => {
            left.extend(right);
            Value::Array(left)
        }
        (_, incoming) => incoming,
    }
}

/// Merges an application-provided domain delta (e.g. `rows_added`) into the generic tree delta.
///
/// The tree delta owns `added`, `removed` and `changed`; those keys in `extra` are ignored so
/// application deltas can never overwrite semantic-tree changes. Other keys append same-name
/// arrays and let later scalar/object values win.
pub fn merge_delta(mut tree_delta: Value, extra: Option<Value>) -> Value {
    if let (Some(map), Some(Value::Object(extra))) = (tree_delta.as_object_mut(), extra) {
        for (k, v) in extra {
            if is_tree_delta_key(&k) {
                continue;
            }
            let merged = merge_domain_value(map.remove(&k), v);
            map.insert(k, merged);
        }
    }
    tree_delta
}

/// Merges domain deltas from consecutive transitions in a signal chain.
///
/// Only object deltas participate: non-object deltas (including `null`) are ignored, and
/// `None` is returned when no delta is an object. Object keys merge with the same rules as
/// [`merge_delta`]: `added`, `removed` and `changed` are discarded, same-name arrays append
/// in hop order and all other same-name values are overwritten by the later hop.
pub fn merge_domain_deltas(base: Option<Value>, next: Option<Value>) -> Option<Value> {
    fn into_domain_object(value: Option<Value>) -> Option<Map<String, Value>> {
        match value {
            Some(Value::Object(mut map)) => {
                for key in TREE_DELTA_KEYS {
                    map.remove(key);
                }
                Some(map)
            }
            _ => None,
        }
    }
    let left = into_domain_object(base);
    let right = into_domain_object(next);
    match (left, right) {
        (None, None) => None,
        (Some(map), None) | (None, Some(map)) => Some(Value::Object(map)),
        (Some(mut left), Some(right)) => {
            for (k, v) in right {
                let merged = merge_domain_value(left.remove(&k), v);
                left.insert(k, merged);
            }
            Some(Value::Object(left))
        }
    }
}

/// Rough token estimate: serialized bytes / 4, rounded up.
pub fn estimate_tokens(value: &Value) -> usize {
    struct Counter(usize);

    impl Write for Counter {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            self.0 += buf.len();
            Ok(buf.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    let mut counter = Counter(0);
    let bytes = if serde_json::to_writer(&mut counter, value).is_ok() {
        counter.0
    } else {
        0
    };
    bytes.div_ceil(4)
}

/// Short deterministic hash of the logical state.
pub fn hash_state(state: &Value) -> String {
    struct HashWriter<'a>(&'a mut Sha256);

    impl Write for HashWriter<'_> {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            self.0.update(buf);
            Ok(buf.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    let mut hasher = Sha256::new();
    if serde_json::to_writer(HashWriter(&mut hasher), state).is_err() {
        hasher = Sha256::new();
    }
    let digest = hasher.finalize();
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(16);
    for b in &digest[..8] {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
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

#[cfg(test)]
mod tests {
    use super::{merge_delta, merge_domain_deltas};
    use serde_json::{json, Value};

    #[test]
    fn merge_domain_deltas_ignores_non_objects_and_keeps_object_deltas() {
        assert_eq!(merge_domain_deltas(None, None), None);
        assert_eq!(merge_domain_deltas(Some(Value::Null), None), None);
        assert_eq!(
            merge_domain_deltas(Some(Value::Null), Some(json!(["not", "an", "object"]))),
            None
        );
        assert_eq!(
            merge_domain_deltas(Some(Value::Null), Some(json!({ "rows_added": ["a"] }))),
            Some(json!({ "rows_added": ["a"] }))
        );
        assert_eq!(
            merge_domain_deltas(Some(json!({ "rows_added": ["a"] })), Some(Value::Null)),
            Some(json!({ "rows_added": ["a"] }))
        );
        assert_eq!(
            merge_domain_deltas(
                Some(json!({ "rows_added": ["a"], "last_step": 1 })),
                Some(json!({ "rows_added": ["b"], "last_step": 2 })),
            ),
            Some(json!({ "rows_added": ["a", "b"], "last_step": 2 }))
        );
        // Tree-owned keys in either delta can never overwrite runtime diff keys.
        assert_eq!(
            merge_domain_deltas(
                Some(json!({ "added": ["hijack"], "rows_added": ["a"] })),
                Some(json!({
                    "changed": ["hijack"],
                    "removed": ["hijack"],
                    "rows_added": ["b"]
                })),
            ),
            Some(json!({ "rows_added": ["a", "b"] }))
        );
    }

    #[test]
    fn merge_delta_preserves_tree_keys_and_merges_domain_arrays() {
        let tree = json!({ "added": ["n"], "removed": [], "changed": ["c"] });
        let extra = json!({
            "added": ["hijack"],
            "removed": ["hijack"],
            "changed": ["hijack"],
            "rows_added": ["r1"],
            "count": 3
        });
        assert_eq!(
            merge_delta(tree, Some(extra)),
            json!({
                "added": ["n"],
                "removed": [],
                "changed": ["c"],
                "rows_added": ["r1"],
                "count": 3
            })
        );
    }
}
