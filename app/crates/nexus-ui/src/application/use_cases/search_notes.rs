//! SearchNotes Use Case.
//!
//! Handles searching for notes matching a query.

use crate::application::use_cases::UseCase;
use crate::application::ApplicationError;
use nexus_storage::{IndexRepository, SearchHit};

/// Parameters for the SearchNotes use case.
#[derive(Debug, Clone)]
pub struct SearchNotesParams {
    /// Search query string
    pub query: String,
    /// Maximum number of results to return
    pub limit: usize,
    /// Search in specific directory (empty = all notes)
    pub scope: Option<String>,
}

impl SearchNotesParams {
    pub fn query(query: impl Into<String>) -> Self {
        Self {
            query: query.into(),
            limit: 50,
            scope: None,
        }
    }

    pub fn with_limit(query: impl Into<String>, limit: usize) -> Self {
        Self {
            query: query.into(),
            limit,
            scope: None,
        }
    }

    pub fn in_scope(query: impl Into<String>, scope: impl Into<String>) -> Self {
        Self {
            query: query.into(),
            limit: 50,
            scope: Some(scope.into()),
        }
    }
}

/// Result of the SearchNotes operation.
#[derive(Debug)]
pub struct SearchNotesResult {
    /// Search hits matching the query
    pub hits: Vec<SearchHit>,
    /// Whether the query was empty
    pub was_empty: bool,
}

/// Use case: Search for notes.
pub struct SearchNotes<I>
where
    I: IndexRepository,
{
    index: I,
}

impl<I> SearchNotes<I>
where
    I: IndexRepository,
{
    pub fn new(index: I) -> Self {
        Self { index }
    }
}

impl<I> UseCase<SearchNotesParams, SearchNotesResult> for SearchNotes<I>
where
    I: IndexRepository,
{
    fn execute(
        &mut self,
        params: SearchNotesParams,
    ) -> Result<SearchNotesResult, ApplicationError> {
        let was_empty = params.query.trim().is_empty();

        let hits = if was_empty {
            Vec::new()
        } else {
            self.index.search(&params.query, params.limit)
        };

        // Filter by scope if provided
        let hits = if let Some(ref scope) = params.scope {
            hits.into_iter()
                .filter(|h| h.rel.starts_with(scope))
                .take(params.limit)
                .collect()
        } else {
            hits
        };

        Ok(SearchNotesResult { hits, was_empty })
    }
}
