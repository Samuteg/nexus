//! Índice consultável (spec F4 §3.1) — busca, tags, metadados e estado.
//!
//! O serviço é o dono do índice real (decisão do CTO, §3.8.1): build e
//! persistência SQLite via `nexus-storage`, sem toolkit de UI. O índice é
//! aberto/migrado no [`EditorService::new`] e reconstruído por
//! [`EditorService::rebuild_index`] com progresso via
//! [`ServiceEvent::IndexStateChanged`].
//!
//! Regras do contrato (§3, §3.8.4):
//! - offsets em **bytes**; tarefas e headings expostos por **linha** (`usize`);
//! - `limit` explícito onde a lista cresce (busca, grafo);
//! - `revision` barata que muda quando o índice muda;
//! - erros tipados estendendo [`ServiceError`], nunca `String` solta.

use crate::events::ServiceEvent;
use crate::service::{EditorService, ServiceError};
use nexus_core::markdown::Heading;
use nexus_storage::index::{self, Index, IndexMsg, IndexWithSqlite};
use std::time::SystemTime;

pub use nexus_storage::index::{Backlink, SearchHit};

/// Fase do índice: pronto ou em construção com progresso.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IndexPhase {
    /// Índice disponível para consulta.
    Ready,
    /// Construção em andamento.
    Building { done: usize, total: usize },
}

/// Estado do índice com a revisão que muda quando ele muda.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IndexState {
    pub phase: IndexPhase,
    /// Incrementa a cada reconstrução ou edição indexada.
    pub revision: u64,
}

impl IndexState {
    pub fn ready(revision: u64) -> Self {
        Self {
            phase: IndexPhase::Ready,
            revision,
        }
    }

    pub fn is_ready(&self) -> bool {
        matches!(self.phase, IndexPhase::Ready)
    }
}

/// Metadados de uma nota, o suficiente para painéis (outline, tags, contagens).
///
/// `headings` vem por **linha** (decisão §3.8.4); converter linha→byte é do
/// frontend, que tem o texto vivo.
#[derive(Clone, Debug)]
pub struct NoteMeta {
    pub rel: String,
    pub title: String,
    pub tags: Vec<String>,
    pub headings: Vec<Heading>,
    pub words: usize,
    pub chars: usize,
    pub mtime: Option<SystemTime>,
}

impl NoteMeta {
    fn from_indexed(note: &index::IndexedNote) -> Self {
        Self {
            rel: note.rel.clone(),
            title: note.title.clone(),
            tags: note.tags.clone(),
            headings: note.headings.clone(),
            words: note.words,
            chars: note.chars,
            mtime: note.mtime,
        }
    }
}

/// Filtro de prioridade do painel de Tarefas (espelha `app.rs`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TaskPriorityFilter {
    #[default]
    All,
    High,
    Medium,
    Low,
    /// Tarefas sem prioridade inline.
    Unprioritized,
}

/// Filtro de prazo do painel de Tarefas (espelha `app.rs`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TaskDueFilter {
    #[default]
    All,
    /// Abertas com `due < today`.
    Overdue,
    /// `due == today`, em qualquer estado.
    Today,
    /// Sem prazo.
    Without,
}

/// Critérios do painel de Tarefas (espelha `app.rs::TaskFilter`).
///
/// `today` (`YYYY-MM-DD`) vem do relógio do frontend para os testes ficarem
/// determinísticos.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TaskFilter {
    pub priority: TaskPriorityFilter,
    /// `None` mostra todos os projetos; comparação sem caixa.
    pub project: Option<String>,
    pub due: TaskDueFilter,
    /// `false` esconde tarefas concluídas.
    pub show_done: bool,
    pub today: String,
}

/// Uma tarefa pronta para o painel.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaskItem {
    pub rel: String,
    pub note_title: String,
    /// Linha zero-based dentro da nota (decisão §3.8.4).
    pub line: usize,
    pub done: bool,
    pub text: String,
    pub priority: Option<u8>,
    pub due: Option<String>,
    pub project: Option<String>,
}

/// Página de tarefas filtradas, com a revisão do índice que a gerou.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaskPage {
    pub items: Vec<TaskItem>,
    pub revision: u64,
}

