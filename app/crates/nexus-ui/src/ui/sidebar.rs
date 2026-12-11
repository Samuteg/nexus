use crate::app::{
    filter_sort_tasks, BrowserMode, Command, ContextMenuState, Dialog, NexusApp, Sidebar,
    TaskDueFilter, TaskFilter, TaskPriorityFilter, ToastKind,
};
use crate::icons::{self, Icon};
use crate::theme::{self, Palette};
use crate::ui::{search, widgets};
use egui::{
    pos2, Align2, Color32, Context, Frame, Id, Key, Margin, Modifiers, Order, Rect, RichText,
    Rounding, ScrollArea, Sense, Stroke, TextEdit, Ui, UiBuilder, Vec2,
};
use nexus_storage::vault::TreeNode;
use std::collections::HashSet;
use std::sync::Arc;
use std::time::Instant;

const TREE_ROWS_ID: &str = "nexus.sidebar.tree_rows.v1";
const TAG_ROWS_ID: &str = "nexus.sidebar.tag_rows.v1";
const TASK_ROWS_ID: &str = "nexus.sidebar.task_rows.v1";
/// Must match the height allocated by `tree_row`; `show_rows` adds the ui's
/// vertical item spacing on top of this to get the row pitch.
const TREE_ROW_HEIGHT: f32 = 32.0;

const FOOTER_HEIGHT: f32 = 100.0;

pub fn show(app: &mut NexusApp, ui: &mut Ui) {
    match app.sidebar {
        Sidebar::Connections => {}
        Sidebar::Files => show_files(app, ui),
        Sidebar::Search => search::show(app, ui),
        Sidebar::Favorites => favorites_panel(app, ui),
        Sidebar::Tags => tags_panel(app, ui),
        Sidebar::Today => today_panel(app, ui),
        Sidebar::Tasks => tasks_panel(app, ui),
        Sidebar::Outline => outline_panel(app, ui),
    }
}

/// Render the persistent file explorer column independently from the right
/// contextual modes represented by [`Sidebar`].
pub fn show_files(app: &mut NexusApp, ui: &mut Ui) {
    let full = ui.max_rect();
    let tree_top = Rect::from_min_max(full.min, pos2(full.max.x, full.max.y - FOOTER_HEIGHT));
    let foot = Rect::from_min_max(pos2(full.min.x, full.max.y - FOOTER_HEIGHT), full.max);
    ui.allocate_new_ui(UiBuilder::new().max_rect(tree_top), |ui| {
        files_panel(app, ui)
    });
    ui.allocate_new_ui(UiBuilder::new().max_rect(foot), |ui| {
        sidebar_footer(app, ui)
    });
}

// ------------------------------------------------------------------ tree cache

/// Cheap, allocation-free signature of the tree. Hashing every visible node is
/// still far cheaper than cloning the tree and laying out every row each frame.
#[derive(Clone, Debug, PartialEq, Eq)]
struct TreeRevision {
    root: String,
    note_count: usize,
    tree_len: usize,
    tree_sig: u64,
    expanded_sig: u64,
    selected_dir: String,
}

#[derive(Clone)]
struct TreeCache {
    revision: TreeRevision,
    rows: Arc<Vec<TreeRowData>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct TreeRowData {
    rel: String,
    name: String,
    depth: usize,
    is_dir: bool,
    count: usize,
}

/// A borrowed view of a tree node while flattening.
#[derive(Clone, Copy)]
struct FlatRow<'a> {
    node: &'a TreeNode,
    depth: usize,
}

fn hash_bytes(hash: &mut u64, bytes: &[u8]) {
    for byte in bytes {
        *hash = hash
            .wrapping_mul(0x1000_0000_01b3)
            .wrapping_add(u64::from(*byte));
    }
    *hash = hash.wrapping_mul(0x1000_0000_01b3).wrapping_add(0xff);
}

fn tree_signature(nodes: &[TreeNode]) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for node in nodes {
        hash_bytes(&mut hash, node.rel.as_bytes());
        hash_bytes(&mut hash, node.name.as_bytes());
        hash ^= u64::from(node.is_dir);
        hash = hash.wrapping_mul(0x1000_0000_01b3);
        hash ^= tree_signature(&node.children);
    }
    hash
}

/// Order-independent: a swapped expansion (collapse A, expand B) must change
/// the signature even though the set length stays the same.
fn expanded_signature(expanded: &HashSet<String>) -> u64 {
    let mut acc = 0u64;
    for rel in expanded {
        let mut hash = 0xcbf2_9ce4_8422_2325u64;
        hash_bytes(&mut hash, rel.as_bytes());
        acc = acc.wrapping_add(hash);
    }
    acc
}

/// Flattens only the nodes that are actually visible. Pure function so the
/// traversal order can be tested without an egui context.
fn flatten_tree<'a>(
    nodes: &'a [TreeNode],
    expanded: &HashSet<String>,
    depth: usize,
    out: &mut Vec<FlatRow<'a>>,
) {
    for node in nodes {
        out.push(FlatRow { node, depth });
        if node.is_dir && expanded.contains(&node.rel) {
            flatten_tree(&node.children, expanded, depth + 1, out);
        }
    }
}

fn tree_revision(app: &NexusApp) -> Option<TreeRevision> {
    let vault = app.vault.as_ref()?;
    Some(TreeRevision {
        root: vault.root.to_string_lossy().into_owned(),
        note_count: vault.notes.len(),
        tree_len: vault.tree.len(),
        tree_sig: tree_signature(&vault.tree),
        expanded_sig: expanded_signature(&app.expanded),
        selected_dir: app.selected_dir.clone(),
    })
}

/// Borrows the vault tree; only owned row descriptions are stored in the cache.
fn collect_tree_rows(app: &NexusApp) -> Vec<TreeRowData> {
    let Some(vault) = app.vault.as_ref() else {
        return Vec::new();
    };
    let mut flat = Vec::new();
    flatten_tree(&vault.tree, &app.expanded, 0, &mut flat);
    flat.into_iter()
        .map(|row| TreeRowData {
            rel: row.node.rel.clone(),
            name: row.node.name.clone(),
            depth: row.depth,
            is_dir: row.node.is_dir,
            count: if row.node.is_dir {
                note_count(row.node)
            } else {
                0
            },
        })
        .collect()
}

/// Returns a cheaply-clonable handle to the cached rows. Rebuilds only when the
/// revision changes; the `Arc` is cloned, never the row vector itself.
fn tree_rows(app: &NexusApp, ui: &Ui) -> Arc<Vec<TreeRowData>> {
    let Some(revision) = tree_revision(app) else {
        return Arc::new(Vec::new());
    };
    let id = Id::new(TREE_ROWS_ID);
    ui.memory_mut(|m| {
        if let Some(cache) = m.data.get_temp::<TreeCache>(id) {
            if cache.revision == revision {
                return Arc::clone(&cache.rows);
            }
        }
        let rows = Arc::new(collect_tree_rows(app));
        m.data.insert_temp(
            id,
            TreeCache {
                revision,
                rows: Arc::clone(&rows),
            },
        );
        rows
    })
}

