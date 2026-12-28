pub mod ai;
pub mod db;
pub mod focus;
#[cfg(feature = "sync-http")]
pub mod integrations;
pub mod jedi;
pub mod mcp;
pub mod models;
pub mod recurrence;
pub mod smart_date;
pub mod stats;
#[cfg(feature = "sync-http")]
pub mod sync_client;
#[cfg(feature = "sync-http")]
pub mod telegram;
pub mod vault;

pub use db::Database;
pub use focus::{
    FocusCompletionEvent, FocusConfig, FocusMode, FocusPhase, FocusSignal, FocusSnapshot,
    FocusStateMachine, FocusTransition, PersistedFocusState,
};
pub use models::*;
