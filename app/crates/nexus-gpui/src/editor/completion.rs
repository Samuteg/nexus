//! Estado do popup de completion (F-06).
//!
//! Decisão §4.4 (registrada aqui): **sem `gpui-component`** no spike — o
//! popup é um `div` próprio (poucas dezenas de linhas, zero dependência
//! nova, sem risco de conflito de versão com o pin do GPUI). Se a casca
//! (F3/F4) precisar de widgets ricos, reavalia-se com registro no PR.
//!
//! O serviço detecta o gatilho, filtra pelo prefixo e devolve itens completos
//! (`{label, insert_text, replace_range, kind}` em bytes); aqui só guardamos
//! seleção/dismiss. O popup nunca rouba foco/IME: ↑/↓/Enter/Esc são ações do
//! próprio editor tratadas antes do movimento de cursor.

use nexus_service::service::CompletionSuggestion;

#[derive(Debug, Clone)]
pub struct CompletionPopup {
    /// Byte onde o gatilho começa (para lembrar o dismiss pelo Esc).
    pub trigger_start: usize,
    pub items: Vec<CompletionSuggestion>,
    pub selected: usize,
}

impl CompletionPopup {
    pub fn move_up(&mut self) {
        if !self.items.is_empty() {
            self.selected = self.selected.saturating_sub(1);
        }
    }

    pub fn move_down(&mut self) {
        if !self.items.is_empty() {
            self.selected = (self.selected + 1).min(self.items.len() - 1);
        }
    }

    pub fn selected_item(&self) -> Option<&CompletionSuggestion> {
        self.items.get(self.selected)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nexus_service::completion::CompletionKind;

    fn item(label: &str) -> CompletionSuggestion {
        CompletionSuggestion {
            label: label.into(),
            insert_text: format!("[[{label}]]"),
            replace_range: 0..2,
            kind: CompletionKind::WikiLink,
        }
    }

    #[test]
    fn selection_clamps_at_edges() {
        let mut p = CompletionPopup {
            trigger_start: 0,
            items: vec![item("A"), item("B")],
            selected: 0,
        };
        p.move_up();
        assert_eq!(p.selected, 0);
        p.move_down();
        p.move_down();
        assert_eq!(p.selected, 1);
        assert_eq!(p.selected_item().unwrap().label, "B");
    }
}