fn panel_header(app: &mut NexusApp, ui: &mut Ui, title: &str, p: &Palette) {
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing = Vec2::new(8.0, 0.0);
        widgets::section_label(ui, title, p);
    });
    widgets::divider(ui, p);
    if let Some(vault) = &app.vault {
        ui.add_space(4.0);
        ui.label(
            RichText::new(format!("{} NOTAS", vault.notes.len()))
                .font(theme::font(theme::font_size::MICRO, theme::medium()))
                .color(p.muted),
        );
    }
    ui.add_space(6.0);
}

fn note_count(node: &TreeNode) -> usize {
    if !node.is_dir {
        return 1;
    }
    node.children.iter().map(note_count).sum()
}

fn vault_header(app: &mut NexusApp, ui: &mut Ui, p: &Palette) {
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        // Shell chrome uses the product label; the on-disk vault name stays in
        // the tooltip and in the TopBar selector.
        let disk_name = app
            .vault
            .as_ref()
            .map(|v| v.name.clone())
            .unwrap_or_else(|| "Vault pessoal".to_string());
        let galley = ui.painter().layout_no_wrap(
            "Vault pessoal".to_string(),
            theme::font(theme::font_size::TITLE, theme::semibold()),
            p.strong,
        );
        let text_w = galley.size().x;
        // Title slot keeps room for the 32 px overflow button plus the row's
        // 6 px spacing; short-changing it made the whole panel overflow its
        // width and left an unpainted gutter.
        let (rect, resp) =
            ui.allocate_exact_size(Vec2::new(ui.available_width() - 38.0, 24.0), Sense::click());
        ui.painter().galley(
            pos2(rect.left() + 2.0, rect.center().y - galley.size().y * 0.5),
            galley,
            p.strong,
        );
        icons::paint_at(
            ui.painter(),
            pos2(rect.left() + 2.0 + text_w + 10.0, rect.center().y),
            10.0,
            Icon::ChevronDown,
            p.muted,
        );
        if resp.clicked() {
            app.open_browser(BrowserMode::Open);
        }
        resp.on_hover_text(format!("Vault atual: {disk_name}"));
        if widgets::icon_button(ui, Icon::More, 13.0, p.muted, "Mais opções do vault").clicked() {
            app.run_command(Command::Settings);
        }
    });
    widgets::divider(ui, p);
    ui.add_space(6.0);
}

fn sidebar_search(ui: &mut Ui, p: &Palette) -> String {
    let id = Id::new("nexus.sidebar.query");
    let mut query = ui
        .ctx()
        .data(|d| d.get_temp::<String>(id).unwrap_or_default());
    let (rect, resp) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), 32.0), Sense::hover());
    let hovered = resp.hovered();
    ui.painter().rect_filled(
        rect,
        Rounding::same(8.0),
        if hovered { p.hover } else { p.bg },
    );
    ui.painter().rect_stroke(
        rect,
        Rounding::same(8.0),
        Stroke::new(1.0_f32, if hovered { p.border } else { p.border_soft }),
    );
    icons::paint_at(
        ui.painter(),
        pos2(rect.left() + 16.0, rect.center().y),
        14.0,
        Icon::Search,
        p.muted,
    );
    let mut q = query.clone();
    // TextEdit adds a 4 px left margin; 26 + 4 aligns the text at +30, same as
    // the top-bar launcher, and keeps it clear of the 14 px icon. `add_sized`
    // centres the ~row-height widget in the 32 px field so the text sits on the
    // same baseline as the top-bar launcher.
    let field = Rect::from_min_max(
        pos2(rect.left() + 26.0, rect.top()),
        pos2(rect.right() - 10.0, rect.bottom()),
    );
    let resp = ui
        .allocate_new_ui(UiBuilder::new().max_rect(field), |ui| {
            ui.add_sized(
                Vec2::new(field.width(), rect.height()),
                TextEdit::singleline(&mut q)
                    .frame(false)
                    .hint_text("Buscar notas")
                    .font(theme::font(
                        theme::font_size::CAPTION,
                        theme::proportional(),
                    ))
                    .desired_width(f32::INFINITY),
            )
        })
        .inner;
    if resp.changed() {
        query = q;
        ui.ctx().data_mut(|d| d.insert_temp(id, query.clone()));
    }
    query
}

fn sidebar_footer(app: &mut NexusApp, ui: &mut Ui) {
    let p = app.palette.clone();
    ui.spacing_mut().item_spacing.y = 0.0;
    ui.add_space(6.0);
    widgets::divider(ui, &p);
    ui.add_space(8.0);
    let name = app
        .vault
        .as_ref()
        .map(|v| v.name.clone())
        .unwrap_or_else(|| "Vault pessoal".to_string());
    let notes = app.vault.as_ref().map(|v| v.notes.len()).unwrap_or(0);
    ui.label(
        RichText::new(name)
            .font(theme::font(theme::font_size::BUTTON, theme::semibold()))
            .color(p.strong),
    );
    ui.label(
        RichText::new(format!("{notes} notas · Armazenamento local"))
            .font(theme::font(
                theme::font_size::CAPTION,
                theme::proportional(),
            ))
            .color(p.muted),
    );
    if ui
        .add(
            egui::Label::new(
                RichText::new("Abrir outro Vault…")
                    .font(theme::font(
                        theme::font_size::CAPTION,
                        theme::proportional(),
                    ))
                    .color(p.accent_text),
            )
            .sense(Sense::click()),
        )
        .clicked()
    {
        app.open_browser(BrowserMode::Open);
    }
    if app.vault.is_some()
        && ui
            .add(
                egui::Label::new(
                    RichText::new("Lixeira do vault…")
                        .font(theme::font(
                            theme::font_size::CAPTION,
                            theme::proportional(),
                        ))
                        .color(p.accent_text),
                )
                .sense(Sense::click()),
            )
            .clicked()
    {
        app.dialog = Some(Dialog::TrashBin);
    }
}

// ------------------------------------------------------------------ files

/// Keeps matching notes and every ancestor folder so the filtered tree stays navigable.
fn filter_tree_rows(rows: &[TreeRowData], query: &str) -> Vec<TreeRowData> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return rows.to_vec();
    }
    let mut keep: HashSet<String> = HashSet::new();
    for row in rows {
        if row.name.to_lowercase().contains(&q) {
            keep.insert(row.rel.clone());
            let mut path = row.rel.as_str();
            while let Some((parent, _)) = path.rsplit_once('/') {
                if parent.is_empty() {
                    break;
                }
                keep.insert(parent.to_string());
                path = parent;
            }
        }
    }
    rows.iter()
        .filter(|row| keep.contains(&row.rel))
        .cloned()
        .collect()
}

