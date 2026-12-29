//! Hand-written logic for the persistent Tasks SQLite example. This is the only place for
//! business rules.

use crate::generated::types::{Priority, Task, TaskDraft};
use trel::prelude::*;

/// Seeds deterministic demo rows with stable ids (wired via `app.init = "rules::seed_tasks"`).
/// On a fresh SQLite store the runtime persists these rows after seeding; on restart the
/// persisted rows are loaded instead.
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
