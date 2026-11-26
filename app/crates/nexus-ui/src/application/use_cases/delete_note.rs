//! DeleteNote Use Case.
//!
//! Handles deleting (trashing) a note.

use crate::application::use_cases::UseCase;
use crate::application::ApplicationError;
use nexus_storage::{IndexRepository, VaultRepository};

/// Parameters for the DeleteNote use case.
#[derive(Debug, Clone)]
pub struct DeleteNoteParams {
    /// Relative path of the note to delete
    pub rel: String,
    /// Force permanent deletion (bypass trash)
    pub permanent: bool,
}

impl DeleteNoteParams {
    pub fn trash(rel: impl Into<String>) -> Self {
        Self {
            rel: rel.into(),
            permanent: false,
        }
    }

    pub fn permanent(rel: impl Into<String>) -> Self {
        Self {
            rel: rel.into(),
            permanent: true,
        }
    }
}

/// Result of the DeleteNote operation.
#[derive(Debug)]
pub struct DeleteNoteResult {
    /// The relative path that was deleted
    pub rel: String,
    /// Was the note permanently deleted?
    pub permanent: bool,
}

/// Use case: Delete or trash a note.
pub struct DeleteNote<V, I>
where
    V: VaultRepository,
    I: IndexRepository,
{
    vault: V,
    index: I,
}

impl<V, I> DeleteNote<V, I>
where
    V: VaultRepository,
    I: IndexRepository,
{
    pub fn new(vault: V, index: I) -> Self {
        Self { vault, index }
    }
}

impl<V, I> UseCase<DeleteNoteParams, DeleteNoteResult> for DeleteNote<V, I>
where
    V: VaultRepository,
    I: IndexRepository,
{
    fn execute(&mut self, params: DeleteNoteParams) -> Result<DeleteNoteResult, ApplicationError> {
        if params.permanent {
            // Permanent deletion - just remove from index
            // In a real implementation, this would delete the file
            self.index.remove(&params.rel);
        } else {
            // Move to trash via vault
            self.vault.trash(&params.rel)?;
            self.index.remove(&params.rel);
        }

        Ok(DeleteNoteResult {
            rel: params.rel,
            permanent: params.permanent,
        })
    }
}