fn files_panel(app: &mut NexusApp, ui: &mut Ui) {
    let p = app.palette.clone();
    vault_header(app, ui, &p);
    let query = sidebar_search(ui, &p);
    panel_header(app, ui, "ARQUIVOS", &p);

    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing = Vec2::new(8.0, 0.0);
        let actions = [
            (Icon::Plus, "Nova nota", "Ctrl+N"),
            (Icon::FolderOpen, "Nova pasta", ""),
            (Icon::Clock, "Nota de hoje", "Ctrl+Shift+D"),
            (Icon::Refresh, "Reindexar", "Ctrl+Shift+R"),
        ];
        if let Some(resp) = widgets::ghost_button_group(ui, &actions, &p) {
            if resp.clicked() {
                let idx = widgets::ghost_button_group_index(ui, &actions);
                match idx {
                    0 => app.run_command(Command::NewNote),
                    1 => app.run_command(Command::NewFolder),
                    2 => app.run_command(Command::DailyNote),
                    3 => app.run_command(Command::Reindex),
                    _ => {}
                }
            }
        }
    });
    ui.add_space(10.0);

    let cached = tree_rows(app, ui);
    let filtered = filter_tree_rows(&cached, &query);
    let rows = Arc::new(filtered);
    if rows.is_empty() {
        if !query.trim().is_empty() {
            ui.add_space(16.0);
            ui.label(
                RichText::new("Nenhuma nota correspondente")
                    .font(theme::font(
                        theme::font_size::CAPTION,
                        theme::proportional(),
                    ))
                    .color(p.muted),
            );
            return;
        }
        if let Some(_action) = widgets::empty_state(
            ui,
            Icon::File,
            "Vazio",
            "Crie sua primeira nota para começar",
            Some("+ Nova nota"),
            &p,
        ) {
            app.run_command(Command::NewNote);
        }
        return;
    }

    let nav = widgets::ListNav::new("nexus.sidebar.tree");
    let (selected, activate) = nav.handle(ui, rows.len());
    let focused = nav.focused(ui);

    // Left/Right fold the focused folder. Up/Down/Home/End/Enter/Space are
    // already consumed by the shared navigation helper.
    let mut fold: Option<bool> = None;
    if focused {
        ui.input_mut(|input| {
            if input.consume_key(Modifiers::NONE, Key::ArrowRight) {
                fold = Some(true);
            } else if input.consume_key(Modifiers::NONE, Key::ArrowLeft) {
                fold = Some(false);
            }
        });
    }
    if let Some(expand) = fold {
        if let Some(row) = rows.get(selected) {
            if row.is_dir {
                app.selected_dir = row.rel.clone();
                if expand {
                    app.expanded.insert(row.rel.clone());
                } else {
                    app.expanded.remove(&row.rel);
                }
            }
        }
    }
    if activate {
        if let Some(row) = rows.get(selected) {
            if row.is_dir {
                app.selected_dir = row.rel.clone();
                if app.expanded.contains(&row.rel) {
                    app.expanded.remove(&row.rel);
                } else {
                    app.expanded.insert(row.rel.clone());
                }
            } else {
                app.open_note(&row.rel);
            }
        }
    }

    if focused {
        // `show_rows` allocates only visible rows, so the selected row may not
        // have a rect yet. Scroll using its virtual position instead.
        let pitch = TREE_ROW_HEIGHT + ui.spacing().item_spacing.y;
        // `show_rows` starts its content at the cursor, not at the panel top.
        let content_top = ui.cursor().min.y;
        nav.ensure_visible_virtual(ui, selected, content_top, pitch, TREE_ROW_HEIGHT);
    }

    // `show_rows` lays out only the rows intersecting the viewport. The cache
    // holds every visible row, but widgets are allocated for a handful of them.
    // One extra row at the end is the "root of the vault" drop target. It stays
    // inside the virtualized list, so dropping there uses exactly the same
    // payload path as dropping onto a folder.
    ScrollArea::vertical()
        .auto_shrink([false, false])
        .show_rows(ui, TREE_ROW_HEIGHT, rows.len() + 1, |ui, range| {
            for i in range {
                if i == rows.len() {
                    root_drop_zone(app, ui, &p);
                    continue;
                }
                let row = &rows[i];
                let active = !row.is_dir
                    && app
                        .active
                        .and_then(|i| app.tabs.get(i))
                        .map(|t| t.rel == row.rel)
                        .unwrap_or(false);
                let expanded = app.expanded.contains(&row.rel);
                let resp = tree_row(TreeRowArgs {
                    ui,
                    rel: &row.rel,
                    depth: row.depth,
                    name: &row.name,
                    is_dir: row.is_dir,
                    expanded,
                    active,
                    focused: focused && i == selected,
                    count: row.count,
                    p: &p,
                });
                if row.is_dir {
                    if let Some(payload) = resp.dnd_release_payload::<TreeDrag>() {
                        apply_tree_drop(app, &payload, &row.rel);
                    }
                    if resp.clicked() {
                        nav.select(ui, i);
                        app.selected_dir = row.rel.clone();
                        if app.expanded.contains(&row.rel) {
                            app.expanded.remove(&row.rel);
                        } else {
                            app.expanded.insert(row.rel.clone());
                        }
                    }
                    if resp.secondary_clicked() {
                        nav.select(ui, i);
                        app.selected_dir = row.rel.clone();
                        open_context_menu(app, ui, &row.rel, true, &resp);
                    }
                } else {
                    if resp.clicked() {
                        nav.select(ui, i);
                        app.open_note(&row.rel);
                    }
                    if resp.secondary_clicked() {
                        nav.select(ui, i);
                        open_context_menu(app, ui, &row.rel, false, &resp);
                    }
                }
            }
        });
}

/// Payload carried while dragging a note or folder out of the tree.
#[derive(Clone, Debug)]
struct TreeDrag {
    rel: String,
    is_dir: bool,
}

fn open_context_menu(app: &mut NexusApp, ui: &Ui, rel: &str, is_dir: bool, resp: &egui::Response) {
    let anchor = resp
        .interact_pointer_pos()
        .unwrap_or_else(|| resp.rect.left_bottom());
    app.context_menu = Some(ContextMenuState {
        rel: rel.to_string(),
        is_dir,
        anchor,
        opened_at: ui.input(|i| i.time),
    });
}

/// Applies a tree drop through the existing [`NexusApp::move_item`], after the
/// UI-level guards the move itself does not know about (self drop, folder into
/// its own descendant). An empty destination means the vault root.
fn apply_tree_drop(app: &mut NexusApp, payload: &TreeDrag, destination: &str) {
    if payload.rel == destination {
        // Dropping an item onto itself must not produce an error toast.
        return;
    }
    if payload.is_dir
        && !destination.is_empty()
        && destination.starts_with(&format!("{}/", payload.rel))
    {
        app.show_toast(
            ToastKind::Warning,
            "Não é possível mover uma pasta para dentro dela mesma",
            None,
        );
        return;
    }
    app.move_item(&payload.rel, destination);
}

/// Empty strip after the last tree row, used to move an item back to the vault
/// root. It only paints while a tree payload is being dragged.
fn root_drop_zone(app: &mut NexusApp, ui: &mut Ui, p: &Palette) {
    let (rect, resp) = ui.allocate_exact_size(
        Vec2::new(ui.available_width(), TREE_ROW_HEIGHT),
        Sense::hover(),
    );
    let dragging = egui::DragAndDrop::has_payload_of_type::<TreeDrag>(ui.ctx());
    let hover = resp.dnd_hover_payload::<TreeDrag>().is_some();
    if dragging {
        let fill = if hover {
            Color32::from_rgba_unmultiplied(p.accent.r(), p.accent.g(), p.accent.b(), 36)
        } else {
            Color32::TRANSPARENT
        };
        let rounding = Rounding::same(6.0);
        if fill != Color32::TRANSPARENT {
            ui.painter().rect_filled(rect.shrink(4.0), rounding, fill);
        }
        ui.painter().rect_stroke(
            rect.shrink(4.0),
            rounding,
            Stroke::new(
                if hover { 1.5_f32 } else { 1.0_f32 },
                if hover { p.accent } else { p.border_soft },
            ),
        );
        ui.painter().text(
            rect.center(),
            Align2::CENTER_CENTER,
            "Mover para a raiz do vault",
            theme::font(theme::font_size::CAPTION, theme::proportional()),
            if hover { p.accent_text } else { p.muted },
        );
    }
    if let Some(payload) = resp.dnd_release_payload::<TreeDrag>() {
        apply_tree_drop(app, &payload, "");
    }
}

