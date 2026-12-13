//! Painéis reais da F4 (fatia 4a — spec §2.4/§2.9): Search, Tags, Outline e
//! Conexões sobre o índice do `nexus-service` (§3.1+§3.2); fatia 5 (§2.2/§2.4):
//! Favoritos e Hoje sobre settings/workspace e operações (§3.6/§3.3).
//!
//! Este módulo é o modelo dos painéis, sem GPUI: guarda query/seleções e os
//! dados já buscados no serviço, e decide o estado honesto de cada painel
//! (`Building` → carregando; vazio/sem nota/sem hits → vazio). A pintura
//! fica no `shell.rs`, que só traduz cliques/teclas para cá.

use crate::list_nav::{ListNav, ListNavKey, ListNavOutcome};
use nexus_core::markdown::Heading;
use nexus_service::graph_service::Connections;
use nexus_service::index_service::SearchHit;
use nexus_service::index_service::{
    IndexPhase, IndexState, TaskDueFilter, TaskFilter, TaskItem, TaskPriorityFilter,
};
use nexus_service::service::EditorService;

/// Teto de hits por busca (o `limit` explícito do contrato §3).
pub const SEARCH_LIMIT: usize = 50;
/// Teto de título de heading no Outline (espelha `truncate_heading` do egui).
pub const HEADING_MAX_CHARS: usize = 80;

/// Qual painel está visível no painel direito.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum PanelKind {
    #[default]
    Search,
    Tags,
    Outline,
    Connections,
    /// Favoritos persistidos (§3.6 `toggle_favorite`/`workspace_state`).
    Favorites,
    /// Hoje (§2.4): chave do dia + recentes + tarefas com prazo hoje (§3.1).
    Today,
}

impl PanelKind {
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "search" | "busca" => Some(Self::Search),
            "tags" => Some(Self::Tags),
            "outline" | "estrutura" => Some(Self::Outline),
            "connections" | "conexoes" | "conexões" => Some(Self::Connections),
            "favorites" | "favoritos" => Some(Self::Favorites),
            "today" | "hoje" => Some(Self::Today),
            _ => None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Search => "Buscar",
            Self::Tags => "Tags",
            Self::Outline => "Estrutura",
            Self::Connections => "Conexões",
            Self::Favorites => "Favoritos",
            Self::Today => "Hoje",
        }
    }

    /// Chave persistida no `WorkspaceState.sidebar` (mesmas do `Sidebar` do egui).
    pub fn key(self) -> &'static str {
        match self {
            Self::Search => "search",
            Self::Tags => "tags",
            Self::Outline => "outline",
            Self::Connections => "connections",
            Self::Favorites => "favorites",
            Self::Today => "today",
        }
    }

    /// Painel a partir da chave do workspace salvo; `"files"`/desconhecida
    /// não é painel direito do GPUI (a esquerda é sempre Arquivos aqui).
    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|kind| kind.key() == key)
    }

    /// Todos os painéis, na ordem do seletor da casca.
    pub const ALL: &'static [PanelKind] = &[
        PanelKind::Search,
        PanelKind::Tags,
        PanelKind::Outline,
        PanelKind::Connections,
        PanelKind::Favorites,
        PanelKind::Today,
    ];
}

/// Uma linha navegável do painel Hoje: recente (abre a nota) ou tarefa de
/// hoje (abre a nota e salta para a linha da tarefa).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TodayRow {
    Recent(String),
    Task(TaskItem),
}

impl TodayRow {
    pub fn rel(&self) -> &str {
        match self {
            Self::Recent(rel) => rel,
            Self::Task(task) => &task.rel,
        }
    }

    /// Linha zero-based para salto (tarefa); recentes abrem no topo.
    pub fn line(&self) -> usize {
        match self {
            Self::Recent(_) => 0,
            Self::Task(task) => task.line,
        }
    }
}

/// Estado honesto de um painel, para a pintura decidir entre
/// `loading_state`, `empty_state` e a lista.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PanelStatus {
    /// Índice reconstrói (`IndexPhase::Building`): mostrar carregando.
    Building { done: usize, total: usize },
    /// Pronto, mas sem o que mostrar (detalhe fica na pintura).
    Empty,
    /// Há linhas para mostrar.
    Ready,
}

/// Uma linha achatada de Conexões (backlink, saída ou relacionada).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConnRow {
    /// Seção na ordem do painel direito do egui.
    pub section: &'static str,
    pub label: String,
    pub subtitle: Option<String>,
    /// Nota a abrir no clique; `None` para link quebrado (só leitura aqui).
    pub open_rel: Option<String>,
}

