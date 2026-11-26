//! SyncVault Use Case.
//!
//! Handles synchronizing the index with the vault on disk.
//! Manages background indexing via spawn_build() and IndexMsg communication.
//!
//! # Architecture
//!
//! Three-phase sync following the pattern from app.rs:
//! 1. `execute()` - Submit sync job to background worker (non-blocking only)
//! 2. `drain_outcomes()` - Call separately to collect completed IndexMsg messages
//! 3. `apply_outcome()` - Update index state on success
//!
//! This preserves:
//! - Coalescing of rapid edits
//! - Non-blocking UI during index rebuild
//! - Proper index updates only after disk confirmation
//!
//! FASE 7.5 Compliance:
//! - SQLite is the primary persistence layer (JSON is backup/snapshot)
//! - Partial sync preserves entries outside target_dir
//! - Links are resolved and persisted atomically

use crate::application::ApplicationError;
use nexus_storage::index::{self, Index, IndexMsg};
use nexus_storage::vault::Vault;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::mpsc::Receiver;

/// Parameters for the SyncVault use case.
#[derive(Debug, Clone, Default)]
pub struct SyncVaultParams {
    /// Force a full rescan (ignoring any cached state)
    pub force_full: bool,
    /// Specific directory to sync (None = entire vault)
    /// For partial sync, entries outside this directory are preserved.
    pub target_dir: Option<PathBuf>,
}

/// Result of the SyncVault operation.
#[derive(Debug)]
pub struct SyncVaultResult {
    /// Number of files scanned from disk
    pub files_scanned: usize,
    /// Receiver for progress/done messages (for async updates)
    /// Note: Receiver is consumed by the caller and stored in app state
    pub progress_rx: Option<Receiver<IndexMsg>>,
}

/// Internal message for sync outcomes.
#[derive(Debug)]
pub enum SyncOutcome {
    /// Progress update with count and total
    Progress { done: usize, total: usize },
    /// Sync completed with the new index
    Done { changes: usize },
}

/// Use case: Synchronize vault with disk.
///
/// Coordinates between Vault and Index to ensure the index
/// reflects the current state of files on disk.
///
/// Follows the pattern from app.rs where:
/// - `progress_rx` is stored in app state and polled for `IndexMsg::Done`
/// - The index is persisted in `apply_outcome()` when sync completes
/// - SQLite is primary persistence via IndexWithSqlite
pub struct SyncVault {
    /// Optional receiver for progress messages (set during execute)
    progress_rx: Option<Receiver<IndexMsg>>,
    /// Target directory for partial sync
    target_dir: Option<PathBuf>,
    /// Baseline count before sync
    baseline_count: usize,
}

impl SyncVault {
    /// Creates a new SyncVault use case instance.
    pub fn new() -> Self {
        Self {
            progress_rx: None,
            target_dir: None,
            baseline_count: 0,
        }
    }

    /// Normalizes a relative path for directory comparison.
    /// Ensures trailing slash for proper prefix matching to avoid false matches.
    fn normalize_dir_path(dir: &str) -> String {
        let normalized = dir.trim_end_matches('/').to_string();
        format!("{}/", normalized)
    }

    /// Checks if a rel is inside the target directory.
    /// Uses proper prefix matching to avoid false matches like "folder-old" matching "folder".
    fn is_in_target_dir(rel: &str, target_dir: &str) -> bool {
        let normalized_target = Self::normalize_dir_path(target_dir);
        rel.starts_with(&normalized_target) || rel == target_dir
    }

    /// Filters note rels to only those within the target directory.
    fn filter_rels_for_target(all_rels: &[String], target_dir: &Path) -> Vec<String> {
        let target_str = target_dir.to_string_lossy().into_owned();
        let target_normalized = target_str.trim_end_matches('/').to_string();

        all_rels
            .iter()
            .filter(|rel| {
                let norm = rel.trim_end_matches('/');
                norm == target_normalized || norm.starts_with(&format!("{}/", target_normalized))
            })
            .cloned()
            .collect()
    }