struct TreeRowArgs<'a> {
    ui: &'a mut Ui,
    rel: &'a str,
    depth: usize,
    name: &'a str,
    is_dir: bool,
    expanded: bool,
    active: bool,
    focused: bool,
    count: usize,
    p: &'a Palette,
}

/// Mid-truncation is not needed for tree rows: keep the start of the name and
/// append an ellipsis so deep folders never paint over the count column.
fn short_to_fit(text: &str, available: f32) -> String {
    let max = ((available / 7.0).floor() as usize).max(4);
    if text.chars().count() <= max {
        text.to_string()
    } else {
        let head: String = text.chars().take(max.saturating_sub(1)).collect();
        format!("{head}…")
    }
}

fn tree_row(args: TreeRowArgs<'_>) -> egui::Response {
    let TreeRowArgs {
        ui,
        rel,
        depth,
        name,
        is_dir,
        expanded,
        active,
        focused,
        count,
        p,
    } = args;
    let height = 32.0;
    let width = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, height), Sense::click_and_drag());
    resp.dnd_set_drag_payload(TreeDrag {
        rel: rel.to_string(),
        is_dir,
    });

    let drop_hover = is_dir && resp.dnd_hover_payload::<TreeDrag>().is_some();
    let fill = if active {
        p.active
    } else if resp.hovered() {
        p.hover
    } else {
        Color32::TRANSPARENT
    };

    let rounding = if depth == 0 {
        Rounding::same(6.0)
    } else {
        Rounding::same(4.0)
    };
    if fill != Color32::TRANSPARENT {
        ui.painter().rect_filled(rect.shrink(4.0), rounding, fill);
    }
    if drop_hover {
        let fill = Color32::from_rgba_unmultiplied(p.accent.r(), p.accent.g(), p.accent.b(), 40);
        ui.painter().rect_filled(rect.shrink(3.0), rounding, fill);
        ui.painter()
            .rect_stroke(rect.shrink(3.0), rounding, Stroke::new(1.5_f32, p.accent));
    }
    if focused {
        ui.painter()
            .rect_stroke(rect.shrink(4.0), rounding, Stroke::new(1.5_f32, p.accent));
    }

    let x0 = rect.left() + 8.0 + depth as f32 * 16.0;
    let text_color = if active { p.strong } else { p.text };
    let icon_color = if active { p.accent } else { p.faint };

    if is_dir {
        let chevron = if expanded {
            Icon::ChevronDown
        } else {
            Icon::ChevronRight
        };
        icons::paint_at(
            ui.painter(),
            pos2(x0, rect.center().y),
            12.0,
            chevron,
            if active { p.muted } else { p.faint },
        );
        icons::paint_at(
            ui.painter(),
            pos2(x0 + 16.0, rect.center().y),
            16.0,
            Icon::Folder,
            icon_color,
        );
        let label = short_to_fit(name, rect.right() - 30.0 - (x0 + 32.0));
        ui.painter().text(
            pos2(x0 + 32.0, rect.center().y),
            Align2::LEFT_CENTER,
            label,
            theme::font(theme::font_size::BODY, theme::medium()),
            text_color,
        );
    } else {
        icons::paint_at(
            ui.painter(),
            pos2(x0 + 8.0, rect.center().y),
            14.0,
            Icon::File,
            icon_color,
        );
        let label = short_to_fit(name, rect.right() - 30.0 - (x0 + 26.0));
        ui.painter().text(
            pos2(x0 + 26.0, rect.center().y),
            Align2::LEFT_CENTER,
            label,
            theme::font(theme::font_size::BODY, theme::medium()),
            text_color,
        );
    }

    if active {
        let bar = Rect::from_min_size(
            pos2(rect.left() + 4.0, rect.top() + 6.0),
            Vec2::new(2.5, rect.height() - 12.0),
        );
        ui.painter().rect_filled(bar, Rounding::same(2.0), p.accent);
    }
    if count > 0 {
        ui.painter().text(
            pos2(rect.right() - 10.0, rect.center().y),
            Align2::RIGHT_CENTER,
            count.to_string(),
            theme::font(theme::font_size::CAPTION, theme::mono()),
            p.faint,
        );
    }
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp
}

// ------------------------------------------------------------------ favorites

fn favorites_panel(app: &mut NexusApp, ui: &mut Ui) {
    let p = app.palette.clone();
    ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            panel_header(app, ui, "Favoritos", &p);
            if app.favorites.is_empty() {
                ui.label(
                    RichText::new(
                        "Nenhuma nota favorita ainda. Clique com o botão direito numa nota e escolha \"Favoritar\".",
                    )
                    .font(theme::font(12.0, theme::proportional()))
                    .color(p.muted),
                );
                return;
            }
            let nav = widgets::ListNav::new("nexus.sidebar.favorites");
            let (selected, activate) = nav.handle(ui, app.favorites.len());
            let focused = nav.focused(ui);

            // Defer mutations so we can iterate the favorites by reference
            // instead of cloning the whole vector every frame.
            let mut to_open: Option<String> = None;
            let mut to_unfavorite: Option<String> = None;
            for (i, rel) in app.favorites.iter().enumerate() {
                let active = app
                    .active
                    .and_then(|i| app.tabs.get(i))
                    .map(|t| t.rel == *rel)
                    .unwrap_or(false);
                let title = widgets::note_title(rel);
                let (row, star) = widgets::list_row_trailing_focused(
                    ui,
                    &title,
                    Some(rel),
                    active,
                    focused && i == selected,
                    Icon::StarFilled,
                    &p,
                );
                if row.clicked() {
                    nav.select(ui, i);
                    to_open = Some(rel.clone());
                }
                if star.clicked() {
                    nav.select(ui, i);
                    to_unfavorite = Some(rel.clone());
                }
                if focused && i == selected {
                    ui.scroll_to_rect(row.rect, None);
                }
            }
            if activate {
                if let Some(rel) = app.favorites.get(selected) {
                    to_open = Some(rel.clone());
                }
            }
            if let Some(rel) = to_open {
                app.open_note(&rel);
            }
            if let Some(rel) = to_unfavorite {
                app.toggle_favorite(&rel);
            }
        });
}

// ------------------------------------------------------------------ tags

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct TagRevision {
    index_ptr: usize,
    dirty: Option<Instant>,
    entries_len: usize,
}

#[derive(Clone)]
struct TagCache {
    revision: TagRevision,
    rows: Arc<Vec<TagRow>>,
}

/// Pre-formatted row; `all_tags()` and the per-tag allocations run only when
/// the index revision changes.
struct TagRow {
    tag: String,
    label: String,
    count_label: String,
}

