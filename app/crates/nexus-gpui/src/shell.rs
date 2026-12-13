//! Casca P0 do GPUI (F3): tela Welcome + workspace mínimo (sidebar de
//! arquivos, abas, barra de estado). O editor do spike entra como entidade
//! filha por aba; o serviço é compartilhado (`Rc<RefCell<EditorService>>`)
//! entre as abas — um dono só do vault.

use crate::editor::EditorView;
use crate::icons::Icon;
use crate::list_nav::{
    ListActivate, ListDismiss, ListDown, ListEnd, ListHome, ListNav, ListNavKey, ListUp,
    LIST_KEY_CONTEXT,
};
use crate::panels::{
    one_line_truncate, tag_count_label, truncate_heading, PanelKind, PanelStatus, PanelsState,
};
use crate::theme::{Theme, FONT_SANS};
use crate::widgets;
use gpui::prelude::*;
use gpui::{
    div, px, App, Context, CursorStyle, ElementId, Entity, FocusHandle, Focusable,
    InteractiveElement, KeyDownEvent, MouseButton, MouseDownEvent, ParentElement, Render,
    ScrollHandle, StatefulInteractiveElement, Window,
};
use nexus_service::service::{EditorService, ServiceError};
use nexus_storage::vault::{TreeNode, Vault};
use std::cell::RefCell;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::rc::Rc;

pub enum ScreenKind {
    Welcome,
    Workspace(Entity<WorkspaceView>),
}

/// Vault de demonstração temporário (mesmos arquivos do spike F2).
pub fn demo_vault_dir() -> PathBuf {
    let dir = std::env::temp_dir().join("nexus-gpui-spike");
    let _ = std::fs::create_dir_all(&dir);
    let path = dir.join("demonstracao.md");
    if !path.exists() {
        let sample = "# Spike do editor GPUI\n\n\
            Abra com **negrito**, *itálico*, `código`, [link](https://example.com) e [[outra nota]].\n\n\
            - [ ] tarefa aberta\n- [x] tarefa feita\n\n```rust\nfn main() { println!(\"olá\"); }\n```\n\nLinha longa para testar quebra de texto na largura da janela — o wrap ajusta sem rolar na horizontal.\n\nDigite [[ para ver o completion e Ctrl+S para salvar.\n";
        let _ = std::fs::write(&path, sample);
        let _ = std::fs::write(
            dir.join("outra nota.md"),
            "# Outra nota\n\nNota vizinha para aparecer no completion [[.\n",
        );
        let _ = std::fs::write(
            dir.join("segunda nota.md"),
            "# Segunda nota\n\nOutra vizinha do completion.\n",
        );
    }
    dir
}

/// Vault de demonstração dos painéis (`--panels`, F4 fatia 4a): arquivos
/// determinísticos (reescritos a cada abertura) com tags, headings e links
/// nos dois sentidos, para as capturas Search/Tags/Outline/Conexões terem
/// dado real e estável.
pub fn panels_demo_vault_dir() -> PathBuf {
    let dir = std::env::temp_dir().join("nexus-gpui-panels-demo");
    let _ = std::fs::create_dir_all(&dir);
    let _ = std::fs::write(
        dir.join("receitas.md"),
        "# Receitas\n\nBolo de cenoura com cobertura.\n\n#cozinha #doce\n\n## Ingredientes\n\n- [ ] comprar cenoura\n\nVeja [[viagem]].\n",
    );
    let _ = std::fs::write(
        dir.join("viagem.md"),
        "# Viagem\n\nRoteiro para a serra. Veja [[receitas]].\n\n#viagem #cozinha\n",
    );
    let _ = std::fs::write(
        dir.join("trilha.md"),
        "# Trilha\n\nTrilha na serra.\n\n#viagem\n",
    );
    dir
}

/// Mensagem em português para um erro tipado do serviço (Welcome/toasts).
pub fn service_error_message(err: &ServiceError) -> String {
    match err {
        ServiceError::InvalidName { name } => {
            if name.trim().is_empty() {
                "Dê um nome (não pode ser vazio).".to_string()
            } else {
                format!("Nome inválido: {name}")
            }
        }
        ServiceError::NotFound { rel } => format!("Não encontrado: {rel}"),
        ServiceError::NotADirectory { rel } => format!("Não é uma pasta: {rel}"),
        ServiceError::NotANote { rel } => format!("Não é uma nota: {rel}"),
        ServiceError::InvalidPath { rel } => format!("Caminho inválido: {rel}"),
        ServiceError::InvalidUtf8 { path } => {
            format!("Arquivo não é texto UTF-8 válido: {}", path.display())
        }
        ServiceError::ConflictDetected { rel, .. } => {
            format!("Conflito em {rel}: o disco mudou — nada foi sobrescrito.")
        }
        ServiceError::IndexNotReady => "O índice ainda está sendo construído.".to_string(),
        ServiceError::Io(msg) => msg.clone(),
    }
}

/// Título de arquivo de um `rel` (nome com extensão), como nas abas.
pub fn rel_file_name(rel: &str) -> String {
    Path::new(rel)
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| rel.to_string())
}

fn expand_home(raw: &str) -> PathBuf {
    if let Some(rest) = raw.strip_prefix("~/") {
        if let Some(home) = std::env::var_os("HOME") {
            return PathBuf::from(home).join(rest);
        }
    }
    PathBuf::from(raw)
}

/// Monta o workspace para um caminho da CLI/Welcome: pasta vira vault;
/// arquivo vira vault na pasta pai + aba inicial pendente.
pub fn make_workspace_for_path(
    path: &Path,
    theme: Theme,
    metrics_enabled: bool,
) -> Result<(WorkspaceView, Option<String>), String> {
    if !path.exists() {
        return Err(format!("caminho não encontrado: {}", path.display()));
    }
    let (root, pending) = if path.is_dir() {
        (path.to_path_buf(), None)
    } else {
        let parent = path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .map(Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from("."));
        let name = path
            .file_name()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| "nota.md".to_string());
        (parent, Some(name))
    };
    let vault = Vault::open(root)?;
    Ok((
        WorkspaceView::from_vault(vault, theme, metrics_enabled),
        pending,
    ))
}

struct Tab {
    rel: String,
    title: String,
    view: Entity<EditorView>,
    confirm_close: bool,
}

pub struct WorkspaceView {
    service: Rc<RefCell<EditorService>>,
    theme: Theme,
    vault_name: String,
    tree: Vec<TreeNode>,
    notes_count: usize,
    collapsed: HashSet<String>,
    tabs: Vec<Tab>,
    active: Option<usize>,
    scroll: ScrollHandle,
    metrics_enabled: bool,
    // Painel de exemplo dev-only (--demo-widgets, F4 fatia 2): exercita
    // widgets + ListNav com dados LOCAIS até o contrato §3.1/§3.6 do
    // Backend entregar índice/favoritos reais. Não é tela de produto.
    demo_widgets: bool,
    demo_nav: ListNav,
    demo_focus: Option<FocusHandle>,
    demo_unstarred: HashSet<usize>,
    demo_status: String,
    demo_scroll: ScrollHandle,
    // Painéis reais da F4 (Search/Tags/Outline/Conexões/Favoritos/Hoje no
    // painel direito, sobre o índice e o workspace do serviço).
    panels: PanelsState,
    panel_focus: Option<FocusHandle>,
    panel_scroll: ScrollHandle,
    panel_shot_focus: bool,
}

/// Favoritos de exemplo do painel dev (título, rel).
const DEMO_FAVORITES: [(&str, &str); 3] = [
    ("Segunda nota", "segunda nota.md"),
    ("Outra nota", "outra nota.md"),
    ("Demonstração", "demonstracao.md"),
];

/// Tags de exemplo do painel dev (nome sem `#`, legenda).
const DEMO_TAGS: [(&str, &str); 3] = [
    ("projeto", "3 notas"),
    ("ideia", "2 notas"),
    ("pessoal", "1 nota"),
];

