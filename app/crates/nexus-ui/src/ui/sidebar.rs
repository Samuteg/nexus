use crate::app::{Command, Dialog, NexusApp, Sidebar};
use crate::icons::{self, Icon};
use crate::theme::{self, Palette};
use crate::ui::{search, widgets};
use egui::{
    pos2, Align2, Color32, Context, Frame, Id, Key, Margin, Order, RichText, Rounding, ScrollArea,
    Sense, Stroke, Ui, Vec2,
};
use nexus_storage::vault::TreeNode;

pub fn show(app: &mut NexusApp, ui: &mut Ui) {
    match app.sidebar {
        Sidebar::Files => files_panel(app, ui),
        Sidebar::Search => search::show(app, ui),
        Sidebar::Favorites => favorites_panel(app, ui),
        Sidebar::Tags => tags_panel(app, ui),
        Sidebar::Today => today_panel(app, ui),
        Sidebar::Tasks => tasks_panel(app, ui),
    }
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
                .font(theme::font(10.0, theme::medium()))
                .color(p.muted),
        );
    }
    ui.add_space(6.0);
}

// ------------------------------------------------------------------ files

fn files_panel(app: &mut NexusApp, ui: &mut Ui) {
    let p = app.palette.clone();
    ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            panel_header(app, ui, "ARQUIVOS", &p);

            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(8.0, 0.0);
                if let Some(resp) = widgets::ghost_button_group(
                    ui,
                    &[
                        (Icon::Plus, "Nova nota", "Ctrl+N"),
                        (Icon::FolderOpen, "Nova pasta", ""),
                        (Icon::Clock, "Nota de hoje", "Ctrl+Shift+D"),
                        (Icon::Refresh, "Reindexar", "Ctrl+Shift+R"),
                    ],
                    &p,
                ) {
                    if resp.clicked() {
                        let idx = ui.memory_mut(|m| {
                            m.data
                                .get_temp(Id::new("ghost_btn_idx"))
                                .unwrap_or_default()
                        });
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

            let tree = app
                .vault
                .as_ref()
                .map(|v| v.tree.clone())
                .unwrap_or_default();
            if tree.is_empty() {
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
            tree_rows(app, ui, &tree, 0, &p);
        });
}

fn tree_rows(app: &mut NexusApp, ui: &mut Ui, nodes: &[TreeNode], depth: usize, p: &Palette) {
    for node in nodes {
        let active = !node.is_dir
            && app
                .active
                .and_then(|i| app.tabs.get(i))
                .map(|t| t.rel == node.rel)
                .unwrap_or(false);
        let resp = tree_row(TreeRowArgs {
            ui,
            depth,
            name: &node.name,
            is_dir: node.is_dir,
            expanded: app.expanded.contains(&node.rel),
            active,
            p,
        });
        if node.is_dir {
            if resp.clicked() {
                app.selected_dir = node.rel.clone();
                if app.expanded.contains(&node.rel) {
                    app.expanded.remove(&node.rel);
                } else {
                    app.expanded.insert(node.rel.clone());
                }
            }
            if resp.secondary_clicked() {
                app.selected_dir = node.rel.clone();
                app.context_menu = Some((node.rel.clone(), true));
            }
            if app.expanded.contains(&node.rel) {
                tree_rows(app, ui, &node.children, depth + 1, p);
            }
        } else {
            if resp.clicked() {
                app.open_note(&node.rel);
            }
            if resp.secondary_clicked() {
                app.context_menu = Some((node.rel.clone(), false));
            }
        }
    }
}

struct TreeRowArgs<'a> {
    ui: &'a mut Ui,
    depth: usize,
    name: &'a str,
    is_dir: bool,
    expanded: bool,
    active: bool,
    p: &'a Palette,
}

fn tree_row(args: TreeRowArgs<'_>) -> egui::Response {
    let TreeRowArgs {
        ui,
        depth,
        name,
        is_dir,
        expanded,
        active,
        p,
    } = args;
    let height = 32.0;
    let width = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, height), Sense::click());

    let fill = if active {
        p.active
    } else if resp.hovered() {
        p.hover
    } else {
        Color32::TRANSPARENT
    };

    if fill != Color32::TRANSPARENT {
        let rounding = if depth == 0 {
            Rounding::same(6.0)
        } else {
            Rounding::same(4.0)
        };
        ui.painter().rect_filled(rect.shrink(4.0), rounding, fill);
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
        ui.painter().text(
            pos2(x0 + 32.0, rect.center().y),
            Align2::LEFT_CENTER,
            name,
            theme::font(13.0, theme::medium()),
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
        ui.painter().text(
            pos2(x0 + 26.0, rect.center().y),
            Align2::LEFT_CENTER,
            name,
            theme::font(13.0, theme::medium()),
            text_color,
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
            for rel in app.favorites.clone() {
                let active = app
                    .active
                    .and_then(|i| app.tabs.get(i))
                    .map(|t| t.rel == rel)
                    .unwrap_or(false);
                let title = widgets::note_title(&rel);
                let (row, star) = widgets::list_row_trailing(
                    ui,
                    &title,
                    Some(&rel),
                    active,
                    Icon::StarFilled,
                    &p,
                );
                if row.clicked() {
                    app.open_note(&rel);
                }
                if star.clicked() {
                    app.toggle_favorite(&rel);
                }
            }
        });
}