fn tag_revision(app: &NexusApp) -> Option<TagRevision> {
    let index = app.index.as_ref()?;
    Some(TagRevision {
        index_ptr: index as *const _ as usize,
        dirty: index.index_dirty_at,
        entries_len: index.entries.len(),
    })
}

fn tag_rows(app: &NexusApp, ui: &Ui) -> Arc<Vec<TagRow>> {
    let Some(revision) = tag_revision(app) else {
        return Arc::new(Vec::new());
    };
    let id = Id::new(TAG_ROWS_ID);
    ui.memory_mut(|m| {
        if let Some(cache) = m.data.get_temp::<TagCache>(id) {
            if cache.revision == revision {
                return Arc::clone(&cache.rows);
            }
        }
        let tags = app.index.as_ref().map(|i| i.all_tags()).unwrap_or_default();
        let rows: Vec<TagRow> = tags
            .into_iter()
            .map(|(tag, count)| TagRow {
                label: format!("#{tag}"),
                count_label: format!("{count} nota(s)"),
                tag,
            })
            .collect();
        let rows = Arc::new(rows);
        m.data.insert_temp(
            id,
            TagCache {
                revision,
                rows: Arc::clone(&rows),
            },
        );
        rows
    })
}

fn tags_panel(app: &mut NexusApp, ui: &mut Ui) {
    let p = app.palette.clone();
    let rows = tag_rows(app, ui);
    ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            panel_header(app, ui, "Tags", &p);
            if app.index.is_none() {
                ui.label(
                    RichText::new("Indexando o vault…")
                        .font(theme::font(12.0, theme::proportional()))
                        .color(p.faint),
                );
                return;
            }
            if rows.is_empty() {
                ui.label(
                    RichText::new(
                        "Sem tags ainda. Escreva #assunto numa nota ou tags no cabeçalho YAML.",
                    )
                    .font(theme::font(12.0, theme::proportional()))
                    .color(p.muted),
                );
                return;
            }
            let nav = widgets::ListNav::new("nexus.sidebar.tags");
            let (selected, activate) = nav.handle(ui, rows.len());
            let focused = nav.focused(ui);

            let mut pending_tag: Option<String> = None;
            for (i, row) in rows.iter().enumerate() {
                let resp = widgets::list_row_focused(
                    ui,
                    &row.label,
                    Some(&row.count_label),
                    false,
                    focused && i == selected,
                    &p,
                );
                if resp.clicked() {
                    nav.select(ui, i);
                    pending_tag = Some(row.tag.clone());
                }
                if focused && i == selected {
                    ui.scroll_to_rect(resp.rect, None);
                }
            }
            if activate {
                if let Some(row) = rows.get(selected) {
                    pending_tag = Some(row.tag.clone());
                }
            }
            if let Some(tag) = pending_tag {
                app.sidebar = Sidebar::Search;
                app.note_search_query(&format!("#{tag}"));
                app.search_focus = true;
            }
        });
}

// ------------------------------------------------------------------ today

fn today_panel(app: &mut NexusApp, ui: &mut Ui) {
    let p = app.palette.clone();
    ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            panel_header(app, ui, "Hoje", &p);
            let key = nexus_storage::vault::today_key();
            ui.label(
                RichText::new(&key)
                    .font(theme::font(13.0, theme::semibold()))
                    .color(p.text),
            );
            ui.add_space(8.0);
            if widgets::primary_button(ui, "Nota de hoje", &p).clicked() {
                app.run_command(Command::DailyNote);
            }
            ui.add_space(14.0);
            widgets::section_label(ui, "Recentes", &p);
            ui.add_space(4.0);
            if app.recent_notes.is_empty() {
                ui.label(
                    RichText::new("As notas abertas aparecem aqui.")
                        .font(theme::font(12.0, theme::proportional()))
                        .color(p.muted),
                );
            }
            let items = app.recent_notes.len().min(8);
            let nav = widgets::ListNav::new("nexus.sidebar.today.recents");
            let (selected, activate) = nav.handle(ui, items);
            let focused = nav.focused(ui);

            // Iterate by reference; defer the mutation until after the loop.
            let mut to_open: Option<String> = None;
            for (i, rel) in app.recent_notes.iter().take(8).enumerate() {
                let active = app
                    .active
                    .and_then(|i| app.tabs.get(i))
                    .map(|t| t.rel == *rel)
                    .unwrap_or(false);
                let row = widgets::list_row_focused(
                    ui,
                    &widgets::note_title(rel),
                    Some(rel),
                    active,
                    focused && i == selected,
                    &p,
                );
                if row.clicked() {
                    nav.select(ui, i);
                    to_open = Some(rel.clone());
                }
                if focused && i == selected {
                    ui.scroll_to_rect(row.rect, None);
                }
            }
            if activate {
                if let Some(rel) = app.recent_notes.get(selected) {
                    to_open = Some(rel.clone());
                }
            }
            if let Some(rel) = to_open {
                app.open_note(&rel);
            }
        });
}

// ------------------------------------------------------------------ tasks

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct TaskRevision {
    stamp: Option<Instant>,
    len: usize,
}

#[derive(Clone)]
struct TaskCache {
    revision: TaskRevision,
    rows: Arc<Vec<TaskRow>>,
}

struct TaskRow {
    rel: String,
    line: usize,
    done: bool,
    text: String,
    /// Pre-formatted "em {note_title}" secondary label.
    secondary: String,
    priority: Option<u8>,
    due: Option<String>,
    project: Option<String>,
}

fn task_rows(app: &NexusApp, ui: &Ui) -> Arc<Vec<TaskRow>> {
    let revision = TaskRevision {
        stamp: app.tasks_stamp,
        len: app.tasks.len(),
    };
    let id = Id::new(TASK_ROWS_ID);
    ui.memory_mut(|m| {
        if let Some(cache) = m.data.get_temp::<TaskCache>(id) {
            if cache.revision == revision {
                return Arc::clone(&cache.rows);
            }
        }
        let rows: Vec<TaskRow> = app
            .tasks
            .iter()
            .map(|task| TaskRow {
                rel: task.rel.clone(),
                line: task.line,
                done: task.done,
                text: task.text.clone(),
                secondary: format!("em {}", task.note_title),
                priority: task.priority,
                due: task.due.clone(),
                project: task.project.clone(),
            })
            .collect();
        let rows = Arc::new(rows);
        m.data.insert_temp(
            id,
            TaskCache {
                revision,
                rows: Arc::clone(&rows),
            },
        );
        rows
    })
}

/// Distinct project names in the current task list, ordered
/// case-insensitively; two names differing only in case collapse into one
/// entry (the first form seen).
fn distinct_projects(tasks: &[TaskRow]) -> Vec<String> {
    let mut seen: Vec<String> = Vec::new();
    for name in tasks.iter().filter_map(|task| task.project.as_ref()) {
        let lower = name.to_lowercase();
        if !seen.iter().any(|existing| existing.to_lowercase() == lower) {
            seen.push(name.clone());
        }
    }
    seen.sort_by_key(|name| name.to_lowercase());
    seen
}

