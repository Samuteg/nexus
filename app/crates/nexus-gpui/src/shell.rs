//! Casca P0 do GPUI (F3): tela Welcome + workspace mínimo (sidebar de
//! arquivos, abas, barra de estado). O editor do spike entra como entidade
//! filha por aba; o serviço é compartilhado (`Rc<RefCell<EditorService>>`)
//! entre as abas — um dono só do vault.

use crate::dialog::{parent_dir, DialogState, DialogSubmit};
use crate::editor::{AutosaveOutcome, EditorView, ReadClickAction};
use crate::graph_layout::{
    folder_list, is_dimmed, label_lines, neighbors_of, node_at, node_radius_screen, short_title,
    suggestions as graph_suggestions, tag_counts, to_screen_rel, GNodeInput, GraphCache,
    GraphUiState, Pos, GRAPH_LIMIT, ZOOM_STEP,
};
use crate::icons::Icon;
use crate::list_nav::{
    ListActivate, ListDismiss, ListDown, ListEnd, ListHome, ListNav, ListNavKey, ListUp,
    LIST_KEY_CONTEXT,
};
use crate::palette::{
    build_rows, count_label, effect_for, empty_message, rows_for_tab, LinkData, NoteRowData,
    PaletteAction, PaletteEffect, PaletteState, PaletteTab, COMMANDS,
};
use crate::panels::{
    one_line_truncate, tag_count_label, task_is_overdue, task_secondary, truncate_heading,
    ConnAction, PanelKind, PanelStatus, PanelsState, TASKS_EMPTY_ALL, TASKS_EMPTY_FILTER,
};
use crate::properties::PropField;
use crate::settings::{FolderField, SettingsTab, SettingsUiState};
use crate::theme::{tsz, Theme, ACCENTS, FONT_SANS};
use crate::tree_drag::{
    drop_validity, DragPhase, DragTarget, DropDecision, DropValidity, TreeDragPayload,
    TreeDragState,
};
use crate::widgets;
use gpui::prelude::*;
use gpui::{
    div, fill, point, px, App, Bounds, Context, CursorStyle, Div, DragMoveEvent, Element,
    ElementId, Entity, FocusHandle, Focusable, Hsla, InteractiveElement, KeyDownEvent, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, PaintQuad, ParentElement, Path as GpuiPath,
    PathBuilder, Pixels, Point, Render, ScrollDelta, ScrollEvent, ScrollHandle,
    StatefulInteractiveElement, TextAlign, TextRun, Window, WrappedLine,
};
use nexus_service::conflict::ResolutionChoice;
use nexus_service::events::ServiceEvent;
use nexus_service::index_service::{TaskDueFilter, TaskPriorityFilter};
use nexus_service::service::{EditorService, ServiceError};
use nexus_service::workspace_service::load_settings;
use nexus_storage::settings::{Settings, ThemeMode, WorkspaceState};
use nexus_storage::vault::{TrashEntry, TreeNode, Vault};
use std::any::Any;
use std::cell::Cell;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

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
    // Fatia 15: journals de recovery de capturas anteriores não vazam para
    // a próxima semente (o vault demo renasce determinístico a cada uso).
    let journals = dir.join(".nexus").join("recovery");
    let _ = std::fs::remove_dir_all(&journals);
    // Fatia 7: as notas demo ganham tarefas com prioridade/prazo/projeto e
    // concluídas para as capturas do painel de Tarefas terem dado real.
    let today = nexus_storage::vault::today_key();
    // Fatia 12: frontmatter editável + link quebrado para as capturas do
    // painel de Conexões completo e do diálogo Link.
    let _ = std::fs::write(
        dir.join("receitas.md"),
        "---\nstatus: ativa\nprojeto: Casa\n---\n# Receitas\n\nBolo de cenoura com cobertura.\n\n#cozinha #doce\n\n## Ingredientes\n\n- [ ] comprar cenoura !p2 #projeto/Casa\n- [ ] pagar boleto vencido !p1 @2020-01-01 #projeto/Casa\n- [x] pré-aquecer o forno\n\nVeja [[viagem]] e [[rascunho]] e [o site](https://example.com).\n\n![foto do bolo](img/bolo.png)\n\n| Item | Preço |\n| --- | --- |\n| Bolo | 25 |\n| Torta | 30 |\n",
    );
    let _ = std::fs::write(
        dir.join("viagem.md"),
        format!(
            "# Viagem\n\nRoteiro para a serra. Veja [[receitas]].\n\n#viagem #cozinha\n\n- [ ] reservar hotel !p1 @{today} #projeto/Viagem\n- [ ] roteiro da serra\n- [x] passagens compradas @2020-01-01\n"
        ),
    );
    let _ = std::fs::write(
        dir.join("trilha.md"),
        "# Trilha\n\nTrilha na serra.\n\n#viagem\n\n- [ ] levar água !p3 @2999-01-01\n",
    );
    // Pasta da demonstração de DnD (alvo válido do --drag-demo); sem tarefas
    // para não mudar as contagens das capturas dos painéis.
    let _ = std::fs::create_dir_all(dir.join("mercado"));
    let _ = std::fs::write(
        dir.join("mercado/lista.md"),
        "# Lista de compras\n\nCafé e açúcar.\n",
    );
    dir
}

/// Vault sintético grande para o grafo (`--graph-large`, fatia 11):
/// 640 notas encadeadas em 6 pastas, com tags por grupo. Passa do
/// `GRAPH_LIMIT` (500) de propósito — a captura e o bench de prepaint
/// exercitam o `truncated=true` do snapshot (§3.2) e o relax limitado.
/// Reescrito a cada abertura, como o vault dos painéis.
pub fn graph_large_vault_dir() -> PathBuf {
    let dir = std::env::temp_dir().join("nexus-gpui-graph-large");
    let _ = std::fs::create_dir_all(&dir);
    for folder in 0..6 {
        let _ = std::fs::create_dir_all(dir.join(format!("pasta{folder}")));
    }
    for i in 0..640 {
        let folder = i % 6;
        let next = (i + 6) % 640;
        let _ = std::fs::write(
            dir.join(format!("pasta{folder}/nota{i:03}.md")),
            format!(
                "# Nota {i:03}\n\nLiga para [[nota{next:03}]] e [[comeco]].\n\n#grupo{} #rede\n",
                i % 5
            ),
        );
    }
    let _ = std::fs::write(
        dir.join("comeco.md"),
        "# Começo\n\nHub inicial do grafo grande.\n\n#grupo0\n",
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
        ServiceError::NoActiveConflict { rel } => {
            format!("Não há conflito pendente para {rel}.")
        }
        ServiceError::SaveQueueClosed { rel } => {
            format!("A fila de gravação não está disponível para {rel}.")
        }
        ServiceError::PendingSaveLost { rel } => {
            format!("A gravação de {rel} não foi concluída.")
        }
    }
}

/// Título de arquivo de um `rel` (nome com extensão), como nas abas.
pub fn rel_file_name(rel: &str) -> String {
    Path::new(rel)
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| rel.to_string())
}

// ------------------------------------------------------------ casca (§2.2)

/// Toast da casca (espelha `app.rs::Toast` do egui: tipo, texto, detalhe).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToastKind {
    Success,
    Error,
    Info,
    Warning,
}

#[derive(Clone, Debug)]
pub struct Toast {
    pub kind: ToastKind,
    pub text: String,
    pub detail: Option<String>,
    pub at: Instant,
}

/// Tempo de vida de um toast (o egui usa 6 s com fade; sem reduced-motion
/// aqui, ele some ao expirar — a limpeza acontece a cada render).
pub const TOAST_TTL: Duration = Duration::from_secs(6);

/// Truncamento pelo meio (`short` do egui): cabeça…cauda legíveis.
pub fn shorten_middle(text: &str, max: usize) -> String {
    let count = text.chars().count();
    if count <= max {
        return text.to_string();
    }
    let keep = max.saturating_sub(1);
    let head = keep - keep / 2;
    let tail = keep - head;
    let start: String = text.chars().take(head).collect();
    let end: String = text.chars().skip(count.saturating_sub(tail)).collect();
    format!("{start}…{end}")
}

/// Destino de um miolo do breadcrumb.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CrumbTarget {
    /// Raiz do vault: expande tudo e mostra a árvore.
    Root,
    /// Pasta intermediária: expande até ela na árvore.
    Dir(String),
    /// Item atual (nota aberta ou pasta selecionada): sem clique.
    Current,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Crumb {
    pub label: String,
    pub target: CrumbTarget,
}

/// Trilha `vault › pasta › … › nota` (espelha `breadcrumb_bar` do egui);
/// sem aba ativa, usa a pasta selecionada.
pub fn breadcrumb_parts(
    vault_name: &str,
    active_rel: Option<&str>,
    selected_dir: &str,
) -> Vec<Crumb> {
    let mut crumbs = vec![Crumb {
        label: shorten_middle(vault_name, 24),
        target: CrumbTarget::Root,
    }];
    let rel = active_rel
        .filter(|r| !r.is_empty())
        .or_else(|| (!selected_dir.is_empty()).then_some(selected_dir));
    if let Some(rel) = rel {
        let parts: Vec<&str> = rel.split('/').filter(|s| !s.is_empty()).collect();
        let mut acc = String::new();
        for (i, part) in parts.iter().enumerate() {
            if !acc.is_empty() {
                acc.push('/');
            }
            acc.push_str(part);
            let last = i + 1 == parts.len();
            let label = if last && active_rel.is_some() {
                shorten_middle(&widgets::note_title(part), 32)
            } else {
                shorten_middle(part, 24)
            };
            crumbs.push(Crumb {
                label,
                target: if last {
                    CrumbTarget::Current
                } else {
                    CrumbTarget::Dir(acc.clone())
                },
            });
        }
    }
    crumbs
}

/// Todos os `rel` de pasta da árvore (para expandir/colapsar em massa).
pub fn collect_dir_rels(nodes: &[TreeNode], out: &mut Vec<String>) {
    for node in nodes {
        if node.is_dir {
            out.push(node.rel.clone());
            collect_dir_rels(&node.children, out);
        }
    }
}

/// Conjunto de colapsados ao restaurar: espelha o egui — o salvo em
/// `expanded` mais as pastas do topo (sempre expandidas) ficam abertos;
/// o resto colapsa.
pub fn collapsed_from_workspace(tree: &[TreeNode], expanded_saved: &[String]) -> HashSet<String> {
    let mut expanded: HashSet<String> = expanded_saved.iter().cloned().collect();
    for node in tree {
        if node.is_dir {
            expanded.insert(node.rel.clone());
        }
    }
    let mut dirs = Vec::new();
    collect_dir_rels(tree, &mut dirs);
    dirs.into_iter()
        .filter(|rel| !expanded.contains(rel))
        .collect()
}

/// Expandidos para salvar: todas as pastas menos as colapsadas, ordenado
/// (formato do `WorkspaceState` do egui).
pub fn expanded_for_save(tree: &[TreeNode], collapsed: &HashSet<String>) -> Vec<String> {
    let mut dirs = Vec::new();
    collect_dir_rels(tree, &mut dirs);
    dirs.retain(|rel| !collapsed.contains(rel));
    dirs.sort();
    dirs
}

/// Monta o `WorkspaceState` a persistir (pura; a escrita é do serviço §3.6).
#[allow(clippy::too_many_arguments)]
pub fn build_workspace_state(
    last_note: Option<String>,
    expanded: Vec<String>,
    favorites: Vec<String>,
    recent_notes: Vec<String>,
    sidebar: &str,
    left_open: bool,
    right_open: bool,
    read_mode: bool,
) -> WorkspaceState {
    WorkspaceState {
        last_note,
        expanded,
        favorites,
        recent_notes,
        sidebar: sidebar.to_string(),
        left_open,
        right_open,
        read_mode,
    }
}

/// Reaponta rels exatos ou sob o prefixo `old/` para `new` (renomear/mover
/// nota ou pasta — mesma regra das abas do egui).
pub fn retarget_rels(rels: &[String], old: &str, new: &str) -> Vec<String> {
    let prefix = format!("{old}/");
    rels.iter()
        .map(|rel| {
            if rel == old {
                new.to_string()
            } else if let Some(rest) = rel.strip_prefix(&prefix) {
                format!("{new}/{rest}")
            } else {
                rel.clone()
            }
        })
        .collect()
}

/// Plano de remoção de abas (lixeira): sobreviventes na ordem e o novo
/// índice ativo (espelha `active_after_removal` do egui).
pub fn removal_plan(
    rels: &[String],
    active: Option<usize>,
    removed: &str,
) -> (Vec<String>, Option<usize>) {
    let prefix = format!("{removed}/");
    let hit = |rel: &str| rel == removed || rel.starts_with(&prefix);
    let active_rel = active.and_then(|i| rels.get(i)).cloned();
    let survivors: Vec<String> = rels.iter().filter(|rel| !hit(rel)).cloned().collect();
    if survivors.is_empty() {
        return (survivors, None);
    }
    let survived = active_rel
        .as_deref()
        .and_then(|rel| survivors.iter().position(|r| r == rel));
    let next = survived.or_else(|| Some(active.unwrap_or(0).min(survivors.len() - 1)));
    (survivors, next)
}

/// Consome (na ordem) o primeiro remapeamento pendente que termina no
/// `new_rel` do evento — o `VaultChanged` só carrega o caminho novo, então
/// quem chamou o serviço registra o antigo→novo aqui (ver `handle_vault_changed`).
pub fn take_remap(remaps: &mut Vec<(String, String)>, new_rel: &str) -> Option<String> {
    let pos = remaps.iter().position(|(_, new)| new == new_rel)?;
    Some(remaps.remove(pos).0)
}

/// Recentes do Welcome sem um vault (esquecer): pura, sobre os caminhos.
pub fn forget_recent_path(recents: &[String], root: &Path) -> Vec<String> {
    let key = root.to_string_lossy().to_string();
    recents.iter().filter(|r| **r != key).cloned().collect()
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
    // Vault de demonstração (temporário) não toca recentes nem restaura
    // workspace — mesma regra do `demo_vault` do egui.
    let canonical = root.canonicalize().unwrap_or_else(|_| root.clone());
    let demo_vault = [
        demo_vault_dir(),
        panels_demo_vault_dir(),
        graph_large_vault_dir(),
    ]
    .iter()
    .any(|dir| dir.canonicalize().map(|c| c == canonical).unwrap_or(false));
    let vault = Vault::open(root)?;
    Ok((
        WorkspaceView::from_vault(vault, theme, metrics_enabled, demo_vault),
        pending,
    ))
}

/// Cria um vault novo (`parent`/`name`) pelo contrato §3.3 do serviço e
/// devolve a pasta criada, já semeada. `create_vault` não usa o vault do
/// serviço (só pasta + sementes), então a chamada usa uma instância
/// descartável sobre o vault de demonstração — nenhum estado real é
/// tocado antes de abrir a pasta criada. Nome com separador ou pai
/// inexistente viram erro tipado para a tela, nunca crash.
pub fn create_vault_at(parent: &Path, name: &str) -> Result<PathBuf, String> {
    let clean = name.trim();
    if clean.is_empty()
        || clean.contains('/')
        || clean.contains('\\')
        || clean == "."
        || clean == ".."
    {
        return Err(service_error_message(&ServiceError::InvalidName {
            name: name.to_string(),
        }));
    }
    if !parent.is_dir() {
        return Err(format!("pasta pai não encontrada: {}", parent.display()));
    }
    let demo = Vault::open(demo_vault_dir())?;
    let service = EditorService::new(demo);
    service
        .create_vault(parent, clean)
        .map_err(|err| service_error_message(&err))
}

struct Tab {
    rel: String,
    title: String,
    view: Entity<EditorView>,
    confirm_close: bool,
}

gpui::actions!(nexus_shell_history, [HistoryBack, HistoryForward]);

/// Alt+←/Alt+→ do histórico de abas (§2.5/§2.13, como no egui). Sem contexto
/// de tecla: funcionam com o foco no editor ou na casca.
pub fn history_key_bindings() -> Vec<gpui::KeyBinding> {
    vec![
        gpui::KeyBinding::new("alt-left", HistoryBack, None),
        gpui::KeyBinding::new("alt-right", HistoryForward, None),
    ]
}

gpui::actions!(
    nexus_shell_palette,
    [OpenPalette, GoHomeAction, OpenSettings, ToggleGraphAction]
);

/// Contexto da casca (§2.8): fica acima do contexto do editor na pilha de
/// foco da raiz do workspace, então o `ctrl-k` do editor (contexto mais
/// fundo) vence quando o editor está focado — formatação de link, como no
/// egui (`app.rs::handle_shortcuts`: Ctrl+K de link É do editor focado;
/// sem foco, abre a palette). Ctrl+P não tem binding no editor, então abre
/// sempre que nenhum modal bloquear (ver `palette_blocked`).
pub const PALETTE_SHELL_CONTEXT: &str = "NexusGpuiShell";

pub fn palette_key_bindings() -> Vec<gpui::KeyBinding> {
    vec![
        gpui::KeyBinding::new("ctrl-p", OpenPalette, Some(PALETTE_SHELL_CONTEXT)),
        gpui::KeyBinding::new("ctrl-k", OpenPalette, Some(PALETTE_SHELL_CONTEXT)),
        // Ctrl+comma abre/fecha as Settings (§2.10), mesmo contexto de casca.
        gpui::KeyBinding::new("ctrl-,", OpenSettings, Some(PALETTE_SHELL_CONTEXT)),
        // Ctrl+G alterna o grafo (§2.7), mesmo contexto de casca.
        gpui::KeyBinding::new("ctrl-g", ToggleGraphAction, Some(PALETTE_SHELL_CONTEXT)),
    ]
}

/// Histórico voltar/avançar entre abas — espelho de
/// `app.rs::{push_history,go_back,go_forward}` do egui: registra a abertura
/// de nota (não o clique direto na aba), pula repetição seguida, trunca o
/// futuro ao abrir algo novo no meio e guarda no máximo 80 entradas.
/// Máquina pura à parte da vista, como `tree_drag`/`list_nav`.
#[derive(Debug, Default)]
struct TabHistory {
    entries: Vec<String>,
    pos: usize,
}

impl TabHistory {
    fn push(&mut self, rel: &str) {
        if self
            .entries
            .get(self.pos)
            .map(|s| s == rel)
            .unwrap_or(false)
        {
            return;
        }
        self.entries.truncate(self.pos + 1);
        self.entries.push(rel.to_string());
        self.pos = self.entries.len().saturating_sub(1);
        if self.entries.len() > 80 {
            self.entries.remove(0);
            self.pos = self.pos.saturating_sub(1);
        }
    }

    fn can_back(&self) -> bool {
        self.pos > 0
    }

    fn can_forward(&self) -> bool {
        self.pos + 1 < self.entries.len()
    }

    fn back(&mut self) -> Option<String> {
        if self.pos > 0 {
            self.pos -= 1;
            return self.entries.get(self.pos).cloned();
        }
        None
    }

    fn forward(&mut self) -> Option<String> {
        if self.pos + 1 < self.entries.len() {
            self.pos += 1;
            return self.entries.get(self.pos).cloned();
        }
        None
    }

    /// Renomear/mover reaponta também o histórico (mesma regra das abas:
    /// o próprio `rel` e os descendentes sob `rel/`).
    fn retarget(&mut self, old: &str, new: &str) {
        let prefix = format!("{old}/");
        for entry in &mut self.entries {
            if entry == old {
                *entry = new.to_string();
            } else if let Some(rest) = entry.strip_prefix(&prefix) {
                *entry = format!("{new}/{rest}");
            }
        }
    }

    /// Lixeira: entradas do item (e descendentes) saem do histórico, para
    /// voltar/avançar nunca apontar para um `rel` morto.
    fn remove_under(&mut self, rel: &str) {
        let prefix = format!("{rel}/");
        let current = self.entries.get(self.pos).cloned();
        self.entries.retain(|e| e != rel && !e.starts_with(&prefix));
        match current {
            Some(cur) if cur != rel && !cur.starts_with(&prefix) => {
                self.pos = self
                    .entries
                    .iter()
                    .position(|e| *e == cur)
                    .unwrap_or_else(|| self.entries.len().saturating_sub(1));
            }
            _ => {
                self.pos = if self.entries.is_empty() {
                    0
                } else {
                    self.pos.min(self.entries.len() - 1)
                };
            }
        }
    }
}

/// Espelho da tela de Settings a partir do tema APLICADO (fatia 10):
/// modo/acento/escala vêm do `Theme` corrente (a flag `--theme`/env vence
/// a sessão na abertura), o restante é o `Settings` salvo pelo serviço.
/// Sem isso, abrir com `--theme=light` sobre um salvo escuro mostraria o
/// chip errado selecionado.
fn settings_from_applied(base: &Settings, theme: &Theme) -> Settings {
    let mut settings = base.clone();
    settings.theme = if theme.dark {
        ThemeMode::Dark
    } else {
        ThemeMode::Light
    };
    settings.accent = accent_idx_of(theme);
    settings.font_size = theme.font_scale * 15.0;
    settings
}

fn accent_idx_of(theme: &Theme) -> usize {
    let r: gpui::Rgba = theme.accent.into();
    let rgb = ((r.r * 255.0).round() as u32) << 16
        | ((r.g * 255.0).round() as u32) << 8
        | (r.b * 255.0).round() as u32;
    ACCENTS.iter().position(|(_, hex)| *hex == rgb).unwrap_or(0)
}

pub struct WorkspaceView {
    service: Rc<RefCell<EditorService>>,
    theme: Theme,
    vault_name: String,
    /// Raiz canônica do vault (chave do workspace salvo §3.6).
    vault_root: PathBuf,
    /// Vault de demonstração temporário: sem tocar recentes/workspace.
    demo_vault: bool,
    tree: Vec<TreeNode>,
    notes_count: usize,
    collapsed: HashSet<String>,
    /// Sidebar de arquivos visível (rail Arquivos alterna; persiste §3.6).
    left_open: bool,
    /// Pasta selecionada na árvore (breadcrumb sem aba ativa).
    selected_dir: String,
    tabs: Vec<Tab>,
    active: Option<usize>,
    scroll: ScrollHandle,
    metrics_enabled: bool,
    // Casca §2.2 (fatia 5): toasts, restauração de workspace e resolução
    // de abas do `VaultChanged` (§3.3 — o serviço emite, a casca resolve).
    toasts: Vec<Toast>,
    /// Última nota/ler do workspace salvo, para reabrir na entrada.
    restore_last: Option<String>,
    restore_read: bool,
    /// Antigo→novo das operações que ESTA casca chamou no serviço.
    /// O evento `VaultChanged` carrega só o caminho novo (contrato §3.5);
    /// sem este registro, renomear/mover não saberia qual aba reapontar.
    pending_remaps: Vec<(String, String)>,
    /// Transição Building→Ready para o toast "Índice pronto".
    was_building: bool,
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
    // Sidebar de arquivos (§2.3, fatia 6): ListNav da árvore. O teclado mora
    // no div raiz da sidebar (track_focus), como no painel. A busca interna
    // da sidebar saiu na busca única: pesquisar é só pelo modal da navbar.
    sidebar_focus: Option<FocusHandle>,
    tree_nav: ListNav,
    /// DnD da árvore (§2.3): máquina pura em `tree_drag.rs`; o gesto GPUI
    /// (drag nativo) só alimenta `begin`/`hover`/`drop`/`cancel` dela.
    tree_drag: TreeDragState,
    // Diálogo modal (§2.11, fatia 6): estado puro em `dialog.rs`, pintura e
    // listeners aqui. O foco é pedido na abertura (pending) e entregue no
    // próximo render, quando o cartão já está rastreado.
    dialog: Option<DialogState>,
    dialog_focus: Option<FocusHandle>,
    dialog_focus_pending: bool,
    dialog_scroll: ScrollHandle,
    // Menu de contexto da árvore (§2.3, fatia 6): clique direito ou tecla
    // Menu/Shift+F10 com a linha selecionada; ↑↓+Enter pelo ListNav.
    ctx_menu: Option<CtxMenuState>,
    ctx_focus: Option<FocusHandle>,
    ctx_focus_pending: bool,
    /// Histórico voltar/avançar entre abas (§2.5, espelho do egui).
    history: TabHistory,
    // Palette de comandos (§2.8, fatia 9): modelo puro em `palette.rs`; aqui
    // moram a pintura (overlay) e o despacho. O estado vive sempre (a aba
    // sobrevive entre aberturas, como no egui); `palette_open` é a tela.
    palette: PaletteState,
    palette_open: bool,
    palette_focus_pending: bool,
    // Modal de busca (busca única): a única porta de entrada de pesquisa no
    // vault é o botão central da navbar abrindo este modal; query/hits/
    // seleção moram no `panels` (reuso do antigo painel Search).
    search_modal_open: bool,
    search_modal_focus: Option<FocusHandle>,
    search_modal_focus_pending: bool,
    search_modal_scroll: ScrollHandle,
    // Inspetor de arquivos v3: ordenação da árvore, "só favoritos", menu
    // de opções do cabeçalho e o mapa de modificações que alimenta a
    // ordenação por data. Tudo em memória da sessão (sem persistência).
    tree_sort: TreeSort,
    favs_only: bool,
    insp_menu_open: bool,
    insp_menu_focus: Option<FocusHandle>,
    insp_menu_focus_pending: bool,
    mtimes: HashMap<String, SystemTime>,
    // Modal da lixeira (inspetor v3): lista as notas apagadas do vault
    // (serviço `.nexus/trash`); restaurar/excluir agem pelo serviço.
    trash_modal_open: bool,
    trash_focus: Option<FocusHandle>,
    trash_focus_pending: bool,
    trash_scroll: ScrollHandle,
    trash_entries: Vec<TrashEntry>,
    // Settings (§2.10, fatia 10): modelo puro em `settings.rs`; aqui moram a
    // pintura (overlay) e o despacho. `settings_working` é o espelho vivo
    // aplicado pela tela (no vault demo ele anda sem gravar o perfil real,
    // como o toggle de tema da palette); fora da tela, quem manda é a
    // cópia do serviço, ressincronizada a cada abertura.
    settings_ui: SettingsUiState,
    settings_working: Settings,
    settings_open: bool,
    settings_focus: Option<FocusHandle>,
    settings_focus_pending: bool,
    settings_return_focus: Option<FocusHandle>,
    settings_scroll: ScrollHandle,
    // Assistente/chat central (sidebar v2): sem serviço de agente hoje —
    // a view é o estado honesto ("não disponível"), nunca uma conversa
    // fingida. Ocupa o centro no lugar do editor, como grafo/config.
    assistant_open: bool,
    assistant_focus: Option<FocusHandle>,
    assistant_focus_pending: bool,
    // Sementes dev de destino central (`--graph*`/`--assistant`/
    // `--settings`): registradas antes da janela, aplicadas no fim da
    // abertura inicial — abrir a nota pendente fecharia os destinos.
    initial_graph_global: bool,
    initial_graph_panel: bool,
    initial_graph_dev: Option<bool>,
    initial_assistant: bool,
    initial_settings: Option<SettingsTab>,
    // Grafo (§2.7, fatia 11): modelo puro em `graph_layout.rs` (câmera,
    // filtros e cache por assinatura em `Rc<RefCell>` para o elemento do
    // canvas poder aplicar o fit no prepaint, como o layout do editor);
    // aqui moram a pintura, o snapshot do serviço e os gestos de mouse.
    // `graph_open` troca o editor pela tela do grafo sem tocar nas abas.
    graph_open: bool,
    graph: Rc<RefCell<GraphUiState>>,
    graph_cache: GraphCache,
    graph_revision: Option<u64>,
    /// Bounds (x, y, w, h) em coordenadas da janela do último prepaint
    /// do canvas — os gestos de mouse convertem posição de janela para
    /// ponto relativo ao centro por aqui.
    graph_bounds: GraphBounds,
    /// Rótulos dos nós já moldados: (texto, tinta, escuro, escala×10).
    graph_labels: GraphLabelCache,
    graph_focus: Option<FocusHandle>,
    graph_focus_pending: bool,
    graph_drag: Option<GraphDrag>,
    graph_scroll: ScrollHandle,
    // Sessão §3.5 (fatia 15): loop de tick (autosave/journal) iniciado uma
    // vez na abertura do workspace e semente dev `--session=` para as
    // capturas dos banners sobre o vault demo.
    session_tick_started: bool,
    session_demo: Option<SessionDemoKind>,
}

/// Cenário dev dos banners da fatia 15 (`--session=<nome>`), só para
/// captura `--shot` sobre o vault demo dos painéis.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SessionDemoKind {
    Conflict,
    External,
    Recovery,
    SaveError,
}

impl SessionDemoKind {
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "conflict" => Some(Self::Conflict),
            "external" => Some(Self::External),
            "recovery" => Some(Self::Recovery),
            "save-error" => Some(Self::SaveError),
            _ => None,
        }
    }
}

/// Botão de banner de sessão (fatia 15): pill simples no padrão da casca;
/// `primary` é o acento (Restaurar), o resto é ghost com borda.
fn session_banner_button(
    id: String,
    label: &str,
    primary: bool,
    theme: &Theme,
    cx: &mut Context<WorkspaceView>,
    on_click: impl Fn(&mut WorkspaceView, &mut Window, &mut Context<WorkspaceView>) + 'static,
) -> impl gpui::IntoElement {
    let accent = theme.accent;
    let hover = theme.hover;
    div()
        .id(ElementId::Name(id.into()))
        .px(px(10.0))
        .py(px(4.0))
        .rounded(px(6.0))
        .border_1()
        .border_color(theme.border)
        .bg(if primary { theme.accent } else { theme.bg })
        .text_color(if primary { theme.on_accent } else { theme.text })
        .text_size(tsz(theme, 12.0))
        .cursor(CursorStyle::PointingHand)
        .hover(move |this| this.bg(if primary { accent } else { hover }))
        .child(label.to_string())
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, _ev, window, cx| on_click(this, window, cx)),
        )
}

/// Bounds (x, y, w, h) do canvas na janela, guardados no prepaint.
type GraphBounds = Rc<Cell<Option<(f32, f32, f32, f32)>>>;

/// Cache de rótulos moldados do grafo: (texto, tinta, escuro, escala×10).
type GraphLabelCache = Rc<RefCell<HashMap<(String, u8, bool, i32), Arc<WrappedLine>>>>;

/// Arraste de pan do canvas do grafo: começo e último ponto em
/// coordenadas da janela; `moved` separa pan de clique (abrir a nota).
#[derive(Clone, Copy)]
struct GraphDrag {
    start: (f32, f32),
    last: (f32, f32),
    moved: bool,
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

#[derive(Clone)]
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

/// Ordenação do inspetor de arquivos (menu de opções do cabeçalho v3):
/// pastas sempre antes dos arquivos em cada nível (como no protótipo
/// aprovado); dentro do grupo vale o modo escolhido.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum TreeSort {
    #[default]
    NameAsc,
    NameDesc,
    Recent,
    Oldest,
}

/// Ordena a árvore em todos os níveis pelo modo do inspetor. Pura:
/// `mtimes` é o mapa rel→modificado colhido do disco em `refresh_tree`
/// (sem registro vale a época Unix — cai no fim das recentes e no
/// começo das antigas, sem quebrar a árvore).
fn sort_tree_nodes(nodes: &mut [TreeNode], sort: TreeSort, mtimes: &HashMap<String, SystemTime>) {
    let mtime = |rel: &str| mtimes.get(rel).copied().unwrap_or(UNIX_EPOCH);
    nodes.sort_by(|a, b| {
        if a.is_dir != b.is_dir {
            return b.is_dir.cmp(&a.is_dir);
        }
        match sort {
            TreeSort::NameAsc => a
                .name
                .to_lowercase()
                .cmp(&b.name.to_lowercase())
                .then_with(|| a.rel.cmp(&b.rel)),
            TreeSort::NameDesc => b
                .name
                .to_lowercase()
                .cmp(&a.name.to_lowercase())
                .then_with(|| a.rel.cmp(&b.rel)),
            TreeSort::Recent => mtime(&b.rel)
                .cmp(&mtime(&a.rel))
                .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())),
            TreeSort::Oldest => mtime(&a.rel)
                .cmp(&mtime(&b.rel))
                .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())),
        }
    });
    for node in nodes.iter_mut() {
        if node.is_dir {
            sort_tree_nodes(&mut node.children, sort, mtimes);
        }
    }
}

/// rel→modificado de cada item da árvore, lido do disco (a fonte que o
/// índice espelha): é o que alimenta "Mais recentes/antigas" do menu.
fn collect_mtimes(root: &Path, nodes: &[TreeNode], out: &mut HashMap<String, SystemTime>) {
    for node in nodes {
        if let Ok(meta) = std::fs::metadata(root.join(&node.rel)) {
            if let Ok(modified) = meta.modified() {
                out.insert(node.rel.clone(), modified);
            }
        }
        if node.is_dir {
            collect_mtimes(root, &node.children, out);
        }
    }
}

/// "Apagada há …" da lixeira: hoje/ontem/contagem de dias, meses e anos.
/// Pura sobre dois instantes (o teste fixa os dois).
fn trashed_ago_label(trashed_at: Option<SystemTime>, now: SystemTime) -> String {
    let Some(at) = trashed_at else {
        return "apagada recentemente".to_string();
    };
    let secs = now.duration_since(at).map(|d| d.as_secs()).unwrap_or(0);
    let days = secs / 86_400;
    if days == 0 {
        "apagada hoje".to_string()
    } else if days == 1 {
        "apagada ontem".to_string()
    } else if days < 30 {
        format!("apagada há {days} dias")
    } else if days < 365 {
        let months = (days / 30).max(1);
        if months == 1 {
            "apagada há 1 mês".to_string()
        } else {
            format!("apagada há {months} meses")
        }
    } else {
        let years = days / 365;
        if years == 1 {
            "apagada há 1 ano".to_string()
        } else {
            format!("apagada há {years} anos")
        }
    }
}

/// Nome e subtítulo de uma linha da lixeira: o nome sai do caminho de
/// origem quando o índice lateral o conhece (sem a extensão, como na
/// árvore); o subtítulo junta a pasta de origem (se houver) e o tempo.
fn trash_row_texts(entry: &TrashEntry, now: SystemTime) -> (String, String) {
    let origin = entry.original_rel.clone().unwrap_or_default();
    let (folder, file) = match origin.rsplit_once('/') {
        Some((dir, name)) => (dir.to_string(), name.to_string()),
        None => (String::new(), origin.clone()),
    };
    let name = if file.is_empty() {
        entry.trash_name.clone()
    } else {
        file.strip_suffix(".md").unwrap_or(&file).to_string()
    };
    let ago = trashed_ago_label(entry.trashed_at, now);
    let subtitle = if folder.is_empty() {
        ago
    } else {
        format!("{folder} · {ago}")
    };
    (name, subtitle)
}

/// Fantasma que segue o cursor durante o DnD da árvore (§2.3): o GPUI pede
/// uma `View` para renderizar a carga arrastada; aqui é só nome + ícone.
struct TreeDragGhost {
    label: String,
    is_dir: bool,
    theme: Theme,
}

impl Render for TreeDragGhost {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl gpui::IntoElement {
        let icon = if self.is_dir {
            Icon::Folder
        } else {
            Icon::File
        };
        div()
            .flex()
            .items_center()
            .gap(px(6.0))
            .px(px(8.0))
            .py(px(4.0))
            .rounded(px(6.0))
            .border_1()
            .border_color(self.theme.accent)
            .bg(self.theme.accent_soft)
            .text_size(tsz(&self.theme, 12.0))
            .text_color(self.theme.strong)
            .child(icon.element(13.0, self.theme.accent_text))
            .child(self.label.clone())
    }
}

// ---------------------------------------------------------- menu de contexto

/// Item do menu de contexto da árvore (§2.3, espelho do egui).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CtxItem {
    Rename,
    Duplicate,
    Move,
    Favorite,
    Trash,
}

/// O que ativar um item significa — mapeamento puro, testável sem janela.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CtxAction {
    OpenRename,
    Duplicate,
    OpenMove,
    ToggleFavorite,
    OpenTrash,
}

fn action_for(item: CtxItem) -> CtxAction {
    match item {
        CtxItem::Rename => CtxAction::OpenRename,
        CtxItem::Duplicate => CtxAction::Duplicate,
        CtxItem::Move => CtxAction::OpenMove,
        CtxItem::Favorite => CtxAction::ToggleFavorite,
        CtxItem::Trash => CtxAction::OpenTrash,
    }
}

/// Estado do menu aberto sobre um item da árvore.
#[derive(Clone, Debug)]
struct CtxMenuState {
    rel: String,
    is_dir: bool,
    /// Âncora (x, y) em pixels da janela onde o menu abre.
    anchor: (f32, f32),
    nav: ListNav,
}

impl CtxMenuState {
    fn new(rel: &str, is_dir: bool, anchor: (f32, f32)) -> Self {
        Self {
            rel: rel.to_string(),
            is_dir,
            anchor,
            nav: ListNav::new(),
        }
    }

    /// Itens na ordem do egui: primários, separador implícito, lixeira.
    /// Pasta não duplica, não move por este menu e não favorita (egui).
    fn items(&self, is_favorite: bool) -> Vec<(CtxItem, Icon, String)> {
        let mut items = vec![(CtxItem::Rename, Icon::Pencil, "Renomear".to_string())];
        if !self.is_dir {
            items.push((CtxItem::Duplicate, Icon::Copy, "Duplicar".to_string()));
            items.push((CtxItem::Move, Icon::Link, "Mover…".to_string()));
            items.push((
                CtxItem::Favorite,
                Icon::Star,
                if is_favorite {
                    "Remover dos favoritos".to_string()
                } else {
                    "Favoritar".to_string()
                },
            ));
        }
        items.push((
            CtxItem::Trash,
            Icon::Trash,
            "Mover para a lixeira".to_string(),
        ));
        items
    }
}

/// Resultado do despacho núcleo (sem janela) de uma ação da palette: o
/// wrapper com janela executa só a parte que precisa de `Window`/Context
/// ou de outra view (foco, abrir nota/diálogo, propagar tema).
enum PaletteOutcome {
    OpenRel(String),
    OpenDialog(DialogState),
    OpenDaily,
    OpenSearchPanel,
    SaveActive,
    ToggleMode,
    CloseActiveTab,
    ActivateTab(usize),
    /// O núcleo já alternou sidebar ou painel direito; falta persistir.
    PersistOnly,
    /// O núcleo já alternou o tema da casca; falta propagar às abas.
    ApplyThemeToTabs,
    ToggleOutline,
    GoHome,
    /// Abrir a tela de Settings (§2.10, fatia 10) — precisa de janela/foco.
    OpenSettings,
    /// Alternar o grafo (§2.7, fatia 11) — a palette alterna como o Ctrl+G.
    ToggleGraph,
    /// Inserir esqueleto de formatação no cursor da aba ativa (tabela/callout).
    InsertSnippet(&'static str),
    /// Resolvido por inteiro no núcleo (reindexar, pendente honesto, sem aba).
    Handled,
}

impl WorkspaceView {
    fn from_vault(vault: Vault, theme: Theme, metrics_enabled: bool, demo_vault: bool) -> Self {
        let service = EditorService::new(vault);
        Self::from_vault_service(service, theme, metrics_enabled, demo_vault)
    }

    /// Como [`Self::from_vault`], mas com o serviço já construído — os testes
    /// injetam `new_with_settings_path` para nunca tocar o perfil real.
    fn from_vault_service(
        service: EditorService,
        theme: Theme,
        metrics_enabled: bool,
        demo_vault: bool,
    ) -> Self {
        let (vault_name, vault_root, tree, notes_count, note_rels) = {
            let vault = service.vault();
            (
                vault.name.clone(),
                vault.root.clone(),
                vault.tree.clone(),
                vault.notes.len(),
                vault.notes.keys().cloned().collect::<HashSet<String>>(),
            )
        };
        let service = Rc::new(RefCell::new(service));

        // Restaura o workspace salvo (§3.6), como o egui em `open_vault`:
        // expandidos, painéis abertos/ativos, última nota e modo leitura.
        // Vault de demonstração nasce do default, sem ler/gravar nada.
        let ws = if demo_vault {
            WorkspaceState::default()
        } else {
            // Recente na tela inicial (touch_recent + save pelo serviço).
            {
                let mut svc = service.borrow_mut();
                let mut settings = svc.settings().clone();
                settings.touch_recent(&vault_root);
                if let Err(err) = svc.save_settings(&settings) {
                    eprintln!("nexus-gpui: falha ao registrar vault recente: {err:?}");
                }
            }
            service.borrow().workspace_state(&vault_root)
        };
        let collapsed = collapsed_from_workspace(&tree, &ws.expanded);
        let mut mtimes: HashMap<String, SystemTime> = HashMap::new();
        collect_mtimes(&vault_root, &tree, &mut mtimes);
        let restore_last = ws.last_note.filter(|rel| note_rels.contains(rel));
        let mut panels = PanelsState::default();
        panels.open = ws.right_open;
        panels.active = PanelKind::from_key(&ws.sidebar).unwrap_or(PanelKind::Tags);
        // Espelho das Settings para a tela (fatia 10), antes do `service`
        // se mover para o Self: tema/acento/escala vêm do tema APLICADO
        // (precedência flag/env da abertura), o resto do salvo.
        let settings_snapshot = settings_from_applied(&service.borrow().settings().clone(), &theme);

        Self {
            service,
            theme,
            vault_name,
            vault_root,
            demo_vault,
            tree,
            notes_count,
            collapsed,
            left_open: ws.left_open,
            selected_dir: String::new(),
            tabs: Vec::new(),
            active: None,
            scroll: ScrollHandle::default(),
            metrics_enabled,
            toasts: Vec::new(),
            restore_last,
            restore_read: ws.read_mode,
            pending_remaps: Vec::new(),
            was_building: false,
            demo_widgets: false,
            demo_nav: ListNav::new(),
            demo_focus: None,
            demo_unstarred: HashSet::new(),
            demo_status: String::new(),
            demo_scroll: ScrollHandle::default(),
            panels,
            panel_focus: None,
            panel_scroll: ScrollHandle::default(),
            panel_shot_focus: false,
            sidebar_focus: None,
            tree_nav: ListNav::new(),
            tree_drag: TreeDragState::new(),
            dialog: None,
            dialog_focus: None,
            dialog_focus_pending: false,
            dialog_scroll: ScrollHandle::default(),
            ctx_menu: None,
            ctx_focus: None,
            ctx_focus_pending: false,
            history: TabHistory::default(),
            palette: PaletteState::new(),
            palette_open: false,
            palette_focus_pending: false,
            search_modal_open: false,
            search_modal_focus: None,
            search_modal_focus_pending: false,
            search_modal_scroll: ScrollHandle::default(),
            tree_sort: TreeSort::NameAsc,
            favs_only: false,
            insp_menu_open: false,
            insp_menu_focus: None,
            insp_menu_focus_pending: false,
            mtimes,
            trash_modal_open: false,
            trash_focus: None,
            trash_focus_pending: false,
            trash_scroll: ScrollHandle::default(),
            trash_entries: Vec::new(),
            settings_ui: SettingsUiState::new(&settings_snapshot),
            settings_working: settings_snapshot,
            settings_open: false,
            settings_focus: None,
            settings_focus_pending: false,
            settings_return_focus: None,
            settings_scroll: ScrollHandle::default(),
            assistant_open: false,
            assistant_focus: None,
            assistant_focus_pending: false,
            initial_graph_global: false,
            initial_graph_panel: false,
            initial_graph_dev: None,
            initial_assistant: false,
            initial_settings: None,
            graph_open: false,
            graph: Rc::new(RefCell::new(GraphUiState::default())),
            graph_cache: GraphCache::default(),
            graph_revision: None,
            graph_bounds: Rc::new(Cell::new(None)),
            graph_labels: Rc::new(RefCell::new(HashMap::new())),
            graph_focus: None,
            graph_focus_pending: false,
            graph_drag: None,
            graph_scroll: ScrollHandle::default(),
            session_tick_started: false,
            session_demo: None,
        }
    }

    pub fn vault_name(&self) -> &str {
        &self.vault_name
    }

    /// Última nota do workspace salvo (§3.6), se ainda existir no vault.
    pub fn restore_last_note(&self) -> Option<&str> {
        self.restore_last.as_deref()
    }

    pub fn restore_read_mode(&self) -> bool {
        self.restore_read
    }

    /// Toast da casca (§2.2): empilha no máximo 3, descarta expirados.
    pub fn push_toast(&mut self, kind: ToastKind, text: impl Into<String>, detail: Option<String>) {
        let now = Instant::now();
        self.toasts.retain(|t| now.duration_since(t.at) < TOAST_TTL);
        while self.toasts.len() >= 3 {
            self.toasts.remove(0);
        }
        self.toasts.push(Toast {
            kind,
            text: text.into(),
            detail,
            at: now,
        });
    }

    fn prune_toasts(&mut self) {
        let now = Instant::now();
        self.toasts.retain(|t| now.duration_since(t.at) < TOAST_TTL);
    }

    /// Persiste o workspace (§3.6) — só quando algo mudou, para não
    /// reescrever `settings.json` a cada gesto (como o `remember_workspace`
    /// do egui). Favoritos/recentes vêm do serviço, nunca duplicados aqui.
    fn persist_workspace(&self, cx: &Context<Self>) {
        if self.demo_vault {
            return;
        }
        let current = self.service.borrow().workspace_state(&self.vault_root);
        let built = build_workspace_state(
            self.active_tab().map(|t| t.rel.clone()),
            expanded_for_save(&self.tree, &self.collapsed),
            current.favorites.clone(),
            current.recent_notes.clone(),
            self.panels.active.key(),
            self.left_open,
            self.panels.open,
            self.active_is_read(cx),
        );
        if built == current {
            return;
        }
        if let Err(err) = self
            .service
            .borrow_mut()
            .remember_workspace(&self.vault_root.clone(), &built)
        {
            eprintln!("nexus-gpui: falha ao salvar workspace: {err:?}");
        }
    }

    /// Expande a árvore até `dir` (breadcrumb §2.2): abre a pasta e os
    /// ancestrais, seleciona e garante a sidebar visível.
    fn expand_to_dir(&mut self, dir: &str, cx: &mut Context<Self>) {
        let mut acc = String::new();
        for part in dir.split('/').filter(|s| !s.is_empty()) {
            if !acc.is_empty() {
                acc.push('/');
            }
            acc.push_str(part);
            self.collapsed.remove(&acc);
        }
        self.selected_dir = dir.to_string();
        self.left_open = true;
        self.persist_workspace(cx);
        cx.notify();
    }

    /// Raiz do breadcrumb: expande tudo e seleciona a raiz.
    fn expand_all(&mut self, cx: &mut Context<Self>) {
        self.collapsed.clear();
        self.selected_dir.clear();
        self.left_open = true;
        self.persist_workspace(cx);
        cx.notify();
    }

    // ------------------------------------------ operações do serviço (§3.3)
    //
    // Quem chama o serviço registra aqui o antigo→novo ANTES do evento
    // chegar: o `VaultChanged` carrega só o caminho novo (§3.5/G6), e é
    // esse registro que permite reapontar as abas na drenagem do evento.
    // Os diálogos §2.11 (fatia seguinte) chamam estes wrappers.

    #[allow(dead_code)] // consumido pelos diálogos da fatia seguinte (§2.11)
    pub fn service_rename(&mut self, rel: &str, new_name: &str) -> Result<String, String> {
        let new_rel = self
            .service
            .borrow_mut()
            .rename_item(rel, new_name)
            .map_err(|err| service_error_message(&err))?;
        if new_rel != rel {
            self.pending_remaps.push((rel.to_string(), new_rel.clone()));
        }
        Ok(new_rel)
    }

    #[allow(dead_code)] // consumido pelos diálogos da fatia seguinte (§2.11)
    pub fn service_move(&mut self, rel: &str, destination: &str) -> Result<String, String> {
        let new_rel = self
            .service
            .borrow_mut()
            .move_item(rel, destination)
            .map_err(|err| service_error_message(&err))?;
        if new_rel != rel {
            self.pending_remaps.push((rel.to_string(), new_rel.clone()));
        }
        Ok(new_rel)
    }

    /// Soltura do DnD da árvore (§2.3): a máquina decide (`tree_drag.rs`) e
    /// destino válido vira `service_move` — o MESMO caminho do diálogo de
    /// mover da fatia 6 (remap registrado, `VaultChanged` reaponta as abas
    /// na drenagem seguinte). Erro do serviço vira toast; inválido/cancelado
    /// não chama o serviço. O destino aparece expandido na árvore.
    fn apply_tree_drop(
        &mut self,
        payload: &TreeDragPayload,
        destination: &str,
        dest_is_dir: bool,
        cx: &mut Context<Self>,
    ) {
        // A origem autoritativa é a carga do GPUI: `begin` é idempotente no
        // meio do gesto e não ressuscita um arraste cancelado (Esc).
        self.tree_drag.begin(payload.clone());
        let target = DragTarget {
            rel: destination.to_string(),
            is_dir: dest_is_dir,
        };
        if let DropDecision::Move { rel, destination } = self.tree_drag.drop(&target) {
            match self.service_move(&rel, &destination) {
                Ok(new_rel) => {
                    if !destination.is_empty() {
                        self.collapsed.remove(&destination);
                    }
                    if new_rel != rel {
                        self.persist_workspace(cx);
                    }
                }
                Err(message) => {
                    self.push_toast(ToastKind::Error, "Não consegui mover", Some(message));
                }
            }
        }
        cx.notify();
    }

    #[allow(dead_code)] // consumido pelos diálogos da fatia seguinte (§2.11)
    pub fn service_trash(&mut self, rel: &str) -> Result<(), String> {
        self.service
            .borrow_mut()
            .trash_item(rel)
            .map_err(|err| service_error_message(&err))
    }

    /// Resolve um `VaultChanged` drenado: reaponta abas no renomear/mover
    /// (remapeamento registrado), fecha abas na lixeira e só atualiza a
    /// árvore em criar/duplicar/restaurar/daily. Nenhuma aba fica com
    /// `rel` morto depois daqui.
    fn handle_vault_changed(&mut self, rel: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.refresh_tree();

        if let Some(old) = take_remap(&mut self.pending_remaps, rel) {
            let rels: Vec<String> = self.tabs.iter().map(|t| t.rel.clone()).collect();
            let new_rels = retarget_rels(&rels, &old, rel);
            for (tab, new_rel) in self.tabs.iter_mut().zip(new_rels.iter()) {
                if tab.rel != *new_rel {
                    tab.rel = new_rel.clone();
                    tab.title = rel_file_name(new_rel);
                    let view = tab.view.clone();
                    let target = new_rel.clone();
                    let title = tab.title.clone();
                    view.update(cx, |v, cx| v.retarget(&target, &title, cx));
                }
            }
            self.history.retarget(&old, rel);
            self.panels.invalidate();
            self.push_toast(
                ToastKind::Info,
                "Item renomeado ou movido",
                Some(rel.to_string()),
            );
            self.persist_workspace(cx);
            cx.notify();
            return;
        }

        let still_exists = self
            .service
            .borrow()
            .vault()
            .absolute(rel)
            .map(|path| path.exists())
            .unwrap_or(false);
        if still_exists {
            // Criação/duplicação/restauração/daily: abas intactas.
            self.panels.invalidate();
            return;
        }

        // Rel não existe mais (lixeira §3.3): fecha as abas dele e dos
        // descendentes, como o egui em `trash_item`.
        let rels: Vec<String> = self.tabs.iter().map(|t| t.rel.clone()).collect();
        let (survivors, new_active) = removal_plan(&rels, self.active, rel);
        self.history.remove_under(rel);
        if survivors.len() != rels.len() {
            self.tabs.retain(|tab| survivors.contains(&tab.rel));
            self.active = new_active;
            self.focus_active(window, cx);
        }
        self.panels.invalidate();
        self.push_toast(
            ToastKind::Success,
            "Movido para a lixeira do vault",
            Some(format!("{rel} (recuperável em .nexus/trash)")),
        );
        self.persist_workspace(cx);
        cx.notify();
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
            // Clicar numa aba de nota volta ao editor (sidebar v2):
            // grafo/config/assistente fecham sem tocar nas abas.
            if self.center_open() {
                self.close_center_dests();
            }
            self.focus_active(window, cx);
            self.persist_workspace(cx);
            cx.notify();
        }
    }

    /// Voltar/avançar do histórico (§2.5): aba existente ativa sem
    /// registrar; aba fechada reabre registrando — o guarda de repetição
    /// do `push` faz esse ramo ser no-op no histórico, como no egui.
    fn go_history_back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(rel) = self.history.back() {
            let existed = self.tabs.iter().any(|t| t.rel == rel);
            self.open_rel_record(&rel, window, cx, !existed);
            cx.notify();
        }
    }

    fn go_history_forward(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(rel) = self.history.forward() {
            let existed = self.tabs.iter().any(|t| t.rel == rel);
            self.open_rel_record(&rel, window, cx, !existed);
            cx.notify();
        }
    }

    fn on_history_back(&mut self, _: &HistoryBack, window: &mut Window, cx: &mut Context<Self>) {
        self.go_history_back(window, cx);
    }

    fn on_history_forward(
        &mut self,
        _: &HistoryForward,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.go_history_forward(window, cx);
    }

    pub fn open_rel(&mut self, rel: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.open_rel_record(rel, window, cx, true);
    }

    /// Abrir nota com ou sem registro no histórico de abas (o egui separa
    /// `open_note` de `open_note_no_history`; voltar/avançar usa a segunda
    /// quando a aba ainda existe — e a primeira, com o guarda de repetição
    /// do `push_history`, quando precisa reabrir aba fechada).
    fn open_rel_record(
        &mut self,
        rel: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
        record: bool,
    ) {
        if let Some(i) = self.tabs.iter().position(|t| t.rel == rel) {
            self.activate_tab(i, window, cx);
            // Recovery na (re)abertura (§3.5): journal não obsoleto vira
            // banner na aba, sem aplicar nada sozinho.
            let existing = self.tabs[i].view.clone();
            existing.update(cx, |v, _cx| v.check_recovery_now());
            if record {
                self.history.push(rel);
            }
            self.push_recent(rel);
            return;
        }
        let note = match self.service.borrow().open_note(rel) {
            Ok(n) => n,
            Err(e) => {
                eprintln!("nexus-gpui: não consegui abrir {rel}: {e:?}");
                return;
            }
        };
        let title = rel_file_name(rel);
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
        // Fonte de leitura corrente (Settings, fatia 10) já na abertura.
        let reading = self.settings_working.reading_size;
        view.update(cx, |editor, cx| editor.set_reading_size(reading, cx));
        // Recovery (§3.5): journal desta nota montado como banner já na
        // abertura — `RecoveryAvailable` do serviço cobre o resto.
        view.update(cx, |editor, _cx| editor.check_recovery_now());
        self.tabs.push(Tab {
            rel: rel.to_string(),
            title,
            view,
            confirm_close: false,
        });
        self.active = Some(self.tabs.len() - 1);
        if self.center_open() {
            self.close_center_dests();
        }
        if record {
            self.history.push(rel);
        }
        self.push_recent(rel);
        self.focus_active(window, cx);
        self.persist_workspace(cx);
        cx.notify();
    }

    /// Registra a abertura nos recentes do serviço (§3.6; demo não persiste).
    fn push_recent(&mut self, rel: &str) {
        if self.demo_vault {
            return;
        }
        self.service.borrow_mut().push_recent(rel);
        self.panels.invalidate();
    }

    fn close_tab(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) {
        if i >= self.tabs.len() {
            return;
        }
        // Fechar aba suja exige segundo clique (proteção mínima do spike).
        // Confirmado, o fechamento SALVA o pendente (flush da fatia 15,
        // como o `close_tab` do egui que enfileira o sujo): erro de
        // gravação mantém a aba aberta com o banner dela, sem remover.
        if self.tabs[i].view.read(cx).is_dirty() && !self.tabs[i].confirm_close {
            self.tabs[i].confirm_close = true;
            cx.notify();
            return;
        }
        let closing = self.tabs[i].view.clone();
        let closing_rel = self.tabs[i].rel.clone();
        if let Err(message) = closing.update(cx, |v, _cx| v.flush_before_close()) {
            self.tabs[i].confirm_close = false;
            self.push_toast(
                ToastKind::Error,
                "Não fechei a aba — a gravação falhou",
                Some(format!("{closing_rel}: {message}")),
            );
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
        self.persist_workspace(cx);
        cx.notify();
    }

    fn toggle_dir(&mut self, rel: &str, cx: &mut Context<Self>) {
        if !self.collapsed.remove(rel) {
            self.collapsed.insert(rel.to_string());
        }
        self.selected_dir = rel.to_string();
        self.persist_workspace(cx);
        cx.notify();
    }

    /// Linhas visíveis da árvore (sem filtro: a busca mora no modal).
    /// A ordenação do inspetor v3 (menu de opções) é aplicada aqui, sobre
    /// uma cópia ordenada — a árvore do serviço fica intocada; com
    /// "só favoritos" ligado, arquivos não favoritos somem da lista
    /// (pastas ficam, como no protótipo).
    fn filtered_tree_rows(&self) -> Vec<TreeRow> {
        let mut sorted = self.tree.clone();
        sort_tree_nodes(&mut sorted, self.tree_sort, &self.mtimes);
        let mut rows = Vec::new();
        flatten_tree(&sorted, &self.collapsed, 0, &mut rows);
        if self.favs_only {
            rows.retain(|row| row.is_dir || self.is_favorite_rel(&row.rel));
        }
        rows
    }

    fn ensure_sidebar_focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.sidebar_focus.is_none() {
            self.sidebar_focus = Some(cx.focus_handle());
        }
        let fh = self.sidebar_focus.clone().unwrap();
        window.focus(&fh, cx);
    }

    fn activate_tree_row(&mut self, row: &TreeRow, window: &mut Window, cx: &mut Context<Self>) {
        if row.is_dir {
            self.toggle_dir(&row.rel.clone(), cx);
        } else {
            self.open_rel(&row.rel.clone(), window, cx);
        }
    }

    /// Teclado da sidebar (§2.3): no modo busca, as setas movem a seleção
    /// da árvore e Enter ativa a linha (mesma divisão do painel Search);
    /// no modo árvore, ↑↓/Home/End navegam, Enter/Espaço ativam, ←/→
    /// recolhem/expandem pasta e Esc devolve o foco ao editor.
    fn on_sidebar_key(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = ev.keystroke.key.as_str();
        // Esc cancela o DnD em curso antes de qualquer outro papel da tecla
        // (limpar busca/fechar): para o gesto do GPUI e marca a máquina —
        // soltar o mouse depois não move nada.
        if key == "escape" && self.tree_drag.phase() == DragPhase::Dragging {
            self.tree_drag.cancel();
            cx.stop_active_drag(window);
            cx.notify();
            return;
        }
        if key == "escape" && self.insp_menu_open {
            self.close_insp_menu(window, cx);
            return;
        }
        let rows = self.filtered_tree_rows();
        let n = rows.len();
        match key {
            "up" => {
                self.tree_nav.handle_key(n, ListNavKey::Up, true);
                cx.notify();
            }
            "down" => {
                self.tree_nav.handle_key(n, ListNavKey::Down, true);
                cx.notify();
            }
            "home" => {
                self.tree_nav.handle_key(n, ListNavKey::Home, true);
                cx.notify();
            }
            "end" => {
                self.tree_nav.handle_key(n, ListNavKey::End, true);
                cx.notify();
            }
            "enter" | "space" => {
                if let Some(row) = rows.get(self.tree_nav.selected()).cloned() {
                    self.activate_tree_row(&row, window, cx);
                }
            }
            "left" | "right" => {
                if let Some(row) = rows.get(self.tree_nav.selected()).cloned() {
                    if row.is_dir {
                        if key == "left" {
                            self.collapsed.insert(row.rel.clone());
                        } else {
                            self.collapsed.remove(&row.rel);
                        }
                        self.selected_dir = row.rel.clone();
                        self.persist_workspace(cx);
                        cx.notify();
                    }
                }
            }
            "menu" | "f10" if key == "menu" || ev.keystroke.modifiers.shift => {
                if let Some(row) = rows.get(self.tree_nav.selected()).cloned() {
                    let anchor = (16.0, 150.0 + self.tree_nav.selected() as f32 * 24.0);
                    self.open_ctx_menu(&row.rel, row.is_dir, anchor, cx);
                }
            }
            "delete" => {
                if let Some(row) = rows.get(self.tree_nav.selected()).cloned() {
                    self.open_dialog(DialogState::trash(&row.rel, row.is_dir), cx);
                }
            }
            "f2" => {
                if let Some(row) = rows.get(self.tree_nav.selected()).cloned() {
                    self.open_dialog(DialogState::rename(&row.rel, row.is_dir), cx);
                }
            }
            "escape" => self.focus_active(window, cx),
            _ => {}
        }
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
        self.persist_workspace(cx);
        cx.notify();
    }

    /// Abre um painel (rail/top bar §2.2): ativa, mostra e foca.
    fn show_panel_kind(&mut self, kind: PanelKind, window: &mut Window, cx: &mut Context<Self>) {
        self.panels.active = kind;
        self.panels.open = true;
        self.focus_panel(window, cx);
        self.persist_workspace(cx);
        cx.notify();
    }

    /// Rail §2.2: clicar no painel já ativo fecha; senão, mostra o painel.
    fn toggle_panel_kind(&mut self, kind: PanelKind, window: &mut Window, cx: &mut Context<Self>) {
        if self.panels.open && self.panels.active == kind {
            self.panels.open = false;
            self.focus_active(window, cx);
            self.persist_workspace(cx);
            cx.notify();
        } else {
            self.show_panel_kind(kind, window, cx);
        }
    }

    /// Rail §2.2: alterna a sidebar de arquivos (persistido §3.6).
    fn on_rail_files(
        &mut self,
        _ev: &MouseDownEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.left_open = !self.left_open;
        self.persist_workspace(cx);
        cx.notify();
    }

    // ---------- diálogos (§2.11) e ações rápidas da sidebar (§2.3)

    /// Pasta-mãe de nota/pasta nova: a selecionada na árvore, se ainda existir.
    fn new_item_parent(&self) -> String {
        if self.selected_dir.is_empty() {
            return String::new();
        }
        let mut dirs = Vec::new();
        collect_dir_rels(&self.tree, &mut dirs);
        if dirs.contains(&self.selected_dir) {
            self.selected_dir.clone()
        } else {
            String::new()
        }
    }

    fn open_dialog(&mut self, dialog: DialogState, cx: &mut Context<Self>) {
        self.dialog = Some(dialog);
        self.dialog_focus_pending = true;
        cx.notify();
    }

    fn on_new_note_action(
        &mut self,
        _ev: &MouseDownEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let parent = self.new_item_parent();
        let templates = self.service.borrow().templates();
        self.open_dialog(DialogState::new_note(&parent, templates), cx);
    }

    fn on_new_folder_action(
        &mut self,
        _ev: &MouseDownEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let parent = self.new_item_parent();
        self.open_dialog(DialogState::new_folder(&parent), cx);
    }

    /// Abertura dev para captura (`--dialog=<kind>`, cfg. de `--shot`):
    /// diálogo sobre a nota de demonstração dos painéis.
    pub fn set_initial_dialog(&mut self, kind: &str) {
        let mut dirs = Vec::new();
        collect_dir_rels(&self.tree, &mut dirs);
        let dialog = match kind {
            "new-note" => {
                let templates = self.service.borrow().templates();
                DialogState::new_note("", templates)
            }
            "new-folder" => DialogState::new_folder(""),
            "rename" => DialogState::rename("receitas.md", false),
            "trash" => DialogState::trash("receitas.md", false),
            "move" => DialogState::move_("receitas.md", false, dirs),
            // Fatia 12: diálogo Link sobre link quebrado real da demo.
            "link" => DialogState::link("rascunho", "receitas.md"),
            _ => return,
        };
        self.dialog = Some(dialog);
        self.dialog_focus_pending = true;
    }

    pub fn service_create_note(
        &mut self,
        parent: &str,
        name: &str,
        template: Option<&str>,
    ) -> Result<String, String> {
        self.service
            .borrow_mut()
            .create_note(parent, name, template)
            .map_err(|err| service_error_message(&err))
    }

    /// Cria a nota de um link quebrado pelo serviço (§3.3
    /// `create_link_note`): a nota nasce ao lado da origem e a colisão de
    /// nome é do serviço. Erro tipado vira a mensagem honesta da tela.
    pub fn service_create_link_note(&mut self, target: &str, from: &str) -> Result<String, String> {
        self.service
            .borrow_mut()
            .create_link_note(target, from)
            .map_err(|err| service_error_message(&err))
    }

    pub fn service_create_folder(&mut self, parent: &str, name: &str) -> Result<String, String> {
        self.service
            .borrow_mut()
            .create_folder(parent, name)
            .map_err(|err| service_error_message(&err))
    }

    /// Executa o plano confirmado pelo serviço (§3.3), atualiza árvore e
    /// avisa com toast (textos do egui). `Ok(Some(rel))` só na criação de
    /// nota — a casca abre a nota logo depois, como o egui.
    fn execute_plan(&mut self, plan: &DialogSubmit) -> Result<Option<String>, String> {
        match plan {
            DialogSubmit::CreateNote {
                parent,
                name,
                template,
            } => {
                let rel = self.service_create_note(parent, name, template.as_deref())?;
                if !parent.is_empty() {
                    self.collapsed.remove(parent);
                }
                self.refresh_tree();
                self.push_toast(ToastKind::Success, "Nota criada", Some(rel.clone()));
                Ok(Some(rel))
            }
            DialogSubmit::CreateFolder { parent, name } => {
                let rel = self.service_create_folder(parent, name)?;
                if !parent.is_empty() {
                    self.collapsed.remove(parent);
                }
                self.collapsed.remove(&rel);
                self.selected_dir = rel.clone();
                self.refresh_tree();
                self.push_toast(ToastKind::Success, "Pasta criada", Some(rel));
                Ok(None)
            }
            DialogSubmit::Rename { rel, name } => {
                let new_rel = self.service_rename(rel, name)?;
                self.refresh_tree();
                self.push_toast(ToastKind::Success, "Renomeado", Some(new_rel));
                Ok(None)
            }
            DialogSubmit::Trash { rel } => {
                self.service_trash(rel)?;
                self.refresh_tree();
                // O toast "lixeira" vem do VaultChanged na drenagem seguinte.
                Ok(None)
            }
            DialogSubmit::Move { rel, destination } => {
                let new_rel = self.service_move(rel, destination)?;
                if !destination.is_empty() {
                    self.collapsed.remove(destination);
                }
                self.refresh_tree();
                self.push_toast(ToastKind::Success, "Item movido", Some(new_rel));
                Ok(None)
            }
            // Link quebrado (fatia 12): cria ao lado da origem pelo serviço
            // e devolve o rel — o `submit_dialog` abre a nota criada, como
            // na criação comum. Conexões/grafo se atualizam pelos eventos
            // do serviço (`VaultChanged` + revisão do índice).
            DialogSubmit::CreateLink { target, from } => {
                let rel = self.service_create_link_note(target, from)?;
                let parent = parent_dir(from);
                if !parent.is_empty() {
                    self.collapsed.remove(&parent);
                }
                self.refresh_tree();
                self.panels.invalidate();
                self.push_toast(ToastKind::Success, "Nota criada", Some(rel.clone()));
                Ok(Some(rel))
            }
        }
    }

    /// Confirmar (núcleo sem janela, testável): valida, executa pelo
    /// serviço e fecha; em erro, o diálogo fica aberto com o erro na tela.
    /// Cancelar nunca chega aqui — nada acontece sem este gesto.
    fn confirm_dialog(&mut self) -> Result<Option<String>, String> {
        let Some(dialog) = self.dialog.clone() else {
            return Ok(None);
        };
        let Some(plan) = dialog.plan() else {
            let message = dialog
                .validation_error()
                .unwrap_or_else(|| "Verifique o diálogo".to_string());
            if let Some(current) = &mut self.dialog {
                current.error = Some(message.clone());
            }
            return Err(message);
        };
        match self.execute_plan(&plan) {
            Ok(created) => {
                self.dialog = None;
                Ok(created)
            }
            Err(message) => {
                if let Some(current) = &mut self.dialog {
                    current.error = Some(message.clone());
                }
                Err(message)
            }
        }
    }

    fn submit_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.confirm_dialog() {
            Ok(created) => {
                self.persist_workspace(cx);
                if let Some(rel) = created {
                    self.open_rel(&rel, window, cx);
                } else {
                    cx.notify();
                }
            }
            Err(_) => cx.notify(),
        }
    }

    fn cancel_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.dialog = None;
        self.focus_active(window, cx);
        cx.notify();
    }

    fn on_dialog_confirm(
        &mut self,
        _ev: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.submit_dialog(window, cx);
    }

    fn on_dialog_cancel(
        &mut self,
        _ev: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.cancel_dialog(window, cx);
    }

    fn on_dialog_key(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.dialog.is_none() {
            return;
        }
        match ev.keystroke.key.as_str() {
            "escape" => self.cancel_dialog(window, cx),
            "enter" => self.submit_dialog(window, cx),
            _ => {
                if let Some(dialog) = &mut self.dialog {
                    apply_text_key(&mut dialog.value, &mut dialog.cursor, ev);
                    dialog.error = None;
                }
                cx.notify();
            }
        }
    }

    fn set_dialog_template(&mut self, template: Option<String>, cx: &mut Context<Self>) {
        if let Some(dialog) = &mut self.dialog {
            dialog.template = template;
        }
        cx.notify();
    }

    fn set_dialog_destination(&mut self, destination: String, cx: &mut Context<Self>) {
        if let Some(dialog) = &mut self.dialog {
            dialog.destination = destination;
            dialog.error = None;
        }
        cx.notify();
    }

    // ---------- palette de comandos (§2.8, fatia 9)
    //
    // Modelo puro em `palette.rs`; aqui moram pintura (overlay) e despacho.
    // Abertura: Ctrl+P sempre, Ctrl+K só sem foco no editor (binding do
    // editor vence pela profundidade do contexto — ver PALETTE_SHELL_CONTEXT).
    // Com a palette aberta, ela tem o foco e os atalhos globais não disparam
    // (o caminho de foco não passa pelo editor nem pela raiz do workspace);
    // o teclado dela é o `on_palette_key` abaixo. Diálogo/palette/menu
    // abertos bloqueiam a abertura, como o `shortcuts_blocked` do egui.

    /// Algum modal já dono do teclado? (o `shortcuts_blocked` do egui,
    /// sem browser/settings, que o GPUI ainda não tem).
    fn palette_blocked(&self) -> bool {
        self.dialog.is_some()
            || self.palette_open
            || self.ctx_menu.is_some()
            || self.settings_open
            || self.search_modal_open
    }

    fn on_open_palette(&mut self, _: &OpenPalette, window: &mut Window, cx: &mut Context<Self>) {
        // Quem tinha o foco volta a tê-lo no fechamento (editor com a
        // seleção intacta, painel, sidebar) — capturado antes de trocar.
        let return_focus = window.focused(cx);
        if self.try_open_palette(return_focus) {
            cx.notify();
        }
    }

    /// Núcleo da abertura (sem janela, testável): zera query/seleção
    /// guardando quem volta a receber o foco. Entra sempre em Ações: a
    /// palette só lança comandos — buscar notas/links é só o modal da
    /// navbar (busca única).
    fn try_open_palette(&mut self, return_focus: Option<FocusHandle>) -> bool {
        if self.palette_blocked() {
            return false;
        }
        self.palette.reset_for_open(return_focus);
        self.palette.tab = PaletteTab::Commands;
        self.palette_open = true;
        self.palette_focus_pending = true;
        self.refresh_palette_caches();
        true
    }

    /// Dev para captura (`--palette=<aba>`, fatia 9): palette aberta já
    /// com a query pedida, sobre o vault de demonstração. A aba pedida é
    /// ignorada de propósito: palette é só comandos (busca única).
    pub fn set_initial_palette(&mut self, _tab: PaletteTab, query: &str) {
        self.palette.tab = PaletteTab::Commands;
        self.palette.query = query.to_string();
        self.palette.cursor = self.palette.query.len();
        self.palette.nav.reset();
        self.palette_open = true;
        self.palette_focus_pending = true;
        self.refresh_palette_caches();
    }

    /// Fechamento sem janela (testável): fecha, limpa query/seleção e
    /// devolve quem tinha o foco ao abrir.
    fn palette_close_state(&mut self) -> Option<FocusHandle> {
        self.palette_open = false;
        self.palette.take_return_focus()
    }

    fn close_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.palette_close_state() {
            Some(handle) => window.focus(&handle, cx),
            None => self.focus_active(window, cx),
        }
        cx.notify();
    }

    /// Caches por revisão do índice: notas (título do índice via
    /// `note_meta`, rel como fallback) e links da nota ativa via
    /// `connections()` do serviço — nenhuma leitura de arquivo por fora.
    /// Índice em construção mantém o snapshot do vault (título pelo rel)
    /// e reconstrói sozinho quando a revisão andar.
    fn refresh_palette_caches(&mut self) {
        let active_rel = self.active_tab().map(|tab| tab.rel.clone());
        self.refresh_palette_caches_for(active_rel.as_deref());
    }

    fn refresh_palette_caches_for(&mut self, active_rel: Option<&str>) {
        let revision = self.service.borrow().index_state().revision;
        if self.palette.notes_revision != Some(revision) {
            let rels: Vec<String> = self
                .service
                .borrow()
                .vault()
                .notes
                .keys()
                .cloned()
                .collect();
            let mut notes = Vec::with_capacity(rels.len());
            for rel in &rels {
                let title = self
                    .service
                    .borrow()
                    .note_meta(rel)
                    .map(|meta| meta.title)
                    .unwrap_or_else(|| widgets::note_title(rel));
                notes.push(NoteRowData::new(rel, &title));
            }
            self.palette.notes = notes;
            self.palette.notes_revision = Some(revision);
        }
        match active_rel {
            Some(rel) => {
                let stale = !matches!(&self.palette.links, Some((r, rev, _)) if r == rel && *rev == revision);
                if stale {
                    let data = match self.service.borrow().connections(rel) {
                        Ok(conn) => LinkData {
                            outgoing_resolved: conn
                                .outgoing
                                .iter()
                                .filter_map(|(_, resolved)| resolved.clone())
                                .collect(),
                            backlinks: conn
                                .backlinks
                                .iter()
                                .map(|b| (b.rel.clone(), b.title.clone()))
                                .collect(),
                        },
                        Err(_) => LinkData::default(),
                    };
                    self.palette.links = Some((rel.to_string(), revision, data));
                }
            }
            None => self.palette.links = None,
        }
    }

    /// Linhas da palette agora: SÓ comandos. Notas/links não são mais
    /// buscáveis aqui (busca única = modal da navbar); o cache de notas/
    /// links continua alimentando o `build_rows` puro do modelo, mas a
    /// casca filtra tudo que não for comando antes de pintar/escolher.
    fn palette_rows(&mut self) -> Vec<crate::palette::PaletteRow> {
        self.refresh_palette_caches();
        let query = self.palette.query.clone();
        let recents = self.service.borrow().recent_notes();
        build_rows(
            &query,
            &self.palette.notes,
            &recents,
            self.palette.links.as_ref().map(|(_, _, data)| data),
        )
        .into_iter()
        .filter(|row| row.kind == crate::palette::RowKind::Command)
        .collect()
    }

    /// Enter na palette: a linha visível selecionada (presa ao tamanho),
    /// já com a palette fechada no estado. Lista vazia não fecha (nada
    /// a executar), como no egui.
    fn pick_palette_action(&mut self) -> Option<(PaletteAction, Option<FocusHandle>)> {
        if !self.palette_open {
            return None;
        }
        let rows = self.palette_rows();
        let visible = rows_for_tab(&rows, self.palette.tab);
        if visible.is_empty() {
            return None;
        }
        self.palette.nav.clamp(visible.len());
        let action = rows[visible[self.palette.nav.selected()]].action.clone();
        let return_focus = self.palette_close_state();
        Some((action, return_focus))
    }

    /// Clique numa linha: o mesmo caminho do Enter com aquela ação.
    fn activate_palette_row_action(
        &mut self,
        action: PaletteAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(handle) = self.palette_close_state() {
            window.focus(&handle, cx);
        }
        self.apply_palette_action(action, window, cx);
    }

    fn apply_palette_action(
        &mut self,
        action: PaletteAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let outcome = self.palette_dispatch_core(action);
        self.apply_palette_outcome(outcome, window, cx);
    }

    /// Núcleo do despacho (sem janela, testável): comandos com superfície
    /// viram o desfecho que a casca executa; sem superfície, o toast
    /// honesto "em breve" (ruling do CTO — nunca fingir sucesso, nunca
    /// no-op silencioso). Alternar tema persiste no Settings já aqui;
    /// reindexar chama o serviço e o "Índice pronto" vem do polling.
    fn palette_dispatch_core(&mut self, action: PaletteAction) -> PaletteOutcome {
        match action {
            PaletteAction::Open(rel) => PaletteOutcome::OpenRel(rel),
            PaletteAction::Command(command) => match effect_for(command) {
                PaletteEffect::OpenNewNote => {
                    let parent = self.new_item_parent();
                    let templates = self.service.borrow().templates();
                    PaletteOutcome::OpenDialog(DialogState::new_note(&parent, templates))
                }
                PaletteEffect::OpenNewFolder => {
                    let parent = self.new_item_parent();
                    PaletteOutcome::OpenDialog(DialogState::new_folder(&parent))
                }
                PaletteEffect::OpenDaily => PaletteOutcome::OpenDaily,
                PaletteEffect::OpenSearchPanel => PaletteOutcome::OpenSearchPanel,
                PaletteEffect::SaveActive => {
                    if self.active.is_some() {
                        PaletteOutcome::SaveActive
                    } else {
                        self.push_toast(
                            ToastKind::Info,
                            "Nada para salvar",
                            Some("Abra uma nota primeiro".to_string()),
                        );
                        PaletteOutcome::Handled
                    }
                }
                PaletteEffect::ToggleMode => {
                    if self.active.is_some() {
                        PaletteOutcome::ToggleMode
                    } else {
                        self.push_toast(
                            ToastKind::Info,
                            "Alternar leitura/edição",
                            Some("Abra uma nota primeiro".to_string()),
                        );
                        PaletteOutcome::Handled
                    }
                }
                PaletteEffect::CloseTab => {
                    if self.active.is_some() {
                        PaletteOutcome::CloseActiveTab
                    } else {
                        self.push_toast(
                            ToastKind::Info,
                            "Nenhuma aba aberta",
                            Some("Nada para fechar".to_string()),
                        );
                        PaletteOutcome::Handled
                    }
                }
                PaletteEffect::NextTab => self.palette_tab_outcome(true),
                PaletteEffect::PrevTab => self.palette_tab_outcome(false),
                PaletteEffect::ToggleSidebar => {
                    self.left_open = !self.left_open;
                    PaletteOutcome::PersistOnly
                }
                PaletteEffect::ToggleRightPanel => {
                    self.panels.open = !self.panels.open;
                    PaletteOutcome::PersistOnly
                }
                PaletteEffect::ToggleOutline => {
                    if self.panels.open && self.panels.active == PanelKind::Outline {
                        self.panels.open = false;
                    } else {
                        self.panels.active = PanelKind::Outline;
                        self.panels.open = true;
                    }
                    PaletteOutcome::ToggleOutline
                }
                PaletteEffect::ToggleTheme => {
                    self.palette_toggle_theme_core();
                    PaletteOutcome::ApplyThemeToTabs
                }
                PaletteEffect::Reindex => {
                    self.service.borrow_mut().rebuild_index();
                    self.push_toast(
                        ToastKind::Info,
                        "Reindexando o vault",
                        Some("O índice está sendo reconstruído".to_string()),
                    );
                    PaletteOutcome::Handled
                }
                PaletteEffect::GoHome => PaletteOutcome::GoHome,
                PaletteEffect::OpenSettings => PaletteOutcome::OpenSettings,
                PaletteEffect::ToggleGraph => PaletteOutcome::ToggleGraph,
                PaletteEffect::InsertTable | PaletteEffect::InsertCallout => {
                    if self.active.is_some() {
                        PaletteOutcome::InsertSnippet(
                            if command == crate::palette::PaletteCommand::InsertTable {
                                crate::palette::INSERT_TABLE_SNIPPET
                            } else {
                                crate::palette::INSERT_CALLOUT_SNIPPET
                            },
                        )
                    } else {
                        self.push_toast(
                            ToastKind::Info,
                            "Nada para inserir",
                            Some("Abra uma nota primeiro".to_string()),
                        );
                        PaletteOutcome::Handled
                    }
                }
                PaletteEffect::Pending => {
                    let label = COMMANDS
                        .iter()
                        .find(|spec| spec.command == command)
                        .map(|spec| spec.label)
                        .unwrap_or("Comando");
                    self.push_toast(
                        ToastKind::Info,
                        format!("{label} — em breve"),
                        Some("Esta tela ainda não chegou ao editor GPUI".to_string()),
                    );
                    PaletteOutcome::Handled
                }
            },
        }
    }

    /// Próxima/anterior aba com volta nas pontas (como o egui); sem aba,
    /// toast honesto em vez de silêncio.
    fn palette_tab_outcome(&mut self, next: bool) -> PaletteOutcome {
        if self.tabs.is_empty() {
            self.push_toast(
                ToastKind::Info,
                "Nenhuma aba aberta",
                Some("Abra uma nota primeiro".to_string()),
            );
            PaletteOutcome::Handled
        } else {
            let i = self.active.unwrap_or(0);
            let n = self.tabs.len();
            let index = if next { (i + 1) % n } else { (i + n - 1) % n };
            PaletteOutcome::ActivateTab(index)
        }
    }

    /// Alternar tema claro/escuro: inverte os tokens da casca PRESERVANDO
    /// acento e escala de fonte (fatia 10: `Theme::new(modo, acento …)`) e
    /// persiste em `Settings.theme` pelo serviço. O espelho da tela de
    /// Settings acompanha, para abrir mostrando o tema corrente.
    fn palette_toggle_theme_core(&mut self) {
        let mut service = self.service.borrow_mut();
        let mut settings = service.settings().clone();
        settings.theme = if self.theme.dark {
            ThemeMode::Light
        } else {
            ThemeMode::Dark
        };
        self.theme = self.theme_from_settings(&settings);
        self.settings_working.theme = settings.theme;
        if self.demo_vault {
            return;
        }
        if let Err(err) = service.save_settings(&settings) {
            eprintln!("nexus-gpui: falha ao salvar o tema: {err:?}");
        }
    }

    /// Tokens para (modo, acento, escala) de um `Settings` — fonte única
    /// do tema aplicado (startup, palette e tela de Settings).
    fn theme_from_settings(&self, settings: &Settings) -> Theme {
        Theme::new(settings.theme == ThemeMode::Dark, settings.accent)
            .with_font_size(settings.font_size)
    }

    // ------------------------------------------------------------ grafo (§2.7)

    /// Consome o `graph_snapshot(GRAPH_LIMIT)` (§3.2) com cache pela
    /// assinatura: a revisão do índice é a barreira barata (snapshot só
    /// roda quando ela anda ou na primeira abertura), e assinatura igual
    /// não relayouta (ver `GraphCache::update`). Índice em construção
    /// mantém o layout anterior — a tela mostra o estado vazio honesto.
    fn refresh_graph_cache(&mut self) -> bool {
        let revision = self.service.borrow().index_state().revision;
        if self.graph_revision == Some(revision) && self.graph_cache.signature.is_some() {
            return false;
        }
        let snapshot = self.service.borrow().graph_snapshot(GRAPH_LIMIT);
        match snapshot {
            Ok(snap) => {
                let inputs: Vec<GNodeInput> = snap
                    .nodes
                    .iter()
                    .map(|n| GNodeInput {
                        rel: n.rel.clone(),
                        title: n.title.clone(),
                        tags: n.tags.clone(),
                        orphan: n.orphan,
                    })
                    .collect();
                let rebuilt =
                    self.graph_cache
                        .update(snap.signature, snap.truncated, &inputs, &snap.edges);
                self.graph_revision = Some(revision);
                if rebuilt {
                    self.graph.borrow_mut().fit_requested = true;
                }
                rebuilt
            }
            Err(_) => false,
        }
    }

    /// Algum destino central (grafo/config/assistente) no lugar do
    /// editor? As abas da nota continuam lá, intactas.
    fn center_open(&self) -> bool {
        self.graph_open || self.settings_open || self.assistant_open
    }

    /// Volta ao editor fechando os três destinos centrais (clique na
    /// aba da nota): nenhuma aba/texto é tocado.
    fn close_center_dests(&mut self) {
        self.graph_open = false;
        self.graph_drag = None;
        self.assistant_open = false;
        let _ = self.settings_close_state();
    }

    fn dismiss_settings_and_assistant(&mut self) {
        self.assistant_open = false;
        let _ = self.settings_close_state();
    }

    fn dismiss_graph_and_settings(&mut self) {
        self.graph_open = false;
        self.graph_drag = None;
        let _ = self.settings_close_state();
    }

    /// Núcleo do alternar (sem janela, testável): abre consumindo o
    /// snapshot do serviço, ou fecha sem tocar em abas/texto/seleção —
    /// voltar ao editor é só não renderizar o grafo no lugar dele.
    fn toggle_graph_core(&mut self) -> bool {
        self.graph_open = !self.graph_open;
        if self.graph_open {
            // Destino central novo dispensa os outros dois (config/
            // assistente voltam sem tocar nas abas).
            self.dismiss_settings_and_assistant();
            self.refresh_graph_cache();
        }
        self.graph_open
    }

    /// Abre o grafo em visão Global (rail, sidebar v2.1): sem foco
    /// local nem seleção herdada; se já aberto, só recentra o pedido
    /// de enquadramento, sem alternar fechando.
    fn open_graph_global_core(&mut self) {
        {
            let mut graph = self.graph.borrow_mut();
            graph.selected = None;
            graph.filters.local_focus = false;
        }
        self.dismiss_settings_and_assistant();
        if !self.graph_open {
            self.graph_open = true;
            self.refresh_graph_cache();
        }
        self.graph.borrow_mut().fit_requested = true;
    }

    fn open_graph_global(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        self.open_graph_global_core();
        self.graph_focus_pending = true;
        cx.notify();
    }

    /// Rail §2.2 (sidebar v2.1): ícone de Graph alterna o destino
    /// central — abre em Global ou volta ao editor.
    fn on_rail_graph(&mut self, _ev: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.graph_open {
            self.close_graph(window, cx);
        } else {
            self.open_graph_global(window, cx);
        }
    }

    /// Núcleo do assistente central (sem janela, testável): alterna a
    /// view honesta de indisponibilidade; abrir dispensa grafo/config.
    /// Não há serviço de agente — nenhum envio/resposta é fingido.
    fn toggle_assistant_core(&mut self) -> bool {
        self.assistant_open = !self.assistant_open;
        if self.assistant_open {
            self.dismiss_graph_and_settings();
        }
        self.assistant_open
    }

    fn toggle_assistant(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.toggle_assistant_core() {
            self.assistant_focus_pending = true;
        } else {
            self.focus_active(window, cx);
        }
        cx.notify();
    }

    fn close_assistant(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.assistant_open = false;
        self.focus_active(window, cx);
        cx.notify();
    }

    fn on_assistant_key(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.assistant_open && ev.keystroke.key.as_str() == "escape" {
            self.close_assistant(window, cx);
        }
    }

    /// Dev para captura (`--assistant`): chat central aberto, honesto.
    pub fn set_initial_assistant(&mut self) {
        self.initial_assistant = true;
    }

    fn apply_initial_assistant(&mut self) {
        self.dismiss_graph_and_settings();
        self.assistant_open = true;
        self.assistant_focus_pending = true;
    }

    /// Dev para captura (`--graph-rail`): grafo pelo rail em Global,
    /// com o painel direito como está (não fecha).
    pub fn set_initial_graph_rail(&mut self) {
        self.initial_graph_global = true;
    }

    fn apply_initial_graph_global(&mut self) {
        self.open_graph_global_core();
        self.graph_focus_pending = true;
    }

    /// Dev para captura (`--graph-panel`): grafo pelo botão Ver Graph
    /// do painel Conexões — foco local na nota ativa, painel aberto
    /// como na sessão real; o clique físico fica para o QA.
    pub fn set_initial_graph_panel(&mut self) {
        self.initial_graph_panel = true;
    }

    fn apply_initial_graph_panel(&mut self) {
        let Some(rel) = self.active_tab().map(|tab| tab.rel.clone()) else {
            return;
        };
        self.dismiss_settings_and_assistant();
        {
            let mut graph = self.graph.borrow_mut();
            graph.selected = Some(rel);
            graph.filters.local_focus = true;
        }
        if !self.graph_open {
            self.graph_open = true;
            self.refresh_graph_cache();
        }
        self.graph.borrow_mut().fit_requested = true;
        self.graph_focus_pending = true;
    }

    /// Aplica as sementes dev de destino central registradas antes da
    /// janela (fim da abertura inicial, depois da aba pendente aberta —
    /// `open_rel` fecha os destinos centrais ao trocar de nota).
    fn apply_initial_center(&mut self) {
        if self.initial_graph_global {
            self.initial_graph_global = false;
            self.apply_initial_graph_global();
        }
        if self.initial_graph_panel {
            self.initial_graph_panel = false;
            self.apply_initial_graph_panel();
        }
        if let Some(orphans_only) = self.initial_graph_dev.take() {
            self.apply_initial_graph_dev(orphans_only);
        }
        if self.initial_assistant {
            self.initial_assistant = false;
            self.apply_initial_assistant();
        }
        if let Some(tab) = self.initial_settings.take() {
            self.apply_initial_settings(tab);
        }
    }

    fn toggle_graph(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let open = self.toggle_graph_core();
        if open {
            self.graph_focus_pending = true;
        } else {
            self.graph_drag = None;
            self.focus_active(window, cx);
        }
        cx.notify();
    }

    fn on_toggle_graph_action(
        &mut self,
        _: &ToggleGraphAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.toggle_graph(window, cx);
    }

    /// Dev para captura (`--graph[|-large|-orphans]`, fatia 11): grafo
    /// aberto (com o filtro de órfãs se pedido) sobre o vault demo.
    pub fn set_initial_graph(&mut self, orphans_only: bool) {
        self.initial_graph_dev = Some(orphans_only);
    }

    fn apply_initial_graph_dev(&mut self, orphans_only: bool) {
        // Captura dev: o inspector do grafo ocupa a lateral; o painel
        // direito de painéis fecharia a tela só para a foto.
        self.panels.open = false;
        if !self.graph_open {
            self.toggle_graph_core();
        }
        if orphans_only {
            self.graph.borrow_mut().filters.orphans_only = true;
        }
        self.graph.borrow_mut().fit_requested = true;
        self.graph_focus_pending = true;
    }

    fn close_graph(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.graph_open = false;
        self.graph_drag = None;
        self.focus_active(window, cx);
        cx.notify();
    }

    /// (visíveis, posições de exibição) agora, para pintura e hit-test.
    fn graph_visible_positions(&self) -> (Vec<usize>, Vec<Pos>) {
        let gs = self.graph.borrow();
        let visible = gs.visible_nodes(&self.graph_cache.layout);
        let positions = gs.display_positions(&self.graph_cache.layout, &visible);
        (visible, positions)
    }

    /// Posição da janela → ponto relativo ao centro do canvas (último
    /// prepaint guardado). Sem bounds pintados ainda, `None`.
    fn graph_rel_center(&self, x: f32, y: f32) -> Option<Pos> {
        let (bx, by, w, h) = self.graph_bounds.get()?;
        Some(Pos::new(x - (bx + w / 2.0), y - (by + h / 2.0)))
    }

    /// Nó sob o ponto relativo ao centro, ou `None` (fundo do canvas).
    fn graph_hit_at(&self, point_rel_center: Pos) -> Option<String> {
        let (visible, positions) = self.graph_visible_positions();
        let gs = self.graph.borrow();
        node_at(
            &self.graph_cache.layout,
            &positions,
            &visible,
            point_rel_center,
            gs.camera,
            gs.zoom,
        )
    }

    fn on_graph_mouse_down(
        &mut self,
        ev: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(handle) = &self.graph_focus {
            let handle = handle.clone();
            window.focus(&handle, cx);
        }
        let pos = (f32::from(ev.position.x), f32::from(ev.position.y));
        self.graph_drag = Some(GraphDrag {
            start: pos,
            last: pos,
            moved: false,
        });
        cx.notify();
    }

    fn on_graph_mouse_move(
        &mut self,
        ev: &MouseMoveEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let pos = (f32::from(ev.position.x), f32::from(ev.position.y));
        if let Some(drag) = &mut self.graph_drag {
            let delta = Pos::new(pos.0 - drag.last.0, pos.1 - drag.last.1);
            let from_start = Pos::new(pos.0 - drag.start.0, pos.1 - drag.start.1);
            if from_start.x * from_start.x + from_start.y * from_start.y > 16.0 {
                drag.moved = true;
            }
            drag.last = pos;
            if drag.moved {
                self.graph.borrow_mut().pan_by(delta);
            }
            cx.notify();
            return;
        }
        // Hover: destaca o nó sob o cursor (e vizinhos via foco local).
        if let Some(point) = self.graph_rel_center(pos.0, pos.1) {
            let hit = self.graph_hit_at(point);
            let mut gs = self.graph.borrow_mut();
            if gs.hovered != hit {
                gs.hovered = hit;
                drop(gs);
                cx.notify();
            }
        }
    }

    fn on_graph_mouse_up(
        &mut self,
        ev: &MouseUpEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(drag) = self.graph_drag.take() else {
            return;
        };
        if drag.moved {
            cx.notify();
            return;
        }
        // Clique sem arraste: no nó abre a nota e volta ao editor (como
        // o `open` do canvas do egui); no fundo, limpa a seleção.
        let pos = (f32::from(ev.position.x), f32::from(ev.position.y));
        let hit = self
            .graph_rel_center(pos.0, pos.1)
            .and_then(|point| self.graph_hit_at(point));
        match hit {
            Some(rel) => {
                self.graph.borrow_mut().selected = Some(rel.clone());
                self.graph_open = false;
                self.open_rel(&rel, window, cx);
            }
            None => {
                let mut gs = self.graph.borrow_mut();
                gs.selected = None;
                gs.hovered = None;
            }
        }
        cx.notify();
    }

    fn on_graph_mouse_up_out(
        &mut self,
        _ev: &MouseUpEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.graph_drag = None;
        cx.notify();
    }

    fn on_graph_scroll(&mut self, ev: &ScrollEvent, _window: &mut Window, cx: &mut Context<Self>) {
        let dy = match ev.delta {
            ScrollDelta::Pixels(p) => f32::from(p.y),
            ScrollDelta::Lines(p) => p.y,
        };
        if dy == 0.0 {
            return;
        }
        let pos = (f32::from(ev.position.x), f32::from(ev.position.y));
        let Some(point) = self.graph_rel_center(pos.0, pos.1) else {
            return;
        };
        // GPUI: roda para cima vem com delta negativo (o editor nega o
        // sinal pelo mesmo motivo) — para cima amplia no ponto.
        let factor = if dy < 0.0 { ZOOM_STEP } else { 1.0 / ZOOM_STEP };
        self.graph.borrow_mut().zoom_at(point, factor);
        cx.notify();
    }

    /// Teclas do canvas focado: `f` enquadra, `+`/`-` zoom no centro,
    /// Esc volta ao editor sem tocar na aba. (Ctrl+G é a ação da raiz.)
    fn on_graph_key(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if !self.graph_open {
            return;
        }
        let ks = &ev.keystroke;
        if ks.modifiers.control || ks.modifiers.alt || ks.modifiers.platform {
            return;
        }
        match ks.key.as_str() {
            "escape" => self.close_graph(window, cx),
            "f" => {
                self.graph.borrow_mut().fit_requested = true;
                cx.notify();
            }
            "+" | "=" => {
                self.graph.borrow_mut().zoom_at(Pos::ZERO, ZOOM_STEP);
                cx.notify();
            }
            "-" | "_" => {
                self.graph.borrow_mut().zoom_at(Pos::ZERO, 1.0 / ZOOM_STEP);
                cx.notify();
            }
            _ => {}
        }
    }

    /// Parte com janela do despacho: abre nota/diálogo, salva pelo editor
    /// (mesmo caminho do Ctrl+S), foca painel, propaga o tema às abas e
    /// pede a volta à tela inicial (quem troca a tela é o `RootView`).
    fn apply_palette_outcome(
        &mut self,
        outcome: PaletteOutcome,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match outcome {
            PaletteOutcome::OpenRel(rel) => self.open_rel(&rel, window, cx),
            PaletteOutcome::OpenDialog(dialog) => self.open_dialog(dialog, cx),
            PaletteOutcome::OpenDaily => self.open_daily_note(window, cx),
            PaletteOutcome::OpenSearchPanel => self.open_search_modal(window, cx),
            PaletteOutcome::SaveActive => {
                // O erro (conflito/IO) fica no estado do editor e vira
                // toast na drenagem do SaveFinished — sem toast duplicado.
                if let Some(view) = self.active_tab().map(|tab| tab.view.clone()) {
                    view.update(cx, |view, cx| {
                        let _ = view.save_now();
                        cx.notify();
                    });
                }
                cx.notify();
            }
            PaletteOutcome::ToggleMode => {
                let read = self.active_is_read(cx);
                self.set_active_read(!read, cx);
            }
            PaletteOutcome::CloseActiveTab => {
                if let Some(i) = self.active {
                    self.close_tab(i, window, cx);
                }
            }
            PaletteOutcome::ActivateTab(i) => self.activate_tab(i, window, cx),
            PaletteOutcome::PersistOnly => {
                self.persist_workspace(cx);
                cx.notify();
            }
            PaletteOutcome::ApplyThemeToTabs => {
                let theme = self.theme.clone();
                for tab in &self.tabs {
                    let view = tab.view.clone();
                    view.update(cx, |view, cx| view.set_theme(theme.clone(), cx));
                }
                cx.notify();
            }
            PaletteOutcome::ToggleOutline => {
                self.persist_workspace(cx);
                if self.panels.open && self.panels.active == PanelKind::Outline {
                    self.focus_panel(window, cx);
                }
                cx.notify();
            }
            PaletteOutcome::GoHome => {
                self.persist_workspace(cx);
                window.dispatch_action(Box::new(GoHomeAction), cx);
                cx.notify();
            }
            PaletteOutcome::OpenSettings => self.open_settings(window, cx),
            PaletteOutcome::ToggleGraph => self.toggle_graph(window, cx),
            PaletteOutcome::InsertSnippet(snippet) => {
                // Inserir exige edição: sai da leitura antes, insere no
                // cursor da aba ativa (funil único da aba) e foca o editor.
                if self.active_is_read(cx) {
                    self.set_active_read(false, cx);
                }
                if let Some(view) = self.active_tab().map(|tab| tab.view.clone()) {
                    view.update(cx, |view, cx| view.insert_snippet(snippet, cx));
                    self.focus_active(window, cx);
                }
                cx.notify();
            }
            PaletteOutcome::Handled => cx.notify(),
        }
    }

    /// Teclado da palette (foco dela): ↑↓/Home/End pelo ListNav, Enter
    /// executa, Esc fecha devolvendo o foco, Tab/Shift+Tab cicla a aba e
    /// o resto digita na query — com qualquer Ctrl/Alt/Plataforma, nada
    /// vaza: os atalhos globais ficam bloqueados enquanto ela está aberta
    /// (o `shortcuts_blocked` do egui, via caminho de foco).
    fn on_palette_key(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if !self.palette_open {
            return;
        }
        let ks = &ev.keystroke;
        if ks.modifiers.control || ks.modifiers.alt || ks.modifiers.platform {
            return;
        }
        match ks.key.as_str() {
            "escape" => self.close_palette(window, cx),
            "tab" => {
                // Sem abas: a palette é só comandos (busca única no modal).
            }
            "up" | "down" | "home" | "end" => {
                let len = {
                    let rows = self.palette_rows();
                    rows_for_tab(&rows, self.palette.tab).len()
                };
                let nav_key = match ks.key.as_str() {
                    "up" => ListNavKey::Up,
                    "down" => ListNavKey::Down,
                    "home" => ListNavKey::Home,
                    _ => ListNavKey::End,
                };
                self.palette.nav.handle_key(len, nav_key, true);
                cx.notify();
            }
            "enter" => {
                if let Some((action, return_focus)) = self.pick_palette_action() {
                    if let Some(handle) = return_focus {
                        window.focus(&handle, cx);
                    }
                    self.apply_palette_action(action, window, cx);
                } else {
                    cx.notify();
                }
            }
            _ => {
                apply_text_key(&mut self.palette.query, &mut self.palette.cursor, ev);
                self.palette.nav.reset();
                cx.notify();
            }
        }
    }

    fn on_palette_row_hover(
        &mut self,
        index: usize,
        _ev: &gpui::MouseMoveEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.palette.nav.selected() != index {
            self.palette.nav.select(index);
            cx.notify();
        }
    }

    fn on_palette_backdrop_click(
        &mut self,
        _ev: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.close_palette(window, cx);
    }

    /// Overlay modal da palette (§2.8): backdrop que fecha ao clicar fora,
    /// cartão de 680px no topo (como o egui), query com foco próprio,
    /// três abas e lista pelo ListNav. Cliques no cartão não propagam
    /// para o backdrop.
    fn palette_overlay(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<gpui::Div> {
        if !self.palette_open {
            return None;
        }
        let theme = self.theme.clone();
        let backdrop_color = {
            let mut color = theme.bg;
            color.a = 0.55;
            color
        };
        let rows = self.palette_rows();
        let visible = rows_for_tab(&rows, self.palette.tab);
        self.palette.nav.clamp(visible.len());
        let selected = self.palette.nav.selected();
        let tab = self.palette.tab;
        let width = (window.viewport_size().width - px(48.0)).min(px(680.0));

        // Campo de busca: placeholder sem query, texto com cursor ▍ depois.
        let cursor = self.palette.cursor.min(self.palette.query.len());
        let field = if self.palette.query.is_empty() {
            div()
                .text_size(tsz(&theme, 15.0))
                .text_color(theme.faint)
                .child("Buscar ações…")
        } else {
            div()
                .text_size(tsz(&theme, 15.0))
                .text_color(theme.text)
                .child(format!(
                    "{}▍{}",
                    &self.palette.query[..cursor],
                    &self.palette.query[cursor..]
                ))
        };
        let header = div()
            .flex()
            .items_center()
            .gap(px(8.0))
            .child(Icon::Search.element(14.0, theme.muted))
            .child(div().flex_1().child(field))
            .child(
                div()
                    .text_size(tsz(&theme, 11.0))
                    .text_color(theme.muted)
                    .child(count_label(visible.len())),
            )
            .child(widgets::kbd("ESC", &theme));

        let mut list_area = div().flex().flex_col().gap(px(6.0));
        if self.panels.is_building() {
            list_area = list_area.child(
                div()
                    .text_size(tsz(&theme, 11.0))
                    .text_color(theme.muted)
                    .child("Indexando o vault…"),
            );
        }
        list_area = list_area.child(widgets::section_label(tab.section(), &theme));
        if visible.is_empty() {
            list_area = list_area.child(
                div()
                    .py(px(10.0))
                    .text_size(tsz(&theme, 13.0))
                    .text_color(theme.muted)
                    .child(empty_message(tab, self.palette.query.trim().is_empty())),
            );
        } else {
            let mut list = div()
                .id("nexus-gpui-palette-list")
                .max_h(px(360.0))
                .overflow_y_scroll()
                .track_scroll(&self.palette.scroll)
                .flex()
                .flex_col()
                .gap(px(2.0));
            for (vi, &row_idx) in visible.iter().enumerate() {
                let row = &rows[row_idx];
                let is_selected = vi == selected;
                let icon = match row.kind {
                    crate::palette::RowKind::Note => Icon::File,
                    crate::palette::RowKind::Command => Icon::Command,
                    crate::palette::RowKind::Link => Icon::Link,
                };
                let action = row.action.clone();
                list = list.child(
                    div()
                        .id(ElementId::Name(format!("palette-row-{vi}").into()))
                        .h(px(40.0))
                        .w_full()
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .px(px(8.0))
                        .rounded(px(8.0))
                        .bg(if is_selected {
                            theme.accent_soft
                        } else {
                            theme.card
                        })
                        .hover(|this| this.bg(theme.hover))
                        .cursor(CursorStyle::PointingHand)
                        .child(
                            div()
                                .w(px(24.0))
                                .h(px(24.0))
                                .flex_shrink(0.0)
                                .rounded(px(6.0))
                                .flex()
                                .items_center()
                                .justify_center()
                                .bg(if is_selected {
                                    theme.accent
                                } else {
                                    theme.hover
                                })
                                .child(icon.element(
                                    13.0,
                                    if is_selected {
                                        theme.on_accent
                                    } else {
                                        theme.muted
                                    },
                                )),
                        )
                        .child(
                            div()
                                .flex_1()
                                .flex()
                                .flex_col()
                                .child(
                                    div()
                                        .text_size(tsz(&theme, 13.0))
                                        .font_weight(gpui::FontWeight::MEDIUM)
                                        .text_color(if is_selected {
                                            theme.accent_text
                                        } else {
                                            theme.text
                                        })
                                        .child(row.label.clone()),
                                )
                                .child(
                                    div()
                                        .text_size(tsz(&theme, 11.0))
                                        .text_color(theme.muted)
                                        .child(row.hint.clone()),
                                ),
                        )
                        .child(if is_selected {
                            div()
                                .text_size(tsz(&theme, 13.0))
                                .text_color(theme.muted)
                                .child("↩")
                        } else {
                            div()
                        })
                        .on_mouse_move(cx.listener(move |this, ev, window, cx| {
                            this.on_palette_row_hover(vi, ev, window, cx)
                        }))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _ev, window, cx| {
                                this.activate_palette_row_action(action.clone(), window, cx)
                            }),
                        ),
                );
            }
            list_area = list_area.child(list);
        }

        let footer = div()
            .flex()
            .items_center()
            .gap(px(6.0))
            .child(widgets::kbd("↑↓", &theme))
            .child(
                div()
                    .text_size(tsz(&theme, 11.0))
                    .text_color(theme.muted)
                    .child("navegar"),
            )
            .child(div().flex_1())
            .child(
                div()
                    .text_size(tsz(&theme, 11.0))
                    .text_color(theme.faint)
                    .child("Abrir: Enter · Fechar: Esc"),
            );

        let mut card = div()
            .id("nexus-gpui-palette")
            .w(width)
            .flex()
            .flex_col()
            .gap(px(10.0))
            .p(px(12.0))
            .rounded(px(12.0))
            .bg(theme.card)
            .border_1()
            .border_color(theme.border)
            .on_key_down(cx.listener(Self::on_palette_key))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|_, _, _, cx| {
                    cx.stop_propagation();
                }),
            )
            .child(header)
            .child(widgets::divider(&theme))
            .child(list_area)
            .child(widgets::divider(&theme))
            .child(footer);
        if let Some(handle) = &self.palette.focus {
            let handle = handle.clone();
            card = card.track_focus(&handle);
        }
        Some(
            div()
                .absolute()
                .inset_0()
                .bg(backdrop_color)
                .flex()
                .justify_center()
                .items_start()
                .pt(px(64.0))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(Self::on_palette_backdrop_click),
                )
                .child(card),
        )
    }

    // ---------- Modal de busca (busca única)

    /// Algum modal já dono do teclado para a busca não abrir por cima?
    fn search_modal_blocked(&self) -> bool {
        self.dialog.is_some()
            || self.palette_open
            || self.ctx_menu.is_some()
            || self.settings_open
            || self.search_modal_open
            || self.trash_modal_open
    }

    /// Núcleo da abertura (sem janela, testável): marca aberta e pede o
    /// foco no próximo render (mesmo padrão da palette).
    fn try_open_search_modal(&mut self) -> bool {
        if self.search_modal_blocked() {
            return false;
        }
        self.search_modal_open = true;
        self.search_modal_focus_pending = true;
        true
    }

    fn open_search_modal(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        if self.try_open_search_modal() {
            cx.notify();
        }
    }

    /// Fechamento sem janela (testável): devolve se estava aberto.
    fn search_modal_close_state(&mut self) -> bool {
        let was = self.search_modal_open;
        self.search_modal_open = false;
        was
    }

    fn close_search_modal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.search_modal_close_state() {
            self.focus_active(window, cx);
        }
        cx.notify();
    }

    /// Dev para captura (`--search-modal=<query>`): modal aberto já com a
    /// query semeada sobre o vault demo.
    pub fn set_initial_search_modal(&mut self, query: &str) {
        self.panels.set_query(query);
        self.search_modal_open = true;
        self.search_modal_focus_pending = true;
    }

    /// Teclado do modal (foco dele): ↑↓/Home/End na lista de hits, Enter
    /// abre a nota selecionada, Esc fecha devolvendo o foco, o resto
    /// edita a query (mesma edição do antigo painel Search, no `panels`).
    fn on_search_modal_key(
        &mut self,
        ev: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.search_modal_open {
            return;
        }
        let ks = &ev.keystroke;
        if ks.modifiers.control || ks.modifiers.alt || ks.modifiers.platform {
            return;
        }
        match ks.key.as_str() {
            "escape" => self.close_search_modal(window, cx),
            "up" => {
                self.panels.handle_search_nav_key(ListNavKey::Up);
                cx.notify();
            }
            "down" => {
                self.panels.handle_search_nav_key(ListNavKey::Down);
                cx.notify();
            }
            "home" => {
                self.panels.handle_search_nav_key(ListNavKey::Home);
                cx.notify();
            }
            "end" => {
                self.panels.handle_search_nav_key(ListNavKey::End);
                cx.notify();
            }
            "enter" => {
                if let Some(rel) = self.panels.selected_hit_rel() {
                    self.search_modal_close_state();
                    self.open_rel(&rel, window, cx);
                }
                cx.notify();
            }
            "backspace" => {
                self.panels.backspace_query();
                cx.notify();
            }
            "delete" => {
                self.panels.delete_query();
                cx.notify();
            }
            "left" => {
                self.panels.query_cursor_left();
                cx.notify();
            }
            "right" => {
                self.panels.query_cursor_right();
                cx.notify();
            }
            _ => {
                // Mesma inserção do antigo painel Search (`insert_query`
                // no `panels`, com reset da seleção).
                if let Some(chars) = &ks.key_char {
                    let text: String = chars.chars().filter(|c| !c.is_control()).collect();
                    if !text.is_empty() {
                        self.panels.insert_query(&text);
                    }
                }
                cx.notify();
            }
        }
    }

    fn on_search_modal_backdrop_click(
        &mut self,
        _ev: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.close_search_modal(window, cx);
    }

    /// Overlay modal da busca única: backdrop que fecha ao clicar fora,
    /// cartão de 680px no topo (como a palette), campo com foco próprio e
    /// hits do `panels` (serviço §3.1: títulos, textos e #tags). Vazio e
    /// sem-resultados são mensagens explícitas dentro do cartão.
    fn search_modal_overlay(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<gpui::Div> {
        if !self.search_modal_open {
            return None;
        }
        let theme = self.theme.clone();
        let backdrop_color = {
            let mut color = theme.bg;
            color.a = 0.55;
            color
        };
        let width = (window.viewport_size().width - px(48.0)).min(px(680.0));
        let query = self.panels.query.clone();
        let cursor = self.panels.query_cursor.min(query.len());
        let hits_len = self.panels.hits.len();
        self.panels.search_nav.clamp(hits_len);
        let selected = self.panels.search_nav.selected();
        let building = self.panels.building_status();
        let active_rel = self.active_tab().map(|t| t.rel.clone());

        let field = if query.is_empty() {
            div()
                .text_size(tsz(&theme, 15.0))
                .text_color(theme.faint)
                .child("Pesquisar títulos, textos e #tags…")
        } else {
            div()
                .text_size(tsz(&theme, 15.0))
                .text_color(theme.text)
                .child(format!("{}▍{}", &query[..cursor], &query[cursor..]))
        };
        let mut header = div()
            .flex()
            .items_center()
            .gap(px(8.0))
            .child(Icon::Search.element(14.0, theme.muted))
            .child(div().flex_1().child(field));
        if hits_len > 0 {
            header = header.child(
                div()
                    .text_size(tsz(&theme, 11.0))
                    .text_color(theme.muted)
                    .child(count_label(hits_len)),
            );
        }
        header = header.child(widgets::kbd("ESC", &theme));

        let mut body = div().flex().flex_col().gap(px(6.0));
        if building.is_some() {
            body = body.child(
                div()
                    .py(px(10.0))
                    .text_size(tsz(&theme, 13.0))
                    .text_color(theme.muted)
                    .child("Indexando o vault…"),
            );
        } else if query.trim().is_empty() {
            body = body.child(
                div()
                    .py(px(10.0))
                    .text_size(tsz(&theme, 13.0))
                    .text_color(theme.muted)
                    .child("Digite para pesquisar títulos, textos e #tags."),
            );
        } else if matches!(self.panels.search_status(), PanelStatus::Empty) {
            body = body
                .child(
                    div()
                        .py(px(10.0))
                        .text_size(tsz(&theme, 13.0))
                        .text_color(theme.strong)
                        .child(format!("Nenhum resultado para “{query}”.")),
                )
                .child(
                    div()
                        .text_size(tsz(&theme, 12.0))
                        .text_color(theme.muted)
                        .child("Tente outra palavra ou busque por uma #tag."),
                );
        } else {
            let mut list = div()
                .id("nexus-gpui-search-modal-list")
                .max_h(px(360.0))
                .overflow_y_scroll()
                .track_scroll(&self.search_modal_scroll)
                .flex()
                .flex_col()
                .gap(px(2.0));
            let hits = self.panels.hits.clone();
            for (i, hit) in hits.iter().enumerate() {
                let is_selected = i == selected;
                let snippet = one_line_truncate(&hit.snippet, 90);
                let subtitle = if snippet.is_empty() {
                    hit.rel.clone()
                } else {
                    snippet
                };
                let rel = hit.rel.clone();
                let is_active = active_rel.as_deref() == Some(hit.rel.as_str());
                list = list.child(
                    div()
                        .id(ElementId::Name(format!("search-modal-row-{i}").into()))
                        .h(px(46.0))
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .px(px(8.0))
                        .rounded(px(8.0))
                        .bg(if is_selected {
                            theme.accent_soft
                        } else {
                            theme.card
                        })
                        .hover(|this| this.bg(theme.hover))
                        .cursor(CursorStyle::PointingHand)
                        .child(
                            div()
                                .w(px(24.0))
                                .h(px(24.0))
                                .flex_shrink(0.0)
                                .rounded(px(6.0))
                                .flex()
                                .items_center()
                                .justify_center()
                                .bg(if is_selected {
                                    theme.accent
                                } else {
                                    theme.hover
                                })
                                .child(Icon::File.element(
                                    13.0,
                                    if is_selected {
                                        theme.on_accent
                                    } else {
                                        theme.muted
                                    },
                                )),
                        )
                        .child(
                            div()
                                .flex_1()
                                .flex()
                                .flex_col()
                                .child(
                                    div()
                                        .text_size(tsz(&theme, 13.0))
                                        .font_weight(gpui::FontWeight::MEDIUM)
                                        .text_color(if is_selected {
                                            theme.accent_text
                                        } else {
                                            theme.text
                                        })
                                        .child(hit.title.clone()),
                                )
                                .child(
                                    div()
                                        .text_size(tsz(&theme, 11.0))
                                        .text_color(theme.muted)
                                        .child(subtitle),
                                ),
                        )
                        .child(if is_active {
                            div()
                                .text_size(tsz(&theme, 12.0))
                                .text_color(theme.accent_text)
                                .child("aberta")
                        } else if is_selected {
                            div()
                                .text_size(tsz(&theme, 13.0))
                                .text_color(theme.muted)
                                .child("↩")
                        } else {
                            div()
                        })
                        .on_mouse_move(cx.listener(move |this, _ev, _window, cx| {
                            if this.panels.search_nav.selected() != i {
                                this.panels.search_nav.select(i);
                                cx.notify();
                            }
                        }))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _ev, window, cx| {
                                this.panels.search_nav.select(i);
                                this.search_modal_close_state();
                                let rel = rel.clone();
                                this.open_rel(&rel, window, cx);
                            }),
                        ),
                );
            }
            body = body.child(list);
        }

        let footer = div()
            .flex()
            .items_center()
            .gap(px(6.0))
            .child(widgets::kbd("↑↓", &theme))
            .child(
                div()
                    .text_size(tsz(&theme, 11.0))
                    .text_color(theme.muted)
                    .child("navegar"),
            )
            .child(widgets::kbd("Enter", &theme))
            .child(
                div()
                    .text_size(tsz(&theme, 11.0))
                    .text_color(theme.muted)
                    .child("abrir"),
            )
            .child(widgets::kbd("Esc", &theme))
            .child(
                div()
                    .text_size(tsz(&theme, 11.0))
                    .text_color(theme.muted)
                    .child("fechar"),
            );

        let mut card = div()
            .id("nexus-gpui-search-modal")
            .w(width)
            .flex()
            .flex_col()
            .gap(px(10.0))
            .p(px(12.0))
            .rounded(px(12.0))
            .bg(theme.card)
            .border_1()
            .border_color(theme.border)
            .on_key_down(cx.listener(Self::on_search_modal_key))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|_, _, _, cx| {
                    cx.stop_propagation();
                }),
            )
            .child(header)
            .child(widgets::divider(&theme))
            .child(body)
            .child(widgets::divider(&theme))
            .child(footer);
        if let Some(handle) = &self.search_modal_focus {
            let handle = handle.clone();
            card = card.track_focus(&handle);
        }
        Some(
            div()
                .absolute()
                .inset_0()
                .bg(backdrop_color)
                .flex()
                .justify_center()
                .items_start()
                .pt(px(64.0))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(Self::on_search_modal_backdrop_click),
                )
                .child(card),
        )
    }

    // ---------- Inspetor de arquivos v3: menu de opções + lixeira

    /// Fecha o menu de opções do cabeçalho do inspetor (estado puro).
    fn insp_menu_close_state(&mut self) -> bool {
        let was = self.insp_menu_open;
        self.insp_menu_open = false;
        was
    }

    fn close_insp_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.insp_menu_close_state() {
            self.focus_active(window, cx);
        }
        cx.notify();
    }

    /// Botão ⋮ do cabeçalho: alterna o menu (o clique não borbulha para o
    /// wrapper, que fecharia o menu recém-aberto).
    fn on_insp_menu_toggle(
        &mut self,
        _ev: &MouseDownEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.stop_propagation();
        if self.insp_menu_open {
            self.insp_menu_open = false;
        } else {
            self.insp_menu_open = true;
            self.insp_menu_focus_pending = true;
        }
        cx.notify();
    }

    /// Clique fora do menu (qualquer outro lugar da janela): o wrapper o
    /// recebe por borbulhamento e fecha o menu se estiver aberto.
    fn on_insp_outside_click(
        &mut self,
        _ev: &MouseDownEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.insp_menu_open {
            self.insp_menu_open = false;
            cx.notify();
        }
    }

    /// Teclado do painel do menu: Esc fecha devolvendo o foco.
    fn on_insp_menu_key(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if ev.keystroke.key == "escape" && self.insp_menu_open {
            self.close_insp_menu(window, cx);
        }
    }

    /// Aplica um modo de ordenação da árvore (menu de opções) e fecha o menu.
    fn apply_tree_sort(&mut self, sort: TreeSort, cx: &mut Context<Self>) {
        self.tree_sort = sort;
        self.insp_menu_close_state();
        cx.notify();
    }

    /// Expandir tudo: nenhuma pasta colapsada (persistido como no toggle).
    fn expand_all_dirs(&mut self, cx: &mut Context<Self>) {
        self.collapsed.clear();
        self.insp_menu_close_state();
        self.persist_workspace(cx);
        cx.notify();
    }

    /// Recolher tudo: só as linhas da raiz ficam visíveis.
    fn collapse_all_dirs(&mut self, cx: &mut Context<Self>) {
        let mut dirs = Vec::new();
        collect_dir_rels(&self.tree, &mut dirs);
        self.collapsed = dirs.into_iter().collect();
        self.insp_menu_close_state();
        self.persist_workspace(cx);
        cx.notify();
    }

    /// Alterna "só favoritos" (menu de opções) e fecha o menu.
    fn toggle_favs_only(&mut self, cx: &mut Context<Self>) {
        self.favs_only = !self.favs_only;
        self.insp_menu_close_state();
        cx.notify();
    }

    /// Painel do menu de opções do inspetor (⋮ do cabeçalho): ordenar por
    /// nome/data, expandir/recolher tudo e "só favoritos", com ✓ no item
    /// ativo. Absoluto sob a linha de ações (ancorado nela, não na janela).
    fn insp_options_menu(&self, cx: &mut Context<Self>) -> gpui::Stateful<gpui::Div> {
        let theme = self.theme.clone();
        let item = |label: &'static str, checked: bool, kind: u8, cx: &mut Context<Self>| {
            let mut check = div().w(px(14.0)).flex().justify_center();
            if checked {
                check = check.child(Icon::Check.element(12.0, theme.accent_text));
            }
            div()
                .id(ElementId::Name(format!("insp-menu-item-{kind}").into()))
                .h(px(30.0))
                .flex()
                .items_center()
                .gap(px(8.0))
                .px(px(8.0))
                .rounded(px(6.0))
                .cursor(CursorStyle::PointingHand)
                .hover(|s| s.bg(theme.hover))
                .text_size(tsz(&theme, 12.5))
                .text_color(theme.text)
                .child(check)
                .child(label)
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _ev, _window, cx| match kind {
                        0 => this.apply_tree_sort(TreeSort::NameAsc, cx),
                        1 => this.apply_tree_sort(TreeSort::NameDesc, cx),
                        2 => this.apply_tree_sort(TreeSort::Recent, cx),
                        3 => this.apply_tree_sort(TreeSort::Oldest, cx),
                        4 => this.expand_all_dirs(cx),
                        5 => this.collapse_all_dirs(cx),
                        _ => this.toggle_favs_only(cx),
                    }),
                )
        };
        let section = |label: &'static str| {
            div()
                .px(px(8.0))
                .pt(px(5.0))
                .pb(px(3.0))
                .text_size(tsz(&theme, 10.5))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(theme.faint)
                .child(label)
        };
        let mut menu = div()
            .id("inspector-options-menu")
            .absolute()
            // Âncora na sidebar (último filho dela, para pintar sobre a
            // árvore): 110px ≈ altura do cabeçalho (12+14+4+19+11+32+11+1)
            // + 6 de respiro; à direita, alinhado ao botão ⋮ (padding 14).
            .top(px(110.0))
            .right(px(14.0))
            .w(px(218.0))
            .flex()
            .flex_col()
            .gap(px(2.0))
            .p(px(6.0))
            .rounded(px(10.0))
            .bg(theme.card)
            .border_1()
            .border_color(theme.border)
            .on_key_down(cx.listener(Self::on_insp_menu_key))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|_, _, _, cx| {
                    cx.stop_propagation();
                }),
            )
            .child(section("ORDENAR POR"))
            .child(item(
                "Nome (A–Z)",
                self.tree_sort == TreeSort::NameAsc,
                0,
                cx,
            ))
            .child(item(
                "Nome (Z–A)",
                self.tree_sort == TreeSort::NameDesc,
                1,
                cx,
            ))
            .child(item(
                "Mais recentes",
                self.tree_sort == TreeSort::Recent,
                2,
                cx,
            ))
            .child(item(
                "Mais antigas",
                self.tree_sort == TreeSort::Oldest,
                3,
                cx,
            ))
            .child(widgets::divider(&theme))
            .child(item("Expandir tudo", false, 4, cx))
            .child(item("Recolher tudo", false, 5, cx))
            .child(widgets::divider(&theme))
            .child(item("Só favoritos", self.favs_only, 6, cx));
        if let Some(handle) = &self.insp_menu_focus {
            let handle = handle.clone();
            menu = menu.track_focus(&handle);
        }
        menu
    }

    /// Algum modal já dono do teclado para a lixeira não abrir por cima?
    fn trash_blocked(&self) -> bool {
        self.dialog.is_some()
            || self.palette_open
            || self.ctx_menu.is_some()
            || self.settings_open
            || self.search_modal_open
            || self.trash_modal_open
    }

    /// Núcleo da abertura (sem janela, testável): recarrega a lixeira do
    /// serviço e pede o foco no próximo render (padrão do modal de busca).
    fn try_open_trash_modal(&mut self) -> bool {
        if self.trash_blocked() {
            return false;
        }
        self.trash_entries = self.service.borrow().trash_entries().unwrap_or_default();
        self.trash_modal_open = true;
        self.trash_focus_pending = true;
        true
    }

    fn open_trash_modal(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        self.insp_menu_close_state();
        if self.try_open_trash_modal() {
            cx.notify();
        }
    }

    /// Fechamento sem janela (testável): devolve se estava aberto.
    fn trash_close_state(&mut self) -> bool {
        let was = self.trash_modal_open;
        self.trash_modal_open = false;
        was
    }

    fn close_trash_modal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.trash_close_state() {
            self.focus_active(window, cx);
        }
        cx.notify();
    }

    /// Restaura um item da lixeira pelo serviço (volta à pasta de origem).
    pub fn service_restore_trash(&mut self, trash_name: &str) -> Result<String, String> {
        let rel = self
            .service
            .borrow_mut()
            .restore_trash(trash_name)
            .map_err(|err| service_error_message(&err))?;
        self.refresh_tree();
        self.panels.invalidate();
        self.trash_entries = self.service.borrow().trash_entries().unwrap_or_default();
        Ok(rel)
    }

    /// Exclui um item da lixeira para sempre pelo serviço.
    pub fn service_purge_trash(&mut self, trash_name: &str) -> Result<(), String> {
        self.service
            .borrow_mut()
            .purge_trash(trash_name)
            .map_err(|err| service_error_message(&err))?;
        self.trash_entries = self.service.borrow().trash_entries().unwrap_or_default();
        Ok(())
    }

    fn on_trash_restore(&mut self, trash_name: &str, _window: &mut Window, cx: &mut Context<Self>) {
        match self.service_restore_trash(trash_name) {
            Ok(rel) => self.push_toast(
                ToastKind::Success,
                "Item restaurado",
                Some(format!("{rel} voltou para o vault")),
            ),
            Err(message) => {
                self.push_toast(ToastKind::Error, "Não consegui restaurar", Some(message))
            }
        }
        cx.notify();
    }

    fn on_trash_purge(&mut self, trash_name: &str, _window: &mut Window, cx: &mut Context<Self>) {
        match self.service_purge_trash(trash_name) {
            Ok(()) => self.push_toast(
                ToastKind::Success,
                "Excluído para sempre",
                Some("A exclusão definitiva não pode ser desfeita".to_string()),
            ),
            Err(message) => {
                self.push_toast(ToastKind::Error, "Não consegui excluir", Some(message))
            }
        }
        cx.notify();
    }

    /// Teclado do modal da lixeira (foco dele): Esc fecha devolvendo o foco.
    fn on_trash_key(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if ev.keystroke.key == "escape" && self.trash_modal_open {
            self.close_trash_modal(window, cx);
        }
    }

    fn on_trash_backdrop_click(
        &mut self,
        _ev: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.close_trash_modal(window, cx);
    }

    /// Overlay modal da lixeira (inspetor v3): notas apagadas com tempo e
    /// pasta de origem, Restaurar / Excluir para sempre por linha, rodapé
    /// de aviso e estado vazio explícito. Textos nos tokens do tema.
    fn trash_modal_overlay(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<gpui::Div> {
        if !self.trash_modal_open {
            return None;
        }
        let theme = self.theme.clone();
        let backdrop_color = {
            let mut color = theme.bg;
            color.a = 0.55;
            color
        };
        let width = (window.viewport_size().width - px(48.0)).min(px(540.0));
        let now = SystemTime::now();
        let entries = self.trash_entries.clone();

        let header = div()
            .flex()
            .items_center()
            .gap(px(9.0))
            .child(Icon::Trash.element(17.0, theme.danger))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .text_size(tsz(&theme, 15.0))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(theme.strong)
                            .child("Lixeira"),
                    )
                    .child(
                        div()
                            .text_size(tsz(&theme, 12.0))
                            .text_color(theme.muted)
                            .child("Notas apagadas deste vault"),
                    ),
            )
            .child(div().flex_1())
            .child(
                div()
                    .id("trash-close-btn")
                    .size(px(30.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(7.0))
                    .cursor(CursorStyle::PointingHand)
                    .hover(|s| s.bg(theme.hover))
                    .child(Icon::Close.element(14.0, theme.muted))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _ev, window, cx| {
                            this.close_trash_modal(window, cx);
                        }),
                    ),
            );

        let mut body = div().flex().flex_col();
        if entries.is_empty() {
            body = body.child(
                div()
                    .py(px(26.0))
                    .px(px(12.0))
                    .text_size(tsz(&theme, 13.0))
                    .text_color(theme.muted)
                    .child("A lixeira está vazia. Nenhuma nota apagada por aqui."),
            );
        } else {
            let mut list = div()
                .id("nexus-gpui-trash-list")
                .max_h(px(360.0))
                .overflow_y_scroll()
                .track_scroll(&self.trash_scroll)
                .flex()
                .flex_col();
            for (i, entry) in entries.iter().enumerate() {
                let (name, subtitle) = trash_row_texts(entry, now);
                let trash_name_restore = entry.trash_name.clone();
                let trash_name_purge = entry.trash_name.clone();
                let icon = if entry.is_dir {
                    Icon::Folder
                } else {
                    Icon::File
                };
                if i > 0 {
                    list = list.child(widgets::divider(&theme));
                }
                list = list.child(
                    div()
                        .id(ElementId::Name(format!("trash-row-{i}").into()))
                        .flex()
                        .items_center()
                        .gap(px(10.0))
                        .py(px(10.0))
                        .child(icon.element(16.0, theme.muted))
                        .child(
                            div()
                                .flex_1()
                                .flex()
                                .flex_col()
                                .child(
                                    div()
                                        .text_size(tsz(&theme, 13.5))
                                        .font_weight(gpui::FontWeight::MEDIUM)
                                        .text_color(theme.text)
                                        .child(name),
                                )
                                .child(
                                    div()
                                        .text_size(tsz(&theme, 11.5))
                                        .text_color(theme.muted)
                                        .child(subtitle),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .gap(px(6.0))
                                .child(
                                    div()
                                        .id(ElementId::Name(format!("trash-restore-{i}").into()))
                                        .h(px(28.0))
                                        .flex()
                                        .items_center()
                                        .gap(px(5.0))
                                        .px(px(10.0))
                                        .rounded(px(7.0))
                                        .border_1()
                                        .border_color(theme.border)
                                        .bg(theme.hover)
                                        .cursor(CursorStyle::PointingHand)
                                        .hover(|s| {
                                            s.bg(theme.accent_soft).border_color(theme.accent_text)
                                        })
                                        .text_size(tsz(&theme, 12.0))
                                        .text_color(theme.text)
                                        .child(Icon::Restore.element(13.0, theme.muted))
                                        .child("Restaurar")
                                        .on_mouse_down(
                                            MouseButton::Left,
                                            cx.listener(move |this, _ev, window, cx| {
                                                this.on_trash_restore(
                                                    &trash_name_restore,
                                                    window,
                                                    cx,
                                                );
                                            }),
                                        ),
                                )
                                .child(
                                    div()
                                        .id(ElementId::Name(format!("trash-purge-{i}").into()))
                                        .h(px(28.0))
                                        .flex()
                                        .items_center()
                                        .gap(px(5.0))
                                        .px(px(10.0))
                                        .rounded(px(7.0))
                                        .border_1()
                                        .border_color(theme.border)
                                        .bg(theme.hover)
                                        .cursor(CursorStyle::PointingHand)
                                        .hover(|s| {
                                            s.text_color(theme.danger).border_color(theme.danger)
                                        })
                                        .text_size(tsz(&theme, 12.0))
                                        .text_color(theme.muted)
                                        .child(Icon::Trash.element(13.0, theme.muted))
                                        .child("Excluir para sempre")
                                        .on_mouse_down(
                                            MouseButton::Left,
                                            cx.listener(move |this, _ev, window, cx| {
                                                this.on_trash_purge(&trash_name_purge, window, cx);
                                            }),
                                        ),
                                ),
                        ),
                );
            }
            body = body.child(list);
        }

        let footer = div()
            .pt(px(10.0))
            .text_size(tsz(&theme, 11.5))
            .text_color(theme.muted)
            .child("Restaurar devolve a nota ao lugar de origem. Excluir para sempre não pode ser desfeito.");

        let mut card = div()
            .id("nexus-gpui-trash-modal")
            .w(width)
            .flex()
            .flex_col()
            .gap(px(10.0))
            .p(px(16.0))
            .rounded(px(14.0))
            .bg(theme.card)
            .border_1()
            .border_color(theme.border)
            .on_key_down(cx.listener(Self::on_trash_key))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|_, _, _, cx| {
                    cx.stop_propagation();
                }),
            )
            .child(header)
            .child(widgets::divider(&theme))
            .child(body)
            .child(footer);
        if let Some(handle) = &self.trash_focus {
            let handle = handle.clone();
            card = card.track_focus(&handle);
        }
        Some(
            div()
                .absolute()
                .inset_0()
                .bg(backdrop_color)
                .flex()
                .justify_center()
                .items_start()
                .pt(px(72.0))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(Self::on_trash_backdrop_click),
                )
                .child(card),
        )
    }

    /// Dev para captura (`--trash-modal`): semeia três itens na lixeira do
    /// vault demo (nomes/tempos do protótipo) e abre o modal.
    pub fn set_initial_trash_modal(&mut self) {
        let trash_dir = self.vault_root.join(".nexus").join("trash");
        let _ = std::fs::remove_dir_all(&trash_dir);
        let _ = std::fs::create_dir_all(&trash_dir);
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let seed: [(&str, &str, u64); 3] = [
            ("receita-antiga.md", "receita-antiga.md", 2 * 86_400),
            ("rascunho-viagem.md", "rascunho-viagem.md", 5 * 86_400),
            (
                "mercado/lista-mercado-2024.md",
                "lista-mercado-2024.md",
                12 * 86_400,
            ),
        ];
        let mut index = String::from("{\n");
        let mut first = true;
        for (original, base, ago_secs) in seed {
            let stamp = now.saturating_sub(ago_secs);
            let trash_name = format!("{stamp}-{base}");
            let _ = std::fs::write(trash_dir.join(&trash_name), "# Nota apagada (demo)\n");
            if !first {
                index.push_str(",\n");
            }
            first = false;
            index.push_str(&format!(
                "  \"{trash_name}\": {{\"original_rel\": \"{original}\", \"trashed_at\": {stamp}}}"
            ));
        }
        index.push_str("\n}\n");
        let _ = std::fs::write(trash_dir.join("index.json"), index);
        self.trash_modal_open = true;
        self.trash_focus_pending = true;
        self.trash_entries = self.service.borrow().trash_entries().unwrap_or_default();
    }

    /// Dev para captura (`--inspector-menu`): menu de opções aberto sobre
    /// o vault demo, para a captura mostrar ordenação e toggles.
    pub fn set_initial_insp_menu(&mut self) {
        self.insp_menu_open = true;
        self.insp_menu_focus_pending = true;
    }

    // ---------- Settings (§2.10, fatia 10)

    /// Algum modal dono do teclado além das próprias Settings?
    fn settings_blocked(&self) -> bool {
        self.dialog.is_some()
            || self.palette_open
            || self.ctx_menu.is_some()
            || self.search_modal_open
            || self.trash_modal_open
    }

    /// Núcleo da abertura (sem janela, testável): ressincroniza o espelho e
    /// os drafts do serviço (a palette pode ter trocado o tema entretanto).
    fn try_open_settings(&mut self, return_focus: Option<FocusHandle>) -> bool {
        if self.settings_blocked() || self.settings_open {
            return false;
        }
        // Página central (sidebar v2): abrir dispensa grafo/assistente
        // antes de registrar o foco de retorno.
        self.dismiss_settings_and_assistant();
        self.graph_open = false;
        self.graph_drag = None;
        self.settings_working =
            settings_from_applied(&self.service.borrow().settings().clone(), &self.theme);
        self.settings_ui.resync(&self.settings_working);
        self.settings_return_focus = return_focus;
        self.settings_open = true;
        self.settings_focus_pending = true;
        true
    }

    fn open_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let return_focus = window.focused(cx);
        if self.try_open_settings(return_focus) {
            cx.notify();
        }
    }

    /// Ctrl+comma alterna (como o `show_settings` do egui).
    fn on_open_settings(&mut self, _: &OpenSettings, window: &mut Window, cx: &mut Context<Self>) {
        if self.settings_open {
            self.close_settings(window, cx);
        } else {
            self.open_settings(window, cx);
        }
    }

    /// Dev para captura (`--settings=<aba>`, fatia 10): tela aberta já na
    /// aba pedida.
    pub fn set_initial_settings(&mut self, tab: SettingsTab) {
        self.initial_settings = Some(tab);
    }

    fn apply_initial_settings(&mut self, tab: SettingsTab) {
        self.dismiss_graph_and_settings();
        self.settings_working =
            settings_from_applied(&self.service.borrow().settings().clone(), &self.theme);
        self.settings_ui.tab = tab;
        self.settings_ui.resync(&self.settings_working);
        self.settings_open = true;
        self.settings_focus_pending = true;
    }

    /// Fechamento sem janela (testável): fecha e devolve quem tinha o foco.
    /// Drafts não confirmados se perdem (a reabertura ressincroniza).
    fn settings_close_state(&mut self) -> Option<FocusHandle> {
        self.settings_open = false;
        self.settings_ui.active_field = None;
        self.settings_return_focus.take()
    }

    fn close_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.settings_close_state() {
            Some(handle) => window.focus(&handle, cx),
            None => self.focus_active(window, cx),
        }
        cx.notify();
    }

    /// A ÚNICA escrita de settings da tela: pelo serviço (§3.6). No vault
    /// de demonstração o espelho anda em memória sem tocar o perfil real
    /// (mesma regra do toggle de tema da palette).
    fn persist_working_settings(&mut self) -> bool {
        if self.demo_vault {
            return true;
        }
        let working = self.settings_working.clone();
        let result = self.service.borrow_mut().save_settings(&working);
        match result {
            Ok(()) => true,
            Err(err) => {
                eprintln!("nexus-gpui: falha ao salvar as configurações: {err:?}");
                self.push_toast(
                    ToastKind::Error,
                    "Não consegui salvar as configurações",
                    Some(service_error_message(&err)),
                );
                false
            }
        }
    }

    /// Propaga os tokens correntes às abas abertas (tema/acento/escala).
    fn propagate_theme_to_tabs(&mut self, cx: &mut Context<Self>) {
        let theme = self.theme.clone();
        for tab in &self.tabs {
            let view = tab.view.clone();
            view.update(cx, |view, cx| view.set_theme(theme.clone(), cx));
        }
        cx.notify();
    }

    // Núcleos das mudanças (sem janela, na forma do toggle de tema da
    // palette): mutam o espelho, persistem pelo serviço na hora do gesto e
    // reaplicam os tokens da casca. Os wrappers com `cx` propagam às abas.

    fn settings_set_theme_dark_core(&mut self, dark: bool) {
        if (self.settings_working.theme == ThemeMode::Dark) == dark {
            return;
        }
        self.settings_working.theme = if dark {
            ThemeMode::Dark
        } else {
            ThemeMode::Light
        };
        self.theme = self.theme_from_settings(&self.settings_working);
        self.persist_working_settings();
    }

    fn settings_set_theme_dark(&mut self, dark: bool, cx: &mut Context<Self>) {
        self.settings_set_theme_dark_core(dark);
        self.propagate_theme_to_tabs(cx);
    }

    fn settings_set_accent_core(&mut self, idx: usize) {
        if idx >= ACCENTS.len() || self.settings_working.accent == idx {
            return;
        }
        self.settings_working.accent = idx;
        self.theme = self.theme_from_settings(&self.settings_working);
        self.persist_working_settings();
    }

    fn settings_set_accent(&mut self, idx: usize, cx: &mut Context<Self>) {
        self.settings_set_accent_core(idx);
        self.propagate_theme_to_tabs(cx);
    }

    fn settings_set_font_size_core(&mut self, value: f32) {
        let value = crate::settings::clamp_font_size(value);
        if (value - self.settings_working.font_size).abs() < f32::EPSILON {
            return;
        }
        self.settings_working.font_size = value;
        self.theme = self.theme_from_settings(&self.settings_working);
        self.persist_working_settings();
    }

    fn settings_set_font_size(&mut self, value: f32, cx: &mut Context<Self>) {
        self.settings_set_font_size_core(value);
        self.propagate_theme_to_tabs(cx);
    }

    fn settings_set_reading_core(&mut self, value: f32) {
        let value = crate::settings::clamp_reading_size(value);
        if (value - self.settings_working.reading_size).abs() < f32::EPSILON {
            return;
        }
        self.settings_working.reading_size = value;
        self.persist_working_settings();
    }

    fn settings_set_reading(&mut self, value: f32, cx: &mut Context<Self>) {
        self.settings_set_reading_core(value);
        let reading = self.settings_working.reading_size;
        for tab in &self.tabs {
            let view = tab.view.clone();
            view.update(cx, |editor, cx| editor.set_reading_size(reading, cx));
        }
        cx.notify();
    }

    /// Autosave: nesta fatia só persiste (o motor é da §2.12) — nunca finge
    /// que autosalva (tabela `FIELD_STATUS` em `settings.rs`).
    fn settings_set_autosave_core(&mut self, value: u64) {
        let value = crate::settings::clamp_autosave_ms(value);
        if value == self.settings_working.autosave_ms {
            return;
        }
        self.settings_working.autosave_ms = value;
        self.persist_working_settings();
    }

    /// Commit das pastas contra o espelho; persiste o que tiver válido
    /// (campo inválido não escreve nada — regra no modelo puro).
    fn settings_commit_folders_core(&mut self) -> Result<(), FolderField> {
        let mut working = self.settings_working.clone();
        let result = self.settings_ui.commit_all(&mut working);
        self.settings_working = working;
        self.persist_working_settings();
        result
    }

    /// Commit com gesto: inválido vira erro visível no campo + toast (o
    /// `show_toast` de erro do egui, com o mesmo texto).
    fn settings_commit_folders(&mut self, cx: &mut Context<Self>) -> bool {
        match self.settings_commit_folders_core() {
            Ok(()) => {
                cx.notify();
                true
            }
            Err(field) => {
                let message = self
                    .settings_ui
                    .error(field)
                    .unwrap_or(crate::settings::FOLDER_ERROR)
                    .to_string();
                self.push_toast(ToastKind::Error, message, None);
                cx.notify();
                false
            }
        }
    }

    /// kind: 0 = fonte da interface, 1 = leitura, 2 = autosave_ms.
    fn on_settings_step(&mut self, kind: u8, dir: i32, cx: &mut Context<Self>) {
        match kind {
            0 => {
                let v = crate::settings::step_font_size(self.settings_working.font_size, dir);
                self.settings_set_font_size(v, cx);
            }
            1 => {
                let v = crate::settings::step_reading_size(self.settings_working.reading_size, dir);
                self.settings_set_reading(v, cx);
            }
            _ => {
                let v = crate::settings::step_autosave_ms(self.settings_working.autosave_ms, dir);
                self.settings_set_autosave_core(v);
                cx.notify();
            }
        }
    }

    fn on_settings_tab_click(
        &mut self,
        tab: SettingsTab,
        _ev: &MouseDownEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if tab == self.settings_ui.tab {
            return;
        }
        // Sair da aba Geral confirma as pastas (o lost_focus do egui);
        // inválido mostra o erro e a tela fica na aba.
        if self.settings_ui.tab == SettingsTab::General && !self.settings_commit_folders(cx) {
            return;
        }
        self.settings_ui.tab = tab;
        self.settings_ui.active_field = None;
        cx.notify();
    }

    fn on_settings_field_click(
        &mut self,
        field: FolderField,
        _ev: &MouseDownEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.settings_ui.active_field = Some(field);
        cx.notify();
    }

    /// Teclado da tela (foco do cartão): Esc fecha devolvendo o foco,
    /// Tab/Shift+Tab cicla a aba (confirmando as pastas ao sair da Geral),
    /// Enter confirma o campo ativo e o resto digita no draft dele — com
    /// Ctrl/Alt/Plataforma, nada vaza para o editor.
    fn on_settings_key(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if !self.settings_open {
            return;
        }
        let ks = &ev.keystroke;
        if ks.modifiers.control || ks.modifiers.alt || ks.modifiers.platform {
            return;
        }
        match ks.key.as_str() {
            "escape" => self.close_settings(window, cx),
            "tab" => {
                if self.settings_ui.tab == SettingsTab::General && !self.settings_commit_folders(cx)
                {
                    return;
                }
                self.settings_ui.tab = self.settings_ui.tab.cycle(!ks.modifiers.shift);
                self.settings_ui.active_field = None;
                cx.notify();
            }
            "enter" => {
                if self.settings_ui.active_field.is_some() {
                    self.settings_commit_folders(cx);
                }
            }
            _ => {
                if let Some(field) = self.settings_ui.active_field {
                    let (draft, cursor) = self.settings_ui.draft_mut(field);
                    apply_text_key(draft, cursor, ev);
                    self.settings_ui.set_error(field, None);
                    cx.notify();
                }
            }
        }
    }

    fn settings_step_button(
        &self,
        id: &'static str,
        glyph: &'static str,
        kind: u8,
        dir: i32,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> impl gpui::IntoElement {
        div()
            .id(id)
            .w(px(28.0))
            .h(px(28.0))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(8.0))
            .border_1()
            .border_color(theme.border)
            .bg(theme.panel)
            .hover(|this| this.bg(theme.hover))
            .cursor(CursorStyle::PointingHand)
            .text_size(tsz(theme, 14.0))
            .text_color(theme.strong)
            .child(glyph)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _ev, _window, cx| this.on_settings_step(kind, dir, cx)),
            )
    }

    /// Campo de pasta da aba Geral (o `folder_field` do egui): draft com
    /// cursor quando ativo, erro visível embaixo quando o commit falhou.
    fn settings_folder_field(
        &self,
        field: FolderField,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> impl gpui::IntoElement {
        let active = self.settings_ui.active_field == Some(field);
        let draft = self.settings_ui.draft(field);
        let cursor = match field {
            FolderField::Daily => self.settings_ui.daily_cursor.min(draft.len()),
            FolderField::Templates => self.settings_ui.templates_cursor.min(draft.len()),
        };
        let shown = if active {
            format!("{}▍{}", &draft[..cursor], &draft[cursor..])
        } else {
            draft.to_string()
        };
        let id = match field {
            FolderField::Daily => "settings-field-daily",
            FolderField::Templates => "settings-field-templates",
        };
        let mut out = div()
            .id(id)
            .w_full()
            .px(px(10.0))
            .py(px(7.0))
            .rounded(px(8.0))
            .border_1()
            .border_color(if active { theme.accent } else { theme.border })
            .bg(theme.panel)
            .cursor(CursorStyle::IBeam)
            .text_size(tsz(theme, 13.0))
            .text_color(theme.text)
            .child(shown)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, ev, window, cx| {
                    this.on_settings_field_click(field, ev, window, cx)
                }),
            );
        if let Some(err) = self.settings_ui.error(field) {
            out = out.child(
                div()
                    .mt(px(4.0))
                    .text_size(tsz(theme, 11.0))
                    .text_color(theme.danger)
                    .child(err.to_string()),
            );
        }
        out
    }

    /// Página central das Settings (§2.10, sidebar v2): ocupa o centro
    /// no lugar do editor (a aba da nota continua lá), com exatamente
    /// os mesmos campos do antigo modal — 3 abas fiéis ao egui e
    /// aplicação imediata de cada gesto (salva pelo serviço na hora).
    /// Esc/botão de volta à nota devolvem o foco ao editor.
    fn settings_page(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl gpui::IntoElement {
        let theme = self.theme.clone();
        let width = (window.viewport_size().width - px(48.0)).min(px(680.0));
        let working = self.settings_working.clone();
        let dark_now = working.theme == ThemeMode::Dark;
        let tab = self.settings_ui.tab;

        let section = |label: &'static str, theme: &Theme| {
            div()
                .text_size(tsz(theme, 13.0))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(theme.strong)
                .child(label)
        };

        let back_label = self
            .active_tab()
            .map(|tab| tab.title.clone())
            .unwrap_or_else(|| "Voltar ao editor".to_string());
        let header = div()
            .flex()
            .items_center()
            .gap(px(8.0))
            .child(
                div()
                    .text_size(tsz(&theme, 15.0))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(theme.strong)
                    .child("Configurações"),
            )
            .child(div().flex_1())
            .child(
                div()
                    .id("settings-back-to-note")
                    .h(px(28.0))
                    .px(px(10.0))
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .rounded(px(7.0))
                    .border_1()
                    .border_color(theme.border_soft)
                    .bg(theme.panel)
                    .text_size(tsz(&theme, 12.0))
                    .text_color(theme.muted)
                    .cursor(CursorStyle::PointingHand)
                    .hover(|this| this.bg(theme.hover))
                    .child(Icon::ArrowLeft.element(13.0, theme.muted))
                    .child(back_label)
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _ev, window, cx| {
                            this.close_settings(window, cx);
                        }),
                    ),
            )
            .child(widgets::kbd("ESC", &theme));

        let mut tabs_row = div().flex().items_center().gap(px(8.0));
        for tab_kind in [
            SettingsTab::Appearance,
            SettingsTab::Editor,
            SettingsTab::General,
        ] {
            let active = tab == tab_kind;
            tabs_row = tabs_row.child(
                div()
                    .id(ElementId::Name(format!("settings-tab-{tab_kind:?}").into()))
                    .h(px(32.0))
                    .px(px(12.0))
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .rounded(px(8.0))
                    .border_1()
                    .border_color(if active { theme.border } else { theme.panel })
                    .bg(if active {
                        theme.accent_soft
                    } else {
                        theme.panel
                    })
                    .hover(|this| this.bg(theme.hover))
                    .cursor(CursorStyle::PointingHand)
                    .text_size(tsz(&theme, 12.0))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(if active { theme.strong } else { theme.muted })
                    .child(tab_kind.label())
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, ev, window, cx| {
                            this.on_settings_tab_click(tab_kind, ev, window, cx)
                        }),
                    ),
            );
        }

        let mut body = div().flex().flex_col().gap(px(16.0)).pt(px(4.0));
        match tab {
            SettingsTab::Appearance => {
                let mut theme_row = div().flex().items_center().gap(px(8.0));
                for (dark, label) in [(true, "Escuro"), (false, "Claro")] {
                    let active = dark_now == dark;
                    theme_row = theme_row.child(
                        div()
                            .id(ElementId::Name(format!("settings-theme-{label}").into()))
                            .h(px(32.0))
                            .px(px(14.0))
                            .flex()
                            .items_center()
                            .rounded(px(8.0))
                            .border_1()
                            .border_color(theme.border_soft)
                            .bg(if active {
                                theme.accent_soft
                            } else {
                                theme.panel
                            })
                            .hover(|this| this.bg(theme.hover))
                            .cursor(CursorStyle::PointingHand)
                            .text_size(tsz(&theme, 13.0))
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .text_color(if active { theme.strong } else { theme.muted })
                            .child(label)
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, _ev, _window, cx| {
                                    this.settings_set_theme_dark(dark, cx)
                                }),
                            ),
                    );
                }
                body = body
                    .child(section("Tema", &theme))
                    .child(theme_row)
                    .child(section("Acento", &theme));
                let mut accents = div().flex().flex_col().gap(px(6.0));
                for (idx, (name, _hex)) in ACCENTS.iter().enumerate() {
                    let selected = working.accent == idx;
                    let dot = Theme::new(dark_now, idx).accent;
                    accents = accents.child(
                        div()
                            .id(ElementId::Name(format!("settings-accent-{idx}").into()))
                            .w_full()
                            .h(px(36.0))
                            .px(px(10.0))
                            .flex()
                            .items_center()
                            .gap(px(10.0))
                            .rounded(px(8.0))
                            .border_1()
                            .border_color(if selected {
                                theme.border
                            } else {
                                theme.border_soft
                            })
                            .bg(if selected {
                                theme.accent_soft
                            } else {
                                theme.card
                            })
                            .hover(|this| this.bg(theme.hover))
                            .cursor(CursorStyle::PointingHand)
                            .child(
                                div()
                                    .size(px(14.0))
                                    .flex_shrink(0.0)
                                    .rounded(px(7.0))
                                    .bg(dot),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .text_size(tsz(&theme, 13.0))
                                    .text_color(theme.text)
                                    .child(*name),
                            )
                            .child(if selected {
                                div()
                                    .text_size(tsz(&theme, 13.0))
                                    .text_color(theme.accent_text)
                                    .child("✓")
                            } else {
                                div()
                            })
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, _ev, _window, cx| {
                                    this.settings_set_accent(idx, cx)
                                }),
                            ),
                    );
                }
                body = body
                    .child(accents)
                    .child(section("Tamanho da fonte da interface", &theme))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.0))
                            .child(self.settings_step_button(
                                "settings-font-minus",
                                "−",
                                0,
                                -1,
                                &theme,
                                cx,
                            ))
                            .child(
                                div()
                                    .text_size(tsz(&theme, 13.0))
                                    .text_color(theme.text)
                                    .child(
                                        format!("{:.1} pt", working.font_size).replace('.', ","),
                                    ),
                            )
                            .child(self.settings_step_button(
                                "settings-font-plus",
                                "+",
                                0,
                                1,
                                &theme,
                                cx,
                            ))
                            .child(
                                div()
                                    .text_size(tsz(&theme, 11.0))
                                    .text_color(theme.faint)
                                    .child("(10–24)"),
                            ),
                    );
            }
            SettingsTab::Editor => {
                body = body
                    .child(section("Tamanho da fonte de leitura", &theme))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.0))
                            .child(self.settings_step_button(
                                "settings-reading-minus",
                                "−",
                                1,
                                -1,
                                &theme,
                                cx,
                            ))
                            .child(
                                div()
                                    .text_size(tsz(&theme, 13.0))
                                    .text_color(theme.text)
                                    .child(format!(
                                        "{:.1} pt",
                                        working.reading_size
                                    )
                                    .replace('.', ",")),
                            )
                            .child(self.settings_step_button(
                                "settings-reading-plus",
                                "+",
                                1,
                                1,
                                &theme,
                                cx,
                            ))
                            .child(
                                div()
                                    .text_size(tsz(&theme, 11.0))
                                    .text_color(theme.faint)
                                    .child("(10–30)"),
                            ),
                    )
                    .child(section("Autosave (ms)", &theme))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.0))
                            .child(self.settings_step_button(
                                "settings-autosave-minus",
                                "−",
                                2,
                                -1,
                                &theme,
                                cx,
                            ))
                            .child(
                                div()
                                    .text_size(tsz(&theme, 13.0))
                                    .text_color(theme.text)
                                    .child(working.autosave_ms.to_string()),
                            )
                            .child(self.settings_step_button(
                                "settings-autosave-plus",
                                "+",
                                2,
                                1,
                                &theme,
                                cx,
                            ))
                            .child(
                                div()
                                    .text_size(tsz(&theme, 11.0))
                                    .text_color(theme.faint)
                                    .child("(300–10000)"),
                            ),
                    )
                    .child(
                        div()
                            .text_size(tsz(&theme, 11.0))
                            .text_color(theme.muted)
                            .child(
                                "O disparo automático chega na fatia de conflito/recovery (§2.12); aqui o valor só salva e volta do disco.",
                            ),
                    );
            }
            SettingsTab::General => {
                body = body
                    .child(section("Vault atual", &theme))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(2.0))
                            .child(
                                div()
                                    .text_size(tsz(&theme, 13.0))
                                    .text_color(theme.text)
                                    .child(self.vault_name.clone()),
                            )
                            .child(
                                div()
                                    .text_size(tsz(&theme, 11.0))
                                    .text_color(theme.muted)
                                    .child(one_line_truncate(
                                        &self.vault_root.display().to_string(),
                                        64,
                                    )),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(6.0))
                            .child(section(FolderField::Daily.label(), &theme))
                            .child(self.settings_folder_field(FolderField::Daily, &theme, cx)),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(6.0))
                            .child(section(FolderField::Templates.label(), &theme))
                            .child(self.settings_folder_field(FolderField::Templates, &theme, cx)),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(4.0))
                            .child(section("Sobre", &theme))
                            .child(
                                div()
                                    .text_size(tsz(&theme, 12.0))
                                    .text_color(theme.text)
                                    .child("NEXUS — sistema de conhecimento pessoal local-first"),
                            )
                            .child(
                                div()
                                    .text_size(tsz(&theme, 11.0))
                                    .text_color(theme.faint)
                                    .child("Versão 0.1.0 — Linux desktop, local-first"),
                            ),
                    );
            }
        }

        let footer = div()
            .flex()
            .items_center()
            .gap(px(6.0))
            .child(widgets::kbd("Enter", &theme))
            .child(
                div()
                    .text_size(tsz(&theme, 11.0))
                    .text_color(theme.muted)
                    .child("confirmar pasta"),
            )
            .child(widgets::kbd("Esc", &theme))
            .child(
                div()
                    .text_size(tsz(&theme, 11.0))
                    .text_color(theme.muted)
                    .child("fechar"),
            )
            .child(div().flex_1())
            .child(
                div()
                    .text_size(tsz(&theme, 11.0))
                    .text_color(theme.faint)
                    .child("Salvar: imediato, pelo serviço"),
            );

        let mut card = div()
            .id("nexus-gpui-settings")
            .w(width)
            .flex()
            .flex_col()
            .gap(px(10.0))
            .p(px(16.0))
            .rounded(px(12.0))
            .bg(theme.card)
            .border_1()
            .border_color(theme.border)
            .on_key_down(cx.listener(Self::on_settings_key))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|_, _, _, cx| {
                    cx.stop_propagation();
                }),
            )
            .child(header)
            .child(tabs_row)
            .child(widgets::divider(&theme))
            .child(body)
            .child(widgets::divider(&theme))
            .child(footer);
        if let Some(handle) = &self.settings_focus {
            let handle = handle.clone();
            card = card.track_focus(&handle);
        }
        div()
            .id("nexus-gpui-settings-scroll")
            .flex_1()
            .w_full()
            .overflow_y_scroll()
            .track_scroll(&self.settings_scroll)
            .flex()
            .justify_center()
            .items_start()
            .px(px(24.0))
            .py(px(20.0))
            .bg(theme.bg)
            .child(card)
    }

    /// Assistente/chat central (sidebar v2): ocupa o centro no lugar
    /// do editor, como grafo/config. Hoje não existe serviço de
    /// agente, então a view é só o estado honesto de indisponibilidade
    /// (o antigo toast do rail) — sem campo de digitar nem conversa
    /// fingida. Voltar/Esc/aba da nota retomam o editor intacto.
    fn assistant_view(
        &mut self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl gpui::IntoElement {
        let theme = self.theme.clone();
        let back_label = self
            .active_tab()
            .map(|tab| tab.title.clone())
            .unwrap_or_else(|| "Voltar ao editor".to_string());
        let header = div()
            .flex()
            .items_center()
            .gap(px(8.0))
            .child(
                div()
                    .size(px(32.0))
                    .flex_shrink_0()
                    .rounded(px(8.0))
                    .bg(theme.accent_soft)
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(Icon::Sparkles.element(16.0, theme.accent_text)),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .text_size(tsz(&theme, 15.0))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(theme.strong)
                            .child("Assistente"),
                    )
                    .child(
                        div()
                            .text_size(tsz(&theme, 11.0))
                            .text_color(theme.muted)
                            .child("A nota continua na sua aba — nada se perde aqui"),
                    ),
            )
            .child(div().flex_1())
            .child(
                div()
                    .id("assistant-back-to-note")
                    .h(px(28.0))
                    .px(px(10.0))
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .rounded(px(7.0))
                    .border_1()
                    .border_color(theme.border_soft)
                    .bg(theme.panel)
                    .text_size(tsz(&theme, 12.0))
                    .text_color(theme.muted)
                    .cursor(CursorStyle::PointingHand)
                    .hover(|this| this.bg(theme.hover))
                    .child(Icon::ArrowLeft.element(13.0, theme.muted))
                    .child(back_label)
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _ev, window, cx| {
                            this.close_assistant(window, cx);
                        }),
                    ),
            );
        let mut root = div()
            .id("nexus-gpui-assistant")
            .flex_1()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(16.0))
            .px(px(24.0))
            .py(px(20.0))
            .bg(theme.bg)
            .on_key_down(cx.listener(Self::on_assistant_key))
            .child(header)
            .child(
                div()
                    .flex_1()
                    .w_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        div()
                            .w(px(480.0))
                            .rounded(px(12.0))
                            .border_1()
                            .border_color(theme.border_soft)
                            .bg(theme.card)
                            .px(px(16.0))
                            .py(px(12.0))
                            .child(widgets::empty_state(
                                Icon::Sparkles,
                                "Assistente não disponível",
                                "Ainda não há conversa com o agente neste app. \
                                 Quando ele existir, a conversa abre aqui no centro \
                                 e a nota continua na sua aba.",
                                &theme,
                            )),
                    ),
            );
        if let Some(handle) = &self.assistant_focus {
            let handle = handle.clone();
            root = root.track_focus(&handle);
        }
        root
    }

    // ---------- menu de contexto da árvore (§2.3)

    pub fn service_duplicate(&mut self, rel: &str) -> Result<String, String> {
        self.service
            .borrow_mut()
            .duplicate_item(rel)
            .map_err(|err| service_error_message(&err))
    }

    fn open_ctx_menu(
        &mut self,
        rel: &str,
        is_dir: bool,
        anchor: (f32, f32),
        cx: &mut Context<Self>,
    ) {
        self.ctx_menu = Some(CtxMenuState::new(rel, is_dir, anchor));
        self.ctx_focus_pending = true;
        cx.notify();
    }

    /// Dev para captura (`--ctx-menu`): menu sobre a nota de demonstração.
    pub fn set_initial_ctx_menu(&mut self) {
        self.ctx_menu = Some(CtxMenuState::new("receitas.md", false, (30.0, 170.0)));
        self.ctx_focus_pending = true;
    }

    fn close_ctx_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.ctx_menu.take().is_some() {
            self.ensure_sidebar_focus(window, cx);
            cx.notify();
        }
    }

    /// Dispara a operação do item: diálogos abrem sobre o alvo; duplicar e
    /// favoritar resolvem na hora (serviço + toast, textos do egui).
    fn activate_ctx_item(&mut self, item: CtxItem, window: &mut Window, cx: &mut Context<Self>) {
        let Some(menu) = self.ctx_menu.take() else {
            return;
        };
        match action_for(item) {
            CtxAction::OpenRename => {
                self.open_dialog(DialogState::rename(&menu.rel, menu.is_dir), cx)
            }
            CtxAction::OpenMove => {
                let mut dirs = Vec::new();
                collect_dir_rels(&self.tree, &mut dirs);
                self.open_dialog(DialogState::move_(&menu.rel, menu.is_dir, dirs), cx)
            }
            CtxAction::OpenTrash => {
                self.open_dialog(DialogState::trash(&menu.rel, menu.is_dir), cx)
            }
            CtxAction::ToggleFavorite => {
                self.toggle_favorite_rel(&menu.rel, cx);
            }
            CtxAction::Duplicate => match self.service_duplicate(&menu.rel) {
                Ok(new_rel) => {
                    self.refresh_tree();
                    self.push_toast(ToastKind::Success, "Nota duplicada", Some(new_rel));
                    self.persist_workspace(cx);
                    self.ensure_sidebar_focus(window, cx);
                    cx.notify();
                }
                Err(message) => {
                    self.push_toast(ToastKind::Error, "Não foi possível duplicar", Some(message));
                    self.ensure_sidebar_focus(window, cx);
                    cx.notify();
                }
            },
        }
    }

    fn on_ctx_key(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(menu) = self.ctx_menu.clone() else {
            return;
        };
        let items = menu.items(self.is_favorite_rel(&menu.rel));
        match ev.keystroke.key.as_str() {
            "escape" => self.close_ctx_menu(window, cx),
            "up" => {
                if let Some(current) = &mut self.ctx_menu {
                    current.nav.handle_key(items.len(), ListNavKey::Up, true);
                }
                cx.notify();
            }
            "down" => {
                if let Some(current) = &mut self.ctx_menu {
                    current.nav.handle_key(items.len(), ListNavKey::Down, true);
                }
                cx.notify();
            }
            "home" => {
                if let Some(current) = &mut self.ctx_menu {
                    current.nav.handle_key(items.len(), ListNavKey::Home, true);
                }
                cx.notify();
            }
            "end" => {
                if let Some(current) = &mut self.ctx_menu {
                    current.nav.handle_key(items.len(), ListNavKey::End, true);
                }
                cx.notify();
            }
            "enter" => {
                if let Some((item, _, _)) = items.get(menu.nav.selected()) {
                    let item = *item;
                    self.activate_ctx_item(item, window, cx);
                }
            }
            _ => {}
        }
    }

    /// Pintura do menu (§2.3): cartão ancorado no clique (preso à janela),
    /// backdrop fecha ao clicar fora; ↑↓+Enter pelo ListNav embutido.
    fn ctx_menu_overlay(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<gpui::Div> {
        let menu = self.ctx_menu.clone()?;
        let theme = self.theme.clone();
        let items = menu.items(self.is_favorite_rel(&menu.rel));
        let viewport = window.viewport_size();
        let view_w = f32::from(viewport.width);
        let view_h = f32::from(viewport.height);
        let menu_w = 212.0;
        let menu_h = 12.0 + items.len() as f32 * 30.0 + 8.0;
        let x = menu.anchor.0.clamp(6.0, (view_w - menu_w - 6.0).max(6.0));
        let y = menu.anchor.1.clamp(6.0, (view_h - menu_h - 6.0).max(6.0));
        let selected = menu.nav.selected();

        let mut card = div()
            .id("nexus-gpui-ctx-menu")
            .absolute()
            .left(px(x))
            .top(px(y))
            .w(px(menu_w))
            .flex()
            .flex_col()
            .gap(px(2.0))
            .p(px(6.0))
            .rounded(px(10.0))
            .bg(theme.card)
            .border_1()
            .border_color(theme.border)
            .on_key_down(cx.listener(Self::on_ctx_key));
        for (idx, (item, icon, label)) in items.into_iter().enumerate() {
            if item == CtxItem::Trash && idx > 0 {
                card = card.child(div().h(px(1.0)).bg(theme.border_soft));
            }
            let is_selected = idx == selected;
            let is_trash = item == CtxItem::Trash;
            let fg = if is_trash {
                theme.danger
            } else if is_selected {
                theme.accent_text
            } else {
                theme.text
            };
            card = card.child(
                div()
                    .h(px(30.0))
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .px(px(8.0))
                    .rounded(px(6.0))
                    .cursor(CursorStyle::PointingHand)
                    .bg(if is_selected {
                        theme.accent_soft
                    } else {
                        theme.card
                    })
                    .hover(|s| s.bg(theme.hover))
                    .text_size(tsz(&theme, 12.5))
                    .text_color(fg)
                    .child(icon.element(14.0, fg))
                    .child(label)
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _ev, window, cx| {
                            this.activate_ctx_item(item, window, cx)
                        }),
                    ),
            );
        }
        if let Some(handle) = &self.ctx_focus {
            let handle = handle.clone();
            card = card.track_focus(&handle);
        }
        Some(
            div()
                .absolute()
                .inset_0()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _ev, window, cx| {
                        if this.ctx_menu.is_some() {
                            this.close_ctx_menu(window, cx);
                        }
                    }),
                )
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(|this, _ev, window, cx| {
                        if this.ctx_menu.is_some() {
                            this.close_ctx_menu(window, cx);
                        }
                    }),
                )
                .child(card),
        )
    }

    /// Pintura do diálogo modal (§2.11): backdrop que engole cliques +
    /// cartão central (título, campo/seletores, confirmar/cancelar).
    fn dialog_overlay(&mut self, cx: &mut Context<Self>) -> Option<gpui::Div> {
        let dialog = self.dialog.clone()?;
        let theme = self.theme.clone();
        let backdrop = {
            let mut color = theme.bg;
            color.a = 0.72;
            color
        };
        let cursor = dialog.cursor.min(dialog.value.len());
        let field_text = format!("{}▍{}", &dialog.value[..cursor], &dialog.value[cursor..]);

        let mut card = div()
            .id("nexus-gpui-dialog")
            .w(px(380.0))
            .flex()
            .flex_col()
            .gap(px(10.0))
            .p(px(20.0))
            .rounded(px(12.0))
            .bg(theme.card)
            .border_1()
            .border_color(theme.border)
            .on_key_down(cx.listener(Self::on_dialog_key))
            .child(
                div()
                    .text_size(tsz(&theme, 16.0))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(theme.strong)
                    .child(dialog.title()),
            );
        if let Some(hint) = dialog.hint() {
            card = card.child(
                div()
                    .text_size(tsz(&theme, 11.0))
                    .text_color(theme.muted)
                    .child(hint),
            );
        }
        if let Some(consequence) = dialog.consequence() {
            card = card.child(
                div()
                    .text_size(tsz(&theme, 11.0))
                    .text_color(theme.muted)
                    .child(consequence),
            );
        }
        if let Some(label) = dialog.field_label() {
            card = card.child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .child(
                        div()
                            .text_size(tsz(&theme, 12.0))
                            .text_color(theme.muted)
                            .child(label),
                    )
                    .child(
                        div()
                            .id("dialog-field")
                            .h(px(36.0))
                            .w_full()
                            .flex()
                            .items_center()
                            .px(px(12.0))
                            .rounded(px(8.0))
                            .bg(theme.panel)
                            .border_1()
                            .border_color(theme.border)
                            .text_size(tsz(&theme, 13.0))
                            .text_color(theme.text)
                            .child(field_text),
                    ),
            );
        }
        // Seletor de template (nova nota com modelos no vault).
        if matches!(dialog.kind, crate::dialog::DialogKind::NewNote { .. })
            && !dialog.templates.is_empty()
        {
            let mut list = div()
                .id("dialog-template-list")
                .max_h(px(120.0))
                .overflow_y_scroll()
                .track_scroll(&self.dialog_scroll)
                .flex()
                .flex_col()
                .gap(px(2.0));
            let mut options: Vec<(Option<String>, String)> =
                vec![(None, "Nenhuma (nota vazia)".to_string())];
            for (rel, label) in &dialog.templates {
                options.push((Some(rel.clone()), label.clone()));
            }
            for (value, label) in options {
                let selected = dialog.template == value;
                list = list.child(
                    div()
                        .h(px(28.0))
                        .flex()
                        .items_center()
                        .px(px(8.0))
                        .rounded(px(6.0))
                        .cursor(CursorStyle::PointingHand)
                        .bg(if selected {
                            theme.accent_soft
                        } else {
                            theme.card
                        })
                        .hover(|s| s.bg(theme.hover))
                        .text_size(tsz(&theme, 12.0))
                        .text_color(if selected {
                            theme.accent_text
                        } else {
                            theme.text
                        })
                        .child(label)
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _ev, _window, cx| {
                                this.set_dialog_template(value.clone(), cx)
                            }),
                        ),
                );
            }
            card = card.child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .child(
                        div()
                            .text_size(tsz(&theme, 12.0))
                            .text_color(theme.muted)
                            .child("Template"),
                    )
                    .child(list),
            );
        }
        // Seletor de destino (mover): raiz + pastas, menos a própria.
        if let crate::dialog::DialogKind::Move { rel, .. } = &dialog.kind {
            let mut list = div()
                .id("dialog-move-list")
                .max_h(px(160.0))
                .overflow_y_scroll()
                .track_scroll(&self.dialog_scroll)
                .flex()
                .flex_col()
                .gap(px(2.0));
            let mut options: Vec<String> = vec![String::new()];
            for dir in &dialog.dirs {
                if dir != rel {
                    options.push(dir.clone());
                }
            }
            for dir in options {
                let selected = dialog.destination == dir;
                let label = if dir.is_empty() {
                    "Raiz do vault".to_string()
                } else {
                    dir.clone()
                };
                list = list.child(
                    div()
                        .h(px(28.0))
                        .flex()
                        .items_center()
                        .px(px(8.0))
                        .rounded(px(6.0))
                        .cursor(CursorStyle::PointingHand)
                        .bg(if selected {
                            theme.accent_soft
                        } else {
                            theme.card
                        })
                        .hover(|s| s.bg(theme.hover))
                        .text_size(tsz(&theme, 12.0))
                        .text_color(if selected {
                            theme.accent_text
                        } else {
                            theme.text
                        })
                        .child(label)
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _ev, _window, cx| {
                                this.set_dialog_destination(dir.clone(), cx)
                            }),
                        ),
                );
            }
            card = card.child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .child(
                        div()
                            .text_size(tsz(&theme, 12.0))
                            .text_color(theme.muted)
                            .child("Destino"),
                    )
                    .child(list),
            );
        }
        // Erro na tela: o do confirmar (campo) ou o destino inválido ao vivo.
        let shown_error = dialog.error.clone().or_else(|| {
            if matches!(dialog.kind, crate::dialog::DialogKind::Move { .. }) {
                dialog.validation_error()
            } else {
                None
            }
        });
        if let Some(error) = shown_error {
            card = card.child(
                div()
                    .text_size(tsz(&theme, 12.0))
                    .text_color(theme.danger)
                    .child(error),
            );
        }
        let confirm_kind = if dialog.confirm_danger() {
            widgets::ButtonKind::Danger
        } else {
            widgets::ButtonKind::Primary
        };
        card = card.child(
            div()
                .flex()
                .gap(px(8.0))
                .child(widgets::button(
                    "dialog-confirm",
                    dialog.confirm_label(),
                    &theme,
                    confirm_kind,
                    false,
                    dialog.validation_error().is_none(),
                    cx.listener(Self::on_dialog_confirm),
                ))
                .child(widgets::ghost_button(
                    "dialog-cancel",
                    "Cancelar",
                    &theme,
                    false,
                    cx.listener(Self::on_dialog_cancel),
                )),
        );
        if let Some(handle) = &self.dialog_focus {
            let handle = handle.clone();
            card = card.track_focus(&handle);
        }
        Some(
            div()
                .absolute()
                .inset_0()
                .bg(backdrop)
                .flex()
                .items_center()
                .justify_center()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|_this, _ev, _window, cx| cx.notify()),
                )
                .child(card),
        )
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
        self.persist_workspace(cx);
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

    /// Dono único da fila de eventos (§2.2): drena `poll_events` uma vez
    /// por render e distribui — save/externo vão para a aba (`save_state`),
    /// `VaultChanged` resolve as abas, `IndexStateChanged` só sincroniza
    /// os painéis (que relêem `index_state()` no `refresh`). Embutido, o
    /// `EditorView` não drena (ver `poll_service_events` do editor).
    /// Drena os cliques do modo leitura da aba ativa (fatia 14): wiki
    /// resolvido abre, quebrado abre o diálogo Link (fatia 12), URL abre
    /// no sistema e chip de tag abre a busca — o editor só enfileira.
    /// Devolve `true` quando drenou algo (a casca notifica para repintar
    /// o resultado — cliques do Read e, na fatia 15, o poll do tick).
    fn drain_read_actions(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(i) = self.active else { return false };
        let (view, from_rel) = match self.tabs.get(i) {
            Some(tab) => (tab.view.clone(), tab.rel.clone()),
            None => return false,
        };
        let actions = view.update(cx, |v, _cx| v.take_read_actions());
        if actions.is_empty() {
            return false;
        }
        for action in actions {
            match action {
                ReadClickAction::Wiki { target } => {
                    let resolved = self.service.borrow().resolve_link(&target, &from_rel);
                    match resolved {
                        Some(dst) => self.open_rel(&dst, window, cx),
                        None => self.open_dialog(DialogState::link(&target, &from_rel), cx),
                    }
                }
                ReadClickAction::Url(url) => self.open_external(&url),
                ReadClickAction::Tag(tag) => {
                    // BUG-G27-01: clique na tag inline abre o modal de busca
                    // com a #tag, igual ao Enter do painel (era focus_panel,
                    // que só gravava a query sem abrir nada).
                    self.panels.apply_tag(&tag);
                    self.open_search_modal(window, cx);
                    self.persist_workspace(cx);
                }
            }
        }
        cx.notify();
        true
    }

    /// Abre a URL externa no sistema (mesmo gesto do `open_external` do
    /// egui); falha de spawn vira toast honesto, nunca clique silencioso.
    fn open_external(&mut self, url: &str) {
        let spawned = {
            #[cfg(target_os = "windows")]
            {
                std::process::Command::new("cmd")
                    .args(["/C", "start", "", url])
                    .spawn()
                    .is_ok()
            }
            #[cfg(target_os = "macos")]
            {
                std::process::Command::new("open").arg(url).spawn().is_ok()
            }
            #[cfg(not(any(target_os = "windows", target_os = "macos")))]
            {
                std::process::Command::new("xdg-open")
                    .arg(url)
                    .spawn()
                    .is_ok()
            }
        };
        if !spawned {
            self.push_toast(
                ToastKind::Error,
                "Não consegui abrir o link",
                Some(url.to_string()),
            );
        }
    }

    /// Drena cliques do Read + eventos do serviço uma vez. Devolve `true`
    /// quando algo mudou de verdade (clique drenado, evento aplicado ou
    /// toast novo) — o loop de tick usa para notificar sem repintar à toa;
    /// no render o retorno é ignorado.
    fn poll_service(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let mut changed = self.drain_read_actions(window, cx);
        let events = self.service.borrow_mut().poll_events();
        changed |= !events.is_empty();
        for event in events {
            match event {
                ServiceEvent::SaveFinished {
                    rel,
                    success,
                    error,
                } => {
                    if let Some(tab) = self.tabs.iter().find(|t| t.rel == rel) {
                        let view = tab.view.clone();
                        let owned = ServiceEvent::SaveFinished {
                            rel: rel.clone(),
                            success,
                            error: error.clone(),
                        };
                        view.update(cx, |v, _cx| v.on_service_event(&owned));
                    }
                    if !success {
                        self.push_toast(
                            ToastKind::Error,
                            "Erro ao salvar",
                            error.or_else(|| Some(format!("não consegui gravar {rel}"))),
                        );
                    }
                }
                ServiceEvent::ExternalChangeDetected { rel } => {
                    let is_active = self.active_tab().is_some_and(|t| t.rel == rel);
                    if let Some(tab) = self.tabs.iter().find(|t| t.rel == rel) {
                        let view = tab.view.clone();
                        let owned = ServiceEvent::ExternalChangeDetected { rel: rel.clone() };
                        view.update(cx, |v, _cx| v.on_service_event(&owned));
                    }
                    // Na aba ativa o banner já pergunta; toast só avisa
                    // quem está olhando outra aba (fatia 15).
                    if !is_active {
                        self.push_toast(
                            ToastKind::Warning,
                            "Mudança externa detectada",
                            Some(format!("{rel} mudou no disco")),
                        );
                    }
                }
                // O estado autoritativo vem de `index_state()` no refresh.
                ServiceEvent::IndexStateChanged { .. } => {}
                // Recovery (§3.5, fatia 15): a aba lê o journal pelo
                // serviço e monta o banner (restaurar/descartar nela).
                ServiceEvent::RecoveryAvailable { rel } => {
                    if let Some(tab) = self.tabs.iter().find(|t| t.rel == rel) {
                        let view = tab.view.clone();
                        let owned = ServiceEvent::RecoveryAvailable { rel: rel.clone() };
                        view.update(cx, |v, _cx| v.on_service_event(&owned));
                    }
                }
                ServiceEvent::VaultChanged { rel } => {
                    self.handle_vault_changed(&rel, window, cx);
                }
            }
        }

        let active_rel = self.active_tab().map(|t| t.rel.clone());
        {
            let mut service = self.service.borrow_mut();
            self.panels.refresh(&mut service, active_rel.as_deref());
        }
        let building = self.panels.is_building();
        if self.was_building && !building {
            self.push_toast(ToastKind::Success, "Índice pronto", None);
            changed = true;
        }
        self.was_building = building;
        changed
    }

    // ---------- sessão §3.5 (fatia 15): tick, flush, banners ----------

    fn active_view_rel(&self) -> Option<(String, Entity<EditorView>)> {
        let tab = self.active_tab()?;
        Some((tab.rel.clone(), tab.view.clone()))
    }

    /// Um passo do relógio da sessão: autosave + journal por aba, no
    /// intervalo das Settings. Devolve se algo mudou para repintar.
    fn session_tick(&mut self, cx: &mut Context<Self>) -> bool {
        let now = Instant::now();
        let interval_ms = crate::settings::clamp_autosave_ms(self.settings_working.autosave_ms);
        let active_rel = self.active_tab().map(|t| t.rel.clone());
        let mut changed = false;
        let tabs: Vec<(String, Entity<EditorView>)> = self
            .tabs
            .iter()
            .map(|t| (t.rel.clone(), t.view.clone()))
            .collect();
        for (rel, view) in tabs {
            let (autosave, recovered) = view.update(cx, |v, _cx| {
                let autosave = v.autosave_tick(now, interval_ms);
                let recovered = v.recovery_tick(now);
                (autosave, recovered)
            });
            match autosave {
                Ok(AutosaveOutcome::Submitted) => changed = true,
                Ok(AutosaveOutcome::Idle) => {}
                Err(message) => {
                    changed = true;
                    // Na aba ativa o erro já virou banner (conflito ou retry);
                    // toast só avisa quem está em outra aba.
                    if active_rel.as_deref() != Some(rel.as_str()) {
                        self.push_toast(
                            ToastKind::Error,
                            "Erro ao salvar (autosave)",
                            Some(format!("{rel}: {message}")),
                        );
                    }
                }
            }
            changed |= recovered;
        }
        changed
    }

    /// Loop periódico (200 ms) de tick + poll: o fim de um `save_async`
    /// não empurra nada para a UI, então a casca busca no relógio dela.
    /// Começa uma vez na abertura do workspace.
    fn start_session_tick(&mut self, window: &Window, cx: &mut Context<Self>) {
        if self.session_tick_started {
            return;
        }
        self.session_tick_started = true;
        cx.spawn_in(window, async move |this, cx| loop {
            cx.background_executor()
                .timer(Duration::from_millis(200))
                .await;
            let alive = this.update_in(cx, |this, window, cx| {
                let mut changed = this.session_tick(cx);
                changed |= this.poll_service(window, cx);
                if changed {
                    cx.notify();
                }
            });
            if alive.is_err() {
                break;
            }
        })
        .detach();
    }

    /// Flush de saída (Ctrl+Q/fechar a janela): submete o sujo de todas
    /// as abas e drena a fila uma vez, aplicando cada desfecho na sua aba.
    pub(crate) fn flush_all_saves(
        &mut self,
        cx: &mut Context<Self>,
    ) -> Vec<(String, Result<(), String>)> {
        for tab in &self.tabs {
            let view = tab.view.clone();
            let _ = view.update(cx, |v, _cx| v.submit_pending_if_dirty());
        }
        let results = self.service.borrow_mut().flush();
        let mut out = Vec::new();
        for (rel, result) in results {
            let applied = match self.tabs.iter().find(|t| t.rel == rel) {
                Some(tab) => {
                    let view = tab.view.clone();
                    view.update(cx, |v, _cx| v.apply_flush_result(&rel, result))
                }
                None => result.map_err(|e| service_error_message(&e)),
            };
            out.push((rel, applied));
        }
        out
    }

    /// Botões do banner de conflito: a escolha vai ao serviço
    /// (`resolve_conflict`), o texto resultante entra na aba por fora do
    /// funil — o método da aba devolve o erro honesto.
    fn resolve_active_conflict(&mut self, choice: ResolutionChoice, cx: &mut Context<Self>) {
        let Some((rel, view)) = self.active_view_rel() else {
            return;
        };
        match view.update(cx, |v, _cx| v.resolve_conflict_choice(choice)) {
            Ok(_) => {
                self.panels.invalidate();
                self.push_toast(ToastKind::Success, "Conflito resolvido", Some(rel));
            }
            Err(message) => self.push_toast(
                ToastKind::Error,
                "Não consegui resolver o conflito",
                Some(message),
            ),
        }
        cx.notify();
    }

    fn load_active_external(&mut self, cx: &mut Context<Self>) {
        let Some((rel, view)) = self.active_view_rel() else {
            return;
        };
        match view.update(cx, |v, _cx| v.load_external_version()) {
            Ok(()) => {
                self.panels.invalidate();
                self.push_toast(ToastKind::Success, "Versão do disco carregada", Some(rel));
            }
            Err(message) => self.push_toast(
                ToastKind::Error,
                "Não consegui carregar a versão do disco",
                Some(message),
            ),
        }
        cx.notify();
    }

    fn keep_active_external(&mut self, cx: &mut Context<Self>) {
        if let Some((_, view)) = self.active_view_rel() {
            view.update(cx, |v, _cx| v.keep_external_version());
        }
        cx.notify();
    }

    fn restore_active_recovery(&mut self, cx: &mut Context<Self>) {
        let Some((_, view)) = self.active_view_rel() else {
            return;
        };
        match view.update(cx, |v, _cx| v.restore_recovery()) {
            Ok(()) => self.push_toast(
                ToastKind::Success,
                "Rascunho restaurado",
                Some("A aba ficou suja: salve com Ctrl+S ou aguarde o autosave".to_string()),
            ),
            Err(message) => self.push_toast(
                ToastKind::Error,
                "Não consegui restaurar o rascunho",
                Some(message),
            ),
        }
        cx.notify();
    }

    fn discard_active_recovery(&mut self, cx: &mut Context<Self>) {
        let Some((_, view)) = self.active_view_rel() else {
            return;
        };
        match view.update(cx, |v, _cx| v.discard_recovery()) {
            Ok(()) => self.push_toast(ToastKind::Info, "Rascunho descartado", None),
            Err(message) => self.push_toast(
                ToastKind::Error,
                "Não consegui descartar o rascunho",
                Some(message),
            ),
        }
        cx.notify();
    }

    fn retry_active_save(&mut self, cx: &mut Context<Self>) {
        let Some((rel, view)) = self.active_view_rel() else {
            return;
        };
        match view.update(cx, |v, _cx| v.retry_save()) {
            Ok(()) => {
                self.panels.invalidate();
                self.push_toast(ToastKind::Success, "Nota salva", Some(rel));
            }
            Err(message) => {
                self.push_toast(ToastKind::Error, "Ainda não consegui salvar", Some(message))
            }
        }
        cx.notify();
    }

    /// Banners da sessão (§3.5) da aba ativa, na ordem do egui (erro,
    /// conflito/externo, recovery). `None` quando a aba está limpa de
    /// avisos — nada é desenhado, nem placeholder.
    fn session_banners(&self, cx: &mut Context<Self>) -> Option<Div> {
        let tab = self.active_tab()?;
        let banners = tab.view.read(cx).banners().clone();
        if !banners.conflict
            && !banners.external
            && banners.recovery.is_none()
            && banners.save_error.is_none()
        {
            return None;
        }
        let theme = self.theme.clone();
        let title = |text: &'static str, color: Hsla| {
            div()
                .text_size(tsz(&theme, 12.0))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(color)
                .child(text)
        };
        let detail = |text: String| {
            div()
                .text_size(tsz(&theme, 11.5))
                .text_color(theme.text)
                .child(text)
        };
        let frame = |col: Div, color: Hsla| {
            div()
                .w_full()
                .flex()
                .flex_col()
                .gap(px(4.0))
                .px(px(12.0))
                .py(px(8.0))
                .bg(theme.panel)
                .border_b_1()
                .border_color(color)
                .child(col)
        };
        let mut col = div().flex().flex_col().w_full();

        if let Some(error) = &banners.save_error {
            let inner = div()
                .flex()
                .flex_col()
                .gap(px(4.0))
                .child(title("Falha ao salvar", theme.danger))
                .child(detail(error.clone()))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .gap(px(6.0))
                        .child(session_banner_button(
                            "session-retry-save".to_string(),
                            "Tentar salvar de novo",
                            false,
                            &theme,
                            cx,
                            |this, _window, cx| this.retry_active_save(cx),
                        )),
                );
            col = col.child(frame(inner, theme.danger));
        }

        if banners.conflict {
            let inner = div()
                .flex()
                .flex_col()
                .gap(px(4.0))
                .child(title("Conflito de salvamento", theme.warning))
                .child(detail(
                    "O arquivo foi alterado em outro programa ou a última tentativa de salvamento perdeu a corrida."
                        .to_string(),
                ))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .gap(px(6.0))
                        .child(session_banner_button(
                            "session-conflict-local".to_string(),
                            "Manter minha versão",
                            false,
                            &theme,
                            cx,
                            |this, _window, cx| {
                                this.resolve_active_conflict(ResolutionChoice::Local, cx)
                            },
                        ))
                        .child(session_banner_button(
                            "session-conflict-external".to_string(),
                            "Usar versão do disco",
                            false,
                            &theme,
                            cx,
                            |this, _window, cx| {
                                this.resolve_active_conflict(ResolutionChoice::External, cx)
                            },
                        ))
                        .child(session_banner_button(
                            "session-conflict-merged".to_string(),
                            "Fazer merge",
                            false,
                            &theme,
                            cx,
                            |this, _window, cx| {
                                this.resolve_active_conflict(ResolutionChoice::Merged, cx)
                            },
                        )),
                );
            col = col.child(frame(inner, theme.warning));
        } else if banners.external {
            let inner = div()
                .flex()
                .flex_col()
                .gap(px(4.0))
                .child(title("A nota mudou no disco", theme.warning))
                .child(detail(
                    "Outro programa alterou este arquivo enquanto você editava.".to_string(),
                ))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .gap(px(6.0))
                        .child(session_banner_button(
                            "session-external-load".to_string(),
                            "Carregar a versão do disco",
                            false,
                            &theme,
                            cx,
                            |this, _window, cx| this.load_active_external(cx),
                        ))
                        .child(session_banner_button(
                            "session-external-keep".to_string(),
                            "Manter minha versão",
                            false,
                            &theme,
                            cx,
                            |this, _window, cx| this.keep_active_external(cx),
                        )),
                );
            col = col.child(frame(inner, theme.warning));
        }

        if banners.recovery.is_some() {
            let inner = div()
                .flex()
                .flex_col()
                .gap(px(4.0))
                .child(title("Rascunho não salvo encontrado", theme.info))
                .child(detail(
                    "O NEXUS guardou uma versão escrita pouco antes de um encerramento inesperado."
                        .to_string(),
                ))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .gap(px(6.0))
                        .child(session_banner_button(
                            "session-recovery-restore".to_string(),
                            "Restaurar versão",
                            true,
                            &theme,
                            cx,
                            |this, _window, cx| this.restore_active_recovery(cx),
                        ))
                        .child(session_banner_button(
                            "session-recovery-discard".to_string(),
                            "Descartar",
                            false,
                            &theme,
                            cx,
                            |this, _window, cx| this.discard_active_recovery(cx),
                        )),
                );
            col = col.child(frame(inner, theme.info));
        }

        Some(col)
    }

    /// Dev (`--session=<nome>`, fatia 15): monta o cenário do banner sobre
    /// o vault demo, com os caminhos reais (journal no serviço, save_now
    /// contra disco divergente) — só o erro de save é estado semeado.
    pub fn set_initial_session(&mut self, kind: SessionDemoKind) {
        self.session_demo = Some(kind);
        self.panels.open = false;
    }

    fn seed_session_demo(&mut self, kind: SessionDemoKind, cx: &mut Context<Self>) {
        self.panels.open = false;
        let Some((rel, view)) = self.active_view_rel() else {
            return;
        };
        match kind {
            SessionDemoKind::Recovery => {
                let _ = self.service.borrow().write_recovery(
                    &rel,
                    "Rascunho recuperado: texto escrito pouco antes do encerramento inesperado.\n",
                );
                view.update(cx, |v, _cx| v.check_recovery_now());
            }
            SessionDemoKind::Conflict => {
                view.update(cx, |v, _cx| {
                    v.seed_demo_dirty_text("\n[linha digitada localmente — ainda não salva]\n")
                });
                let _ = self.service.borrow_mut().vault().save(
                    &rel,
                    "Texto alterado por outro programa (versão do disco).\n",
                );
                view.update(cx, |v, _cx| {
                    let _ = v.save_now();
                });
            }
            SessionDemoKind::External => {
                let _ = self.service.borrow_mut().vault().save(
                    &rel,
                    "Texto alterado por outro programa (versão do disco).\n",
                );
                view.update(cx, |v, _cx| {
                    let _ = v.save_now();
                });
            }
            SessionDemoKind::SaveError => {
                view.update(cx, |v, _cx| {
                    v.seed_demo_dirty_text("\n[rascunho]\n");
                    v.seed_demo_save_error("o disco recusou a gravação (erro simulado da captura)");
                });
            }
        }
        cx.notify();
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
        drop(service);
        self.mtimes.clear();
        collect_mtimes(&self.vault_root, &self.tree, &mut self.mtimes);
    }

    /// Alterna o favorito no serviço (§3.6, persistido) e invalida os
    /// painéis — favorito não muda a revisão do índice.
    fn toggle_favorite_rel(&mut self, rel: &str, cx: &mut Context<Self>) {
        self.service.borrow_mut().toggle_favorite(rel);
        self.panels.invalidate();
        self.persist_workspace(cx);
        cx.notify();
    }

    /// Concluir/reabrir tarefa pelo painel de Tarefas (espelho de
    /// `toggle_task_any` do egui): com a nota aberta em aba, edita o texto
    /// vivo da aba e salva já pelo serviço (fluxo do checkbox F-07); sem
    /// aba, lê-alterna-salva pelo serviço. Sem escrita direta no arquivo
    /// em nenhum caminho. Erro vira mensagem no painel + toast.
    fn toggle_task_any(&mut self, rel: &str, line: usize, cx: &mut Context<Self>) {
        let result = if let Some(tab) = self.tabs.iter().find(|t| t.rel == rel) {
            let view = tab.view.clone();
            view.update(cx, |view, cx| view.toggle_task_line(line, cx))
        } else {
            crate::panels::toggle_task_in_service(&mut self.service.borrow_mut(), rel, line)
        };
        match result {
            Ok(()) => {
                self.panels.message.clear();
            }
            Err(message) => {
                self.panels.message = message.clone();
                self.push_toast(
                    ToastKind::Error,
                    "Não consegui concluir a tarefa",
                    Some(message),
                );
            }
        }
        // O save do serviço bumpa a revisão (a lista recarrega sozinha); em
        // erro também vale ressincronizar — nada de linha fantasma.
        self.panels.invalidate();
        cx.notify();
    }

    pub fn is_favorite_rel(&self, rel: &str) -> bool {
        self.panels.is_favorite(rel)
    }

    // ---------- Propriedades + Criar link (fatia 12, §2.9/§3.4)
    //
    // A edição é do frontend sobre o texto vivo da aba: o plano puro
    // (`properties.rs`, helpers do core) vira UMA edição do funil do editor
    // (`apply_property_text`: um undo por gesto + `save_now`). Nada de
    // escrita direta em arquivo nem de `edit_property` no serviço.

    /// Texto vivo da aba ativa, para a seção Propriedades reler o
    /// frontmatter do estado atual (inclusive edições não salvas).
    fn active_tab_text(&self, cx: &mut Context<Self>) -> Option<String> {
        let tab = self.tabs.get(self.active?)?;
        Some(tab.view.read(cx).working_text().to_string())
    }

    /// Aplica o texto planejado na aba ativa pelo funil do editor.
    /// `false` quando a aba sumiu ou o save do editor falhou (a
    /// mensagem honesta fica no painel + toast, como nas tarefas).
    fn apply_property_text(&mut self, new_text: &str, cx: &mut Context<Self>) -> bool {
        let Some(i) = self.active else { return false };
        let Some(tab) = self.tabs.get(i) else {
            return false;
        };
        let view = tab.view.clone();
        match view.update(cx, |view, cx| view.apply_property_text(new_text, cx)) {
            Ok(()) => {
                self.panels.props.error = None;
                self.panels.message.clear();
                self.panels.invalidate();
                true
            }
            Err(message) => {
                self.panels.message = message.clone();
                self.push_toast(
                    ToastKind::Error,
                    "Não consegui salvar a propriedade",
                    Some(message),
                );
                false
            }
        }
    }

    /// Confirmar a edição da propriedade em curso (Enter/check do painel):
    /// plano válido aplica e encerra; inválido fica em aberto com o erro
    /// no campo e NENHUMA edição — a regra do egui.
    fn commit_prop_edit(&mut self, cx: &mut Context<Self>) {
        let Some(key) = self.panels.props.editing_key.clone() else {
            return;
        };
        let draft = self.panels.props.draft.clone();
        let Some(text) = self.active_tab_text(cx) else {
            return;
        };
        match crate::properties::plan_edit_property(&text, &key, &draft) {
            Ok(new_text) => {
                if self.apply_property_text(&new_text, cx) {
                    self.panels.props.finish_edit();
                }
            }
            Err(err) => {
                self.panels.props.error = Some(err.message().to_string());
            }
        }
        cx.notify();
    }

    /// Adicionar a propriedade dos campos novos (botão +/Enter do egui):
    /// chave inválida, valor multilinha ou duplicata = erro no campo,
    /// campos preservados e nenhuma edição aplicada.
    fn add_prop(&mut self, cx: &mut Context<Self>) {
        let key = self.panels.props.new_key.clone();
        let value = self.panels.props.new_value.clone();
        let Some(text) = self.active_tab_text(cx) else {
            return;
        };
        match crate::properties::plan_add_property(&text, &key, &value) {
            Ok(new_text) => {
                if self.apply_property_text(&new_text, cx) {
                    self.panels.props.finish_add();
                }
            }
            Err(err) => {
                self.panels.props.error = Some(err.message().to_string());
            }
        }
        cx.notify();
    }

    /// Remover uma propriedade (lixeira da linha): um gesto do funil.
    fn remove_prop(&mut self, key: &str, cx: &mut Context<Self>) {
        let Some(text) = self.active_tab_text(cx) else {
            return;
        };
        let new_text = crate::properties::plan_remove_property(&text, key);
        if self.apply_property_text(&new_text, cx)
            && self.panels.props.editing_key.as_deref() == Some(key)
        {
            self.panels.props.finish_edit();
        }
        cx.notify();
    }

    /// Backlink clicado: abre a nota de origem e salta para a linha do
    /// `[[link]]` que aponta para a aba ativa (localizado no texto já
    /// aberto — o contrato §3.2 traz o contexto, não a linha). Sem link
    /// localizável, abre no topo, sem fingir salto.
    fn open_backlink_at(
        &mut self,
        rel: &str,
        target_rel: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_rel(rel, window, cx);
        let line = self
            .active_tab_text(cx)
            .and_then(|text| crate::properties::find_link_line(&text, target_rel));
        if let Some(line) = line {
            self.jump_to_line(line, window, cx);
        }
    }

    /// "Abrir no Graph →" do painel: abre o grafo já em foco local na nota
    /// ativa (seleção + `local_focus` do estado do grafo, fatia 11); se já
    /// estiver aberto, só recentra o foco, sem alternar fechando.
    fn open_graph_at(&mut self, rel: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.dismiss_settings_and_assistant();
        {
            let mut graph = self.graph.borrow_mut();
            graph.selected = Some(rel.to_string());
            graph.filters.local_focus = true;
        }
        if self.graph_open {
            self.refresh_graph_cache();
            self.graph_focus_pending = true;
            cx.notify();
        } else {
            self.toggle_graph(window, cx);
        }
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

    /// Semente dev das capturas (fatia 7): `--tasks-done` liga o filtro
    /// "mostrar concluídas" do painel de Tarefas antes do primeiro frame.
    pub fn set_tasks_show_done(&mut self, show_done: bool) {
        self.panels.set_tasks_show_done(show_done);
    }

    /// Semente dev das capturas (fatia 7): `--tasks-project=<nome>` abre o
    /// painel de Tarefas já com o filtro de projeto aplicado.
    pub fn set_tasks_project(&mut self, project: Option<String>) {
        self.panels.set_task_project(project);
    }

    /// Semente dev das capturas (fatia 7): `--tasks-priority=<valor>` abre
    /// o painel de Tarefas já com o filtro de prioridade aplicado.
    pub fn set_tasks_priority(&mut self, priority: TaskPriorityFilter) {
        self.panels.set_task_priority(priority);
    }

    /// Semente dev das capturas (DnD): `--drag-demo` abre a árvore já com um
    /// arraste em curso (viagem.md) sobre o alvo válido `mercado`, para a
    /// captura mostrar o destaque sem gesto físico.
    pub fn set_initial_tree_drag(&mut self) {
        self.tree_drag.begin(TreeDragPayload {
            rel: "viagem.md".to_string(),
            name: "viagem".to_string(),
            is_dir: false,
        });
        self.tree_drag.hover(DragTarget::folder("mercado"));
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
        let result = self.service.borrow_mut().open_daily(None);
        match result {
            Ok(rel) => {
                self.refresh_tree();
                self.open_rel(&rel, window, cx);
                self.push_toast(ToastKind::Success, "Nota de hoje", Some(rel));
            }
            Err(err) => {
                let message = service_error_message(&err);
                self.panels.message = format!("Não consegui abrir a nota de hoje: {message}");
                self.push_toast(
                    ToastKind::Error,
                    "Não consegui abrir a nota de hoje",
                    Some(message),
                );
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
            PanelKind::Tags => {
                if let Some(tag) = self.panels.selected_tag() {
                    self.panels.apply_tag(&tag);
                    self.open_search_modal(window, cx);
                }
            }
            PanelKind::Outline => {
                if let Some(heading) = self.panels.selected_heading() {
                    self.jump_to_line(heading.line, window, cx);
                }
            }
            PanelKind::Connections => {
                if let Some(row) = self.panels.selected_conn_row().cloned() {
                    match row.action {
                        Some(ConnAction::Open(rel)) => self.open_rel(&rel, window, cx),
                        Some(ConnAction::OpenBacklink { rel, target }) => {
                            self.open_backlink_at(&rel, &target, window, cx);
                        }
                        // Enter no quebrado abre o diálogo Link (campo com
                        // o alvo sugerido) — nada é criado sem confirmar.
                        Some(ConnAction::CreateLink { target, from }) => {
                            self.open_dialog(DialogState::link(&target, &from), cx);
                        }
                        None => {
                            if let Some(rel) = row.open_rel {
                                self.open_rel(&rel, window, cx);
                            }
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
            // Tarefas: Enter conclui/reabre (ativação do egui); abrir a nota
            // na linha é o clique na linha, não no checkbox.
            PanelKind::Tasks => {
                if let Some(task) = self.panels.selected_task() {
                    let rel = task.rel.clone();
                    let line = task.line;
                    self.toggle_task_any(&rel, line, cx);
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
        // Fatia 12: com um campo de Propriedades ativo, o teclado digita
        // nele (Enter confirma, Tab comita/avança, Esc cancela a edição —
        // o painel continua aberto; um segundo Esc o fecha pelo caminho
        // normal abaixo).
        if self.panels.active == PanelKind::Connections {
            if let Some(field) = self.panels.props.active_field {
                match ks.key.as_str() {
                    "escape" => {
                        if self.panels.props.editing_key.is_some() {
                            self.panels.props.cancel_edit();
                        } else {
                            self.panels.props.active_field = None;
                            self.panels.props.error = None;
                        }
                    }
                    "enter" => match field {
                        PropField::EditValue => self.commit_prop_edit(cx),
                        PropField::NewKey => self.panels.props.focus_field(PropField::NewValue),
                        PropField::NewValue => self.add_prop(cx),
                    },
                    "tab" => match field {
                        // Perder o foco comita a edição, como no egui; com
                        // erro, a edição continua aberta no mesmo campo.
                        PropField::EditValue => self.commit_prop_edit(cx),
                        PropField::NewKey if !ks.modifiers.shift => {
                            self.panels.props.focus_field(PropField::NewValue)
                        }
                        PropField::NewValue if ks.modifiers.shift => {
                            self.panels.props.focus_field(PropField::NewKey)
                        }
                        PropField::NewValue => self.panels.props.focus_field(PropField::NewKey),
                        PropField::NewKey => self.panels.props.focus_field(PropField::NewValue),
                    },
                    _ => {
                        let (text, cursor) = self.panels.props.field_mut(field);
                        apply_text_key(text, cursor, ev);
                        self.panels.props.error = None;
                    }
                }
                cx.notify();
                return;
            }
        }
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
            // A query de busca não se edita mais aqui: o único campo de
            // busca é o do modal (`on_search_modal_key`).
            _ => {}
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
                            .text_size(tsz(&theme, 14.0))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(theme.strong)
                            .child("Favoritos + Tags"),
                    )
                    .child(
                        div()
                            .text_size(tsz(&theme, 11.0))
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
                            .text_size(tsz(&theme, 12.0))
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
                                    .text_size(tsz(&theme, 11.0))
                                    .text_color(theme.faint)
                                    .child("navegar"),
                            )
                            .child(widgets::kbd("Enter", &theme))
                            .child(
                                div()
                                    .text_size(tsz(&theme, 11.0))
                                    .text_color(theme.faint)
                                    .child("abrir"),
                            )
                            .child(widgets::kbd("Esc", &theme))
                            .child(
                                div()
                                    .text_size(tsz(&theme, 11.0))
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
                                    .text_size(tsz(&theme, 11.0))
                                    .text_color(theme.faint)
                                    .child("primeiro/último"),
                            ),
                    ),
            )
    }

    /// Painel direito real (F4): cabeçalho único do painel ativo
    /// (sidebar v2 — o rail é o único seletor, sem grade de texto) +
    /// o conteúdo sobre o índice/workspace reais do serviço.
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

        // Cabeçalho único: ícone em pastilha + título + subtítulo de
        // contexto/contagem + × que fecha (devolve o foco ao editor).
        let (kind_icon, kind_subtitle) = match self.panels.active {
            PanelKind::Tags => (
                Icon::Tag,
                format!(
                    "{} tags · {} notas",
                    self.panels.tags.len(),
                    self.notes_count
                ),
            ),
            PanelKind::Outline => (
                Icon::ListTree,
                match &active_rel {
                    Some(rel) => format!(
                        "{} · {} {}",
                        rel_file_name(rel),
                        self.panels.headings.len(),
                        if self.panels.headings.len() == 1 {
                            "título"
                        } else {
                            "títulos"
                        }
                    ),
                    None => "sem nota aberta".to_string(),
                },
            ),
            PanelKind::Connections => (
                Icon::Network,
                match &active_rel {
                    Some(rel) => format!(
                        "{} · {} conexões",
                        rel_file_name(rel),
                        self.panels.conn_badge
                    ),
                    None => "sem nota aberta".to_string(),
                },
            ),
            PanelKind::Favorites => {
                let n = self.panels.favorites.len();
                (
                    Icon::Star,
                    if n == 0 {
                        "0 favoritas".to_string()
                    } else if n == 1 {
                        "1 nota favorita".to_string()
                    } else {
                        format!("{n} notas favoritas")
                    },
                )
            }
            PanelKind::Today => (
                Icon::Calendar,
                if self.panels.today_key.is_empty() {
                    // Chave do dia no refresh é do serviço; enquanto não
                    // carregou, o rótulo honesto é o próprio dia.
                    nexus_storage::vault::today_key()
                } else {
                    self.panels.today_key.clone()
                },
            ),
            PanelKind::Tasks => (
                Icon::Check,
                format!(
                    "{} de {} concluídas",
                    self.panels.tasks_done_count, self.panels.tasks_total
                ),
            ),
        };
        let panel_header = div()
            .flex()
            .items_center()
            .gap(px(8.0))
            .px(px(12.0))
            .py(px(10.0))
            .border_b_1()
            .border_color(theme.border_soft)
            .child(
                div()
                    .size(px(32.0))
                    .flex_shrink_0()
                    .rounded(px(8.0))
                    .bg(theme.accent_soft)
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(kind_icon.element(16.0, theme.accent_text)),
            )
            .child(
                div()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .text_size(tsz(&theme, 14.0))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(theme.strong)
                            .truncate()
                            .child(self.panels.active.label()),
                    )
                    .child(
                        div()
                            .text_size(tsz(&theme, 11.0))
                            .text_color(theme.muted)
                            .truncate()
                            .child(kind_subtitle),
                    ),
            )
            .child(widgets::icon_button(
                "panel-close",
                Icon::Close,
                14.0,
                theme.muted,
                &theme,
                cx.listener(|this, _ev, window, cx| {
                    this.panels.open = false;
                    this.focus_active(window, cx);
                    this.persist_workspace(cx);
                    cx.notify();
                }),
            ));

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
                    content = self.today_panel_content(content, &theme, panel_focused, window, cx);
                }
                PanelKind::Tasks => {
                    content = self.tasks_panel_content(content, &theme, panel_focused, cx);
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
                    .text_size(tsz(&theme, 11.0))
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
                        .text_size(tsz(&theme, 11.0))
                        .text_color(theme.faint)
                        .child("navegar"),
                )
                .child(widgets::kbd("Enter", &theme))
                .child(
                    div()
                        .text_size(tsz(&theme, 11.0))
                        .text_color(theme.faint)
                        .child("abrir"),
                )
                .child(widgets::kbd("Esc", &theme))
                .child(
                    div()
                        .text_size(tsz(&theme, 11.0))
                        .text_color(theme.faint)
                        .child("fechar"),
                ),
        );

        let mut panel = div()
            .id("nexus-gpui-right-panel")
            .w(px(300.0))
            .flex_shrink(0.0)
            .h_full()
            .flex()
            .flex_col()
            .bg(theme.panel)
            .border_l_1()
            .border_color(theme.border)
            .on_key_down(cx.listener(Self::on_panel_key))
            .child(panel_header)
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

    fn tags_panel_content(
        &mut self,
        col: gpui::Div,
        theme: &Theme,
        panel_focused: bool,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let mut col = col;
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
            col = col.child(widgets::panel_row_dyn(
                ElementId::Name(format!("panel-tag-{i}").into()),
                &label,
                None,
                false,
                panel_focused && i == selected,
                0.0,
                Some(Icon::Hash),
                theme.muted,
                None,
                Some(&count_label),
                theme,
                cx.listener(move |this, _ev, window, cx| {
                    this.panels.tags_nav.select(i);
                    this.panels.apply_tag(&tag_owned);
                    // BUG-G27-01: clique na linha do painel Tags abre o
                    // modal com a #tag, igual ao Enter (era focus_panel).
                    this.open_search_modal(window, cx);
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
        let mut col = col;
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
        // Título "no cursor": o último heading até a linha do cursor da
        // aba ativa (estado vivo do editor, sem fonte nova).
        let cursor_line = self
            .active_tab()
            .map(|tab| tab.view.read(cx).cursor_line())
            .unwrap_or(0);
        let cursor_heading = headings
            .iter()
            .rposition(|heading| heading.line <= cursor_line);
        for (i, heading) in headings.iter().enumerate() {
            let title = truncate_heading(&heading.text);
            let indent = (heading.level.saturating_sub(1) as f32) * 14.0;
            let line = heading.line;
            let at_cursor = cursor_heading == Some(i);
            col = col.child(widgets::panel_row_dyn(
                ElementId::Name(format!("panel-outline-{i}").into()),
                &title,
                None,
                at_cursor,
                panel_focused && i == selected,
                indent,
                None,
                theme.muted,
                Some(format!("H{}", heading.level)),
                if at_cursor { Some("no cursor") } else { None },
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
        let mut col = col;
        if !self.panels.has_active() {
            return col.child(widgets::empty_state(
                Icon::Network,
                "Nenhuma nota aberta",
                "Abra uma nota para ver backlinks, links de saída e relacionadas.",
                theme,
            ));
        }

        // ------------------------------------------ Ver Graph (destaque v2.1)
        // Botão primário em largura total logo abaixo do cabeçalho,
        // antes de Propriedades; abre o grafo no centro com foco local
        // na nota ativa. O cartão apagado do rodapé saiu daqui.
        if let Some(active_rel) = active_rel.clone() {
            col = col.child(
                div()
                    .id("panel-ver-graph")
                    .w_full()
                    .h(px(38.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .gap(px(8.0))
                    .rounded(px(8.0))
                    .bg(theme.accent)
                    .text_color(theme.on_accent)
                    .text_size(tsz(theme, 13.0))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .cursor(CursorStyle::PointingHand)
                    .hover(|this| this.bg(theme.accent))
                    .child(Icon::Graph.element(16.0, theme.on_accent))
                    .child("Ver Graph")
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _ev, window, cx| {
                            this.open_graph_at(&active_rel, window, cx);
                        }),
                    ),
            );
        }

        // ------------------------------------------------ Propriedades
        // Frontmatter editável do texto vivo da aba (fatia 12, §2.9/§3.4).
        col = self.properties_section(col, theme, cx);

        // ------------------------------------- Tags/contagens do índice
        if let Some(meta) = self.panels.active_meta.clone() {
            if !meta.tags.is_empty() {
                let mut chips = div().flex().flex_wrap().gap(px(6.0));
                for tag in &meta.tags {
                    chips = chips.child(div().flex_shrink_0().child(widgets::tag_chip(tag, theme)));
                }
                col = col
                    .child(widgets::section_label("Tags", theme))
                    .child(chips);
            }
            if meta.words > 0 {
                col = col.child(
                    div()
                        .text_size(tsz(theme, 11.0))
                        .text_color(theme.faint)
                        .child(format!(
                            "{} palavras · {} caracteres",
                            meta.words, meta.chars
                        )),
                );
            }
        }
        col = col.child(widgets::divider(theme));

        // --------------------------------------------------- Conexões
        let rows = self.panels.conn_rows.clone();
        if rows.is_empty() {
            col = col.child(widgets::empty_state(
                Icon::Network,
                "Sem conexões encontradas",
                "Use [[links]] entre notas para construir o grafo aqui.",
                theme,
            ));
        } else {
            let selected = self.panels.conn_nav.selected();
            let mut prev_section: Option<&'static str> = None;
            for (i, row) in rows.iter().enumerate() {
                if prev_section != Some(row.section) {
                    col = col.child(widgets::section_label(row.section, theme));
                    prev_section = Some(row.section);
                }
                let focused = panel_focused && i == selected;
                let is_active_row = row.open_rel.is_some()
                    && active_rel
                        .as_deref()
                        .is_some_and(|active| row.open_rel.as_deref() == Some(active));
                match &row.action {
                    // Link quebrado: a linha e o + abrem o diálogo Link
                    // (campo com o alvo sugerido) — nada é criado sem
                    // confirmar; o erro do serviço fica no diálogo.
                    Some(ConnAction::CreateLink { target, from }) => {
                        let target_open = target.clone();
                        let from_open = from.clone();
                        let target_plus = target.clone();
                        let from_plus = from.clone();
                        col = col.child(widgets::list_row_trailing_dyn(
                            ElementId::Name(format!("panel-conn-{i}").into()),
                            &row.label,
                            row.subtitle.as_deref(),
                            false,
                            focused,
                            None,
                            Icon::Plus,
                            theme.accent,
                            theme,
                            cx.listener(move |this, _ev, _window, cx| {
                                this.panels.conn_nav.select(i);
                                this.open_dialog(DialogState::link(&target_open, &from_open), cx);
                            }),
                            cx.listener(move |this, _ev, _window, cx| {
                                this.panels.conn_nav.select(i);
                                this.open_dialog(DialogState::link(&target_plus, &from_plus), cx);
                            }),
                        ));
                    }
                    action => {
                        let action = action.clone();
                        let leading_icon = match row.section {
                            crate::panels::SECTION_BACKLINKS => Icon::Link,
                            crate::panels::SECTION_OUTGOING => Icon::ArrowRight,
                            crate::panels::SECTION_RELATED => Icon::Network,
                            _ => Icon::File,
                        };
                        col = col.child(widgets::panel_row_dyn(
                            ElementId::Name(format!("panel-conn-{i}").into()),
                            &row.label,
                            row.subtitle.as_deref(),
                            is_active_row,
                            focused,
                            0.0,
                            Some(leading_icon),
                            theme.muted,
                            None,
                            if is_active_row { Some("aberta") } else { None },
                            theme,
                            cx.listener(move |this, _ev, window, cx| {
                                this.panels.conn_nav.select(i);
                                match &action {
                                    Some(ConnAction::OpenBacklink { rel, target }) => {
                                        let rel = rel.clone();
                                        let target = target.clone();
                                        this.open_backlink_at(&rel, &target, window, cx);
                                    }
                                    Some(ConnAction::Open(rel)) => {
                                        let rel = rel.clone();
                                        this.open_rel(&rel, window, cx);
                                    }
                                    _ => {}
                                }
                            }),
                        ));
                    }
                }
            }
        }

        // O acesso ao grafo é só o "Ver Graph" primário no topo deste
        // painel (v2.1) — o cartão "Explore as conexões" do rodapé saiu.
        col
    }

    /// Seção Propriedades (fatia 12): chave/valor do frontmatter lidos do
    /// texto vivo a cada render; editar/adicionar/remover são gestos do
    /// funil único (um undo por gesto). Validação inválida = erro no
    /// campo, draft preservado e nenhuma edição aplicada.
    fn properties_section(
        &mut self,
        col: gpui::Div,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        // Fatia B: a seção inteira mora num card (`border_soft`/`card`),
        // como o bloco de Propriedades da referência — o corpo da função
        // continua empilhando em `col`, só muda o invólucro.
        let parent = col;
        let mut col = div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(6.0))
            .rounded(px(10.0))
            .border_1()
            .border_color(theme.border_soft)
            .bg(theme.card)
            .px(px(10.0))
            .py(px(8.0));
        col = col.child(widgets::section_label("Propriedades", theme));
        let text = self.active_tab_text(cx).unwrap_or_default();
        let props = crate::properties::properties_of(&text);
        let editing_key = self.panels.props.editing_key.clone();
        if props.is_empty() && editing_key.is_none() {
            col = col.child(
                div()
                    .text_size(tsz(theme, 12.0))
                    .text_color(theme.faint)
                    .child("Nenhuma propriedade ainda"),
            );
        }
        for (key, value) in &props {
            if editing_key.as_deref() == Some(key.as_str()) {
                let active = self.panels.props.active_field == Some(PropField::EditValue);
                let draft = self.panels.props.draft.clone();
                let cursor = self.panels.props.draft_cursor;
                let row = div()
                    .w_full()
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .child(Self::prop_field(
                        ElementId::Name(format!("prop-edit-{key}").into()),
                        &draft,
                        cursor,
                        "valor",
                        active,
                        None,
                        theme,
                        cx.listener(|this, _ev, window, cx| {
                            this.panels.props.focus_field(PropField::EditValue);
                            this.focus_panel(window, cx);
                            cx.notify();
                        }),
                    ))
                    .child(Self::prop_icon_button(
                        ElementId::Name(format!("prop-check-{key}").into()),
                        Icon::Check,
                        theme.accent,
                        theme,
                        cx.listener(|this, _ev, _window, cx| {
                            this.commit_prop_edit(cx);
                        }),
                    ))
                    .child(Self::prop_icon_button(
                        ElementId::Name(format!("prop-cancel-{key}").into()),
                        Icon::Close,
                        theme.muted,
                        theme,
                        cx.listener(|this, _ev, _window, cx| {
                            this.panels.props.cancel_edit();
                            cx.notify();
                        }),
                    ));
                col = col.child(row);
            } else {
                let key_edit = key.clone();
                let value_edit = value.clone();
                let key_remove = key.clone();
                let row = div()
                    .w_full()
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .child(
                        div()
                            .text_size(tsz(theme, 12.0))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(theme.strong)
                            .child(key.clone()),
                    )
                    .child(
                        div()
                            .flex_1()
                            .overflow_hidden()
                            .text_size(tsz(theme, 12.0))
                            .text_color(theme.muted)
                            .child(value.clone()),
                    )
                    .child(Self::prop_icon_button(
                        ElementId::Name(format!("prop-pencil-{key}").into()),
                        Icon::Pencil,
                        theme.muted,
                        theme,
                        cx.listener(move |this, _ev, window, cx| {
                            this.panels.props.begin_edit(&key_edit, &value_edit);
                            this.focus_panel(window, cx);
                            cx.notify();
                        }),
                    ))
                    .child(Self::prop_icon_button(
                        ElementId::Name(format!("prop-remove-{key}").into()),
                        Icon::Trash,
                        theme.muted,
                        theme,
                        cx.listener(move |this, _ev, _window, cx| {
                            this.remove_prop(&key_remove, cx);
                        }),
                    ));
                col = col.child(row);
            }
        }

        // Nova propriedade: chave + valor + botão de adição.
        let key_active = self.panels.props.active_field == Some(PropField::NewKey);
        let value_active = self.panels.props.active_field == Some(PropField::NewValue);
        let new_key = self.panels.props.new_key.clone();
        let new_key_cursor = self.panels.props.new_key_cursor;
        let new_value = self.panels.props.new_value.clone();
        let new_value_cursor = self.panels.props.new_value_cursor;
        let new_row = div()
            .w_full()
            .flex()
            .items_center()
            .gap(px(6.0))
            .child(Self::prop_field(
                ElementId::Name("prop-new-key".into()),
                &new_key,
                new_key_cursor,
                "nova chave",
                key_active,
                Some(84.0),
                theme,
                cx.listener(|this, _ev, window, cx| {
                    this.panels.props.focus_field(PropField::NewKey);
                    this.focus_panel(window, cx);
                    cx.notify();
                }),
            ))
            .child(Self::prop_field(
                ElementId::Name("prop-new-value".into()),
                &new_value,
                new_value_cursor,
                "valor",
                value_active,
                None,
                theme,
                cx.listener(|this, _ev, window, cx| {
                    this.panels.props.focus_field(PropField::NewValue);
                    this.focus_panel(window, cx);
                    cx.notify();
                }),
            ))
            .child(Self::prop_icon_button(
                ElementId::Name("prop-add".into()),
                Icon::Plus,
                theme.accent,
                theme,
                cx.listener(|this, _ev, _window, cx| {
                    this.add_prop(cx);
                }),
            ));
        col = col.child(new_row);
        if let Some(err) = self.panels.props.error.clone() {
            col = col.child(
                div()
                    .text_size(tsz(theme, 11.0))
                    .text_color(theme.danger)
                    .child(err),
            );
        }
        parent.child(col)
    }

    /// Campo de texto de uma linha da seção Propriedades (mesmo desenho
    /// do campo de busca/settings: texto + cursor `▍` quando ativo).
    #[allow(clippy::too_many_arguments)]
    fn prop_field(
        id: gpui::ElementId,
        value: &str,
        cursor: usize,
        hint: &str,
        active: bool,
        width_px: Option<f32>,
        theme: &Theme,
        on_click: impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static,
    ) -> impl gpui::IntoElement {
        let mut cur = cursor.min(value.len());
        while cur > 0 && !value.is_char_boundary(cur) {
            cur -= 1;
        }
        let shown = if active {
            format!("{}▍{}", &value[..cur], &value[cur..])
        } else {
            value.to_string()
        };
        let mut field = div()
            .id(id)
            .h(px(28.0))
            .flex()
            .items_center()
            .px(px(8.0))
            .rounded(px(8.0))
            .bg(theme.bg)
            .border_1()
            .border_color(if active { theme.accent } else { theme.border })
            .text_size(tsz(theme, 12.0))
            .on_mouse_down(MouseButton::Left, move |ev, window, cx| {
                on_click(ev, window, cx)
            });
        field = match width_px {
            Some(w) => field.w(px(w)).flex_shrink_0(),
            None => field.flex_1(),
        };
        field.child(if shown.is_empty() {
            div().text_color(theme.faint).child(hint.to_string())
        } else {
            div().child(shown)
        })
    }

    /// Botão só-ícone com id dinâmico (chaves de propriedade vêm do texto).
    fn prop_icon_button(
        id: gpui::ElementId,
        icon: Icon,
        color: Hsla,
        theme: &Theme,
        on_click: impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static,
    ) -> impl gpui::IntoElement {
        div()
            .id(id)
            .size(px(21.0))
            .flex_shrink_0()
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(6.0))
            .cursor(CursorStyle::PointingHand)
            .hover(|s| s.bg(theme.hover))
            .on_mouse_down(MouseButton::Left, move |ev, window, cx| {
                on_click(ev, window, cx)
            })
            .child(icon.element(11.0, color))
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
        let mut col = col;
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
            let is_open = active_rel.as_deref() == Some(rel.as_str());
            col = col.child(widgets::list_row_trailing_dyn(
                ElementId::Name(format!("panel-fav-{i}").into()),
                &title,
                Some(rel.as_str()),
                is_open,
                panel_focused && i == selected,
                if is_open { Some("aberta") } else { None },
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
        let mut col = col;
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
                    .text_size(tsz(theme, 12.0))
                    .text_color(theme.muted)
                    .child("As notas abertas aparecem aqui."),
            );
        }
        let recents = self.panels.recents.clone();
        let selected = self.panels.today_nav.selected();
        let active_rel = self.active_tab().map(|t| t.rel.clone());
        for (i, rel) in recents.iter().enumerate() {
            let title = widgets::note_title(rel);
            let rel_open = rel.clone();
            let is_open = active_rel.as_deref() == Some(rel.as_str());
            col = col.child(widgets::panel_row_dyn(
                ElementId::Name(format!("panel-today-recent-{i}").into()),
                &title,
                Some(rel.as_str()),
                is_open,
                panel_focused && i == selected,
                0.0,
                Some(Icon::Clock),
                theme.muted,
                None,
                if is_open { Some("aberta") } else { None },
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
                    .text_size(tsz(theme, 12.0))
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
            col = col.child(widgets::panel_row_dyn(
                ElementId::Name(format!("panel-today-task-{j}").into()),
                &task.text,
                Some(&subtitle),
                false,
                panel_focused && i == selected,
                0.0,
                Some(Icon::Check),
                theme.muted,
                None,
                None,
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

    /// Controles de filtro de Tarefas (fiéis ao `task_filter_controls` do
    /// egui): prioridade, projeto, prazo e mostrar-concluídas, como grupos
    /// segmentados. Estado transitório de sessão (nunca persistido, como
    /// no egui) — o próximo `refresh` recarrega filtrado pelo serviço.
    fn task_filter_controls(&mut self, theme: &Theme, cx: &mut Context<Self>) -> gpui::Div {
        let mini_label = |text: &str| {
            div()
                .text_size(tsz(theme, 11.0))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(theme.muted)
                .child(text.to_string())
        };
        let mut filters = div().flex().flex_col().gap(px(2.0));

        // Prioridade (mesmos rótulos do ComboBox do egui).
        filters = filters.child(mini_label("Prioridade"));
        let mut row = div().flex().flex_wrap().gap(px(4.0));
        let priority = self.panels.tasks_priority;
        for (value, label, id) in [
            (TaskPriorityFilter::All, "Todas", "task-filter-pri-all"),
            (TaskPriorityFilter::High, "Alta", "task-filter-pri-high"),
            (
                TaskPriorityFilter::Medium,
                "Média",
                "task-filter-pri-medium",
            ),
            (TaskPriorityFilter::Low, "Baixa", "task-filter-pri-low"),
            (
                TaskPriorityFilter::Unprioritized,
                "Sem prioridade",
                "task-filter-pri-none",
            ),
        ] {
            row = row.child(widgets::compact_ghost_button(
                ElementId::Name(id.into()),
                label,
                theme,
                priority == value,
                cx.listener(move |this, _ev, _window, cx| {
                    this.panels.set_task_priority(value);
                    cx.notify();
                }),
            ));
        }
        filters = filters.child(row);

        // Projeto: Todos + distintos do vault (ids dinâmicos).
        filters = filters.child(mini_label("Projeto"));
        let mut row = div().flex().flex_wrap().gap(px(4.0));
        let current_project = self.panels.tasks_project.clone();
        row = row.child(widgets::compact_ghost_button(
            ElementId::Name("task-filter-proj-all".into()),
            "Todos",
            theme,
            current_project.is_none(),
            cx.listener(|this, _ev, _window, cx| {
                this.panels.set_task_project(None);
                cx.notify();
            }),
        ));
        for (i, name) in self.panels.tasks_projects.clone().iter().enumerate() {
            let project = name.clone();
            let active = current_project.as_deref() == Some(name.as_str());
            row = row.child(widgets::compact_ghost_button(
                ElementId::Name(format!("task-filter-proj-{i}").into()),
                name.clone(),
                theme,
                active,
                cx.listener(move |this, _ev, _window, cx| {
                    this.panels.set_task_project(Some(project.clone()));
                    cx.notify();
                }),
            ));
        }
        filters = filters.child(row);

        // Prazo.
        filters = filters.child(mini_label("Prazo"));
        let mut row = div().flex().flex_wrap().gap(px(4.0));
        let due = self.panels.tasks_due;
        for (value, label, id) in [
            (TaskDueFilter::All, "Todas", "task-filter-due-all"),
            (
                TaskDueFilter::Overdue,
                "Vencidas",
                "task-filter-due-overdue",
            ),
            (TaskDueFilter::Today, "Hoje", "task-filter-due-today"),
            (
                TaskDueFilter::Without,
                "Sem prazo",
                "task-filter-due-without",
            ),
        ] {
            row = row.child(widgets::compact_ghost_button(
                ElementId::Name(id.into()),
                label,
                theme,
                due == value,
                cx.listener(move |this, _ev, _window, cx| {
                    this.panels.set_task_due(value);
                    cx.notify();
                }),
            ));
        }
        filters = filters.child(row);

        // Mostrar concluídas liga/desliga (checkbox do egui).
        let show_done = self.panels.tasks_show_done;
        filters = filters.child(div().flex().flex_wrap().gap(px(4.0)).child(
            widgets::compact_ghost_button(
                ElementId::Name("task-filter-show-done".into()),
                "Mostrar concluídas",
                theme,
                show_done,
                cx.listener(|this, _ev, _window, cx| {
                    let next = !this.panels.tasks_show_done;
                    this.panels.set_tasks_show_done(next);
                    cx.notify();
                }),
            ),
        ));
        filters
    }

    /// Tarefas (§2.4, fatia 7): filtros do egui + lista real do §3.1 já
    /// ordenada pelo serviço. Checkbox conclui/reabre salvando pelo
    /// serviço; clique na linha abre a nota já na linha da tarefa.
    fn tasks_panel_content(
        &mut self,
        col: gpui::Div,
        theme: &Theme,
        panel_focused: bool,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let mut col = col;
        if self.panels.tasks_status() == PanelStatus::Empty && self.panels.tasks_total == 0 {
            // Como no egui: sem nenhuma tarefa, nem os filtros aparecem.
            return col.child(widgets::empty_state(
                Icon::Check,
                "Nenhuma tarefa",
                TASKS_EMPTY_ALL,
                theme,
            ));
        }
        col = col.child(self.task_filter_controls(theme, cx));
        // Progresso (sidebar v2): barra sobre os contadores que já
        // existem no modelo + o mesmo contador em texto.
        let progress_pct = if self.panels.tasks_total > 0 {
            self.panels.tasks_done_count as f32 / self.panels.tasks_total as f32
        } else {
            0.0
        };
        col = col
            .child(
                div()
                    .w_full()
                    .h(px(6.0))
                    .rounded(px(3.0))
                    .bg(theme.hover)
                    .child(
                        div()
                            .h(px(6.0))
                            .rounded(px(3.0))
                            .bg(theme.accent)
                            .w(px((progress_pct * 252.0).clamp(0.0, 252.0))),
                    ),
            )
            .child(
                div()
                    .text_size(tsz(theme, 11.0))
                    .text_color(theme.faint)
                    .child(format!(
                        "{} de {} concluídas",
                        self.panels.tasks_done_count, self.panels.tasks_total
                    )),
            );
        if self.panels.tasks.is_empty() {
            let message = self
                .panels
                .tasks_empty_message()
                .unwrap_or(TASKS_EMPTY_FILTER);
            return col.child(
                div()
                    .text_size(tsz(theme, 12.0))
                    .text_color(theme.muted)
                    .child(message),
            );
        }
        let today = if self.panels.today_key.is_empty() {
            nexus_storage::vault::today_key()
        } else {
            self.panels.today_key.clone()
        };
        let tasks = self.panels.tasks.clone();
        let selected = self.panels.tasks_nav.selected();
        for (i, task) in tasks.iter().enumerate() {
            let rel_open = task.rel.clone();
            let rel_check = task.rel.clone();
            let line = task.line;
            // Cabe no painel de 300px (o egui recorta na pintura; aqui o
            // texto é truncado com … antes, para a linha não estourar).
            let subtitle = one_line_truncate(&task_secondary(task, &today), 42);
            let title = one_line_truncate(&task.text, 36);
            let overdue = task_is_overdue(task, &today);
            let prio_badge = task.priority.map(|p| format!("!p{p}"));
            col = col.child(widgets::task_row_dyn(
                ElementId::Name(format!("panel-task-{i}").into()),
                &title,
                &subtitle,
                task.done,
                overdue,
                panel_focused && i == selected,
                prio_badge.as_deref(),
                theme,
                cx.listener(move |this, _ev, window, cx| {
                    this.panels.tasks_nav.select(i);
                    this.open_rel(&rel_open, window, cx);
                    this.jump_to_line(line, window, cx);
                }),
                cx.listener(move |this, _ev, _window, cx| {
                    this.panels.tasks_nav.select(i);
                    this.toggle_task_any(&rel_check, line, cx);
                }),
            ));
        }
        col
    }

    fn active_tab(&self) -> Option<&Tab> {
        self.active.and_then(|i| self.tabs.get(i))
    }

    /// Rail de utilidades (§2.2): Arquivos, seletor de painéis e avisos
    /// honestos para Assistente/Configurações (fatias seguintes).
    fn rail(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let mut rail = div()
            .w(px(46.0))
            .flex_shrink(0.0)
            .h_full()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(4.0))
            .py(px(8.0))
            .bg(theme.panel)
            .border_l_1()
            .border_color(theme.border);
        let files_color = if self.left_open {
            theme.accent_text
        } else {
            theme.muted
        };
        rail = rail.child(
            div()
                .size(px(38.0))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(8.0))
                .bg(if self.left_open {
                    theme.accent_soft
                } else {
                    theme.panel
                })
                .child(widgets::icon_button(
                    "rail-files",
                    Icon::Files,
                    16.0,
                    files_color,
                    &theme,
                    cx.listener(Self::on_rail_files),
                )),
        );
        rail = rail.child(div().w(px(24.0)).h(px(1.0)).bg(theme.border_soft));
        // Graph (sidebar v2.1): destino central no topo do grupo de
        // painéis — abre em Global sem precisar abrir Conexões antes;
        // minimizado/apagado quando o grafo é o centro atual.
        rail = rail.child(
            div()
                .size(px(38.0))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(8.0))
                .bg(if self.graph_open {
                    theme.accent_soft
                } else {
                    theme.panel
                })
                .child(widgets::icon_button(
                    "rail-graph",
                    Icon::Graph,
                    16.0,
                    if self.graph_open {
                        theme.accent_text
                    } else {
                        theme.muted
                    },
                    &theme,
                    cx.listener(Self::on_rail_graph),
                )),
        );
        rail = rail.child(div().w(px(24.0)).h(px(1.0)).bg(theme.border_soft));
        let kinds: [(&'static str, Icon, PanelKind); 6] = [
            ("rail-tags", Icon::Tag, PanelKind::Tags),
            ("rail-outline", Icon::ListTree, PanelKind::Outline),
            ("rail-connections", Icon::Network, PanelKind::Connections),
            ("rail-favorites", Icon::Star, PanelKind::Favorites),
            ("rail-today", Icon::Calendar, PanelKind::Today),
            ("rail-tasks", Icon::Check, PanelKind::Tasks),
        ];
        for (id, icon, kind) in kinds {
            let active = self.panels.open && self.panels.active == kind;
            rail = rail.child(
                div()
                    .size(px(38.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(8.0))
                    .bg(if active {
                        theme.accent_soft
                    } else {
                        theme.panel
                    })
                    .child(widgets::icon_button(
                        id,
                        icon,
                        16.0,
                        if active {
                            theme.accent_text
                        } else {
                            theme.muted
                        },
                        &theme,
                        cx.listener(move |this, _ev, window, cx| {
                            this.toggle_panel_kind(kind, window, cx)
                        }),
                    )),
            );
        }
        rail = rail.child(div().flex_1());
        // Assistente e Configurações abrem destinos CENTRAIS (sidebar
        // v2), substituindo o editor sem fechar a aba da nota. O
        // assistente é a view honesta sem serviço (ver `assistant_view`).
        rail = rail.child(
            div()
                .size(px(38.0))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(8.0))
                .bg(if self.assistant_open {
                    theme.accent_soft
                } else {
                    theme.panel
                })
                .child(widgets::icon_button(
                    "rail-assistant",
                    Icon::Sparkles,
                    16.0,
                    if self.assistant_open {
                        theme.accent_text
                    } else {
                        theme.muted
                    },
                    &theme,
                    cx.listener(|this, _ev, window, cx| {
                        this.toggle_assistant(window, cx);
                    }),
                )),
        );
        rail.child(
            div()
                .size(px(38.0))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(8.0))
                .bg(if self.settings_open {
                    theme.accent_soft
                } else {
                    theme.panel
                })
                .child(widgets::icon_button(
                    "rail-settings",
                    Icon::Sliders,
                    16.0,
                    if self.settings_open {
                        theme.accent_text
                    } else {
                        theme.muted
                    },
                    &theme,
                    cx.listener(|this, _ev, window, cx| {
                        if this.settings_open {
                            this.close_settings(window, cx);
                        } else {
                            this.open_settings(window, cx);
                        }
                    }),
                )),
        )
    }
}

// ------------------------------------------------------------ tela do grafo

/// Chip alternável da tela do grafo (toolbar/inspector): ativo ganha o
/// fundo suave do acento, como os `ghost_button` ativos dos painéis.
fn graph_chip(theme: &Theme, active: bool, label: String, id: ElementId) -> gpui::Stateful<Div> {
    div()
        .id(id)
        .h(px(26.0))
        .px(px(10.0))
        .flex()
        .items_center()
        .rounded(px(13.0))
        .border_1()
        .border_color(if active {
            theme.accent
        } else {
            theme.border_soft
        })
        .bg(if active {
            theme.accent_soft
        } else {
            theme.panel
        })
        .text_size(tsz(theme, 12.0))
        .text_color(if active {
            theme.accent_text
        } else {
            theme.muted
        })
        .cursor(CursorStyle::PointingHand)
        .hover(|this| this.bg(theme.hover))
        .child(label)
}

fn graph_pill_button(
    theme: &Theme,
    id: &'static str,
    label: String,
    width: f32,
) -> gpui::Stateful<Div> {
    div()
        .id(id)
        .w(px(width))
        .h(px(28.0))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(7.0))
        .text_size(tsz(theme, 12.0))
        .text_color(theme.text)
        .cursor(CursorStyle::PointingHand)
        .hover(|this| this.bg(theme.hover))
        .child(label)
}

impl WorkspaceView {
    /// Tela do grafo (§2.7) no lugar do editor: toolbar (escopo
    /// Global/Local sincronizado com o foco local, contagens, selo de
    /// truncado, voltar), canvas com zoom pill flutuante como o egui e
    /// inspector lateral compacto (stats, filtros, sugestões, legenda)
    /// espelhando as seções do `show_inspector` de lá.
    fn graph_view(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.refresh_graph_cache();
        let theme = self.theme.clone();
        let layout_nodes = self.graph_cache.layout.nodes.len();
        let truncated = self.graph_cache.truncated;
        let (visible, positions_all) = self.graph_visible_positions();
        let visible_edges = {
            let gs = self.graph.borrow();
            gs.visible_edges(&self.graph_cache.layout, &visible)
        };
        let edges_count = visible_edges.len();
        let orphans_visible = visible
            .iter()
            .filter(|i| self.graph_cache.layout.nodes[**i].orphan)
            .count();
        let tags = tag_counts(&self.graph_cache.layout.nodes);
        let folders = folder_list(&self.graph_cache.layout.nodes);
        let sugg = graph_suggestions(
            &self.graph_cache.layout.nodes,
            &self.graph_cache.layout.edges,
        );
        let (zoom, selected_rel, hovered_rel, filters) = {
            let gs = self.graph.borrow();
            (
                gs.zoom,
                gs.selected.clone(),
                gs.hovered.clone(),
                gs.filters.clone(),
            )
        };
        let focus_rel = selected_rel.clone().or_else(|| hovered_rel.clone());
        let focus_node = focus_rel.as_ref().and_then(|rel| {
            self.graph_cache
                .layout
                .by_rel
                .get(rel)
                .map(|i| self.graph_cache.layout.nodes[*i].clone())
        });

        // --- toolbar -------------------------------------------------
        let seg = |id: &'static str, label: &'static str, active: bool, cx: &mut Context<Self>| {
            div()
                .id(id)
                .h(px(26.0))
                .px(px(12.0))
                .flex()
                .items_center()
                .rounded(px(6.0))
                .bg(if active { theme.card } else { theme.panel })
                .border_1()
                .border_color(if active { theme.border } else { theme.panel })
                .text_size(tsz(&theme, 12.0))
                .text_color(if active {
                    theme.accent_text
                } else {
                    theme.muted
                })
                .cursor(CursorStyle::PointingHand)
                .child(label)
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _ev, _window, cx| {
                        let mut gs = this.graph.borrow_mut();
                        if label == "Global" {
                            gs.filters.global_scope = true;
                            gs.filters.local_focus = false;
                        } else {
                            gs.filters.global_scope = false;
                            if gs.selected.is_some() {
                                gs.filters.local_focus = true;
                            }
                        }
                        drop(gs);
                        if label != "Global" && this.graph.borrow().selected.is_none() {
                            this.push_toast(
                                ToastKind::Info,
                                "Foco local",
                                Some("Escolha uma sugestão para ativar o foco local".to_string()),
                            );
                        }
                        cx.notify();
                    }),
                )
        };
        let mut toolbar = div()
            .h(px(40.0))
            .w_full()
            .flex()
            .items_center()
            .gap(px(8.0))
            .px(px(12.0))
            .bg(theme.panel)
            .border_b_1()
            .border_color(theme.border)
            .child(seg(
                "graph-scope-global",
                "Global",
                filters.global_scope,
                cx,
            ))
            .child(seg("graph-scope-local", "Local", !filters.global_scope, cx))
            .child(
                div()
                    .text_size(tsz(&theme, 12.0))
                    .text_color(theme.muted)
                    .child(format!(
                        "{} de {} notas · {} conexões visíveis",
                        visible.len(),
                        layout_nodes,
                        edges_count
                    )),
            );
        if truncated {
            toolbar = toolbar.child(
                div()
                    .h(px(22.0))
                    .px(px(8.0))
                    .flex()
                    .items_center()
                    .rounded(px(11.0))
                    .border_1()
                    .border_color(theme.warning)
                    .text_size(tsz(&theme, 11.0))
                    .text_color(theme.warning)
                    .child(format!("Truncado: limite de {GRAPH_LIMIT} notas")),
            );
        }
        // Zoom no fluxo da toolbar (o `zoom_overlay` flutuante do egui
        // como referência visual; pill absoluta sobre o elemento
        // customizado não renderizou neste pin — nada de controle
        // invisível, o grupo mora na toolbar como os demais botões).
        toolbar = toolbar
            .child(div().flex_1())
            .child(
                graph_pill_button(&theme, "graph-zoom-out", "-".to_string(), 30.0).on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _ev, _window, cx| {
                        this.graph.borrow_mut().zoom_at(Pos::ZERO, 1.0 / ZOOM_STEP);
                        cx.notify();
                    }),
                ),
            )
            .child(
                div()
                    .w(px(44.0))
                    .text_center()
                    .text_size(tsz(&theme, 12.0))
                    .text_color(theme.muted)
                    .child(format!("{:.0}%", zoom * 100.0)),
            )
            .child(
                graph_pill_button(&theme, "graph-zoom-in", "+".to_string(), 30.0).on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _ev, _window, cx| {
                        this.graph.borrow_mut().zoom_at(Pos::ZERO, ZOOM_STEP);
                        cx.notify();
                    }),
                ),
            )
            .child(
                graph_pill_button(&theme, "graph-fit", "Ajustar".to_string(), 58.0).on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _ev, _window, cx| {
                        this.graph.borrow_mut().fit_requested = true;
                        cx.notify();
                    }),
                ),
            )
            .child(div().w(px(6.0)))
            .child(widgets::ghost_button(
                "graph-back",
                "Voltar ao editor",
                &theme,
                false,
                cx.listener(|this, _ev, window, cx| this.close_graph(window, cx)),
            ));

        // --- canvas --------------------------------------------------
        let mut canvas = div()
            .id("graph-canvas")
            .relative()
            .flex_1()
            .h_full()
            .bg(theme.bg)
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_graph_mouse_down))
            .on_mouse_move(cx.listener(Self::on_graph_mouse_move))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::on_graph_mouse_up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::on_graph_mouse_up_out))
            .on_scroll(cx.listener(Self::on_graph_scroll))
            .on_key_down(cx.listener(Self::on_graph_key))
            .child(GraphCanvasElement { view: cx.entity() });
        if let Some(handle) = &self.graph_focus {
            canvas = canvas.track_focus(handle);
        }
        let mut canvas_wrap = div()
            .relative()
            .flex_1()
            .h_full()
            .flex()
            .flex_col()
            .child(canvas);
        // Avisos de vazio em faixa no fluxo (sob o canvas): overlay
        // absoluto sobre o elemento customizado não renderiza neste pin.
        let empty_msg: Option<String> = if layout_nodes == 0 {
            Some(if self.panels.is_building() {
                "Construindo o índice…".to_string()
            } else {
                "Nenhuma nota no vault para mostrar no grafo.".to_string()
            })
        } else if visible.is_empty() {
            Some("Nenhum nó passa nos filtros — Limpar no inspector".to_string())
        } else {
            None
        };
        if let Some(msg) = empty_msg {
            canvas_wrap = canvas_wrap.child(
                div()
                    .h(px(28.0))
                    .w_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .bg(theme.card)
                    .border_t_1()
                    .border_color(theme.border)
                    .text_size(tsz(&theme, 12.0))
                    .text_color(theme.muted)
                    .child(msg),
            );
        }

        // --- inspector lateral (espelho compacto do egui) ----------
        let stat = |value: String, label: &'static str| {
            div()
                .flex_1()
                .h(px(46.0))
                .px(px(8.0))
                .flex()
                .flex_col()
                .justify_center()
                .rounded(px(8.0))
                .bg(theme.hover)
                .child(
                    div()
                        .text_size(tsz(&theme, 15.0))
                        .text_color(theme.strong)
                        .child(value),
                )
                .child(
                    div()
                        .text_size(tsz(&theme, 11.0))
                        .text_color(theme.muted)
                        .child(label),
                )
        };
        let density = if !visible.is_empty() {
            edges_count as f32 * 2.0 / visible.len() as f32
        } else {
            0.0
        };
        let mut inspector = div()
            .id("graph-inspector")
            .w(px(232.0))
            .flex_shrink(0.0)
            .h_full()
            .overflow_y_scroll()
            .track_scroll(&self.graph_scroll)
            .flex()
            .flex_col()
            .gap(px(10.0))
            .p(px(12.0))
            .bg(theme.panel)
            .border_l_1()
            .border_color(theme.border);
        inspector = inspector
            .child(
                div()
                    .text_size(tsz(&theme, 16.0))
                    .text_color(theme.strong)
                    .child("Grafo"),
            )
            .child(
                div()
                    .flex()
                    .gap(px(6.0))
                    .child(stat(visible.len().to_string(), "Notas"))
                    .child(stat(edges_count.to_string(), "Conexões"))
                    .child(stat(orphans_visible.to_string(), "Órfãs")),
            )
            .child(
                div()
                    .text_size(tsz(&theme, 11.0))
                    .text_color(theme.muted)
                    .child(format!("Densidade: {density:.2} links / nota")),
            )
            .child(
                div()
                    .text_size(tsz(&theme, 11.0))
                    .text_color(theme.faint)
                    .child("Clique num nó para abrir · arraste para mover · roda para ampliar · F enquadra"),
            );

        // Nó em foco (selecionado pela sugestão ou sob o cursor).
        if let Some(node) = &focus_node {
            let mut info = div()
                .flex()
                .flex_col()
                .gap(px(2.0))
                .px(px(8.0))
                .py(px(6.0))
                .rounded(px(8.0))
                .bg(theme.card)
                .border_1()
                .border_color(theme.border_soft)
                .child(
                    div()
                        .text_size(tsz(&theme, 13.0))
                        .text_color(theme.strong)
                        .child(short_title(&node.title, 26)),
                )
                .child(
                    div()
                        .text_size(tsz(&theme, 11.0))
                        .text_color(theme.muted)
                        .child(format!("{} conexões", node.degree)),
                );
            if filters.show_tags && !node.tags.is_empty() {
                let tags_line: Vec<String> = node.tags.iter().map(|t| format!("#{t}")).collect();
                info = info.child(
                    div()
                        .text_size(tsz(&theme, 11.0))
                        .text_color(theme.accent_text)
                        .child(tags_line.join(" · ")),
                );
            }
            inspector = inspector.child(info);
        }
        if selected_rel.is_some() {
            inspector = inspector.child(
                graph_chip(
                    &theme,
                    filters.local_focus,
                    if filters.local_focus {
                        "Sair do foco local".to_string()
                    } else {
                        "Foco local".to_string()
                    },
                    ElementId::Name("graph-local-focus".into()),
                )
                .w_full()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _ev, _window, cx| {
                        let mut gs = this.graph.borrow_mut();
                        gs.filters.local_focus = !gs.filters.local_focus;
                        gs.filters.global_scope = !gs.filters.local_focus;
                        cx.notify();
                    }),
                ),
            );
        } else {
            inspector = inspector.child(
                div()
                    .text_size(tsz(&theme, 11.0))
                    .text_color(theme.faint)
                    .child("Escolha uma sugestão para ativar o foco local."),
            );
        }

        inspector = inspector.child(widgets::section_label("Filtros", &theme));
        let toggle = |id: &'static str,
                      label: &'static str,
                      active: bool,
                      group: bool,
                      cx: &mut Context<Self>| {
            graph_chip(
                &theme,
                active,
                label.to_string(),
                ElementId::Name(id.into()),
            )
            .w_full()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _ev, _window, cx| {
                    let mut gs = this.graph.borrow_mut();
                    match label {
                        "Mostrar tags" => gs.filters.show_tags = !gs.filters.show_tags,
                        "Só órfãs" => gs.filters.orphans_only = !gs.filters.orphans_only,
                        _ => {
                            gs.filters.group_by_folder = !gs.filters.group_by_folder;
                            gs.fit_requested = true;
                        }
                    }
                    let _ = group;
                    cx.notify();
                }),
            )
        };
        inspector = inspector
            .child(toggle(
                "graph-show-tags",
                "Mostrar tags",
                filters.show_tags,
                false,
                cx,
            ))
            .child(toggle(
                "graph-orphans-only",
                "Só órfãs",
                filters.orphans_only,
                false,
                cx,
            ))
            .child(toggle(
                "graph-group-folder",
                "Agrupar por pasta",
                filters.group_by_folder,
                true,
                cx,
            ));

        // Pasta: botão que cicla Todas → cada pasta de topo.
        let folder_label = if filters.filter_folder.is_empty() {
            "Todas as pastas".to_string()
        } else {
            filters.filter_folder.clone()
        };
        let folders_for_click = folders.clone();
        inspector = inspector.child(
            graph_chip(
                &theme,
                !filters.filter_folder.is_empty(),
                format!("Pasta: {folder_label}"),
                ElementId::Name("graph-folder-cycle".into()),
            )
            .w_full()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _ev, _window, cx| {
                    let mut gs = this.graph.borrow_mut();
                    let cur = folders_for_click
                        .iter()
                        .position(|f| *f == gs.filters.filter_folder)
                        .unwrap_or(0);
                    gs.filters.filter_folder =
                        folders_for_click[(cur + 1) % folders_for_click.len()].clone();
                    gs.fit_requested = true;
                    cx.notify();
                }),
            ),
        );

        // Tags: chips das 16 mais contadas (como o take(16) do egui).
        if tags.is_empty() {
            inspector = inspector.child(
                div()
                    .text_size(tsz(&theme, 11.0))
                    .text_color(theme.faint)
                    .child("Sem tags no vault"),
            );
        } else {
            let mut chips = div().flex().flex_wrap().gap(px(6.0));
            for (tag, _count) in tags.iter().take(16) {
                let active = filters.filter_tags.contains(tag);
                let tag_click = tag.clone();
                chips = chips.child(
                    div()
                        .id(ElementId::Name(format!("graph-tag-{tag}").into()))
                        .h(px(24.0))
                        .px(px(9.0))
                        .flex()
                        .items_center()
                        .rounded(px(12.0))
                        .border_1()
                        .border_color(theme.border_soft)
                        .bg(if active {
                            theme.accent
                        } else {
                            theme.accent_soft
                        })
                        .text_size(tsz(&theme, 11.0))
                        .text_color(if active {
                            theme.on_accent
                        } else {
                            theme.accent_text
                        })
                        .cursor(CursorStyle::PointingHand)
                        .child(format!("#{tag}"))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _ev, _window, cx| {
                                let mut gs = this.graph.borrow_mut();
                                if gs.filters.filter_tags.contains(&tag_click) {
                                    gs.filters.filter_tags.remove(&tag_click);
                                } else {
                                    gs.filters.filter_tags.insert(tag_click.clone());
                                }
                                gs.fit_requested = true;
                                cx.notify();
                            }),
                        ),
                );
            }
            inspector = inspector.child(chips);
        }
        inspector = inspector.child(
            div()
                .flex()
                .gap(px(6.0))
                .child(widgets::ghost_button(
                    "graph-inspector-fit",
                    "Enquadrar",
                    &theme,
                    false,
                    cx.listener(|this, _ev, _window, cx| {
                        this.graph.borrow_mut().fit_requested = true;
                        cx.notify();
                    }),
                ))
                .child(widgets::ghost_button(
                    "graph-inspector-clear",
                    "Limpar",
                    &theme,
                    false,
                    cx.listener(|this, _ev, _window, cx| {
                        this.graph.borrow_mut().filters.clear();
                        this.graph.borrow_mut().fit_requested = true;
                        cx.notify();
                    }),
                )),
        );

        // Sugestões por tags em comum (cap 250 no modelo puro).
        inspector = inspector.child(widgets::section_label("Sugestões", &theme));
        if sugg.is_empty() {
            inspector = inspector.child(
                div()
                    .text_size(tsz(&theme, 11.0))
                    .text_color(theme.faint)
                    .child("Nenhuma conexão sugerida"),
            );
        }
        for (a, b, shared) in sugg.iter().take(5) {
            let title_of = |rel: &str| {
                self.graph_cache
                    .layout
                    .by_rel
                    .get(rel)
                    .map(|i| self.graph_cache.layout.nodes[*i].title.clone())
                    .unwrap_or_else(|| rel.to_string())
            };
            let label = format!("{} ↔ {} · {shared} tag(s)", title_of(a), title_of(b));
            let a_click = a.clone();
            let a_pos = self
                .graph_cache
                .layout
                .by_rel
                .get(a)
                .map(|i| positions_all[*i])
                .unwrap_or_default();
            inspector = inspector.child(
                graph_chip(
                    &theme,
                    false,
                    label,
                    ElementId::Name(format!("graph-sugg-{a}-{b}").into()),
                )
                .w_full()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _ev, _window, cx| {
                        let mut gs = this.graph.borrow_mut();
                        gs.selected = Some(a_click.clone());
                        gs.center_on(a_pos);
                        cx.notify();
                    }),
                ),
            );
        }

        // Legenda.
        inspector = inspector.child(widgets::section_label("Legenda", &theme));
        let legend_row = |color: Hsla, label: &'static str| {
            div()
                .flex()
                .items_center()
                .gap(px(6.0))
                .child(div().w(px(10.0)).h(px(10.0)).rounded_full().bg(color))
                .child(
                    div()
                        .text_size(tsz(&theme, 11.0))
                        .text_color(theme.muted)
                        .child(label),
                )
        };
        inspector = inspector
            .child(legend_row(theme.card, "Nota"))
            .child(legend_row(theme.warning, "Órfã"))
            .child(legend_row(theme.accent, "Ativa / selecionada"))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .child(div().w(px(18.0)).h(px(2.0)).bg(theme.border))
                    .child(
                        div()
                            .text_size(tsz(&theme, 11.0))
                            .text_color(theme.muted)
                            .child("Ligação"),
                    ),
            );

        let row = div()
            .flex_1()
            .w_full()
            .flex()
            .flex_row()
            .child(canvas_wrap)
            .child(inspector);
        div()
            .flex_1()
            .w_full()
            .h_full()
            .flex()
            .flex_col()
            .child(toolbar)
            .child(row)
    }
}

// ---------------------------------------------------------- canvas do grafo

/// Elemento de pintura do grafo (§2.7): espelho do `EditorElement` — lê a
/// vista no prepaint (bounds guardados para os gestos, fit aplicado na
/// primeira pintura conhecida) e pinta fundo, arestas (paths agrupados
/// por tinta), círculos dos nós e rótulos moldados com cache. Os gestos
/// de mouse moram no div pai, no `WorkspaceView`.
struct GraphCanvasElement {
    view: Entity<WorkspaceView>,
}

struct GraphCanvasPrepaint {
    quads: Vec<PaintQuad>,
    paths: Vec<(GpuiPath, Hsla)>,
    labels: Vec<(Point<Pixels>, Arc<WrappedLine>, f32)>,
}

fn graph_alpha(color: Hsla, alpha: f32) -> Hsla {
    let mut c = color;
    c.a *= alpha;
    c
}

/// Rótulo moldado com cache por (texto, tinta, modo, escala): o shaping é
/// o custo que a nota grande ensinou a não repetir por frame (fatia 8).
fn graph_shape_label(
    cache: &GraphLabelCache,
    text: &str,
    kind: u8,
    theme: &Theme,
    window: &mut Window,
) -> Option<Arc<WrappedLine>> {
    let key = (
        text.to_string(),
        kind,
        theme.dark,
        (theme.font_scale * 10.0).round() as i32,
    );
    if let Some(cached) = cache.borrow().get(&key) {
        return Some(cached.clone());
    }
    let (color, size) = match kind {
        1 => (theme.accent_text, tsz(theme, 12.0)),
        2 => (theme.faint, tsz(theme, 12.0)),
        3 => (theme.faint, tsz(theme, 11.0)),
        _ => (theme.text, tsz(theme, 12.0)),
    };
    let run = TextRun {
        len: text.len(),
        font: gpui::font(FONT_SANS),
        color,
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let shaped = window
        .text_system()
        .clone()
        .shape_text(
            gpui::SharedString::from(text.to_string()),
            size,
            &[run],
            None,
            None,
        )
        .ok()
        .and_then(|mut lines| lines.drain(..).next())
        .map(Arc::new);
    if let Some(shaped) = &shaped {
        let mut cache = cache.borrow_mut();
        if cache.len() > 4096 {
            cache.clear();
        }
        cache.insert(key, shaped.clone());
    }
    shaped
}

impl Element for GraphCanvasElement {
    type RequestLayoutState = ();
    type PrepaintState = GraphCanvasPrepaint;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&gpui::GlobalElementId>,
        _inspector_id: Option<&gpui::InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (gpui::LayoutId, Self::RequestLayoutState) {
        let mut style = gpui::Style::default();
        style.size.width = gpui::relative(1.0).into();
        style.size.height = gpui::relative(1.0).into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&gpui::GlobalElementId>,
        _inspector_id: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        let t0 = Instant::now();
        let view = self.view.read(cx);
        let theme = view.theme.clone();
        let metrics_enabled = view.metrics_enabled;
        view.graph_bounds.set(Some((
            f32::from(bounds.left()),
            f32::from(bounds.top()),
            f32::from(bounds.size.width),
            f32::from(bounds.size.height),
        )));
        let active_rel = view
            .active
            .and_then(|i| view.tabs.get(i))
            .map(|t| t.rel.clone());
        let labels_cache = view.graph_labels.clone();
        let mut gs = view.graph.borrow_mut();
        let layout = &view.graph_cache.layout;
        let visible = gs.visible_nodes(layout);
        let positions_all = gs.display_positions(layout, &visible);
        if gs.fit_requested && f32::from(bounds.size.width) > 0.0 {
            let vpos: Vec<Pos> = visible.iter().map(|i| positions_all[*i]).collect();
            gs.apply_fit(
                f32::from(bounds.size.width),
                f32::from(bounds.size.height),
                &vpos,
            );
            gs.fit_requested = false;
        }
        let camera = gs.camera;
        let zoom = gs.zoom;
        let selected = gs.selected.clone();
        let hovered = gs.hovered.clone();
        let show_tags = gs.filters.show_tags;
        let local_focus = gs.filters.local_focus;
        let neighbors = selected
            .as_ref()
            .map(|sel| neighbors_of(layout, sel))
            .unwrap_or_default();
        let center_x = bounds.left() + bounds.size.width / 2.0;
        let center_y = bounds.top() + bounds.size.height / 2.0;
        let to_window = |world: Pos| -> Point<Pixels> {
            let rel = to_screen_rel(world, camera, zoom);
            point(center_x + px(rel.x), center_y + px(rel.y))
        };

        // Arestas em três paths por tinta (normal/focada/esmaecida), como
        // as cores do canvas do egui; invisível não entra.
        let width = px((1.2 * zoom).clamp(1.0, 2.5));
        let mut normal = PathBuilder::stroke(width);
        let mut focused_path = PathBuilder::stroke(width);
        let mut dim_path = PathBuilder::stroke(width);
        let (mut has_normal, mut has_focused, mut has_dim) = (false, false, false);
        for edge in gs.visible_edges(layout, &visible) {
            let a = &layout.nodes[edge.a];
            let b = &layout.nodes[edge.b];
            let is_focused = selected.as_deref().is_some_and(|sel| {
                a.rel == sel
                    || b.rel == sel
                    || (neighbors.contains(&a.rel) && neighbors.contains(&b.rel))
            });
            let (builder, has) = if local_focus && !is_focused {
                (&mut dim_path, &mut has_dim)
            } else if is_focused {
                (&mut focused_path, &mut has_focused)
            } else {
                (&mut normal, &mut has_normal)
            };
            builder.move_to(to_window(positions_all[edge.a]));
            builder.line_to(to_window(positions_all[edge.b]));
            *has = true;
        }
        let mut paths: Vec<(GpuiPath, Hsla)> = Vec::new();
        if has_normal {
            if let Ok(p) = normal.build() {
                paths.push((p, theme.border));
            }
        }
        if has_focused {
            if let Ok(p) = focused_path.build() {
                paths.push((p, theme.accent));
            }
        }
        if has_dim {
            if let Ok(p) = dim_path.build() {
                paths.push((p, graph_alpha(theme.border_soft, 0.6)));
            }
        }

        // Fundo + nós (círculos) e rótulos ao lado.
        let mut quads: Vec<PaintQuad> = vec![fill(bounds, theme.bg)];
        let mut labels: Vec<(Point<Pixels>, Arc<WrappedLine>, f32)> = Vec::new();
        let radius = node_radius_screen(zoom);
        let right_limit = bounds.left() + bounds.size.width + px(radius + 170.0);
        let left_limit = bounds.left() - px(radius + 10.0);
        let top_limit = bounds.top() - px(radius + 10.0);
        let bottom_limit = bounds.top() + bounds.size.height + px(radius + 30.0);
        let visible_edges_len = paths.len();
        for idx in &visible {
            let node = &layout.nodes[*idx];
            let center = to_window(positions_all[*idx]);
            if center.x < left_limit
                || center.x > right_limit
                || center.y < top_limit
                || center.y > bottom_limit
            {
                continue;
            }
            let is_active = active_rel.as_deref() == Some(node.rel.as_str());
            let is_selected = selected.as_deref() == Some(node.rel.as_str());
            let highlighted = is_active || is_selected;
            let is_hovered = hovered.as_deref() == Some(node.rel.as_str());
            let dimmed = is_dimmed(&gs.filters, selected.as_deref(), &neighbors, &node.rel);
            let alpha = if dimmed { 0.35 } else { 1.0 };
            let fill_color = if highlighted {
                theme.accent
            } else if node.orphan {
                graph_alpha(theme.warning, if theme.dark { 0.16 } else { 0.10 })
            } else {
                theme.card
            };
            let border_color = if highlighted {
                theme.accent
            } else if is_hovered {
                theme.accent_text
            } else if node.orphan {
                theme.warning
            } else {
                theme.border
            };
            let border_w = if highlighted || is_hovered {
                px(2.0)
            } else {
                px(1.0)
            };
            let node_bounds = Bounds::new(
                point(center.x - px(radius), center.y - px(radius)),
                gpui::size(px(radius * 2.0), px(radius * 2.0)),
            );
            quads.push(
                fill(node_bounds, graph_alpha(fill_color, alpha))
                    .corner_radii(px(radius))
                    .border_widths(border_w)
                    .border_color(graph_alpha(border_color, alpha)),
            );

            if zoom < 0.35 {
                continue;
            }
            let (title, tag_line) = label_lines(node, show_tags, zoom);
            let display = if is_hovered || is_selected {
                format!("{title} · {}", node.degree)
            } else {
                title
            };
            let kind: u8 = if dimmed {
                2
            } else if highlighted || is_hovered {
                1
            } else {
                0
            };
            let label_x = center.x + px(radius + 6.0);
            if label_x > bounds.left() + bounds.size.width - px(12.0) {
                continue;
            }
            let title_h = 15.0 * theme.font_scale;
            let label_y = center.y
                - px(title_h / 2.0)
                - if tag_line.is_some() {
                    px(title_h / 2.0)
                } else {
                    px(0.0)
                };
            if let Some(shaped) = graph_shape_label(&labels_cache, &display, kind, &theme, window) {
                labels.push((point(label_x, label_y), shaped, title_h));
            }
            if let (Some(tag), false) = (&tag_line, dimmed) {
                if let Some(shaped) = graph_shape_label(&labels_cache, tag, 3, &theme, window) {
                    labels.push((point(label_x, label_y + px(title_h)), shaped, title_h));
                }
            }
        }
        let visible_count = visible.len();
        drop(gs);
        if metrics_enabled {
            eprintln!(
                "NEXUS_GPUI_METRICS graph_prepaint_us={} nodes_visible={} edge_paths={} zoom={zoom:.2}",
                t0.elapsed().as_micros(),
                visible_count,
                visible_edges_len
            );
        }
        GraphCanvasPrepaint {
            quads,
            paths,
            labels,
        }
    }

    fn paint(
        &mut self,
        _id: Option<&gpui::GlobalElementId>,
        _inspector_id: Option<&gpui::InspectorElementId>,
        _bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        for quad in prepaint.quads.drain(..) {
            window.paint_quad(quad);
        }
        for (path, color) in prepaint.paths.drain(..) {
            window.paint_path(path, color);
        }
        for (origin, line, line_h) in prepaint.labels.drain(..) {
            let _ = line.paint(origin, px(line_h), TextAlign::Left, None, window, cx);
        }
    }
}

impl Render for WorkspaceView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Foco da palette recém-aberta (mesmo padrão do diálogo): o handle
        // nasce aqui, quando o cartão já está rastreado no próximo frame.
        if self.palette_focus_pending {
            self.palette_focus_pending = false;
            if self.palette_open && self.palette.focus.is_none() {
                self.palette.focus = Some(cx.focus_handle());
            }
            if self.palette_open {
                if let Some(handle) = self.palette.focus.clone() {
                    window.focus(&handle, cx);
                }
            }
        }
        // Foco do diálogo recém-aberto: entregue agora que o cartão existe
        // no próximo frame (track_focus), como o foco inicial do Welcome.
        if self.dialog_focus_pending {
            self.dialog_focus_pending = false;
            if self.dialog.is_some() && self.dialog_focus.is_none() {
                self.dialog_focus = Some(cx.focus_handle());
            }
            if let Some(handle) = self.dialog_focus.clone() {
                window.focus(&handle, cx);
            }
        }
        // Foco da tela de Settings recém-aberta: mesmo padrão (nasce no
        // render, quando o cartão já está rastreado).
        if self.settings_focus_pending {
            self.settings_focus_pending = false;
            if self.settings_open && self.settings_focus.is_none() {
                self.settings_focus = Some(cx.focus_handle());
            }
            if self.settings_open {
                if let Some(handle) = self.settings_focus.clone() {
                    window.focus(&handle, cx);
                }
            }
        }
        // Foco do modal de busca recém-aberto: mesmo padrão (nasce no
        // render, quando o cartão já está rastreado).
        if self.search_modal_focus_pending {
            self.search_modal_focus_pending = false;
            if self.search_modal_open && self.search_modal_focus.is_none() {
                self.search_modal_focus = Some(cx.focus_handle());
            }
            if self.search_modal_open {
                if let Some(handle) = self.search_modal_focus.clone() {
                    window.focus(&handle, cx);
                }
            }
        }
        // Foco do canvas do grafo recém-aberto (mesmo padrão): o handle
        // nasce aqui, quando o canvas já está rastreado.
        if self.graph_focus_pending {
            self.graph_focus_pending = false;
            if self.graph_open && self.graph_focus.is_none() {
                self.graph_focus = Some(cx.focus_handle());
            }
            if self.graph_open {
                if let Some(handle) = self.graph_focus.clone() {
                    window.focus(&handle, cx);
                }
            }
        }
        // Foco do assistente central recém-aberto (mesmo padrão).
        if self.assistant_focus_pending {
            self.assistant_focus_pending = false;
            if self.assistant_open && self.assistant_focus.is_none() {
                self.assistant_focus = Some(cx.focus_handle());
            }
            if self.assistant_open {
                if let Some(handle) = self.assistant_focus.clone() {
                    window.focus(&handle, cx);
                }
            }
        }
        if self.ctx_focus_pending {
            self.ctx_focus_pending = false;
            if self.ctx_menu.is_some() && self.ctx_focus.is_none() {
                self.ctx_focus = Some(cx.focus_handle());
            }
            if let Some(handle) = self.ctx_focus.clone() {
                window.focus(&handle, cx);
            }
        }
        // Foco do menu de opções do inspetor recém-aberto: mesmo padrão.
        if self.insp_menu_focus_pending {
            self.insp_menu_focus_pending = false;
            if self.insp_menu_open && self.insp_menu_focus.is_none() {
                self.insp_menu_focus = Some(cx.focus_handle());
            }
            if self.insp_menu_open {
                if let Some(handle) = self.insp_menu_focus.clone() {
                    window.focus(&handle, cx);
                }
            }
        }
        // Foco do modal da lixeira recém-aberto: mesmo padrão.
        if self.trash_focus_pending {
            self.trash_focus_pending = false;
            if self.trash_modal_open && self.trash_focus.is_none() {
                self.trash_focus = Some(cx.focus_handle());
            }
            if self.trash_modal_open {
                if let Some(handle) = self.trash_focus.clone() {
                    window.focus(&handle, cx);
                }
            }
        }
        self.poll_service(window, cx);
        self.prune_toasts();
        let theme = self.theme.clone();

        // Sidebar: arvore do vault filtrada pela busca interna (§2.3).
        let all_rows_len = {
            let mut r = Vec::new();
            flatten_tree(&self.tree, &self.collapsed, 0, &mut r);
            r.len()
        };
        let rows = self.filtered_tree_rows();
        let filtered_len = rows.len();
        self.tree_nav.clamp(filtered_len);
        let tree_selected = self.tree_nav.selected();
        let tree_keyboard_active = self
            .sidebar_focus
            .as_ref()
            .is_some_and(|h| h.is_focused(window));
        let active_rel = self.active_tab().map(|t| t.rel.clone());
        let mut tree_div = div()
            .id("nexus-tree-scroll")
            .flex_1()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .flex()
            .flex_col();
        for (row_idx, row) in rows.into_iter().enumerate() {
            let is_active = !row.is_dir && active_rel.as_deref() == Some(row.rel.as_str())
                || (tree_keyboard_active && row_idx == tree_selected);
            let rel_click = row.rel.clone();
            let rel_ctx = row.rel.clone();
            let rel_hover = row.rel.clone();
            let rel_dest = row.rel.clone();
            let rel_drop = row.rel.clone();
            let is_dir = row.is_dir;
            let name = row.name.clone();
            // DnD (§2.3): alvo válido sob o cursor ganha destaque (a máquina
            // já calculou a validade no hover; inválido nunca destaca).
            let drop_highlight = self.tree_drag.hover_valid_destination() == Some(row.rel.as_str());
            // A linha de origem fica apagada durante o arraste (o fantasma
            // que segue o cursor é a cópia visível do item).
            let is_drag_source = self.tree_drag.is_dragging()
                && self
                    .tree_drag
                    .source()
                    .is_some_and(|source| source.rel == row.rel);
            let marker = if row.is_dir {
                let icon = if self.collapsed.contains(&row.rel) {
                    Icon::ChevronRight
                } else {
                    Icon::ChevronDown
                };
                div()
                    .w(px(14.0))
                    .flex()
                    .justify_center()
                    .child(icon.element(12.0, theme.faint))
            } else {
                div().w(px(14.0))
            };
            let mut row_div = div()
                .h(px(24.0))
                .w_full()
                .flex()
                .items_center()
                .gap(px(4.0))
                .pr(px(4.0))
                .rounded(px(4.0))
                .border_1()
                .border_color(if drop_highlight {
                    theme.accent
                } else {
                    gpui::Rgba {
                        r: 0.0,
                        g: 0.0,
                        b: 0.0,
                        a: 0.0,
                    }
                    .into()
                })
                .bg(if is_active || drop_highlight {
                    theme.accent_soft
                } else {
                    theme.panel
                })
                .hover(|this| this.bg(theme.hover))
                .text_size(tsz(&theme, 13.0));
            if is_drag_source {
                row_div = row_div.text_color(theme.faint);
            }
            // Filete esquerdo de acento no item ativo (Fatia B); o
            // espaço existe sempre para o texto não pular de posição.
            row_div = row_div.child(
                div()
                    .w(px(3.0))
                    .h(px(16.0))
                    .ml(px(2.0))
                    .rounded(px(2.0))
                    .bg(if is_active { theme.accent } else { theme.panel }),
            );
            // DnD da árvore: o mouse-down só foca/seleciona (e limpa um
            // cancelamento anterior); ativar virou `on_click` para o arraste
            // do GPUI poder cancelar o clique ao passar do limiar. Carga,
            // fantasma, hover (máquina) e, nas pastas, can_drop/on_drop.
            let ghost_theme = theme.clone();
            let drag_payload = TreeDragPayload {
                rel: row.rel.clone(),
                name: name.clone(),
                is_dir,
            };
            let mut inner_div = div()
                .id(ElementId::Name(format!("tree-row-{row_idx}").into()))
                .flex_1()
                .h_full()
                .flex()
                .items_center()
                .gap(px(4.0))
                .pl(px(8.0 + row.depth as f32 * 14.0))
                .child(marker)
                // Ícone do tipo (inspetor v3): pasta para diretórios
                // (o chevron ao lado mostra aberta/fechada), nota para
                // arquivos — mesma geometria nas duas linhas, cores do
                // tema (pasta no acento, nota no tom apagado).
                .child(if row.is_dir {
                    Icon::Folder.element(14.0, theme.accent_text)
                } else {
                    Icon::File.element(13.0, theme.muted)
                })
                .child(div().child(name))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _ev, window, cx| {
                        this.tree_nav.select(row_idx);
                        this.tree_drag.reset_if_cancelled();
                        this.ensure_sidebar_focus(window, cx);
                        cx.notify();
                    }),
                )
                .on_click(cx.listener(move |this, _ev, window, cx| {
                    this.tree_nav.select(row_idx);
                    this.ensure_sidebar_focus(window, cx);
                    if is_dir {
                        this.toggle_dir(&rel_click, cx);
                    } else {
                        this.open_rel(&rel_click, window, cx);
                    }
                }))
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |this, ev: &MouseDownEvent, _window, cx| {
                        this.tree_nav.select(row_idx);
                        let anchor = (f32::from(ev.position.x), f32::from(ev.position.y));
                        this.open_ctx_menu(&rel_ctx, is_dir, anchor, cx);
                    }),
                )
                .on_drag(
                    drag_payload,
                    move |payload: &TreeDragPayload, _offset, _window, cx| {
                        let label = payload.name.clone();
                        let payload_is_dir = payload.is_dir;
                        let ghost_theme = ghost_theme.clone();
                        cx.new(|_| TreeDragGhost {
                            label,
                            is_dir: payload_is_dir,
                            theme: ghost_theme,
                        })
                    },
                )
                .on_drag_move(cx.listener(
                    move |this, ev: &DragMoveEvent<TreeDragPayload>, _window, cx| {
                        this.tree_drag.begin(ev.drag(cx).clone());
                        let pos = ev.event.position;
                        let bounds = ev.bounds;
                        let inside = pos.x >= bounds.origin.x
                            && pos.x < bounds.origin.x + bounds.size.width
                            && pos.y >= bounds.origin.y
                            && pos.y < bounds.origin.y + bounds.size.height;
                        if inside {
                            this.tree_drag.hover(DragTarget {
                                rel: rel_hover.clone(),
                                is_dir,
                            });
                        }
                        cx.notify();
                    },
                ));
            if is_dir {
                inner_div = inner_div
                    .can_drop(move |dragged: &dyn Any, _window, _cx| {
                        dragged
                            .downcast_ref::<TreeDragPayload>()
                            .map(|payload| {
                                drop_validity(payload, &DragTarget::folder(rel_dest.clone()))
                                    == DropValidity::Valid
                            })
                            .unwrap_or(false)
                    })
                    .on_drop(
                        cx.listener(move |this, payload: &TreeDragPayload, _window, cx| {
                            this.apply_tree_drop(payload, &rel_drop, true, cx);
                        }),
                    );
            }
            row_div = row_div.child(inner_div);
            if !is_dir {
                // Estrela da árvore (§2.4): favorita/desfavorita na hora.
                let is_fav = self.is_favorite_rel(&row.rel);
                let rel_star = row.rel.clone();
                let star = if is_fav { Icon::StarFilled } else { Icon::Star };
                let star_color = if is_fav { theme.warning } else { theme.faint };
                row_div = row_div.child(
                    div()
                        .size(px(22.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(4.0))
                        .cursor(CursorStyle::PointingHand)
                        .hover(|this| this.bg(theme.hover))
                        .child(star.element(13.0, star_color))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _ev, _window, cx| {
                                this.toggle_favorite_rel(&rel_star, cx);
                            }),
                        ),
                );
            }
            tree_div = tree_div.child(row_div);
        }
        // DnD (§2.3): faixa de destino da raiz ao fim da árvore (como no
        // egui, só aparece com um arraste em curso). Destino válido só
        // quando o item não está já na raiz (regra da máquina).
        if self.tree_drag.is_dragging() {
            let root_highlight = self.tree_drag.hover_valid_destination() == Some("");
            let strip = div()
                .id(ElementId::Name("tree-root-drop".into()))
                .h(px(28.0))
                .mx(px(6.0))
                .mb(px(4.0))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(6.0))
                .border_1()
                .border_color(if root_highlight {
                    theme.accent
                } else {
                    theme.border_soft
                })
                .bg(if root_highlight {
                    theme.accent_soft
                } else {
                    theme.panel
                })
                .text_size(tsz(&theme, 12.0))
                .text_color(if root_highlight {
                    theme.accent_text
                } else {
                    theme.muted
                })
                .child("Mover para a raiz do vault")
                .can_drop(|dragged: &dyn Any, _window, _cx| {
                    dragged
                        .downcast_ref::<TreeDragPayload>()
                        .map(|payload| {
                            drop_validity(payload, &DragTarget::root()) == DropValidity::Valid
                        })
                        .unwrap_or(false)
                })
                .on_drag_move(cx.listener(
                    |this, ev: &DragMoveEvent<TreeDragPayload>, _window, cx| {
                        this.tree_drag.begin(ev.drag(cx).clone());
                        let pos = ev.event.position;
                        let bounds = ev.bounds;
                        let inside = pos.x >= bounds.origin.x
                            && pos.x < bounds.origin.x + bounds.size.width
                            && pos.y >= bounds.origin.y
                            && pos.y < bounds.origin.y + bounds.size.height;
                        if inside {
                            this.tree_drag.hover(DragTarget::root());
                        }
                        cx.notify();
                    },
                ))
                .on_drop(cx.listener(|this, payload: &TreeDragPayload, _window, cx| {
                    this.apply_tree_drop(payload, "", true, cx);
                }));
            tree_div = tree_div.child(strip);
        }
        if filtered_len == 0 && all_rows_len == 0 {
            tree_div = tree_div.child(
                div()
                    .px(px(12.0))
                    .py(px(16.0))
                    .flex()
                    .flex_col()
                    .gap(px(4.0))
                    .child(
                        div()
                            .text_size(tsz(&theme, 13.0))
                            .text_color(theme.strong)
                            .child("Vazio"),
                    )
                    .child(
                        div()
                            .text_size(tsz(&theme, 12.0))
                            .text_color(theme.muted)
                            .child("Crie sua primeira nota para começar"),
                    )
                    .child(widgets::primary_button(
                        "sidebar-empty-new-note",
                        "Nova nota",
                        &theme,
                        cx.listener(Self::on_new_note_action),
                    )),
            );
        }
        if filtered_len == 0 && all_rows_len > 0 && self.favs_only {
            tree_div = tree_div.child(
                div()
                    .px(px(12.0))
                    .py(px(16.0))
                    .flex()
                    .flex_col()
                    .gap(px(4.0))
                    .child(
                        div()
                            .text_size(tsz(&theme, 13.0))
                            .text_color(theme.strong)
                            .child("Nenhuma nota favorita"),
                    )
                    .child(
                        div()
                            .text_size(tsz(&theme, 12.0))
                            .text_color(theme.muted)
                            .child("Favorite uma nota com a estrela — ou desligue “Só favoritos” nas opções (⋮)."),
                    ),
            );
        }

        let folders_count = {
            let mut dirs = Vec::new();
            collect_dir_rels(&self.tree, &mut dirs);
            dirs.len()
        };
        let mut sidebar = div()
            .id("nexus-gpui-sidebar")
            .relative()
            .w(px(260.0))
            .flex_shrink(0.0)
            .h_full()
            .flex()
            .flex_col()
            .bg(theme.panel)
            .border_r_1()
            .border_color(theme.border)
            .child({
                // Cabeçalho do inspetor v3 (protótipo aprovado): nome do
                // vault, Nova nota/Nova pasta, lixeira (modal) e o menu de
                // opções (⋮). O chip "Hoje" saiu daqui — a nota diária
                // segue na palette (Ctrl+Shift+D) e no painel Hoje.
                let action_chip = |id: &'static str,
                                   icon: Icon,
                                   label: &'static str,
                                   handler: fn(
                    &mut WorkspaceView,
                    &MouseDownEvent,
                    &mut Window,
                    &mut Context<WorkspaceView>,
                ),
                                   cx: &mut Context<Self>| {
                    div()
                        .id(id)
                        .flex_1()
                        .h(px(32.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .gap(px(5.0))
                        .rounded(px(8.0))
                        .border_1()
                        .border_color(theme.border_soft)
                        .cursor(CursorStyle::PointingHand)
                        .hover(|s| s.bg(theme.hover).text_color(theme.text))
                        .text_size(tsz(&theme, 12.0))
                        .text_color(theme.muted)
                        .child(icon.element(14.0, theme.muted))
                        .child(label)
                        .on_mouse_down(MouseButton::Left, cx.listener(handler))
                };
                let actions_row = div()
                    .mt(px(11.0))
                    .flex()
                    .items_center()
                    .gap(px(7.0))
                    .child(action_chip(
                        "sidebar-new-note",
                        Icon::Plus,
                        "Nova nota",
                        Self::on_new_note_action,
                        cx,
                    ))
                    .child(action_chip(
                        "sidebar-new-folder",
                        Icon::FolderPlus,
                        "Nova pasta",
                        Self::on_new_folder_action,
                        cx,
                    ))
                    .child(
                        div()
                            .id("inspector-trash-btn")
                            .size(px(32.0))
                            .flex_shrink(0.0)
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(8.0))
                            .border_1()
                            .border_color(theme.border_soft)
                            .cursor(CursorStyle::PointingHand)
                            .hover(|s| {
                                s.bg(theme.hover)
                                    .border_color(theme.danger)
                                    .text_color(theme.danger)
                            })
                            .child(Icon::Trash.element(15.0, theme.muted))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _ev, window, cx| {
                                    this.open_trash_modal(window, cx);
                                }),
                            ),
                    )
                    .child(
                        div()
                            .id("inspector-options-btn")
                            .size(px(32.0))
                            .flex_shrink(0.0)
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(8.0))
                            .border_1()
                            .border_color(theme.border_soft)
                            .bg(if self.insp_menu_open {
                                theme.accent_soft
                            } else {
                                theme.panel
                            })
                            .cursor(CursorStyle::PointingHand)
                            .hover(|s| s.bg(theme.hover))
                            .child(Icon::DotsVertical.element(15.0, theme.muted))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(Self::on_insp_menu_toggle),
                            ),
                    );
                div()
                    .px(px(14.0))
                    .pt(px(12.0))
                    .pb(px(11.0))
                    .border_b_1()
                    .border_color(theme.border_soft)
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .child(Icon::Files.element(13.0, theme.faint))
                            .child(
                                div()
                                    .text_size(tsz(&theme, 10.5))
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .text_color(theme.faint)
                                    .child("INSPETOR DE ARQUIVOS"),
                            ),
                    )
                    .child(
                        div()
                            .mt(px(4.0))
                            .text_size(tsz(&theme, 16.0))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(theme.strong)
                            .child(self.vault_name.clone()),
                    )
                    .child(actions_row)
            })
            .child(tree_div)
            .child(
                div()
                    .px(px(12.0))
                    .py(px(8.0))
                    .border_t_1()
                    .border_color(theme.border)
                    .flex()
                    .items_center()
                    .text_size(tsz(&theme, 11.0))
                    .text_color(theme.faint)
                    .child(format!(
                        "{} {} · {} {}",
                        self.notes_count,
                        if self.notes_count == 1 {
                            "nota"
                        } else {
                            "notas"
                        },
                        folders_count,
                        if folders_count == 1 {
                            "pasta"
                        } else {
                            "pastas"
                        },
                    ))
                    .child(div().flex_1())
                    .child("Armazenamento local"),
            );
        if self.insp_menu_open {
            // Último filho da sidebar: pinta sobre a árvore (irmãos
            // anteriores), com a âncora absoluta calculada no painel.
            sidebar = sidebar.child(self.insp_options_menu(cx));
        }
        sidebar = sidebar.on_key_down(cx.listener(Self::on_sidebar_key));
        if let Some(handle) = &self.sidebar_focus {
            let handle = handle.clone();
            sidebar = sidebar.track_focus(&handle);
        }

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
        // Voltar/avançar entre abas (§2.5): mesma dupla do egui, cinza
        // quando a ponta do histórico não tem para onde ir.
        let back_color = if self.history.can_back() {
            theme.muted
        } else {
            theme.faint
        };
        let fwd_color = if self.history.can_forward() {
            theme.muted
        } else {
            theme.faint
        };
        tabbar = tabbar
            .child(widgets::icon_button(
                "tab-history-back",
                Icon::ArrowLeft,
                14.0,
                back_color,
                &theme,
                cx.listener(|this, _ev, window, cx| this.go_history_back(window, cx)),
            ))
            .child(widgets::icon_button(
                "tab-history-forward",
                Icon::ArrowRight,
                14.0,
                fwd_color,
                &theme,
                cx.listener(|this, _ev, window, cx| this.go_history_forward(window, cx)),
            ))
            .child(div().w(px(4.0)));
        for (i, tab) in self.tabs.iter().enumerate() {
            // Com um destino central aberto, o destaque vai para a aba
            // do destino (logo abaixo); a da nota só perde o sublinhado,
            // nunca some — clicá-la volta ao editor.
            let is_active = self.active == Some(i) && !self.center_open();
            let dirty = tab.view.read(cx).is_dirty();
            let confirm = tab.confirm_close && dirty;
            let title = tab.title.clone();
            let mut chip = div()
                .relative()
                .h(px(28.0))
                .flex()
                .items_center()
                .gap(px(6.0))
                .px(px(10.0))
                .rounded(px(6.0))
                .bg(if is_active { theme.card } else { theme.panel })
                .border_1()
                .border_color(if is_active { theme.border } else { theme.panel })
                .text_size(tsz(&theme, 13.0));
            let activate_i = i;
            chip = chip.child(div().child(title).on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _ev, window, cx| this.activate_tab(activate_i, window, cx)),
            ));
            if dirty {
                chip = chip.child(
                    div()
                        .text_size(tsz(&theme, 10.0))
                        .text_color(theme.warning)
                        .child("●"),
                );
            }
            if confirm {
                chip = chip.child(
                    div()
                        .text_size(tsz(&theme, 11.0))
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
            // Aba ativa com sublinhado de acento (2px), como na ref. 1.
            if is_active {
                chip = chip.child(
                    div()
                        .absolute()
                        .bottom(px(1.0))
                        .left(px(8.0))
                        .right(px(8.0))
                        .h(px(2.0))
                        .rounded(px(1.0))
                        .bg(theme.accent),
                );
            }
            tabbar = tabbar.child(chip);
        }
        // Aba própria do destino central aberto (sidebar v2): grafo,
        // configurações ou assistente ao lado das abas de nota.
        let dest_tab: Option<(Icon, &'static str)> = if self.graph_open {
            Some((Icon::Graph, "Graph"))
        } else if self.settings_open {
            Some((Icon::Sliders, "Configurações"))
        } else if self.assistant_open {
            Some((Icon::Sparkles, "Assistente"))
        } else {
            None
        };
        if let Some((dest_icon, dest_label)) = dest_tab {
            let chip = div()
                .relative()
                .h(px(28.0))
                .flex()
                .items_center()
                .gap(px(6.0))
                .px(px(10.0))
                .rounded(px(6.0))
                .bg(theme.card)
                .border_1()
                .border_color(theme.border)
                .text_size(tsz(&theme, 13.0))
                .text_color(theme.strong)
                .cursor(CursorStyle::PointingHand)
                .child(dest_icon.element(13.0, theme.accent_text))
                .child(div().child(dest_label).on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _ev, window, cx| {
                        this.close_center_dests();
                        this.focus_active(window, cx);
                        cx.notify();
                    }),
                ))
                .child(
                    div()
                        .absolute()
                        .bottom(px(1.0))
                        .left(px(8.0))
                        .right(px(8.0))
                        .h(px(2.0))
                        .rounded(px(1.0))
                        .bg(theme.accent),
                );
            tabbar = tabbar.child(chip);
        }
        // Botão "+" de nova nota (§2.5): o mesmo diálogo Nova nota do egui.
        tabbar = tabbar.child(widgets::icon_button(
            "tab-new-note",
            Icon::Plus,
            14.0,
            theme.muted,
            &theme,
            cx.listener(|this, ev, window, cx| this.on_new_note_action(ev, window, cx)),
        ));
        tabbar = tabbar.child(div().flex_1());
        // Estrela da nota ativa: favorita/desfavorita (§3.6 persistido).
        if let Some(tab) = self.active_tab() {
            let rel = tab.rel.clone();
            let fav = self.is_favorite_rel(&rel);
            let star = if fav { Icon::StarFilled } else { Icon::Star };
            let star_color = if fav { theme.warning } else { theme.faint };
            tabbar = tabbar.child(widgets::icon_button(
                "tab-favorite-star",
                star,
                15.0,
                star_color,
                &theme,
                cx.listener(move |this, _ev, _window, cx| {
                    this.toggle_favorite_rel(&rel, cx);
                }),
            ));
        }
        tabbar = tabbar.child(
            div()
                .px(px(10.0))
                .py(px(4.0))
                .rounded(px(6.0))
                .border_1()
                .border_color(theme.border)
                .text_size(tsz(&theme, 12.0))
                .child(if self.panels.open {
                    "Fechar painéis"
                } else {
                    "Painéis"
                })
                .on_mouse_down(MouseButton::Left, cx.listener(Self::on_toggle_panels)),
        );
        // Edição|Leitura vive no breadcrumb (§2.2), não mais aqui.

        // Navbar superior única (aprovada no protótipo): 60px no topo de toda
        // a casca — grade de 3 zonas espelhando o protótipo: marca à esquerda,
        // busca central, perfil/vault à direita. Os botões antigos "Nota de
        // hoje"/"Buscar" saíram da barra (a nota diária continua pela paleta
        // e pelo painel Hoje; a busca é a própria barra central, única porta
        // de entrada, que abre o modal de busca). O restante do layout começa abaixo dela
        // (ver montagem da raiz: a navbar é irmã da linha sidebar+miolo).
        // Logo por tema, sem cor solta: escuro = bloco `accent` + "N" em
        // `on_accent`; claro = tile `accent_soft` sólido + "N" em
        // `accent_text` (já escurecido p/ AA sobre o tile no tema). O nome
        // lê `strong` em qualquer tema. Geometria idêntica nos dois temas.
        let (brand_tile, brand_glyph) = if theme.dark {
            (theme.accent, theme.on_accent)
        } else {
            (theme.accent_soft, theme.accent_text)
        };
        let brand_zone = div()
            .flex_1()
            .flex()
            .items_center()
            .gap(px(10.0))
            .child(
                div()
                    .size(px(32.0))
                    .rounded(px(8.0))
                    .bg(brand_tile)
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(tsz(&theme, 15.0))
                    .text_color(brand_glyph)
                    .font_weight(gpui::FontWeight::BOLD)
                    .child("N"),
            )
            .child(
                div()
                    .text_size(tsz(&theme, 16.0))
                    .text_color(theme.strong)
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child("Nexus"),
            );
        // Sem chips de atalho aqui: no GPUI, Ctrl+K já é paleta (sem foco no
        // editor) / link (com foco), então anunciá-lo na busca seria mentir.
        // Divergência declarada vs. protótipo web, onde Ctrl+K foca o campo.
        let search_zone = div().flex().items_center().child(
            div()
                .w(px(560.0))
                .h(px(38.0))
                .flex()
                .items_center()
                .gap(px(8.0))
                .px(px(14.0))
                .rounded(px(999.0))
                .bg(theme.card)
                .border_1()
                .border_color(theme.border)
                .cursor(CursorStyle::PointingHand)
                .child(Icon::Search.element(14.0, theme.muted))
                .child(
                    div()
                        .flex_1()
                        .text_size(tsz(&theme, 13.0))
                        .text_color(theme.faint)
                        .child("Pesquisar no vault…"),
                )
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _ev, window, cx| this.open_search_modal(window, cx)),
                ),
        );
        // Direita: a casca GPUI é local (sem login de usuário), então o
        // estado é sempre o offline do protótipo aprovado: ícone de vault +
        // "Vault Local". O nome real do vault continua no breadcrumb.
        let profile_zone = div()
            .flex_1()
            .flex()
            .items_center()
            .justify_end()
            .gap(px(10.0))
            .child(
                div()
                    .size(px(32.0))
                    .rounded(px(999.0))
                    .bg(theme.hover)
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(Icon::Home.element(16.0, theme.muted)),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .text_size(tsz(&theme, 13.0))
                            .text_color(theme.strong)
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child("Vault Local"),
                    )
                    .child(
                        div()
                            .text_size(tsz(&theme, 11.0))
                            .text_color(theme.muted)
                            .child("Offline · neste dispositivo"),
                    ),
            );
        let topbar = div()
            .h(px(60.0))
            .w_full()
            .flex()
            .items_center()
            .gap(px(16.0))
            .px(px(16.0))
            .bg(theme.panel)
            .border_b_1()
            .border_color(theme.border_soft)
            .child(brand_zone)
            .child(search_zone)
            .child(profile_zone);

        // Breadcrumb (§2.2): trilha vault › pastas › nota + Edição|Leitura.
        let read_active = self.active_is_read(cx);
        let crumb_list =
            breadcrumb_parts(&self.vault_name, active_rel.as_deref(), &self.selected_dir);
        let mut breadcrumb = div()
            .h(px(34.0))
            .w_full()
            .flex()
            .items_center()
            .gap(px(6.0))
            .px(px(12.0))
            .bg(theme.bg)
            .border_b_1()
            .border_color(theme.border_soft);
        for (i, crumb) in crumb_list.iter().enumerate() {
            if i > 0 {
                breadcrumb = breadcrumb.child(
                    div()
                        .text_size(tsz(&theme, 12.0))
                        .text_color(theme.faint)
                        .child("›"),
                );
            }
            let label = crumb.label.clone();
            let item = match &crumb.target {
                CrumbTarget::Root => div()
                    .text_size(tsz(&theme, 12.0))
                    .text_color(theme.muted)
                    .cursor(CursorStyle::PointingHand)
                    .hover(|this| this.text_color(theme.accent_text))
                    .child(label)
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _ev, _window, cx| this.expand_all(cx)),
                    ),
                CrumbTarget::Dir(dir) => {
                    let dir = dir.clone();
                    div()
                        .text_size(tsz(&theme, 12.0))
                        .text_color(theme.muted)
                        .cursor(CursorStyle::PointingHand)
                        .hover(|this| this.text_color(theme.accent_text))
                        .child(label)
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _ev, _window, cx| this.expand_to_dir(&dir, cx)),
                        )
                }
                CrumbTarget::Current => div()
                    .text_size(tsz(&theme, 12.0))
                    .text_color(theme.strong)
                    .child(label),
            };
            breadcrumb = breadcrumb.child(item);
        }
        let seg = |active: bool, label: &'static str, read: bool, cx: &mut Context<Self>| {
            div()
                .px(px(10.0))
                .py(px(3.0))
                .rounded(px(5.0))
                .bg(if active {
                    theme.accent_soft
                } else {
                    theme.panel
                })
                .text_size(tsz(&theme, 12.0))
                .text_color(if active {
                    theme.accent_text
                } else {
                    theme.faint
                })
                .cursor(CursorStyle::PointingHand)
                .child(label)
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _ev, _window, cx| this.set_active_read(read, cx)),
                )
        };
        breadcrumb = breadcrumb.child(div().flex_1());
        // Edição|Leitura é da nota: com destino central aberto o
        // breadcrumb não oferece modo de leitura (a nota não está lá).
        if !self.center_open() {
            breadcrumb = breadcrumb
                .child(seg(!read_active, "Edição", false, cx))
                .child(seg(read_active, "Leitura", true, cx));
        }

        // A navbar mora na raiz (linha própria, largura total); o miolo
        // (main_col) começa nas abas, já abaixo dela.
        let mut main_col = div()
            .flex_1()
            .h_full()
            .flex()
            .flex_col()
            .child(tabbar)
            .child(breadcrumb);
        if self.settings_open {
            // Configurações como página central (sidebar v2): mesmos
            // campos do antigo modal, sem backdrop sobre o editor.
            main_col = main_col.child(self.settings_page(window, cx));
        } else if self.assistant_open {
            main_col = main_col.child(self.assistant_view(window, cx));
        } else if self.graph_open {
            // O grafo abre no lugar do editor (§2.7): as abas ficam como
            // estão (não renderizam, não fecham) e voltam intactas.
            main_col = main_col.child(self.graph_view(window, cx));
        } else if let Some(tab) = self.active_tab() {
            let view = tab.view.clone();
            // Banners da sessão (§3.5, fatia 15) entre o breadcrumb e o
            // editor, só da aba ativa e só quando há o que perguntar.
            if let Some(banners) = self.session_banners(cx) {
                main_col = main_col.child(banners);
            }
            main_col = main_col.child(div().flex_1().w_full().relative().child(view));
        } else {
            main_col = main_col.child(
                div()
                    .flex_1()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_color(theme.faint)
                    .text_size(tsz(&theme, 13.0))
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
        let word_label = self
            .active_tab()
            .map(|tab| format!("{} palavras", tab.view.read(cx).word_count()));
        let index_label = if self.panels.is_building() {
            "Índice: construindo…"
        } else {
            "Índice: pronto"
        };
        let mut statusbar = div()
            .h(px(26.0))
            .w_full()
            .flex()
            .items_center()
            .gap(px(12.0))
            .px(px(12.0))
            .bg(theme.panel)
            .border_t_1()
            .border_color(theme.border)
            .text_size(tsz(&theme, 12.0))
            .child(div().child(state_title))
            .child(div().text_color(state_color).child(state_label));
        if let Some(words) = word_label {
            statusbar = statusbar.child(div().text_color(theme.muted).child(words));
        }
        statusbar = statusbar
            .child(
                div()
                    .text_color(theme.muted)
                    .child(format!("{} notas", self.notes_count)),
            )
            .child(div().text_color(theme.muted).child(index_label))
            .child(div().flex_1())
            .child(
                div()
                    .text_color(theme.faint)
                    .child("Ctrl+E ler/editar · Ctrl+S salvar"),
            );

        let center_col = div()
            .flex_1()
            .h_full()
            .flex()
            .flex_col()
            .child(main_col)
            .child(statusbar);
        // Raiz em coluna: navbar única no topo (60px, largura total, acima
        // até da barra lateral); abaixo dela, a linha sidebar + miolo +
        // painel direito + rail, como antes.
        let mut inner = div().flex_1().w_full().flex().flex_row();
        if self.left_open {
            inner = inner.child(sidebar);
        }
        inner = inner.child(center_col);
        // Painel direito depois do editor (§2.4/§2.9); o rail (§2.2) fecha
        // a extrema direita, como o `far_rail` do egui.
        if self.demo_widgets {
            inner = inner.child(self.demo_panel(window, cx));
        } else if self.panels.open {
            inner = inner.child(self.right_panel(window, cx));
        }
        inner = inner.child(self.rail(window, cx));
        let root = div()
            .id("nexus-gpui-workspace")
            .flex()
            .flex_col()
            .size_full()
            .bg(theme.bg)
            .text_color(theme.text)
            .font_family(FONT_SANS)
            .key_context(PALETTE_SHELL_CONTEXT)
            .on_action(cx.listener(Self::on_history_back))
            .on_action(cx.listener(Self::on_history_forward))
            .on_action(cx.listener(Self::on_open_palette))
            .on_action(cx.listener(Self::on_toggle_graph_action))
            .on_action(cx.listener(Self::on_open_settings))
            .child(topbar)
            .child(inner);

        // Toasts (§2.2): pilha sobre o canto inferior direito; clique fecha.
        // Pilha vazia não desenha nada; o retorno é sempre o mesmo tipo.
        {
            let mut stack = div()
                .absolute()
                .right(px(12.0))
                .bottom(px(40.0))
                .flex()
                .flex_col()
                .gap(px(6.0));
            for (i, toast) in self.toasts.iter().enumerate() {
                let (icon, color) = match toast.kind {
                    ToastKind::Success => (Icon::Check, theme.positive),
                    ToastKind::Error => (Icon::Close, theme.danger),
                    ToastKind::Warning => (Icon::Warning, theme.warning),
                    ToastKind::Info => (Icon::Info, theme.info),
                };
                let mut card = div()
                    .w(px(300.0))
                    .flex()
                    .gap(px(8.0))
                    .px(px(12.0))
                    .py(px(9.0))
                    .rounded(px(8.0))
                    .bg(theme.card)
                    .border_1()
                    .border_color(color)
                    .cursor(CursorStyle::PointingHand)
                    .child(icon.element(15.0, color))
                    .child(
                        div().flex().flex_col().child(
                            div()
                                .text_size(tsz(&theme, 12.0))
                                .text_color(theme.text)
                                .child(toast.text.clone()),
                        ),
                    )
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _ev, _window, cx| {
                            if i < this.toasts.len() {
                                this.toasts.remove(i);
                            }
                            cx.notify();
                        }),
                    );
                if let Some(detail) = &toast.detail {
                    card = card.child(
                        div()
                            .text_size(tsz(&theme, 11.0))
                            .text_color(theme.muted)
                            .child(detail.clone()),
                    );
                }
                stack = stack.child(card);
            }
            // Overlays/toasts são filhos DESTA divisória (irmãos da raiz,
            // que já pinta `theme.text`): sem a cor aqui, o texto digitado
            // neles (query da palette, campo do diálogo, título do toast)
            // caía no preto padrão do GPUI no tema escuro.
            let mut wrapper = div()
                .relative()
                .size_full()
                .text_color(theme.text)
                .on_mouse_down(MouseButton::Left, cx.listener(Self::on_insp_outside_click))
                .child(root)
                .child(stack);
            if let Some(overlay) = self.dialog_overlay(cx) {
                wrapper = wrapper.child(overlay);
            }
            if let Some(menu_overlay) = self.ctx_menu_overlay(window, cx) {
                wrapper = wrapper.child(menu_overlay);
            }
            if let Some(palette) = self.palette_overlay(window, cx) {
                wrapper = wrapper.child(palette);
            }
            if let Some(search) = self.search_modal_overlay(window, cx) {
                wrapper = wrapper.child(search);
            }
            if let Some(trash) = self.trash_modal_overlay(window, cx) {
                wrapper = wrapper.child(trash);
            }
            wrapper
        }
    }
}

/// Edição de campo de texto simples do Welcome (caminho/nome): setas,
/// Home/End, Backspace/Delete e caracteres sem modificador. Sem IME aqui —
/// o campo do editor (com IME) é o do `EditorView`.
pub(crate) fn apply_text_key(text: &mut String, cursor: &mut usize, ev: &KeyDownEvent) {
    let cur = (*cursor).min(text.len());
    match ev.keystroke.key.as_ref() {
        "backspace" => {
            if cur > 0 {
                let prev = text[..cur]
                    .char_indices()
                    .next_back()
                    .map(|(i, _)| i)
                    .unwrap_or(0);
                text.replace_range(prev..cur, "");
                *cursor = prev;
            }
        }
        "delete" => {
            if cur < text.len() {
                let next = text[cur..]
                    .char_indices()
                    .nth(1)
                    .map(|(i, _)| cur + i)
                    .unwrap_or(text.len());
                text.replace_range(cur..next, "");
            }
        }
        "left" => {
            *cursor = text[..cur]
                .char_indices()
                .next_back()
                .map(|(i, _)| i)
                .unwrap_or(0);
        }
        "right" => {
            *cursor = text[cur..]
                .char_indices()
                .nth(1)
                .map(|(i, _)| cur + i)
                .unwrap_or(text.len());
        }
        "home" => *cursor = 0,
        "end" => *cursor = text.len(),
        _ => {
            let ks = &ev.keystroke;
            if ks.modifiers.control || ks.modifiers.alt || ks.modifiers.platform {
                return;
            }
            if let Some(chars) = &ks.key_char {
                let mut pos = cur;
                for c in chars.chars() {
                    if c.is_control() {
                        continue;
                    }
                    text.insert(pos, c);
                    pos += c.len_utf8();
                    *cursor = pos;
                }
            }
        }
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
    /// Nome do vault a criar (segundo campo do Welcome, §2.1).
    create_text: String,
    create_cursor: usize,
    create_focus: FocusHandle,
    /// Qual campo recebe o teclado: false = caminho, true = nome.
    create_field_focused: bool,
    /// Vaults recentes do perfil (§3.6 `recent_vaults`), sem vault aberto.
    recents: Vec<String>,
    welcome_error: String,
    pending_rel: Option<String>,
    initial_read: bool,
    /// Abrir a nota diária logo após entrar pelo botão "hoje" de um recente.
    pending_daily: bool,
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
            create_text: String::new(),
            create_cursor: 0,
            create_focus: cx.focus_handle(),
            create_field_focused: false,
            recents: load_settings().recent_vaults,
            welcome_error: String::new(),
            pending_rel,
            initial_read,
            pending_daily: false,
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
        let daily = self.pending_daily;
        self.pending_daily = false;
        if let ScreenKind::Workspace(ws) = &self.screen {
            let ws = ws.clone();
            // Fechar a janela drena os saves pendentes antes (fatia 15);
            // o retorno `true` deixa o fechamento seguir depois do flush.
            let ws_for_close = ws.clone();
            window.on_window_should_close(cx, move |_window, app| {
                ws_for_close.update(app, |view, cx| {
                    view.flush_all_saves(cx);
                });
                true
            });
            ws.update(cx, |ws, cx| {
                ws.ensure_demo_focus(cx);
                ws.ensure_panel_focus(cx);
                if let Some(rel) = &pending {
                    ws.open_rel(rel, window, cx);
                    if read {
                        ws.set_active_read(true, cx);
                    }
                } else if let Some(rel) = ws.restore_last_note().map(|s| s.to_string()) {
                    // Restaurar workspace (§3.6): última nota e modo leitura
                    // salvos, quando a entrada foi pasta/vault (não arquivo).
                    ws.open_rel(&rel, window, cx);
                    if ws.restore_read_mode() {
                        ws.set_active_read(true, cx);
                    }
                }
                if daily {
                    ws.open_daily_note(window, cx);
                }
                // Sessão §3.5 (fatia 15): relógio de autosave/journal e a
                // semente dev dos banners, já com a aba inicial aberta.
                ws.start_session_tick(window, cx);
                if let Some(kind) = ws.session_demo {
                    ws.seed_session_demo(kind, cx);
                }
                // Modo dev (--demo-widgets): o painel nasce focado para a
                // captura mostrar o anel; fora dele, foco é do editor.
                ws.focus_demo_panel_if_enabled(window, cx);
                ws.focus_panel_if_enabled(window, cx);
                // Destino central dev (--graph*/--assistant/--settings):
                // por último, depois da aba inicial — abrir nota fecha
                // os destinos centrais (ver `open_rel`).
                ws.apply_initial_center();
            });
        }
    }

    /// Comando "Voltar à tela inicial" da palette (§2.8): quem troca a
    /// tela é o RootView (o workspace só pede, via ação que borbulha
    /// da palette até aqui). O tema corrente acompanha (Alternar tema
    /// da palette pode tê-lo trocado) e os recentes recarregam.
    /// Ctrl+Q (fatia 15): drena os saves pendentes do workspace antes de
    /// sair — o handler antigo vivia no `App` sem acesso à vista (e o
    /// `quit()` do App não passa pelo `on_window_should_close`). Na tela
    /// inicial não há o que drenar.
    fn on_quit_action(
        &mut self,
        _: &crate::QuitBinding,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let ScreenKind::Workspace(ws) = &self.screen {
            let ws = ws.clone();
            ws.update(cx, |ws, cx| {
                ws.flush_all_saves(cx);
            });
        }
        cx.quit();
    }

    fn on_go_home_action(&mut self, _: &GoHomeAction, window: &mut Window, cx: &mut Context<Self>) {
        if let ScreenKind::Workspace(workspace) = &self.screen {
            self.theme = workspace.read(cx).theme.clone();
        }
        self.screen = ScreenKind::Welcome;
        self.recents = load_settings().recent_vaults;
        let welcome_focus = self.welcome_focus.clone();
        window.focus(&welcome_focus, cx);
        cx.notify();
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
        self.pending_daily = false;
        let path = expand_home(&raw);
        self.open_vault_path(path, window, cx);
    }

    /// Cria vault novo (§3.3) na pasta do campo de caminho, com o nome do
    /// segundo campo, e já abre a pasta criada.
    fn on_create_vault(
        &mut self,
        _ev: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let raw_parent = self.welcome_text.trim().to_string();
        if raw_parent.is_empty() {
            self.welcome_error = "digite a pasta onde o vault será criado".to_string();
            cx.notify();
            return;
        }
        let parent = expand_home(&raw_parent);
        match create_vault_at(&parent, &self.create_text) {
            Ok(folder) => {
                self.pending_daily = false;
                self.open_vault_path(folder, window, cx);
            }
            Err(e) => {
                self.welcome_error = e;
                cx.notify();
            }
        }
    }

    fn on_open_demo(&mut self, _ev: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.pending_daily = false;
        let file = demo_vault_dir().join("demonstracao.md");
        self.open_vault_path(file, window, cx);
    }

    /// Esquece um vault recente (§3.6): lista local + `settings.json` do
    /// perfil (mesmo arquivo/escrita atômica do serviço e do egui).
    fn on_forget_recent(&mut self, root: &Path, cx: &mut Context<Self>) {
        self.recents = forget_recent_path(&self.recents, root);
        let mut settings = load_settings();
        settings.recent_vaults = self.recents.clone();
        let key = root.to_string_lossy().to_string();
        if settings.last_vault.as_deref() == Some(key.as_str()) {
            settings.last_vault = None;
        }
        if let Err(err) = settings.save() {
            eprintln!("nexus-gpui: falha ao esquecer vault recente: {err:?}");
        }
        cx.notify();
    }

    fn on_focus_welcome(
        &mut self,
        _ev: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.create_field_focused = false;
        let fh = self.welcome_focus.clone();
        window.focus(&fh, cx);
    }

    fn on_focus_create_name(
        &mut self,
        _ev: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.create_field_focused = true;
        let fh = self.create_focus.clone();
        window.focus(&fh, cx);
    }

    fn on_welcome_key(&mut self, ev: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        if !self.is_welcome() {
            return;
        }
        if self.create_field_focused {
            apply_text_key(&mut self.create_text, &mut self.create_cursor, ev);
        } else {
            apply_text_key(&mut self.welcome_text, &mut self.welcome_cursor, ev);
        }
        cx.notify();
    }
}

impl Render for RootView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        match &self.screen {
            ScreenKind::Workspace(ws) => {
                let ws = ws.clone();
                div()
                    .size_full()
                    .on_action(cx.listener(Self::on_go_home_action))
                    .on_action(cx.listener(Self::on_quit_action))
                    .child(div().size_full().child(ws))
            }
            ScreenKind::Welcome => {
                let theme = self.theme.clone();
                let cursor = self.welcome_cursor.min(self.welcome_text.len());
                let display = format!(
                    "{}▍{}",
                    &self.welcome_text[..cursor],
                    &self.welcome_text[cursor..]
                );
                let create_cursor = self.create_cursor.min(self.create_text.len());
                let create_display = format!(
                    "{}▍{}",
                    &self.create_text[..create_cursor],
                    &self.create_text[create_cursor..]
                );
                let mut column = div()
                    .w(px(520.0))
                    .flex()
                    .flex_col()
                    .gap(px(14.0))
                    .child(
                        div()
                            .text_size(tsz(&theme, 30.0))
                            .text_color(theme.accent_text)
                            .child("NEXUS"),
                    )
                    .child(
                        div()
                            .text_size(tsz(&theme, 13.0))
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
                            .text_size(tsz(&theme, 14.0))
                            .child(display)
                            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_focus_welcome)),
                    )
                    .child(
                        div()
                            .id("welcome-create-name")
                            .h(px(38.0))
                            .w_full()
                            .flex()
                            .items_center()
                            .px(px(12.0))
                            .rounded(px(8.0))
                            .bg(theme.panel)
                            .border_1()
                            .border_color(theme.border)
                            .text_size(tsz(&theme, 14.0))
                            .track_focus(&self.create_focus)
                            .child(
                                if self.create_text.is_empty() && !self.create_field_focused {
                                    div()
                                        .text_color(theme.faint)
                                        .child("nome do novo vault (para Criar vault)")
                                } else {
                                    div().child(create_display)
                                },
                            )
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(Self::on_focus_create_name),
                            ),
                    );
                if !self.welcome_error.is_empty() {
                    let err = self.welcome_error.clone();
                    column = column.child(
                        div()
                            .text_size(tsz(&theme, 12.0))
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
                                    .text_size(tsz(&theme, 13.0))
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
                                    .bg(theme.accent)
                                    .text_color(theme.on_accent)
                                    .text_size(tsz(&theme, 13.0))
                                    .cursor(CursorStyle::PointingHand)
                                    .child("Criar vault")
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(Self::on_create_vault),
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
                                    .text_size(tsz(&theme, 13.0))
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
                            .text_size(tsz(&theme, 12.0))
                            .text_color(theme.faint)
                            .child("ou inicie pelo terminal: nexus-gpui <caminho-do-vault>"),
                    );

                // Recentes do perfil (§3.6): clique abre, "hoje" abre na
                // nota diária, "esquecer" remove do perfil.
                if !self.recents.is_empty() {
                    let mut section = div().flex().flex_col().gap(px(4.0)).child(
                        div()
                            .text_size(tsz(&theme, 12.0))
                            .text_color(theme.faint)
                            .child("Recentes"),
                    );
                    for recent in self.recents.clone() {
                        let root = PathBuf::from(&recent);
                        let label = root
                            .file_name()
                            .map(|s| s.to_string_lossy().into_owned())
                            .unwrap_or_else(|| recent.clone());
                        let sub = shorten_middle(&recent, 56);
                        let open_path = root.clone();
                        let daily_path = root.clone();
                        let forget_path = root.clone();
                        section = section.child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(8.0))
                                .px(px(10.0))
                                .py(px(7.0))
                                .rounded(px(8.0))
                                .bg(theme.panel)
                                .border_1()
                                .border_color(theme.border)
                                .child(
                                    div()
                                        .flex_1()
                                        .cursor(CursorStyle::PointingHand)
                                        .child(div().text_size(tsz(&theme, 13.0)).child(label))
                                        .child(
                                            div()
                                                .text_size(tsz(&theme, 11.0))
                                                .text_color(theme.faint)
                                                .child(sub),
                                        )
                                        .on_mouse_down(
                                            MouseButton::Left,
                                            cx.listener(move |this, _ev, window, cx| {
                                                this.pending_daily = false;
                                                this.open_vault_path(open_path.clone(), window, cx);
                                            }),
                                        ),
                                )
                                .child(
                                    div()
                                        .text_size(tsz(&theme, 11.0))
                                        .text_color(theme.accent_text)
                                        .cursor(CursorStyle::PointingHand)
                                        .child("hoje")
                                        .on_mouse_down(
                                            MouseButton::Left,
                                            cx.listener(move |this, _ev, window, cx| {
                                                this.pending_daily = true;
                                                this.open_vault_path(
                                                    daily_path.clone(),
                                                    window,
                                                    cx,
                                                );
                                            }),
                                        ),
                                )
                                .child(
                                    div()
                                        .text_size(tsz(&theme, 11.0))
                                        .text_color(theme.faint)
                                        .cursor(CursorStyle::PointingHand)
                                        .child("esquecer")
                                        .on_mouse_down(
                                            MouseButton::Left,
                                            cx.listener(move |this, _ev, _window, cx| {
                                                this.on_forget_recent(&forget_path, cx);
                                            }),
                                        ),
                                ),
                        );
                    }
                    column = column.child(section);
                }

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
                        .on_action(cx.listener(Self::on_quit_action))
                        .child(column),
                )
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::palette::PaletteCommand;
    use std::sync::atomic::{AtomicU32, Ordering};

    fn temp_parent(tag: &str) -> PathBuf {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let n = NEXT.fetch_add(1, Ordering::SeqCst);
        let dir =
            std::env::temp_dir().join(format!("nexus-gpui-shell-{tag}-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn dir_node(rel: &str, children: Vec<TreeNode>) -> TreeNode {
        TreeNode {
            name: rel.rsplit('/').next().unwrap_or(rel).to_string(),
            rel: rel.to_string(),
            is_dir: true,
            children,
        }
    }

    fn file_node(rel: &str) -> TreeNode {
        TreeNode {
            name: rel.rsplit('/').next().unwrap_or(rel).to_string(),
            rel: rel.to_string(),
            is_dir: false,
            children: Vec::new(),
        }
    }

    #[test]
    fn create_vault_at_seeds_and_numbers_collisions() {
        let parent = temp_parent("create");
        let created = create_vault_at(&parent, "Meu Vault").unwrap();
        assert_eq!(created, parent.join("Meu Vault"));
        assert!(created.join("Bem-vindo ao NEXUS.md").is_file());
        let vault = Vault::open(created.clone()).unwrap();
        assert!(!vault.notes.is_empty());
        // Colisão numera como o serviço (§3.3), sem sobrescrever.
        let second = create_vault_at(&parent, "Meu Vault").unwrap();
        assert_eq!(second, parent.join("Meu Vault 1"));
        assert!(created.join("Bem-vindo ao NEXUS.md").is_file());
    }

    #[test]
    fn create_vault_at_rejects_bad_name_and_missing_parent() {
        let parent = temp_parent("create-bad");
        assert!(create_vault_at(&parent, "").is_err());
        assert!(create_vault_at(&parent, "   ").is_err());
        assert!(create_vault_at(&parent, "a/b").is_err());
        assert!(create_vault_at(&parent, "..").is_err());
        let missing = parent.join("nao-existe");
        assert!(create_vault_at(&missing, "Vault").is_err());
        // Nada foi criado dentro do pai válido.
        assert_eq!(std::fs::read_dir(&parent).unwrap().count(), 0);
    }

    #[test]
    fn forget_recent_path_removes_only_the_exact_root() {
        let recents = vec![
            "/home/u/vault-a".to_string(),
            "/home/u/vault-a/sub".to_string(),
            "/home/u/vault-b".to_string(),
        ];
        let kept = forget_recent_path(&recents, Path::new("/home/u/vault-a"));
        assert_eq!(
            kept,
            vec![
                "/home/u/vault-a/sub".to_string(),
                "/home/u/vault-b".to_string()
            ]
        );
        // Root ausente: lista intacta.
        assert_eq!(
            forget_recent_path(&recents, Path::new("/elsewhere")),
            recents
        );
    }

    #[test]
    fn breadcrumb_parts_builds_vault_dirs_and_current_note() {
        // Sem aba nem pasta: só a raiz.
        let crumbs = breadcrumb_parts("Meu Vault", None, "");
        assert_eq!(crumbs.len(), 1);
        assert_eq!(crumbs[0].label, "Meu Vault");
        assert_eq!(crumbs[0].target, CrumbTarget::Root);

        // Nota aberta: título sem extensão no fim, pastas clicáveis.
        let crumbs = breadcrumb_parts("Meu Vault", Some("pasta/sub/nota.md"), "");
        let labels: Vec<&str> = crumbs.iter().map(|c| c.label.as_str()).collect();
        assert_eq!(labels, vec!["Meu Vault", "pasta", "sub", "nota"]);
        assert_eq!(crumbs[1].target, CrumbTarget::Dir("pasta".to_string()));
        assert_eq!(crumbs[2].target, CrumbTarget::Dir("pasta/sub".to_string()));
        assert_eq!(crumbs[3].target, CrumbTarget::Current);

        // Sem aba: usa a pasta selecionada como atual.
        let crumbs = breadcrumb_parts("Meu Vault", None, "pasta/sub");
        assert_eq!(crumbs.len(), 3);
        assert_eq!(crumbs[2].target, CrumbTarget::Current);
    }

    #[test]
    fn workspace_state_round_trips_through_collapsed_helpers() {
        let tree = vec![
            dir_node(
                "topo",
                vec![dir_node(
                    "topo/meio",
                    vec![dir_node(
                        "topo/meio/fundo",
                        vec![file_node("topo/meio/fundo/n.md")],
                    )],
                )],
            ),
            file_node("raiz.md"),
        ];
        // Nada salvo: topo sempre aberto (regra do egui), resto colapsa.
        let collapsed = collapsed_from_workspace(&tree, &[]);
        assert!(!collapsed.contains("topo"));
        assert!(collapsed.contains("topo/meio"));
        assert!(collapsed.contains("topo/meio/fundo"));

        // Expandido salvo reabre o miolo; salvar devolve só os abertos.
        let collapsed = collapsed_from_workspace(&tree, &["topo/meio".to_string()]);
        assert!(!collapsed.contains("topo/meio"));
        assert!(collapsed.contains("topo/meio/fundo"));
        let saved = expanded_for_save(&tree, &collapsed);
        assert_eq!(saved, vec!["topo".to_string(), "topo/meio".to_string()]);

        let state = build_workspace_state(
            Some("raiz.md".to_string()),
            saved,
            vec!["raiz.md".to_string()],
            vec![],
            "search",
            true,
            false,
            true,
        );
        assert_eq!(state.last_note.as_deref(), Some("raiz.md"));
        assert_eq!(state.sidebar, "search");
        assert!(!state.right_open && state.read_mode);
    }

    #[test]
    fn retarget_rels_covers_exact_prefix_and_lookalikes() {
        let rels = vec![
            "pasta".to_string(),
            "pasta/nota.md".to_string(),
            "pasta/sub/outra.md".to_string(),
            "pasta2/nota.md".to_string(),
            "outra.md".to_string(),
        ];
        let out = retarget_rels(&rels, "pasta", "movida");
        assert_eq!(
            out,
            vec![
                "movida".to_string(),
                "movida/nota.md".to_string(),
                "movida/sub/outra.md".to_string(),
                "pasta2/nota.md".to_string(),
                "outra.md".to_string(),
            ]
        );
    }

    #[test]
    fn tab_history_back_forward_truncates_future_and_skips_repeats() {
        // Espelho do push_history/go_back/go_forward do egui.
        let mut h = TabHistory::default();
        assert!(!h.can_back() && !h.can_forward());
        h.push("a.md");
        h.push("b.md");
        h.push("b.md"); // repetição seguida: ignorada
        h.push("c.md");
        assert_eq!(h.entries, vec!["a.md", "b.md", "c.md"]);
        assert_eq!(h.back().as_deref(), Some("b.md"));
        assert_eq!(h.back().as_deref(), Some("a.md"));
        assert_eq!(h.back(), None);
        assert!(!h.can_back() && h.can_forward());
        assert_eq!(h.forward().as_deref(), Some("b.md"));
        // Abrir algo novo no meio trunca o futuro (c.md sai).
        h.push("d.md");
        assert_eq!(h.entries, vec!["a.md", "b.md", "d.md"]);
        assert!(!h.can_forward());
        // Reabrir a aba do topo pelo voltar não duplica (guarda do egui que
        // torna o ramo "aba fechada reabre" um no-op no histórico).
        assert_eq!(h.back().as_deref(), Some("b.md"));
        h.push("b.md");
        assert_eq!(h.entries, vec!["a.md", "b.md", "d.md"]);
        assert!(h.can_forward(), "futuro preservado após o no-op");
    }

    #[test]
    fn tab_history_caps_at_80_like_the_egui() {
        let mut h = TabHistory::default();
        for i in 0..90 {
            h.push(&format!("n{i}.md"));
        }
        assert_eq!(h.entries.len(), 80);
        assert_eq!(h.entries.first().unwrap(), "n10.md");
        assert_eq!(h.entries.last().unwrap(), "n89.md");
        assert!(h.can_back());
    }

    #[test]
    fn tab_history_retarget_and_remove_under_follow_vault_changes() {
        let mut h = TabHistory::default();
        for rel in ["pasta/a.md", "pasta/sub/b.md", "pasta2/c.md", "raiz.md"] {
            h.push(rel);
        }
        h.retarget("pasta", "movida");
        assert_eq!(
            h.entries,
            vec!["movida/a.md", "movida/sub/b.md", "pasta2/c.md", "raiz.md"]
        );
        // Lixeira da raiz: a entrada do meio some e o cursor fica válido.
        h.back(); // movida/sub/b.md
        h.remove_under("movida/sub/b.md");
        assert_eq!(h.entries, vec!["movida/a.md", "pasta2/c.md", "raiz.md"]);
        assert_eq!(
            h.entries[h.pos], "pasta2/c.md",
            "cursor cai no vizinho seguinte válido"
        );
        h.remove_under("movida");
        assert_eq!(h.entries, vec!["pasta2/c.md", "raiz.md"]);
        assert!(h.entries.iter().all(|e| !e.starts_with("movida")));
    }

    #[test]
    fn removal_plan_closes_removed_tree_and_keeps_a_valid_active() {
        let rels = vec![
            "a.md".to_string(),
            "pasta/b.md".to_string(),
            "pasta/sub/c.md".to_string(),
            "d.md".to_string(),
        ];
        // Lixeira da pasta: descendentes fecham junto.
        let (survivors, active) = removal_plan(&rels, Some(3), "pasta");
        assert_eq!(survivors, vec!["a.md".to_string(), "d.md".to_string()]);
        assert_eq!(active, Some(1)); // d.md continua ativa, reindexada

        // Ativa removida: cai para posição válida.
        let (survivors, active) = removal_plan(&rels, Some(1), "pasta/b.md");
        assert_eq!(survivors.len(), 3);
        assert_eq!(active, Some(1));

        // Ativa removida na cabeça: cai para o índice 0 dos sobreviventes.
        let (survivors, active) = removal_plan(&rels, Some(0), "a.md");
        assert_eq!(survivors.len(), 3);
        assert_eq!(active, Some(0));
        let only = vec!["a.md".to_string()];
        let (survivors, active) = removal_plan(&only, Some(0), "a.md");
        assert!(survivors.is_empty());
        assert_eq!(active, None);
    }

    #[test]
    fn take_remap_consumes_first_match_only() {
        let mut remaps = vec![
            ("a.md".to_string(), "b.md".to_string()),
            ("c.md".to_string(), "b.md".to_string()),
            ("d.md".to_string(), "e.md".to_string()),
        ];
        assert_eq!(take_remap(&mut remaps, "b.md").as_deref(), Some("a.md"));
        assert_eq!(remaps.len(), 2);
        assert_eq!(take_remap(&mut remaps, "zzz.md"), None);
        assert_eq!(remaps.len(), 2);
        assert_eq!(take_remap(&mut remaps, "b.md").as_deref(), Some("c.md"));
    }

    #[test]
    fn shorten_middle_keeps_head_and_tail() {
        assert_eq!(shorten_middle("curto", 24), "curto");
        let long = "abcdefghijklmnopqrstuvwxyz0123456789";
        let out = shorten_middle(long, 11);
        assert_eq!(out.chars().count(), 11);
        assert!(out.contains('…'));
        assert!(out.starts_with("abcde"));
        assert!(out.ends_with("6789"));
    }

    // ---------- diálogos/operações (§2.11 + §2.3) sobre vault real ----------
    //
    // Service com settings temporário (nunca o perfil): `from_vault_service`
    // injeta o `new_with_settings_path` dos testes de painéis.

    fn seeded_ws(tag: &str) -> (WorkspaceView, PathBuf) {
        let dir = temp_parent(tag);
        std::fs::create_dir_all(dir.join("pasta")).unwrap();
        std::fs::create_dir_all(dir.join("Templates")).unwrap();
        std::fs::write(dir.join("receitas.md"), "# Receitas\n").unwrap();
        std::fs::write(dir.join("pasta/nota.md"), "# Nota\n").unwrap();
        std::fs::write(dir.join("Templates/base.md"), "# {{title}}\n{{date}}\n").unwrap();
        let settings_path = dir.with_extension("settings-test.json");
        let service =
            EditorService::new_with_settings_path(Vault::open(dir.clone()).unwrap(), settings_path);
        (
            WorkspaceView::from_vault_service(service, Theme::dark(), false, false),
            dir,
        )
    }

    fn tree_file_rels(nodes: &[TreeNode], out: &mut Vec<String>) {
        for node in nodes {
            if !node.is_dir {
                out.push(node.rel.clone());
            }
            tree_file_rels(&node.children, out);
        }
    }

    fn ws_file_rels(ws: &WorkspaceView) -> Vec<String> {
        let mut rels = Vec::new();
        tree_file_rels(&ws.tree, &mut rels);
        rels
    }

    #[test]
    fn dialog_create_note_collision_and_template_expand() {
        let (mut ws, dir) = seeded_ws("dlg-create");
        let templates = ws.service.borrow().templates();
        assert!(templates.iter().any(|(rel, _)| rel == "Templates/base.md"));
        let mut dialog = DialogState::new_note("pasta", templates.clone());
        dialog.value = "nova nota".to_string();
        dialog.cursor = dialog.value.len();
        ws.dialog = Some(dialog);
        let created = ws.confirm_dialog().unwrap();
        assert_eq!(created.as_deref(), Some("pasta/nova nota.md"));
        assert!(dir.join("pasta/nova nota.md").is_file());
        assert!(ws.dialog.is_none());
        assert!(ws_file_rels(&ws).iter().any(|r| r == "pasta/nova nota.md"));

        // Colisão numera via serviço, sem sobrescrever.
        let mut dialog = DialogState::new_note("pasta", vec![]);
        dialog.value = "nova nota".to_string();
        ws.dialog = Some(dialog);
        let created = ws.confirm_dialog().unwrap();
        assert_eq!(created.as_deref(), Some("pasta/nova nota 1.md"));

        // Template expande o título pedido.
        let mut dialog = DialogState::new_note("", templates);
        dialog.value = "com modelo".to_string();
        dialog.template = Some("Templates/base.md".to_string());
        ws.dialog = Some(dialog);
        let created = ws.confirm_dialog().unwrap();
        assert_eq!(created.as_deref(), Some("com modelo.md"));
        let content = std::fs::read_to_string(dir.join("com modelo.md")).unwrap();
        assert!(content.contains("com modelo"));
        assert!(!content.contains("{{title}}"));
    }

    #[test]
    fn dialog_trash_only_deletes_on_confirm() {
        let (mut ws, dir) = seeded_ws("dlg-trash");
        ws.dialog = Some(DialogState::trash("pasta/nota.md", false));
        // Abrir o diálogo não apaga nada.
        assert!(dir.join("pasta/nota.md").is_file());
        let result = ws.confirm_dialog().unwrap();
        assert_eq!(result, None);
        assert!(!dir.join("pasta/nota.md").exists());
        assert!(ws.dialog.is_none());
        assert!(!ws_file_rels(&ws).iter().any(|r| r == "pasta/nota.md"));
        let entries = ws.service.borrow().trash_entries().unwrap();
        assert!(entries.iter().any(|e| e.trash_name.contains("nota")));
    }

    #[test]
    fn dialog_empty_name_blocks_submit_without_side_effects() {
        let (mut ws, dir) = seeded_ws("dlg-empty");
        let before = std::fs::read_dir(dir.join("pasta")).unwrap().count();
        ws.dialog = Some(DialogState::new_note("pasta", vec![]));
        let err = ws.confirm_dialog().unwrap_err();
        assert_eq!(err, "Dê um nome à nota");
        // Diálogo continua aberto, com o erro para a tela; nada foi criado.
        let dialog = ws.dialog.as_ref().unwrap();
        assert_eq!(dialog.error.as_deref(), Some("Dê um nome à nota"));
        assert_eq!(
            std::fs::read_dir(dir.join("pasta")).unwrap().count(),
            before
        );
    }

    #[test]
    fn dialog_link_creates_beside_source_and_returns_rel_to_open() {
        // Fatia 12: confirmar o diálogo Link cria a nota ao lado da fonte
        // pelo serviço (§3.3) e devolve o rel — o submit abre nela.
        let (mut ws, dir) = seeded_ws("dlg-link");
        ws.dialog = Some(DialogState::link("destino", "pasta/nota.md"));
        // Abrir não cria nada.
        assert!(!dir.join("pasta/destino.md").exists());
        let created = ws.confirm_dialog().unwrap();
        assert_eq!(created.as_deref(), Some("pasta/destino.md"));
        assert!(dir.join("pasta/destino.md").is_file());
        assert!(ws.dialog.is_none());
        assert!(ws_file_rels(&ws).iter().any(|r| r == "pasta/destino.md"));
        // A nota nova é enxergada pelo índice logo ao criar (o serviço
        // ressincroniza e emite VaultChanged) — conexões/grafo a veem.
        assert!(ws.service.borrow().note_meta("pasta/destino.md").is_some());
    }

    #[test]
    fn dialog_link_service_error_stays_open_without_side_effects() {
        // Erro tipado do serviço (origem em pasta inexistente): o diálogo
        // fica aberto com a mensagem honesta e nada é criado.
        let (mut ws, dir) = seeded_ws("dlg-link-err");
        ws.dialog = Some(DialogState::link("destino", "fantasma/nota.md"));
        let err = ws.confirm_dialog().unwrap_err();
        assert!(!err.is_empty(), "erro honesto do serviço na tela");
        let dialog = ws.dialog.as_ref().expect("diálogo continua aberto");
        assert_eq!(dialog.error.as_deref(), Some(err.as_str()));
        assert!(!dir.join("destino.md").exists());
        assert!(!dir.join("fantasma").exists());
        assert!(!ws_file_rels(&ws).iter().any(|r| r.contains("destino")));
    }

    #[test]
    fn dialog_rename_and_move_go_through_service() {
        let (mut ws, dir) = seeded_ws("dlg-move");
        // Renomear pela casca (o remap p/ abas fica registrado no wrapper).
        let mut dialog = DialogState::rename("pasta/nota.md", false);
        dialog.value = "renomeada".to_string();
        ws.dialog = Some(dialog);
        ws.confirm_dialog().unwrap();
        assert!(dir.join("pasta/renomeada.md").is_file());
        assert!(!dir.join("pasta/nota.md").exists());
        assert!(ws_file_rels(&ws).iter().any(|r| r == "pasta/renomeada.md"));

        // Mover para outra pasta.
        let mut dirs = Vec::new();
        collect_dir_rels(&ws.tree, &mut dirs);
        let mut dialog = DialogState::move_("receitas.md", false, dirs);
        dialog.destination = "pasta".to_string();
        ws.dialog = Some(dialog);
        ws.confirm_dialog().unwrap();
        assert!(dir.join("pasta/receitas.md").is_file());
        assert!(!dir.join("receitas.md").exists());

        // Mover para a mesma pasta é no-op do serviço (rel devolvido intacto).
        let mut dirs = Vec::new();
        collect_dir_rels(&ws.tree, &mut dirs);
        let mut dialog = DialogState::move_("pasta/receitas.md", false, dirs);
        dialog.destination = "pasta".to_string();
        ws.dialog = Some(dialog);
        ws.confirm_dialog().unwrap();
        assert!(dir.join("pasta/receitas.md").is_file());
    }

    #[test]
    fn vault_changed_refresh_replaces_tree_snapshot() {
        // O caminho que `handle_vault_changed` usa primeiro: refresh_tree
        // relê o snapshot do serviço — item novo aparece, morto some.
        let (mut ws, _dir) = seeded_ws("tree-refresh");
        assert!(!ws_file_rels(&ws).iter().any(|r| r == "externa.md"));
        ws.service
            .borrow_mut()
            .create_note("", "externa", None)
            .unwrap();
        ws.refresh_tree();
        assert!(ws_file_rels(&ws).iter().any(|r| r == "externa.md"));
        ws.service.borrow_mut().trash_item("externa.md").unwrap();
        ws.refresh_tree();
        assert!(!ws_file_rels(&ws).iter().any(|r| r == "externa.md"));
    }

    // ---------- menu de contexto (§2.3) ----------

    #[test]
    fn ctx_menu_items_mirror_egui_for_file_and_dir() {
        let file = CtxMenuState::new("pasta/nota.md", false, (0.0, 0.0));
        let items: Vec<CtxItem> = file.items(false).iter().map(|(item, _, _)| *item).collect();
        assert_eq!(
            items,
            vec![
                CtxItem::Rename,
                CtxItem::Duplicate,
                CtxItem::Move,
                CtxItem::Favorite,
                CtxItem::Trash
            ]
        );
        // Rótulo do favorito alterna com o estado.
        assert_eq!(file.items(false)[3].2, "Favoritar");
        assert_eq!(file.items(true)[3].2, "Remover dos favoritos");

        let dir = CtxMenuState::new("pasta", true, (0.0, 0.0));
        let items: Vec<CtxItem> = dir.items(false).iter().map(|(i, _, _)| *i).collect();
        assert_eq!(items, vec![CtxItem::Rename, CtxItem::Trash]);
    }

    #[test]
    fn ctx_action_mapping_is_explicit() {
        assert_eq!(action_for(CtxItem::Rename), CtxAction::OpenRename);
        assert_eq!(action_for(CtxItem::Duplicate), CtxAction::Duplicate);
        assert_eq!(action_for(CtxItem::Move), CtxAction::OpenMove);
        assert_eq!(action_for(CtxItem::Favorite), CtxAction::ToggleFavorite);
        assert_eq!(action_for(CtxItem::Trash), CtxAction::OpenTrash);
    }

    #[test]
    fn tree_drop_decision_moves_through_service_and_numbers_collision() {
        let (mut ws, dir) = seeded_ws("dnd-drop");
        // Colisão no destino: já existe pasta/receitas.md no disco.
        std::fs::write(dir.join("pasta/receitas.md"), "# Outra\n").unwrap();

        // A máquina decide (begin/hover/drop) e a casca executa pelo MESMO
        // wrapper do diálogo de mover — colisão numerada pelo serviço.
        let payload = TreeDragPayload {
            rel: "receitas.md".to_string(),
            name: "receitas".to_string(),
            is_dir: false,
        };
        ws.tree_drag.begin(payload.clone());
        assert_eq!(
            ws.tree_drag.hover(DragTarget::folder("pasta")),
            Some(DropValidity::Valid)
        );
        let decision = ws.tree_drag.drop(&DragTarget::folder("pasta"));
        let DropDecision::Move { rel, destination } = decision else {
            panic!("drop válido deve virar Move, foi {decision:?}");
        };
        let new_rel = ws.service_move(&rel, &destination).unwrap();
        assert_eq!(new_rel, "pasta/receitas 1.md", "serviço numera a colisão");
        assert!(dir.join("pasta/receitas 1.md").is_file());
        assert!(dir.join("pasta/receitas.md").is_file(), "original intacto");
        assert!(!dir.join("receitas.md").exists());
        // O remap registrado é o que o VaultChanged usa para reapontar abas.
        assert!(ws
            .pending_remaps
            .iter()
            .any(|(old, new)| old == "receitas.md" && new == "pasta/receitas 1.md"));

        // Soltar de novo (sem arraste) não chama o serviço.
        let again = ws.tree_drag.drop(&DragTarget::folder("pasta"));
        assert_eq!(
            again,
            DropDecision::Ignore(crate::tree_drag::IgnoreReason::NotDragging)
        );
    }

    #[test]
    fn tree_drop_to_root_moves_back_through_service() {
        let (mut ws, dir) = seeded_ws("dnd-root");
        let payload = TreeDragPayload {
            rel: "pasta/nota.md".to_string(),
            name: "nota".to_string(),
            is_dir: false,
        };
        ws.tree_drag.begin(payload);
        let decision = ws.tree_drag.drop(&DragTarget::root());
        let DropDecision::Move { rel, destination } = decision else {
            panic!("drop na raiz deve virar Move, foi {decision:?}");
        };
        assert_eq!(destination, "");
        assert_eq!(ws.service_move(&rel, &destination).unwrap(), "nota.md");
        assert!(dir.join("nota.md").is_file());
        assert!(!dir.join("pasta/nota.md").exists());
    }

    #[test]
    fn ctx_duplicate_goes_through_service_and_numbers() {
        let (mut ws, dir) = seeded_ws("ctx-dup");
        let new_rel = ws.service_duplicate("pasta/nota.md").unwrap();
        assert_eq!(new_rel, "pasta/nota 1.md");
        assert!(dir.join("pasta/nota 1.md").is_file());
        ws.refresh_tree();
        assert!(ws_file_rels(&ws).iter().any(|r| r == "pasta/nota 1.md"));
        // Pasta não duplica (erro tipado do serviço, nada criado).
        assert!(ws.service_duplicate("pasta").is_err());
    }

    #[test]
    fn ctx_initial_menu_opens_on_demo_note() {
        let (mut ws, _dir) = seeded_ws("ctx-initial");
        ws.set_initial_ctx_menu();
        let menu = ws.ctx_menu.as_ref().unwrap();
        assert_eq!(menu.rel, "receitas.md");
        assert!(!menu.is_dir);
        assert_eq!(menu.items(false).len(), 5);
        assert!(ws.ctx_focus_pending);
    }

    // ---------- palette de comandos (§2.8, fatia 9) ----------
    //
    // Núcleo sem janela sobre vault real: abertura bloqueada por modal,
    // filtro pelas três abas, escolha e despacho com efeito real
    // (diálogo de nova nota confirmado cria o arquivo; tema/reindexar
    // pelo serviço). O gesto físico (Ctrl+P, digitação, clique) é da
    // sessão manual da QA, como nas fatias anteriores.

    #[test]
    fn palette_open_filters_and_new_note_dialog_creates_file() {
        let (mut ws, dir) = seeded_ws("pal-open");
        assert!(ws.try_open_palette(None));
        // Palette aberta bloqueia a reabertura (shortcuts_blocked do egui).
        assert!(!ws.try_open_palette(None));
        assert!(ws.palette_open);

        // Busca única: a palette abre em Ações e só lista comandos — nada
        // de notas/links por aqui (isso é o modal de busca da navbar).
        assert_eq!(ws.palette.tab, PaletteTab::Commands);
        ws.palette.query = "rece".to_string();
        ws.palette.cursor = 4;
        let rows = ws.palette_rows();
        assert!(
            rows.iter()
                .all(|r| r.kind == crate::palette::RowKind::Command),
            "palette_rows só devolve comandos"
        );
        assert!(
            rows_for_tab(&rows, PaletteTab::Notes).is_empty(),
            "aba Notas não lista mais nada"
        );
        assert!(
            rows_for_tab(&rows, PaletteTab::Links).is_empty(),
            "aba Links não lista mais nada"
        );

        // Aba Ações filtrada: Enter escolhe "Nova nota" e fecha.
        ws.palette.tab = PaletteTab::Commands;
        ws.palette.query = "nova".to_string();
        ws.palette.nav.reset();
        let (action, _) = ws.pick_palette_action().expect("há comando para nova");
        assert_eq!(action, PaletteAction::Command(PaletteCommand::NewNote));
        assert!(!ws.palette_open, "escolher fecha a palette");
        assert!(ws.palette.query.is_empty(), "fechar limpa a query");

        // O despacho abre o diálogo da fatia 6 — e confirmar cria no disco.
        let outcome = ws.palette_dispatch_core(action);
        let PaletteOutcome::OpenDialog(dialog) = outcome else {
            panic!("Nova nota deve abrir diálogo");
        };
        assert!(matches!(
            dialog.kind,
            crate::dialog::DialogKind::NewNote { .. }
        ));
        let mut dialog = dialog;
        dialog.value = "via palette".to_string();
        dialog.cursor = dialog.value.len();
        ws.dialog = Some(dialog);
        let created = ws.confirm_dialog().unwrap();
        assert_eq!(created.as_deref(), Some("via palette.md"));
        assert!(dir.join("via palette.md").is_file());
    }

    #[test]
    fn palette_blocked_by_dialog_and_close_clears_state() {
        let (mut ws, _dir) = seeded_ws("pal-block");
        ws.dialog = Some(DialogState::new_folder(""));
        assert!(!ws.try_open_palette(None), "diálogo aberto bloqueia");
        assert!(!ws.palette_open);
        ws.dialog = None;

        assert!(ws.try_open_palette(None));
        ws.palette.query = "bolo".to_string();
        ws.palette.nav.select(2);
        let returned = ws.palette_close_state();
        assert_eq!(returned, None, "sem foco anterior registrado");
        assert!(!ws.palette_open);
        assert!(ws.palette.query.is_empty());
        assert_eq!(ws.palette.nav.selected(), 0);
    }

    #[test]
    fn palette_graph_command_toggles_the_real_graph() {
        let (mut ws, _dir) = seeded_ws("pal-graph");
        // Fatia 11: o grafo ganhou tela (§2.7) — o comando alterna de
        // verdade, sem toast de pendente e sem fingir nada.
        let outcome = ws.palette_dispatch_core(PaletteAction::Command(PaletteCommand::ToggleGraph));
        assert!(matches!(outcome, PaletteOutcome::ToggleGraph));
        assert!(ws.toasts.is_empty(), "comando ligado não vira toast");
        assert!(ws.toggle_graph_core(), "Ctrl+G/palette abre o grafo");
        assert!(ws.graph_open);
        assert_eq!(ws.graph_cache.layout.nodes.len(), 3);
        assert!(ws.graph_cache.signature.is_some());
        assert!(!ws.toggle_graph_core(), "alternar de novo fecha");
        assert!(!ws.graph_open);
    }

    #[test]
    fn center_destinations_are_mutually_exclusive() {
        // Sidebar v2: grafo/config/assistente ocupam o centro um de
        // cada vez; abrir um dispensa os outros sem tocar nas abas.
        let (mut ws, _dir) = seeded_ws("center-dests");
        let tabs_before = ws.tabs.len();

        ws.graph_open = true;
        ws.settings_open = true;
        assert!(ws.toggle_assistant_core(), "assistente abre");
        assert!(ws.assistant_open);
        assert!(!ws.graph_open && !ws.settings_open, "dispensa os outros");

        // Rail (Global): nasce sem foco local nem seleção herdada.
        ws.graph.borrow_mut().filters.local_focus = true;
        ws.graph.borrow_mut().selected = Some("receitas.md".to_string());
        ws.open_graph_global_core();
        assert!(ws.graph_open && !ws.assistant_open);
        assert!(!ws.graph.borrow().filters.local_focus);
        assert!(ws.graph.borrow().selected.is_none());

        // Configurações (núcleo): dispensa grafo e assistente.
        ws.assistant_open = true;
        assert!(ws.try_open_settings(None));
        assert!(ws.settings_open && !ws.graph_open && !ws.assistant_open);

        // Ctrl+G/palette dispensa as configurações.
        assert!(ws.toggle_graph_core());
        assert!(ws.graph_open && !ws.settings_open);

        // Voltar ao editor (aba da nota): fecha tudo, abas intactas.
        ws.close_center_dests();
        assert!(!ws.center_open());
        assert_eq!(ws.tabs.len(), tabs_before);
    }

    #[test]
    fn graph_toggle_loads_snapshot_once_and_cache_skips_relayout() {
        let (mut ws, _dir) = seeded_ws("graph-cache");
        assert!(ws.toggle_graph_core());
        let layout = &ws.graph_cache.layout;
        assert_eq!(layout.nodes.len(), 3);
        assert!(!ws.graph_cache.truncated);
        assert!(ws.graph.borrow().fit_requested, "abertura pede o fit");
        let positions: Vec<Pos> = layout.nodes.iter().map(|n| n.pos).collect();
        // Mesma revisão do índice: refresh não busca snapshot nem mexe
        // no layout (cache pela assinatura, §3.2).
        assert!(!ws.refresh_graph_cache());
        assert_eq!(
            ws.graph_cache
                .layout
                .nodes
                .iter()
                .map(|n| n.pos)
                .collect::<Vec<_>>(),
            positions
        );
    }

    #[test]
    fn graph_hit_at_finds_node_at_its_fitted_screen_center() {
        let (mut ws, _dir) = seeded_ws("graph-hit");
        ws.toggle_graph_core();
        ws.graph_bounds.set(Some((0.0, 0.0, 800.0, 600.0)));
        let (visible, positions) = ws.graph_visible_positions();
        assert_eq!(visible.len(), 3);
        let vpos: Vec<Pos> = visible.iter().map(|i| positions[*i]).collect();
        ws.graph.borrow_mut().apply_fit(800.0, 600.0, &vpos);
        let target = ws.graph_cache.layout.nodes[visible[0]].rel.clone();
        let (camera, zoom) = {
            let gs = ws.graph.borrow();
            (gs.camera, gs.zoom)
        };
        let point = to_screen_rel(positions[visible[0]], camera, zoom);
        assert_eq!(ws.graph_hit_at(point).as_deref(), Some(target.as_str()));
        assert_eq!(ws.graph_hit_at(Pos::new(390.0, 290.0)), None);
        // Filtro de pasta sobre o layout real: só a nota da pasta fica.
        ws.graph.borrow_mut().filters.filter_folder = "pasta".to_string();
        let (visible, _positions) = ws.graph_visible_positions();
        assert_eq!(visible.len(), 1);
        assert_eq!(ws.graph_cache.layout.nodes[visible[0]].rel, "pasta/nota.md");
    }

    #[test]
    fn palette_wired_toggles_flip_real_shell_state() {
        let (mut ws, _dir) = seeded_ws("pal-toggles");
        // Sem aba aberta, comandos de aba/nota são honestos (toast), não no-op.
        for command in [
            PaletteCommand::Save,
            PaletteCommand::ToggleMode,
            PaletteCommand::CloseTab,
            PaletteCommand::NextTab,
        ] {
            let outcome = ws.palette_dispatch_core(PaletteAction::Command(command));
            assert!(matches!(outcome, PaletteOutcome::Handled), "{command:?}");
            assert_eq!(ws.toasts.last().unwrap().kind, ToastKind::Info);
        }

        // Sidebar e painel direito alternam o estado real da casca.
        let left_before = ws.left_open;
        let outcome =
            ws.palette_dispatch_core(PaletteAction::Command(PaletteCommand::ToggleSidebar));
        assert!(matches!(outcome, PaletteOutcome::PersistOnly));
        assert_eq!(ws.left_open, !left_before);
        let right_before = ws.panels.open;
        let outcome = ws.palette_dispatch_core(PaletteAction::Command(PaletteCommand::ToggleRight));
        assert!(matches!(outcome, PaletteOutcome::PersistOnly));
        assert_eq!(ws.panels.open, !right_before);

        // Estrutura da nota: abre o Outline; repetir fecha o painel.
        let outcome =
            ws.palette_dispatch_core(PaletteAction::Command(PaletteCommand::ToggleOutline));
        assert!(matches!(outcome, PaletteOutcome::ToggleOutline));
        assert_eq!(ws.panels.active, PanelKind::Outline);
        assert!(ws.panels.open);
        ws.palette_dispatch_core(PaletteAction::Command(PaletteCommand::ToggleOutline));
        assert!(!ws.panels.open);

        // Tema: inverte os tokens da casca e persiste no Settings.
        assert!(ws.theme.dark, "semeado em dark");
        let outcome = ws.palette_dispatch_core(PaletteAction::Command(PaletteCommand::ToggleTheme));
        assert!(matches!(outcome, PaletteOutcome::ApplyThemeToTabs));
        assert!(!ws.theme.dark);
        assert_eq!(
            ws.service.borrow().settings().theme,
            ThemeMode::Light,
            "tema persistido pelo serviço"
        );
        ws.palette_dispatch_core(PaletteAction::Command(PaletteCommand::ToggleTheme));
        assert!(ws.theme.dark);
        assert_eq!(ws.service.borrow().settings().theme, ThemeMode::Dark);
    }

    #[test]
    fn palette_links_come_from_service_connections_without_duplicates() {
        // Vault próprio com links nos dois sentidos (sem aba: o cache é
        // montado para o rel explícito, como a casca faz com a nota ativa).
        let dir = temp_parent("pal-links");
        std::fs::write(
            dir.join("receitas.md"),
            "# Receitas\n\nVeja [[viagem]] e [[fantasma]].\n",
        )
        .unwrap();
        std::fs::write(dir.join("viagem.md"), "# Viagem\n\nVolta [[receitas]].\n").unwrap();
        let settings_path = dir.with_extension("settings-test.json");
        let service =
            EditorService::new_with_settings_path(Vault::open(dir.clone()).unwrap(), settings_path);
        let mut ws = WorkspaceView::from_vault_service(service, Theme::dark(), false, false);

        ws.refresh_palette_caches_for(Some("receitas.md"));
        let links = ws
            .palette
            .links
            .as_ref()
            .map(|(_, _, data)| data.clone())
            .expect("links da nota ativa no cache");
        assert_eq!(links.outgoing_resolved, vec!["viagem.md".to_string()]);
        assert_eq!(links.backlinks.len(), 1);
        assert_eq!(links.backlinks[0].0, "viagem.md");

        // Linhas: saída resolvida entra uma vez; o backlink da mesma nota
        // não duplica; o link quebrado [[fantasma]] fica fora (como no egui).
        let rows = build_rows(
            "",
            &ws.palette.notes,
            &[],
            ws.palette.links.as_ref().map(|(_, _, d)| d),
        );
        let visible = rows_for_tab(&rows, PaletteTab::Links);
        assert_eq!(visible.len(), 1);
        assert_eq!(rows[visible[0]].label, "viagem");
        assert_eq!(
            rows[visible[0]].action,
            PaletteAction::Open("viagem.md".to_string())
        );
        assert!(rows[visible[0]].hint.contains("Link de saída"));
    }

    #[test]
    fn palette_reindex_dispatch_rebuilds_the_index() {
        let (mut ws, _dir) = seeded_ws("pal-reindex");
        let before = ws.service.borrow().index_state().revision;
        let outcome = ws.palette_dispatch_core(PaletteAction::Command(PaletteCommand::Reindex));
        assert!(matches!(outcome, PaletteOutcome::Handled));
        assert_eq!(ws.toasts.last().unwrap().text, "Reindexando o vault");
        let state = ws.service.borrow_mut().wait_index();
        assert!(state.is_ready());
        assert!(
            state.revision > before,
            "reconstruir bumpa a revisão ({} -> {})",
            before,
            state.revision
        );
    }

    #[test]
    fn palette_initial_dev_open_keeps_tab_and_query() {
        let (mut ws, _dir) = seeded_ws("pal-initial");
        ws.set_initial_palette(PaletteTab::Links, "via");
        assert!(ws.palette_open);
        // A aba pedida é ignorada: dev abre em Ações (só comandos).
        assert_eq!(ws.palette.tab, PaletteTab::Commands);
        assert_eq!(ws.palette.query, "via");
        assert!(ws.palette_focus_pending);
    }

    #[test]
    fn search_modal_opens_once_blocks_palette_and_closes() {
        let (mut ws, _dir) = seeded_ws("search-modal");
        assert!(ws.try_open_search_modal());
        assert!(ws.search_modal_open);
        assert!(ws.search_modal_focus_pending);
        assert!(!ws.try_open_search_modal(), "já aberto não reabre");
        assert!(
            !ws.try_open_palette(None),
            "modal aberto bloqueia a palette"
        );
        assert!(ws.search_modal_close_state());
        assert!(!ws.search_modal_open);
        assert!(!ws.search_modal_close_state(), "fechar 2x é no-op");
        // Com a palette aberta, o modal também não abre por cima.
        assert!(ws.try_open_palette(None));
        assert!(
            !ws.try_open_search_modal(),
            "palette aberta bloqueia o modal"
        );
    }

    #[test]
    fn tag_click_core_opens_modal_with_hash_tag() {
        // BUG-G27-01: o clique de mouse em tag (inline na leitura e linha
        // do painel Tags) roda a mesma sequência do Enter — apply_tag +
        // abrir o modal com a query "#tag". O gesto físico do mouse é da
        // sessão manual da QA; aqui fica coberta a sequência dos handlers.
        let (mut ws, _dir) = seeded_ws("tag-click-modal");
        ws.panels.apply_tag("cozinha");
        assert!(ws.try_open_search_modal(), "clique de tag abre o modal");
        assert!(ws.search_modal_open);
        assert_eq!(ws.panels.query, "#cozinha");
    }

    // ---------- Inspetor de arquivos v3 (ordenação, favoritos, lixeira)

    fn insp_node(name: &str, rel: &str, is_dir: bool, children: Vec<TreeNode>) -> TreeNode {
        TreeNode {
            name: name.to_string(),
            rel: rel.to_string(),
            is_dir,
            children,
        }
    }

    #[test]
    fn tree_sort_folders_first_then_mode_at_every_level() {
        let now = UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        let mut mtimes: HashMap<String, SystemTime> = HashMap::new();
        mtimes.insert("b.md".to_string(), now);
        mtimes.insert("a.md".to_string(), now - Duration::from_secs(10 * 86_400));
        mtimes.insert("pasta/x.md".to_string(), now - Duration::from_secs(86_400));
        mtimes.insert(
            "pasta/y.md".to_string(),
            now - Duration::from_secs(3 * 86_400),
        );
        let base = || {
            vec![
                insp_node("b", "b.md", false, vec![]),
                insp_node(
                    "pasta",
                    "pasta",
                    true,
                    vec![
                        insp_node("y", "pasta/y.md", false, vec![]),
                        insp_node("x", "pasta/x.md", false, vec![]),
                    ],
                ),
                insp_node("a", "a.md", false, vec![]),
            ]
        };
        let names = |nodes: &[TreeNode]| nodes.iter().map(|n| n.name.clone()).collect::<Vec<_>>();

        let mut nodes = base();
        sort_tree_nodes(&mut nodes, TreeSort::NameAsc, &mtimes);
        assert_eq!(names(&nodes), ["pasta", "a", "b"]);
        assert_eq!(
            names(&nodes[0].children),
            ["x", "y"],
            "filhos ordenam junto"
        );

        let mut nodes = base();
        sort_tree_nodes(&mut nodes, TreeSort::NameDesc, &mtimes);
        assert_eq!(names(&nodes), ["pasta", "b", "a"]);

        let mut nodes = base();
        sort_tree_nodes(&mut nodes, TreeSort::Recent, &mtimes);
        assert_eq!(names(&nodes), ["pasta", "b", "a"], "b é a mais recente");

        let mut nodes = base();
        sort_tree_nodes(&mut nodes, TreeSort::Oldest, &mtimes);
        assert_eq!(names(&nodes), ["pasta", "a", "b"], "a é a mais antiga");
    }

    #[test]
    fn trashed_ago_and_row_texts() {
        let now = UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        let day = Duration::from_secs(86_400);
        assert_eq!(trashed_ago_label(Some(now), now), "apagada hoje");
        assert_eq!(trashed_ago_label(Some(now - day), now), "apagada ontem");
        assert_eq!(
            trashed_ago_label(Some(now - 2 * day), now),
            "apagada há 2 dias"
        );
        assert_eq!(
            trashed_ago_label(Some(now - 40 * day), now),
            "apagada há 1 mês"
        );
        assert_eq!(
            trashed_ago_label(Some(now - 400 * day), now),
            "apagada há 1 ano"
        );
        assert_eq!(trashed_ago_label(None, now), "apagada recentemente");
        // Futuro (relógio do arquivo adiantado) não quebra: cai em "hoje".
        assert_eq!(trashed_ago_label(Some(now + day), now), "apagada hoje");

        let entry = TrashEntry {
            trash_name: "123-lista.md".to_string(),
            original_rel: Some("mercado/lista.md".to_string()),
            trashed_at: Some(now - 2 * day),
            is_dir: false,
        };
        let (name, subtitle) = trash_row_texts(&entry, now);
        assert_eq!(name, "lista");
        assert_eq!(subtitle, "mercado · apagada há 2 dias");

        let root = TrashEntry {
            trash_name: "123-receita-antiga.md".to_string(),
            original_rel: Some("receita-antiga.md".to_string()),
            trashed_at: Some(now),
            is_dir: false,
        };
        let (name, subtitle) = trash_row_texts(&root, now);
        assert_eq!(name, "receita-antiga");
        assert_eq!(subtitle, "apagada hoje");
    }

    #[test]
    fn trash_modal_core_lists_restores_and_purges() {
        // Ciclo completo pelo serviço: apagar nota (vai para a lixeira),
        // abrir o modal (lista com o item), restaurar (volta ao vault),
        // apagar de novo e excluir para sempre (some de vez).
        let (mut ws, dir) = seeded_ws("insp-trash");
        ws.service_trash("receitas.md").unwrap();
        assert!(!dir.join("receitas.md").exists());

        assert!(ws.try_open_trash_modal(), "a lixeira abre o modal");
        assert!(!ws.search_modal_open, "modal de busca fica fechado");
        assert_eq!(ws.trash_entries.len(), 1);
        let trash_name = ws.trash_entries[0].trash_name.clone();
        assert!(trash_name.contains("receitas"));

        let restored = ws.service_restore_trash(&trash_name).unwrap();
        assert_eq!(restored, "receitas.md");
        assert!(dir.join("receitas.md").exists(), "restaurou ao vault");
        assert!(ws.trash_entries.is_empty(), "saiu da lista da lixeira");

        ws.service_trash("receitas.md").unwrap();
        let again = ws.service.borrow().trash_entries().unwrap();
        assert_eq!(again.len(), 1);
        ws.service_purge_trash(&again[0].trash_name).unwrap();
        assert!(!dir.join("receitas.md").exists());
        assert!(ws.service.borrow().trash_entries().unwrap().is_empty());
    }

    #[test]
    fn favs_only_and_sort_shape_the_visible_rows() {
        let (mut ws, _dir) = seeded_ws("insp-favs");
        assert!(
            ws.mtimes.contains_key("receitas.md"),
            "mtime colhido na abertura"
        );
        ws.service.borrow_mut().toggle_favorite("receitas.md");
        ws.panels.invalidate();
        let mut svc = ws.service.borrow_mut();
        ws.panels.refresh(&mut svc, None);
        drop(svc);
        assert!(
            ws.is_favorite_rel("receitas.md"),
            "painéis recarregam favoritos"
        );

        ws.favs_only = true;
        let rows = ws.filtered_tree_rows();
        let rels: Vec<&str> = rows.iter().map(|r| r.rel.as_str()).collect();
        assert!(rels.contains(&"receitas.md"), "favorita fica visível");
        assert!(!rels.contains(&"pasta/nota.md"), "não favorita some");
        assert!(!rels.contains(&"Templates/base.md"));
        assert!(rows.iter().any(|r| r.is_dir), "pastas continuam na árvore");

        ws.favs_only = false;
        ws.tree_sort = TreeSort::NameAsc;
        let rows = ws.filtered_tree_rows();
        assert!(rows.first().is_some_and(|r| r.is_dir), "pastas primeiro");
        assert_eq!(
            rows.last().map(|r| r.rel.as_str()),
            Some("receitas.md"),
            "arquivo da raiz fecha a lista"
        );
    }

    // ---------- Settings (§2.10, fatia 10) ----------
    //
    // Núcleo sem janela sobre o serviço com settings temporário: o comando
    // da palette abre a tela (saiu do conjunto pendente), cada mudança
    // grava pelo serviço na hora e relê certo, pasta inválida não grava
    // nada. O gesto físico (Ctrl+comma, cliques, digitação) é da sessão
    // manual da QA, como nas fatias anteriores.

    #[test]
    fn settings_palette_command_opens_screen_and_graph_is_wired() {
        let (mut ws, _dir) = seeded_ws("set-pal");
        let outcome = ws.palette_dispatch_core(PaletteAction::Command(PaletteCommand::Settings));
        assert!(matches!(outcome, PaletteOutcome::OpenSettings));
        assert!(ws.try_open_settings(None));
        assert!(ws.settings_open);
        // Settings aberta bloqueia a palette (modal dono do teclado).
        assert!(!ws.try_open_palette(None));
        // O grafo ganhou tela na fatia 11: comando ligado, sem pendente.
        let outcome = ws.palette_dispatch_core(PaletteAction::Command(PaletteCommand::ToggleGraph));
        assert!(matches!(outcome, PaletteOutcome::ToggleGraph));
        assert!(ws.toasts.is_empty(), "nenhum comando pendente mais");
        let _returned = ws.settings_close_state();
        assert!(!ws.settings_open);
    }

    #[test]
    fn settings_changes_persist_through_service_and_reload() {
        let (mut ws, dir) = seeded_ws("set-persist");
        ws.settings_set_theme_dark_core(false);
        ws.settings_set_accent_core(2);
        ws.settings_set_accent_core(99); // fora da faixa: no-op
        ws.settings_set_font_size_core(18.0);
        ws.settings_set_reading_core(20.0);
        ws.settings_set_autosave_core(1500);
        ws.settings_ui.daily_draft = "Diarios".to_string();
        ws.settings_ui.templates_draft = "a/b".to_string();
        let err = ws.settings_commit_folders_core().unwrap_err();
        assert_eq!(err, FolderField::Templates);

        // Tokens da casca já aplicados na hora do gesto.
        assert!(!ws.theme.dark, "tema claro ao vivo");
        assert!((ws.theme.font_scale - 18.0 / 15.0).abs() < 0.001);

        // Reload: um serviço novo sobre o mesmo settings.json temporário
        // enxerga exatamente o que a tela gravou pelo serviço (§3.6).
        let settings_path = dir.with_extension("settings-test.json");
        let reopened =
            EditorService::new_with_settings_path(Vault::open(dir.clone()).unwrap(), settings_path);
        let saved = reopened.settings().clone();
        assert_eq!(saved.theme, ThemeMode::Light);
        assert_eq!(saved.accent, 2);
        assert_eq!(saved.font_size, 18.0);
        assert_eq!(saved.reading_size, 20.0);
        assert_eq!(saved.autosave_ms, 1500);
        assert_eq!(saved.daily_folder, "Diarios", "pasta válida gravou");
        assert_eq!(
            saved.templates_folder, "Templates",
            "inválida não escreveu nada"
        );
    }

    #[test]
    fn settings_invalid_folder_shows_error_and_writes_nothing() {
        let (mut ws, dir) = seeded_ws("set-folder");
        ws.settings_ui.templates_draft = "..".to_string();
        assert!(ws.settings_commit_folders_core().is_err());
        assert_eq!(
            ws.settings_ui.error(FolderField::Templates),
            Some(crate::settings::FOLDER_ERROR),
            "erro visível no campo"
        );
        assert_eq!(
            ws.settings_ui.templates_draft, "Templates",
            "draft revertido"
        );
        assert_eq!(ws.settings_working.templates_folder, "Templates");
        let settings_path = dir.with_extension("settings-test.json");
        let reopened =
            EditorService::new_with_settings_path(Vault::open(dir.clone()).unwrap(), settings_path);
        assert_eq!(reopened.settings().templates_folder, "Templates");
    }

    #[test]
    fn settings_blocked_by_dialog_and_initial_dev_open() {
        let (mut ws, _dir) = seeded_ws("set-block");
        ws.dialog = Some(DialogState::new_folder(""));
        assert!(!ws.try_open_settings(None), "diálogo aberto bloqueia");
        assert!(!ws.settings_open);
        ws.dialog = None;

        ws.set_initial_settings(SettingsTab::General);
        ws.apply_initial_center();
        assert!(ws.settings_open);
        assert_eq!(ws.settings_ui.tab, SettingsTab::General);
        assert!(ws.settings_focus_pending);
        assert_eq!(
            ws.settings_close_state(),
            None,
            "abertura dev não guarda foco anterior"
        );
        assert!(!ws.settings_open);
    }
}
