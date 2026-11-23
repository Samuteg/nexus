//! Storage layer for NEXUS: vault management, save queue, search index, SQLite backend.
//!
//! Modules:
//! - `index`: In-memory index with JSON snapshot (legacy)
//! - `sqlite`: SQLite/FTS5 backend for index storage (ETAPA 4)
//! - `vault`: Markdown vault management
//! - `save_queue`: Background save worker
//! - `settings`: Application settings

use std::path::Path;

pub mod index;
pub mod repository;
pub mod save_queue;
pub mod settings;
pub mod sqlite;
pub mod vault;

// Re-exports for public API
pub use crate::index::{Backlink, IndexMsg, IndexedNote, SearchHit};
pub use crate::repository::{
    IndexFactory, IndexRepository, RepositoryError, SaveQueueFactory, SaveQueueRepository,
    SettingsFactory, SettingsRepository, VaultFactory, VaultRepository,
};
pub use crate::save_queue::{SaveJob, SaveOutcome};
pub use crate::settings::{ThemeMode, WorkspaceState};
pub use crate::vault::{NoteMeta, TreeNode};

// ETAPA 4: SQLite backend re-exports
pub use crate::index::{
    is_sqlite_enabled, open_sqlite_if_exists, sqlite_db_exists, sqlite_db_path, IndexWithSqlite,
};
pub use crate::sqlite::SqliteIndex;

// Helper functions
pub fn save_index(index: &crate::index::Index, path: &Path) -> std::io::Result<()> {
    crate::index::save_index(index, path)
}
