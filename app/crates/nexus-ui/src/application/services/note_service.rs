//! Note Service - Core note operations.
//!
//! Coordinates between Vault, SaveQueue, and Index repositories.
//! Provides the business logic for creating, opening, saving, and managing notes.

use nexus_storage::{IndexRepository, SaveJob, SaveOutcome, SaveQueueRepository, VaultRepository};
use std::path::Path;

/// Errors that can occur in note operations
#[derive(Debug)]
pub enum NoteError {
    Vault(String),
    Index(String),
    SaveQueue(String),
    Io(std::io::Error),
}

impl std::fmt::Display for NoteError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            NoteError::Vault(e) => write!(f, "Vault error: {e}"),
            NoteError::Index(e) => write!(f, "Index error: {e}"),
            NoteError::SaveQueue(e) => write!(f, "SaveQueue error: {e}"),
            NoteError::Io(e) => write!(f, "IO error: {e}"),
        }
    }
}

impl std::error::Error for NoteError {}

impl From<std::io::Error> for NoteError {
    fn from(e: std::io::Error) -> Self {
        NoteError::Io(e)
    }
}

impl From<nexus_storage::repository::RepositoryError> for NoteError {
    fn from(e: nexus_storage::repository::RepositoryError) -> Self {
        use nexus_storage::repository::RepositoryError;
        match e {
            RepositoryError::Vault(s) => NoteError::Vault(s),
            RepositoryError::Index(s) => NoteError::Index(s),
            RepositoryError::SaveQueue(s) => NoteError::SaveQueue(s),
            RepositoryError::Settings(s) => NoteError::Vault(s),
            RepositoryError::Io(io) => NoteError::Io(io),
            RepositoryError::Sqlite(s) => NoteError::Index(s.to_string()),
            RepositoryError::Serde(s) => NoteError::Index(s.to_string()),
            RepositoryError::LockPoison => NoteError::Index("Lock poison".to_string()),
        }
    }
}

/// NoteService coordinates note operations across Vault, Index, and SaveQueue.
///
/// # Type Parameters
/// * `V` - VaultRepository implementation
/// * `Q` - SaveQueueRepository implementation
/// * `I` - IndexRepository implementation
///
/// # Example
/// ```ignore
/// let vault = Vault::open(path)?;
/// let save_queue = SaveWorker::spawn();
/// let index = Index::default();
/// let service = NoteService::new(vault, save_queue, index);
/// ```
pub struct NoteService<V, Q, I>
where
    V: VaultRepository,
    Q: SaveQueueRepository,
    I: IndexRepository,
{
    vault: V,
    save_queue: Q,
    index: I,
}

impl<V, Q, I> NoteService<V, Q, I>
where
    V: VaultRepository,
    Q: SaveQueueRepository,
    I: IndexRepository,
{
    /// Creates a new NoteService with the given repository implementations.
    pub fn new(vault: V, save_queue: Q, index: I) -> Self {
        Self {
            vault,
            save_queue,
            index,
        }
    }

    /// Returns a reference to the underlying vault.
    pub fn vault(&self) -> &V {
        &self.vault
    }

    /// Returns a reference to the index.
    pub fn index(&self) -> &I {
        &self.index
    }

    /// Returns a reference to the save queue.
    pub fn save_queue(&self) -> &Q {
        &self.save_queue
    }

    /// Creates a new note with the given name and initial content.
    /// Returns the relative path of the created note.
    pub fn create_note(&mut self, name: &str, content: &str) -> Result<String, NoteError> {
        let rel = self.vault.create_note("", name)?;
        self.index.upsert(&rel, content);
        Ok(rel)
    }

    /// Opens an existing note, returning its content.
    pub fn open_note(&self, rel: &str) -> Result<String, NoteError> {
        Ok(self.vault.load(rel)?)
    }

    /// Submits a save job to the background worker.
    /// Returns the outcome when complete (non-blocking submission).
    pub fn submit_save(&mut self, job: SaveJob) {
        // Submit to background writer; index update happens in apply_save_outcome()
        self.save_queue.submit(job);
    }

    /// Drains completed save outcomes from the background worker.
    /// Returns all outcomes that have completed since last call.
    pub fn drain_outcomes(&mut self) -> Vec<SaveOutcome> {
        self.save_queue.drain()
    }

    /// Applies a save outcome by updating the index if successful.
    /// This must be called after drain_outcomes() to update state.
    pub fn apply_outcome(&mut self, rel: &str, outcome: SaveOutcome) -> bool {
        match &outcome {
            SaveOutcome::Success { .. } => {
                self.index.upsert(rel, outcome.text());
                true
            }
            SaveOutcome::Error { .. } => false,
            SaveOutcome::Conflict { .. } => false,
        }
    }

    /// Cancels any pending save for the given note.
    pub fn cancel_save(&self, rel: &str) {
        self.save_queue.cancel(self.vault.root(), rel);
    }

    /// Flushes pending saves and shuts down the worker.
    pub fn flush_and_shutdown(self) -> Vec<SaveOutcome> {
        Box::new(self.save_queue).shutdown_box()
    }

    /// Renames a note from old_rel to new_rel.
    pub fn rename_note(&mut self, old_rel: &str, new_rel: &str) -> Result<(), NoteError> {
        self.vault.rename(old_rel, new_rel)?;
        self.index.rename(old_rel, new_rel);
        Ok(())
    }

    /// Removes a note (moves to trash).
    pub fn delete_note(&mut self, rel: &str) -> Result<(), NoteError> {
        self.vault.trash(rel)?;
        self.index.remove(rel);
        Ok(())
    }

    /// Syncs the index from the vault (full rescan).
    pub fn sync(&mut self) {
        self.index.sync_from_vault(&self.vault);
    }

    /// Marks the index as dirty, triggering a save on next idle.
    pub fn mark_dirty(&mut self) {
        self.index.mark_dirty();
    }

    /// Returns the vault root path.
    pub fn root(&self) -> &Path {
        self.vault.root()
    }
}

#[cfg(test)]
mod tests {
    // Tests would go here
    // Currently no active tests in this module
}