fn demo_row_id(favorites: bool, i: usize) -> &'static str {
    match (favorites, i) {
        (true, 0) => "demo-fav-0",
        (true, 1) => "demo-fav-1",
        (true, _) => "demo-fav-2",
        (false, 0) => "demo-tag-0",
        (false, 1) => "demo-tag-1",
        (false, _) => "demo-tag-2",
    }
}

struct TreeRow {
    rel: String,
    name: String,
    is_dir: bool,
    depth: usize,
}

fn flatten_tree(
    nodes: &[TreeNode],
    collapsed: &HashSet<String>,
    depth: usize,
    out: &mut Vec<TreeRow>,
) {
    for node in nodes {
        out.push(TreeRow {
            rel: node.rel.clone(),
            name: node.name.clone(),
            is_dir: node.is_dir,
            depth,
        });
        if node.is_dir && !collapsed.contains(&node.rel) {
            flatten_tree(&node.children, collapsed, depth + 1, out);
        }
    }
}

impl WorkspaceView {
    fn from_vault(vault: Vault, theme: Theme, metrics_enabled: bool) -> Self {
        let vault_name = vault.name.clone();
        let tree = vault.tree.clone();
        let notes_count = vault.notes.len();
        Self {
            service: Rc::new(RefCell::new(EditorService::new(vault))),
            theme,
            vault_name,
            tree,
            notes_count,
            collapsed: HashSet::new(),
            tabs: Vec::new(),
            active: None,
            scroll: ScrollHandle::default(),
            metrics_enabled,
            demo_widgets: false,
            demo_nav: ListNav::new(),
            demo_focus: None,
            demo_unstarred: HashSet::new(),
            demo_status: String::new(),
            demo_scroll: ScrollHandle::default(),
            panels: PanelsState::default(),
            panel_focus: None,
            panel_scroll: ScrollHandle::default(),
            panel_shot_focus: false,
        }
    }

    pub fn vault_name(&self) -> &str {
        &self.vault_name
    }

    fn focus_active(&self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(i) = self.active {
            if let Some(tab) = self.tabs.get(i) {
                let fh = tab.view.read(cx).focus_handle(cx);
                window.focus(&fh, cx);
            }
        }
    }

    fn activate_tab(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) {
        if i < self.tabs.len() {
            self.active = Some(i);
            self.focus_active(window, cx);
            cx.notify();
        }
    }