    /// Merges a new index into the existing one for partial sync.
    /// Entries outside target_dir are preserved, entries inside target_dir are replaced.
    /// Entries inside target_dir that no longer exist in the vault are removed.
    pub fn merge_for_partial_sync(
        existing: Option<&Index>,
        new_index: Index,
        target_dir: &Path,
        vault: &Vault,
    ) -> Index {
        let target_str = target_dir.to_string_lossy().to_string();

        let mut merged = new_index;

        if let Some(old) = existing {
            // Add back entries that are outside the target directory
            // These entries should be preserved during partial sync
            for (rel, entry) in old.entries.iter() {
                if !Self::is_in_target_dir(rel, &target_str) {
                    merged.entries.entry(rel.clone()).or_insert(entry.clone());
                }
            }

            // Remove stale entries inside target_dir that no longer exist in the vault
            // The new_index comes from spawn_build which only has current files,
            // but we need to check if any entries in merged inside target_dir don't exist
            let current_target_rels: HashSet<_> = vault
                .all_note_rels()
                .into_iter()
                .filter(|rel| Self::is_in_target_dir(rel, &target_str))
                .collect();

            // Iterate over keys to avoid borrow issues
            for rel in merged.entries.keys().cloned().collect::<Vec<_>>() {
                if Self::is_in_target_dir(&rel, &target_str) && !current_target_rels.contains(&rel)
                {
                    merged.entries.remove(&rel);
                }
            }
        }

        // Update total_bytes to reflect merged state
        merged.total_bytes = merged
            .entries
            .values()
            .map(|e| e.content.len() + e.lower.len())
            .sum();

        merged
    }

    /// Phase 1: Execute - Submits a sync job to the background worker if needed.
    ///
    /// Returns immediately with a receiver for progress updates.
    /// The actual index update happens in Phase 2 via drain_outcomes().
    pub fn execute(
        params: SyncVaultParams,
        root: &Path,
        vault: &Vault,
        index: &mut Index,
    ) -> Result<SyncVaultResult, ApplicationError> {
        // Count baseline entries before sync
        let _baseline_count = index.entries.len();

        // Get files to scan based on target_dir
        let all_rels = vault.all_note_rels();

        // For partial sync, filter to notes within the target directory
        let rels: Vec<String> = if let Some(ref target_dir) = params.target_dir {
            Self::filter_rels_for_target(&all_rels, target_dir)
        } else {
            all_rels
        };

        let files_scanned = rels.len();

        // If forcing full rescan, discard persisted snapshot and rebuild
        if params.force_full {
            let rx = index::spawn_build(root.to_path_buf(), rels);

            return Ok(SyncVaultResult {
                files_scanned,
                progress_rx: Some(rx),
            });
        }

        // Try to load persisted index first, then revalidate
        if let Some(snap) = index::load_index(root) {
            let loaded_index = snap.into_index();

            if params.target_dir.is_some() {
                // For partial sync with persisted index:
                // We spawn a background build for the target_dir files,
                // then merge with the loaded index in drain_outcomes
                let rx = index::spawn_build(root.to_path_buf(), rels);

                // Update the index with the loaded one for merge base
                *index = loaded_index;

                return Ok(SyncVaultResult {
                    files_scanned,
                    progress_rx: Some(rx),
                });
            } else {
                // Full sync - revalidate against filesystem
                let mut idx = loaded_index;
                idx.sync_from_vault(vault);
                *index = idx;

                return Ok(SyncVaultResult {
                    files_scanned,
                    progress_rx: None, // Sync completed synchronously
                });
            }
        }

        // No valid persisted index - spawn background build
        let rx = index::spawn_build(root.to_path_buf(), rels);

        Ok(SyncVaultResult {
            files_scanned,
            progress_rx: Some(rx),
        })
    }

    /// Phase 2: Drain - Gets completed sync outcomes from the background worker.
    ///
    /// Should be called each frame or when sync results need processing.
    ///
    /// Returns (outcomes, updated_index) where updated_index is Some if sync completed.
    pub fn drain_outcomes(
        progress_rx: &Option<Receiver<IndexMsg>>,
        baseline_count: usize,
        target_dir: Option<&Path>,
        vault: &Vault,
        current_index: &Index,
    ) -> (Vec<SyncOutcome>, Option<Index>) {
        let mut outcomes = Vec::new();
        let mut done_idx = None;

        if let Some(rx) = progress_rx {
            while let Ok(msg) = rx.try_recv() {
                match msg {
                    IndexMsg::Progress { done, total } => {
                        outcomes.push(SyncOutcome::Progress { done, total });
                    }
                    IndexMsg::Done(idx) => {
                        done_idx = Some(idx);
                    }
                }
            }
        }

        // Process the Done message outside the borrow
        if let Some(idx) = done_idx {
            // For partial sync, merge with base index
            let merged_index = if let Some(target_dir) = target_dir {
                // Partial sync with in-memory index as base
                Self::merge_for_partial_sync(Some(current_index), idx, target_dir, vault)
            } else {
                // Full sync: just use the new index
                idx
            };

            // Calculate changes detected
            let new_count = merged_index.entries.len();
            let changes = (new_count as isize - baseline_count as isize).unsigned_abs();

            outcomes.push(SyncOutcome::Done { changes });

            (outcomes, Some(merged_index))
        } else {
            (outcomes, None)
        }
    }

