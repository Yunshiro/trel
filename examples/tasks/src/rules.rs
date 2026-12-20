//! Hand-written logic for the Tasks example. This is the only place for business rules.

use crate::generated::types::{Priority, Task, TaskDraft};
use trel::prelude::*;

/// Seeds deterministic demo rows with stable ids (wired via `app.init = "rules::seed_tasks"`).
pub fn seed_tasks(_cx: &mut Ctx) -> Vec<Task> {
    vec![
        Task {
            id: Uuid::from_u128(1),
            title: "Draft launch checklist".into(),
            done: false,
            priority: Priority::High,
            due: Date::parse("2026-12-24"),
        },
        Task {
            id: Uuid::from_u128(2),
            title: "Review open pull requests".into(),
            done: false,
            priority: Priority::Normal,
            due: Date::parse("2026-12-21"),
        },
        Task {
            id: Uuid::from_u128(3),
            title: "Update onboarding docs".into(),
            done: true,
            priority: Priority::Low,
            due: None,
        },
    ]
}

/// Validation hook for create/edit (`handler = "rules::clean_draft"`).
///
/// A `UserError::field` result is attached to the form field (the dialog stays open); any other
/// error rejects the whole intent and the runtime rolls the state back.
pub fn clean_draft(draft: TaskDraft, _cx: &mut Ctx) -> Result<Task, UserError> {
    let title = draft.title.trim().to_owned();
    if title.is_empty() {
        return Err(UserError::field("title", "title cannot be empty"));
    }
    if title.chars().count() > 80 {
        return Err(UserError::field(
            "title",
            "title must be at most 80 characters",
        ));
    }
    Ok(Task {
        title,
        ..draft.into()
    })
}

/// Example guard hook (not wired in app.toml yet; shows how capability checks read `cx`).
#[allow(dead_code)]
pub fn can_delete(state: &crate::generated::tasks::TasksState, cx: &Ctx) -> bool {
    cx.principal().has("tasks.delete") && !state.selected.is_empty()
}
