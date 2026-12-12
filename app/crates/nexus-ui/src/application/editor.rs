//! Editor Architecture & Markdown Experience (ETAPA 8).
//!
//! Os componentes de aplicação (ReaderCache, domain) migraram para a crate
//! `nexus-service` (F1/B3). Este módulo mantém re-exports temporários para o
//! `nexus-ui` continuar compilando; a remoção completa de `application/`
//! acontece na tarefa B7.

pub mod completion;
pub mod session;
pub mod sync;

pub mod application {
    //! Re-export temporário: ReaderCache vive em `nexus-service::editor_cache`.
    pub use nexus_service::editor_cache::ReaderCache;
}

pub use nexus_service::editor_cache::domain;
