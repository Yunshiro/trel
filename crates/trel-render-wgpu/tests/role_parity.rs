//! 94-role parity closure: schema/style validation, bounded layout, scene
//! anatomy markers and sheet coverage for every `Role::ALL` entry.

use std::collections::{BTreeMap, BTreeSet, HashSet};

use trel_core::{schema, validate_tree_props, Dimension, Node, Role, SemanticTree, StateField};
use trel_render_wgpu::overlay::is_overlay_role;
use trel_render_wgpu::role_matrix::{
    all_role_parity, role_matrix_complete, role_parity, RoleStatus, RoleWave,
};
use trel_render_wgpu::scene::Scene;
use trel_render_wgpu::snapshot::{role_sample_tree, role_sheets};
use trel_render_wgpu::{
    ColorScheme, InputEvent, Key, LayoutEngine, LayoutResult, Modifiers, NativeRenderer,
    PointerButton, Rect, SceneBuilder, SceneCommand, Size, TextEngine, WgpuTheme,
};

fn layout_and_scene(tree: &SemanticTree, theme: &WgpuTheme, size: Size) -> (LayoutResult, Scene) {
    let mut text = TextEngine::new();
    let mut engine = LayoutEngine::new();
    let layout = engine.layout(tree, theme, &mut text, size);
    let scene = SceneBuilder::build(tree, &layout, theme, &mut text, 1.0);
    (layout, scene)
}

fn command_rect(command: &SceneCommand) -> Rect {
    match command {
        SceneCommand::Rect(cmd) => cmd.rect,
        SceneCommand::Gradient(cmd) => cmd.rect,
        SceneCommand::Image(cmd) => cmd.rect,
        SceneCommand::Text(cmd) => cmd.rect,
        SceneCommand::Path(cmd) => cmd.rect,
    }
}

fn rect_inside(rect: Rect, outer: Rect, tolerance: f32) -> bool {
    rect.x >= outer.x - tolerance
        && rect.y >= outer.y - tolerance
        && rect.right() <= outer.right() + tolerance
        && rect.bottom() <= outer.bottom() + tolerance
}

fn texts_in(scene: &Scene, area: Rect) -> Vec<String> {
    scene
        .commands
        .iter()
        .filter_map(|command| match command {
            SceneCommand::Text(text) => Some((text.rect, text.text.clone())),
            _ => None,
        })
        .filter(|(rect, _)| *rect == area || rect_inside(*rect, area, 2.0))
        .map(|(_, text)| text)
        .collect()
}

fn images_in(scene: &Scene, area: Rect) -> usize {
    scene
        .commands
        .iter()
        .filter(|command| match command {
            SceneCommand::Image(image) => {
                rect_inside(image.rect, area, 1.0) || area.contains(image.rect.center())
            }
            _ => false,
        })
        .count()
}

fn scene_for(role: Role) -> (LayoutResult, Scene) {
    let tree = role_sample_tree(role);
    layout_and_scene(&tree, &WgpuTheme::light(), Size::new(900.0, 700.0))
}

#[test]
fn role_samples_validate_strict_props_and_styles() {
    for role in Role::ALL {
        let tree = role_sample_tree(role);
        let issues = validate_tree_props(&tree);
        assert!(
            issues.is_empty(),
            "{} sample tree failed strict prop validation: {:?}",
            role.as_str(),
            issues
        );
        for theme in [WgpuTheme::light(), WgpuTheme::dark()] {
            let style_issues = trel_theme::validate_tree_style(&tree, &theme.source);
            assert!(
                style_issues.is_empty(),
                "{} sample tree failed style validation: {:?}",
                role.as_str(),
                style_issues
            );
        }
    }
}

#[test]
fn role_sample_trees_layout_and_build_scenes_for_all_roles() {
    let mut rendered = 0usize;
    let mut text = TextEngine::new();
    let mut engine = LayoutEngine::new();
    for role in Role::ALL {
        let tree = role_sample_tree(role);
        let node_count = tree.flatten().len();
        for theme in [WgpuTheme::light(), WgpuTheme::dark()] {
            for size in [Size::new(900.0, 700.0), Size::new(360.0, 700.0)] {
                let layout = engine.layout(&tree, &theme, &mut text, size);
                let scene = SceneBuilder::build(&tree, &layout, &theme, &mut text, 1.0);
                assert_eq!(layout.viewport, size);
                assert_eq!(
                    layout.order.len(),
                    node_count,
                    "{} layout order dropped nodes",
                    role.as_str()
                );
                for (node, _) in tree.flatten() {
                    let layout_box = layout.boxes.get(&node.id).unwrap_or_else(|| {
                        panic!("{} layout missing box for {}", role.as_str(), node.id)
                    });
                    let rect = layout_box.rect;
                    assert!(
                        rect.x.is_finite()
                            && rect.y.is_finite()
                            && rect.width.is_finite()
                            && rect.height.is_finite()
                            && rect.x >= -0.01
                            && rect.y >= -0.01
                            && rect.width >= 0.0
                            && rect.height >= 0.0,
                        "{} node {} has invalid layout rect {:?}",
                        role.as_str(),
                        node.id,
                        rect
                    );
                }
                let sample = layout
                    .boxes
                    .get("sample")
                    .unwrap_or_else(|| panic!("{} layout missing sample node", role.as_str()));
                assert!(
                    sample.rect.width > 0.0 && sample.rect.height > 0.0,
                    "{} sample has empty layout rect {:?}",
                    role.as_str(),
                    sample.rect
                );
                if is_overlay_role(role) {
                    let entries = trel_render_wgpu::overlay_entries(&tree);
                    assert!(
                        entries.iter().any(|entry| entry.node_id == "sample"),
                        "{} overlay sample missing from overlay entries",
                        role.as_str()
                    );
                    if !matches!(role, Role::LoadingOverlay) {
                        assert!(
                            rect_inside(
                                sample.rect,
                                Rect::new(0.0, 0.0, size.width, size.height),
                                0.5
                            ),
                            "{} overlay sample escaped viewport: {:?}",
                            role.as_str(),
                            sample.rect
                        );
                    }
                }
                assert!(
                    !scene.commands.is_empty(),
                    "{} produced an empty scene",
                    role.as_str()
                );
                assert_eq!(scene.size, size);
                for command in &scene.commands {
                    let rect = command_rect(command);
                    assert!(
                        rect.x.is_finite()
                            && rect.y.is_finite()
                            && rect.width.is_finite()
                            && rect.height.is_finite(),
                        "{} emitted non-finite command rect {:?}",
                        role.as_str(),
                        rect
                    );
                }
                rendered += 1;
            }
        }
    }
    assert_eq!(rendered, Role::ALL.len() * 4);
}

#[test]
fn role_parity_matrix_matches_all_wave_accounting() {
    assert!(role_matrix_complete());
    assert_eq!(Role::ALL.len(), 94);
    let rows = all_role_parity();
    assert_eq!(rows.len(), 94);
    let mut counts: std::collections::BTreeMap<RoleWave, usize> = Default::default();
    for (row, role) in rows.iter().zip(Role::ALL.iter()) {
        assert_eq!(row.role, *role);
        assert_eq!(role_parity(*role), *row);
        assert!(row.dedicated_visual);
        assert!(!row.notes.is_empty());
        *counts.entry(row.wave).or_default() += 1;
    }
    assert_eq!(counts.get(&RoleWave::Core), Some(&49));
    assert_eq!(counts.get(&RoleWave::Overlay), Some(&12));
    assert_eq!(counts.get(&RoleWave::Form), Some(&13));
    assert_eq!(counts.get(&RoleWave::Data), Some(&16));
    assert_eq!(counts.get(&RoleWave::Placeholder), Some(&4));

    let placeholders: Vec<Role> = rows
        .iter()
        .filter(|row| row.status == RoleStatus::Placeholder)
        .map(|row| row.role)
        .collect();
    assert_eq!(
        placeholders,
        vec![Role::Map, Role::WebView, Role::Video, Role::Canvas]
    );
    for placeholder in &placeholders {
        let row = role_parity(*placeholder);
        assert!(row.safe_placeholder);
        assert!(!row.interactive);
    }
    assert_eq!(role_parity(Role::Row).wave, RoleWave::Core);
    assert!(role_parity(Role::Row).table_row_mode);
    assert!(role_parity(Role::Table).table_row_mode);
    assert!(role_parity(Role::ColumnHeader).table_row_mode);
}

