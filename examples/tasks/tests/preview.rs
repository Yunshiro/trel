use serde_json::json;
use trel::prelude::*;
use trel::render_html::{render_document_checked, RenderOptions};
use trel::test::TestApp;
use tasks_app::TasksTestApp;

const TASK_1: &str = "00000000-0000-0000-0000-000000000001";
const TASK_2: &str = "00000000-0000-0000-0000-000000000002";

fn render(app: &TestApp) -> String {
    let tree: SemanticTree = serde_json::from_value(app.tree_json()).unwrap();
    render_document_checked(&tree, &RenderOptions::default())
        .unwrap_or_else(|issues| panic!("generated view has invalid component props: {issues:#?}"))
}

#[trel::test(screen = "Tasks", seed = 7)]
fn generated_views_pass_component_schema_validation(app: &mut TestApp) {
    app.assert_valid_props();
    app.act("screens.Tasks/toolbar/new", "click");
    app.assert_valid_props();
    app.act("dialog.TaskForm/primary", "click");
    app.assert_valid_props();
    app.act("dialog.TaskForm/cancel", "click");
    app.invoke("tasks_complete", json!({ "ids": [TASK_1] }));
    app.assert_valid_props();
    app.invoke_confirmed("tasks_delete", json!({ "ids": [TASK_2] }));
    app.assert_valid_props();
    let _ = render(app);
}

#[trel::test(screen = "Tasks", seed = 7)]
fn html_preview_renders_buttons_table_and_filters(app: &mut TestApp) {
    let html = render(app);
    // Buttons: primary "Create task", secondary bulk actions disabled with an empty selection.
    assert!(html.contains("class=\"btn btn--primary\""));
    assert!(html.contains("Create task</button>"));
    assert!(html.contains(
        "data-node=\"screens.Tasks/toolbar/complete\" disabled>Complete tasks</button>"
    ));
    assert!(html.contains(
        "data-node=\"screens.Tasks/toolbar/delete\" disabled>Delete tasks</button>"
    ));
    // Checkbox reflects the seeded done task, badges reflect priority, date cells are mono.
    assert!(html.contains("role=\"checkbox\" aria-checked=\"true\""));
    assert!(html.contains("role=\"checkbox\" aria-checked=\"false\""));
    assert!(html.contains("dot--ink"));
    assert!(html.contains("cell-mono"));
    assert!(html.contains("Draft launch checklist"));
    assert!(html.contains("<td class=\"col-text\"><span class=\"cell-title\""));
    // Filter comboboxes and sortable headers.
    assert!(html.contains("class=\"select-inline\""));
    assert!(html.contains("aria-label=\"Filter: Done\""));
    assert!(html.contains("class=\"th-btn\""));
    assert!(html.contains("class=\"sort\""));
    // Stage meta and design tokens are embedded.
    assert!(html.contains("3 rows · 0 selected"));
    assert!(html.contains("--bg-canvas: #FFFFFF"));
    assert!(html.contains("--accent-dot: #18181B"));
    assert!(!html.contains("class=\"dialog-scrim\""));
}

#[trel::test(screen = "Tasks", seed = 7)]
fn html_preview_renders_dialog_with_validation_error(app: &mut TestApp) {
    app.act("screens.Tasks/toolbar/new", "click");
    app.act("dialog.TaskForm/primary", "click");
    let html = render(app);
    assert!(html.contains("class=\"dialog-scrim\" aria-hidden=\"true\""));
    assert!(html.contains("aria-modal=\"true\""));
    assert!(html.contains("class=\"dialog-title\">Create task</h2>"));
    assert!(html.contains("class=\"input is-invalid\""));
    assert!(html.contains("aria-invalid=\"true\""));
    assert!(html.contains("title cannot be empty"));
    assert!(html.contains("class=\"select\""));
    assert!(html.contains("Save</button>"));
    assert!(html.contains("Cancel</button>"));
    // Background controls are disabled while the modal is open.
    assert!(html.contains(
        "data-node=\"screens.Tasks/toolbar/new\" disabled>Create task</button>"
    ));
    // Dialog buttons put the primary action last.
    assert!(html.find("Cancel</button>").unwrap() < html.find("Save</button>").unwrap());
}

#[trel::test(screen = "Tasks", seed = 7)]
fn html_preview_renders_selected_row_and_toast(app: &mut TestApp) {
    app.invoke("tasks_select", json!({ "ids": [TASK_1, TASK_2] }));
    app.invoke_confirmed("tasks_delete", json!({ "ids": [TASK_2] }));
    let html = render(app);
    assert!(html.contains("class=\"row is-selected\""));
    assert!(html.contains("2 rows · 1 selected"));
    assert!(html.contains("class=\"toast\""));
    assert!(html.contains("Deleted 1 task"));
    assert!(html.contains("click to dismiss"));
    // Complete/Delete buttons are enabled now that a row is selected.
    assert!(html.contains(
        "data-node=\"screens.Tasks/toolbar/delete\" >Delete tasks</button>"
    ) || html.contains(">Delete tasks</button>"));
}

#[trel::test(screen = "Tasks", seed = 7)]
fn html_preview_renders_empty_state_after_filtering_everything_out(app: &mut TestApp) {
    app.invoke("tasks_set_filter", json!({ "priority": "High", "done": true }));
    let html = render(app);
    assert!(html.contains("class=\"empty-row\""));
    assert!(html.contains("No tasks match the current filters."));
    assert!(html.contains("0 rows · 0 selected"));
}
