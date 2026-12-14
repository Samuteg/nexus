//! Propriedades editáveis do painel direito (fatia 12 da F4, spec §2.9) e
//! decisão §3.4: a edição é do FRONTEND sobre o texto vivo da aba, pelos
//! helpers puros do `nexus-core` (`markdown::{parse_frontmatter,
//! is_valid_key, is_valid_value, replace_frontmatter}` via
//! `set/remove_frontmatter_property`) — nenhuma validação é reimplementada
//! aqui e nenhuma escrita em arquivo acontece fora do funil
//! `apply_replacement` + `save_now` do editor. Sem `edit_property` no
//! serviço nesta fatia.
//!
//! Validação espelhada do `ui/right.rs` do egui: chave vazia/inválida,
//! valor multilinha e chave duplicada são erro visível, com o draft
//! revertido na tela e NENHUMA edição aplicada (mesma regra do
//! `folder_field` da fatia 10).

use std::ops::Range;

/// Erro de validação de uma propriedade, com a frase exata do egui.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PropError {
    InvalidKey,
    InvalidValue,
    DuplicateKey,
}

impl PropError {
    pub fn message(self) -> &'static str {
        match self {
            PropError::InvalidKey => "Chave inválida: não pode ser vazia nem conter “:”",
            PropError::InvalidValue => "Valor inválido: não pode conter quebras de linha",
            PropError::DuplicateKey => "Já existe uma propriedade com essa chave",
        }
    }
}

/// Propriedades atuais do texto vivo (ordem do bloco no documento).
pub fn properties_of(text: &str) -> Vec<(String, String)> {
    nexus_core::markdown::parse_frontmatter(text).0
}

/// Plano de edição de UMA propriedade existente: valida o valor (a chave é
/// a que já está no bloco) e devolve o texto novo completo, pronto para o
/// funil como UMA operação de undo. Valor vazio remove a propriedade (o
/// core trata assim, como no egui).
pub fn plan_edit_property(text: &str, key: &str, value: &str) -> Result<String, PropError> {
    let value = value.trim();
    if !nexus_core::markdown::is_valid_value(value) {
        return Err(PropError::InvalidValue);
    }
    nexus_core::markdown::set_frontmatter_property(text, key.trim(), value)
        .ok_or(PropError::InvalidKey)
}

/// Plano de adição de uma propriedade nova: chave válida, valor de uma
/// linha e sem duplicata (caixa-insensível, como no egui). Nota sem
/// frontmatter ganha o bloco no topo pelo `replace_frontmatter` do core.
pub fn plan_add_property(text: &str, key: &str, value: &str) -> Result<String, PropError> {
    let key = key.trim();
    let value = value.trim();
    if !nexus_core::markdown::is_valid_key(key) {
        return Err(PropError::InvalidKey);
    }
    if !nexus_core::markdown::is_valid_value(value) {
        return Err(PropError::InvalidValue);
    }
    let lower = key.to_lowercase();
    if properties_of(text)
        .iter()
        .any(|(existing, _)| existing.to_lowercase() == lower)
    {
        return Err(PropError::DuplicateKey);
    }
    nexus_core::markdown::set_frontmatter_property(text, key, value).ok_or(PropError::InvalidKey)
}

/// Plano de remoção: todas as ocorrências da chave saem (caixa-insensível,
/// pelo core); remover a última remove o bloco inteiro.
pub fn plan_remove_property(text: &str, key: &str) -> String {
    nexus_core::markdown::remove_frontmatter_property(text, key.trim())
}

/// Troca do documento INTEIRO texto→`new_text` como UMA edição do funil:
/// texto novo + o único `UndoRecord` que o desfazer aplica para voltar ao
/// texto anterior (mesmo desenho do substituir-tudo do find, fatia 8).
/// Um gesto de propriedade = um Ctrl+Z.
pub fn whole_document_edit(
    text: &str,
    new_text: &str,
    selection_before: Range<usize>,
    reversed_before: bool,
) -> (String, crate::editor::buffer::UndoRecord) {
    let record = crate::editor::buffer::UndoRecord {
        range: 0..text.len(),
        removed: text.to_string(),
        inserted: new_text.to_string(),
        selection_before,
        reversed_before,
    };
    (new_text.to_string(), record)
}