#[test]
fn role_scene_markers_cover_dedicated_visuals() {
    let (layout, scene) = scene_for(Role::Calendar);
    let rect = layout.boxes["sample"].rect;
    let texts = texts_in(&scene, rect);
    assert!(texts.iter().any(|text| text == "January 2027"), "{texts:?}");
    assert!(texts.iter().any(|text| text == "Mo"), "{texts:?}");
    assert!(texts.iter().any(|text| text == "15"), "{texts:?}");
    assert!(images_in(&scene, rect) >= 2, "calendar chevrons");
    let cells = scene
        .commands
        .iter()
        .filter(|command| match command {
            SceneCommand::Rect(cmd) => {
                rect_inside(cmd.rect, rect, 1.0) && cmd.rect.width < rect.width / 3.0
            }
            _ => false,
        })
        .count();
    assert!(cells >= 1, "calendar selected day rect: {cells}");

    let (layout, scene) = scene_for(Role::Rating);
    let rect = layout.boxes["sample"].rect;
    assert_eq!(images_in(&scene, rect), 5, "rating stars");

    let (layout, scene) = scene_for(Role::OtpInput);
    let rect = layout.boxes["sample"].rect;
    let boxes = scene
        .commands
        .iter()
        .filter(|command| match command {
            SceneCommand::Rect(cmd) => {
                cmd.border.is_some()
                    && rect_inside(cmd.rect, rect, 1.0)
                    && cmd.rect.width < rect.width / 3.0
            }
            _ => false,
        })
        .count();
    assert_eq!(boxes, 0, "otp uses one native-style input");
    let texts = texts_in(&scene, rect);
    assert!(texts.iter().any(|text| text == "123456"), "{texts:?}");

    let (layout, scene) = scene_for(Role::TagInput);
    let rect = layout.boxes["sample"].rect;
    let texts = texts_in(&scene, rect);
    for tag in ["alpha", "beta", "gamma"] {
        assert!(texts.iter().any(|text| text == tag), "{texts:?}");
    }
    assert!(images_in(&scene, rect) >= 3, "tag remove icons");

    let (layout, scene) = scene_for(Role::MultiSelect);
    let rect = layout.boxes["sample"].rect;
    let texts = texts_in(&scene, rect);
    assert!(texts.iter().any(|text| text == "Alpha"), "{texts:?}");
    assert!(texts.iter().any(|text| text == "Beta"), "{texts:?}");
    assert!(images_in(&scene, rect) >= 1, "multi-select chevron");
    let chips = scene
        .commands
        .iter()
        .filter(|command| match command {
            SceneCommand::Rect(cmd) => {
                cmd.fill.is_some() && rect_inside(cmd.rect, rect, 1.0) && cmd.rect.height <= 22.0
            }
            _ => false,
        })
        .count();
    assert!(chips >= 2, "multi-select chips: {chips}");

    let (layout, scene) = scene_for(Role::MaskedInput);
    let rect = layout.boxes["sample"].rect;
    assert!(
        texts_in(&scene, rect)
            .iter()
            .any(|text| text == "123-45-6789"),
        "masked input formatting"
    );

    let (layout, scene) = scene_for(Role::Slider);
    let rect = layout.boxes["sample"].rect;
    assert!(scene.commands.iter().any(|command| match command {
        SceneCommand::Rect(cmd) => {
            cmd.border.is_some()
                && (cmd.rect.width - 16.0).abs() < 0.5
                && (cmd.rect.height - 16.0).abs() < 0.5
                && rect_inside(cmd.rect, rect, 12.0)
        }
        _ => false,
    }));

    let (layout, scene) = scene_for(Role::Progress);
    let rect = layout.boxes["sample"].rect;
    assert!(scene.commands.iter().any(|command| match command {
        SceneCommand::Rect(cmd) => {
            cmd.fill.is_some()
                && rect_inside(cmd.rect, rect, 1.0)
                && (cmd.rect.width - rect.width * 0.72).abs() < 1.0
        }
        _ => false,
    }));

    let (layout, scene) = scene_for(Role::Chart);
    let rect = layout.boxes["sample"].rect;
    let texts = texts_in(&scene, rect);
    assert!(texts.iter().any(|text| text == "Activity"), "{texts:?}");
    assert!(texts.iter().any(|text| text == "Mon"), "{texts:?}");
    let bars = scene
        .commands
        .iter()
        .filter(|command| match command {
            SceneCommand::Rect(cmd) => {
                cmd.fill.is_some()
                    && rect_inside(cmd.rect, rect, 1.0)
                    && cmd.rect.height > 4.0
                    && cmd.rect.width > 4.0
                    && cmd.rect.width < 80.0
            }
            _ => false,
        })
        .count();
    assert!(bars >= 6, "chart bars: {bars}");

    let (layout, scene) = scene_for(Role::Heatmap);
    let rect = layout.boxes["sample"].rect;
    let cells = scene
        .commands
        .iter()
        .filter(|command| match command {
            SceneCommand::Rect(cmd) => {
                cmd.fill.is_some()
                    && rect_inside(cmd.rect, rect, 1.0)
                    && cmd.rect.width < rect.width - 10.0
                    && cmd.rect.height < rect.height / 2.0
            }
            _ => false,
        })
        .count();
    assert_eq!(cells, 12, "heatmap cells");

    let (layout, scene) = scene_for(Role::CodeViewer);
    let rect = layout.boxes["sample"].rect;
    let texts = texts_in(&scene, rect);
    for number in ["1", "2", "3"] {
        assert!(texts.iter().any(|text| text == number), "{texts:?}");
    }
    assert!(texts.iter().any(|text| text.contains("fn")), "{texts:?}");
    let colors: BTreeSet<[u8; 4]> = scene
        .commands
        .iter()
        .filter_map(|command| match command {
            SceneCommand::Text(text) if rect_inside(text.rect, rect, 2.0) => {
                Some(text.style.color.to_rgba8())
            }
            _ => None,
        })
        .collect();
    assert!(colors.len() >= 3, "code viewer syntax colors: {colors:?}");

    let (layout, scene) = scene_for(Role::RichText);
    let rect = layout.boxes["sample"].rect;
    let texts = texts_in(&scene, rect);
    assert!(
        texts.iter().any(|text| text == "Release notes"),
        "{texts:?}"
    );
    assert!(texts.iter().any(|text| text == "•"), "{texts:?}");
    assert!(
        texts.iter().any(|text| text == "cargo") && texts.iter().any(|text| text == "check"),
        "{texts:?}"
    );
    let heading_size = scene
        .commands
        .iter()
        .find_map(|command| match command {
            SceneCommand::Text(text) if text.text == "Release notes" => Some(text.style.size),
            _ => None,
        })
        .expect("rich heading");
    let body_size = scene
        .commands
        .iter()
        .find_map(|command| match command {
            SceneCommand::Text(text) if text.text.contains("Native") => Some(text.style.size),
            _ => None,
        })
        .expect("rich body");
    assert!(heading_size > body_size);

    let (layout, scene) = scene_for(Role::Scrollbar);
    let rect = layout.boxes["sample"].rect;
    assert!(texts_in(&scene, rect).is_empty());
    let thumb = scene
        .commands
        .iter()
        .filter(|command| match command {
            SceneCommand::Rect(cmd) => {
                cmd.fill.is_some()
                    && rect_inside(cmd.rect, rect, 1.0)
                    && cmd.rect.height < rect.height - 1.0
            }
            _ => false,
        })
        .count();
    assert!(thumb >= 1, "scrollbar thumb");

    let (layout, scene) = scene_for(Role::Stepper);
    let rect = layout.boxes["sample"].rect;
    let markers = scene
        .commands
        .iter()
        .filter(|command| match command {
            SceneCommand::Rect(cmd) => {
                (cmd.rect.width - 24.0).abs() < 0.1
                    && (cmd.rect.height - 24.0).abs() < 0.1
                    && rect_inside(cmd.rect, rect, 1.0)
            }
            _ => false,
        })
        .count();
    assert_eq!(markers, 3, "stepper markers");
    assert_eq!(images_in(&scene, rect), 1, "done step check icon");

    let (layout, scene) = scene_for(Role::Timeline);
    let rect = layout.boxes["sample"].rect;
    assert!(scene.commands.iter().any(|command| match command {
        SceneCommand::Rect(cmd) => {
            (cmd.rect.width - 2.0).abs() < 0.1 && cmd.rect.height > rect.height / 2.0
        }
        _ => false,
    }));
    let dots = scene
        .commands
        .iter()
        .filter(|command| match command {
            SceneCommand::Rect(cmd) => {
                (cmd.rect.width - 8.0).abs() < 0.1 && (cmd.rect.height - 8.0).abs() < 0.1
            }
            _ => false,
        })
        .count();
    assert_eq!(dots, 3, "timeline dots");

    let (layout, scene) = scene_for(Role::TreeView);
    let rect = layout.boxes["sample"].rect;
    assert!(images_in(&scene, rect) >= 2, "tree expand chevrons");

    let (layout, scene) = scene_for(Role::Table);
    let rect = layout.boxes["sample"].rect;
    let texts = texts_in(&scene, rect);
    for expected in [
        "Name",
        "Role",
        "Ada Lovelace",
        "Grace Hopper",
        "Engineer",
        "Admiral",
    ] {
        assert!(
            texts.iter().any(|text| text == expected),
            "table missing {expected}: {texts:?}"
        );
    }
    assert!(
        !texts.iter().any(|text| text.contains("asc")),
        "sort direction must be an icon, not text: {texts:?}"
    );
    assert!(
        scene
            .commands
            .iter()
            .any(|command| matches!(command, SceneCommand::Path(_))),
        "sortable header draws dual sort triangles"
    );

    let (layout, scene) = scene_for(Role::Breadcrumb);
    let rect = layout.boxes["sample"].rect;
    assert_eq!(images_in(&scene, rect), 0, "slash separators only");
    let texts = texts_in(&scene, rect);
    for expected in ["Home", "Docs", "Current", "/"] {
        assert!(texts.iter().any(|text| text == expected), "{texts:?}");
    }
    assert_eq!(
        texts.iter().filter(|text| text.as_str() == "/").count(),
        2,
        "two breadcrumb slashes"
    );
    let home_color = scene
        .commands
        .iter()
        .find_map(|command| match command {
            SceneCommand::Text(text) if text.text == "Home" => Some(text.style.color.to_rgba8()),
            _ => None,
        })
        .expect("home crumb");
    let current_color = scene
        .commands
        .iter()
        .find_map(|command| match command {
            SceneCommand::Text(text) if text.text == "Current" => Some(text.style.color.to_rgba8()),
            _ => None,
        })
        .expect("current crumb");
    assert_ne!(home_color, current_color);

    let (layout, scene) = scene_for(Role::Pagination);
    let rect = layout.boxes["sample"].rect;
    let texts = texts_in(&scene, rect);
    for page in ["1", "2", "3", "4", "5"] {
        assert!(texts.iter().any(|text| text == page), "{texts:?}");
    }
    assert!(images_in(&scene, rect) >= 2, "pagination chevrons");

    let (layout, scene) = scene_for(Role::Carousel);
    let rect = layout.boxes["sample"].rect;
    let texts = texts_in(&scene, rect);
    assert!(texts.iter().any(|text| text == "Slide two"), "{texts:?}");
    assert!(!texts.iter().any(|text| text == "Slide one"));
    assert!(!texts.iter().any(|text| text == "Slide three"));
    assert!(images_in(&scene, rect) >= 2, "carousel controls");
    let dots = scene
        .commands
        .iter()
        .filter(|command| match command {
            SceneCommand::Rect(cmd) => {
                (cmd.rect.width - 6.0).abs() < 0.1
                    && (cmd.rect.height - 6.0).abs() < 0.1
                    && rect_inside(cmd.rect, rect, 1.0)
            }
            _ => false,
        })
        .count();
    assert!(dots >= 3, "carousel dots: {dots}");

    let (layout, scene) = scene_for(Role::Statistic);
    let rect = layout.boxes["sample"].rect;
    let texts = texts_in(&scene, rect);
    for expected in ["Weekly active", "12,480", "+8.2% this week"] {
        assert!(texts.iter().any(|text| text == expected), "{texts:?}");
    }

    let (layout, scene) = scene_for(Role::FormField);
    let rect = layout.boxes["sample"].rect;
    let texts = texts_in(&scene, rect);
    for expected in ["Email", "We never share your email", "ada@example.com"] {
        assert!(texts.iter().any(|text| text == expected), "{texts:?}");
    }

    for (role, expected_icon_count) in [(Role::DatePicker, 2), (Role::TimePicker, 2)] {
        let (layout, scene) = scene_for(role);
        let rect = layout.boxes["sample"].rect;
        assert!(
            images_in(&scene, rect) >= expected_icon_count,
            "{} icons",
            role.as_str()
        );
    }
    let (layout, scene) = scene_for(Role::ColorPicker);
    let rect = layout.boxes["sample"].rect;
    assert!(scene.commands.iter().any(|command| match command {
        SceneCommand::Rect(cmd) => {
            cmd.fill
                .is_some_and(|fill| fill.to_rgba8() == [0x25, 0x63, 0xEB, 0xFF])
                && rect_inside(cmd.rect, rect, 1.0)
        }
        _ => false,
    }));

    let (layout, scene) = scene_for(Role::Upload);
    let rect = layout.boxes["sample"].rect;
    let texts = texts_in(&scene, rect);
    assert!(texts.iter().any(|text| text == "Drop files here"));
    assert!(images_in(&scene, rect) >= 1, "upload icon");

    let (layout, scene) = scene_for(Role::Image);
    let rect = layout.boxes["sample"].rect;
    assert!(texts_in(&scene, rect)
        .iter()
        .any(|text| text == "Product screenshot"));
    assert!(images_in(&scene, rect) >= 1, "image placeholder icon");

    // Overlay anatomy: scrim, edge placement, anchors, and loading surface.
    for modal in [Role::Dialog, Role::ConfirmDialog] {
        let (layout, scene) = scene_for(modal);
        let rect = layout.boxes["sample"].rect;
        let modal_texts = texts_in(&scene, rect);
        assert!(
            modal_texts
                .iter()
                .any(|text| text == "Confirm changes" || text == "Delete workspace"),
            "{} title text: {modal_texts:?}",
            modal.as_str()
        );
        let overlay_z = trel_render_wgpu::z_order(modal) as i32;
        assert!(
            scene.commands.iter().any(|command| match command {
                SceneCommand::Text(text) => {
                    text.z_index >= overlay_z && rect_inside(text.rect, rect, 2.0)
                }
                _ => false,
            }),
            "{} overlay children should paint above the overlay surface",
            modal.as_str()
        );
        let scrim = scene.commands.iter().find_map(|command| match command {
            SceneCommand::Rect(cmd)
                if (cmd.rect.width - 900.0).abs() < 0.5
                    && (cmd.rect.height - 700.0).abs() < 0.5
                    && cmd.z_index == trel_render_wgpu::z_order(modal) as i32 - 1
                    && cmd.fill.is_some_and(|fill| fill.a > 0.25) =>
            {
                Some(cmd.rect)
            }
            _ => None,
        });
        assert!(scrim.is_some(), "{} scrim", modal.as_str());
    }
    let (layout, scene) = scene_for(Role::Dialog);
    let rect = layout.boxes["sample"].rect;
    let texts = texts_in(&scene, rect);
    assert!(
        texts.iter().any(|text| text.contains("Confirm changes")),
        "{texts:?}"
    );
    assert!(
        texts
            .iter()
            .any(|text| text.contains("Save changes to this workspace?")),
        "{texts:?}"
    );

    let (layout, _scene) = scene_for(Role::Drawer);
    let rect = layout.boxes["sample"].rect;
    assert!((rect.x - 0.0).abs() < 0.5, "drawer left edge: {rect:?}");
    assert!((rect.height - 700.0).abs() < 0.5, "drawer full height");
    assert!(rect.right() < 900.0);

    let (layout, scene) = scene_for(Role::BottomSheet);
    let rect = layout.boxes["sample"].rect;
    assert!((rect.bottom() - 700.0).abs() < 0.5, "bottom sheet edge");
    assert!(
        (rect.center().x - 450.0).abs() < 0.5,
        "bottom sheet centered"
    );
    assert!(rect.width <= 640.0);
    let texts = texts_in(&scene, rect);
    assert!(texts.iter().any(|text| text == "Filters"), "{texts:?}");

    let (layout, scene) = scene_for(Role::Toast);
    let rect = layout.boxes["sample"].rect;
    assert!(rect.bottom() <= 700.0 && rect.bottom() >= 600.0);
    assert!(texts_in(&scene, rect)
        .iter()
        .any(|text| text == "Changes saved"));

    let (layout, scene) = scene_for(Role::Tooltip);
    let rect = layout.boxes["sample"].rect;
    assert!(scene
        .commands
        .iter()
        .filter(|command| matches!(command, SceneCommand::Text(_)))
        .all(|command| command.z_index() >= 100));
    let texts = texts_in(&scene, rect);
    assert!(texts.iter().any(|text| text == "More info"), "{texts:?}");
    assert!(
        texts.iter().any(|text| text == "Tooltip detail"),
        "{texts:?}"
    );
    assert!(
        scene.commands.iter().any(|command| match command {
            SceneCommand::Rect(cmd) => {
                cmd.fill.is_some()
                    && (cmd.rect.bottom() - rect.bottom()).abs() < 1.0
                    && cmd.rect.width < rect.width / 2.0
            }
            _ => false,
        }),
        "tooltip arrow"
    );

    let (layout, scene) = scene_for(Role::LoadingOverlay);
    let rect = layout.boxes["sample"].rect;
    assert!(rect.width > 300.0, "inline panel width: {rect:?}");
    assert!(
        (rect.height - 120.0).abs() < 0.5,
        "inline panel min-height: {rect:?}"
    );
    assert!(scene.commands.iter().any(|command| match command {
        SceneCommand::Rect(cmd) => {
            cmd.fill.is_some()
                && cmd.border.is_some()
                && (cmd.rect.width - rect.width).abs() < 0.5
                && (cmd.rect.height - rect.height).abs() < 0.5
        }
        _ => false,
    }));
    assert!(
        !scene.commands.iter().any(|command| match command {
            SceneCommand::Rect(cmd) => {
                cmd.fill.is_some_and(|fill| fill.a > 0.1 && fill.a < 0.9)
                    && (cmd.rect.width - 900.0).abs() < 0.5
                    && (cmd.rect.height - 700.0).abs() < 0.5
            }
            _ => false,
        }),
        "inline loading panel must not paint a modal scrim"
    );
    let texts = texts_in(&scene, rect);
    assert!(
        texts.iter().any(|text| text.contains("Loading data")),
        "{texts:?}"
    );
    assert!(
        texts.iter().any(|text| text.contains("Fetching records")),
        "{texts:?}"
    );

    // Placeholder boundaries (safe, offline, explicit).
    for placeholder in [Role::Map, Role::WebView, Role::Video, Role::Canvas] {
        let (layout, scene) = scene_for(placeholder);
        let rect = layout.boxes["sample"].rect;
        let texts = texts_in(&scene, rect);
        assert!(
            texts
                .iter()
                .all(|text| !text.contains("http://") && !text.contains("https://")),
            "{} leaked remote URL text: {texts:?}",
            placeholder.as_str()
        );
        if placeholder != Role::Canvas {
            assert!(
                images_in(&scene, rect) >= 1,
                "{} placeholder icon",
                placeholder.as_str()
            );
        }
        if matches!(placeholder, Role::Map | Role::Canvas) {
            let has_path = scene
                .commands
                .iter()
                .any(|command| matches!(command, SceneCommand::Path(_)));
            assert!(has_path, "{} placeholder path", placeholder.as_str());
        }
    }
    let (layout, scene) = scene_for(Role::Map);
    let texts = texts_in(&scene, layout.boxes["sample"].rect);
    assert!(texts.iter().any(|text| text == "Office"), "{texts:?}");
    assert!(texts.iter().any(|text| text == "37.77,-122.42"));

    let (layout, scene) = scene_for(Role::WebView);
    let texts = texts_in(&scene, layout.boxes["sample"].rect);
    assert!(
        texts.iter().any(|text| text == "WebView placeholder"),
        "{texts:?}"
    );
    assert!(
        texts.iter().any(|text| text == "Embedded documentation"),
        "{texts:?}"
    );

    let (layout, scene) = scene_for(Role::Video);
    let texts = texts_in(&scene, layout.boxes["sample"].rect);
    assert!(
        texts.iter().any(|text| text == "Demo video · 0:42"),
        "{texts:?}"
    );

    let (layout, scene) = scene_for(Role::Canvas);
    let rect = layout.boxes["sample"].rect;
    assert!(scene.commands.iter().any(|command| match command {
        SceneCommand::Path(path) => path.stroke.is_some() && rect_inside(path.rect, rect, 1.0),
        _ => false,
    }));
}