    pub fn open_rel(&mut self, rel: &str, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(i) = self.tabs.iter().position(|t| t.rel == rel) {
            self.activate_tab(i, window, cx);
            return;
        }
        let note = match self.service.borrow().open_note(rel) {
            Ok(n) => n,
            Err(e) => {
                eprintln!("nexus-gpui: não consegui abrir {rel}: {e:?}");
                return;
            }
        };
        let title = Path::new(rel)
            .file_name()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| rel.to_string());
        let service = self.service.clone();
        let theme = self.theme.clone();
        let metrics = self.metrics_enabled;
        let rel_owned = rel.to_string();
        let title_owned = title.clone();
        let view = cx.new(move |cx| {
            EditorView::new(
                cx.focus_handle(),
                note,
                service,
                theme,
                title_owned,
                rel_owned,
                metrics,
                true,
            )
        });
        self.tabs.push(Tab {
            rel: rel.to_string(),
            title,
            view,
            confirm_close: false,
        });
        self.active = Some(self.tabs.len() - 1);
        self.focus_active(window, cx);
        cx.notify();
    }

    fn close_tab(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) {
        if i >= self.tabs.len() {
            return;
        }
        // Fechar aba suja exige segundo clique (proteção mínima do spike).
        if self.tabs[i].view.read(cx).is_dirty() && !self.tabs[i].confirm_close {
            self.tabs[i].confirm_close = true;
            cx.notify();
            return;
        }
        self.tabs.remove(i);
        self.active = match self.active {
            Some(_) if self.tabs.is_empty() => None,
            Some(a) if i < a => Some(a - 1),
            Some(a) if i == a => Some(a.min(self.tabs.len() - 1)),
            other => other,
        };
        self.focus_active(window, cx);
        cx.notify();
    }

    fn toggle_dir(&mut self, rel: &str, cx: &mut Context<Self>) {
        if !self.collapsed.remove(rel) {
            self.collapsed.insert(rel.to_string());
        }
        cx.notify();
    }

    fn on_toggle_active_read(
        &mut self,
        _ev: &MouseDownEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.set_active_read(!self.active_is_read(cx), cx);
    }

    fn on_toggle_panels(
        &mut self,
        _ev: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.panels.open = !self.panels.open;
        if self.panels.open {
            self.focus_panel(window, cx);
        } else {
            self.focus_active(window, cx);
        }
        cx.notify();
    }

    fn active_is_read(&self, cx: &Context<Self>) -> bool {
        self.active
            .and_then(|i| self.tabs.get(i))
            .is_some_and(|t| t.view.read(cx).is_read_mode())
    }

    pub fn set_active_read(&mut self, read: bool, cx: &mut Context<Self>) {
        if let Some(i) = self.active {
            if let Some(tab) = self.tabs.get(i) {
                let view = tab.view.clone();
                view.update(cx, |v, cx| v.set_read_mode(read, cx));
            }
        }
        cx.notify();
    }

    pub fn bench_active(&mut self, window: &mut Window, cx: &mut Context<Self>, n: usize) {
        let ts = window.text_system().clone();
        if let Some(i) = self.active {
            if let Some(tab) = self.tabs.get(i) {
                let view = tab.view.clone();
                view.update(cx, |v, cx| v.bench_type(&ts, cx, n));
            }
        }
    }

    /// Liga o painel dev de widgets/ListNav (--demo-widgets).
    pub fn set_demo_widgets(&mut self, on: bool) {
        self.demo_widgets = on;
    }

    /// Cria (uma vez) o FocusHandle do painel dev. Chamado quando a janela
    /// existe (`finish_initial_open`), não no construtor.
    pub fn ensure_demo_focus(&mut self, cx: &mut Context<Self>) {
        if self.demo_focus.is_none() {
            self.demo_focus = Some(cx.focus_handle());
        }
    }

    /// Foca o painel dev (só no modo dev, para a captura nascer com o anel
    /// visível). Fora dele, quem foca lista é o clique na linha.
    pub fn focus_demo_panel_if_enabled(&self, window: &mut Window, cx: &mut Context<Self>) {
        if self.demo_widgets {
            if let Some(handle) = &self.demo_focus {
                let handle = handle.clone();
                window.focus(&handle, cx);
            }
        }
    }

    /// F4 fatia 4a: liga o painel direito real (já nasce aberto; este
    /// método existe para a CLI `--panels` deixar isso explícito).
    pub fn set_panels_enabled(&mut self, on: bool) {
        self.panels.open = on;
    }

    pub fn set_initial_panel(&mut self, kind: PanelKind) {
        self.panels.active = kind;
        self.panels.open = true;
    }

    /// Query inicial da busca (seed de captura `--search=…`).
    pub fn set_search_seed(&mut self, query: &str) {
        self.panels.set_query(query.to_string());
    }

    /// Para a captura `--shot --panels` nascer com o painel focado (anel
    /// visível). Num uso normal quem foca o painel é o clique/Enter nele.
    pub fn set_panel_shot_focus(&mut self, on: bool) {
        self.panel_shot_focus = on;
    }

    pub fn ensure_panel_focus(&mut self, cx: &mut Context<Self>) {
        if self.panel_focus.is_none() {
            self.panel_focus = Some(cx.focus_handle());
        }
    }

    pub fn focus_panel_if_enabled(&self, window: &mut Window, cx: &mut Context<Self>) {
        if self.panel_shot_focus && self.panels.open {
            if let Some(handle) = &self.panel_focus {
                let handle = handle.clone();
                window.focus(&handle, cx);
            }
        }
    }

    /// Drena `poll_events` (incl. `IndexStateChanged`) e sincroniza os
    /// painéis com o índice real. Chamada no início de cada `render`:
    /// o estado autoritativo vem de `index_state()` no `refresh`, então
    /// funciona mesmo quando um `EditorView` drenou a fila antes.
    fn poll_panels(&mut self) {
        let active_rel = self.active_tab().map(|t| t.rel.clone());
        let mut service = self.service.borrow_mut();
        let _events = service.poll_events();
        self.panels.refresh(&mut service, active_rel.as_deref());
    }

    fn focus_panel(&self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(handle) = &self.panel_focus {
            let handle = handle.clone();
            window.focus(&handle, cx);
        }
    }

    /// Recarrega árvore/contagem do snapshot do vault no serviço (depois
    /// de create/rename/move/trash/daily pelo serviço §3.3).
    fn refresh_tree(&mut self) {
        let service = self.service.borrow();
        self.tree = service.vault().tree.clone();
        self.notes_count = service.vault().notes.len();
    }

    /// Alterna o favorito no serviço (§3.6, persistido) e invalida os
    /// painéis — favorito não muda a revisão do índice.
    fn toggle_favorite_rel(&mut self, rel: &str, cx: &mut Context<Self>) {
        self.service.borrow_mut().toggle_favorite(rel);
        self.panels.invalidate();
        cx.notify();
    }

    pub fn is_favorite_rel(&self, rel: &str) -> bool {
        self.panels.is_favorite(rel)
    }

    /// Garante o favorito (semente dev das capturas `--panels`, sem
    /// duplicar se já estiver favoritado).
    pub fn ensure_favorite(&mut self, rel: &str) {
        let root = self.service.borrow().vault().root.clone();
        let already = self
            .service
            .borrow()
            .workspace_state(&root)
            .favorites
            .iter()
            .any(|fav| fav == rel);
        if !already {
            self.service.borrow_mut().toggle_favorite(rel);
        }
        self.panels.invalidate();
    }

    /// Semente dev (capturas `--panels`): favorito + recentes locais sobre
    /// o vault de demonstração dos painéis. Só-desenvolvimento.
    pub fn seed_panel_demo_data(&mut self) {
        self.ensure_favorite("receitas.md");
        let mut service = self.service.borrow_mut();
        service.push_recent("viagem.md");
        service.push_recent("receitas.md");
        drop(service);
        self.panels.invalidate();
    }

    /// Abre (ou cria) a nota diária pelo serviço (§3.3) e a põe em aba.
    /// Erro tipado vira mensagem no painel, nunca crash.
    fn open_daily_note(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.service.borrow_mut().open_daily(None) {
            Ok(rel) => {
                self.refresh_tree();
                self.open_rel(&rel, window, cx);
            }
            Err(err) => {
                self.panels.message =
                    format!("Não consegui abrir a nota de hoje: {}", service_error_message(&err));
                cx.notify();
            }
        }
    }

    /// Salto do Outline: pede ao editor da aba ativa para ir à linha.
    fn jump_to_line(&mut self, line: usize, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(i) = self.active {
            if let Some(tab) = self.tabs.get(i) {
                let view = tab.view.clone();
                view.update(cx, |v, cx| v.go_to_line(line, window, cx));
            }
        }
        self.focus_active(window, cx);
    }

    /// Enter/click do painel ativo: abre hit/tag→busca/heading/linha.
    fn activate_selected_panel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.panels.is_building() {
            return;
        }
        match self.panels.active {
            PanelKind::Search => {
                if let Some(rel) = self.panels.selected_hit_rel() {
                    self.open_rel(&rel, window, cx);
                }
            }
            PanelKind::Tags => {
                if let Some(tag) = self.panels.selected_tag() {
                    self.panels.apply_tag(&tag);
                    self.focus_panel(window, cx);
                }
            }
            PanelKind::Outline => {
                if let Some(heading) = self.panels.selected_heading() {
                    self.jump_to_line(heading.line, window, cx);
                }
            }
            PanelKind::Connections => {
                if let Some(row) = self.panels.selected_conn_row().cloned() {
                    match row.open_rel {
                        Some(rel) => self.open_rel(&rel, window, cx),
                        None => {
                            self.panels.message = format!(
                                "\"{}\" é um link quebrado — criar a nota chega com os diálogos (§2.11).",
                                row.label
                            );
                        }
                    }
                }
            }
            PanelKind::Favorites => {
                if let Some(rel) = self.panels.selected_favorite_rel() {
                    self.open_rel(&rel, window, cx);
                }
            }
            PanelKind::Today => {
                if let Some(row) = self.panels.selected_today_row() {
                    let rel = row.rel().to_string();
                    let line = row.line();
                    self.open_rel(&rel, window, cx);
                    if line > 0 {
                        self.jump_to_line(line, window, cx);
                    }
                }
            }
        }
        cx.notify();
    }

    /// Teclado do painel direito (foco dele): ↑↓/Home/End navegam a lista
    /// do painel ativo, Enter abre, Esc fecha e devolve o foco ao editor.
    /// Na busca, o campo divide o teclado (setas navegam, o resto digita).
    fn on_panel_key(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let ks = &ev.keystroke;
        match ks.key.as_ref() {
            "up" => {
                self.panels.handle_nav_key(ListNavKey::Up);
            }
            "down" => {
                self.panels.handle_nav_key(ListNavKey::Down);
            }
            "home" => {
                self.panels.handle_nav_key(ListNavKey::Home);
            }
            "end" => {
                self.panels.handle_nav_key(ListNavKey::End);
            }
            "enter" => {
                self.activate_selected_panel(window, cx);
                return;
            }
            "escape" => {
                self.panels.open = false;
                self.focus_active(window, cx);
                cx.notify();
                return;
            }
            "backspace" if self.panels.active == PanelKind::Search => {
                self.panels.backspace_query();
            }
            "delete" if self.panels.active == PanelKind::Search => {
                self.panels.delete_query();
            }
            "left" if self.panels.active == PanelKind::Search => {
                self.panels.query_cursor_left();
            }
            "right" if self.panels.active == PanelKind::Search => {
                self.panels.query_cursor_right();
            }
            _ => {
                if self.panels.active == PanelKind::Search
                    && !ks.modifiers.control
                    && !ks.modifiers.alt
                    && !ks.modifiers.platform
                {
                    if let Some(chars) = &ks.key_char {
                        let text: String = chars.chars().filter(|c| !c.is_control()).collect();
                        if !text.is_empty() {
                            self.panels.insert_query(&text);
                        }
                    }
                }
            }
        }
        cx.notify();
    }

    fn demo_activate_selected(&mut self) {
        if let Some((title, _rel)) = DEMO_FAVORITES.get(self.demo_nav.selected()) {
            self.demo_status = format!("abriu {title} (exemplo)");
        }
    }

    fn on_demo_list_move(&mut self, key: ListNavKey, window: &mut Window, cx: &mut Context<Self>) {
        let outcome = self.demo_nav.handle_key(DEMO_FAVORITES.len(), key, true);
        if outcome.activate {
            self.demo_activate_selected();
        }
        if outcome.dismiss {
            // Esc fecha o painel dev e devolve o foco ao editor.
            self.demo_widgets = false;
            self.focus_active(window, cx);
        }
        cx.notify();
    }

    fn on_demo_up(&mut self, _: &ListUp, window: &mut Window, cx: &mut Context<Self>) {
        self.on_demo_list_move(ListNavKey::Up, window, cx);
    }

    fn on_demo_down(&mut self, _: &ListDown, window: &mut Window, cx: &mut Context<Self>) {
        self.on_demo_list_move(ListNavKey::Down, window, cx);
    }

    fn on_demo_home(&mut self, _: &ListHome, window: &mut Window, cx: &mut Context<Self>) {
        self.on_demo_list_move(ListNavKey::Home, window, cx);
    }

    fn on_demo_end(&mut self, _: &ListEnd, window: &mut Window, cx: &mut Context<Self>) {
        self.on_demo_list_move(ListNavKey::End, window, cx);
    }

    fn on_demo_activate(&mut self, _: &ListActivate, window: &mut Window, cx: &mut Context<Self>) {
        self.on_demo_list_move(ListNavKey::Activate, window, cx);
    }

    fn on_demo_dismiss(&mut self, _: &ListDismiss, window: &mut Window, cx: &mut Context<Self>) {
        self.on_demo_list_move(ListNavKey::Dismiss, window, cx);
    }

    /// Painel de exemplo da fatia 2: Favoritos (lista com ListNav+foco),
    /// Tags (chips+linhas), botões, linha de status e rodapé de atalhos.
    /// Dados 100% locais — ver o aviso no cabeçalho do painel.
    fn demo_panel(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl gpui::IntoElement {
        let theme = self.theme.clone();
        let panel_focused = self
            .demo_focus
            .as_ref()
            .is_some_and(|h| h.is_focused(window));
        let selected = self.demo_nav.selected();

        let mut favorites_col = div().flex().flex_col().gap(px(4.0));
        for (i, (title, rel)) in DEMO_FAVORITES.iter().enumerate() {
            let starred = !self.demo_unstarred.contains(&i);
            let star_icon = if starred {
                Icon::StarFilled
            } else {
                Icon::Star
            };
            let star_color = if starred { theme.warning } else { theme.faint };
            let focused = panel_focused && i == selected;
            let active = self.active_tab().is_some_and(|t| t.rel == *rel);
            favorites_col = favorites_col.child(widgets::list_row_trailing(
                demo_row_id(true, i),
                title,
                Some(rel),
                active,
                focused,
                star_icon,
                star_color,
                &theme,
                cx.listener(move |this, _ev, window, cx| {
                    this.demo_nav.select(i);
                    this.demo_activate_selected();
                    if let Some(handle) = &this.demo_focus {
                        let handle = handle.clone();
                        window.focus(&handle, cx);
                    }
                    cx.notify();
                }),
                cx.listener(move |this, _ev, _window, cx| {
                    if !this.demo_unstarred.insert(i) {
                        this.demo_unstarred.remove(&i);
                    }
                    cx.notify();
                }),
            ));
        }

        let mut tags_col = div().flex().flex_col().gap(px(4.0));
        for (i, (tag, count)) in DEMO_TAGS.iter().enumerate() {
            let label = format!("#{tag}");
            tags_col = tags_col.child(widgets::list_row(
                demo_row_id(false, i),
                &label,
                Some(count),
                false,
                false,
                &theme,
                cx.listener({
                    let label = label.clone();
                    move |this, _ev, _window, cx| {
                        this.demo_status = format!("busca por {label} (exemplo)");
                        cx.notify();
                    }
                }),
            ));
        }

        let status = if self.demo_status.is_empty() {
            "selecione uma linha e tecle Enter".to_string()
        } else {
            self.demo_status.clone()
        };

        let mut panel = div()
            .id("nexus-gpui-demo-panel")
            .w(px(300.0))
            .h_full()
            .flex()
            .flex_col()
            .bg(theme.panel)
            .border_l_1()
            .border_color(theme.border)
            .key_context(LIST_KEY_CONTEXT)
            .on_action(cx.listener(Self::on_demo_up))
            .on_action(cx.listener(Self::on_demo_down))
            .on_action(cx.listener(Self::on_demo_home))
            .on_action(cx.listener(Self::on_demo_end))
            .on_action(cx.listener(Self::on_demo_activate))
            .on_action(cx.listener(Self::on_demo_dismiss));
        if let Some(handle) = &self.demo_focus {
            panel = panel.track_focus(handle);
        }
        panel
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(4.0))
                    .px(px(12.0))
                    .py(px(10.0))
                    .border_b_1()
                    .border_color(theme.border_soft)
                    .child(widgets::section_label(
                        "EXEMPLO DE PAINEL — F4 FATIA 2",
                        &theme,
                    ))
                    .child(
                        div()
                            .text_size(px(14.0))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(theme.strong)
                            .child("Favoritos + Tags"),
                    )
                    .child(
                        div()
                            .text_size(px(11.0))
                            .text_color(theme.faint)
                            .child(
                                "dados locais de exemplo — índice/favoritos reais dependem do contrato §3.1/§3.6",
                            ),
                    ),
            )
            .child(
                div()
                    .id("nexus-gpui-demo-scroll")
                    .flex_1()
                    .overflow_y_scroll()
                    .track_scroll(&self.demo_scroll)
                    .flex()
                    .flex_col()
                    .gap(px(10.0))
                    .px(px(10.0))
                    .py(px(10.0))
                    .child(widgets::ghost_button(
                        "demo-search",
                        "Buscar no vault… (exemplo)",
                        &theme,
                        false,
                        cx.listener(|this, _ev, _window, cx| {
                            this.demo_status = "busca de exemplo (sem índice ainda)".to_string();
                            cx.notify();
                        }),
                    ))
                    .child(widgets::section_label("Favoritos", &theme))
                    .child(favorites_col)
                    .child(widgets::section_label("Tags", &theme))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .child(widgets::tag_chip("projeto", &theme))
                            .child(widgets::tag_chip("ideia", &theme))
                            .child(widgets::tag_chip("pessoal", &theme)),
                    )
                    .child(tags_col)
                    .child(widgets::divider(&theme))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.0))
                            .child(widgets::primary_button(
                                "demo-open",
                                "Abrir selecionado",
                                &theme,
                                cx.listener(|this, _ev, _window, cx| {
                                    this.demo_activate_selected();
                                    cx.notify();
                                }),
                            ))
                            .child(widgets::ghost_button(
                                "demo-today",
                                "Hoje",
                                &theme,
                                false,
                                cx.listener(|this, _ev, _window, cx| {
                                    this.demo_status = "nota de hoje (exemplo)".to_string();
                                    cx.notify();
                                }),
                            )),
                    )
                    .child(
                        div()
                            .text_size(px(12.0))
                            .text_color(theme.muted)
                            .child(status),
                    )
                    .child(widgets::section_label("Estados", &theme))
                    .child(widgets::loading_state(
                        "Indexando o vault…",
                        "loading_state de exemplo",
                        &theme,
                    ))
                    .child(widgets::empty_state(
                        Icon::Network,
                        "Sem conexões",
                        "empty_state de exemplo",
                        &theme,
                    )),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .px(px(12.0))
                    .py(px(10.0))
                    .border_t_1()
                    .border_color(theme.border_soft)
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .child(widgets::kbd("↑↓", &theme))
                            .child(
                                div()
                                    .text_size(px(11.0))
                                    .text_color(theme.faint)
                                    .child("navegar"),
                            )
                            .child(widgets::kbd("Enter", &theme))
                            .child(
                                div()
                                    .text_size(px(11.0))
                                    .text_color(theme.faint)
                                    .child("abrir"),
                            )
                            .child(widgets::kbd("Esc", &theme))
                            .child(
                                div()
                                    .text_size(px(11.0))
                                    .text_color(theme.faint)
                                    .child("fechar"),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .child(widgets::kbd("Home/End", &theme))
                            .child(
                                div()
                                    .text_size(px(11.0))
                                    .text_color(theme.faint)
                                    .child("primeiro/último"),
                            ),
                    ),
            )
    }

    /// Painel direito real (F4): seletor dos seis painéis + o conteúdo do
    /// painel ativo sobre o índice/workspace reais do serviço.
    fn right_panel(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl gpui::IntoElement {
        let theme = self.theme.clone();
        let panel_focused = self
            .panel_focus
            .as_ref()
            .is_some_and(|h| h.is_focused(window));
        let active_rel = self.active_tab().map(|t| t.rel.clone());

        // Seletor de painel (com os dois slots aguardando contrato).
        let mut selector = div()
            .flex()
            .flex_col()
            .gap(px(6.0))
            .px(px(10.0))
            .py(px(10.0));
        // Grade 2×2: os quatro rótulos não cabem numa linha só de 300px.
        let add_kind_row = |kinds: &[PanelKind]| {
            let mut row = div().flex().items_center().gap(px(6.0));
            for &kind in kinds {
                row = row.child(widgets::ghost_button(
                    match kind {
                        PanelKind::Search => "panel-sel-search",
                        PanelKind::Tags => "panel-sel-tags",
                        PanelKind::Outline => "panel-sel-outline",
                        PanelKind::Connections => "panel-sel-connections",
                        PanelKind::Favorites => "panel-sel-favorites",
                        PanelKind::Today => "panel-sel-today",
                    },
                    kind.label(),
                    &theme,
                    self.panels.active == kind,
                    cx.listener(move |this, _ev, window, cx| {
                        this.panels.active = kind;
                        this.panels.open = true;
                        this.focus_panel(window, cx);
                        cx.notify();
                    }),
                ));
            }
            row
        };
        selector = selector
            .child(add_kind_row(&[PanelKind::Search, PanelKind::Tags]))
            .child(add_kind_row(&[PanelKind::Outline, PanelKind::Connections]))
            .child(add_kind_row(&[PanelKind::Favorites, PanelKind::Today]))
            .child(widgets::divider(&theme));

        // Conteúdo do painel ativo.
        let building = self.panels.building_status();
        let mut content = div().flex().flex_col().gap(px(8.0));
        if let Some(PanelStatus::Building { done, total }) = building {
            let body = if total > 0 {
                format!(
                    "{done} de {total} notas indexadas. Os painéis ficam disponíveis em instantes."
                )
            } else {
                "Os painéis ficam disponíveis em instantes.".to_string()
            };
            content = content.child(widgets::loading_state("Indexando o vault…", body, &theme));
        } else {
            match self.panels.active {
                PanelKind::Search => {
                    content = content.child(self.search_panel_content(
                        &theme,
                        panel_focused,
                        &active_rel,
                        cx,
                    ));
                }
                PanelKind::Tags => {
                    content = self.tags_panel_content(content, &theme, panel_focused, cx);
                }
                PanelKind::Outline => {
                    content = self.outline_panel_content(content, &theme, panel_focused, cx);
                }
                PanelKind::Connections => {
                    content = self.connections_panel_content(
                        content,
                        &theme,
                        panel_focused,
                        &active_rel,
                        cx,
                    );
                }
                PanelKind::Favorites => {
                    content = self.favorites_panel_content(
                        content,
                        &theme,
                        panel_focused,
                        &active_rel,
                        cx,
                    );
                }
                PanelKind::Today => {
                    content =
                        self.today_panel_content(content, &theme, panel_focused, window, cx);
                }
            }
        }

        let mut footer = div()
            .flex()
            .flex_col()
            .gap(px(6.0))
            .px(px(12.0))
            .py(px(10.0))
            .border_t_1()
            .border_color(theme.border_soft);
        if !self.panels.message.is_empty() {
            footer = footer.child(
                div()
                    .text_size(px(11.0))
                    .text_color(theme.warning)
                    .child(self.panels.message.clone()),
            );
        }
        footer = footer.child(
            div()
                .flex()
                .items_center()
                .gap(px(6.0))
                .child(widgets::kbd("↑↓", &theme))
                .child(
                    div()
                        .text_size(px(11.0))
                        .text_color(theme.faint)
                        .child("navegar"),
                )
                .child(widgets::kbd("Enter", &theme))
                .child(
                    div()
                        .text_size(px(11.0))
                        .text_color(theme.faint)
                        .child("abrir"),
                )
                .child(widgets::kbd("Esc", &theme))
                .child(
                    div()
                        .text_size(px(11.0))
                        .text_color(theme.faint)
                        .child("fechar"),
                ),
        );

        let mut panel = div()
            .id("nexus-gpui-right-panel")
            .w(px(300.0))
            .h_full()
            .flex()
            .flex_col()
            .bg(theme.panel)
            .border_l_1()
            .border_color(theme.border)
            .on_key_down(cx.listener(Self::on_panel_key))
            .child(selector)
            .child(
                div()
                    .id("nexus-gpui-panels-scroll")
                    .flex_1()
                    .overflow_y_scroll()
                    .track_scroll(&self.panel_scroll)
                    .flex()
                    .flex_col()
                    .gap(px(10.0))
                    .px(px(10.0))
                    .py(px(10.0))
                    .child(content),
            )
            .child(footer);
        if let Some(handle) = &self.panel_focus {
            panel = panel.track_focus(handle);
        }
        panel
    }

    fn search_panel_content(
        &mut self,
        theme: &Theme,
        panel_focused: bool,
        active_rel: &Option<String>,
        cx: &mut Context<Self>,
    ) -> impl gpui::IntoElement {
        let theme = theme.clone();
        let query = self.panels.query.clone();
        let cursor = self.panels.query_cursor.min(query.len());
        let field_text = if query.is_empty() {
            None
        } else {
            Some(format!("{}▍{}", &query[..cursor], &query[cursor..]))
        };
        let field = div()
            .id("panel-search-field")
            .h(px(38.0))
            .w_full()
            .flex()
            .items_center()
            .px(px(12.0))
            .rounded(px(8.0))
            .bg(theme.bg)
            .border_1()
            .border_color(theme.border)
            .text_size(px(13.0))
            .child(match field_text {
                Some(text) => div().child(text),
                None => div()
                    .text_color(theme.faint)
                    .child("Buscar títulos, textos e #tags…"),
            })
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _ev, window, cx| {
                    this.focus_panel(window, cx);
                }),
            );

        let mut col = div().flex().flex_col().gap(px(8.0)).child(field);
        match self.panels.search_status() {
            PanelStatus::Building { .. } => {}
            PanelStatus::Empty if query.trim().is_empty() => {
                col = col
                    .child(
                        div()
                            .text_size(px(12.0))
                            .text_color(theme.muted)
                            .child("Digite para pesquisar em todo o vault."),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .child(widgets::kbd("Ctrl+F", &theme))
                            .child(
                                div()
                                    .text_size(px(11.0))
                                    .text_color(theme.faint)
                                    .child("abre a busca"),
                            ),
                    );
            }
            PanelStatus::Empty => {
                col = col.child(widgets::empty_state(
                    Icon::Search,
                    "Nada encontrado",
                    "Tente outra palavra ou busque por uma #tag.",
                    &theme,
                ));
            }
            PanelStatus::Ready => {
                col = col.child(
                    div()
                        .text_size(px(11.0))
                        .text_color(theme.faint)
                        .child(format!(
                            "{} resultado(s) para “{}”",
                            self.panels.hits.len(),
                            query
                        )),
                );
                let hits = self.panels.hits.clone();
                let selected = self.panels.search_nav.selected();
                for (i, hit) in hits.iter().enumerate() {
                    let snippet = one_line_truncate(&hit.snippet, 90);
                    let subtitle = if snippet.is_empty() {
                        hit.rel.clone()
                    } else {
                        snippet
                    };
                    let rel = hit.rel.clone();
                    col = col.child(widgets::list_row_dyn(
                        ElementId::Name(format!("panel-search-{i}").into()),
                        &hit.title,
                        Some(&subtitle),
                        active_rel.as_deref() == Some(hit.rel.as_str()),
                        panel_focused && i == selected,
                        0.0,
                        &theme,
                        cx.listener(move |this, _ev, window, cx| {
                            this.panels.search_nav.select(i);
                            let rel = rel.clone();
                            this.open_rel(&rel, window, cx);
                        }),
                    ));
                }
            }
        }
        col
    }

    fn tags_panel_content(
        &mut self,
        col: gpui::Div,
        theme: &Theme,
        panel_focused: bool,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let mut col = col.child(widgets::section_label("Tags", theme)).child(
            div()
                .text_size(px(14.0))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(theme.strong)
                .child("Tags do vault"),
        );
        if self.panels.tags_status() == PanelStatus::Empty {
            return col.child(widgets::empty_state(
                Icon::Tag,
                "Sem tags ainda",
                "Escreva #assunto numa nota ou tags no cabeçalho YAML.",
                theme,
            ));
        }
        let tags = self.panels.tags.clone();
        let selected = self.panels.tags_nav.selected();
        for (i, (tag, count)) in tags.iter().enumerate() {
            let label = format!("#{tag}");
            let count_label = tag_count_label(*count);
            let tag_owned = tag.clone();
            col = col.child(widgets::list_row_dyn(
                ElementId::Name(format!("panel-tag-{i}").into()),
                &label,
                Some(&count_label),
                false,
                panel_focused && i == selected,
                0.0,
                theme,
                cx.listener(move |this, _ev, window, cx| {
                    this.panels.tags_nav.select(i);
                    this.panels.apply_tag(&tag_owned);
                    this.focus_panel(window, cx);
                    cx.notify();
                }),
            ));
        }
        col
    }

    fn outline_panel_content(
        &mut self,
        col: gpui::Div,
        theme: &Theme,
        panel_focused: bool,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let mut col = col.child(widgets::section_label("Estrutura", theme)).child(
            div()
                .text_size(px(14.0))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(theme.strong)
                .child("Títulos da nota"),
        );
        if !self.panels.has_active() {
            return col.child(widgets::empty_state(
                Icon::ListTree,
                "Nenhuma nota aberta",
                "Abra uma nota para ver seus títulos.",
                theme,
            ));
        }
        if self.panels.outline_status() == PanelStatus::Empty {
            return col.child(widgets::empty_state(
                Icon::ListTree,
                "Sem títulos nesta nota",
                "Títulos com # aparecem aqui.",
                theme,
            ));
        }
        let headings = self.panels.headings.clone();
        let selected = self.panels.outline_nav.selected();
        for (i, heading) in headings.iter().enumerate() {
            let title = truncate_heading(&heading.text);
            let indent = (heading.level.saturating_sub(1) as f32) * 14.0;
            let line = heading.line;
            col = col.child(widgets::list_row_dyn(
                ElementId::Name(format!("panel-outline-{i}").into()),
                &title,
                None,
                false,
                panel_focused && i == selected,
                indent,
                theme,
                cx.listener(move |this, _ev, window, cx| {
                    this.panels.outline_nav.select(i);
                    this.jump_to_line(line, window, cx);
                }),
            ));
        }
        col
    }

    fn connections_panel_content(
        &mut self,
        col: gpui::Div,
        theme: &Theme,
        panel_focused: bool,
        active_rel: &Option<String>,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let mut col = col.child(widgets::section_label("Conexões", theme)).child(
            div()
                .text_size(px(14.0))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(theme.strong)
                .child("Conexões da nota"),
        );
        if !self.panels.has_active() {
            return col.child(widgets::empty_state(
                Icon::Network,
                "Nenhuma nota aberta",
                "Abra uma nota para ver backlinks, links de saída e relacionadas.",
                theme,
            ));
        }
        if self.panels.connections_status() == PanelStatus::Empty {
            return col.child(widgets::empty_state(
                Icon::Network,
                "Sem conexões",
                "Links de entrada e saída aparecem aqui.",
                theme,
            ));
        }
        let rows = self.panels.conn_rows.clone();
        let selected = self.panels.conn_nav.selected();
        let mut prev_section: Option<&'static str> = None;
        for (i, row) in rows.iter().enumerate() {
            if prev_section != Some(row.section) {
                col = col.child(widgets::section_label(row.section, theme));
                prev_section = Some(row.section);
            }
            let open_rel = row.open_rel.clone();
            let label = row.label.clone();
            col = col.child(widgets::list_row_dyn(
                ElementId::Name(format!("panel-conn-{i}").into()),
                &row.label,
                row.subtitle.as_deref(),
                row.open_rel.is_some()
                    && active_rel
                        .as_deref()
                        .is_some_and(|active| row.open_rel.as_deref() == Some(active)),
                panel_focused && i == selected,
                0.0,
                theme,
                cx.listener(move |this, _ev, window, cx| {
                    this.panels.conn_nav.select(i);
                    match &open_rel {
                        Some(rel) => {
                            let rel = rel.clone();
                            this.open_rel(&rel, window, cx);
                        }
                        None => {
                            this.panels.message = format!(
                                "\"{label}\" é um link quebrado — criar a nota chega com os diálogos (§2.11)."
                            );
                            cx.notify();
                        }
                    }
                }),
            ));
        }
        col
    }

    /// Favoritos (§2.4): lista persistida do workspace; estrela desfavorita.
    fn favorites_panel_content(
        &mut self,
        col: gpui::Div,
        theme: &Theme,
        panel_focused: bool,
        active_rel: &Option<String>,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let mut col = col.child(widgets::section_label("Favoritos", theme)).child(
            div()
                .text_size(px(14.0))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(theme.strong)
                .child("Notas favoritas"),
        );
        if self.panels.favorites_status() == PanelStatus::Empty {
            return col.child(widgets::empty_state(
                Icon::Star,
                "Nenhuma nota favorita ainda",
                "Use a estrela na aba ou na árvore para favoritar uma nota.",
                theme,
            ));
        }
        let favorites = self.panels.favorites.clone();
        let selected = self.panels.fav_nav.selected();
        for (i, rel) in favorites.iter().enumerate() {
            let title = widgets::note_title(rel);
            let rel_open = rel.clone();
            let rel_star = rel.clone();
            col = col.child(widgets::list_row_trailing_dyn(
                ElementId::Name(format!("panel-fav-{i}").into()),
                &title,
                Some(rel.as_str()),
                active_rel.as_deref() == Some(rel.as_str()),
                panel_focused && i == selected,
                Icon::StarFilled,
                theme.warning,
                theme,
                cx.listener(move |this, _ev, window, cx| {
                    this.panels.fav_nav.select(i);
                    this.open_rel(&rel_open, window, cx);
                }),
                cx.listener(move |this, _ev, _window, cx| {
                    this.toggle_favorite_rel(&rel_star, cx);
                }),
            ));
        }
        col
    }

    /// Hoje (§2.4 + tarefas do §3.1): chave do dia, botão da nota diária,
    /// recentes navegáveis e tarefas abertas com prazo de hoje.
    fn today_panel_content(
        &mut self,
        col: gpui::Div,
        theme: &Theme,
        panel_focused: bool,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let mut col = col.child(widgets::section_label("Hoje", theme)).child(
            div()
                .text_size(px(14.0))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(theme.strong)
                .child(self.panels.today_key.clone()),
        );
        col = col.child(widgets::primary_button(
            "today-open-daily",
            "Nota de hoje",
            theme,
            cx.listener(|this, _ev, window, cx| {
                this.open_daily_note(window, cx);
            }),
        ));

        col = col.child(widgets::section_label("Recentes", theme));
        if self.panels.recents.is_empty() {
            col = col.child(
                div()
                    .text_size(px(12.0))
                    .text_color(theme.muted)
                    .child("As notas abertas aparecem aqui."),
            );
        }
        let recents = self.panels.recents.clone();
        let selected = self.panels.today_nav.selected();
        for (i, rel) in recents.iter().enumerate() {
            let title = widgets::note_title(rel);
            let rel_open = rel.clone();
            col = col.child(widgets::list_row_dyn(
                ElementId::Name(format!("panel-today-recent-{i}").into()),
                &title,
                Some(rel.as_str()),
                false,
                panel_focused && i == selected,
                0.0,
                theme,
                cx.listener(move |this, _ev, window, cx| {
                    this.panels.today_nav.select(i);
                    this.open_rel(&rel_open, window, cx);
                }),
            ));
        }

        col = col.child(widgets::section_label("Tarefas de hoje", theme));
        if self.panels.today_tasks.is_empty() {
            col = col.child(
                div()
                    .text_size(px(12.0))
                    .text_color(theme.muted)
                    .child("Nenhuma tarefa aberta com prazo para hoje."),
            );
        }
        let tasks = self.panels.today_tasks.clone();
        let base = recents.len();
        for (j, task) in tasks.iter().enumerate() {
            let i = base + j;
            let rel_open = task.rel.clone();
            let line = task.line;
            let subtitle = widgets::note_title(&task.rel);
            col = col.child(widgets::list_row_dyn(
                ElementId::Name(format!("panel-today-task-{j}").into()),
                &task.text,
                Some(&subtitle),
                false,
                panel_focused && i == selected,
                0.0,
                theme,
                cx.listener(move |this, _ev, window, cx| {
                    this.panels.today_nav.select(i);
                    this.open_rel(&rel_open, window, cx);
                    this.jump_to_line(line, window, cx);
                }),
            ));
        }
        col
    }

    fn active_tab(&self) -> Option<&Tab> {
        self.active.and_then(|i| self.tabs.get(i))
    }
}

