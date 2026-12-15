//! `EditorService` — a fronteira pública do `nexus-service` (spec §3 + adendo).
//!
//! Contrato do adendo do CTO, implementado aqui:
//!
//! - **`apply_edit` devolve DELTA obrigatório**: [`EditOutcome`] com o delta
//!   (intervalo em bytes + inserção), os intervalos de highlight invalidados e
//!   o offset de seleção pós-edição **em bytes**.
//! - **`highlights()` completo só na abertura** ([`OpenNote::highlights`]);
//!   atualizações incrementais via [`OpenNote::highlights_in_range`].
//! - **Completion** devolve `{label, insert_text, replace_range, kind}` com
//!   `replace_range` em bytes ([`CompletionSuggestion`]).
//! - **Leituras de disco no serviço**: [`EditorService::open_note`] via
//!   `Vault` (resolução de caminho por `safe_join`) e o temporário
//!   [`EditorService::open_note_at`] para o spike GPUI. UTF-8 inválido é erro
//!   tipado ([`ServiceError::InvalidUtf8`]); CRLF é preservado (o serviço não
//!   toca em finais de linha).
//! - **Conflito de gravação nunca sobrescreve silenciosamente**: retorna
//!   [`ServiceError::ConflictDetected`] com o texto do disco.
//! - **`poll_events` P0**: [`ServiceEvent::SaveFinished`] e
//!   [`ServiceEvent::ExternalChangeDetected`]; a F4 acrescentou
//!   [`ServiceEvent::IndexStateChanged`], [`ServiceEvent::VaultChanged`] e
//!   [`ServiceEvent::RecoveryAvailable`] (extensões autorizadas de §3.5/§3.3).
//!   Save assíncrono, conflito e recovery vivem em
//!   [`crate::session_service`].
//!
//! Índice consultável (F4 §3.1) vive em [`crate::index_service`]: o serviço é
//! dono do índice real (`nexus-storage`), com busca, tags, metadados e estado.
//!
//! Undo/redo permanece no buffer do frontend (adendo); o serviço é sem estado
//! de histórico.

use crate::completion::{self, CompletionKind};
use crate::events::ServiceEvent;
use nexus_core::markdown::{highlight_ranges, HighlightSpan};
use nexus_storage::index::{self, Index, IndexMsg, IndexWithSqlite};
use nexus_storage::save_queue::SaveWorker;
use nexus_storage::settings::Settings;
use nexus_storage::vault::Vault;
use std::collections::{HashMap, HashSet, VecDeque};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::mpsc::Receiver;

/// Erro tipado da fronteira de serviço.
#[derive(Debug, Clone, PartialEq)]
pub enum ServiceError {
    /// O arquivo existe mas não é UTF-8 válido (adendo: erro tipado).
    InvalidUtf8 { path: PathBuf },
    /// Gravação externa detectada: o texto em disco difere da base do
    /// frontend. **Nunca sobrescreve**; traz o texto do disco para o
    /// frontend decidir (merge manual ou prompt de conflito).
    ConflictDetected {
        rel: String,
        disk_text: String,
        local_text: String,
    },
    /// Erro de I/O ou de caminho (mensagem do `Vault`/filesystem).
    Io(String),
    /// O índice ainda não está pronto para consulta (build em andamento).
    IndexNotReady,
    /// Nome vazio (ou só espaços) para criar/renomear um item.
    InvalidName { name: String },
    /// O item indicado não existe mais no vault.
    NotFound { rel: String },
    /// O caminho de destino não é uma pasta.
    NotADirectory { rel: String },
    /// A operação só vale para notas, não para pastas.
    NotANote { rel: String },
    /// Caminho relativo inválido (fora do vault ou não normalizável).
    InvalidPath { rel: String },
    /// `resolve_conflict` chamado sem conflito pendente para a nota.
    NoActiveConflict { rel: String },
    /// O worker de escrita não existe mais (fila fechada).
    SaveQueueClosed { rel: String },
    /// `flush` não recebeu desfecho para uma nota que estava pendente.
    PendingSaveLost { rel: String },
}

impl From<String> for ServiceError {
    fn from(message: String) -> Self {
        ServiceError::Io(message)
    }
}

/// Uma nota aberta pelo serviço, com os highlights completos computados na
/// abertura (adendo: `highlights()` integral só aqui).
#[derive(Debug, Clone)]
pub struct OpenNote {
    /// Caminho relativo no vault (vazio em [`EditorService::open_note_at`]).
    pub rel: String,
    /// Caminho absoluto de origem.
    pub path: PathBuf,
    /// Texto integral, exatamente como está no disco (CRLF preservado).
    pub text: String,
    highlights: Vec<HighlightSpan>,
}

