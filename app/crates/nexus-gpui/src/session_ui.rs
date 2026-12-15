//! Sessão de salvamento na UI (F4 fatia 15, §2.12/§3.5): modelo PURO dos
//! banners de conflito/externo/recovery/erro e dos disparos periódicos
//! (autosave e journal de recovery), sem toolkit e sem relógio próprio —
//! quem chama passa o `Instant` corrente, o que torna o debounce testável
//! com instantes fabricados.
//!
//! A fronteira é o serviço (§3.5): `ConflictDetected`/`ExternalChangeDetected`
//! nascem de tentativas de save contra um disco divergente (conflito
//! registrado no serviço, resolvido por `resolve_conflict`); o journal de
//! recovery é lido/escrito/descartado pelo serviço. Aqui só se classifica o
//! que mostrar e quando disparar — nenhuma leitura de arquivo, nenhuma
//! regra de negócio nova.
//!
//! Decisões (espelho do `ui/editor.rs::banners` + `app.rs` do egui, com os
//! desvios pedidos na fatia 15 registrados no relatório):
//! - Aviso externo com edição local não salva (`dirty`) é CONFLITO de três
//!   escolhas; sem edição local é aviso EXTERNO de carregar/manter. Manter
//!   não toca a base salva: a próxima tentativa de save diverge do disco e
//!   vira conflito registrado no serviço — nunca sobrescreve por baixo.
//! - Journal igual ao texto salvo é obsoleto (o save chegou ao disco):
//!   descartar sem banner. Journal igual ao texto de trabalho também não
//!   oferece nada (não há o que restaurar).
//! - Recovery se escreve com o texto parado há >= 500 ms e no máximo a cada
//!   2 s (constantes do `write_recovery` do egui) — nunca por keystroke.
//! - Autosave dispara uma vez por intervalo (`Settings.autosave_ms`) depois
//!   da última mudança; erro desarma até a próxima edição ou ação explícita.

use std::time::{Duration, Instant};

/// Estado dos banners de UMA aba (a casca pinta os da aba ativa; os demais
/// ficam guardados por aba até a troca).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TabBanners {
    /// Conflito com três escolhas (serviço tem conflito registrado).
    pub conflict: bool,
    /// Mudança externa sem edição local em risco (carregar/manter).
    pub external: bool,
    /// Rascunho de recovery oferecido (texto do journal, ainda não aplicado).
    pub recovery: Option<String>,
    /// Falha de save avulsa, com retry (mensagem honesta já formatada).
    pub save_error: Option<String>,
}

/// Como classificar um aviso de divergência do disco para esta aba.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExternalBanner {
    /// Há edição local não salva: três escolhas sem perda.
    Conflict,
    /// Sem edição local: carregar a versão do disco ou manter a base.
    External,
}

/// A divergência do disco (`ConflictDetected` de um save ou o evento
/// `ExternalChangeDetected`) vira conflito quando há texto local não salvo
/// em risco; limpa, é só um aviso externo. É a mesma fronteira do egui
/// (`is_dirty` em `check_external_changes`).
pub fn external_banner(dirty: bool) -> ExternalBanner {
    if dirty {
        ExternalBanner::Conflict
    } else {
        ExternalBanner::External
    }
}

impl TabBanners {
    /// Registra o aviso de divergência e devolve a classificação aplicada.
    /// Conflito e externo são mutuamente exclusivos: o banner novo substitui
    /// o anterior (uma divergência, uma pergunta por vez).
    pub fn notice_external(&mut self, dirty: bool) -> ExternalBanner {
        let banner = external_banner(dirty);
        match banner {
            ExternalBanner::Conflict => {
                self.conflict = true;
                self.external = false;
            }
            ExternalBanner::External => {
                self.external = true;
                self.conflict = false;
            }
        }
        banner
    }

    /// Limpa só a pergunta de divergência (conflito/externo), sem tocar no
    /// recovery nem no erro de save.
    pub fn clear_external_notice(&mut self) {
        self.conflict = false;
        self.external = false;
    }
}

/// O que fazer com o journal de recovery de uma nota recém-aberta.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RecoveryDecision {
    /// Há rascunho diferente do disco e do texto corrente: oferecer.
    Offer(String),
    /// Journal vazio ou igual ao salvo: obsoleto, descartar sem banner
    /// (o save chegou ao disco, ou nunca houve rascunho útil).
    Obsolete,
    /// Sem journal, ou journal já é o texto de trabalho: nada a oferecer.
    None,
}

/// Classifica o journal (`check_recovery` do serviço) contra a base salva
/// e o texto de trabalho da aba. Espelha o `check_recovery` do egui
/// (vazio/igual ao salvo sai sem banner), com bytes do §3.5.
pub fn recovery_decision(journal: Option<&str>, saved: &str, working: &str) -> RecoveryDecision {
    let Some(journal) = journal else {
        return RecoveryDecision::None;
    };
    if journal.is_empty() || journal == saved {
        RecoveryDecision::Obsolete
    } else if journal == working {
        RecoveryDecision::None
    } else {
        RecoveryDecision::Offer(journal.to_string())
    }
}

