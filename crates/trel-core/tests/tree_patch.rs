use std::collections::HashSet;
use trel_core::*;

fn text(id: &str, label: &str) -> Node {
    Node::new(id, Role::Text, label).origin(Origin::app_data("test"))
}

fn tree(children: Vec<Node>) -> SemanticTree {
    SemanticTree::new(Node::new("root", Role::Window, "Root").children(children))
}

fn temp_state(mut state: NodeState) -> NodeState {
    state.hovered = true;
    state.pressed = true;
    state
}

#[test]
fn diff_patch_updates_fields_and_state_without_touching_unchanged_subtrees() {
    let before = tree(vec![
        text("a", "A").value("1"),
        Node::new("b", Role::Button, "B")
            .action(Action::Click)
            .child(text("b/child", "Child")),
        Node::new("c", Role::Checkbox, "C").checked(false),
    ]);
    let mut next = before.clone();
    let a = next.root.children[0]
        .clone()
        .value("2")
        .description("changed")
        .source("spec:a");
    let b = next.root.children[1]
        .clone()
        .child(text("b/extra", "Extra"));
    let c = next.root.children[2].clone().checked(true).hovered(true);
    next.root.children = vec![a, b, c];

    let patch = before.diff_patch(&next);
    assert_eq!(patch.root, "root");
    // Only the touched nodes appear in the patch; unchanged `b/child` and root do not.
    let mut touched = HashSet::new();
    for op in &patch.ops {
        match op {
            NodePatch::UpdateFields { target, .. } | NodePatch::UpdateState { target, .. } => {
                touched.insert(target.id.clone());
            }
            NodePatch::Insert { parent, .. } => {
                touched.insert(parent.id.clone());
            }
            other => panic!("unexpected op for update-only patch: {other:?}"),
        }
    }
    assert!(touched.contains("a"));
    assert!(touched.contains("c"));
    assert!(touched.contains("b"));
    assert!(!touched.contains("b/child"));
    assert!(!touched.contains("root"));

    let mut applied = before.clone();
    applied.apply_patch(&patch).unwrap();
    assert_eq!(applied, next);
    assert_eq!(before.apply_patch_to(&patch).unwrap(), next);
    // Applying the same patch again fails atomically because the target changed.
    let stale = applied.apply_patch_to(&patch).unwrap_err();
    assert!(matches!(
        stale.kind(),
        PatchErrorKind::NodeMismatch | PatchErrorKind::MissingNode | PatchErrorKind::DuplicateId
    ));
    assert_eq!(applied, next, "failed patch must leave the tree unchanged");

    // Re-diffing identical trees yields an empty patch.
    let empty = next.diff_patch(&next);
    assert!(empty.is_empty());
    assert_eq!(next.apply_patch_to(&empty).unwrap(), next);
}

#[test]
fn diff_patch_handles_insert_remove_reorder_moves_and_transient_state() {
    let before = tree(vec![
        Node::new("a", Role::Stack, "A").children(vec![text("a1", "A1"), text("a2", "A2")]),
        Node::new("b", Role::Stack, "B").children(vec![
            text("b1", "B1"),
            Node::new("b2", Role::Checkbox, "B2").checked(false),
        ]),
        text("c", "C"),
        Node::new("gone", Role::Stack, "Gone").child(text("gone/child", "Gone child")),
    ]);
    let mut next = tree(vec![
        text("c", "C").hovered(true),
        Node::new("b", Role::Stack, "B").children(vec![
            Node::new("b2", Role::Checkbox, "B2").checked(true),
            text("b1", "B1"),
            text("a1", "A1 moved"),
        ]),
        Node::new("a", Role::Stack, "A").children(vec![text("a2", "A2"), text("a3", "A3")]),
        Node::new("new", Role::Card, "New").child(text("new/child", "New child")),
    ]);
    next.root.children[1].children[0].state =
        temp_state(next.root.children[1].children[0].state.clone());

    let patch = before.diff_patch(&next);
    let json = serde_json::to_string(&patch).unwrap();
    let decoded: TreePatch = serde_json::from_str(&json).unwrap();
    assert_eq!(decoded, patch);
    assert_eq!(
        before.diff_patch(&next),
        patch,
        "diff must be deterministic"
    );

    let mut applied = before.clone();
    applied.apply_patch(&decoded).unwrap();
    assert_eq!(applied, next);
    assert_eq!(before.apply_patch_to(&patch).unwrap(), next);
    assert!(applied.find("gone").is_none());
    assert!(applied.find("gone/child").is_none());
    assert!(applied.find("a1").is_some());

    // Reversing the patch also round-trips.
    let reverse = next.diff_patch(&before);
    let mut reversed = next.clone();
    reversed.apply_patch(&reverse).unwrap();
    assert_eq!(reversed, before);
}

