//! `trel-runtime`: the deterministic headless runtime. Pure state transitions, intent
//! invocation, semantic actions, effects, event log, virtual clock, undo and observation.

pub mod app;
pub mod diff;
pub mod query;
pub mod rng;
pub mod schema;
pub mod session;
pub mod view;

pub use app::{App, AppInit};
pub use rng::{Ctx, Principal, Rng};
pub use session::{
    load_checkpoint, CheckpointFrame, CheckpointSnapshot, CommandRecord, EffectRecord, LogEntry,
    NodeCheck, OpReport, Session, SessionCheckpoint, SessionConfig, SignalEvent, TimerEntry,
    TreeQuery, WaitReport, MAX_LOG_ENTRIES, MAX_SIGNAL_BATCH, MAX_SIGNAL_HOPS, MAX_SIGNAL_NAME_LEN,
    MAX_SNAPSHOT_HISTORY, MAX_UNDO_ENTRIES, SESSION_CHECKPOINT_VERSION,
};
pub use view::{
    child_path, children_ids_match, node_at_path, push_enabled_override, push_node_enabled,
    push_node_updates, push_reconcile_children, push_subtree_enabled, ViewCache, ViewCacheStats,
};

// Re-export the core types most generated code touches through the runtime prelude.
pub use trel_core::*;
// Storage abstraction types used by generated store hooks (`App::load_from_store` /
// `save_to_store`, `AppInit::store_config`) and prelude users.
pub use trel_store::{Store, StoreBackend, StoreConfig, StoreError};