/// Autosave devido: aba suja, sem save já em voo (decidido pelo chamador) e
/// o intervalo configurado inteiro decorrido desde a última mudança — o
/// debounce do egui (`now - last_change >= autosave_ms`).
pub fn autosave_due(
    dirty: bool,
    last_change: Option<Instant>,
    now: Instant,
    interval_ms: u64,
) -> bool {
    dirty
        && last_change
            .is_some_and(|t| now.saturating_duration_since(t) >= Duration::from_millis(interval_ms))
}

/// Silêncio mínimo depois da última mudança para escrever o journal
/// (o `write_recovery` do egui usa 500 ms; digitar não escreve journal).
pub const RECOVERY_WRITE_QUIET_MS: u64 = 500;
/// Intervalo mínimo entre escritas do journal (2 s no egui).
pub const RECOVERY_WRITE_INTERVAL_MS: u64 = 2_000;

/// Journal devido: texto sujo e parado há >= 500 ms, escrito há >= 2 s (ou
/// nunca). Quem chama grava pelo serviço o texto corrente e marca o instante.
pub fn recovery_write_due(
    dirty: bool,
    last_change: Option<Instant>,
    last_recovery_write: Option<Instant>,
    now: Instant,
) -> bool {
    dirty
        && last_change.is_some_and(|t| {
            now.saturating_duration_since(t) >= Duration::from_millis(RECOVERY_WRITE_QUIET_MS)
        })
        && last_recovery_write
            .map(|t| {
                now.saturating_duration_since(t)
                    >= Duration::from_millis(RECOVERY_WRITE_INTERVAL_MS)
            })
            .unwrap_or(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn external_notice_dirty_is_conflict_clean_is_external() {
        assert_eq!(external_banner(true), ExternalBanner::Conflict);
        assert_eq!(external_banner(false), ExternalBanner::External);

        let mut banners = TabBanners::default();
        assert_eq!(banners.notice_external(true), ExternalBanner::Conflict);
        assert!(banners.conflict && !banners.external);
        // Sem edição local, o mesmo aviso rebaixa para externo (uma pergunta
        // por vez: conflito some, externo aparece).
        assert_eq!(banners.notice_external(false), ExternalBanner::External);
        assert!(!banners.conflict && banners.external);
        banners.clear_external_notice();
        assert!(!banners.conflict && !banners.external);
    }

    #[test]
    fn recovery_decision_offers_only_cross_journal() {
        // Sem journal: nada.
        assert_eq!(
            recovery_decision(None, "disco", "disco"),
            RecoveryDecision::None
        );
        // Journal igual ao salvo (ou vazio): obsoleto, sem banner.
        assert_eq!(
            recovery_decision(Some("disco"), "disco", "disco"),
            RecoveryDecision::Obsolete
        );
        assert_eq!(
            recovery_decision(Some(""), "disco", "disco"),
            RecoveryDecision::Obsolete
        );
        // Journal já é o texto de trabalho: nada a restaurar.
        assert_eq!(
            recovery_decision(Some("rascunho"), "disco", "rascunho"),
            RecoveryDecision::None
        );
        // Diferente dos dois: oferece o texto do journal.
        assert_eq!(
            recovery_decision(Some("rascunho 🐴"), "disco", "digitando"),
            RecoveryDecision::Offer("rascunho 🐴".to_string())
        );
    }

    #[test]
    fn autosave_due_after_full_interval_from_last_change() {
        let t0 = Instant::now();
        let due =
            |dirty, last, at_ms| autosave_due(dirty, last, t0 + Duration::from_millis(at_ms), 900);
        // Limpa ou sem mudança registrada: nunca dispara.
        assert!(!due(false, Some(t0), 10_000));
        assert!(!due(true, None, 10_000));
        // Antes do intervalo: não; no intervalo exato e depois: sim.
        assert!(!due(true, Some(t0), 899));
        assert!(due(true, Some(t0), 900));
        assert!(due(true, Some(t0), 5_000));
        // Outra nota/intervalo: o relógio é injetado por quem chama.
        assert!(!autosave_due(
            true,
            Some(t0),
            t0 + Duration::from_millis(299),
            300
        ));
        assert!(autosave_due(
            true,
            Some(t0),
            t0 + Duration::from_millis(300),
            300
        ));
    }

    #[test]
    fn recovery_write_due_needs_quiet_text_and_throttles() {
        let t0 = Instant::now();
        let at = |ms: u64| t0 + Duration::from_millis(ms);
        // Limpo ou sem mudança: não escreve.
        assert!(!recovery_write_due(false, Some(t0), None, at(10_000)));
        assert!(!recovery_write_due(true, None, None, at(10_000)));
        // Digitando (menos de 500 ms parada): não escreve por keystroke.
        assert!(!recovery_write_due(true, Some(t0), None, at(499)));
        // Parada: primeira escrita sai.
        assert!(recovery_write_due(true, Some(t0), None, at(500)));
        // Throttle de 2 s entre escritas, mesmo com o texto parado.
        assert!(!recovery_write_due(true, Some(t0), Some(at(500)), at(600)));
        assert!(!recovery_write_due(
            true,
            Some(t0),
            Some(at(500)),
            at(2_499)
        ));
        assert!(recovery_write_due(true, Some(t0), Some(at(500)), at(2_500)));
    }
}