#[test]
fn diff_patch_replaces_root_when_root_id_changes() {
    let before = tree(vec![text("a", "A")]);
    let after = SemanticTree::new(Node::new("other", Role::Window, "Other").child(text("a", "A2")));
    let patch = before.diff_patch(&after);
    assert_eq!(
        patch.ops.len(),
        1,
        "root id change uses one root Replace op"
    );
    assert!(matches!(patch.ops[0], NodePatch::Replace { .. }));
    assert_eq!(before.apply_patch_to(&patch).unwrap(), after);
}

#[test]
fn manual_operations_cover_replace_set_children_reorder_and_moves() {
    let base = tree(vec![
        Node::new("a", Role::Stack, "A").child(text("a1", "A1")),
        Node::new("b", Role::Stack, "B"),
        Node::new("c", Role::Stack, "C").child(text("c1", "C1")),
    ]);
    let root = NodeLocation::root("root");

    // UpdateFields preserves state/children/id.
    let fields = NodeFields::from_node(&Node::new("b", Role::Button, "B2").value("v"));
    let mut tree1 = base.clone();
    tree1
        .apply_patch(&TreePatch {
            root: "root".into(),
            ops: vec![NodePatch::UpdateFields {
                target: NodeLocation::new(vec![1], "b"),
                fields,
            }],
        })
        .unwrap();
    assert_eq!(tree1.root.children[1].id, "b");
    assert_eq!(tree1.root.children[1].role, Role::Button);
    assert_eq!(tree1.root.children[1].children.len(), 0);

    // SetChildren replaces the full child list.
    let mut tree2 = base.clone();
    tree2
        .apply_patch(&TreePatch {
            root: "root".into(),
            ops: vec![NodePatch::SetChildren {
                target: NodeLocation::new(vec![0], "a"),
                children: vec![text("a2", "A2"), text("a1", "A1")],
            }],
        })
        .unwrap();
    let ids: Vec<&str> = tree2.root.children[0]
        .children
        .iter()
        .map(|n| n.id.as_str())
        .collect();
    assert_eq!(ids, vec!["a2", "a1"]);

    // Reorder reorders children by id.
    let mut tree3 = base.clone();
    tree3
        .apply_patch(&TreePatch {
            root: "root".into(),
            ops: vec![NodePatch::Reorder {
                target: NodeLocation::new(vec![0], "a"),
                order: vec!["a1".into()],
            }],
        })
        .unwrap();
    assert_eq!(tree3, base);

    // Replace swaps the node at a path including its subtree.
    let replacement = Node::new("c_renamed", Role::Card, "C2").child(text("c2", "C2"));
    let mut tree4 = base.clone();
    tree4
        .apply_patch(&TreePatch {
            root: "root".into(),
            ops: vec![NodePatch::Replace {
                target: NodeLocation::new(vec![2], "c"),
                node: replacement.clone(),
            }],
        })
        .unwrap();
    assert_eq!(tree4.root.children[2], replacement);

    // Move within the same parent: [a, b, c] -> [b, c, a].
    let mut moved_same = base.clone();
    moved_same
        .apply_patch(&TreePatch {
            root: "root".into(),
            ops: vec![NodePatch::Move {
                target: NodeLocation::new(vec![0], "a"),
                destination: root.clone(),
                index: 2,
            }],
        })
        .unwrap();
    let ids: Vec<&str> = moved_same
        .root
        .children
        .iter()
        .map(|n| n.id.as_str())
        .collect();
    assert_eq!(ids, vec!["b", "c", "a"]);

    // Cross-parent move to a destination after the source path shifts after removal.
    let mut moved_cross = base.clone();
    moved_cross
        .apply_patch(&TreePatch {
            root: "root".into(),
            ops: vec![NodePatch::Move {
                target: NodeLocation::new(vec![0], "a"),
                destination: NodeLocation::new(vec![2], "c"),
                index: 1,
            }],
        })
        .unwrap();
    let ids: Vec<&str> = moved_cross
        .root
        .children
        .iter()
        .map(|n| n.id.as_str())
        .collect();
    assert_eq!(ids, vec!["b", "c"]);
    assert_eq!(moved_cross.root.children[1].children[1].id, "a");
    assert_eq!(
        moved_cross.root.children[1].children[1].children[0].id,
        "a1"
    );
}