// ------------------------------------------------------------------ tags

fn tags_panel(app: &mut NexusApp, ui: &mut Ui) {
    let p = app.palette.clone();
    ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            panel_header(app, ui, "Tags", &p);
            let tags = app.index.as_ref().map(|i| i.all_tags()).unwrap_or_default();
            if app.index.is_none() {
                ui.label(
                    RichText::new("Indexando o vault…")
                        .font(theme::font(12.0, theme::proportional()))
                        .color(p.faint),
                );
                return;
            }
            if tags.is_empty() {
                ui.label(
                    RichText::new(
                        "Sem tags ainda. Escreva #assunto numa nota ou tags no cabeçalho YAML.",
                    )
                    .font(theme::font(12.0, theme::proportional()))
                    .color(p.muted),
                );
                return;
            }
            for (tag, count) in tags {
                let row = widgets::list_row(
                    ui,
                    &format!("#{tag}"),
                    Some(&format!("{count} nota(s)")),
                    false,
                    &p,
                );
                if row.clicked() {
                    app.sidebar = Sidebar::Search;
                    app.note_search_query(&format!("#{tag}"));
                    app.search_focus = true;
                }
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
            let recents: Vec<String> = app.recent_notes.iter().take(8).cloned().collect();
            if recents.is_empty() {
                ui.label(
                    RichText::new("As notas abertas aparecem aqui.")
                        .font(theme::font(12.0, theme::proportional()))
                        .color(p.muted),
                );
            }
            for rel in recents {
                let active = app
                    .active
                    .and_then(|i| app.tabs.get(i))
                    .map(|t| t.rel == rel)
                    .unwrap_or(false);
                let row = widgets::list_row(ui, &widgets::note_title(&rel), Some(&rel), active, &p);
                if row.clicked() {
                    app.open_note(&rel);
                }
            }
        });
}

// ------------------------------------------------------------------ tasks

fn tasks_panel(app: &mut NexusApp, ui: &mut Ui) {
    let p = app.palette.clone();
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

            let mut show_done = app.tasks_show_done;
            if ui.checkbox(&mut show_done, "Mostrar concluídas").changed() {
                app.tasks_show_done = show_done;
            }
            ui.add_space(4.0);

            let total = app.tasks.len();
            let done_count = app.tasks.iter().filter(|t| t.done).count();
            ui.label(
                RichText::new(format!("{done_count} de {total} concluídas"))
                    .font(theme::font(10.5, theme::proportional()))
                    .color(p.faint),
            );
            ui.add_space(6.0);

            for task in app.tasks.clone() {
                if task.done && !app.tasks_show_done {
                    continue;
                }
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
                let cb_rect = egui::Rect::from_min_size(
                    pos2(rect.left() + 10.0, rect.center().y - 8.0),
                    Vec2::splat(16.0),
                );
                let mut checked = task.done;
                let cb = ui.put(cb_rect, egui::Checkbox::new(&mut checked, ""));
                if cb.changed() && checked != task.done {
                    app.toggle_task_any(&task.rel, task.line);
                }
                let color = if task.done { p.faint } else { p.text };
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
                ui.painter().text(
                    pos2(rect.left() + 34.0, rect.top() + 25.0),
                    Align2::LEFT_TOP,
                    format!("em {}", task.note_title),
                    theme::font(10.0, theme::proportional()),
                    p.faint,
                );
                if resp.clicked() {
                    app.open_note_at(&task.rel, task.line);
                }
            }
        });
}

// ------------------------------------------------------------------ context menu

pub fn context_menu(app: &mut NexusApp, ctx: &Context) {
    let Some((rel, is_dir)) = app.context_menu.clone() else {
        return;
    };
    let p = app.palette.clone();
    let Some(pos) = ctx.pointer_latest_pos() else {
        app.context_menu = None;
        return;
    };
    let mut keep = true;
    let mut acted = false;
    egui::Area::new(Id::new("nexus_context_menu"))
        .fixed_pos(pos)
        .order(Order::Foreground)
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
                    ui.set_min_width(200.0);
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
                    if ui.input(|i| i.pointer.any_click()) && !ui.ui_contains_pointer() {
                        keep = false;
                    }
                    if ui.input(|i| i.key_pressed(Key::Escape)) {
                        keep = false;
                    }
                });
        });
    if acted || !keep {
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