#[test]
fn role_sheets_cover_all_roles_and_fit_within_viewports() {
    let sheets = role_sheets();
    assert_eq!(sheets.len(), 12, "expected 12 role sheet fixtures");
    let mut names: Vec<&str> = sheets.iter().map(|sheet| sheet.name).collect();
    names.sort_unstable();
    names.dedup();
    assert_eq!(names.len(), sheets.len(), "role sheet names must be unique");
    for expected in [
        "roles_core",
        "roles_core_2",
        "roles_overlay",
        "roles_overlay_dialog",
        "roles_overlay_confirm_dialog",
        "roles_overlay_drawer",
        "roles_overlay_bottom_sheet",
        "roles_overlay_command_palette",
        "roles_overlay_loading_overlay",
        "roles_form",
        "roles_data",
        "roles_placeholders",
    ] {
        assert!(names.contains(&expected), "missing role sheet {expected}");
    }

    let mut covered = HashSet::new();
    let mut sample_roles: BTreeMap<&'static str, usize> = BTreeMap::new();
    let mut text = TextEngine::new();
    let mut engine = LayoutEngine::new();
    for sheet in &sheets {
        assert!(!sheet.size.is_empty());
        let issues = validate_tree_props(&sheet.tree);
        assert!(
            issues.is_empty(),
            "sheet {} failed strict prop validation: {:?}",
            sheet.name,
            issues
        );
        let theme = WgpuTheme::light();
        let style_issues = trel_theme::validate_tree_style(&sheet.tree, &theme.source);
        assert!(
            style_issues.is_empty(),
            "sheet {} failed style validation: {:?}",
            sheet.name,
            style_issues
        );
        for (node, _) in sheet.tree.flatten() {
            covered.insert(node.role);
            if node.id == "sample" || node.id.ends_with("/sample") {
                *sample_roles.entry(node.role.as_str()).or_default() += 1;
            }
        }
        for theme in [WgpuTheme::light(), WgpuTheme::dark()] {
            let layout = engine.layout(&sheet.tree, &theme, &mut text, sheet.size);
            let scene = SceneBuilder::build(&sheet.tree, &layout, &theme, &mut text, 1.0);
            assert!(
                !scene.commands.is_empty(),
                "sheet {} empty scene",
                sheet.name
            );
            assert_eq!(scene.size, sheet.size);
            for command in &scene.commands {
                let rect = command_rect(command);
                assert!(
                    rect.x.is_finite()
                        && rect.y.is_finite()
                        && rect.width.is_finite()
                        && rect.height.is_finite(),
                    "sheet {} emitted non-finite command rect {:?}",
                    sheet.name,
                    rect
                );
            }
            for (id, layout_box) in &layout.boxes {
                let rect = layout_box.rect;
                assert!(
                    rect.x.is_finite()
                        && rect.y.is_finite()
                        && rect.width.is_finite()
                        && rect.height.is_finite(),
                    "sheet {} node {id} non-finite layout",
                    sheet.name
                );
                assert!(
                    rect.x >= -0.01
                        && rect.y >= -0.01
                        && rect.right() <= sheet.size.width + 0.5
                        && rect.bottom() <= sheet.size.height + 0.5,
                    "sheet {} node {id} overflows viewport {:?}: {:?}",
                    sheet.name,
                    sheet.size,
                    rect
                );
            }
        }
    }
    for role in Role::ALL {
        assert!(
            covered.contains(&role),
            "role sheets do not cover {}",
            role.as_str()
        );
        assert_eq!(
            sample_roles.get(role.as_str()).copied(),
            Some(1),
            "role sheets must include exactly one default sample for {} (found {:?})",
            role.as_str(),
            sample_roles.get(role.as_str())
        );
    }
    assert_eq!(
        sample_roles.values().sum::<usize>(),
        Role::ALL.len(),
        "unexpected extra default sample nodes in role sheets"
    );
}