#[test]
fn patch_failures_are_atomic_and_structured() {
    let base = tree(vec![
        Node::new("a", Role::Stack, "A").child(text("a1", "A1")),
        Node::new("b", Role::Stack, "B").child(text("b1", "B1")),
    ]);
    let hovered_state = NodeState {
        hovered: true,
        ..Default::default()
    };
    let valid_state = NodePatch::UpdateState {
        target: NodeLocation::new(vec![0], "a"),
        state: hovered_state,
    };

    let cases: Vec<(TreePatch, PatchErrorKind)> = vec![
        // Update-only: second op fails, first must not be applied.
        (
            TreePatch {
                root: "root".into(),
                ops: vec![
                    valid_state.clone(),
                    NodePatch::UpdateState {
                        target: NodeLocation::new(vec![9], "missing"),
                        state: NodeState::default(),
                    },
                ],
            },
            PatchErrorKind::MissingNode,
        ),
        (
            TreePatch {
                root: "root".into(),
                ops: vec![NodePatch::UpdateState {
                    target: NodeLocation::new(vec![0], "wrong-id"),
                    state: NodeState::default(),
                }],
            },
            PatchErrorKind::NodeMismatch,
        ),
        (
            TreePatch {
                root: "root".into(),
                ops: vec![NodePatch::Insert {
                    parent: NodeLocation::root("root"),
                    index: 99,
                    node: text("x", "X"),
                }],
            },
            PatchErrorKind::IndexOutOfRange,
        ),
        (
            TreePatch {
                root: "root".into(),
                ops: vec![NodePatch::Insert {
                    parent: NodeLocation::root("root"),
                    index: 0,
                    node: text("a1", "Duplicate"),
                }],
            },
            PatchErrorKind::DuplicateId,
        ),
        (
            TreePatch {
                root: "root".into(),
                ops: vec![NodePatch::Insert {
                    parent: NodeLocation::root("root"),
                    index: 0,
                    node: Node::new("dup", Role::Stack, "Dup").child(text("dup", "again")),
                }],
            },
            PatchErrorKind::DuplicateId,
        ),
        (
            TreePatch {
                root: "root".into(),
                ops: vec![NodePatch::Remove {
                    parent: NodeLocation::root("root"),
                    index: 0,
                    id: "b".into(),
                }],
            },
            PatchErrorKind::NodeMismatch,
        ),
        (
            TreePatch {
                root: "root".into(),
                ops: vec![NodePatch::Remove {
                    parent: NodeLocation::root("root"),
                    index: 5,
                    id: "a".into(),
                }],
            },
            PatchErrorKind::IndexOutOfRange,
        ),
        (
            TreePatch {
                root: "root".into(),
                ops: vec![NodePatch::Replace {
                    target: NodeLocation::new(vec![0], "a"),
                    node: text("b1", "Collides"),
                }],
            },
            PatchErrorKind::DuplicateId,
        ),
        (
            TreePatch {
                root: "root".into(),
                ops: vec![NodePatch::SetChildren {
                    target: NodeLocation::root("root"),
                    children: vec![text("same", "One"), text("same", "Two")],
                }],
            },
            PatchErrorKind::DuplicateId,
        ),
        (
            TreePatch {
                root: "root".into(),
                ops: vec![NodePatch::Reorder {
                    target: NodeLocation::new(vec![0], "a"),
                    order: vec!["a1".into(), "a1".into()],
                }],
            },
            PatchErrorKind::InvalidOrder,
        ),
        (
            TreePatch {
                root: "root".into(),
                ops: vec![NodePatch::Reorder {
                    target: NodeLocation::root("root"),
                    order: vec!["a".into(), "a".into()],
                }],
            },
            PatchErrorKind::InvalidOrder,
        ),
        (
            TreePatch {
                root: "root".into(),
                ops: vec![NodePatch::Move {
                    target: NodeLocation::new(vec![0], "a"),
                    destination: NodeLocation::new(vec![0, 0], "a1"),
                    index: 0,
                }],
            },
            PatchErrorKind::Cycle,
        ),
        (
            TreePatch {
                root: "root".into(),
                ops: vec![NodePatch::Move {
                    target: NodeLocation::root("root"),
                    destination: NodeLocation::root("root"),
                    index: 0,
                }],
            },
            PatchErrorKind::Malformed,
        ),
        (
            TreePatch {
                root: "root".into(),
                ops: vec![NodePatch::Move {
                    target: NodeLocation::new(vec![0], "a"),
                    destination: NodeLocation::root("root"),
                    index: 9,
                }],
            },
            PatchErrorKind::IndexOutOfRange,
        ),
        // Structural patch: a valid op before the failure must be rolled back.
        (
            TreePatch {
                root: "root".into(),
                ops: vec![
                    valid_state.clone(),
                    NodePatch::Remove {
                        parent: NodeLocation::root("root"),
                        index: 0,
                        id: "a".into(),
                    },
                    NodePatch::UpdateState {
                        target: NodeLocation::new(vec![0], "a"),
                        state: NodeState::default(),
                    },
                ],
            },
            PatchErrorKind::NodeMismatch,
        ),
        (
            TreePatch {
                root: "wrong-root".into(),
                ops: vec![valid_state.clone()],
            },
            PatchErrorKind::RootMismatch,
        ),
        (
            TreePatch {
                root: "root".into(),
                ops: vec![NodePatch::UpdateState {
                    target: NodeLocation::new(vec![0; MAX_PATCH_DEPTH + 1], "a"),
                    state: NodeState::default(),
                }],
            },
            PatchErrorKind::TooDeep,
        ),
    ];

    for (index, (patch, expected)) in cases.into_iter().enumerate() {
        let mut target = base.clone();
        let error = target.apply_patch(&patch).unwrap_err();
        assert_eq!(error.kind(), expected, "case {index}: {error} ({patch:?})");
        assert_eq!(target, base, "case {index} must not mutate the tree");
        assert_eq!(
            base.apply_patch_to(&patch).unwrap_err().kind(),
            expected,
            "case {index} apply_patch_to"
        );
    }
}