impl OpenNote {
    /// Highlights completos da nota, computados na abertura.
    pub fn highlights(&self) -> &[HighlightSpan] {
        &self.highlights
    }

    /// Recomputa highlights apenas dentro do intervalo de bytes pedido,
    /// expandido para os limites de linha que o cercam (as âncoras de
    /// highlight não são cortadas ao meio). Atualiza o cache interno e
    /// devolve os spans absolutos da janela.
    ///
    /// É o caminho incremental do adendo: depois de um [`EditOutcome`], o
    /// frontend chama isto só para os trechos invalidados.
    pub fn highlights_in_range(&mut self, range: Range<usize>) -> Vec<HighlightSpan> {
        let start = range.start.min(self.text.len());
        let end = range.end.min(self.text.len());
        if start >= end {
            return Vec::new();
        }
        // Expande a janela até limites de linha para não truncar spans.
        let win_start = self.text[..start].rfind('\n').map(|i| i + 1).unwrap_or(0);
        let win_end = self.text[end..]
            .find('\n')
            .map(|i| end + i)
            .unwrap_or(self.text.len());

        let window = &self.text[win_start..win_end];
        let spans: Vec<HighlightSpan> = highlight_ranges(window)
            .into_iter()
            .map(|span| HighlightSpan {
                kind: span.kind,
                byte_range: span.byte_range.start + win_start..span.byte_range.end + win_start,
            })
            .collect();

        // Substitui no cache os spans que tocam a janela.
        self.highlights
            .retain(|span| span.byte_range.end <= win_start || span.byte_range.start >= win_end);
        self.highlights.extend(spans.iter().cloned());
        self.highlights.sort_by_key(|span| span.byte_range.start);

        spans
    }
}

/// Delta obrigatório de uma edição (adendo): intervalo em **bytes** do texto
/// antigo que foi substituído + texto inserido.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EditDelta {
    /// Intervalo em bytes do texto antigo que desapareceu.
    pub range: Range<usize>,
    /// Texto que entra no lugar (vazio para remoção pura).
    pub insertion: String,
}

/// Resultado obrigatório de [`apply_edit`] (adendo).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EditOutcome {
    /// O delta da edição.
    pub delta: EditDelta,
    /// Intervalos de byte dos highlights invalidados pela edição (no texto
    /// antigo). O frontend os reprocessa com `highlights_in_range`.
    pub invalidated_highlights: Vec<Range<usize>>,
    /// Seleção pós-edição, em **bytes**, no texto novo.
    pub selection_byte: usize,
}

/// Calcula o delta mínimo entre dois textos (prefixo/sufixo comum em bytes)
/// e os highlights invalidados. `selection_byte` é a seleção desejada no
/// texto novo (em bytes); o serviço só a devolve validada.
pub fn apply_edit(
    old_text: &str,
    new_text: &str,
    old_highlights: &[HighlightSpan],
    selection_byte: usize,
) -> EditOutcome {
    let old = old_text.as_bytes();
    let new = new_text.as_bytes();

    // Prefixo comum, sem cortar ponto de código UTF-8.
    let mut prefix = 0usize;
    while prefix < old.len() && prefix < new.len() && old[prefix] == new[prefix] {
        prefix += 1;
    }
    while prefix > 0 && !new_text.is_char_boundary(prefix) {
        prefix -= 1;
    }

    // Sufixo comum, respeitando o prefixo.
    let mut suffix = 0usize;
    while suffix < old.len() - prefix
        && suffix < new.len() - prefix
        && old[old.len() - 1 - suffix] == new[new.len() - 1 - suffix]
    {
        suffix += 1;
    }
    while suffix > 0 && !new_text.is_char_boundary(new.len() - suffix) {
        suffix -= 1;
    }

    let delta = EditDelta {
        range: prefix..old.len() - suffix,
        insertion: new_text[prefix..new.len() - suffix].to_string(),
    };

    // Highlights invalidados: todo span antigo que intersecta o intervalo
    // editado (expandido em 1 byte para pegar âncoras adjacentes).
    let edited = delta.range.start.saturating_sub(1)..(delta.range.end + 1).min(old_text.len());
    let invalidated = old_highlights
        .iter()
        .filter(|span| span.byte_range.start < edited.end && span.byte_range.end > edited.start)
        .map(|span| span.byte_range.clone())
        .collect();

    EditOutcome {
        delta,
        invalidated_highlights: invalidated,
        selection_byte: selection_byte.min(new_text.len()),
    }
}

