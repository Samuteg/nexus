//! Repository traits and factories for nexus-storage.
//!
//! This module defines the contracts between the application layer (nexus-ui)
//! and the concrete persistence implementations. It is part of ETAPA 4.1
//! refactoring to reduce coupling.
//!
//! Validation infrastructure for FASE B.5 — NOT YET USED IN PRODUCTION.

use crate::index::IndexSnapshot;
use crate::{
    Backlink, IndexMsg, IndexedNote, NoteMeta, SaveJob, SaveOutcome, SearchHit, ThemeMode,
    TreeNode, WorkspaceState,
};
use std::path::Path;

/// Unified error type for repository operations.
#[derive(Debug)]
pub enum RepositoryError {
    Vault(String),
    Index(String),
    SaveQueue(String),
    Settings(String),
    Io(std::io::Error),
    Sqlite(rusqlite::Error),
    Serde(serde_json::Error),
    LockPoison,
}

impl std::fmt::Display for RepositoryError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RepositoryError::Vault(e) => write!(f, "Vault error: {e}"),
            RepositoryError::Index(e) => write!(f, "Index error: {e}"),
            RepositoryError::SaveQueue(e) => write!(f, "SaveQueue error: {e}"),
            RepositoryError::Settings(e) => write!(f, "Settings error: {e}"),
            RepositoryError::Io(e) => write!(f, "IO error: {e}"),
            RepositoryError::Sqlite(e) => write!(f, "SQLite error: {e}"),
            RepositoryError::Serde(e) => write!(f, "Serde error: {e}"),
            RepositoryError::LockPoison => write!(f, "Lock poisoning occurred"),
        }
    }
}

impl std::error::Error for RepositoryError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            RepositoryError::Io(e) => Some(e),
            _ => None,
        }
    }
}

impl From<std::io::Error> for RepositoryError {
    fn from(e: std::io::Error) -> Self {
        RepositoryError::Io(e)
    }
}

// Use a unique type alias name to avoid polluting crate namespace
pub(crate) type RepoResult<T> = std::result::Result<T, RepositoryError>;

/// Vault repository contract.
///
/// Provides read/write access to the Markdown vault.
/// Send + Sync because Vault is Send + Sync.
pub trait VaultRepository: Send + Sync {
    // Read-only state
    fn root(&self) -> &Path;
    fn name(&self) -> &str;
    fn tree(&self) -> &[TreeNode];
    fn notes(&self) -> &std::collections::BTreeMap<String, NoteMeta>;
    fn errors(&self) -> &[String];

    // Mutation
    fn rescan(&mut self);
    fn rel_of(&self, path: &Path) -> Option<String>;
    fn load(&self, rel: &str) -> RepoResult<String>;
    fn save(&self, rel: &str, content: &str) -> RepoResult<()>;
    fn save_quick(&self, rel: &str, content: &str) -> RepoResult<()>;
    fn create_note(&mut self, dir_rel: &str, name: &str) -> RepoResult<String>;
    fn create_folder(&mut self, dir_rel: &str, name: &str) -> RepoResult<String>;
    fn rename(&mut self, from: &str, to: &str) -> RepoResult<String>;
    fn trash(&mut self, rel: &str) -> RepoResult<String>;
    fn resolve_link(&self, target: &str, from_rel: &str) -> Option<String>;
    fn absolute(&self, rel: &str) -> RepoResult<std::path::PathBuf>;

    // Required by Index (breaks direct Vault coupling)
    fn all_note_rels(&self) -> Vec<String>;
    fn get_note_meta(&self, rel: &str) -> Option<&NoteMeta>;
}

/// Factory for creating VaultRepository implementations.
pub struct VaultFactory;

impl VaultFactory {
    pub fn open(root: std::path::PathBuf) -> RepoResult<Box<dyn VaultRepository>> {
        crate::vault::Vault::open(root)
            .map(|v| Box::new(v) as Box<dyn VaultRepository>)
            .map_err(RepositoryError::Vault)
    }
}