#[test]
fn patch_limits_bound_ops_nodes_and_depth() {
    let base = tree(vec![text("a", "A")]);

    // Operation count limit.
    let too_many = TreePatch {
        root: "root".into(),
        ops: vec![
            NodePatch::UpdateState {
                target: NodeLocation::new(vec![0], "a"),
                state: NodeState::default(),
            };
            MAX_PATCH_OPS + 1
        ],
    };
    let mut target = base.clone();
    assert_eq!(
        target.apply_patch(&too_many).unwrap_err().kind(),
        PatchErrorKind::TooManyOps
    );
    assert_eq!(target, base);

    // Payload node count limit.
    let mut children = Vec::with_capacity(MAX_PATCH_NODES + 1);
    for i in 0..=MAX_PATCH_NODES {
        children.push(Node::new(format!("n{i}"), Role::Text, "x"));
    }
    let huge = Node::new("huge", Role::Stack, "Huge").children(children);
    let over_budget = TreePatch {
        root: "root".into(),
        ops: vec![NodePatch::Insert {
            parent: NodeLocation::root("root"),
            index: 0,
            node: huge,
        }],
    };
    assert_eq!(
        target.apply_patch(&over_budget).unwrap_err().kind(),
        PatchErrorKind::PayloadTooLarge
    );
    assert_eq!(target, base);

    // Payload depth limit (deep chain built iteratively).
    let mut deep = text("deep-leaf", "Deep");
    for i in 0..MAX_PATCH_DEPTH {
        deep = Node::new(format!("deep-{i}"), Role::Stack, "Deep").child(deep);
    }
    let too_deep = TreePatch {
        root: "root".into(),
        ops: vec![NodePatch::Insert {
            parent: NodeLocation::root("root"),
            index: 0,
            node: deep,
        }],
    };
    assert_eq!(
        target.apply_patch(&too_deep).unwrap_err().kind(),
        PatchErrorKind::TooDeep
    );
    assert_eq!(target, base);
    // Failures serialized as structured JSON.
    let error_json = serde_json::to_value(target.apply_patch(&too_deep).unwrap_err()).unwrap();
    assert_eq!(error_json["kind"], "too_deep");
}