impl Render for WorkspaceView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.poll_panels();
        let theme = self.theme.clone();

        // Sidebar: arvore do vault.
        let mut rows: Vec<TreeRow> = Vec::new();
        flatten_tree(&self.tree, &self.collapsed, 0, &mut rows);
        let active_rel = self.active_tab().map(|t| t.rel.clone());
        let mut tree_div = div()
            .id("nexus-tree-scroll")
            .flex_1()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .flex()
            .flex_col();
        for row in rows {
            let is_active = !row.is_dir && active_rel.as_deref() == Some(row.rel.as_str());
            let marker = if row.is_dir {
                if self.collapsed.contains(&row.rel) {
                    "▸"
                } else {
                    "▾"
                }
            } else {
                ""
            };
            let rel_click = row.rel.clone();
            let is_dir = row.is_dir;
            let name = row.name.clone();
            tree_div = tree_div.child(
                div()
                    .h(px(24.0))
                    .w_full()
                    .flex()
                    .items_center()
                    .gap(px(4.0))
                    .pl(px(8.0 + row.depth as f32 * 14.0))
                    .pr(px(8.0))
                    .rounded(px(4.0))
                    .bg(if is_active {
                        theme.accent_soft
                    } else {
                        theme.panel
                    })
                    .hover(|this| this.bg(theme.hover))
                    .text_size(px(13.0))
                    .child(div().w(px(14.0)).text_color(theme.faint).child(marker))
                    .child(div().child(name))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _ev, window, cx| {
                            if is_dir {
                                this.toggle_dir(&rel_click, cx);
                            } else {
                                this.open_rel(&rel_click, window, cx);
                            }
                        }),
                    ),
            );
        }

        let sidebar = div()
            .w(px(260.0))
            .h_full()
            .flex()
            .flex_col()
            .bg(theme.panel)
            .border_r_1()
            .border_color(theme.border)
            .child(
                div()
                    .h(px(38.0))
                    .w_full()
                    .flex()
                    .items_center()
                    .px(px(12.0))
                    .border_b_1()
                    .border_color(theme.border)
                    .text_size(px(13.0))
                    .child(self.vault_name.clone()),
            )
            .child(tree_div)
            .child(
                div()
                    .px(px(12.0))
                    .py(px(8.0))
                    .border_t_1()
                    .border_color(theme.border)
                    .text_size(px(11.0))
                    .text_color(theme.faint)
                    .child(format!("{} notas · Armazenamento local", self.notes_count)),
            );

        // Barra de abas.
        let mut tabbar = div()
            .h(px(38.0))
            .w_full()
            .flex()
            .items_center()
            .gap(px(4.0))
            .px(px(8.0))
            .bg(theme.panel)
            .border_b_1()
            .border_color(theme.border);
        for (i, tab) in self.tabs.iter().enumerate() {
            let is_active = self.active == Some(i);
            let dirty = tab.view.read(cx).is_dirty();
            let confirm = tab.confirm_close && dirty;
            let title = tab.title.clone();
            let mut chip = div()
                .h(px(28.0))
                .flex()
                .items_center()
                .gap(px(6.0))
                .px(px(10.0))
                .rounded(px(6.0))
                .bg(if is_active { theme.card } else { theme.panel })
                .border_1()
                .border_color(if is_active { theme.border } else { theme.panel })
                .text_size(px(13.0));
            let activate_i = i;
            chip = chip.child(div().child(title).on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _ev, window, cx| this.activate_tab(activate_i, window, cx)),
            ));
            if dirty {
                chip = chip.child(
                    div()
                        .text_size(px(10.0))
                        .text_color(theme.warning)
                        .child("●"),
                );
            }
            if confirm {
                chip = chip.child(
                    div()
                        .text_size(px(11.0))
                        .text_color(theme.danger)
                        .child("descartar?"),
                );
            }
            let close_i = i;
            chip = chip.child(
                div()
                    .px(px(4.0))
                    .text_color(theme.faint)
                    .child("×")
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _ev, window, cx| {
                            this.close_tab(close_i, window, cx)
                        }),
                    ),
            );
            tabbar = tabbar.child(chip);
        }
        tabbar = tabbar.child(div().flex_1());
        tabbar = tabbar.child(
            div()
                .px(px(10.0))
                .py(px(4.0))
                .rounded(px(6.0))
                .border_1()
                .border_color(theme.border)
                .text_size(px(12.0))
                .child(if self.panels.open {
                    "Fechar painéis"
                } else {
                    "Painéis"
                })
                .on_mouse_down(MouseButton::Left, cx.listener(Self::on_toggle_panels)),
        );
        if self.active.is_some() {
            let mode_label = if self.active_is_read(cx) {
                "Editar"
            } else {
                "Ler"
            };
            tabbar = tabbar.child(
                div()
                    .px(px(10.0))
                    .py(px(4.0))
                    .rounded(px(6.0))
                    .border_1()
                    .border_color(theme.border)
                    .text_size(px(12.0))
                    .child(mode_label)
                    .on_mouse_down(MouseButton::Left, cx.listener(Self::on_toggle_active_read)),
            );
        }

        let mut main_col = div().flex_1().h_full().flex().flex_col().child(tabbar);
        if let Some(tab) = self.active_tab() {
            let view = tab.view.clone();
            main_col = main_col.child(div().flex_1().w_full().relative().child(view));
        } else {
            main_col = main_col.child(
                div()
                    .flex_1()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_color(theme.faint)
                    .text_size(px(13.0))
                    .child("Selecione uma nota na árvore"),
            );
        }

        // Barra de estado minima (F3).
        let (state_title, state_label) = match self.active_tab() {
            Some(tab) => (tab.title.clone(), tab.view.read(cx).save_state_label()),
            None => ("—".to_string(), "—".to_string()),
        };
        let state_color = if state_label.starts_with("Error") {
            theme.danger
        } else if state_label == "Dirty" {
            theme.warning
        } else {
            theme.muted
        };
        let statusbar = div()
            .h(px(26.0))
            .w_full()
            .flex()
            .items_center()
            .gap(px(12.0))
            .px(px(12.0))
            .bg(theme.panel)
            .border_t_1()
            .border_color(theme.border)
            .text_size(px(12.0))
            .child(div().child(state_title))
            .child(div().text_color(state_color).child(state_label))
            .child(div().flex_1())
            .child(
                div()
                    .text_color(theme.faint)
                    .child("Ctrl+E ler/editar · Ctrl+S salvar"),
            );

        let mut root = div()
            .id("nexus-gpui-workspace")
            .flex()
            .flex_row()
            .size_full()
            .bg(theme.bg)
            .text_color(theme.text)
            .font_family(FONT_SANS)
            .child(sidebar)
            .child(
                div()
                    .flex_1()
                    .h_full()
                    .flex()
                    .flex_col()
                    .child(main_col)
                    .child(statusbar),
            );
        // Painel direito na extrema direita (§2.4/§2.9), depois do editor.
        if self.demo_widgets {
            root = root.child(self.demo_panel(window, cx));
        } else if self.panels.open {
            root = root.child(self.right_panel(window, cx));
        }
        root
    }
}

