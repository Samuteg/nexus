//! Search Service - Note search and backlink operations.
//!
//! Provides search functionality using the IndexRepository.

use nexus_storage::{Backlink, IndexRepository, SearchHit, VaultRepository};

/// SearchService provides search and link analysis functionality.
pub struct SearchService<I>
where
    I: IndexRepository,
{
    index: I,
}

impl<I> SearchService<I>
where
    I: IndexRepository,
{
    /// Creates a new SearchService with the given index.
    pub fn new(index: I) -> Self {
        Self { index }
    }

    /// Searches for notes matching the query.
    /// Returns up to `limit` results, sorted by relevance.
    pub fn search(&mut self, query: &str, limit: usize) -> Vec<SearchHit> {
        self.index.search(query, limit)
    }

    /// Gets backlinks for a specific note (notes that link to it).
    pub fn backlinks(&self, vault: &dyn VaultRepository, rel: &str) -> Vec<Backlink> {
        self.index.backlinks(vault, rel)
    }

    /// Gets outgoing links from a specific note (notes it links to).
    pub fn outgoing(
        &self,
        vault: &dyn VaultRepository,
        rel: &str,
    ) -> Vec<(String, Option<String>)> {
        self.index.outgoing(vault, rel)
    }

    /// Returns all unique tags in the vault.
    pub fn all_tags(&self) -> Vec<(String, usize)> {
        self.index.all_tags()
    }

    /// Returns an iterator over all indexed notes.
    pub fn all_notes(&self) -> Vec<String> {
        self.index
            .snapshot()
            .map(|s| s.entries.iter().map(|e| e.rel.clone()).collect())
            .unwrap_or_default()
    }
}