fn scale_tree(rows: usize, changed: Option<(usize, &str, bool)>) -> SemanticTree {
    let row_nodes: Vec<Node> = (0..rows)
        .map(|i| {
            let (title, done) = match changed {
                Some((index, title, done)) if index == i => (title.to_string(), done),
                _ => (format!("Row {i}"), i % 3 == 0),
            };
            Node::new(format!("row/{i}"), Role::Row, title.clone())
                .action(Action::Select)
                .selected(done)
                .origin(Origin::app_data("store:rows"))
                .children(vec![
                    Node::new(format!("row/{i}/title"), Role::Cell, title.clone())
                        .value(title)
                        .origin(Origin::app_data("store:rows")),
                    Node::new(format!("row/{i}/done"), Role::Checkbox, "Done")
                        .checked(done)
                        .origin(Origin::app_data("store:rows")),
                ])
        })
        .collect();
    SemanticTree::new(Node::new("app", Role::Window, "Scale").children(vec![
        Node::new("screen", Role::Screen, "Rows").children(vec![
            Node::new("table", Role::Table, "Rows").children(row_nodes),
        ]),
    ]))
}

#[test]
fn patch_updates_one_row_in_a_large_tree_with_a_tiny_patch() {
    let rows = 4000usize;
    let before = scale_tree(rows, None);
    let after = scale_tree(rows, Some((2000, "Renamed row 2000", true)));
    let node_count = before.flatten().len();
    assert!(node_count > 12_000);

    let patch = before.diff_patch(&after);
    assert_eq!(patch.root, "app");
    assert!(
        patch.ops.len() <= 4,
        "single-row update produced {} ops: {:?}",
        patch.ops.len(),
        patch.ops
    );
    assert!(patch.ops.iter().all(|op| matches!(
        op,
        NodePatch::UpdateFields { .. } | NodePatch::UpdateState { .. }
    )));
    let patch_bytes = serde_json::to_string(&patch).unwrap().len();
    let tree_bytes = serde_json::to_string(&before).unwrap().len();
    assert!(
        patch_bytes * 100 < tree_bytes,
        "patch should be tiny relative to the full tree: patch={patch_bytes} tree={tree_bytes}"
    );

    let mut applied = before.clone();
    applied.apply_patch(&patch).unwrap();
    assert_eq!(applied, after);
    assert_eq!(
        applied.find("row/2000/title").unwrap().value.as_deref(),
        Some("Renamed row 2000")
    );
    assert_eq!(
        applied.find("row/1999/title").unwrap().value.as_deref(),
        Some("Row 1999")
    );

    // Applying the tiny update patch repeatedly (alternating between two rows) stays
    // correct regardless of total tree size.
    let patch_back = after.diff_patch(&before);
    assert!(patch_back.ops.len() <= 4);
    for _ in 0..50 {
        applied.apply_patch(&patch_back).unwrap();
        assert_eq!(applied, before);
        applied.apply_patch(&patch).unwrap();
        assert_eq!(applied, after);
    }
}