/// Compact segmented filters for the Tasks panel (transient state).
fn task_filter_controls(app: &mut NexusApp, ui: &mut Ui, projects: &[String]) {
    let font = theme::font(10.5, theme::proportional());
    let small = |text: &str| RichText::new(text).font(font.clone());
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        let priority = app.tasks_priority;
        egui::ComboBox::from_id_salt("tasks_filter_priority")
            .selected_text(small(match priority {
                TaskPriorityFilter::All => "Prioridade: Todas",
                TaskPriorityFilter::High => "Prioridade: Alta",
                TaskPriorityFilter::Medium => "Prioridade: Média",
                TaskPriorityFilter::Low => "Prioridade: Baixa",
                TaskPriorityFilter::Unprioritized => "Prioridade: Sem",
            }))
            .width(96.0)
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut app.tasks_priority, TaskPriorityFilter::All, "Todas");
                ui.selectable_value(&mut app.tasks_priority, TaskPriorityFilter::High, "Alta");
                ui.selectable_value(&mut app.tasks_priority, TaskPriorityFilter::Medium, "Média");
                ui.selectable_value(&mut app.tasks_priority, TaskPriorityFilter::Low, "Baixa");
                ui.selectable_value(
                    &mut app.tasks_priority,
                    TaskPriorityFilter::Unprioritized,
                    "Sem prioridade",
                );
            });
        let project = app.tasks_project.clone();
        let project_label = match &project {
            Some(name) => format!("Projeto: {name}"),
            None => "Projeto: Todos".to_string(),
        };
        egui::ComboBox::from_id_salt("tasks_filter_project")
            .selected_text(small(&project_label))
            .width(110.0)
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut app.tasks_project, None, "Todos");
                for name in projects {
                    ui.selectable_value(&mut app.tasks_project, Some(name.clone()), name);
                }
            });
        let due = app.tasks_due;
        egui::ComboBox::from_id_salt("tasks_filter_due")
            .selected_text(small(match due {
                TaskDueFilter::All => "Prazo: Todas",
                TaskDueFilter::Overdue => "Prazo: Vencidas",
                TaskDueFilter::Today => "Prazo: Hoje",
                TaskDueFilter::Without => "Prazo: Sem prazo",
            }))
            .width(90.0)
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut app.tasks_due, TaskDueFilter::All, "Todas");
                ui.selectable_value(&mut app.tasks_due, TaskDueFilter::Overdue, "Vencidas");
                ui.selectable_value(&mut app.tasks_due, TaskDueFilter::Today, "Hoje");
                ui.selectable_value(&mut app.tasks_due, TaskDueFilter::Without, "Sem prazo");
            });
        ui.checkbox(&mut app.tasks_show_done, "Mostrar concluídas")
            .on_hover_text("Mostra as tarefas concluídas por cima dos filtros");
    });
}

fn tasks_panel(app: &mut NexusApp, ui: &mut Ui) {
    let p = app.palette.clone();
    let rows = task_rows(app, ui);
    ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            panel_header(app, ui, "Tarefas", &p);

            if app.index.is_none() {
                ui.label(
                    RichText::new("Indexando o vault…")
                        .font(theme::font(12.0, theme::proportional()))
                        .color(p.faint),
                );
                return;
            }
            if app.tasks.is_empty() {
                ui.label(
                    RichText::new(
                        "Nenhuma tarefa. Escreva “- [ ] algo” numa nota e ela aparece aqui.",
                    )
                    .font(theme::font(12.0, theme::proportional()))
                    .color(p.muted),
                );
                return;
            }

            let projects = distinct_projects(&rows);
            task_filter_controls(app, ui, &projects);

            // Filter + order is a pure function over the task list; the row
            // cache stays untouched, so switching filters never serves a
            // stale line. Indices map 1:1 onto `rows`.
            let criteria = TaskFilter {
                priority: app.tasks_priority,
                project: app.tasks_project.clone(),
                due: app.tasks_due,
                show_done: app.tasks_show_done,
                today: nexus_storage::vault::today_key(),
            };
            let shown = filter_sort_tasks(&app.tasks, &criteria);

            let total = rows.len();
            let done_count = rows.iter().filter(|t| t.done).count();
            ui.label(
                RichText::new(format!("{done_count} de {total} concluídas"))
                    .font(theme::font(10.5, theme::proportional()))
                    .color(p.faint),
            );
            ui.add_space(6.0);

            if shown.is_empty() {
                ui.label(
                    RichText::new("Nenhuma tarefa neste filtro.")
                        .font(theme::font(12.0, theme::proportional()))
                        .color(p.muted),
                );
                return;
            }

            let today = criteria.today;
            // Only tasks actually on screen are selectable.
            let visible: Vec<usize> = (0..shown.len()).collect();
            let nav = widgets::ListNav::new("nexus.sidebar.tasks");
            let (selected, activate) = nav.handle(ui, visible.len());
            let focused = nav.focused(ui);

            // Row data is cached; mutations are applied after the render pass
            // so the rows can be borrowed instead of cloned every frame.
            let mut toggle: Option<(String, usize)> = None;
            let mut open: Option<(String, usize)> = None;
            for (slot, &idx) in visible.iter().enumerate() {
                let task = &rows[shown[idx]];
                let width = ui.available_width();
                let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, 40.0), Sense::click());
                let fill = if resp.hovered() {
                    p.hover
                } else {
                    Color32::TRANSPARENT
                };
                if fill != Color32::TRANSPARENT {
                    ui.painter().rect_filled(rect, Rounding::same(6.0), fill);
                }
                if focused && slot == selected {
                    ui.painter().rect_stroke(
                        rect.shrink(1.0),
                        Rounding::same(6.0),
                        Stroke::new(1.5_f32, p.accent),
                    );
                    ui.scroll_to_rect(rect, None);
                }
                let cb_rect = egui::Rect::from_min_size(
                    pos2(rect.left() + 10.0, rect.center().y - 8.0),
                    Vec2::splat(16.0),
                );
                let mut checked = task.done;
                let cb = ui.put(cb_rect, egui::Checkbox::new(&mut checked, ""));
                if cb.changed() && checked != task.done {
                    nav.select(ui, slot);
                    toggle = Some((task.rel.clone(), task.line));
                }
                let overdue =
                    !task.done && task.due.as_deref().is_some_and(|day| day < today.as_str());
                let color = if overdue {
                    p.danger
                } else if task.done {
                    p.faint
                } else {
                    p.text
                };
                ui.painter().text(
                    pos2(rect.left() + 34.0, rect.top() + 9.0),
                    Align2::LEFT_TOP,
                    if task.text.is_empty() {
                        "(vazia)"
                    } else {
                        &task.text
                    },
                    theme::font(12.0, theme::medium()),
                    color,
                );
                // Secondary line: "em {nota}" plus metadata badges.
                let mut badges: Vec<String> = Vec::new();
                match task.priority {
                    Some(1) => badges.push("Alta".to_string()),
                    Some(2) => badges.push("Média".to_string()),
                    Some(_) => badges.push("Baixa".to_string()),
                    None => {}
                }
                if overdue {
                    badges.push("Vencida".to_string());
                }
                if let Some(day) = &task.due {
                    badges.push(day.clone());
                }
                if let Some(project) = &task.project {
                    badges.push(format!("#projeto/{project}"));
                }
                let secondary = if badges.is_empty() {
                    task.secondary.clone()
                } else {
                    format!("{} · {}", task.secondary, badges.join(" · "))
                };
                ui.painter().text(
                    pos2(rect.left() + 34.0, rect.top() + 25.0),
                    Align2::LEFT_TOP,
                    &secondary,
                    theme::font(10.0, theme::proportional()),
                    if overdue { p.danger } else { p.faint },
                );
                if resp.clicked() {
                    nav.select(ui, slot);
                    open = Some((task.rel.clone(), task.line));
                }
            }
            if activate {
                if let Some(&idx) = visible.get(selected) {
                    let task = &rows[shown[idx]];
                    toggle = Some((task.rel.clone(), task.line));
                }
            }
            if let Some((rel, line)) = toggle {
                app.toggle_task_any(&rel, line);
            }
            if let Some((rel, line)) = open {
                app.open_note_at(&rel, line);
            }
        });
}

