//! Application layer: editor state/caching and conflict resolution.
//!
//! Workspace coordination lives in `app.rs`; note writes are owned by the
//! background `SaveWorker` in `nexus-storage`. The service/use-case shells from
//! the original FASE 7.2 proposal were removed because nothing invoked them.

pub mod editor;
pub mod services;
pub mod use_cases;

// Re-export editor components for convenient access.
pub use editor::{application, domain};