impl EditorService {
    /// Executa a busca do índice real. `limit` corta a lista (0 = sem
    /// resultados). Erro tipado quando o índice ainda não está pronto.
    pub fn search(&mut self, query: &str, limit: usize) -> Result<Vec<SearchHit>, ServiceError> {
        let Some(index) = self.index_ref() else {
            return Err(ServiceError::IndexNotReady);
        };
        Ok(index.search(query, limit))
    }

    /// Tags do vault com contagem, ordenadas por frequência (como na referência).
    pub fn tags(&self) -> Vec<(String, usize)> {
        self.index_ref().map(Index::all_tags).unwrap_or_default()
    }

    /// Metadados da nota (tags, headings por linha, contagens, mtime).
    pub fn note_meta(&self, rel: &str) -> Option<NoteMeta> {
        self.index_ref()
            .and_then(|index| index.get(rel))
            .map(NoteMeta::from_indexed)
    }

    /// Tarefas do índice, filtradas e ordenadas como o painel de referência.
    pub fn tasks(&self, filter: &TaskFilter) -> Result<TaskPage, ServiceError> {
        let revision = self.revision();
        let Some(index) = self.index_ref() else {
            return Err(ServiceError::IndexNotReady);
        };
        let items: Vec<TaskItem> = index
            .entries
            .values()
            .flat_map(|entry| {
                entry.tasks.iter().map(|task| TaskItem {
                    rel: task.rel.clone(),
                    note_title: task.note_title.clone(),
                    line: task.line,
                    done: task.done,
                    text: task.text.clone(),
                    priority: task.priority,
                    due: task.due.clone(),
                    project: task.project.clone(),
                })
            })
            .collect();
        Ok(TaskPage {
            items: filter_tasks(&items, filter),
            revision,
        })
    }

    /// Estado atual do índice e sua revisão.
    pub fn index_state(&self) -> IndexState {
        if let Some((done, total)) = self.index_progress() {
            return IndexState {
                phase: IndexPhase::Building { done, total },
                revision: self.revision(),
            };
        }
        IndexState::ready(self.revision())
    }

    // ------------------------------------------------------------ internos

    pub(crate) fn index_ref(&self) -> Option<&Index> {
        self.index().map(|hybrid| &**hybrid)
    }

    pub(crate) fn adopt_index(&mut self, hybrid: IndexWithSqlite) {
        self.set_index(Some(hybrid));
        self.bump_revision();
        let state = self.index_state();
        self.push_event(ServiceEvent::IndexStateChanged { state });
    }

    /// Reindexa de forma assíncrona, com progresso em `IndexStateChanged`.
    ///
    /// O frontend decide quando drenar (`poll_events`); a fila de mensagens é
    /// consumida junto com os demais eventos.
    pub fn rebuild_index(&mut self) {
        let rels = index::collect_note_rels(self.vault());
        let root = self.vault().root.clone();
        self.begin_build(rels.len());
        let rx = index::spawn_build(root, rels);
        self.put_index_rx(Some(rx));
    }