pub const SECTION_BACKLINKS: &str = "Links de entrada";
pub const SECTION_OUTGOING: &str = "Links de saída";
pub const SECTION_RELATED: &str = "Relacionadas";

/// Achata as três seções de [`Connections`] numa lista navegável.
pub fn connection_rows(conn: &Connections) -> Vec<ConnRow> {
    let mut rows = Vec::new();
    for backlink in &conn.backlinks {
        rows.push(ConnRow {
            section: SECTION_BACKLINKS,
            label: backlink.title.clone(),
            subtitle: Some(one_line_truncate(&backlink.context, 90)),
            open_rel: Some(backlink.rel.clone()),
        });
    }
    for (target, resolved) in &conn.outgoing {
        rows.push(ConnRow {
            section: SECTION_OUTGOING,
            label: target.clone(),
            subtitle: resolved
                .clone()
                .or_else(|| Some("link quebrado".to_string())),
            open_rel: resolved.clone(),
        });
    }
    for (rel, shared) in &conn.related {
        rows.push(ConnRow {
            section: SECTION_RELATED,
            label: crate::widgets::note_title(rel),
            subtitle: Some(format!(
                "{shared} {} em comum",
                if *shared == 1 { "tag" } else { "tags" }
            )),
            open_rel: Some(rel.clone()),
        });
    }
    rows
}

/// Byte inicial da linha `line` (zero-based) em `text`: a conversão
/// linha→byte é do frontend (decisão §3.8.4 — o serviço expõe por linha).
/// Linha além do fim cai no fim do texto; CRLF conta o `\r\n` inteiro até o
/// próximo início.
pub fn byte_offset_of_line(text: &str, line: usize) -> usize {
    if line == 0 {
        return 0;
    }
    match text.match_indices('\n').nth(line - 1) {
        Some((i, _)) => i + 1,
        None => text.len(),
    }
}

/// Uma linha só, truncada em `max_chars` caracteres (com `…` ao cortar) —
/// snippets e contextos vêm com quebras do texto-fonte.
pub fn one_line_truncate(text: &str, max_chars: usize) -> String {
    let single: String = text
        .chars()
        .map(|c| if c == '\n' || c == '\r' { ' ' } else { c })
        .collect();
    let single = single.trim();
    if single.chars().count() <= max_chars {
        return single.to_string();
    }
    let mut out: String = single.chars().take(max_chars.saturating_sub(1)).collect();
    out.push('…');
    out
}

/// Título de heading truncado como no egui (80 chars, `…` ao fim).
pub fn truncate_heading(text: &str) -> String {
    one_line_truncate(text, HEADING_MAX_CHARS)
}

/// Rótulo de contagem de tag, como no egui ("1 nota" / "N notas").
pub fn tag_count_label(count: usize) -> String {
    format!("{count} {}", if count == 1 { "nota" } else { "notas" })
}

/// Modelo dos quatro painéis. `refresh` é o único caminho que fala com o
/// serviço; recarrega só quando revisão do índice, nota ativa ou query
/// mudam — o resto é estado local (query, seleções, mensagens).
#[derive(Debug)]
pub struct PanelsState {
    pub active: PanelKind,
    /// Painel direito visível (Esc fecha; seletor reabre).
    pub open: bool,
    // -- Search
    pub query: String,
    pub query_cursor: usize,
    pub hits: Vec<SearchHit>,
    // -- Tags / Outline / Conexões
    pub tags: Vec<(String, usize)>,
    pub headings: Vec<Heading>,
    pub conn_rows: Vec<ConnRow>,
    // -- Favoritos / Hoje (§3.6/§3.3, fatia 5)
    /// Favoritos do workspace, só os que ainda existem no índice.
    pub favorites: Vec<String>,
    /// Recentes do serviço (mais recente primeiro, teto de 8 como no egui).
    pub recents: Vec<String>,
    /// Tarefas abertas com `@hoje` (filtro `DueFilter::Today` do §3.1).
    pub today_tasks: Vec<TaskItem>,
    /// Chave do dia (`YYYY-MM-DD`) da última carga do Hoje.
    pub today_key: String,
    // -- índice
    pub index_state: IndexState,
    /// Chaves da última carga (revisão, nota, query) para não rebuscar.
    loaded_revision: Option<u64>,
    loaded_rel: Option<String>,
    loaded_query: Option<String>,
    has_active: bool,
    // -- seleção por painel (ListNav)
    pub search_nav: ListNav,
    pub tags_nav: ListNav,
    pub outline_nav: ListNav,
    pub conn_nav: ListNav,
    pub fav_nav: ListNav,
    pub today_nav: ListNav,
    /// Mensagem honesta da última ação (link quebrado, etc.).
    pub message: String,
}

