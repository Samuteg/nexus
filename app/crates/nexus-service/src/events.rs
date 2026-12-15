//! Service events — polling, como o app atual.
//!
//! O app atual faz polling dirigido por frame (`poll_index`, `poll_saves`,
//! `tick`). O serviço expõe o equivalente sem framework: eventos ficam em uma
//! fila interna, gerados pelas chamadas síncronas, e o consumidor decide quando
//! drenar (o frontend drena no frame ou no evento de notificação). Sem callback
//! obrigatório, sem canal obrigatório (spec-backend-nexus-service.md §3.3).
//!
//! P0 (`SaveFinished`, `ExternalChangeDetected`) e as extensões autorizadas da
//! F4: `IndexStateChanged` (§3.1/§3.5), `VaultChanged` (§3.3) e
//! `RecoveryAvailable` (§3.5) — este último avisa na abertura do vault quais
//! notas têm journal de recovery não obsoleto. Conflito de gravação não é
//! evento — é o erro `ServiceError::ConflictDetected` retornado por
//! [`crate::service::EditorService::save`]/`save_async` e resolvido por
//! [`crate::service::EditorService::resolve_conflict`].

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
    /// O estado do índice mudou (build iniciou, progrediu ou terminou).
    IndexStateChanged {
        state: crate::index_service::IndexState,
    },
    /// Uma operação de vault mudou caminhos: `rel` é o caminho **novo** (ou o
    /// removido, na lixeira). O frontend GPUI decide o que fazer com abas
    /// abertas (fechar/reabrir/re-enfileirar) — o serviço não tem abas.
    VaultChanged { rel: String },
    /// Há um rascunho de recovery não obsoleto para a nota (journal em
    /// `.nexus/recovery/` cujo texto difere do disco). Emitido na abertura do
    /// vault; notas abertas depois consultam
    /// [`EditorService::check_recovery`](crate::service::EditorService::check_recovery).
    RecoveryAvailable { rel: String },
}
