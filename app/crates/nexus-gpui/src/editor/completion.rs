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

use nexus_service::completion::{items_from_data, CachedNote, CachedTag, CompletionData};
use nexus_service::service::{CompletionSuggestion, EditorService};

/// Cache dos dados de completion derivados do **índice real** do serviço
/// (F4 fatia 4a, §3.8.1): substitui o `completion_index` falso do shell
/// (só nomes de arquivo, sem tags/conteúdo).
///
/// O serviço não expõe o `Index` cru ao frontend (`index_ref` é
/// `pub(crate)`), então os dados vêm da API pública: títulos/rels de
/// `graph_snapshot` e contagens de `tags()`. A filtragem/ordenação continua
/// sendo a do serviço (`items_from_data`, a mesma do completion legado).
/// O cache é chaveado pela `revision` do índice: rebuild só quando o
/// índice muda (save/rebuild), nunca por tecla.
#[derive(Debug, Default)]
pub struct CompletionCache {
    revision: Option<u64>,
    data: Option<CompletionData>,
}

impl CompletionCache {
    pub fn new() -> Self {
        Self::default()
    }

    /// Itens para o gatilho, com `replace_range` em bytes do próprio
    /// gatilho. Índice indisponível (`IndexNotReady`) vira lista vazia —
    /// o popup simplesmente não abre.
    pub fn items(
        &mut self,
        service: &EditorService,
        trigger: &CompletionSuggestion,
        limit: usize,
    ) -> Vec<CompletionSuggestion> {
        let revision = service.index_state().revision;
        if self.revision != Some(revision) || self.data.is_none() {
            self.data = Some(data_from_service(service));
            self.revision = Some(revision);
        }
        let Some(data) = self.data.as_ref() else {
            return Vec::new();
        };
        items_from_data(data, trigger.kind, &trigger.label, limit)
            .into_iter()
            .map(|item| CompletionSuggestion {
                label: item.label,
                insert_text: item.insert,
                replace_range: trigger.replace_range.clone(),
                kind: trigger.kind,
            })
            .collect()
    }
}

/// Monta `CompletionData` da API pública do serviço (snapshot + tags).
fn data_from_service(service: &EditorService) -> CompletionData {
    let notes = service
        .graph_snapshot(usize::MAX)
        .map(|snapshot| snapshot.nodes)
        .unwrap_or_default()
        .into_iter()
        .map(|node| {
            let folder = node
                .rel
                .rsplit_once('/')
                .map(|(dir, _)| dir.to_string())
                .unwrap_or_else(|| "Raiz do vault".to_string());
            CachedNote {
                lower_title: node.title.to_lowercase(),
                lower_rel: node.rel.to_lowercase(),
                folder,
                title: node.title,
                rel: node.rel,
            }
        })
        .collect();
    let tags = service
        .tags()
        .into_iter()
        .map(|(tag, count)| CachedTag {
            lower: tag.to_lowercase(),
            tag,
            count,
        })
        .collect();
    CompletionData { notes, tags }
}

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
    use nexus_service::service::EditorService as Service;
    use nexus_storage::vault::Vault;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU32, Ordering};

    fn trigger(kind: CompletionKind, query: &str) -> CompletionSuggestion {
        CompletionSuggestion {
            label: query.into(),
            insert_text: String::new(),
            replace_range: 5..5 + query.len(),
            kind,
        }
    }

    fn seeded_service(tag: &str) -> (PathBuf, Service) {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let n = NEXT.fetch_add(1, Ordering::SeqCst);
        let dir = std::env::temp_dir().join(format!(
            "nexus-gpui-completion-{tag}-{}-{n}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("receitas.md"),
            "# Receitas\n\nBolo de cenoura.\n\n#cozinha #doce\n",
        )
        .unwrap();
        std::fs::write(
            dir.join("viagem.md"),
            "# Viagem\n\nRoteiro.\n\n#viagem #cozinha\n",
        )
        .unwrap();
        std::fs::write(dir.join("trilha.md"), "# Trilha\n\n#viagem\n").unwrap();
        let service = Service::new(Vault::open(dir.clone()).unwrap());
        (dir, service)
    }

    #[test]
    fn cache_uses_real_titles_and_tags_from_service_index() {
        let (_dir, service) = seeded_service("real");
        let mut cache = CompletionCache::new();

        // [[ vazio: todos os títulos do índice real, inserts `[[Título]]`.
        let all = cache.items(&service, &trigger(CompletionKind::WikiLink, ""), 8);
        let labels: Vec<&str> = all.iter().map(|i| i.label.as_str()).collect();
        assert!(labels.contains(&"receitas"), "{labels:?}");
        assert!(labels.contains(&"viagem"), "{labels:?}");
        assert!(labels.contains(&"trilha"), "{labels:?}");
        let receitas = all.iter().find(|i| i.label == "receitas").unwrap();
        assert_eq!(receitas.insert_text, "[[receitas]]");

        // [[ filtrado pelo prefixo/query, com replace_range do gatilho.
        let filtered = cache.items(&service, &trigger(CompletionKind::WikiLink, "recei"), 8);
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].label, "receitas");
        assert_eq!(filtered[0].replace_range, 5..10);

        // #tag: tags reais com contagem do índice (viagem aparece 2×).
        let tags = cache.items(&service, &trigger(CompletionKind::Tag, "via"), 8);
        assert_eq!(tags.len(), 1);
        assert_eq!(tags[0].label, "#viagem");
        assert_eq!(tags[0].insert_text, "#viagem");
    }

    #[test]
    fn cache_rebuilds_when_index_revision_changes_after_save() {
        let (dir, mut service) = seeded_service("rev");
        let mut cache = CompletionCache::new();
        let before = cache.items(&service, &trigger(CompletionKind::Tag, "nova"), 8);
        assert!(before.is_empty());

        // Salvar pela fronteira do serviço sobe a revision do índice — o
        // cache refez os dados na próxima consulta, sem reconstruir o shell.
        let disk = std::fs::read_to_string(dir.join("trilha.md")).unwrap();
        service
            .save("trilha.md", &format!("{disk}#nova\n"), &disk)
            .unwrap();
        let after = cache.items(&service, &trigger(CompletionKind::Tag, "nova"), 8);
        assert_eq!(after.len(), 1);
        assert_eq!(after[0].label, "#nova");
    }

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
