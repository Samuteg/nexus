//! ListNav do GPUI (F4, fatia 2 — spec §2.14): navegação por teclado das
//! listas dos painéis (Search, Tags, Hoje, Outline, Favoritos, Conexões).
//!
//! O estado puro (`ListNavState`/`ListNavKey`) espelha o do egui
//! (`nexus-ui/src/ui/widgets.rs`): ↑/↓ envolvem nas pontas (roving
//! selection), Home/End saltam, Enter só ativa em lista não vazia, seleção
//! é presa de volta quando a lista encolhe. A diferença do GPUI é onde o
//! foco mora:
//!
//! - O `FocusHandle` é do painel dono da lista (criado no construtor da
//!   view do painel, como o `EditorView` faz). Este módulo nunca chama
//!   `window.focus` por conta própria.
//! - As ações vivem no contexto [`LIST_KEY_CONTEXT`]: o GPUI só as entrega
//!   quando o painel focado (ou um descendente) está no caminho de foco.
//!   Com o editor focado, as teclas são do editor — a lista fechada/sem
//!   foco não consome setas nem rouba foco (ver `handle_key` inativo).
//! - Clique numa linha chama [`ListNav::select`], que só move a seleção;
//!   quem foca o painel é o dono da view (`window.focus(&handle, cx)`),
//!   espelhando `ListNav::select` do egui sem esconder o gesto aqui.
//!
//! Space para ativar não é ligado aqui de propósito: num painel com campo
//! de texto compartilhando o teclado (Search), espaço precisa continuar
//! sendo espaço digitado (o `handle_or` do egui fazia o mesmo corte).
//! Enter ativa sempre que a lista está ativa.

use gpui::{actions, KeyBinding};

actions!(
    nexus_list_nav,
    [
        ListUp,
        ListDown,
        ListHome,
        ListEnd,
        ListActivate,
        ListDismiss
    ]
);

/// Contexto de teclado das listas; o painel o liga no seu div raiz com
/// `track_focus` no `FocusHandle` dele.
pub const LIST_KEY_CONTEXT: &str = "NexusGpuiListNav";

/// Um passo de navegação. Separado do GPUI para o estado ser testável puro.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListNavKey {
    Up,
    Down,
    Home,
    End,
    Activate,
    Dismiss,
}

/// Resultado de um passo: o chamador abre a linha (activate), fecha o
/// painel/devolve o foco (dismiss), ou só redesenha com a nova seleção.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ListNavOutcome {
    pub activate: bool,
    pub dismiss: bool,
}

/// Seleção de uma lista (só o índice mora aqui, como no egui).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct ListNavState {
    pub selected: usize,
}

impl ListNavState {
    /// Mantém a seleção dentro do número atual de itens (a lista encolhe
    /// quando a busca refina ou uma pasta recolhe).
    pub fn clamp(&mut self, items: usize) {
        self.selected = self.selected.min(items.saturating_sub(1));
    }

    pub fn reset(&mut self) {
        self.selected = 0;
    }

    /// Aplica um passo. ↑/↓ envolvem nas pontas; Activate só devolve
    /// `true` em lista não vazia; Dismiss não mexe na seleção.
    pub fn apply(&mut self, items: usize, key: ListNavKey) -> bool {
        if items == 0 {
            self.selected = 0;
            return false;
        }
        self.clamp(items);
        match key {
            ListNavKey::Up => {
                self.selected = if self.selected == 0 {
                    items - 1
                } else {
                    self.selected - 1
                };
            }
            ListNavKey::Down => self.selected = (self.selected + 1) % items,
            ListNavKey::Home => self.selected = 0,
            ListNavKey::End => self.selected = items - 1,
            ListNavKey::Activate => return true,
            ListNavKey::Dismiss => {}
        }
        false
    }
}

/// Dono do estado de UMA lista. A view do painel guarda um e repassa as
/// ações do GPUI (já filtradas pelo contexto/foco) para `handle_key`.
#[derive(Clone, Copy, Debug, Default)]
pub struct ListNav {
    state: ListNavState,
}

impl ListNav {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn selected(&self) -> usize {
        self.state.selected
    }

    /// Clique numa linha: move a seleção (o foco é do painel, ver doc).
    pub fn select(&mut self, index: usize) {
        self.state.selected = index;
    }

    pub fn reset(&mut self) {
        self.state.reset();
    }

    pub fn clamp(&mut self, items: usize) {
        self.state.clamp(items);
    }

    /// Um passo de teclado. `active` = a lista (ou o campo que divide o
    /// teclado com ela) está focada. Inativa, nenhuma tecla é consumida:
    /// a seleção só é presa ao tamanho atual e o resultado vem vazio —
    /// é o "sem roubar foco do editor" do critério da fatia.
    pub fn handle_key(&mut self, items: usize, key: ListNavKey, active: bool) -> ListNavOutcome {
        if !active {
            self.state.clamp(items);
            return ListNavOutcome::default();
        }
        self.handle_active(items, key)
    }

    /// Variante para campo de texto compartilhando o teclado (Search):
    /// as setas/Home/End movem a seleção mesmo com o campo focado e Enter
    /// ativa; Esc avisa o dono (que fecha o painel e devolve o foco).
    /// A diferença para `handle_key` é só quem decide `active` — quando
    /// nada está focado, o resultado continua vazio.
    pub fn handle_key_or(
        &mut self,
        items: usize,
        key: ListNavKey,
        also_focused: bool,
    ) -> ListNavOutcome {
        self.handle_key(items, key, also_focused)
    }