/// Uma sugestão de completion na fronteira do serviço (adendo).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompletionSuggestion {
    /// Texto mostrado no popup.
    pub label: String,
    /// Texto inserido ao aceitar.
    pub insert_text: String,
    /// Intervalo em **bytes** do texto a substituir (o gatilho + query).
    pub replace_range: Range<usize>,
    /// Tipo do gatilho.
    pub kind: CompletionKind,
}

/// Detecta o gatilho de completion na posição do cursor.
///
/// Entrada e saída em **bytes**: internamente a detecção existente é em
/// índices de caractere (o toolkit legado conta chars); a fronteira converte, cumprindo o
/// adendo sem mudar o comportamento testado de [`completion::detect_trigger`].
pub fn detect_completion(text: &str, cursor_byte: usize) -> Option<CompletionSuggestion> {
    let cursor = text[..cursor_byte.min(text.len())].chars().count();
    let (kind, trigger_char, query) = completion::detect_trigger(text, cursor)?;
    let replace_start = char_to_byte(text, trigger_char);
    let replace_end = char_to_byte(text, cursor);
    Some(CompletionSuggestion {
        label: query,
        insert_text: String::new(),
        replace_range: replace_start..replace_end,
        kind,
    })
}

/// Constrói as sugestões de completion para um gatilho detectado.
pub fn completion_items(
    index: Option<&nexus_storage::index::Index>,
    trigger: &CompletionSuggestion,
    limit: usize,
) -> Vec<CompletionSuggestion> {
    let query = &trigger.label;
    completion::build_items(index, trigger.kind, query, limit)
        .into_iter()
        .map(|item| CompletionSuggestion {
            label: item.label,
            insert_text: item.insert,
            replace_range: trigger.replace_range.clone(),
            kind: trigger.kind,
        })
        .collect()
}

fn char_to_byte(text: &str, char_index: usize) -> usize {
    text.char_indices()
        .nth(char_index)
        .map(|(byte, _)| byte)
        .unwrap_or(text.len())
}

/// Lê bytes de um caminho já resolvido, com o erro tipado de UTF-8.
pub(crate) fn read_note_bytes(path: &Path) -> Result<String, ServiceError> {
    let bytes = std::fs::read(path).map_err(|e| ServiceError::Io(e.to_string()))?;
    String::from_utf8(bytes).map_err(|_| ServiceError::InvalidUtf8 {
        path: path.to_path_buf(),
    })
}

/// A fronteira de serviço: notas, índice real, settings e fila de eventos.
pub struct EditorService {
    vault: Vault,
    events: VecDeque<ServiceEvent>,
    index: Option<IndexWithSqlite>,
    index_rx: Option<Receiver<IndexMsg>>,
    index_progress: Option<(usize, usize)>,
    revision: u64,
    /// Cópia viva das settings (o dono do arquivo continua sendo
    /// `nexus_storage::settings`; ver [`crate::workspace_service`]).
    settings: Settings,
    /// `None` = `settings::settings_path()` padrão; testes usam um arquivo
    /// próprio, sempre no mesmo formato JSON.
    settings_path: Option<PathBuf>,
    /// Fila de escrita do storage (§3.5): coalescing, cancelamento e
    /// detecção de conflito por mtime, sem fork no serviço.
    pub(crate) save_worker: SaveWorker,
    /// Notas com escrita assíncrona enfileirada e ainda sem desfecho.
    pub(crate) pending_saves: HashSet<String>,
    /// Último desfecho por nota, devolvido por [`EditorService::flush`].
    pub(crate) save_results: HashMap<String, Result<(), ServiceError>>,
    /// Conflitos aguardando escolha: `rel` → base conhecida do frontend.
    pub(crate) conflicts: HashMap<String, String>,
    /// Base enviada junto com cada `save_async` (usada no three-way).
    pub(crate) async_bases: HashMap<String, String>,
    /// Journals já anunciados via `RecoveryAvailable` (evita repetir evento).
    pub(crate) recovery_announced: HashSet<String>,
}

impl EditorService {
    pub fn new(vault: Vault) -> Self {
        Self::build(vault, None)
    }

