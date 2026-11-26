//! Application Use Cases.
//!
//! Each use case represents a specific business operation.
//! They coordinate services and handle the complete flow of an action.
//!
//! Priority order based on FASE 7.2:
//! 1. SaveNote (Critical)
//! 2. SyncVault (Critical)
//! 3. OpenNote (High)
//! 4. CreateNote (High)
//! 5. SearchNotes (High)
//! 6. RenameNote (High)
//! 7. MoveNote (Medium)
//! 8. DeleteNote (Medium)
//! 9. GetBacklinks (Medium)
//! 10. ManageVault
//! 11. ResolveConflict (Medium) - Handle save-time merge conflicts

mod create_note;
mod delete_note;
mod get_backlinks;
mod manage_vault;
mod move_note;
mod open_note;
mod rename_note;
mod resolve_conflict;
mod save_note;
mod search_notes;
mod sync_vault;

pub use create_note::CreateNote;
pub use delete_note::DeleteNote;
pub use get_backlinks::GetBacklinks;
pub use manage_vault::ManageVault;
pub use move_note::MoveNote;
pub use open_note::OpenNote;
pub use rename_note::RenameNote;
pub use resolve_conflict::{
    ConflictResolutionPrompt, ConflictResolver, ResolutionChoice, ResolutionResult,
};
pub use save_note::{SaveNote, SaveNoteParams, SaveNoteResult};
pub use search_notes::SearchNotes;
pub use sync_vault::{SyncOutcome, SyncVault, SyncVaultParams, SyncVaultResult};

// Re-export SaveWorker and SaveOutcome for convenience
pub use nexus_storage::save_queue::{SaveOutcome, SaveWorker};

use super::ApplicationError;

/// Common trait for all use cases.
///
/// # Type Parameters
/// * `P` - Input parameters for the use case
/// * `O` - Output/result type from the use case
pub trait UseCase<P, O> {
    /// Execute the use case with the given parameters, using the repositories
    /// directly for coordination. The use case may return additional channels
    /// or state that needs to be stored in app state.
    fn execute(&mut self, params: P) -> Result<O, ApplicationError>;
}