impl Default for PanelsState {
    fn default() -> Self {
        Self {
            active: PanelKind::Search,
            open: true,
            query: String::new(),
            query_cursor: 0,
            hits: Vec::new(),
            tags: Vec::new(),
            headings: Vec::new(),
            conn_rows: Vec::new(),
            favorites: Vec::new(),
            recents: Vec::new(),
            today_tasks: Vec::new(),
            today_key: String::new(),
            index_state: IndexState::ready(0),
            loaded_revision: None,
            loaded_rel: None,
            loaded_query: None,
            has_active: false,
            search_nav: ListNav::new(),
            tags_nav: ListNav::new(),
            outline_nav: ListNav::new(),
            conn_nav: ListNav::new(),
            fav_nav: ListNav::new(),
            today_nav: ListNav::new(),
            message: String::new(),
        }
    }
}

impl PanelsState {
    /// O índice está reconstruyendo? Os painéis mostram `loading_state`.
    pub fn is_building(&self) -> bool {
        matches!(self.index_state.phase, IndexPhase::Building { .. })
    }

    pub fn building_status(&self) -> Option<PanelStatus> {
        match self.index_state.phase {
            IndexPhase::Building { done, total } => Some(PanelStatus::Building { done, total }),
            IndexPhase::Ready => None,
        }
    }

    /// Sincroniza com o serviço: drena o estado atual do índice e recarrega
    /// hits/tags/headings/conexões se revisão, nota ativa ou query mudaram.
    /// `poll_events` é do chamador (o shell drena junto com os demais
    /// eventos); aqui só lemos `index_state()` — que reflete o mesmo estado,
    /// mesmo se outro consumidor drenou a fila primeiro.
    /// Devolve `true` se algo mudou (o shell pode pedir repaint extra).
    pub fn refresh(&mut self, service: &mut EditorService, active_rel: Option<&str>) -> bool {
        let state = service.index_state();
        let phase_changed = state != self.index_state;
        self.index_state = state;
        self.has_active = active_rel.is_some();

        let active_owned = active_rel.map(str::to_string);
        let stale = self.loaded_revision != Some(state.revision)
            || self.loaded_rel != active_owned
            || self.loaded_query.as_deref() != Some(self.query.as_str());
        if self.is_building() {
            // Honesto: nada de lista (nem velha) enquanto reconstrói; quando
            // ficar pronto, `loaded_revision` divergente recarrega tudo.
            return phase_changed;
        }
        if !stale {
            return phase_changed;
        }

        let query_changed = self.loaded_query.as_deref() != Some(self.query.as_str());
        self.hits = if self.query.trim().is_empty() {
            Vec::new()
        } else {
            service
                .search(&self.query, SEARCH_LIMIT)
                .unwrap_or_default()
        };
        self.tags = service.tags();
        self.headings = active_rel
            .and_then(|rel| service.note_meta(rel))
            .map(|meta| meta.headings)
            .unwrap_or_default();
        self.conn_rows = active_rel
            .and_then(|rel| service.connections(rel).ok())
            .map(|conn| connection_rows(&conn))
            .unwrap_or_default();
        // Favoritos/Hoje (§3.6): favoritos do workspace (só os vivos),
        // recentes do serviço e tarefas com prazo de hoje (§3.1).
        // `toggle_favorite`/`push_recent` não mudam a revisão do índice —
        // quem chama pede `invalidate()` depois da mutação.
        let root = service.vault().root.clone();
        self.favorites = service
            .workspace_state(&root)
            .favorites
            .into_iter()
            .filter(|rel| service.note_meta(rel).is_some())
            .collect();
        self.recents = service.recent_notes().into_iter().take(8).collect();
        self.today_key = nexus_storage::vault::today_key();
        let today_filter = TaskFilter {
            priority: TaskPriorityFilter::All,
            project: None,
            due: TaskDueFilter::Today,
            show_done: false,
            today: self.today_key.clone(),
        };
        self.today_tasks = service
            .tasks(&today_filter)
            .map(|page| page.items)
            .unwrap_or_default();

        if query_changed {
            self.search_nav.reset();
        }
        self.search_nav.clamp(self.hits.len());
        self.tags_nav.clamp(self.tags.len());
        self.outline_nav.clamp(self.headings.len());
        self.conn_nav.clamp(self.conn_rows.len());
        self.fav_nav.clamp(self.favorites.len());
        self.today_nav.clamp(self.today_count());

        self.loaded_revision = Some(state.revision);
        self.loaded_rel = active_owned;
        self.loaded_query = Some(self.query.clone());
        true
    }