    /// Mesmo serviço, com `settings.json` em um caminho explícito (testes e
    /// perfis alternativos). O formato é exatamente o do
    /// `nexus_storage::settings` (`serde_json` pretty, mesma struct).
    pub fn new_with_settings_path(vault: Vault, path: PathBuf) -> Self {
        Self::build(vault, Some(path))
    }

    fn build(vault: Vault, settings_path: Option<PathBuf>) -> Self {
        let root = vault.root.clone();
        // O serviço é o dono do índice real: abre o SQLite existente (com
        // migração do JSON legado) e sincroniza com o vault; sem SQLite,
        // cai para um índice em memória montado na hora.
        let index = match index::open_or_migrate(root.clone(), &vault) {
            Ok(hybrid) => Some(hybrid),
            Err(_) => {
                let mut inner = Index::default();
                inner.sync_from_vault(&vault);
                Some(IndexWithSqlite::from_index(root, inner))
            }
        };
        // O serviço é o dono das settings (§3.6): carrega uma vez e mantém a
        // cópia viva para as consultas de workspace.
        let settings = match &settings_path {
            Some(path) => std::fs::read_to_string(path)
                .ok()
                .and_then(|text| serde_json::from_str::<Settings>(&text).ok())
                .unwrap_or_default(),
            None => Settings::load(),
        };
        let mut service = Self {
            vault,
            events: VecDeque::new(),
            index,
            index_rx: None,
            index_progress: None,
            revision: 1,
            settings,
            settings_path,
            save_worker: SaveWorker::spawn(),
            pending_saves: HashSet::new(),
            save_results: HashMap::new(),
            conflicts: HashMap::new(),
            async_bases: HashMap::new(),
            recovery_announced: HashSet::new(),
        };
        // Journals de uma sessão anterior: o frontend sabe quais notas têm
        // recovery disponível sem varrer o disco.
        service.announce_recoveries();
        service
    }

    /// Abre uma nota do vault por caminho relativo (adendo: leitura via
    /// `Vault`). UTF-8 inválido vira [`ServiceError::InvalidUtf8`]; o texto
    /// volta integral, CRLF preservado, com os highlights completos.
    pub fn open_note(&self, rel: &str) -> Result<OpenNote, ServiceError> {
        let path = self.vault.absolute(rel)?;
        let text = read_note_bytes(&path)?;
        Ok(OpenNote {
            rel: rel.to_string(),
            path,
            highlights: highlight_ranges(&text),
            text,
        })
    }

    /// Abre um arquivo por caminho absoluto — **temporário para o spike
    /// GPUI**, sem passar pelo vault (adendo). Mesmos erros tipados.
    pub fn open_note_at(&self, path: &Path) -> Result<OpenNote, ServiceError> {
        let text = read_note_bytes(path)?;
        Ok(OpenNote {
            rel: String::new(),
            path: path.to_path_buf(),
            highlights: highlight_ranges(&text),
            text,
        })
    }

    /// Grava uma nota de forma síncrona. Se o texto em disco mudou desde a
    /// base conhecida do frontend, **não sobrescreve**: devolve
    /// [`ServiceError::ConflictDetected`] com o texto do disco, registra o
    /// conflito para [`EditorService::resolve_conflict`] e emite
    /// `ExternalChangeDetected`. Em caso de sucesso ou erro de I/O, registra
    /// `SaveFinished`. O save confirmado limpa o journal de recovery da nota.
    pub fn save(&mut self, rel: &str, text: &str, base_text: &str) -> Result<(), ServiceError> {
        let path = self.vault.absolute(rel)?;
        let disk_text = read_note_bytes(&path)?;

        if disk_text != base_text {
            self.register_conflict(rel, base_text, text);
            return Err(ServiceError::ConflictDetected {
                rel: rel.to_string(),
                disk_text,
                local_text: text.to_string(),
            });
        }

        match self.vault.save(rel, text) {
            Ok(()) => {
                // O serviço é o dono do índice: a nota salva entra nele agora,
                // e a revisão muda para o frontend descartar caches.
                if let Some(index) = self.index.as_mut() {
                    index.upsert(rel, text);
                    self.revision += 1;
                }
                // Save confirmado: o journal de recovery desta nota já não é
                // necessário, e qualquer conflito pendente foi superado.
                self.clear_recovery(rel);
                self.conflicts.remove(rel);
                self.events.push_back(ServiceEvent::SaveFinished {
                    rel: rel.into(),
                    success: true,
                    error: None,
                });
                Ok(())
            }
            Err(e) => {
                self.events.push_back(ServiceEvent::SaveFinished {
                    rel: rel.into(),
                    success: false,
                    error: Some(e.clone()),
                });
                Err(ServiceError::Io(e))
            }
        }
    }

