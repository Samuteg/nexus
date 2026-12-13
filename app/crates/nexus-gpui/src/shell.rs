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
use crate::theme::{Theme, FONT_SANS};
use crate::widgets;
use gpui::prelude::*;
use gpui::{
    div, px, App, Context, CursorStyle, Entity, FocusHandle, Focusable, InteractiveElement,
    KeyDownEvent, MouseButton, MouseDownEvent, ParentElement, Render, ScrollHandle,
    StatefulInteractiveElement, Window,
};
use nexus_service::service::EditorService;
use nexus_storage::index::{Index as StorageIndex, IndexedNote};
use nexus_storage::vault::{TreeNode, Vault};
use std::cell::RefCell;
use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;

pub enum ScreenKind {
    Welcome,
    Workspace(Entity<WorkspaceView>),
}

/// Índice mínimo de completion a partir dos nomes do vault (títulos/rels;
/// sem conteúdo) — o mesmo do spike F2.
fn completion_index(vault: &Vault) -> StorageIndex {
    let mut index = StorageIndex::default();
    let mut entries: BTreeMap<String, IndexedNote> = BTreeMap::new();
    for rel in vault.notes.keys() {
        let title = Path::new(rel)
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| rel.clone());
        entries.insert(
            rel.clone(),
            IndexedNote {
                rel: rel.clone(),
                title,
                content: String::new(),
                lower: rel.to_lowercase(),
                tags: Vec::new(),
                links: Vec::new(),
                headings: Vec::new(),
                words: 0,
                chars: 0,
                mtime: None,
                tasks: Vec::new(),
            },
        );
    }
    index.entries = entries;
    index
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
    index: Rc<StorageIndex>,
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
        let index = Rc::new(completion_index(&vault));
        let vault_name = vault.name.clone();
        let tree = vault.tree.clone();
        let notes_count = vault.notes.len();
        Self {
            service: Rc::new(RefCell::new(EditorService::new(vault))),
            index,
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
        let index = self.index.clone();
        let theme = self.theme.clone();
        let metrics = self.metrics_enabled;
        let rel_owned = rel.to_string();
        let title_owned = title.clone();
        let view = cx.new(move |cx| {
            EditorView::new(
                cx.focus_handle(),
                note,
                service,
                Some(index),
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

    fn active_tab(&self) -> Option<&Tab> {
        self.active.and_then(|i| self.tabs.get(i))
    }
}

impl Render for WorkspaceView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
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
            .child(sidebar);
        if self.demo_widgets {
            root = root.child(self.demo_panel(window, cx));
        }
        root.child(
            div()
                .flex_1()
                .h_full()
                .flex()
                .flex_col()
                .child(main_col)
                .child(statusbar),
        )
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
                if let Some(rel) = &pending {
                    ws.open_rel(rel, window, cx);
                    if read {
                        ws.set_active_read(true, cx);
                    }
                }
                // Modo dev (--demo-widgets): o painel nasce focado para a
                // captura mostrar o anel; fora dele, foco é do editor.
                ws.focus_demo_panel_if_enabled(window, cx);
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