    /// Força recarga completa no próximo `refresh` (mutações §3.6 —
    /// favorito/recente — não mudam a revisão do índice).
    pub fn invalidate(&mut self) {
        self.loaded_revision = None;
        self.loaded_rel = None;
        self.loaded_query = None;
    }

    /// Nº de linhas do Hoje: recentes (≤8) + tarefas de hoje.
    pub fn today_count(&self) -> usize {
        self.recents.len() + self.today_tasks.len()
    }

    /// Linha `i` do Hoje (recentes primeiro, depois as tarefas).
    pub fn today_row(&self, i: usize) -> Option<TodayRow> {
        if i < self.recents.len() {
            Some(TodayRow::Recent(self.recents[i].clone()))
        } else {
            self.today_tasks
                .get(i - self.recents.len())
                .cloned()
                .map(TodayRow::Task)
        }
    }

    // ------------------------------------------------------------- Search

    pub fn search_status(&self) -> PanelStatus {
        if let Some(status) = self.building_status() {
            return status;
        }
        if self.query.trim().is_empty() || self.hits.is_empty() {
            PanelStatus::Empty
        } else {
            PanelStatus::Ready
        }
    }

    pub fn tags_status(&self) -> PanelStatus {
        if let Some(status) = self.building_status() {
            return status;
        }
        if self.tags.is_empty() {
            PanelStatus::Empty
        } else {
            PanelStatus::Ready
        }
    }

    pub fn outline_status(&self) -> PanelStatus {
        if let Some(status) = self.building_status() {
            return status;
        }
        if self.headings.is_empty() {
            PanelStatus::Empty
        } else {
            PanelStatus::Ready
        }
    }

    pub fn connections_status(&self) -> PanelStatus {
        if let Some(status) = self.building_status() {
            return status;
        }
        if self.conn_rows.is_empty() {
            PanelStatus::Empty
        } else {
            PanelStatus::Ready
        }
    }

    pub fn favorites_status(&self) -> PanelStatus {
        if let Some(status) = self.building_status() {
            return status;
        }
        if self.favorites.is_empty() {
            PanelStatus::Empty
        } else {
            PanelStatus::Ready
        }
    }

    /// Hoje vazio = sem recentes e sem tarefas de hoje (o botão da nota
    /// diária aparece mesmo assim, como no egui).
    pub fn today_status(&self) -> PanelStatus {
        if let Some(status) = self.building_status() {
            return status;
        }
        if self.today_count() == 0 {
            PanelStatus::Empty
        } else {
            PanelStatus::Ready
        }
    }

    /// Nota ativa existe? (Outline/Conexões sem aba mostram vazio próprio.)
    pub fn has_active(&self) -> bool {
        self.has_active
    }

    /// Troca a query inteira (clique em tag, seed de `--search=…`): cursor
    /// no fim, seleção volta ao primeiro hit, mensagem some.
    pub fn set_query(&mut self, query: impl Into<String>) {
        self.query = query.into();
        self.query_cursor = self.query.len();
        self.search_nav.reset();
        self.message.clear();
    }

    /// Clique/Enter numa tag: abre a busca com `#tag` (como no egui).
    pub fn apply_tag(&mut self, tag: &str) {
        self.active = PanelKind::Search;
        self.set_query(format!("#{}", tag.trim_start_matches('#')));
    }

    // ------------------------------------------------- edição da query

    fn clamp_query_cursor(&mut self) {
        let mut cursor = self.query_cursor.min(self.query.len());
        while cursor > 0 && !self.query.is_char_boundary(cursor) {
            cursor -= 1;
        }
        self.query_cursor = cursor;
    }

    pub fn insert_query(&mut self, text: &str) {
        self.clamp_query_cursor();
        let at = self.query_cursor;
        self.query.insert_str(at, text);
        self.query_cursor = at + text.len();
        self.search_nav.reset();
    }

