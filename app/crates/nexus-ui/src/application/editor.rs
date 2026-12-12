//! Editor Architecture & Markdown Experience (ETAPA 8).
//!
//! Os componentes de aplicação (ReaderCache, session, completion, sync)
//! migraram para a crate `nexus-service` (F1/B3–B4). Este módulo mantém
//! re-exports temporários para o `nexus-ui` continuar compilando; a remoção
//! completa de `application/` acontece na tarefa B7.

pub use nexus_service::completion;
pub use nexus_service::conflict;
pub use nexus_service::editor_cache;
pub use nexus_service::editor_session as session;
pub use nexus_service::editor_sync as sync;

pub mod application {
    //! Re-export temporário: ReaderCache vive em `nexus-service::editor_cache`.
    pub use nexus_service::editor_cache::ReaderCache;
}

pub use nexus_service::editor_cache::domain;
