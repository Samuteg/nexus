//! Application use cases.
//!
//! Only the conflict resolver lives here. The remaining use cases from the
//! original FASE 7.2 proposal were never wired into `NexusApp`; their logic
//! lives in `app.rs` (workspace coordination) and in the storage layer
//! (`SaveWorker`). Removing them keeps the architecture honest.

mod resolve_conflict;

pub use resolve_conflict::{
    ConflictResolutionPrompt, ConflictResolver, ResolutionChoice, ResolutionResult,
};

// Re-export SaveWorker and SaveOutcome for convenience.
pub use nexus_storage::save_queue::{SaveOutcome, SaveWorker};