/// Per-role structural expectations for the default sample scene.
///
/// Layout-only roles are explicitly classified with `Layout(child_count)`;
/// every other role maps to concrete text/image/path/rect markers so no role
/// is left as an unasserted generic fallback.
#[derive(Clone, Copy, Debug)]
enum RoleMarker {
    /// Exact text rendered within the sample bounds.
    Text(&'static str),
    /// Substring rendered within the sample bounds.
    TextContains(&'static str),
    /// All of these exact texts render in the sample bounds.
    Texts(&'static [&'static str]),
    /// At least this many image commands inside the sample bounds.
    Image(usize),
    /// A path command inside the sample bounds.
    Path,
    /// At least this many rect commands inside the sample bounds.
    Rect(usize),
    /// Explicit layout primitive assertion: expected direct sample children.
    Layout(usize),
    /// Placeholder boundary: no remote URL text in the sample scene.
    NoRemoteUrls,
    /// Safe placeholder status must be set in the parity matrix.
    SafePlaceholder,
}

const ROLE_MARKERS: &[(Role, &[RoleMarker])] = &[
    (
        Role::Window,
        &[RoleMarker::Layout(1), RoleMarker::Text("Window content")],
    ),
    (
        Role::Screen,
        &[RoleMarker::Layout(1), RoleMarker::Text("Screen content")],
    ),
    (
        Role::Scaffold,
        &[
            RoleMarker::Layout(2),
            RoleMarker::Texts(&["Workspace", "New", "Scaffold content"]),
        ],
    ),
    (
        Role::Stack,
        &[
            RoleMarker::Layout(2),
            RoleMarker::Texts(&["Stack heading", "Stacked content"]),
        ],
    ),
    (
        Role::Positioned,
        &[RoleMarker::Layout(1), RoleMarker::Text("Positioned")],
    ),
    (
        Role::Grid,
        &[
            RoleMarker::Layout(3),
            RoleMarker::Texts(&["One", "Two", "Three"]),
        ],
    ),
    (
        Role::Wrap,
        &[
            RoleMarker::Layout(3),
            RoleMarker::Texts(&["Alpha", "Beta", "Gamma"]),
        ],
    ),
    (
        Role::Padding,
        &[RoleMarker::Layout(1), RoleMarker::Text("Padded content")],
    ),
    (Role::Spacer, &[RoleMarker::Layout(0)]),
    (
        Role::Scroll,
        &[
            RoleMarker::Layout(6),
            RoleMarker::Texts(&["Row 1", "Row 5"]),
        ],
    ),
    (Role::Separator, &[RoleMarker::Rect(1)]),
    (Role::Heading, &[RoleMarker::Text("Release notes")]),
    (
        Role::Text,
        &[RoleMarker::Text("Plain body copy for the role sample.")],
    ),
    (Role::Status, &[RoleMarker::Text("All changes saved")]),
    (
        Role::Button,
        &[RoleMarker::Text("Save changes"), RoleMarker::Rect(1)],
    ),
    (Role::IconButton, &[RoleMarker::Image(1)]),
    (Role::Icon, &[RoleMarker::Image(1)]),
    (
        Role::TextInput,
        &[RoleMarker::Text("Ada Lovelace"), RoleMarker::Rect(1)],
    ),
    (
        Role::Textarea,
        &[
            RoleMarker::Text("Building accessible interfaces."),
            RoleMarker::Rect(1),
        ],
    ),
    (
        Role::Search,
        &[RoleMarker::Text("Design review"), RoleMarker::Rect(1)],
    ),
    (
        Role::NumberInput,
        &[RoleMarker::Text("12"), RoleMarker::Rect(1)],
    ),
    (Role::Checkbox, &[RoleMarker::Image(1), RoleMarker::Rect(1)]),
    (Role::Radio, &[RoleMarker::Rect(2)]),
    (Role::Switch, &[RoleMarker::Rect(2)]),
    (Role::Slider, &[RoleMarker::Rect(2)]),
    (Role::Progress, &[RoleMarker::Rect(2)]),
    (Role::Spinner, &[RoleMarker::Rect(1)]),
    (
        Role::RefreshIndicator,
        &[RoleMarker::Rect(1), RoleMarker::TextContains("Refreshing")],
    ),
    (Role::Skeleton, &[RoleMarker::Rect(1)]),
    (
        Role::Row,
        &[
            RoleMarker::Layout(2),
            RoleMarker::Texts(&["Ada Lovelace", "Engineer"]),
        ],
    ),
    (
        Role::Card,
        &[
            RoleMarker::Layout(1),
            RoleMarker::Texts(&["Card title", "Card body copy"]),
        ],
    ),
    (
        Role::List,
        &[
            RoleMarker::Layout(3),
            RoleMarker::Texts(&["Design review", "API integration", "Release notes"]),
        ],
    ),
    (Role::ListItem, &[RoleMarker::Text("Design review")]),
    (
        Role::TabList,
        &[
            RoleMarker::Layout(2),
            RoleMarker::Texts(&["Overview", "Activity"]),
        ],
    ),
    (Role::Tab, &[RoleMarker::Text("Overview")]),
    (
        Role::TabPanel,
        &[
            RoleMarker::Layout(1),
            RoleMarker::Texts(&["Overview", "Tab panel content"]),
        ],
    ),
    (Role::Badge, &[RoleMarker::Text("Pro")]),
    (Role::Tag, &[RoleMarker::Text("Beta")]),
    (Role::Chip, &[RoleMarker::Text("Filter")]),
    (Role::Avatar, &[RoleMarker::Text("AL")]),
    (
        Role::Toolbar,
        &[
            RoleMarker::Layout(2),
            RoleMarker::Texts(&["New", "Archive"]),
        ],
    ),
    (
        Role::AppBar,
        &[
            RoleMarker::Layout(2),
            RoleMarker::Texts(&["Workspace", "New"]),
        ],
    ),
    (
        Role::NavigationBar,
        &[
            RoleMarker::Layout(3),
            RoleMarker::Texts(&["Home", "Explore", "Profile"]),
        ],
    ),
    (
        Role::NavigationRail,
        &[RoleMarker::Layout(3), RoleMarker::Image(3)],
    ),
    (
        Role::NavigationDrawer,
        &[
            RoleMarker::Layout(3),
            RoleMarker::Texts(&["Overview", "Reports", "Settings"]),
        ],
    ),
    (Role::Banner, &[RoleMarker::TextContains("Security notice")]),
    (
        Role::Empty,
        &[
            RoleMarker::Layout(1),
            RoleMarker::Texts(&["No results", "Clear filters"]),
        ],
    ),
    (
        Role::ExpansionTile,
        &[RoleMarker::Texts(&[
            "Advanced settings",
            "Expanded content",
        ])],
    ),
    (
        Role::Combobox,
        &[RoleMarker::Text("Pro — monthly"), RoleMarker::Image(1)],
    ),
    (
        Role::Dialog,
        &[
            RoleMarker::Layout(3),
            RoleMarker::Texts(&[
                "DIALOG",
                "Confirm changes",
                "Save changes to this workspace?",
                "Cancel",
                "Save",
            ]),
        ],
    ),
    (
        Role::ConfirmDialog,
        &[
            RoleMarker::Layout(2),
            RoleMarker::Texts(&[
                "Delete workspace",
                "This action cannot be undone.",
                "Cancel",
                "Delete",
            ]),
        ],
    ),
    (
        Role::Drawer,
        &[
            RoleMarker::Layout(2),
            RoleMarker::Texts(&["Filters", "Filter options", "Apply"]),
        ],
    ),
    (
        Role::BottomSheet,
        &[
            RoleMarker::Layout(2),
            RoleMarker::Texts(&["Filters", "Sheet body copy", "Apply"]),
        ],
    ),
    (
        Role::Toast,
        &[RoleMarker::Texts(&["Changes saved", "click to dismiss"])],
    ),
    (
        Role::Popover,
        &[
            RoleMarker::Layout(1),
            RoleMarker::Texts(&["Details", "Anchored popover body"]),
        ],
    ),
    (
        Role::HoverCard,
        &[
            RoleMarker::Layout(1),
            RoleMarker::Texts(&["Ada Lovelace", "Design engineer at Acme"]),
        ],
    ),
    (
        Role::PopupMenu,
        &[
            RoleMarker::Layout(2),
            RoleMarker::Texts(&["Rename", "Delete"]),
        ],
    ),
    (
        Role::ContextMenu,
        &[
            RoleMarker::Layout(2),
            RoleMarker::Texts(&["Copy", "Delete"]),
        ],
    ),
    (
        Role::CommandPalette,
        &[
            RoleMarker::Layout(2),
            RoleMarker::Texts(&["Type a command…", "Toggle theme", "Open settings"]),
        ],
    ),
    (
        Role::LoadingOverlay,
        &[RoleMarker::Texts(&["Loading data", "Fetching records"])],
    ),
    (
        Role::Tooltip,
        &[
            RoleMarker::Texts(&["More info", "Tooltip detail"]),
            RoleMarker::Rect(1),
        ],
    ),
    (
        Role::Form,
        &[
            RoleMarker::Layout(2),
            RoleMarker::Texts(&[
                "Email",
                "We never share your email",
                "ada@example.com",
                "Submit",
            ]),
        ],
    ),
    (
        Role::FormField,
        &[
            RoleMarker::Layout(1),
            RoleMarker::Texts(&["Email", "We never share your email", "ada@example.com"]),
        ],
    ),
    (
        Role::MultiSelect,
        &[RoleMarker::Texts(&["Alpha", "Beta"]), RoleMarker::Image(1)],
    ),
    (
        Role::DatePicker,
        &[RoleMarker::TextContains("2027-01-15"), RoleMarker::Image(2)],
    ),
    (
        Role::TimePicker,
        &[RoleMarker::Text("09:30"), RoleMarker::Image(2)],
    ),
    (
        Role::ColorPicker,
        &[RoleMarker::Text("#2563EB"), RoleMarker::Image(1)],
    ),
    (
        Role::TagInput,
        &[
            RoleMarker::Texts(&["alpha", "beta", "gamma"]),
            RoleMarker::Image(3),
        ],
    ),
    (Role::MaskedInput, &[RoleMarker::Text("123-45-6789")]),
    (Role::OtpInput, &[RoleMarker::Text("123456")]),
    (Role::Rating, &[RoleMarker::Image(5)]),
    (
        Role::SegmentedButton,
        &[
            RoleMarker::Layout(3),
            RoleMarker::Texts(&["Day", "Week", "Month"]),
        ],
    ),
    (
        Role::Calendar,
        &[
            RoleMarker::Texts(&["January 2027", "Mo", "15"]),
            RoleMarker::Image(2),
            RoleMarker::Rect(1),
        ],
    ),
    (
        Role::Upload,
        &[
            RoleMarker::Texts(&["Drop files here", "PNG or JPG up to 5 MB"]),
            RoleMarker::Image(1),
            RoleMarker::Rect(12),
        ],
    ),
    (
        Role::Table,
        &[
            RoleMarker::Layout(4),
            RoleMarker::Texts(&[
                "Name",
                "Role",
                "Ada Lovelace",
                "Grace Hopper",
                "Engineer",
                "Admiral",
            ]),
            RoleMarker::Rect(4),
            RoleMarker::Path,
        ],
    ),
    (
        Role::ColumnHeader,
        &[
            RoleMarker::Text("Name"),
            RoleMarker::Rect(1),
            RoleMarker::Path,
        ],
    ),
    (Role::Cell, &[RoleMarker::Text("Ada Lovelace")]),
    (
        Role::TreeView,
        &[
            RoleMarker::Layout(2),
            RoleMarker::Texts(&["src", "main.rs", "render", "README.md"]),
            RoleMarker::Image(2),
        ],
    ),
    (
        Role::Timeline,
        &[
            RoleMarker::Layout(3),
            RoleMarker::Texts(&["Created", "Updated", "Deployed"]),
            RoleMarker::Rect(1),
        ],
    ),
    (
        Role::Carousel,
        &[
            RoleMarker::Text("Slide two"),
            RoleMarker::Image(2),
            RoleMarker::Rect(3),
        ],
    ),
    (
        Role::Statistic,
        &[RoleMarker::Texts(&[
            "Weekly active",
            "12,480",
            "+8.2% this week",
        ])],
    ),
    (Role::Heatmap, &[RoleMarker::Rect(12)]),
    (
        Role::Chart,
        &[
            RoleMarker::Texts(&["Activity", "Mon", "Sat"]),
            RoleMarker::Rect(6),
        ],
    ),
    (
        Role::CodeViewer,
        &[RoleMarker::Texts(&["1", "2", "3", "fn"])],
    ),
    (
        Role::RichText,
        &[RoleMarker::Texts(&["Release notes", "•", "cargo", "check"])],
    ),
    (
        Role::Image,
        &[RoleMarker::Text("Product screenshot"), RoleMarker::Image(1)],
    ),
    (Role::Scrollbar, &[RoleMarker::Rect(1)]),
    (
        Role::Breadcrumb,
        &[
            RoleMarker::Layout(3),
            RoleMarker::Texts(&["Home", "Docs", "Current", "/"]),
        ],
    ),
    (
        Role::Pagination,
        &[
            RoleMarker::Texts(&["1", "2", "3", "4", "5"]),
            RoleMarker::Image(2),
            RoleMarker::Rect(4),
        ],
    ),
    (
        Role::Stepper,
        &[
            RoleMarker::Layout(3),
            RoleMarker::Texts(&[
                "Account",
                "Create your account",
                "Profile",
                "Add details",
                "Done",
                "Review and finish",
            ]),
            RoleMarker::Rect(3),
            RoleMarker::Image(1),
        ],
    ),
    (
        Role::Map,
        &[
            RoleMarker::SafePlaceholder,
            RoleMarker::NoRemoteUrls,
            RoleMarker::Texts(&["Office", "37.77,-122.42"]),
            RoleMarker::Image(1),
            RoleMarker::Path,
        ],
    ),
    (
        Role::WebView,
        &[
            RoleMarker::SafePlaceholder,
            RoleMarker::NoRemoteUrls,
            RoleMarker::Texts(&["WebView placeholder", "Embedded documentation"]),
            RoleMarker::Image(1),
        ],
    ),
    (
        Role::Video,
        &[
            RoleMarker::SafePlaceholder,
            RoleMarker::NoRemoteUrls,
            RoleMarker::Text("Demo video · 0:42"),
            RoleMarker::Image(1),
        ],
    ),
    (
        Role::Canvas,
        &[
            RoleMarker::SafePlaceholder,
            RoleMarker::NoRemoteUrls,
            RoleMarker::Path,
            RoleMarker::Rect(8),
        ],
    ),
];

fn find_node<'a>(node: &'a Node, id: &str) -> Option<&'a Node> {
    if node.id == id {
        return Some(node);
    }
    node.children.iter().find_map(|child| find_node(child, id))
}

