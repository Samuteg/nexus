//! Service events — polling, como o app atual.
//!
//! O app egui hoje faz polling dirigido por frame (`poll_index`, `poll_saves`,
//! `tick`). O serviço expõe o equivalente sem framework: eventos ficam em uma
//! fila interna, gerados pelas chamadas síncronas, e o consumidor decide quando
//! drenar (egui drena no frame; GPUI drena no `notify`). Sem callback
//! obrigatório, sem canal obrigatório (spec-backend-nexus-service.md §3.3).
//!
//! P0 mínimo, conforme adendo do CTO: apenas `SaveFinished` e
//! `ExternalChangeDetected`. Conflito de gravação não é evento — é o erro
//! `ServiceError::ConflictDetected` retornado por [`crate::service::EditorService::save`].

/// Evento de serviço para o frontend consumir via
/// [`EditorService::poll_events`](crate::service::EditorService::poll_events).
#[derive(Debug, Clone, PartialEq)]
pub enum ServiceEvent {
    /// Uma gravação terminou.
    SaveFinished {
        rel: String,
        success: bool,
        error: Option<String>,
    },
    /// O texto em disco mudou externamente para a nota indicada.
    ExternalChangeDetected { rel: String },
}
