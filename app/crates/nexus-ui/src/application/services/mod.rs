//! Application Services.
//!
//! Services encapsulate the core business operations for a specific domain.
//! They coordinate between the application layer and the storage layer.

mod note_service;
mod search_service;
mod vault_service;

pub use note_service::NoteService;
pub use search_service::SearchService;
pub use vault_service::VaultService;