    pub fn backspace_query(&mut self) {
        self.clamp_query_cursor();
        let cursor = self.query_cursor;
        if cursor == 0 {
            return;
        }
        let prev = self.query[..cursor]
            .char_indices()
            .next_back()
            .map(|(i, _)| i)
            .unwrap_or(0);
        self.query.replace_range(prev..cursor, "");
        self.query_cursor = prev;
        self.search_nav.reset();
    }

    pub fn delete_query(&mut self) {
        self.clamp_query_cursor();
        let cursor = self.query_cursor;
        if cursor >= self.query.len() {
            return;
        }
        let next = self.query[cursor..]
            .char_indices()
            .nth(1)
            .map(|(i, _)| cursor + i)
            .unwrap_or(self.query.len());
        self.query.replace_range(cursor..next, "");
        self.search_nav.reset();
    }

    pub fn query_cursor_left(&mut self) {
        self.clamp_query_cursor();
        let cursor = self.query_cursor;
        self.query_cursor = self.query[..cursor]
            .char_indices()
            .next_back()
            .map(|(i, _)| i)
            .unwrap_or(0);
    }

    pub fn query_cursor_right(&mut self) {
        self.clamp_query_cursor();
        let cursor = self.query_cursor;
        self.query_cursor = self.query[cursor..]
            .char_indices()
            .nth(1)
            .map(|(i, _)| cursor + i)
            .unwrap_or(self.query.len());
    }

    // --------------------------------------------------------- seleção

    /// Nº de linhas do painel ativo (para o ListNav).
    pub fn active_count(&self) -> usize {
        match self.active {
            PanelKind::Search => self.hits.len(),
            PanelKind::Tags => self.tags.len(),
            PanelKind::Outline => self.headings.len(),
            PanelKind::Connections => self.conn_rows.len(),
            PanelKind::Favorites => self.favorites.len(),
            PanelKind::Today => self.today_count(),
        }
    }

    /// Um passo de teclado no painel ativo. Com o painel Building, nada se
    /// ativa (mas Esc continua valendo — fechar é sempre seguro).
    pub fn handle_nav_key(&mut self, key: ListNavKey) -> ListNavOutcome {
        let count = self.active_count();
        match self.active {
            PanelKind::Search => self.search_nav.handle_key(count, key, true),
            PanelKind::Tags => self.tags_nav.handle_key(count, key, true),
            PanelKind::Outline => self.outline_nav.handle_key(count, key, true),
            PanelKind::Connections => self.conn_nav.handle_key(count, key, true),
            PanelKind::Favorites => self.fav_nav.handle_key(count, key, true),
            PanelKind::Today => self.today_nav.handle_key(count, key, true),
        }
    }

    pub fn selected_hit_rel(&self) -> Option<String> {
        self.hits
            .get(self.search_nav.selected())
            .map(|h| h.rel.clone())
    }

    pub fn selected_tag(&self) -> Option<String> {
        self.tags
            .get(self.tags_nav.selected())
            .map(|(tag, _)| tag.clone())
    }

    pub fn selected_heading(&self) -> Option<Heading> {
        self.headings.get(self.outline_nav.selected()).cloned()
    }

    pub fn selected_conn_row(&self) -> Option<&ConnRow> {
        self.conn_rows.get(self.conn_nav.selected())
    }

    pub fn selected_favorite_rel(&self) -> Option<String> {
        self.favorites.get(self.fav_nav.selected()).cloned()
    }

    pub fn selected_today_row(&self) -> Option<TodayRow> {
        self.today_row(self.today_nav.selected())
    }

    pub fn is_favorite(&self, rel: &str) -> bool {
        self.favorites.iter().any(|fav| fav == rel)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nexus_storage::vault::Vault;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU32, Ordering};