// ------------------------------------------------------------------ context menu

pub fn context_menu(app: &mut NexusApp, ctx: &Context) {
    let Some(state) = app.context_menu.clone() else {
        return;
    };
    let p = app.palette.clone();
    let rel = state.rel.clone();
    let is_dir = state.is_dir;
    let mut acted = false;
    let mut close = false;

    // The menu size is only an estimate (the Area also constrains itself), but
    // it is enough to keep the whole menu on screen when it opens near an edge.
    let items = if is_dir { 2.0_f32 } else { 5.0_f32 };
    let menu_w = 212.0_f32;
    let menu_h = 24.0 + items * 34.0 + (items + 1.0) * 8.0 + 9.0;
    let screen = ctx.screen_rect();
    let min_x = screen.left() + 6.0;
    let min_y = screen.top() + 6.0;
    let max_x = (screen.right() - menu_w - 6.0).max(min_x);
    let max_y = (screen.bottom() - menu_h - 6.0).max(min_y);
    let anchor = egui::pos2(
        state.anchor.x.clamp(min_x, max_x),
        state.anchor.y.clamp(min_y, max_y),
    );

    let area = egui::Area::new(Id::new("nexus_context_menu"))
        .fixed_pos(anchor)
        .order(Order::Foreground)
        .constrain(true)
        .show(ctx, |ui| {
            Frame::none()
                .fill(p.card)
                .stroke(Stroke::new(0.5_f32, p.border_soft))
                .rounding(Rounding::same(10.0))
                .shadow(egui::epaint::Shadow {
                    offset: Vec2::new(0.0, 8.0),
                    blur: 28.0,
                    spread: 2.0,
                    color: Color32::from_black_alpha(if p.dark { 100 } else { 60 }),
                })
                .inner_margin(Margin::same(6.0))
                .show(ui, |ui| {
                    // Fixed content width: an Area starts with the whole screen
                    // available, and a min-width alone lets items stretch to it.
                    ui.set_width(200.0);
                    // First group: primary actions
                    if menu_item(ui, &p, Icon::Pencil, "Renomear", "").clicked() {
                        app.dialog = Some(Dialog::Rename {
                            rel: rel.clone(),
                            is_dir,
                            value: widgets::note_title(&rel),
                        });
                        acted = true;
                    }
                    if !is_dir && menu_item(ui, &p, Icon::Copy, "Duplicar", "").clicked() {
                        app.duplicate_item(&rel);
                        acted = true;
                    }
                    if !is_dir && menu_item(ui, &p, Icon::Link, "Mover…", "").clicked() {
                        app.dialog = Some(Dialog::Move {
                            rel: rel.clone(),
                            is_dir,
                            destination: app.selected_dir.clone(),
                        });
                        acted = true;
                    }
                    if !is_dir {
                        let label = if app.is_favorite(&rel) {
                            "Remover dos favoritos"
                        } else {
                            "Favoritar"
                        };
                        if menu_item(ui, &p, Icon::Star, label, "").clicked() {
                            app.toggle_favorite(&rel);
                            acted = true;
                        }
                    }
                    // Separator
                    ui.add_space(4.0);
                    let width = ui.available_width();
                    let (sep_rect, _) =
                        ui.allocate_exact_size(Vec2::new(width, 1.0), Sense::hover());
                    ui.painter().rect_filled(sep_rect, 0.0, p.border_soft);
                    ui.add_space(4.0);
                    // Destructive action
                    if menu_item(ui, &p, Icon::Trash, "Mover para a lixeira", "").clicked() {
                        app.dialog = Some(Dialog::Trash {
                            rel: rel.clone(),
                            is_dir,
                        });
                        acted = true;
                    }
                });
        });

    // A click only closes the menu when it started after the opening frame and
    // landed outside the menu. The click that opened it is seen again in the
    // same frame, which is why comparing against `opened_at` is required.
    let inside = ctx
        .pointer_latest_pos()
        .map(|pos| area.response.rect.contains(pos))
        .unwrap_or(false);
    let now = ctx.input(|i| i.time);
    let clicked = ctx.input(|i| i.pointer.any_click());
    if clicked && !inside && now > state.opened_at {
        close = true;
    }
    if ctx.input(|i| i.key_pressed(Key::Escape)) {
        close = true;
    }
    if acted || close {
        app.context_menu = None;
    }
}

fn menu_item(ui: &mut Ui, p: &Palette, icon: Icon, label: &str, shortcut: &str) -> egui::Response {
    let width = ui.available_width().max(200.0);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, 34.0), Sense::click());

    // Background with subtle hover state using accent-tinted fill
    if resp.hovered() {
        // Create a soft accent-tinted hover background
        let hover_fill = Color32::from_rgba_unmultiplied(
            p.accent.r(),
            p.accent.g(),
            p.accent.b(),
            12, // very subtle alpha
        );
        ui.painter()
            .rect_filled(rect.shrink(3.0), Rounding::same(6.0), hover_fill);
        // Optional thin accent border on hover
        ui.painter().rect_stroke(
            rect.shrink(3.0),
            Rounding::same(6.0),
            Stroke::new(
                0.5_f32,
                Color32::from_rgba_unmultiplied(p.accent.r(), p.accent.g(), p.accent.b(), 40),
            ),
        );
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }

    // Icon with consistent spacing
    let icon_pos = pos2(rect.left() + 14.0, rect.center().y);
    let icon_color = if resp.hovered() { p.accent } else { p.faint };
    icons::paint_at(ui.painter(), icon_pos, 16.0, icon, icon_color);

    // Label text with slight weight variation on hover
    let text_pos = pos2(rect.left() + 38.0, rect.center().y);
    let text_color = if resp.hovered() { p.strong } else { p.text };
    let font = if resp.hovered() {
        theme::font(12.5, theme::semibold())
    } else {
        theme::font(12.5, theme::medium())
    };
    ui.painter()
        .text(text_pos, Align2::LEFT_CENTER, label, font, text_color);

    // Display shortcut with subtle styling
    if !shortcut.is_empty() {
        let shortcut_pos = pos2(rect.right() - 8.0, rect.center().y);
        ui.painter().text(
            shortcut_pos,
            Align2::RIGHT_CENTER,
            shortcut,
            theme::font(10.5, theme::proportional()),
            p.faint,
        );
    }

    resp
}

// ------------------------------------------------------------------ outline

/// Truncates text with an ellipsis if it exceeds 80 characters.
/// Uses character count, not byte count, for Unicode safety.
fn truncate_heading(text: &str) -> String {
    if text.chars().count() > 80 {
        format!("{}…", text.chars().take(77).collect::<String>())
    } else {
        text.to_string()
    }
}