/// Raiz do app: Welcome ou Workspace.
pub struct RootView {
    theme: Theme,
    #[allow(dead_code)]
    metrics_enabled: bool,
    screen: ScreenKind,
    welcome_text: String,
    welcome_cursor: usize,
    welcome_focus: FocusHandle,
    welcome_error: String,
    pending_rel: Option<String>,
    initial_read: bool,
}

impl RootView {
    pub fn new(
        theme: Theme,
        metrics_enabled: bool,
        screen: ScreenKind,
        pending_rel: Option<String>,
        initial_read: bool,
        cx: &mut App,
    ) -> Self {
        Self {
            theme,
            metrics_enabled,
            screen,
            welcome_text: String::new(),
            welcome_cursor: 0,
            welcome_focus: cx.focus_handle(),
            welcome_error: String::new(),
            pending_rel,
            initial_read,
        }
    }

    pub fn set_welcome_error(&mut self, error: String) {
        self.welcome_error = error;
    }

    pub fn is_welcome(&self) -> bool {
        matches!(self.screen, ScreenKind::Welcome)
    }

    pub fn welcome_focus_handle(&self) -> FocusHandle {
        self.welcome_focus.clone()
    }

    pub fn finish_initial_open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let pending = self.pending_rel.take();
        let read = self.initial_read;
        if let ScreenKind::Workspace(ws) = &self.screen {
            let ws = ws.clone();
            ws.update(cx, |ws, cx| {
                ws.ensure_demo_focus(cx);
                ws.ensure_panel_focus(cx);
                if let Some(rel) = &pending {
                    ws.open_rel(rel, window, cx);
                    if read {
                        ws.set_active_read(true, cx);
                    }
                }
                // Modo dev (--demo-widgets): o painel nasce focado para a
                // captura mostrar o anel; fora dele, foco é do editor.
                ws.focus_demo_panel_if_enabled(window, cx);
                ws.focus_panel_if_enabled(window, cx);
            });
        }
    }

    pub fn bench_first_tab(&mut self, _window: &mut Window, cx: &mut Context<Self>, n: usize) {
        if let ScreenKind::Workspace(ws) = &self.screen {
            let ws = ws.clone();
            ws.update(cx, |ws, cx| ws.bench_active(_window, cx, n));
        }
    }

    fn open_vault_path(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        match make_workspace_for_path(&path, self.theme.clone(), self.metrics_enabled) {
            Ok((ws_data, pending)) => {
                self.welcome_error.clear();
                self.screen = ScreenKind::Workspace(cx.new(|_| ws_data));
                self.pending_rel = pending;
                self.finish_initial_open(window, cx);
            }
            Err(e) => {
                self.welcome_error = e;
            }
        }
        cx.notify();
    }

    fn on_open_typed(&mut self, _ev: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let raw = self.welcome_text.trim().to_string();
        if raw.is_empty() {
            self.welcome_error = "digite o caminho do vault".to_string();
            cx.notify();
            return;
        }
        let path = expand_home(&raw);
        self.open_vault_path(path, window, cx);
    }

    fn on_open_demo(&mut self, _ev: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let file = demo_vault_dir().join("demonstracao.md");
        self.open_vault_path(file, window, cx);
    }

    fn on_focus_welcome(
        &mut self,
        _ev: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let fh = self.welcome_focus.clone();
        window.focus(&fh, cx);
    }

    fn on_welcome_key(&mut self, ev: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        if !self.is_welcome() {
            return;
        }
        let ks = &ev.keystroke;
        let cursor = self.welcome_cursor.min(self.welcome_text.len());
        match ks.key.as_ref() {
            "backspace" => {
                if cursor > 0 {
                    let prev = self.welcome_text[..cursor]
                        .char_indices()
                        .next_back()
                        .map(|(i, _)| i)
                        .unwrap_or(0);
                    self.welcome_text.replace_range(prev..cursor, "");
                    self.welcome_cursor = prev;
                }
            }
            "delete" => {
                if cursor < self.welcome_text.len() {
                    let next = self.welcome_text[cursor..]
                        .char_indices()
                        .nth(1)
                        .map(|(i, _)| cursor + i)
                        .unwrap_or(self.welcome_text.len());
                    self.welcome_text.replace_range(cursor..next, "");
                }
            }
            "left" => {
                self.welcome_cursor = self.welcome_text[..cursor]
                    .char_indices()
                    .next_back()
                    .map(|(i, _)| i)
                    .unwrap_or(0);
            }
            "right" => {
                self.welcome_cursor = self.welcome_text[cursor..]
                    .char_indices()
                    .nth(1)
                    .map(|(i, _)| cursor + i)
                    .unwrap_or(self.welcome_text.len());
            }
            "home" => self.welcome_cursor = 0,
            "end" => self.welcome_cursor = self.welcome_text.len(),
            _ => {
                if ks.modifiers.control || ks.modifiers.alt || ks.modifiers.platform {
                    return;
                }
                if let Some(chars) = &ks.key_char {
                    for c in chars.chars() {
                        if c.is_control() {
                            continue;
                        }
                        self.welcome_text.insert(cursor, c);
                        self.welcome_cursor = cursor + c.len_utf8();
                    }
                }
            }
        }
        cx.notify();
    }
}