    /// Drena a fila de eventos (`SaveFinished`, `ExternalChangeDetected`,
    /// `IndexStateChanged`, `VaultChanged`, `RecoveryAvailable`), aplicando
    /// primeiro os desfechos do worker de escrita e depois o progresso do
    /// build do índice.
    pub fn poll_events(&mut self) -> Vec<ServiceEvent> {
        self.poll_saves();
        self.poll_index();
        self.events.drain(..).collect()
    }

    /// Acesso ao vault (para o frontend reusar rescan/índice).
    pub fn vault(&self) -> &Vault {
        &self.vault
    }

    // ------------------------------------------ settings/workspace (internos)

    pub(crate) fn vault_mut(&mut self) -> &mut Vault {
        &mut self.vault
    }

    pub(crate) fn settings_ref(&self) -> &Settings {
        &self.settings
    }

    pub(crate) fn settings_mut(&mut self) -> &mut Settings {
        &mut self.settings
    }

    pub(crate) fn settings_file(&self) -> PathBuf {
        self.settings_path
            .clone()
            .unwrap_or_else(nexus_storage::settings::settings_path)
    }

    // ---------------------------------------------------- índice (internos)

    pub(crate) fn index(&self) -> Option<&IndexWithSqlite> {
        self.index.as_ref()
    }

    pub(crate) fn index_mut(&mut self) -> Option<&mut IndexWithSqlite> {
        self.index.as_mut()
    }

    pub(crate) fn set_index(&mut self, index: Option<IndexWithSqlite>) {
        self.index = index;
    }

    pub(crate) fn index_progress(&self) -> Option<(usize, usize)> {
        self.index_progress
    }

    pub(crate) fn set_index_progress(&mut self, progress: Option<(usize, usize)>) {
        self.index_progress = progress;
    }

    pub(crate) fn revision(&self) -> u64 {
        self.revision
    }

    pub(crate) fn bump_revision(&mut self) {
        self.revision += 1;
    }

    pub(crate) fn push_event(&mut self, event: ServiceEvent) {
        self.events.push_back(event);
    }

    /// Re-sincroniza o índice (memória + SQLite) com o vault e muda a revisão.
    ///
    /// Usado pelas operações de vault (§3.3): depois de criar/renomear/mover/
    /// remover, busca, metadados e conexões enxergam o resultado.
    pub(crate) fn resync_index_from_vault(&mut self) {
        if let Some(index) = self.index.as_mut() {
            index.open_and_sync(&self.vault);
        }
        self.bump_revision();
    }

    pub(crate) fn begin_build(&mut self, total: usize) {
        self.index_progress = Some((0, total));
        let state = self.index_state();
        self.push_event(ServiceEvent::IndexStateChanged { state });
    }

    pub(crate) fn take_index_rx(&mut self) -> Option<Receiver<IndexMsg>> {
        self.index_rx.take()
    }