/// Contexto de backlink para a tela: uma linha só, truncado por CARACTERES
/// (nunca no meio de um codepoint — emoji/CJK inteiros, regra §6.1), sem
/// as aspas que o índice põe em volta, como o `right.rs` do egui.
pub fn backlink_context_display(context: &str, max_chars: usize) -> String {
    let trimmed = context.trim().trim_matches('"').trim();
    crate::panels::one_line_truncate(trimmed, max_chars)
}

/// Linha (zero-based) do primeiro `[[link]]` de `text` que resolve para
/// `target_rel`, para o clique no backlink abrir na linha (o contrato
/// §3.2 de backlinks traz o contexto, mas não a linha — a localização no
/// texto já aberto é do frontend, como o Outline acha o heading). Aceita
/// alvo como rel, rel sem `.md` ou título/arquivo, com alias (`|…`) e
/// fragmento (`#…`). Nenhum candidato: `None` (a tela abre no topo).
pub fn find_link_line(text: &str, target_rel: &str) -> Option<usize> {
    let stem = target_rel
        .strip_suffix(".md")
        .unwrap_or(target_rel)
        .to_lowercase();
    let file_name = target_rel.rsplit('/').next().unwrap_or(target_rel);
    let file = file_name
        .strip_suffix(".md")
        .unwrap_or(file_name)
        .to_lowercase();
    let rel_lower = target_rel.to_lowercase();
    let mut search_from = 0usize;
    while let Some(open) = text[search_from..].find("[[") {
        let start = search_from + open + 2;
        let close = text[start..].find("]]")?;
        let inner = &text[start..start + close];
        let target = inner
            .split(['|', '#'])
            .next()
            .unwrap_or("")
            .trim()
            .to_lowercase();
        let target_stem = target.strip_suffix(".md").unwrap_or(&target);
        if target == rel_lower || target_stem == stem || target == file || target_stem == file {
            return Some(text[..search_from + open].matches('\n').count());
        }
        search_from = start + close + 2;
    }
    None
}

/// Campo de texto ativo da seção Propriedades (editar existente, nova
/// chave, novo valor) — o teclado do painel digita nele enquanto ativo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PropField {
    EditValue,
    NewKey,
    NewValue,
}

/// Estado vivo da seção Propriedades (drafts do egui `PropsState`): mora
/// nos painéis, sobrevive a re-renders e troca de aba zera pelo `for_rel`.
#[derive(Clone, Debug, Default)]
pub struct PropertiesState {
    /// Nota dona dos drafts atuais.
    pub for_rel: Option<String>,
    /// Chave sendo editada agora e o draft do valor.
    pub editing_key: Option<String>,
    pub draft: String,
    pub draft_cursor: usize,
    /// Campos da propriedade nova.
    pub new_key: String,
    pub new_key_cursor: usize,
    pub new_value: String,
    pub new_value_cursor: usize,
    /// Campo que recebe o teclado (foco lógico do painel).
    pub active_field: Option<PropField>,
    /// Erro de validação visível no campo (nada foi aplicado).
    pub error: Option<String>,
}

impl PropertiesState {
    /// Troca de nota zera drafts/edição — nada vaza de uma aba para outra.
    pub fn reset_for(&mut self, rel: Option<&str>) {
        let next = rel.map(str::to_string);
        if self.for_rel != next {
            *self = Self {
                for_rel: next,
                ..Self::default()
            };
        }
    }

    /// Começa a editar `key` com o valor atual como draft (cursor no fim).
    pub fn begin_edit(&mut self, key: &str, value: &str) {
        self.editing_key = Some(key.to_string());
        self.draft = value.to_string();
        self.draft_cursor = self.draft.len();
        self.active_field = Some(PropField::EditValue);
        self.error = None;
    }