/// Index repository contract.
///
/// Send but !Sync because Index uses RefCell/Cell internally.
/// Uses &dyn VaultRepository to break concrete coupling.
pub trait IndexRepository: Send {
    fn upsert(&mut self, rel: &str, content: &str);
    fn sync_from_vault(&mut self, vault: &dyn VaultRepository);
    fn remove(&mut self, rel: &str);
    fn remove_prefix(&mut self, prefix: &str);
    fn rename_prefix(&mut self, from: &str, to: &str);
    fn rename(&mut self, old: &str, new: &str);
    fn get(&self, rel: &str) -> Option<&IndexedNote>;
    fn mark_dirty(&mut self);
    fn rebuild_inverted(&self);
    fn inverted(&self, word: &str) -> Vec<(String, usize)>;
    fn search(&self, query: &str, limit: usize) -> Vec<SearchHit>;
    fn all_tags(&self) -> Vec<(String, usize)>;
    fn backlinks(&self, vault: &dyn VaultRepository, rel: &str) -> Vec<Backlink>;
    fn outgoing(&self, vault: &dyn VaultRepository, rel: &str) -> Vec<(String, Option<String>)>;
    fn orphans(&self) -> Vec<String>;
    fn save_index(&self, path: &Path) -> RepoResult<()>;
    fn snapshot(&self) -> RepoResult<IndexSnapshot>;
}

/// Factory for creating IndexRepository implementations.
pub struct IndexFactory;

impl IndexFactory {
    /// Load persisted index from disk. Returns None if missing/corrupt/version mismatch.
    pub fn load_index(root: &Path) -> Option<Box<dyn IndexRepository>> {
        crate::index::load_index(root)
            .map(|snap| Box::new(snap.into_index()) as Box<dyn IndexRepository>)
    }

    /// Load index from snapshot. Returns error if reconstruction fails.
    pub fn load_from_snapshot(snap: IndexSnapshot) -> RepoResult<Box<dyn IndexRepository>> {
        Ok(Box::new(snap.into_index()))
    }

    /// Create a new empty index.
    pub fn new_empty() -> Box<dyn IndexRepository> {
        Box::new(crate::index::Index::default())
    }

    /// Spawn background index build. Returns receiver for progress/done messages.
    pub fn spawn_build(
        root: std::path::PathBuf,
        rels: Vec<String>,
    ) -> std::sync::mpsc::Receiver<IndexMsg> {
        crate::index::spawn_build(root, rels)
    }
}

/// Save queue repository contract.
///
/// Send but !Sync because SaveWorker contains mpsc::Receiver.
/// shutdown_box consumes the Box to avoid downcast/Any.
pub trait SaveQueueRepository: Send {
    fn submit(&self, job: SaveJob);
    fn cancel(&self, root: &Path, rel: &str);
    fn drain(&self) -> Vec<SaveOutcome>;
    fn shutdown_box(self: Box<Self>) -> Vec<SaveOutcome>;
}

/// Factory for creating SaveQueueRepository implementations.
pub struct SaveQueueFactory;

impl SaveQueueFactory {
    pub fn spawn() -> Box<dyn SaveQueueRepository> {
        Box::new(crate::save_queue::SaveWorker::spawn())
    }
}

/// Settings repository contract.
///
/// Settings IS the model + implementation (Alternative A).
/// Send + Sync because Settings is Send + Sync.
pub trait SettingsRepository: Send + Sync {
    fn save(&self);
    fn touch_recent(&mut self, root: &Path);
    fn forget_recent(&mut self, root: &Path);
    fn workspace(&self, root: &Path) -> WorkspaceState;

    // Getters
    fn theme(&self) -> ThemeMode;
    fn accent(&self) -> usize;
    fn font_size(&self) -> f32;
    fn reading_size(&self) -> f32;
    fn autosave_ms(&self) -> u64;
    fn last_vault(&self) -> Option<&str>;
    fn recent_vaults(&self) -> &[String];
    fn onboarding_seen(&self) -> bool;

    // Setters
    fn set_theme(&mut self, theme: ThemeMode);
    fn set_accent(&mut self, accent: usize);
    fn set_font_size(&mut self, size: f32);
    fn set_reading_size(&mut self, size: f32);
    fn set_autosave_ms(&mut self, ms: u64);
    fn set_last_vault(&mut self, vault: Option<String>);
    fn set_onboarding_seen(&mut self, seen: bool);
    fn daily_folder(&self) -> &str;
    fn templates_folder(&self) -> &str;
    fn daily_template(&self) -> Option<&str>;
    fn set_daily_folder(&mut self, folder: String);
    fn set_templates_folder(&mut self, folder: String);
    fn set_daily_template(&mut self, rel: Option<String>);
}

/// Factory for creating SettingsRepository implementations.
pub struct SettingsFactory;

impl SettingsFactory {
    pub fn load() -> Box<dyn SettingsRepository> {
        Box::new(crate::settings::Settings::load())
    }
}
