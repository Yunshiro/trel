//! `trel-runtime`: the deterministic headless runtime. Pure state transitions, intent
//! invocation, semantic actions, effects, event log, virtual clock, undo and observation.

pub mod app;
pub mod diff;
pub mod query;
pub mod rng;
pub mod schema;
pub mod session;

pub use app::{App, AppInit};
pub use rng::{Ctx, Principal, Rng};
pub use session::{
    CommandRecord, EffectRecord, LogEntry, NodeCheck, OpReport, Session, TreeQuery, WaitReport,
    MAX_LOG_ENTRIES, MAX_SNAPSHOT_HISTORY,
};

// Re-export the core types most generated code touches through the runtime prelude.
pub use trel_core::*;