    /// Cancela a edição em curso (Esc do egui): draft e erro somem, nada
    /// foi aplicado.
    pub fn cancel_edit(&mut self) {
        self.editing_key = None;
        self.draft.clear();
        self.draft_cursor = 0;
        self.active_field = None;
        self.error = None;
    }

    /// Edição confirmada: limpa draft/erro e devolve o foco ao painel.
    pub fn finish_edit(&mut self) {
        self.cancel_edit();
    }

    /// Adição confirmada: campos novos zeram, erro some.
    pub fn finish_add(&mut self) {
        self.new_key.clear();
        self.new_key_cursor = 0;
        self.new_value.clear();
        self.new_value_cursor = 0;
        self.active_field = None;
        self.error = None;
    }

    /// `(texto, cursor)` do campo para o teclado (`apply_text_key`).
    pub fn field_mut(&mut self, field: PropField) -> (&mut String, &mut usize) {
        match field {
            PropField::EditValue => (&mut self.draft, &mut self.draft_cursor),
            PropField::NewKey => (&mut self.new_key, &mut self.new_key_cursor),
            PropField::NewValue => (&mut self.new_value, &mut self.new_value_cursor),
        }
    }

    /// Clique num campo: ele recebe o teclado; erro anterior some (o
    /// usuário vai corrigir), como digitar na busca apaga a mensagem.
    pub fn focus_field(&mut self, field: PropField) {
        self.active_field = Some(field);
        self.error = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editor::buffer::spliced;
    use nexus_service::service::EditorService;
    use nexus_storage::vault::Vault;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU32, Ordering};