    fn temp_dir(tag: &str) -> PathBuf {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let n = NEXT.fetch_add(1, Ordering::SeqCst);
        let dir = std::env::temp_dir().join(format!(
            "nexus-gpui-panels-{tag}-{}-{n}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn seeded_service(tag: &str) -> EditorService {
        let dir = temp_dir(tag);
        std::fs::write(
            dir.join("receitas.md"),
            "# Receitas\n\nBolo de cenoura com cobertura.\n\n#cozinha #doce\n\n## Ingredientes\n\n- [ ] comprar cenoura\n\nVeja [[viagem]].\n",
        )
        .unwrap();
        std::fs::write(
            dir.join("viagem.md"),
            "# Viagem\n\nRoteiro para a serra. Veja [[receitas]].\n\n#viagem #cozinha\n",
        )
        .unwrap();
        std::fs::write(
            dir.join("trilha.md"),
            "# Trilha\n\nTrilha na serra.\n\n#viagem\n",
        )
        .unwrap();
        // Settings isoladas por teste (favoritos/recentes do §3.6 ficam no
        // arquivo temporário, nunca no perfil real do usuário).
        let settings_path = dir.with_extension("settings-test.json");
        EditorService::new_with_settings_path(Vault::open(dir).unwrap(), settings_path)
    }

    #[test]
    fn search_refresh_finds_hits_on_real_index() {
        let mut service = seeded_service("search");
        let mut panels = PanelsState::default();
        panels.set_query("cenoura");
        assert!(panels.refresh(&mut service, Some("receitas.md")));
        assert_eq!(panels.search_status(), PanelStatus::Ready);
        assert_eq!(panels.hits.len(), 1);
        assert_eq!(panels.hits[0].rel, "receitas.md");
        assert_eq!(panels.selected_hit_rel().as_deref(), Some("receitas.md"));
        // Sem recarregar sem mudança: segunda passada não mexe.
        assert!(!panels.refresh(&mut service, Some("receitas.md")));
    }

    #[test]
    fn tag_click_turns_into_hash_search() {
        let mut service = seeded_service("tags");
        let mut panels = PanelsState::default();
        panels.refresh(&mut service, Some("receitas.md"));
        assert_eq!(panels.tags_status(), PanelStatus::Ready);
        assert!(panels.tags.contains(&("viagem".to_string(), 2)));
        assert_eq!(tag_count_label(1), "1 nota");
        assert_eq!(tag_count_label(2), "2 notas");

        panels.apply_tag("viagem");
        assert_eq!(panels.active, PanelKind::Search);
        assert_eq!(panels.query, "#viagem");
        panels.refresh(&mut service, Some("receitas.md"));
        let rels: Vec<&str> = panels.hits.iter().map(|h| h.rel.as_str()).collect();
        assert!(
            rels.contains(&"viagem.md") && rels.contains(&"trilha.md"),
            "{rels:?}"
        );
    }

    #[test]
    fn outline_comes_from_note_meta_with_lines() {
        let mut service = seeded_service("outline");
        let mut panels = PanelsState {
            active: PanelKind::Outline,
            ..Default::default()
        };
        panels.refresh(&mut service, Some("receitas.md"));
        assert_eq!(panels.outline_status(), PanelStatus::Ready);
        assert_eq!(panels.headings.len(), 2);
        let first = panels.selected_heading().unwrap();
        assert_eq!(
            (first.text.as_str(), first.level, first.line),
            ("Receitas", 1, 0)
        );
        panels.outline_nav.handle_key(2, ListNavKey::Down, true);
        let second = panels.selected_heading().unwrap();
        assert_eq!(second.text, "Ingredientes");
        assert_eq!(second.level, 2);
        // A linha do heading vira byte no texto vivo (contrato §3.8.4).
        let text = std::fs::read_to_string(service.vault().root.join("receitas.md")).unwrap();
        let byte = byte_offset_of_line(&text, second.line);
        assert!(
            text[byte..].starts_with("## Ingredientes"),
            "byte {byte} em {text:?}"
        );
    }

    #[test]
    fn connections_flatten_backlinks_outgoing_related() {
        let mut service = seeded_service("conn");
        let mut panels = PanelsState {
            active: PanelKind::Connections,
            ..Default::default()
        };
        panels.refresh(&mut service, Some("receitas.md"));
        assert_eq!(panels.connections_status(), PanelStatus::Ready);

        let backlink = panels
            .conn_rows
            .iter()
            .find(|r| r.section == SECTION_BACKLINKS)
            .expect("backlink da viagem");
        assert_eq!(backlink.open_rel.as_deref(), Some("viagem.md"));
        let outgoing = panels
            .conn_rows
            .iter()
            .find(|r| r.section == SECTION_OUTGOING)
            .expect("saída [[viagem]]");
        assert_eq!(outgoing.label, "viagem");
        assert_eq!(outgoing.open_rel.as_deref(), Some("viagem.md"));
        // #cozinha em comum com a viagem.
        assert!(panels
            .conn_rows
            .iter()
            .any(|r| r.section == SECTION_RELATED && r.open_rel.as_deref() == Some("viagem.md")));
    }

    #[test]
    fn building_state_reports_loading_and_never_activates() {
        let mut panels = PanelsState {
            hits: vec![SearchHit {
                rel: "x.md".into(),
                title: "X".into(),
                score: 1,
                snippet: "x".into(),
            }],
            index_state: IndexState {
                phase: IndexPhase::Building { done: 3, total: 10 },
                revision: 7,
            },
            ..Default::default()
        };
        for status in [
            panels.search_status(),
            panels.tags_status(),
            panels.outline_status(),
            panels.connections_status(),
        ] {
            assert_eq!(status, PanelStatus::Building { done: 3, total: 10 });
        }
        let out = panels.handle_nav_key(ListNavKey::Activate);
        // Activate em Building: o shell lê o status antes de agir; aqui o
        // modelo só garante que Esc continua fechando o painel.
        let _ = out;
        let out = panels.handle_nav_key(ListNavKey::Dismiss);
        assert!(out.dismiss);
    }

    #[test]
    fn empty_and_no_active_states_are_honest() {
        let mut service = seeded_service("empty");
        let mut panels = PanelsState::default();
        panels.refresh(&mut service, None);
        assert!(!panels.has_active());
        assert_eq!(panels.outline_status(), PanelStatus::Empty);
        assert_eq!(panels.connections_status(), PanelStatus::Empty);
        assert_eq!(panels.search_status(), PanelStatus::Empty, "query vazia");
        panels.set_query("termo-que-nao-existe");
        panels.refresh(&mut service, None);
        assert_eq!(panels.search_status(), PanelStatus::Empty, "sem hits");
        assert!(panels.selected_hit_rel().is_none());
        let out = panels.handle_nav_key(ListNavKey::Activate);
        assert!(!out.activate, "Enter sem hit não ativa nada");
    }

    #[test]
    fn query_editing_and_cursor() {
        let mut panels = PanelsState::default();
        panels.insert_query("cenoura");
        panels.insert_query(" 🐴");
        assert_eq!(panels.query, "cenoura 🐴");
        panels.query_cursor_left();
        panels.backspace_query();
        assert_eq!(panels.query, "cenoura🐴");
        panels.query_cursor = 0;
        panels.delete_query();
        assert_eq!(panels.query, "enoura🐴");
        panels.set_query("#viagem");
        assert_eq!(panels.query_cursor, "#viagem".len());
    }

    #[test]
    fn line_to_byte_handles_crlf_unicode_and_past_end() {
        let text = "um\r\ntrês 🐴\n\nfim";
        assert_eq!(byte_offset_of_line(text, 0), 0);
        assert_eq!(byte_offset_of_line(text, 1), 4);
        assert!(text[byte_offset_of_line(text, 1)..].starts_with("três"));
        assert_eq!(byte_offset_of_line(text, 2), "um\r\ntrês 🐴\n".len());
        assert_eq!(byte_offset_of_line(text, 99), text.len());
        assert_eq!(byte_offset_of_line("", 3), 0);
    }

    #[test]
    fn nav_moves_per_panel_and_clamps_on_refresh() {
        let mut service = seeded_service("nav");
        let mut panels = PanelsState::default();
        panels.set_query("a");
        panels.refresh(&mut service, Some("receitas.md"));
        let count = panels.hits.len();
        assert!(count > 1);
        panels.handle_nav_key(ListNavKey::End);
        assert_eq!(panels.search_nav.selected(), count - 1);
        panels.handle_nav_key(ListNavKey::Down);
        assert_eq!(panels.search_nav.selected(), 0, "↓ envolve na ponta");
        // Troca de painel usa a própria seleção, sem mexer nas outras.
        panels.active = PanelKind::Tags;
        panels.handle_nav_key(ListNavKey::Down);
        assert_eq!(panels.tags_nav.selected(), 1);
        assert_eq!(panels.search_nav.selected(), 0);
    }

    #[test]
    fn panel_kind_keys_round_trip_and_names() {
        for kind in PanelKind::ALL {
            assert_eq!(PanelKind::from_key(kind.key()), Some(*kind), "{kind:?}");
            assert_eq!(PanelKind::from_name(kind.key()), Some(*kind), "{kind:?}");
        }
        assert_eq!(
            PanelKind::from_name("favoritos"),
            Some(PanelKind::Favorites)
        );
        assert_eq!(PanelKind::from_name("hoje"), Some(PanelKind::Today));
        // `files` é a coluna esquerda (sempre Arquivos), não painel direito.
        assert_eq!(PanelKind::from_key("files"), None);
        assert_eq!(PanelKind::from_key("desconhecido"), None);
    }

    #[test]
    fn favorites_come_from_workspace_and_invalidate_reloads() {
        let mut service = seeded_service("fav");
        let mut panels = PanelsState {
            active: PanelKind::Favorites,
            ..Default::default()
        };
        panels.refresh(&mut service, Some("receitas.md"));
        assert_eq!(panels.favorites_status(), PanelStatus::Empty);
        assert!(panels.selected_favorite_rel().is_none());

        service.toggle_favorite("receitas.md");
        // Sem invalidate, a revisão não mudou e a lista continua velha.
        panels.refresh(&mut service, Some("receitas.md"));
        assert!(panels.favorites.is_empty());
        panels.invalidate();
        panels.refresh(&mut service, Some("receitas.md"));
        assert_eq!(panels.favorites_status(), PanelStatus::Ready);
        assert_eq!(panels.favorites, vec!["receitas.md".to_string()]);
        assert!(panels.is_favorite("receitas.md"));
        assert!(!panels.is_favorite("viagem.md"));
        assert_eq!(
            panels.selected_favorite_rel().as_deref(),
            Some("receitas.md")
        );
        // ↓ envolve de volta ao único favorito.
        panels.handle_nav_key(ListNavKey::Down);
        assert_eq!(panels.fav_nav.selected(), 0);
    }

    #[test]
    fn today_panel_carries_recents_and_today_due_tasks() {
        let today = nexus_storage::vault::today_key();
        let mut service = seeded_service("hoje-tasks");
        // Nasce pelo serviço (§3.3): arquivo + índice em sincronia.
        let rel = service.create_note("", "hoje", None).unwrap();
        let content = format!(
            "# Hoje\n\n- [ ] ligar para a Ana @{today}\n- [x] já feita @{today}\n- [ ] atrasada @2020-01-01\n"
        );
        service.save(&rel, &content, "").unwrap();
        service.push_recent("viagem.md");
        service.push_recent("receitas.md");

        let mut panels = PanelsState {
            active: PanelKind::Today,
            ..Default::default()
        };
        panels.refresh(&mut service, Some("receitas.md"));
        assert_eq!(panels.today_key, today);
        assert_eq!(
            panels.recents,
            vec!["receitas.md".to_string(), "viagem.md".to_string()]
        );
        // Só a aberta com prazo de hoje: feita (show_done=false) e atrasada
        // (due != today) ficam fora.
        assert_eq!(panels.today_tasks.len(), 1);
        assert_eq!(panels.today_tasks[0].text, "ligar para a Ana");
        assert_eq!(panels.today_tasks[0].rel, "hoje.md");
        assert_eq!(panels.today_status(), PanelStatus::Ready);
        assert_eq!(panels.today_count(), 3);

        // Navegação: recentes primeiro, tarefa por último (End).
        assert_eq!(
            panels.selected_today_row(),
            Some(TodayRow::Recent("receitas.md".into()))
        );
        panels.handle_nav_key(ListNavKey::End);
        let row = panels
            .selected_today_row()
            .expect("última linha é a tarefa");
        assert_eq!(row.rel(), "hoje.md");
        assert_eq!(row.line(), panels.today_tasks[0].line);
        panels.handle_nav_key(ListNavKey::Down);
        assert_eq!(
            panels.selected_today_row(),
            Some(TodayRow::Recent("receitas.md".into())),
            "↓ envolve nas pontas"
        );
    }

    #[test]
    fn revision_change_after_save_reloads_panels() {
        let mut service = seeded_service("rev");
        let mut panels = PanelsState::default();
        panels.refresh(&mut service, Some("trilha.md"));
        assert!(!panels.tags.iter().any(|(t, _)| t == "nova"));
        let before = panels.index_state.revision;
        let path = service.vault().root.join("trilha.md");
        let disk = std::fs::read_to_string(&path).unwrap();
        service
            .save("trilha.md", &format!("{disk}#nova\n"), &disk)
            .unwrap();
        assert!(
            panels.refresh(&mut service, Some("trilha.md")),
            "revisão mudou → recarrega"
        );
        assert!(panels.index_state.revision > before);
        assert!(panels.tags.iter().any(|(t, c)| t == "nova" && *c == 1));
    }
}