    fn handle_active(&mut self, items: usize, key: ListNavKey) -> ListNavOutcome {
        if key == ListNavKey::Dismiss {
            self.state.clamp(items);
            return ListNavOutcome {
                activate: false,
                dismiss: true,
            };
        }
        let activate = self.state.apply(items, key);
        ListNavOutcome {
            activate,
            dismiss: false,
        }
    }
}

/// Liga as teclas de lista ao contexto [`LIST_KEY_CONTEXT`]. O painel liga
/// o contexto no div raiz (`key_context` + `track_focus` + `on_action`).
pub fn key_bindings() -> Vec<KeyBinding> {
    let ctx = Some(LIST_KEY_CONTEXT);
    vec![
        KeyBinding::new("up", ListUp, ctx),
        KeyBinding::new("down", ListDown, ctx),
        KeyBinding::new("home", ListHome, ctx),
        KeyBinding::new("end", ListEnd, ctx),
        KeyBinding::new("enter", ListActivate, ctx),
        KeyBinding::new("escape", ListDismiss, ctx),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arrows_wrap_at_both_ends() {
        let mut nav = ListNavState { selected: 0 };
        nav.apply(4, ListNavKey::Up);
        assert_eq!(nav.selected, 3);
        nav.apply(4, ListNavKey::Down);
        assert_eq!(nav.selected, 0);
        nav.apply(4, ListNavKey::Down);
        assert_eq!(nav.selected, 1);
    }

    #[test]
    fn home_end_and_bounds_clamp() {
        let mut nav = ListNavState { selected: 2 };
        nav.apply(5, ListNavKey::Home);
        assert_eq!(nav.selected, 0);
        nav.apply(5, ListNavKey::End);
        assert_eq!(nav.selected, 4);
        nav.clamp(2);
        assert_eq!(nav.selected, 1);
        nav.apply(2, ListNavKey::Down);
        assert_eq!(nav.selected, 0);
        nav.apply(0, ListNavKey::Down);
        assert_eq!(nav.selected, 0);
        nav.apply(0, ListNavKey::Activate);
        assert_eq!(nav.selected, 0);
    }

    #[test]
    fn activation_reports_only_on_a_nonempty_list() {
        let mut nav = ListNavState { selected: 1 };
        assert!(nav.apply(3, ListNavKey::Activate));
        assert_eq!(nav.selected, 1);
        assert!(!nav.apply(0, ListNavKey::Activate));
        assert!(!nav.apply(3, ListNavKey::Down));
    }

    #[test]
    fn active_handle_moves_selects_and_dismisses() {
        let mut nav = ListNav::new();
        let out = nav.handle_key(4, ListNavKey::Down, true);
        assert_eq!(out, ListNavOutcome::default());
        assert_eq!(nav.selected(), 1);

        let out = nav.handle_key(4, ListNavKey::End, true);
        assert_eq!(out, ListNavOutcome::default());
        assert_eq!(nav.selected(), 3);

        let out = nav.handle_key(4, ListNavKey::Activate, true);
        assert!(out.activate && !out.dismiss);
        assert_eq!(nav.selected(), 3);

        let out = nav.handle_key(4, ListNavKey::Dismiss, true);
        assert!(out.dismiss && !out.activate);
        assert_eq!(nav.selected(), 3, "Esc não mexe na seleção");
    }

    #[test]
    fn inactive_list_consumes_nothing_and_keeps_selection() {
        // Sem foco (editor dono do teclado): setas/Enter/Esc não são
        // consumidos — a lista não rouba foco nem mexe na seleção.
        let mut nav = ListNav::new();
        nav.select(2);
        for key in [
            ListNavKey::Up,
            ListNavKey::Down,
            ListNavKey::Home,
            ListNavKey::End,
            ListNavKey::Activate,
            ListNavKey::Dismiss,
        ] {
            let out = nav.handle_key(5, key, false);
            assert_eq!(
                out,
                ListNavOutcome::default(),
                "tecla {key:?} consumida sem foco"
            );
            assert_eq!(nav.selected(), 2, "seleção mexeu com {key:?} sem foco");
        }
        // Idem via handle_key_or quando nem campo nem lista estão focados.
        let out = nav.handle_key_or(5, ListNavKey::Down, false);
        assert_eq!(out, ListNavOutcome::default());
        assert_eq!(nav.selected(), 2);
    }

    #[test]
    fn shared_field_still_navigates_and_activates() {
        // Search do fatia 4: campo focado divide o teclado — setas movem,
        // Enter abre o hit selecionado.
        let mut nav = ListNav::new();
        nav.handle_key_or(3, ListNavKey::Down, true);
        assert_eq!(nav.selected(), 1);
        let out = nav.handle_key_or(3, ListNavKey::Activate, true);
        assert!(out.activate);
        let out = nav.handle_key_or(3, ListNavKey::Dismiss, true);
        assert!(out.dismiss);
    }

    #[test]
    fn select_reset_and_shrinking_list() {
        let mut nav = ListNav::new();
        nav.select(4);
        assert_eq!(nav.selected(), 4);
        nav.clamp(3);
        assert_eq!(nav.selected(), 2, "lista encolheu: seleção presa no fim");
        nav.reset();
        assert_eq!(nav.selected(), 0);
        // Lista vazia: ativar não reporta nada, seleção volta a 0.
        let out = nav.handle_key(0, ListNavKey::Activate, true);
        assert_eq!(out, ListNavOutcome::default());
        assert_eq!(nav.selected(), 0);
    }

    #[test]
    fn bindings_cover_the_six_list_keys() {
        // ↑/↓/Home/End/Enter/Esc — todas construídas com LIST_KEY_CONTEXT
        // em key_bindings() (o campo de contexto não é público no GPUI,
        // então o escopo é garantido na construção, não por inspeção).
        assert_eq!(key_bindings().len(), 6);
    }
}
