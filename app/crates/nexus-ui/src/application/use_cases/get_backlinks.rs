//! GetBacklinks Use Case.
//!
//! Handles getting backlinks for a note (notes that link to it).

use crate::application::use_cases::UseCase;
use crate::application::ApplicationError;
use nexus_storage::{Backlink, IndexRepository, VaultRepository};

/// Parameters for the GetBacklinks use case.
#[derive(Debug, Clone)]
pub struct GetBacklinksParams {
    /// Relative path of the note
    pub rel: String,
    /// Limit number of backlinks to return (0 = all)
    pub limit: usize,
}

impl GetBacklinksParams {
    pub fn for_note(rel: impl Into<String>) -> Self {
        Self {
            rel: rel.into(),
            limit: 0,
        }
    }

    pub fn limited(rel: impl Into<String>, limit: usize) -> Self {
        Self {
            rel: rel.into(),
            limit,
        }
    }
}

/// Result of the GetBacklinks operation.
#[derive(Debug)]
pub struct GetBacklinksResult {
    /// Backlinks for the note
    pub backlinks: Vec<Backlink>,
    /// Number of total backlinks (before limiting)
    pub total_count: usize,
}

/// Use case: Get backlinks for a note.
///
/// Takes both an Index and a Vault reference because backlinks
/// resolution requires file system access.
pub struct GetBacklinks<V, I>
where
    V: VaultRepository,
    I: IndexRepository,
{
    vault: V,
    index: I,
}

impl<V, I> GetBacklinks<V, I>
where
    V: VaultRepository,
    I: IndexRepository,
{
    pub fn new(vault: V, index: I) -> Self {
        Self { vault, index }
    }
}

impl<V, I> UseCase<GetBacklinksParams, GetBacklinksResult> for GetBacklinks<V, I>
where
    V: VaultRepository,
    I: IndexRepository,
{
    fn execute(
        &mut self,
        params: GetBacklinksParams,
    ) -> Result<GetBacklinksResult, ApplicationError> {
        let backlinks = self.index.backlinks(&self.vault, &params.rel);

        let total = backlinks.len();

        let backlinks = if params.limit > 0 {
            backlinks.into_iter().take(params.limit).collect()
        } else {
            backlinks
        };

        Ok(GetBacklinksResult {
            backlinks,
            total_count: total,
        })
    }
}
