//! RenameNote Use Case.
//!
//! Handles renaming or archiving a note.

use crate::application::use_cases::UseCase;
use crate::application::ApplicationError;
use nexus_storage::{IndexRepository, VaultRepository};

/// Parameters for the RenameNote use case.
#[derive(Debug, Clone)]
pub struct RenameNoteParams {
    /// Current relative path of the note
    pub old_rel: String,
    /// New relative path for the note
    pub new_rel: String,
    /// Archive instead of rename (move to trash)
    pub archive: bool,
}

impl RenameNoteParams {
    pub fn rename(old_rel: impl Into<String>, new_rel: impl Into<String>) -> Self {
        Self {
            old_rel: old_rel.into(),
            new_rel: new_rel.into(),
            archive: false,
        }
    }

    pub fn archive(rel: impl Into<String>) -> Self {
        Self {
            old_rel: rel.into(),
            new_rel: String::new(),
            archive: true,
        }
    }
}

/// Result of the RenameNote operation.
#[derive(Debug)]
pub struct RenameNoteResult {
    /// Old relative path (for updating open tabs)
    pub old_rel: String,
    /// New relative path
    pub new_rel: String,
    /// Title extracted from the new name
    pub new_title: String,
}

/// Use case: Rename or archive a note.
pub struct RenameNote<V, I>
where
    V: VaultRepository,
    I: IndexRepository,
{
    vault: V,
    index: I,
}

impl<V, I> RenameNote<V, I>
where
    V: VaultRepository,
    I: IndexRepository,
{
    pub fn new(vault: V, index: I) -> Self {
        Self { vault, index }
    }
}

impl<V, I> UseCase<RenameNoteParams, RenameNoteResult> for RenameNote<V, I>
where
    V: VaultRepository,
    I: IndexRepository,
{
    fn execute(&mut self, params: RenameNoteParams) -> Result<RenameNoteResult, ApplicationError> {
        let new_rel = if params.archive {
            self.vault.trash(&params.old_rel)?;
            self.index.remove(&params.old_rel);
            params.old_rel.clone()
        } else {
            self.vault.rename(&params.old_rel, &params.new_rel)?;
            self.index.rename(&params.old_rel, &params.new_rel);
            params.new_rel.clone()
        };

        let new_title = new_rel
            .rsplit('/')
            .next()
            .unwrap_or(&new_rel)
            .trim_end_matches(".md")
            .trim_end_matches(".markdown")
            .to_string();

        Ok(RenameNoteResult {
            old_rel: params.old_rel,
            new_rel,
            new_title,
        })
    }
}