#[test]
fn per_role_structural_markers_cover_all_94_roles() {
    let mut covered: BTreeMap<&'static str, usize> = BTreeMap::new();
    for (role, _) in ROLE_MARKERS {
        *covered.entry(role.as_str()).or_default() += 1;
    }
    for role in Role::ALL {
        assert_eq!(
            covered.get(role.as_str()).copied(),
            Some(1),
            "role {} must appear exactly once in ROLE_MARKERS",
            role.as_str()
        );
    }
    assert_eq!(ROLE_MARKERS.len(), 94);

    let theme = WgpuTheme::light();
    let mut text = TextEngine::new();
    let mut engine = LayoutEngine::new();
    for (role, markers) in ROLE_MARKERS {
        let tree = role_sample_tree(*role);
        let layout = engine.layout(&tree, &theme, &mut text, Size::new(900.0, 700.0));
        let scene = SceneBuilder::build(&tree, &layout, &theme, &mut text, 1.0);
        let sample_rect = layout.boxes["sample"].rect;
        let texts = texts_in(&scene, sample_rect);
        let sample_texts: Vec<String> = scene
            .commands
            .iter()
            .filter_map(|command| match command {
                SceneCommand::Text(command) if rect_inside(command.rect, sample_rect, 6.0) => {
                    Some(command.text.clone())
                }
                _ => None,
            })
            .collect();
        let all_scene_text: Vec<String> = scene
            .commands
            .iter()
            .filter_map(|command| match command {
                SceneCommand::Text(command) => Some(command.text.clone()),
                _ => None,
            })
            .collect();
        let rect_count = |area: Rect| -> usize {
            scene
                .commands
                .iter()
                .filter(|command| match command {
                    SceneCommand::Rect(cmd) => {
                        rect_inside(cmd.rect, area, 2.0) || area.contains(cmd.rect.center())
                    }
                    _ => false,
                })
                .count()
        };
        let path_in_sample = scene.commands.iter().any(|command| match command {
            SceneCommand::Path(cmd) => {
                rect_inside(cmd.rect, sample_rect, 6.0) || sample_rect.contains(cmd.rect.center())
            }
            _ => false,
        });
        let sample_node = find_node(&tree.root, "sample").expect("sample node");
        let layouts_ok = sample_node.children.iter().all(|child| {
            layout
                .boxes
                .get(&child.id)
                .is_some_and(|box_| box_.rect.width.is_finite() && box_.rect.height.is_finite())
        });
        for marker in *markers {
            match marker {
                RoleMarker::Text(expected) => assert!(
                    texts.iter().any(|text| text == expected),
                    "{} missing text {expected:?}; have {texts:?}",
                    role.as_str()
                ),
                RoleMarker::TextContains(needle) => assert!(
                    texts.iter().any(|text| text.contains(needle)),
                    "{} missing text containing {needle:?}; have {texts:?}",
                    role.as_str()
                ),
                RoleMarker::Texts(expected) => {
                    for expected in *expected {
                        assert!(
                            texts.iter().any(|text| text == expected),
                            "{} missing text {expected:?}; have {texts:?}",
                            role.as_str()
                        );
                    }
                }
                RoleMarker::Image(min) => {
                    let count = images_in(&scene, sample_rect);
                    assert!(
                        count >= *min,
                        "{} expected >= {min} image(s), found {count}",
                        role.as_str()
                    );
                }
                RoleMarker::Path => assert!(
                    path_in_sample,
                    "{} expected a path command inside sample bounds",
                    role.as_str()
                ),
                RoleMarker::Rect(min) => {
                    let count = rect_count(sample_rect);
                    assert!(
                        count >= *min,
                        "{} expected >= {min} rect command(s) inside sample bounds, found {count}",
                        role.as_str()
                    );
                }
                RoleMarker::Layout(children) => {
                    assert_eq!(
                        sample_node.children.len(),
                        *children,
                        "{} layout primitive child count",
                        role.as_str()
                    );
                    assert!(
                        layouts_ok,
                        "{} direct children must all have finite layout boxes",
                        role.as_str()
                    );
                }
                RoleMarker::NoRemoteUrls => assert!(
                    all_scene_text
                        .iter()
                        .all(|text| !text.contains("http://") && !text.contains("https://")),
                    "{} leaked remote URL text: {all_scene_text:?}",
                    role.as_str()
                ),
                RoleMarker::SafePlaceholder => {
                    let row = role_parity(*role);
                    assert_eq!(row.status, RoleStatus::Placeholder);
                    assert!(row.safe_placeholder);
                }
            }
        }
        // Every sample role must at least render something visible in its own
        // bounds; layout-only roles own no paint commands of their own.
        if !matches!(markers, [RoleMarker::Layout(0)]) {
            assert!(
                !sample_texts.is_empty()
                    || scene.commands.iter().any(|command| {
                        let rect = command_rect(command);
                        rect_inside(rect, sample_rect, 6.0) || sample_rect.contains(rect.center())
                    }),
                "{} rendered no visible commands inside sample bounds",
                role.as_str()
            );
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PreviewState {
    Hovered,
    Selected,
    Checked,
    Focused,
    Disabled,
}

fn preview_state_variants(role: Role) -> Vec<PreviewState> {
    let schema = schema(role);
    let mut variants = Vec::new();
    if schema.supports_state(StateField::Hovered) {
        variants.push(PreviewState::Hovered);
    }
    if schema.supports_state(StateField::Selected) {
        variants.push(PreviewState::Selected);
    } else if schema.supports_state(StateField::Checked) {
        variants.push(PreviewState::Checked);
    }
    if schema.supports_state(StateField::Focused) {
        variants.push(PreviewState::Focused);
    }
    if schema.supports_state(StateField::Enabled) {
        variants.push(PreviewState::Disabled);
    }
    if variants.len() <= 1 {
        return Vec::new();
    }
    variants.truncate(3);
    variants
}

fn find_node_mut<'a>(node: &'a mut Node, id: &str) -> Option<&'a mut Node> {
    if node.id == id {
        return Some(node);
    }
    for child in &mut node.children {
        if let Some(found) = find_node_mut(child, id) {
            return Some(found);
        }
    }
    None
}

fn scene_fingerprint(tree: &SemanticTree, theme: &WgpuTheme, size: Size) -> Vec<String> {
    let mut text = TextEngine::new();
    let mut engine = LayoutEngine::new();
    let layout = engine.layout(tree, theme, &mut text, size);
    let scene = SceneBuilder::build(tree, &layout, theme, &mut text, 1.0);
    scene
        .commands
        .iter()
        .map(|command| format!("{command:?}"))
        .collect()
}

#[test]
fn state_preview_scenes_differ_from_default_where_applicable() {
    let theme = WgpuTheme::light();
    let size = Size::new(900.0, 700.0);
    let mut failures = Vec::new();
    let mut checked_roles = 0usize;
    for role in Role::ALL {
        if is_overlay_role(role) {
            continue;
        }
        let variants = preview_state_variants(role);
        if variants.is_empty() {
            continue;
        }
        let base_tree = role_sample_tree(role);
        let base = scene_fingerprint(&base_tree, &theme, size);
        let mut compared = 0usize;
        let mut changed = Vec::new();
        for variant in &variants {
            let mut tree = role_sample_tree(role);
            let sample = find_node_mut(&mut tree.root, "sample").expect("sample node");
            let already_active = match variant {
                PreviewState::Hovered => sample.state.hovered,
                PreviewState::Selected => sample.state.selected,
                PreviewState::Checked => sample.state.checked == Some(true),
                PreviewState::Focused => sample.state.focused,
                PreviewState::Disabled => !sample.state.enabled,
            };
            if already_active {
                continue;
            }
            match variant {
                PreviewState::Hovered => sample.state.hovered = true,
                PreviewState::Selected => sample.state.selected = true,
                PreviewState::Checked => sample.state.checked = Some(true),
                PreviewState::Focused => sample.state.focused = true,
                PreviewState::Disabled => sample.state.enabled = false,
            }
            compared += 1;
            let fingerprint = scene_fingerprint(&tree, &theme, size);
            if fingerprint != base {
                changed.push(format!("{variant:?}"));
            }
        }
        if compared == 0 {
            continue;
        }
        checked_roles += 1;
        if changed.is_empty() {
            failures.push(format!("{} ({:?})", role.as_str(), variants));
        }
    }
    assert!(
        checked_roles >= 30,
        "expected state previews for most interactive/stateful roles, checked {checked_roles}"
    );
    assert!(
        failures.is_empty(),
        "state preview scenes are identical to the default scene for: {}",
        failures.join(", ")
    );
}

#[test]
fn interactive_roles_produce_action_focus_scroll_or_overlay_effect_on_sample_input() {
    let mut failures = Vec::new();
    for row in all_role_parity() {
        if !row.interactive {
            continue;
        }
        let role = row.role;
        let tree = role_sample_tree(role);
        let viewport = Size::new(900.0, 700.0);
        let mut renderer = NativeRenderer::new(
            tree.clone(),
            &trel_theme::Theme::shadcn_zinc(),
            ColorScheme::Light,
            1.0,
        );
        let layout = renderer.layout(viewport);
        let sample_rect = layout.boxes["sample"].rect;
        let mut effect = false;

        // Try pointer interactions on the sample and each visible descendant
        // box (child rows/buttons/options often own the actual hit target).
        let mut points = vec![sample_rect.center()];
        for (id, layout_box) in &layout.boxes {
            if id != "sample" && sample_rect.contains(layout_box.rect.center()) {
                points.push(layout_box.rect.center());
            }
        }
        for point in points {
            let mut events =
                renderer.handle_event(InputEvent::PointerMove { position: point }, &layout);
            events.extend(renderer.handle_event(
                InputEvent::PointerDown {
                    position: point,
                    button: PointerButton::Primary,
                },
                &layout,
            ));
            events.extend(renderer.handle_event(
                InputEvent::PointerUp {
                    position: point,
                    button: PointerButton::Primary,
                },
                &layout,
            ));
            if !events.is_empty()
                || renderer
                    .tree_with_edits()
                    .flatten()
                    .iter()
                    .any(|(node, _)| node.state.focused)
            {
                effect = true;
                break;
            }
        }

        // Keyboard/Tab and dismiss probes.
        // Tooltip is non-interactive as a click target (it must not swallow
        // outside clicks); its observable effect is hover/focus visibility.
        if !effect && role == Role::Tooltip {
            let before = renderer
                .build_scene(viewport, 1.0)
                .1
                .commands
                .iter()
                .map(|command| format!("{command:?}"))
                .collect::<Vec<_>>();
            if let Some(host) = layout.boxes.get("role-sample/host") {
                renderer.handle_event(
                    InputEvent::PointerMove {
                        position: host.rect.center(),
                    },
                    &layout,
                );
            }
            let after = renderer
                .build_scene(viewport, 1.0)
                .1
                .commands
                .iter()
                .map(|command| format!("{command:?}"))
                .collect::<Vec<_>>();
            effect = before != after;
        }

        if !effect {
            for _ in 0..8 {
                let events = renderer.handle_event(
                    InputEvent::KeyPress {
                        key: Key::Tab,
                        modifiers: Modifiers::NONE,
                        text: None,
                    },
                    &layout,
                );
                if !events.is_empty()
                    || renderer
                        .tree_with_edits()
                        .flatten()
                        .iter()
                        .any(|(node, _)| node.state.focused)
                {
                    effect = true;
                    break;
                }
            }
        }
        if !effect {
            for key in [
                Key::Enter,
                Key::ArrowRight,
                Key::ArrowDown,
                Key::Character(' '),
                Key::Escape,
            ] {
                let events = renderer.handle_event(
                    InputEvent::KeyPress {
                        key,
                        modifiers: Modifiers::NONE,
                        text: None,
                    },
                    &layout,
                );
                if !events.is_empty() {
                    effect = true;
                    break;
                }
            }
        }

        // Wheel scroll on the default sample.
        if !effect {
            renderer.handle_event(
                InputEvent::Scroll {
                    position: sample_rect.center(),
                    delta_x: 0.0,
                    delta_y: 120.0,
                },
                &layout,
            );
            effect = layout.boxes.keys().any(|id| {
                renderer.scroll_offset(id).y.abs() > 0.0 || renderer.scroll_offset(id).x.abs() > 0.0
            });
        }

        // Scrollable content that fits in the default sample (Grid, Timeline,
        // CodeViewer, RichText, TabPanel) is forced to overflow to exercise the
        // real wheel path.
        if !effect {
            let mut overflow_tree = tree;
            if let Some(sample) = find_node_mut(&mut overflow_tree.root, "sample") {
                let mut style = sample.style.clone().unwrap_or_default();
                style = style
                    .with_width(Dimension::px(260.0))
                    .with_height(Dimension::px(20.0))
                    .min_height(Dimension::px(20.0))
                    .max_height(Dimension::px(20.0));
                sample.style = Some(style);
            }
            let mut renderer = NativeRenderer::new(
                overflow_tree,
                &trel_theme::Theme::shadcn_zinc(),
                ColorScheme::Light,
                1.0,
            );
            let layout = renderer.layout(viewport);
            if let Some(box_) = layout.boxes.get("sample") {
                renderer.handle_event(
                    InputEvent::Scroll {
                        position: box_.rect.center(),
                        delta_x: 0.0,
                        delta_y: 120.0,
                    },
                    &layout,
                );
                effect = box_.rect.height > 0.0
                    && (renderer.scroll_offset("sample").y > 0.0
                        || renderer.scroll_offset("sample").x > 0.0);
            }
        }

        if !effect {
            failures.push(role.as_str());
        }
    }
    assert!(
        failures.is_empty(),
        "interactive roles produced no observable effect for sample input: {}",
        failures.join(", ")
    );
}
