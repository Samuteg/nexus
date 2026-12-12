//! `nexus-service` — camada de aplicação do NEXUS, sem toolkit de UI.
//!
//! Esta crate concentra a coordenação de editor (cache de leitura, sessão de
//! edição, completion, sync de conflitos) para ser consumida por qualquer
//! frontend (egui hoje, GPUI depois) sem depender de egui, GPUI ou qualquer
//! toolkit gráfico.
//!
//! O que NÃO é papel desta crate: widgets, temas, atalhos de teclado ou
//! qualquer renderização. A fronteira pública está definida na spec
//! `spec-backend-nexus-service.md` (§3) e será publicada nas próximas tarefas.
//!
//! Nenhuma dependência de GUI é permitida aqui (critério de aceite §5).

pub mod completion;
pub mod conflict;
pub mod editor_cache;
pub mod editor_session;
pub mod editor_sync;
pub mod events;
pub mod service;
