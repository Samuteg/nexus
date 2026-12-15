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
//!   (`SaveFinished`, `ExternalChangeDetected`, `IndexStateChanged`,
//!   `VaultChanged`, `RecoveryAvailable`).
//! - [`session_service`] (F4 §3.5) — `save_async`/`flush` sobre o
//!   `SaveWorker` do storage, `resolve_conflict` (Local/External/Merged pelo
//!   `ConflictResolver`) e recovery com dono no serviço (`write_recovery`,
//!   `check_recovery`, `discard_recovery`; journal limpo no save).
//! - [`service::apply_edit`] — devolve DELTA obrigatório
//!   (`EditOutcome`: delta em bytes + inserção, highlights invalidados,
//!   seleção pós-edição em bytes).
//! - [`service::OpenNote`] — `highlights()` completo só na abertura;
//!   `highlights_in_range` para atualização incremental.
//! - [`service::CompletionSuggestion`] — `{label, insert_text, replace_range,
//!   kind}` com `replace_range` em bytes.
//! - [`index_service`] (F4 §3.1) — índice real: `search`, `tags`,
//!   `note_meta`, `tasks`, `index_state` (Ready/Building + revision).
//! - [`graph_service`] (F4 §3.2) — `connections`, `graph_snapshot`
//!   (signature/truncated) e `orphans`.
//! - [`workspace_service`] (F4 §3.6) — settings e workspace no formato do
//!   `nexus-storage`: `load_settings`/`save_settings`, `workspace_state`,
//!   `remember_workspace`, favoritos e recentes.
//! - [`vault_service`] (F4 §3.3) — operações de vault: criar vault/nota/pasta,
//!   renomear/duplicar/mover, lixeira completa, nota diária, templates e link
//!   quebrado; toda operação devolve o `rel` e emite `VaultChanged`.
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
pub mod session_service;
pub mod vault_service;
pub mod workspace_service;
