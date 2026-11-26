//! MoveNote Use Case.
//!
//! Handles moving a note to a different directory.

use crate::application::use_cases::UseCase;
use crate::application::ApplicationError;
use nexus_storage::{IndexRepository, VaultRepository};

/// Parameters for the MoveNote use case.
#[derive(Debug, Clone)]
pub struct MoveNoteParams {
    /// Current relative path of the note
    pub rel: String,
    /// Target parent directory (empty = root)
    pub target_parent: String,
    /// New name for the note (optional, defaults to current name)
    pub new_name: Option<String>,
}

impl MoveNoteParams {
    pub fn to_dir(rel: impl Into<String>, target_parent: impl Into<String>) -> Self {
        Self {
            rel: rel.into(),
            target_parent: target_parent.into(),
            new_name: None,
        }
    }

    pub fn to(
        rel: impl Into<String>,
        target_parent: impl Into<String>,
        new_name: impl Into<String>,
    ) -> Self {
        Self {
            rel: rel.into(),
            target_parent: target_parent.into(),
            new_name: Some(new_name.into()),
        }
    }
}

/// Result of the MoveNote operation.
#[derive(Debug)]
pub struct MoveNoteResult {
    /// Original relative path
    pub old_rel: String,
    /// New relative path
    pub new_rel: String,
}

/// Use case: Move a note to a different directory.
pub struct MoveNote<V, I>
where
    V: VaultRepository,
    I: IndexRepository,
{
    vault: V,
    index: I,
}

impl<V, I> MoveNote<V, I>
where
    V: VaultRepository,
    I: IndexRepository,
{
    pub fn new(vault: V, index: I) -> Self {
        Self { vault, index }
    }

    fn compute_new_rel(
        &self,
        old_rel: &str,
        target_parent: &str,
        new_name: Option<&str>,
    ) -> String {
        let name = new_name
            .and_then(|n| n.strip_suffix(".md"))
            .unwrap_or(old_name(old_rel));

        if target_parent.is_empty() {
            format!("{}.md", name)
        } else {
            format!("{}/{}.md", target_parent, name)
        }
    }
}

fn old_name(rel: &str) -> &str {
    rel.rsplit('/').next().unwrap_or(rel)
}

impl<V, I> UseCase<MoveNoteParams, MoveNoteResult> for MoveNote<V, I>
where
    V: VaultRepository,
    I: IndexRepository,
{
    fn execute(&mut self, params: MoveNoteParams) -> Result<MoveNoteResult, ApplicationError> {
        let new_rel = self.compute_new_rel(
            &params.rel,
            &params.target_parent,
            params.new_name.as_deref(),
        );

        // Rename via vault (handles file system)
        self.vault.rename(&params.rel, &new_rel)?;

        // Update index
        self.index.rename(&params.rel, &new_rel);

        Ok(MoveNoteResult {
            old_rel: params.rel,
            new_rel,
        })
    }
}
