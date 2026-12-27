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

struct NodeInfo<'a> {
    node: &'a Node,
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
            node,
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
                if !same_node(old.node, after_map[id].node, false) {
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
        // Only changed nodes need the normalized comparison; most nodes are unchanged.
        let only_enabled_changed = same_node(old.node, new.node, true);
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
/// Object keys merge with the same rules as [`merge_delta`]: `added`, `removed` and `changed`
/// are discarded, same-name arrays append in hop order and all other same-name values are
/// overwritten by the later hop. Non-object deltas are ignored in favor of object deltas.
pub fn merge_domain_deltas(base: Option<Value>, next: Option<Value>) -> Option<Value> {
    match (base, next) {
        (base, None) => base,
        (None, Some(next)) => Some(next),
        (Some(base), Some(next)) => match (base, next) {
            (Value::Object(mut left), Value::Object(right)) => {
                for (k, v) in right {
                    if is_tree_delta_key(&k) {
                        continue;
                    }
                    let merged = merge_domain_value(left.remove(&k), v);
                    left.insert(k, merged);
                }
                Some(Value::Object(left))
            }
            (Value::Object(left), _) => Some(Value::Object(left)),
            (other, _) => Some(other),
        },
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
