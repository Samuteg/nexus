//! CreateNote Use Case.
//!
//! Handles creating a new note with the given name and initial content.

use crate::application::use_cases::UseCase;
use crate::application::ApplicationError;
use nexus_storage::{IndexRepository, VaultRepository};
use std::path::PathBuf;

/// Parameters for the CreateNote use case.
#[derive(Debug, Clone)]
pub struct CreateNoteParams {
    /// Parent directory for the new note (empty = vault root)
    pub parent_dir: String,
    /// Base name for the note (without extension)
    pub name: String,
    /// Initial content (default: empty)
    pub initial_content: String,
    /// Append number on collision (default: true)
    pub handle_collision: bool,
}

impl CreateNoteParams {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            parent_dir: String::new(),
            name: name.into(),
            initial_content: String::new(),
            handle_collision: true,
        }
    }
}

/// Result of the CreateNote operation.
#[derive(Debug)]
pub struct CreateNoteResult {
    /// Relative path of the created note
    pub rel: String,
    /// Full path to the created note
    pub full_path: PathBuf,
}

/// Use case: Create a new note.
pub struct CreateNote<V, I>
where
    V: VaultRepository,
    I: IndexRepository,
{
    vault: V,
    index: I,
}

impl<V, I> CreateNote<V, I>
where
    V: VaultRepository,
    I: IndexRepository,
{
    pub fn new(vault: V, index: I) -> Self {
        Self { vault, index }
    }
}

impl<V, I> UseCase<CreateNoteParams, CreateNoteResult> for CreateNote<V, I>
where
    V: VaultRepository,
    I: IndexRepository,
{
    fn execute(&mut self, params: CreateNoteParams) -> Result<CreateNoteResult, ApplicationError> {
        let rel = self.vault.create_note(&params.parent_dir, &params.name)?;
        self.index.upsert(&rel, &params.initial_content);

        Ok(CreateNoteResult {
            rel: rel.clone(),
            full_path: self.vault.root().join(&rel),
        })
    }
}
