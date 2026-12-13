//! `nexus-service` — camada de aplicação do NEXUS, sem toolkit de UI.
//!
//! Esta crate concentra a coordenação de editor (cache de leitura, sessão de
//! edição, completion, sync de conflitos) para ser consumida por qualquer
//! frontend, hoje e depois de migrar de toolkit, sem depender de qualquer
//! toolkit gráfico.
//!
//! O que NÃO é papel desta crate: widgets, temas, atalhos de teclado ou
//! qualquer renderização.
//!
//! Fronteira pública (spec-backend-nexus-service.md §3 + adendo do CTO):
//! - [`service::EditorService`] — `open_note`/`open_note_at` (erros tipados,
//!   CRLF preservado), `save` (conflito nunca sobrescreve:
//!   `ServiceError::ConflictDetected` com o texto do disco) e `poll_events`
//!   P0 (`SaveFinished`, `ExternalChangeDetected`).
//! - [`service::apply_edit`] — devolve DELTA obrigatório
//!   (`EditOutcome`: delta em bytes + inserção, highlights invalidados,
//!   seleção pós-edição em bytes).
//! - [`service::OpenNote`] — `highlights()` completo só na abertura;
//!   `highlights_in_range` para atualização incremental.
//! - [`service::CompletionSuggestion`] — `{label, insert_text, replace_range,
//!   kind}` com `replace_range` em bytes.
//! - [`editor_cache::ReaderCache`] + [`editor_cache::domain`] — cache de
//!   leitura e modelos de domínio.
//!
//! Undo/redo permanece no buffer do frontend. Nenhuma dependência de GUI é
//! permitida aqui (critério de aceite §5).

pub mod completion;
pub mod conflict;
pub mod editor_cache;
pub mod editor_session;
pub mod editor_sync;
pub mod events;
pub mod graph_service;
pub mod index_service;
pub mod service;
