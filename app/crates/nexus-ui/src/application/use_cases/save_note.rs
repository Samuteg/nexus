//! SaveNote Use Case.
//!
//! Handles saving a note to disk, coordinating between:
//! - Vault (file I/O)
//! - SaveQueue (background writing with coalescing)
//! - Index (search indexing)
//!
//! # Architecture
//!
//! Three-phase save following the pattern from app.rs:
//! 1. `execute()` - Submit save job to background worker (non-blocking only)
//! 2. `drain_outcomes()` - Call separately to collect completed outcomes
//! 3. `apply_outcome()` - Update index and UI state on success
//!
//! This separation preserves:
//! - Coalescing of rapid edits
//! - Non-blocking UI during save
//! - Proper index updates only after disk confirmation

use crate::application::ApplicationError;
use nexus_storage::index::Index;
use nexus_storage::save_queue::SaveWorker;
use nexus_storage::save_queue::{SaveJob, SaveOutcome};
use nexus_storage::vault::{recovery_key, Vault};
use std::path::Path;

/// Parameters for the SaveNote use case.
///
/// Constructed from tab state when user saves or auto-saves.
#[derive(Debug, Clone)]
pub struct SaveNoteParams {
    /// Relative path of the note within the vault
    pub rel: String,
    /// Full content of the note (after typing)
    pub content: String,
    /// Optional title override (defaults to filename)
    pub title: Option<String>,
    /// Line range that changed (for incremental updates)
    pub lines_changed: Option<(usize, usize)>,
    /// Character range that changed (for cursor/selection tracking)
    pub char_range_changed: Option<(usize, usize)>,
    /// True for autosave, false for explicit user save
    pub is_autosave: bool,
    /// Whether to check for external modifications before saving
    pub detect_conflicts: bool,
}

impl SaveNoteParams {
    /// Creates a new SaveNoteParams from tab contents.
    pub fn from_tab(rel: String, content: String, is_autosave: bool) -> Self {
        Self {
            rel,
            content,
            title: None,
            lines_changed: None,
            char_range_changed: None,
            is_autosave,
            detect_conflicts: true,
        }
    }

    /// Creates a SaveJob for the SaveQueue with proper timing.
    pub fn into_save_job(self, root: &Path) -> SaveJob {
        SaveJob {
            root: root.to_path_buf(),
            rel: self.rel,
            text: self.content,
            // Sync to disk for explicit saves; defer for autosave
            sync: !self.is_autosave,
        }
    }
}

/// Result of the SaveNote operation.
///
/// Indicates the save was submitted successfully.
/// Outcomes are retrieved via `drain_outcomes()` for async handling.
#[derive(Debug)]
pub struct SaveNoteResult {
    /// Whether the operation was submitted successfully
    pub submitted: bool,
}

/// Use case: Save a note to disk.
///
/// Coordinates between Vault, SaveQueue, and Index to persist a note.
/// Handles coalescing, recovery, and provides async save with polling.
pub struct SaveNote {
    _marker: std::marker::PhantomData<()>,
}

impl SaveNote {
    /// Creates a new SaveNote use case instance.
    pub fn new() -> Self {
        Self {
            _marker: std::marker::PhantomData,
        }
    }

    /// Phase 1: Execute - Submits a save job to the background worker.
    ///
    /// Returns immediately after submission. Outcomes are processed via
    /// `poll_saves()` which drains completed saves and applies them.
    pub fn submit(
        params: SaveNoteParams,
        root: &Path,
        save_queue: &SaveWorker,
    ) -> Result<(), ApplicationError> {
        let job = params.into_save_job(root);
        save_queue.submit(job);
        Ok(())
    }

    /// Phase 2: Drain - Gets completed save outcomes from the background worker.
    pub fn drain_outcomes(save_queue: &SaveWorker) -> Vec<SaveOutcome> {
        save_queue.drain()
    }

    /// Phase 3: Apply Outcome - Updates the index and vault state based on outcome.
    ///
    /// Returns true if the outcome was applied successfully.
    pub fn apply_outcome(
        index: &mut Index,
        vault: &Vault,
        outcome: &SaveOutcome,
        _active_tab_idx: Option<usize>,
    ) -> bool {
        match outcome {
            SaveOutcome::Success { .. } => {
                index.upsert(outcome.rel(), outcome.text());
                index.mark_dirty();

                // Remove recovery file on successful save
                let _ = std::fs::remove_file(
                    vault
                        .root
                        .join(nexus_storage::vault::APP_FOLDER)
                        .join("recovery")
                        .join(format!("{}.md", recovery_key(outcome.rel()))),
                );

                true
            }
            SaveOutcome::Error { .. } => false,
            SaveOutcome::Conflict { .. } => {
                // Conflict handling is done in app.rs via check_external_changes
                false
            }
        }
    }

    /// Processes all pending outcomes from the save queue and applies them.
    /// Returns the outcomes for external processing.
    pub fn poll_saves(
        _index: &mut Index,
        _vault: &Vault,
        save_queue: &SaveWorker,
        _active_tab_idx: Option<usize>,
    ) -> Vec<SaveOutcome> {
        Self::drain_outcomes(save_queue)
    }
}

impl Default for SaveNote {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn test_save_note_params_creation() {
        let params = SaveNoteParams::from_tab("test.md".to_string(), "content".to_string(), true);
        assert_eq!(params.rel, "test.md");
        assert_eq!(params.content, "content");
        assert!(params.is_autosave);

        // When converted to SaveJob, autosave gets sync=false
        let job = params.into_save_job(&PathBuf::from("/vault".to_string()));
        assert!(!job.sync);
    }

    #[test]
    fn test_save_note_params_explicit_save_sync() {
        let params = SaveNoteParams {
            rel: "note.md".to_string(),
            content: "content".to_string(),
            title: None,
            lines_changed: None,
            char_range_changed: None,
            is_autosave: false,
            detect_conflicts: true,
        };

        let job = params.into_save_job(&PathBuf::from("/vault".to_string()));
        assert!(job.sync); // Explicit saves sync to disk
    }
}
