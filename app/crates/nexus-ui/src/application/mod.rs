//! Application Services and Use Cases layer.
//!
//! This module separates business logic from UI rendering,
//! providing clean contracts for operations like SaveNote, SyncVault, etc.

pub mod editor;
pub mod services;
pub mod use_cases;

// Re-export editor components for convenient access
pub use editor::{application, domain};

// Re-export services for convenience
pub use services::{NoteService, SearchService, VaultService};

// Error type for application layer
#[derive(Debug)]
pub enum ApplicationError {
    Vault(String),
    Index(String),
    SaveQueue(String),
    Settings(String),
    Io(std::io::Error),
}

impl std::fmt::Display for ApplicationError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ApplicationError::Vault(e) => write!(f, "Vault error: {e}"),
            ApplicationError::Index(e) => write!(f, "Index error: {e}"),
            ApplicationError::SaveQueue(e) => write!(f, "SaveQueue error: {e}"),
            ApplicationError::Settings(e) => write!(f, "Settings error: {e}"),
            ApplicationError::Io(e) => write!(f, "IO error: {e}"),
        }
    }
}

impl std::error::Error for ApplicationError {}

impl From<std::io::Error> for ApplicationError {
    fn from(e: std::io::Error) -> Self {
        ApplicationError::Io(e)
    }
}

impl From<nexus_storage::repository::RepositoryError> for ApplicationError {
    fn from(e: nexus_storage::repository::RepositoryError) -> Self {
        use nexus_storage::repository::RepositoryError;
        match e {
            RepositoryError::Vault(s) => ApplicationError::Vault(s),
            RepositoryError::Index(s) => ApplicationError::Index(s),
            RepositoryError::SaveQueue(s) => ApplicationError::SaveQueue(s),
            RepositoryError::Settings(s) => ApplicationError::Settings(s),
            RepositoryError::Io(io) => ApplicationError::Io(io),
            RepositoryError::Sqlite(s) => ApplicationError::Index(s.to_string()),
            RepositoryError::Serde(s) => ApplicationError::Index(s.to_string()),
            RepositoryError::LockPoison => ApplicationError::Index("Lock poison".to_string()),
        }
    }
}
