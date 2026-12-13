//! Service events — polling, como o app atual.
//!
//! O app atual faz polling dirigido por frame (`poll_index`, `poll_saves`,
//! `tick`). O serviço expõe o equivalente sem framework: eventos ficam em uma
//! fila interna, gerados pelas chamadas síncronas, e o consumidor decide quando
//! drenar (o frontend drena no frame ou no evento de notificação). Sem callback
//! obrigatório, sem canal obrigatório (spec-backend-nexus-service.md §3.3).
//!
//! P0 (`SaveFinished`, `ExternalChangeDetected`) e as extensões autorizadas da
//! F4: `IndexStateChanged` (§3.1/§3.5) e `VaultChanged` (§3.3) — este último
//! oficializa a variante rascunhada na spec e deixa as abas com o frontend.
//! Conflito de gravação não é evento — é o erro
//! `ServiceError::ConflictDetected` retornado por
//! [`crate::service::EditorService::save`].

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
}