    pub(crate) fn put_index_rx(&mut self, rx: Option<Receiver<IndexMsg>>) {
        self.index_rx = rx;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_vault() -> (std::path::PathBuf, Vault) {
        use std::sync::atomic::{AtomicU32, Ordering};
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let n = NEXT.fetch_add(1, Ordering::SeqCst);
        let dir =
            std::env::temp_dir().join(format!("nexus-service-test-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let vault = Vault::open(dir.clone()).unwrap();
        (dir, vault)
    }

    #[test]
    fn apply_edit_produces_minimal_delta() {
        let old = "corpo **negrito** fim";
        let new = "corpo **negrito** e fim";
        let outcome = apply_edit(old, new, &[], 23);
        assert_eq!(outcome.delta.range, 18..18);
        assert_eq!(outcome.delta.insertion, "e ");
        assert_eq!(outcome.selection_byte, 23);
    }

    #[test]
    fn apply_edit_reports_invalidated_highlights() {
        let old = "antes **negrito** depois";
        let highlights = highlight_ranges(old);
        assert!(!highlights.is_empty());
        let new = "antes **negrito maior** depois";
        let outcome = apply_edit(old, new, &highlights, 10);
        assert!(!outcome.invalidated_highlights.is_empty());
        assert!(outcome
            .invalidated_highlights
            .iter()
            .any(|range| range.start >= 5 && range.end <= 17));
    }

    #[test]
    fn open_note_returns_typed_error_for_invalid_utf8() {
        let (dir, vault) = temp_vault();
        let path = vault.absolute("bin.md").unwrap();
        std::fs::write(&path, [0xff, 0xfe, b'a']).unwrap();
        match EditorService::new(vault).open_note("bin.md") {
            Err(ServiceError::InvalidUtf8 { path: p }) => assert_eq!(p, path),
            other => panic!("esperado InvalidUtf8, obtido {other:?}"),
        }
        let _ = dir;
    }

    #[test]
    fn open_note_preserves_crlf_and_computes_full_highlights() {
        let (_dir, vault) = temp_vault();
        let path = vault.absolute("nota.md").unwrap();
        std::fs::write(&path, "# Título\r\n\r\ncorpo **negrito**\r\n").unwrap();

        let service = EditorService::new(vault);
        let note = service.open_note("nota.md").unwrap();
        assert_eq!(note.text, "# Título\r\n\r\ncorpo **negrito**\r\n");
        assert!(note
            .highlights()
            .iter()
            .any(|span| span.byte_range.start >= 16
                && span.kind == nexus_core::markdown::HighlightKind::Bold));
    }

    #[test]
    fn highlights_in_range_recomputes_only_the_window() {
        let (_dir, vault) = temp_vault();
        let path = vault.absolute("nota.md").unwrap();
        let text = "# Um\n\nlinha **um**\n\nlinha **dois**\n";
        std::fs::write(&path, text).unwrap();

        let service = EditorService::new(vault);
        let mut note = service.open_note("nota.md").unwrap();
        let bold = |spans: &[HighlightSpan], from: usize| {
            spans
                .iter()
                .filter(|s| s.kind == nexus_core::markdown::HighlightKind::Bold)
                .filter(|s| s.byte_range.start >= from)
                .count()
        };
        assert_eq!(bold(note.highlights(), 0), 2);

        // Janela que cobre só o segundo bloco.
        let spans = note.highlights_in_range(20..text.len());
        assert_eq!(bold(&spans, 0), 1);
        assert!(spans[0].byte_range.start >= 20);
        // O cache continua com os mesmos spans de negrito.
        assert_eq!(bold(note.highlights(), 0), 2);
    }

    #[test]
    fn save_conflict_returns_disk_text_and_never_overwrites() {
        let (_dir, vault) = temp_vault();
        let path = vault.absolute("nota.md").unwrap();
        std::fs::write(&path, "disco original").unwrap();

        let mut service = EditorService::new(vault);
        let result = service.save("nota.md", "minha edição", "base antiga");
        match result {
            Err(ServiceError::ConflictDetected {
                disk_text,
                local_text,
                ..
            }) => {
                assert_eq!(disk_text, "disco original");
                assert_eq!(local_text, "minha edição");
            }
            other => panic!("esperado ConflictDetected, obtido {other:?}"),
        }
        // O disco permanece intacto.
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "disco original");

        let events = service.poll_events();
        assert!(events.contains(&ServiceEvent::ExternalChangeDetected {
            rel: "nota.md".into()
        }));
    }

    #[test]
    fn save_success_emits_save_finished_and_writes() {
        let (_dir, vault) = temp_vault();
        let path = vault.absolute("nota.md").unwrap();
        std::fs::write(&path, "base").unwrap();

        let mut service = EditorService::new(vault);
        service.save("nota.md", "base atualizada", "base").unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "base atualizada");

        let events = service.poll_events();
        assert_eq!(
            events,
            vec![ServiceEvent::SaveFinished {
                rel: "nota.md".into(),
                success: true,
                error: None,
            }]
        );
    }

    #[test]
    fn detect_completion_returns_byte_replace_range() {
        let text = "Veja [[nota";
        let trigger = detect_completion(text, text.len()).unwrap();
        assert_eq!(trigger.kind, CompletionKind::WikiLink);
        assert_eq!(trigger.replace_range, 5..11);

        let tag_text = "texto #importante";
        let tag = detect_completion(tag_text, tag_text.len()).unwrap();
        assert_eq!(tag.kind, CompletionKind::Tag);
        assert_eq!(tag.replace_range, 6..17);
    }

    #[test]
    fn open_note_at_reads_absolute_path_for_spike() {
        let (dir, vault) = temp_vault();
        let path = dir.join("fora.md");
        std::fs::write(&path, "fora do vault").unwrap();

        let service = EditorService::new(vault);
        let note = service.open_note_at(&path).unwrap();
        assert_eq!(note.text, "fora do vault");
        assert_eq!(note.path, path);
    }
}