    /// Aguarda o índice ficar pronto (uso em testes e no spike).
    ///
    /// Drena mensagens de build até `Ready` ou até o timeout; devolve o
    /// estado final. Não usa canais bloqueantes: dorme pouco entre tentativas.
    pub fn wait_index(&mut self) -> IndexState {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        loop {
            self.poll_index();
            let state = self.index_state();
            if state.is_ready() || std::time::Instant::now() >= deadline {
                return state;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }

    pub(crate) fn poll_index(&mut self) {
        let Some(rx) = self.take_index_rx() else {
            return;
        };
        let mut done = None;
        while let Ok(msg) = rx.try_recv() {
            match msg {
                IndexMsg::Progress { done: d, total } => {
                    self.set_index_progress(Some((d, total)));
                    let state = self.index_state();
                    self.push_event(ServiceEvent::IndexStateChanged { state });
                }
                IndexMsg::Done(idx) => done = Some(*idx),
            }
        }
        if let Some(idx) = done {
            let root = self.vault().root.clone();
            let hybrid = IndexWithSqlite::from_index(root, idx);
            hybrid.persist().ok();
            self.set_index_progress(None);
            self.adopt_index(hybrid);
        } else {
            self.put_index_rx(Some(rx));
        }
    }
}

/// Ordenação de tarefas da referência: abertas primeiro, prioridade 1→3 (sem
/// prioridade por último), prazo ascendente (sem prazo por último), desempate
/// por rel/linha (espelha `app.rs::task_order`).
pub(crate) fn task_order(a: &TaskItem, b: &TaskItem) -> std::cmp::Ordering {
    let priority = |p: Option<u8>| p.unwrap_or(4);
    fn due(d: &Option<String>) -> (u8, &str) {
        match d {
            Some(day) => (0_u8, day.as_str()),
            None => (1_u8, ""),
        }
    }
    a.done
        .cmp(&b.done)
        .then_with(|| priority(a.priority).cmp(&priority(b.priority)))
        .then_with(|| due(&a.due).cmp(&due(&b.due)))
        .then_with(|| a.rel.cmp(&b.rel))
        .then_with(|| a.line.cmp(&b.line))
}

/// Filtra e ordena tarefas (espelha `app.rs::filter_sort_tasks`).
pub(crate) fn filter_tasks(tasks: &[TaskItem], criteria: &TaskFilter) -> Vec<TaskItem> {
    let mut shown: Vec<TaskItem> = tasks
        .iter()
        .filter(|task| {
            if !criteria.show_done && task.done {
                return false;
            }
            if let Some(project) = &criteria.project {
                let task_project = task.project.as_deref().map(str::to_lowercase);
                if task_project.as_deref() != Some(project.to_lowercase().as_str()) {
                    return false;
                }
            }
            let priority_ok = match criteria.priority {
                TaskPriorityFilter::All => true,
                TaskPriorityFilter::High => task.priority == Some(1),
                TaskPriorityFilter::Medium => task.priority == Some(2),
                TaskPriorityFilter::Low => task.priority == Some(3),
                TaskPriorityFilter::Unprioritized => task.priority.is_none(),
            };
            if !priority_ok {
                return false;
            }
            match criteria.due {
                TaskDueFilter::All => true,
                TaskDueFilter::Overdue => {
                    !task.done
                        && task
                            .due
                            .as_deref()
                            .is_some_and(|d| d < criteria.today.as_str())
                }
                TaskDueFilter::Today => task.due.as_deref() == Some(criteria.today.as_str()),
                TaskDueFilter::Without => task.due.is_none(),
            }
        })
        .cloned()
        .collect();
    shown.sort_by(task_order);
    shown
}

#[cfg(test)]
mod tests {
    use super::*;
    use nexus_storage::vault::Vault;

    fn temp_dir(tag: &str) -> std::path::PathBuf {
        use std::sync::atomic::{AtomicU32, Ordering};
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let n = NEXT.fetch_add(1, Ordering::SeqCst);
        let dir =
            std::env::temp_dir().join(format!("nexus-service-f4-{tag}-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn seeded_service(tag: &str) -> EditorService {
        let dir = temp_dir(tag);
        std::fs::write(
            dir.join("receitas.md"),
            "# Receitas\n\nBolo de cenoura com cobertura.\n\n#cozinha #doce\n\n## Ingredientes\n\n- [ ] comprar cenoura\n",
        )
        .unwrap();
        std::fs::write(
            dir.join("viagem.md"),
            "# Viagem\n\nRoteiro para a serra, com trilha e café.\n\n#viagem\n\nVeja [[receitas]].\n",
        )
        .unwrap();
        std::fs::write(
            dir.join("tarefas.md"),
            "# Tarefas\n\n- [ ] pagar contas !p1 @2026-12-10 #projeto/Casa\n- [x] comprar pão !p3 #projeto/casa\n- [ ] ler livro @2026-12-12\n- [ ] sem extras\n",
        )
        .unwrap();
        let vault = Vault::open(dir).unwrap();
        EditorService::new(vault)
    }

    #[test]
    fn index_is_ready_at_open_with_revision() {
        let service = seeded_service("ready");
        let state = service.index_state();
        assert!(state.is_ready());
        assert!(state.revision >= 1);
    }

    #[test]
    fn search_finds_by_content_and_by_title() {
        let mut service = seeded_service("search");
        let by_content = service.search("cenoura", 10).unwrap();
        assert_eq!(by_content.len(), 1);
        assert_eq!(by_content[0].rel, "receitas.md");

        let by_title = service.search("viagem", 10).unwrap();
        assert!(by_title.iter().any(|hit| hit.rel == "viagem.md"));

        assert!(service.search("   ", 10).unwrap().is_empty());
    }

    #[test]
    fn search_respects_limit_and_tag_query() {
        let mut service = seeded_service("tagsearch");
        let hits = service.search("a", 1).unwrap();
        assert!(hits.len() <= 1);

        let tag_hits = service.search("#viagem", 10).unwrap();
        assert_eq!(tag_hits.len(), 1);
        assert_eq!(tag_hits[0].rel, "viagem.md");
    }

    #[test]
    fn tags_return_counts_sorted_by_frequency() {
        let service = seeded_service("tags");
        let tags = service.tags();
        assert!(tags.contains(&("cozinha".to_string(), 1)));
        assert!(tags.contains(&("doce".to_string(), 1)));
        // Ordenação: contagem desc, depois nome asc.
        let mut sorted = tags.clone();
        sorted.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        assert_eq!(tags, sorted);
    }

    #[test]
    fn note_meta_has_headings_by_line_and_counts() {
        let service = seeded_service("meta");
        let meta = service.note_meta("receitas.md").unwrap();
        // Título do índice vem do nome do arquivo; o heading preserva o texto.
        assert_eq!(meta.title, "receitas");
        assert!(meta.tags.contains(&"cozinha".to_string()));
        assert_eq!(meta.headings[0].text, "Receitas");
        assert_eq!(meta.headings[0].line, 0);
        assert!(meta.headings.iter().any(|h| h.text == "Ingredientes"));
        assert!(meta.words > 0);
        assert!(meta.chars > 0);
        assert!(meta.mtime.is_some());

        assert!(service.note_meta("nao-existe.md").is_none());
    }

    #[test]
    fn tasks_filter_by_priority_project_due_and_done() {
        let service = seeded_service("tasks");
        let base = TaskFilter {
            today: "2026-12-12".into(),
            show_done: true,
            ..TaskFilter::default()
        };

        let all = service.tasks(&base).unwrap();
        assert_eq!(all.items.len(), 5);
        // Concluídas por último e prioridade 1 primeiro.
        assert_eq!(all.items[0].text, "pagar contas");
        assert!(all.items[4].done);
        assert!(all.revision >= 1);

        let high = TaskFilter {
            priority: TaskPriorityFilter::High,
            ..base.clone()
        };
        assert_eq!(service.tasks(&high).unwrap().items.len(), 1);

        let overdue = TaskFilter {
            due: TaskDueFilter::Overdue,
            ..base.clone()
        };
        assert_eq!(
            service.tasks(&overdue).unwrap().items[0].text,
            "pagar contas"
        );

        let today = TaskFilter {
            due: TaskDueFilter::Today,
            ..base.clone()
        };
        assert_eq!(service.tasks(&today).unwrap().items[0].text, "ler livro");

        let without = TaskFilter {
            due: TaskDueFilter::Without,
            ..base.clone()
        };
        assert_eq!(service.tasks(&without).unwrap().items.len(), 3);

        let casa = TaskFilter {
            project: Some("CASA".into()),
            ..base.clone()
        };
        assert_eq!(service.tasks(&casa).unwrap().items.len(), 2);

        let hide_done = TaskFilter {
            show_done: false,
            ..base
        };
        assert_eq!(service.tasks(&hide_done).unwrap().items.len(), 4);
    }

    #[test]
    fn rebuild_emits_progress_and_finishes_ready() {
        let mut service = seeded_service("rebuild");
        let before = service.index_state().revision;
        service.rebuild_index();
        let state = service.wait_index();
        assert!(state.is_ready());
        assert!(state.revision > before);

        // A fila contém ao menos uma atualização de estado do índice.
        let events = service.poll_events();
        assert!(events
            .iter()
            .any(|e| matches!(e, ServiceEvent::IndexStateChanged { .. })));
    }
}