#[test]
#[ignore = "run with --ignored --nocapture for patch scale timings"]
fn ignored_patch_scale_benchmark() {
    use std::time::Instant;
    let rows = 8_000usize;
    let before = scale_tree(rows, None);
    let after = scale_tree(rows, Some((4000, "Renamed", true)));
    let nodes = before.flatten().len();
    let t = Instant::now();
    let patch = before.diff_patch(&after);
    let diff_ms = t.elapsed().as_secs_f64() * 1000.0;
    let patch_bytes = serde_json::to_string(&patch).unwrap().len();
    let tree_bytes = serde_json::to_string(&before).unwrap().len();

    let patch_back = after.diff_patch(&before);
    let mut tree = before.clone();
    tree.apply_patch(&patch).unwrap();
    let iterations = 2000;
    let t = Instant::now();
    for i in 0..iterations {
        if i % 2 == 0 {
            tree.apply_patch(&patch_back).unwrap();
        } else {
            tree.apply_patch(&patch).unwrap();
        }
    }
    let apply_ms = t.elapsed().as_secs_f64() * 1000.0;
    let t = Instant::now();
    for _ in 0..iterations {
        std::hint::black_box(before.clone());
    }
    let clone_ms = t.elapsed().as_secs_f64() * 1000.0;
    println!(
        "patch scale: rows={rows} nodes={nodes} ops={} diff={diff_ms:.2}ms \
         patch_bytes={patch_bytes} tree_bytes={tree_bytes} \
         apply_total={apply_ms:.3}ms ({:.4}ms/op) full_clone_total={clone_ms:.2}ms",
        patch.ops.len(),
        apply_ms / iterations as f64
    );
    assert_eq!(tree, before);
}

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }

    fn below(&mut self, bound: usize) -> usize {
        if bound == 0 {
            0
        } else {
            (self.next() % bound as u64) as usize
        }
    }

    fn pick<'a, T>(&mut self, items: &'a [T]) -> Option<&'a T> {
        if items.is_empty() {
            None
        } else {
            Some(&items[self.below(items.len())])
        }
    }
}

fn collect_paths(node: &Node, prefix: &mut Vec<usize>, out: &mut Vec<Vec<usize>>) {
    out.push(prefix.clone());
    for (index, child) in node.children.iter().enumerate() {
        prefix.push(index);
        collect_paths(child, prefix, out);
        prefix.pop();
    }
}

fn node_at_mut_path<'a>(node: &'a mut Node, path: &[usize]) -> &'a mut Node {
    let mut current = node;
    for &index in path {
        current = &mut current.children[index];
    }
    current
}

fn random_tree(rng: &mut Rng, fresh: &mut usize, depth: usize) -> Node {
    let id = if depth == 0 {
        "fuzz-root".to_string()
    } else {
        *fresh += 1;
        format!("fuzz-{fresh}")
    };
    let mut node = Node::new(
        id,
        if depth == 0 {
            Role::Window
        } else {
            Role::Stack
        },
        format!("node-{fresh}"),
    );
    if depth < 3 {
        let count = rng.below(4);
        for _ in 0..count {
            node.children.push(random_tree(rng, fresh, depth + 1));
        }
    }
    node
}

