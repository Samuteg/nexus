//! Application layer: editor state/caching and conflict resolution.
//!
//! Os componentes migram para a crate `nexus-service` (F1); este módulo é um
//! conjunto de re-exports temporários até a tarefa B7 removê-lo por completo.

pub mod editor;
pub mod services;

// Re-export editor components for convenient access.
pub use editor::{application, domain};