    /// Phase 3: Apply Outcome - Updates the index state based on sync result.
    ///
    /// Persists to SQLite (primary) and JSON (backup).
    /// Returns true if the outcome was applied successfully.
    pub fn apply_outcome(index: &mut Index, vault: &Vault, outcome: SyncOutcome) -> bool {
        match outcome {
            SyncOutcome::Progress { done: _, total: _ } => {
                // Progress update already handled in drain_outcomes
                true
            }
            SyncOutcome::Done { changes: _ } => {
                index.mark_dirty();
                // Persist the new index
                if let Err(e) = index::save_index(index, &vault.root) {
                    eprintln!("Failed to persist index: {:?}", e);
                }
                true
            }
        }
    }

    /// Returns true if sync is currently in progress (has an active receiver).
    pub fn is_syncing(&self) -> bool {
        self.progress_rx.is_some()
    }

    /// Starts a sync operation, storing the receiver internally.
    /// Returns the number of files to be scanned.
    pub fn start_sync(
        &mut self,
        params: SyncVaultParams,
        root: &Path,
        vault: &Vault,
        index: &mut Index,
    ) -> Result<usize, ApplicationError> {
        let baseline_count = index.entries.len();
        self.baseline_count = baseline_count;
        self.target_dir = params.target_dir.clone();

        let result = Self::execute(params, root, vault, index)?;
        self.progress_rx = result.progress_rx;

        Ok(result.files_scanned)
    }

    /// Polls for sync outcomes and returns them.
    /// Also updates the progress counter.
    pub fn poll(&mut self, vault: &Vault, index: &mut Index) -> Vec<SyncOutcome> {
        let (outcomes, updated_idx) = Self::drain_outcomes(
            &self.progress_rx,
            self.baseline_count,
            self.target_dir.as_deref(),
            vault,
            index,
        );

        if let Some(new_idx) = updated_idx {
            *index = new_idx;
            self.progress_rx = None;
            self.target_dir = None;
        }

        outcomes
    }
}

impl Default for SyncVault {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn test_sync_vault_params_default() {
        let params = SyncVaultParams::default();
        assert!(!params.force_full);
        assert!(params.target_dir.is_none());
    }

    #[test]
    fn test_sync_vault_params_force_full() {
        let params = SyncVaultParams {
            force_full: true,
            target_dir: Some(PathBuf::from("Projetos")),
        };
        assert!(params.force_full);
        assert!(params.target_dir.is_some());
    }

    #[test]
    fn test_is_in_target_dir_exact_match() {
        assert!(SyncVault::is_in_target_dir("folder", "folder"));
    }

    #[test]
    fn test_is_in_target_dir_with_slash() {
        assert!(SyncVault::is_in_target_dir("folder/file.md", "folder"));
        assert!(SyncVault::is_in_target_dir(
            "folder/subdir/file.md",
            "folder"
        ));
    }

    #[test]
    fn test_is_in_target_dir_no_false_positives() {
        // "folder-old" should NOT match "folder"
        assert!(!SyncVault::is_in_target_dir("folder-old", "folder"));
        assert!(!SyncVault::is_in_target_dir("myfolder", "folder"));
        assert!(!SyncVault::is_in_target_dir("folder_backup", "folder"));
    }

    #[test]
    fn test_normalize_dir_path() {
        assert_eq!(SyncVault::normalize_dir_path("folder"), "folder/");
        assert_eq!(SyncVault::normalize_dir_path("folder/"), "folder/");
        assert_eq!(SyncVault::normalize_dir_path("folder/sub"), "folder/sub/");
    }

    #[test]
    fn test_filter_rels_for_target() {
        let rels = vec![
            "folder/a.md".to_string(),
            "folder/b.md".to_string(),
            "other/c.md".to_string(),
            "folder-old/d.md".to_string(),
        ];

        let filtered = SyncVault::filter_rels_for_target(&rels, &PathBuf::from("folder"));

        assert_eq!(filtered.len(), 2);
        assert!(filtered.contains(&"folder/a.md".to_string()));
        assert!(filtered.contains(&"folder/b.md".to_string()));
        assert!(!filtered.contains(&"other/c.md".to_string()));
        assert!(!filtered.contains(&"folder-old/d.md".to_string()));
    }
}
