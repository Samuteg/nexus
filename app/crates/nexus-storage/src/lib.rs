//! Storage layer for NEXUS: vault management, save queue, and search index.

pub mod index;
pub mod repository;
pub mod save_queue;
pub mod settings;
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