fn outline_panel(app: &mut NexusApp, ui: &mut Ui) {
    let p = app.palette.clone();
    ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            panel_header(app, ui, "Estrutura", &p);

            // No active tab: show empty state
            let Some(rel) = app.active_tab().map(|t| t.rel.clone()) else {
                ui.label(
                    RichText::new("Nenhuma nota aberta")
                        .font(theme::font(12.0, theme::proportional()))
                        .color(p.muted),
                );
                ui.label(
                    RichText::new("Abra uma nota para ver seus títulos.")
                        .font(theme::font(12.0, theme::proportional()))
                        .color(p.muted),
                );
                return;
            };

            // Get headings from the index
            let Some(entry) = app.index.as_ref().and_then(|i| i.get(&rel)) else {
                ui.label(
                    RichText::new("Nenhuma nota aberta")
                        .font(theme::font(12.0, theme::proportional()))
                        .color(p.muted),
                );
                ui.label(
                    RichText::new("Abra uma nota para ver seus títulos.")
                        .font(theme::font(12.0, theme::proportional()))
                        .color(p.muted),
                );
                return;
            };

            let headings = &entry.headings;

            if headings.is_empty() {
                ui.label(
                    RichText::new("Sem títulos nesta nota.")
                        .font(theme::font(12.0, theme::proportional()))
                        .color(p.muted),
                );
                return;
            }

            // Navigate headings with keyboard
            let nav = widgets::ListNav::new("nexus.sidebar.outline");
            let (selected, activate) = nav.handle(ui, headings.len());
            let focused = nav.focused(ui);

            let mut jump_to: Option<usize> = None;

            for (i, heading) in headings.iter().enumerate() {
                let indent = (heading.level.saturating_sub(1) as f32) * 14.0;
                let width = ui.available_width() - indent;
                let width = width.max(0.0);
                let height = 28.0;
                let (rect, mut resp) =
                    ui.allocate_exact_size(Vec2::new(width, height), Sense::click());

                let fill = if resp.hovered() {
                    p.hover
                } else {
                    Color32::TRANSPARENT
                };
                if fill != Color32::TRANSPARENT {
                    ui.painter().rect_filled(rect, Rounding::same(6.0), fill);
                }
                if focused && i == selected {
                    widgets::focus_ring(ui, rect, &p);
                }

                // Font by heading level
                let (font, color) = match heading.level {
                    1 => (theme::font(13.0, theme::semibold()), p.strong),
                    2 => (theme::font(12.5, theme::medium()), p.text),
                    _ => (theme::font(12.0, theme::proportional()), p.text),
                };

                // Truncate text with ellipsis if needed (count chars, not bytes for Unicode safety)
                let text = truncate_heading(&heading.text);

                ui.painter().text(
                    pos2(rect.left() + indent + 4.0, rect.center().y - 7.0),
                    Align2::LEFT_CENTER,
                    &text,
                    font,
                    color,
                );

                // Tooltip on hover with full text
                let resp_rect = resp.rect;
                if resp.hovered() && heading.text.chars().count() > 80 {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                    resp = resp.on_hover_text(&heading.text);
                }

                if resp.clicked() || (activate && i == selected) {
                    nav.select(ui, i);
                    jump_to = Some(heading.line);
                }

                if focused && i == selected {
                    ui.scroll_to_rect(resp_rect, None);
                }
            }

            if let Some(line) = jump_to {
                app.open_note_at(&rel, line);
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node(name: &str, rel: &str, is_dir: bool, children: Vec<TreeNode>) -> TreeNode {
        TreeNode {
            name: name.to_string(),
            rel: rel.to_string(),
            is_dir,
            children,
        }
    }

    fn sample_tree() -> Vec<TreeNode> {
        vec![
            node(
                "A",
                "A",
                true,
                vec![
                    node("a1", "A/a1.md", false, Vec::new()),
                    node("a2", "A/a2.md", false, Vec::new()),
                ],
            ),
            node(
                "B",
                "B",
                true,
                vec![node("b1", "B/b1.md", false, Vec::new())],
            ),
            node("root", "root.md", false, Vec::new()),
        ]
    }

    fn visible(tree: &[TreeNode], expanded: &[&str]) -> Vec<(String, usize)> {
        let expanded: HashSet<String> = expanded.iter().map(|s| (*s).to_string()).collect();
        let mut flat = Vec::new();
        flatten_tree(tree, &expanded, 0, &mut flat);
        flat.into_iter()
            .map(|row| (row.node.rel.clone(), row.depth))
            .collect()
    }

    #[test]
    fn flatten_only_expands_visible_directories() {
        let tree = sample_tree();
        assert_eq!(
            visible(&tree, &[]),
            vec![
                ("A".to_string(), 0),
                ("B".to_string(), 0),
                ("root.md".to_string(), 0),
            ]
        );
        assert_eq!(
            visible(&tree, &["A"]),
            vec![
                ("A".to_string(), 0),
                ("A/a1.md".to_string(), 1),
                ("A/a2.md".to_string(), 1),
                ("B".to_string(), 0),
                ("root.md".to_string(), 0),
            ]
        );
        assert_eq!(
            visible(&tree, &["A", "B"]),
            vec![
                ("A".to_string(), 0),
                ("A/a1.md".to_string(), 1),
                ("A/a2.md".to_string(), 1),
                ("B".to_string(), 0),
                ("B/b1.md".to_string(), 1),
                ("root.md".to_string(), 0),
            ]
        );
    }

    #[test]
    fn revision_signatures_detect_rename_and_swapped_expansion() {
        let tree = sample_tree();
        let base = tree_signature(&tree);
        let mut renamed = sample_tree();
        renamed[0].children[0].name = "renamed".to_string();
        assert_ne!(base, tree_signature(&renamed));

        let a: HashSet<String> = ["A".to_string()].into_iter().collect();
        let b: HashSet<String> = ["B".to_string()].into_iter().collect();
        assert_ne!(expanded_signature(&a), expanded_signature(&b));
        let a_again: HashSet<String> = ["A".to_string()].into_iter().collect();
        assert_eq!(expanded_signature(&a), expanded_signature(&a_again));
    }

    #[test]
    fn truncate_heading_keeps_short_text_unchanged() {
        let short = "This is a short heading";
        assert_eq!(truncate_heading(short), short);
    }

    #[test]
    fn truncate_heading_truncates_at_77_chars_plus_ellipsis() {
        // Create a string with exactly 81 characters
        let long: String = (0..81).map(|_| 'a').collect();
        let result = truncate_heading(&long);
        assert!(result.chars().count() == 78); // 77 chars + "…"
        assert!(result.starts_with("aaaaaaa")); // Should start with 'a's
        assert!(result.ends_with('…'));
    }

    #[test]
    fn truncate_heading_handles_multibyte_unicode_safely() {
        // "café" has 4 chars but 6 bytes in UTF-8
        // Create a string that's 81 Unicode chars but will have more bytes
        let long: String = "áéíóú".repeat(17) + "x"; // 85 chars total
                                                     // This would panic with byte-based slicing
        let result = truncate_heading(&long);
        assert!(result.chars().count() <= 78);
        assert!(result.ends_with('…'));
        // Ensure result is valid UTF-8
        result.chars().count(); // Should not panic
    }
}