fn mutate_randomly(tree: &mut SemanticTree, rng: &mut Rng, fresh: &mut usize) {
    let mut paths = Vec::new();
    collect_paths(&tree.root, &mut Vec::new(), &mut paths);
    match rng.below(5) {
        0 => {
            let path = rng.pick(&paths).unwrap().clone();
            let node = node_at_mut_path(&mut tree.root, &path);
            node.label = format!("label-{}", rng.next() % 1000);
            node.value = if node.value.is_some() {
                None
            } else {
                Some(format!("v{}", rng.next() % 100))
            };
            node.state.selected = !node.state.selected;
            if rng.next() % 2 == 0 {
                node.state.hovered = !node.state.hovered;
            }
        }
        1 => {
            let path = rng.pick(&paths).unwrap().clone();
            let parent = node_at_mut_path(&mut tree.root, &path);
            *fresh += 1;
            let child = Node::new(format!("fuzz-{fresh}"), Role::Text, "Inserted");
            let index = rng.below(parent.children.len() + 1);
            parent.children.insert(index, child);
        }
        2 => {
            let candidates: Vec<Vec<usize>> =
                paths.iter().filter(|p| !p.is_empty()).cloned().collect();
            if let Some(path) = rng.pick(&candidates).cloned() {
                let parent_path = path[..path.len() - 1].to_vec();
                let index = path[path.len() - 1];
                node_at_mut_path(&mut tree.root, &parent_path)
                    .children
                    .remove(index);
            }
        }
        3 => {
            let path = rng.pick(&paths).unwrap().clone();
            let node = node_at_mut_path(&mut tree.root, &path);
            let len = node.children.len();
            if len >= 2 {
                let a = rng.below(len);
                let b = rng.below(len);
                node.children.swap(a, b);
            }
        }
        _ => {
            let non_root: Vec<Vec<usize>> =
                paths.iter().filter(|p| !p.is_empty()).cloned().collect();
            let Some(source) = rng.pick(&non_root).cloned() else {
                return;
            };
            let destinations: Vec<Vec<usize>> = paths
                .iter()
                .filter(|d| !d.starts_with(&source))
                .cloned()
                .collect();
            let Some(destination) = rng.pick(&destinations).cloned() else {
                return;
            };
            let source_parent = source[..source.len() - 1].to_vec();
            let source_index = source[source.len() - 1];
            let moved = node_at_mut_path(&mut tree.root, &source_parent)
                .children
                .remove(source_index);
            let mut destination = destination;
            if destination.len() > source_parent.len()
                && destination.starts_with(&source_parent)
                && destination[source_parent.len()] > source_index
            {
                destination[source_parent.len()] -= 1;
            }
            let parent = node_at_mut_path(&mut tree.root, &destination);
            let index = rng.below(parent.children.len() + 1);
            parent.children.insert(index, moved);
        }
    }
}

#[test]
fn randomized_tree_mutations_round_trip_through_diff_patch() {
    let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
    let mut fresh = 0usize;
    for iteration in 0..80 {
        let before = SemanticTree::new(random_tree(&mut rng, &mut fresh, 0));
        let mut after = before.clone();
        for _ in 0..rng.below(6) {
            mutate_randomly(&mut after, &mut rng, &mut fresh);
        }
        if before == after {
            continue;
        }
        let patch = before.diff_patch(&after);
        assert_eq!(
            patch,
            before.diff_patch(&after),
            "deterministic at {iteration}"
        );
        let roundtrip = before.apply_patch_to(&patch).unwrap_or_else(|error| {
            panic!(
                "iteration {iteration}: {error} patch={patch:?} before={before:?} after={after:?}"
            )
        });
        assert_eq!(roundtrip, after, "iteration {iteration}");
        let reverse = after.diff_patch(&before);
        assert_eq!(after.apply_patch_to(&reverse).unwrap(), before);
    }
}