    fn temp_dir(tag: &str) -> PathBuf {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let n = NEXT.fetch_add(1, Ordering::SeqCst);
        let dir =
            std::env::temp_dir().join(format!("nexus-gpui-props-{tag}-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn add_property_creates_block_when_note_has_none_and_preserves_body() {
        let text = "# Nota\n\nCorpo 🐴 intocado.\n";
        let updated = plan_add_property(text, "status", "ativa").unwrap();
        assert_eq!(
            updated,
            "---\nstatus: ativa\n---\n# Nota\n\nCorpo 🐴 intocado.\n"
        );
        // Byte a byte: o corpo original é o sufixo exato do texto novo.
        assert!(updated.ends_with(text));
        assert_eq!(
            properties_of(&updated),
            vec![("status".into(), "ativa".into())]
        );
    }

    #[test]
    fn edit_property_replaces_value_and_keeps_rest_byte_for_byte() {
        let text = "---\nstatus: ativa\n# comentário\nprojeto: Casa\n---\n# Nota \n\ncorpo\n";
        let updated = plan_edit_property(text, "status", "pausa").unwrap();
        assert_eq!(
            updated,
            "---\nstatus: pausa\n# comentário\nprojeto: Casa\n---\n# Nota \n\ncorpo\n"
        );
        // Chave em outra caixa acha a mesma linha e mantém a grafia dela.
        let updated = plan_edit_property(text, "STATUS", "pausa").unwrap();
        assert!(updated.contains("status: pausa"), "{updated:?}");
        assert!(!updated.contains("STATUS:"), "{updated:?}");
    }

    #[test]
    fn edit_property_empty_value_and_remove_take_the_key_out() {
        let text = "---\nstatus: ativa\nprazo: 2026-01-01\n---\ncorpo\n";
        let emptied = plan_edit_property(text, "prazo", "   ").unwrap();
        assert_eq!(emptied, "---\nstatus: ativa\n---\ncorpo\n");
        let removed = plan_remove_property(text, "status");
        assert_eq!(removed, "---\nprazo: 2026-01-01\n---\ncorpo\n");
        // Remover a última remove o bloco inteiro, sem resíduo.
        let last = plan_remove_property(&emptied, "status");
        assert_eq!(last, "corpo\n");
        // Chave ausente: texto intacto.
        assert_eq!(plan_remove_property(text, "inexistente"), text);
    }

    #[test]
    fn add_property_rejects_duplicate_case_insensitively_without_editing() {
        let text = "---\nStatus: ativa\n---\ncorpo\n";
        assert_eq!(
            plan_add_property(text, "status", "pausa"),
            Err(PropError::DuplicateKey)
        );
        assert_eq!(
            PropError::DuplicateKey.message(),
            "Já existe uma propriedade com essa chave"
        );
        // Nada aplicado: o texto segue o original quando o erro acontece
        // (a tela nem chama o funil).
        assert_eq!(properties_of(text), vec![("Status".into(), "ativa".into())]);
    }

    #[test]
    fn invalid_key_empty_colon_or_newline_is_rejected() {
        let text = "# Nota\n";
        for key in ["", "   ", "a:b", "a\nb", "a\rb"] {
            assert_eq!(
                plan_add_property(text, key, "v"),
                Err(PropError::InvalidKey),
                "chave {key:?}"
            );
        }
        assert_eq!(
            PropError::InvalidKey.message(),
            "Chave inválida: não pode ser vazia nem conter “:”"
        );
        // Chave com espaços internos é válida no core (só apara as pontas).
        assert!(plan_add_property(text, "data de término", "amanhã").is_ok());
    }

    #[test]
    fn invalid_multiline_value_is_rejected_on_add_and_edit() {
        let text = "---\nstatus: ativa\n---\ncorpo\n";
        assert_eq!(
            plan_add_property(text, "chave", "uma\nsegunda"),
            Err(PropError::InvalidValue)
        );
        assert_eq!(
            plan_edit_property(text, "status", "uma\r\nsegunda"),
            Err(PropError::InvalidValue)
        );
        assert_eq!(
            PropError::InvalidValue.message(),
            "Valor inválido: não pode conter quebras de linha"
        );
        // Colon no VALOR é válido (só a chave não pode).
        assert!(plan_edit_property(text, "status", "às 10:30").is_ok());
    }

    #[test]
    fn property_edits_preserve_emoji_and_cjk_byte_for_byte() {
        let text = "---\ndono: 🐴\n---\n# 日本語ノート\n\n本文です。\n";
        let updated = plan_add_property(text, "タグ", "café ☕").unwrap();
        assert!(updated.contains("dono: 🐴"), "{updated:?}");
        assert!(
            updated.ends_with("# 日本語ノート\n\n本文です。\n"),
            "{updated:?}"
        );
        assert_eq!(
            properties_of(&updated),
            vec![
                ("dono".into(), "🐴".into()),
                ("タグ".into(), "café ☕".into()),
            ]
        );
        // Editar preserva os bytes do resto (nenhum offset de char escapa).
        let edited = plan_edit_property(&updated, "dono", "🐴🐴").unwrap();
        assert!(edited.ends_with("# 日本語ノート\n\n本文です。\n"));
        assert_eq!(properties_of(&edited)[0], ("dono".into(), "🐴🐴".into()));
    }

    #[test]
    fn whole_document_edit_is_one_undoable_operation() {
        // Um gesto = um UndoRecord do documento inteiro: aplicar o inverso
        // (o mesmo gesto do desfazer do editor) restaura o texto de uma vez.
        let text = "---\nstatus: ativa\n---\ncorpo 🐴\n";
        let updated = plan_edit_property(text, "status", "pausa").unwrap();
        let (new_text, record) = whole_document_edit(text, &updated, 4..4, false);
        assert_eq!(new_text, updated);
        assert_eq!(record.range, 0..text.len());
        assert_eq!(record.removed, text);
        assert_eq!(record.inserted, updated);
        let inserted_range = record.range.start..record.range.start + record.inserted.len();
        assert_eq!(spliced(&new_text, &inserted_range, &record.removed), text);
    }

    #[test]
    fn edit_property_persists_through_service_save_and_undo_restores() {
        // Integração com o serviço (§3.4/§3.3): o plano do frontend entra
        // pelo save do serviço e o inverso do registro de undo volta o
        // arquivo ao original — sem escrita direta em arquivo no gpui.
        let dir = temp_dir("persist");
        let original = "---\nstatus: ativa\n---\n# Nota\n\ncorpo\n";
        std::fs::write(dir.join("nota.md"), original).unwrap();
        let settings_path = dir.with_extension("settings-test.json");
        let mut service =
            EditorService::new_with_settings_path(Vault::open(dir.clone()).unwrap(), settings_path);
        let note = service.open_note("nota.md").unwrap();
        let updated = plan_edit_property(&note.text, "status", "pausa").unwrap();
        service.save("nota.md", &updated, &note.text).unwrap();
        assert_eq!(
            std::fs::read_to_string(dir.join("nota.md")).unwrap(),
            "---\nstatus: pausa\n---\n# Nota\n\ncorpo\n"
        );
        // Ctrl+Z do funil: o inverso do documento inteiro.
        let (_, record) = whole_document_edit(original, &updated, 0..0, false);
        let restored = spliced(&updated, &(0..updated.len()), &record.removed);
        service.save("nota.md", &restored, &updated).unwrap();
        assert_eq!(
            std::fs::read_to_string(dir.join("nota.md")).unwrap(),
            original
        );
    }

    #[test]
    fn backlink_context_truncation_never_splits_codepoints() {
        // Emoji (4 bytes) e CJK (3 bytes) no corte: char a char, sem panic
        // de fronteira e sem codepoint cortado.
        let context = "\"veja 🐴🐴🐴 e o texto em 日本語ここにあります\"";
        let shown = backlink_context_display(context, 12);
        assert_eq!(shown.chars().count(), 12);
        assert!(shown.ends_with('…'), "{shown:?}");
        assert!(!shown.contains('"'));
        // Texto curto passa inteiro (sem aspas), quebras viram espaço.
        assert_eq!(
            backlink_context_display("\"duas\nlinhas\"", 90),
            "duas linhas"
        );
    }

    #[test]
    fn find_link_line_locates_target_after_unicode_lines() {
        // Byte offsets com emoji/CJK antes do link: a LINHA sai certa.
        let text = "# 🐴 Título\n\n日本語の行です。\n\nVeja [[receitas|o bolo]] e [[viagem]].\nMais [[Receitas]] aqui.\n";
        assert_eq!(find_link_line(text, "receitas.md"), Some(4));
        assert_eq!(find_link_line(text, "pasta/receitas.md"), Some(4));
        assert_eq!(find_link_line(text, "viagem.md"), Some(4));
        let text2 = "sem link aqui\nsegunda [[alvo#seção]] linha\n";
        assert_eq!(find_link_line(text2, "alvo.md"), Some(1));
        assert_eq!(find_link_line(text2, "outro.md"), None);
        assert_eq!(find_link_line("", "alvo.md"), None);
    }

    #[test]
    fn properties_state_reset_on_tab_change_and_edit_lifecycle() {
        let mut state = PropertiesState::default();
        state.reset_for(Some("a.md"));
        state.begin_edit("status", "ativa");
        assert_eq!(state.active_field, Some(PropField::EditValue));
        state.error = Some("erro".into());
        state.cancel_edit();
        assert!(state.editing_key.is_none() && state.draft.is_empty());
        assert!(state.error.is_none() && state.active_field.is_none());
        // Drafts de uma nota não vazam para a próxima aba.
        state.new_key = "status".into();
        state.reset_for(Some("b.md"));
        assert!(state.new_key.is_empty());
        assert_eq!(state.for_rel.as_deref(), Some("b.md"));
        state.reset_for(Some("b.md"));
        assert_eq!(
            state.for_rel.as_deref(),
            Some("b.md"),
            "mesma nota: sem reset"
        );
    }
}
