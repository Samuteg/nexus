//! OpenNote Use Case.
//!
//! Handles opening an existing note and loading its content.

use crate::application::use_cases::UseCase;
use crate::application::ApplicationError;
use nexus_storage::{IndexRepository, IndexedNote, VaultRepository};

/// Parameters for the OpenNote use case.
#[derive(Debug, Clone)]
pub struct OpenNoteParams {
    /// Relative path of the note to open
    pub rel: String,
    /// Optional line number to position cursor
    pub line: Option<usize>,
    /// Whether to select all text
    pub select_all: bool,
}

impl OpenNoteParams {
    pub fn at(rel: impl Into<String>) -> Self {
        Self {
            rel: rel.into(),
            line: None,
            select_all: false,
        }
    }

    pub fn at_line(rel: impl Into<String>, line: usize) -> Self {
        Self {
            rel: rel.into(),
            line: Some(line),
            select_all: false,
        }
    }
}

/// Result of the OpenNote operation.
#[derive(Debug)]
pub struct OpenNoteResult {
    /// Content of the note
    pub content: String,
    /// Metadata from the index (title, mtime, etc.)
    pub metadata: Option<IndexedNote>,
    /// Line to position cursor on
    pub cursor_line: Option<usize>,
}

/// Use case: Open a note.
pub struct OpenNote<V, I>
where
    V: VaultRepository,
    I: IndexRepository,
{
    vault: V,
    index: I,
}

impl<V, I> OpenNote<V, I>
where
    V: VaultRepository,
    I: IndexRepository,
{
    pub fn new(vault: V, index: I) -> Self {
        Self { vault, index }
    }
}

impl<V, I> UseCase<OpenNoteParams, OpenNoteResult> for OpenNote<V, I>
where
    V: VaultRepository,
    I: IndexRepository,
{
    fn execute(&mut self, params: OpenNoteParams) -> Result<OpenNoteResult, ApplicationError> {
        let content = self.vault.load(&params.rel)?;
        let metadata = self.index.get(&params.rel).cloned();

        Ok(OpenNoteResult {
            content,
            metadata,
            cursor_line: params.line,
        })
    }
}