impl Render for RootView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        match &self.screen {
            ScreenKind::Workspace(ws) => {
                let ws = ws.clone();
                div().size_full().child(div().size_full().child(ws))
            }
            ScreenKind::Welcome => {
                let theme = self.theme.clone();
                let cursor = self.welcome_cursor.min(self.welcome_text.len());
                let display = format!(
                    "{}▍{}",
                    &self.welcome_text[..cursor],
                    &self.welcome_text[cursor..]
                );
                let mut column = div()
                    .w(px(520.0))
                    .flex()
                    .flex_col()
                    .gap(px(14.0))
                    .child(
                        div()
                            .text_size(px(30.0))
                            .text_color(theme.accent_text)
                            .child("NEXUS"),
                    )
                    .child(
                        div()
                            .text_size(px(13.0))
                            .text_color(theme.muted)
                            .child("Editor GPUI — abra um vault para começar."),
                    )
                    .child(
                        div()
                            .h(px(38.0))
                            .w_full()
                            .flex()
                            .items_center()
                            .px(px(12.0))
                            .rounded(px(8.0))
                            .bg(theme.panel)
                            .border_1()
                            .border_color(theme.border)
                            .text_size(px(14.0))
                            .child(display),
                    );
                if !self.welcome_error.is_empty() {
                    let err = self.welcome_error.clone();
                    column = column.child(
                        div()
                            .text_size(px(12.0))
                            .text_color(theme.danger)
                            .child(err),
                    );
                }
                column = column
                    .child(
                        div()
                            .flex()
                            .gap(px(10.0))
                            .child(
                                div()
                                    .px(px(14.0))
                                    .py(px(8.0))
                                    .rounded(px(8.0))
                                    .bg(theme.accent)
                                    .text_color(theme.on_accent)
                                    .text_size(px(13.0))
                                    .cursor(CursorStyle::PointingHand)
                                    .child("Abrir vault")
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(Self::on_open_typed),
                                    ),
                            )
                            .child(
                                div()
                                    .px(px(14.0))
                                    .py(px(8.0))
                                    .rounded(px(8.0))
                                    .bg(theme.panel)
                                    .border_1()
                                    .border_color(theme.border)
                                    .text_size(px(13.0))
                                    .cursor(CursorStyle::PointingHand)
                                    .child("Abrir demonstração")
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(Self::on_open_demo),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .text_size(px(12.0))
                            .text_color(theme.faint)
                            .child("ou inicie pelo terminal: nexus-gpui <caminho-do-vault>"),
                    );

                div().size_full().child(
                    div()
                        .id("nexus-gpui-welcome")
                        .size_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .bg(theme.bg)
                        .text_color(theme.text)
                        .font_family(FONT_SANS)
                        .track_focus(&self.welcome_focus)
                        .on_key_down(cx.listener(Self::on_welcome_key))
                        .on_mouse_down(MouseButton::Left, cx.listener(Self::on_focus_welcome))
                        .child(column),
                )
            }
        }
    }
}
