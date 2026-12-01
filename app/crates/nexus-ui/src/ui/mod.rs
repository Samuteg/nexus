pub mod browser;
pub mod completion;
pub mod dialogs;
pub mod editor;
pub mod graph;
pub mod palette;
pub mod right;
pub mod search;
pub mod settings_ui;
pub mod sidebar;
pub mod welcome;
pub mod widgets;

use crate::app::{BrowserMode, Command, NexusApp, SaveState, Screen, Sidebar, ToastKind, ViewMode};
use crate::icons::{self, Icon};
use crate::theme;
use egui::{
    Align, Align2, Color32, Frame, Layout, Margin, Rect, Response, RichText, Rounding, Sense,
    Stroke, TopBottomPanel, Ui, Vec2,
};
use nexus_storage::settings::ThemeMode;
use std::path::PathBuf;

const TOP_BAR_HEIGHT: f32 = 52.0;
const BREADCRUMB_HEIGHT: f32 = 40.0;
/// Icon rails (left ToolRail + far utility strip). Spec: 48–56 px.
const RAIL_WIDTH: f32 = 52.0;
/// Preferred context/right panel width; hard floor when adapting.
const CONTEXT_PREF_MIN: f32 = 285.0;
const CONTEXT_PREF_MAX: f32 = 315.0;
const CONTEXT_HARD_FLOOR: f32 = 220.0;

/// Adaptive min/max for a side panel: prefer the design range, shrink the floor
/// when the remaining budget cannot host both preferred minima and the center.
fn panel_range(budget_max: f32, pref_min: f32, pref_max: f32, hard_floor: f32) -> (f32, f32) {
    let max = budget_max.clamp(hard_floor, pref_max);
    let min = pref_min.min(max).max(hard_floor.min(max));
    (min, max)
}

/// Visible keyboard focus for hand-painted buttons. egui makes any
/// `Sense::click()` widget focusable and activates it on Enter/Space, but only
/// draws a focus ring for its own widgets — custom-painted ones need this.
fn focus_if(ui: &Ui, resp: &Response, rect: Rect, p: &theme::Palette) {
    if resp.has_focus() {
        widgets::focus_ring(ui, rect, p);
    }
}

/// egui has no letter-spacing on `RichText`, so the wordmark is painted one
/// glyph at a time with a fixed tracking — the design calls for it explicitly.
fn letterspaced(
    ui: &Ui,
    text: &str,
    font: egui::FontId,
    color: Color32,
    tracking: f32,
    origin: egui::Pos2,
) {
    let painter = ui.painter();
    let mut x = origin.x;
    for ch in text.chars() {
        let galley = painter.layout_no_wrap(ch.to_string(), font.clone(), color);
        let width = galley.size().x;
        let height = galley.rect.height();
        painter.galley(egui::pos2(x, origin.y - height * 0.5), galley, color);
        x += width + tracking;
    }
}

/// Brand tile: a rounded violet square with a white "N", as in the reference.
fn brand_mark(ui: &mut Ui, p: &theme::Palette) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(32.0), Sense::click());
    if resp.hovered() {
        ui.painter().rect_filled(rect, Rounding::same(7.0), p.hover);
    }
    ui.painter().rect_filled(
        rect.shrink(1.0),
        Rounding::same(7.0),
        theme::tokens::PRIMARY,
    );
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        "N",
        theme::font(theme::font_size::BUTTON, theme::semibold()),
        Color32::WHITE,
    );
    focus_if(ui, &resp, rect, p);
    resp
}

pub fn root(app: &mut NexusApp, ctx: &egui::Context) {
    match app.screen {
        Screen::Welcome => {
            egui::CentralPanel::default().show(ctx, |ui| {
                welcome::show(app, ui);
            });
        }
        Screen::Workspace => workspace(app, ctx),
    }
    palette::show(app, ctx);
    browser::show(app, ctx);
    dialogs::show(app, ctx);
    settings_ui::show(app, ctx);
    sidebar::context_menu(app, ctx);
    toast(app, ctx);
}

fn workspace(app: &mut NexusApp, ctx: &egui::Context) {
    top_bar(app, ctx);
    breadcrumb_bar(app, ctx);
    if app.graph_open {
        graph::prepare(app);
    }

    // Colour32 is Copy: keep the values we need for the panel frames instead
    // of cloning the whole palette every frame (and holding a borrow of app
    // across panels that need &mut app).
    let rail_fill = app.palette.rail;
    let panel_fill = app.palette.panel;
    let border_soft = app.palette.border_soft;
    let bg = app.palette.bg;

    // Far-right utility rail: present in every workspace view (editor, graph,
    // search), mirroring the reference shell.
    egui::SidePanel::right("far_rail")
        .exact_width(RAIL_WIDTH)
        .resizable(false)
        .frame(
            Frame::none()
                .fill(rail_fill)
                .stroke(Stroke::new(1.0_f32, border_soft))
                .inner_margin(Margin::symmetric(5.0, 8.0)),
        )
        .show(ctx, |ui| far_rail(app, ui));

    TopBottomPanel::bottom("status_bar")
        .exact_height(28.0)
        .frame(
            Frame::none()
                .fill(rail_fill)
                .stroke(Stroke::new(1.0_f32, border_soft))
                .inner_margin(Margin::symmetric(12.0, 0.0)),
        )
        .show(ctx, |ui| status_bar(app, ui));

    let panel = egui::SidePanel::left("tool_rail")
        .exact_width(RAIL_WIDTH)
        .resizable(false)
        .frame(
            Frame::none()
                .fill(rail_fill)
                .stroke(Stroke::new(1.0_f32, border_soft))
                .inner_margin(Margin::symmetric(5.0, 8.0)),
        );
    panel.show(ctx, |ui| rail(app, ui));

    // The file explorer is a real shell column, separate from the narrow tool
    // rail and from the contextual panel on the right. Search, favourites and
    // tasks remain modes of the right panel; the tree stays available here.
    let screen_w = ctx.screen_rect().width();
    let show_files = app.left_open && screen_w >= theme::SIDEBAR_BREAKPOINT;
    let show_right = app.right_open && screen_w >= theme::RIGHT_BREAKPOINT;
    if show_files {
        let left = egui::SidePanel::left("file_sidebar")
            .resizable(true)
            .default_width(app.left_width.clamp(245.0, 270.0))
            .width_range(245.0..=270.0)
            .frame(
                Frame::none()
                    .fill(panel_fill)
                    .stroke(Stroke::new(1.0_f32, border_soft))
                    .inner_margin(Margin::symmetric(12.0, 8.0)),
            );
        let response = left.show(ctx, |ui| sidebar::show_files(app, ui));
        app.left_width = response.response.rect.width().clamp(245.0, 270.0);
    }

    // Budget the global rails and the optional file sidebar first, then reserve
    // a readable center region for the document or graph canvas.
    let horizontal =
        (screen_w - RAIL_WIDTH * 2.0 - if show_files { app.left_width } else { 0.0 }).max(0.0);
    let center_min = if app.graph_open { 420.0 } else { 360.0 };
    let side_budget = (horizontal - center_min).max(0.0);
    let (right_min, right_max) = panel_range(
        side_budget,
        CONTEXT_PREF_MIN,
        CONTEXT_PREF_MAX,
        CONTEXT_HARD_FLOOR,
    );

    if show_right {
        let default_right = app
            .right_width
            .clamp(CONTEXT_PREF_MIN, CONTEXT_PREF_MAX)
            .clamp(right_min, right_max);
        let right = egui::SidePanel::right("right_panel")
            .resizable(true)
            .default_width(default_right)
            .width_range(right_min..=right_max.max(right_min))
            .frame(
                Frame::none()
                    .fill(panel_fill)
                    .stroke(Stroke::new(1.0_f32, border_soft))
                    .inner_margin(Margin::symmetric(12.0, 8.0)),
            );
        let response = right.show(ctx, |ui| {
            if app.graph_open {
                graph::show_inspector(app, ui);
            } else if matches!(app.sidebar, Sidebar::Connections | Sidebar::Files) {
                right::show(app, ui);
            } else {
                sidebar::show(app, ui);
            }
        });
        let width = response.response.rect.width();
        if width <= right_max {
            app.right_width = width;
        }
    }

    egui::CentralPanel::default()
        .frame(Frame::none().fill(if app.graph_open { bg } else { app.palette.bg }))
        .show(ctx, |ui| {
            if app.graph_open {
                graph::show(app, ui);
            } else {
                editor::show(app, ui);
            }
        });
}

fn top_bar(app: &mut NexusApp, ctx: &egui::Context) {
    let p = app.palette.clone();
    let mut action: Option<TopAction> = None;
    let vault_name = app
        .vault
        .as_ref()
        .map(|v| v.name.clone())
        .unwrap_or_else(|| "Sem vault".to_string());
    let vault_root = app.vault.as_ref().map(|v| v.root.display().to_string());
    let current_root = app.vault.as_ref().map(|v| v.root.clone());
    let recent: Vec<PathBuf> = {
        let mut seen = std::collections::HashSet::new();
        app.settings
            .recent_vaults
            .iter()
            .map(PathBuf::from)
            .filter(|path| seen.insert(path.clone()))
            .take(6)
            .collect()
    };
    let (save_label, save_color) = match &app.save_state {
        SaveState::Saved => ("Salvo localmente", p.positive),
        SaveState::Dirty => ("Não salvo", p.warning),
        SaveState::Saving => ("Salvando…", p.muted),
        SaveState::Error(_) => ("Erro ao salvar", p.danger),
    };

    TopBottomPanel::top("top_bar")
        .exact_height(TOP_BAR_HEIGHT)
        .frame(
            Frame::none()
                .fill(p.panel)
                .stroke(Stroke::new(1.0_f32, p.border_soft))
                .inner_margin(Margin::symmetric(16.0, 0.0)),
        )
        .show(ctx, |ui| {
            let height = ui.available_height();
            let full = ui.available_width();
            let left_w = 360.0_f32.min(full * 0.48);
            let right_w = 240.0_f32.min(full * 0.30);
            let center_w = (full - left_w - right_w).max(0.0);

            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 0.0;

                // ------------------------------------------------- brand
                ui.allocate_ui_with_layout(
                    Vec2::new(left_w, height),
                    Layout::left_to_right(Align::Center),
                    |ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        if brand_mark(ui, &p).on_hover_text("Início").clicked() {
                            action = Some(TopAction::Home);
                        }
                        let (word_rect, word_resp) =
                            ui.allocate_exact_size(Vec2::new(96.0, height), Sense::click());
                        letterspaced(
                            ui,
                            "NEXUS",
                            theme::font(theme::font_size::BUTTON, theme::semibold()),
                            p.strong,
                            2.0,
                            egui::pos2(word_rect.left(), word_rect.center().y),
                        );
                        focus_if(ui, &word_resp, word_rect, &p);
                        if word_resp.on_hover_text("Início").clicked() {
                            action = Some(TopAction::Home);
                        }

                        ui.add_space(24.0);

                        // --------------------------------------- vault selector
                        let width = (left_w - 170.0).clamp(110.0, 180.0);
                        let (rect, resp) =
                            ui.allocate_exact_size(Vec2::new(width, 32.0), Sense::click());
                        let hovered = resp.hovered();
                        ui.painter().rect_filled(
                            rect,
                            Rounding::same(7.0),
                            if hovered {
                                p.hover
                            } else {
                                Color32::TRANSPARENT
                            },
                        );
                        focus_if(ui, &resp, rect, &p);
                        ui.painter().text(
                            egui::pos2(rect.left() + 4.0, rect.center().y),
                            Align2::LEFT_CENTER,
                            short(&vault_name, 18),
                            theme::font(theme::font_size::BUTTON, theme::medium()),
                            p.strong,
                        );
                        icons::paint_at(
                            ui.painter(),
                            egui::pos2(rect.right() - 8.0, rect.center().y),
                            10.0,
                            Icon::ChevronDown,
                            p.muted,
                        );
                        if hovered {
                            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                        }
                        if resp.clicked() {
                            ui.memory_mut(|m| m.toggle_popup(vault_popup_id()));
                        }

                        egui::popup::popup_below_widget(
                            ui,
                            vault_popup_id(),
                            &resp,
                            egui::popup::PopupCloseBehavior::CloseOnClick,
                            |ui| {
                                ui.set_min_width(250.0);
                                ui.add_space(2.0);
                                ui.label(
                                    RichText::new("VAULTS RECENTES")
                                        .font(theme::font(
                                            theme::font_size::MICRO,
                                            theme::semibold(),
                                        ))
                                        .color(p.faint),
                                );
                                ui.add_space(4.0);
                                if recent.is_empty() {
                                    ui.label(
                                        RichText::new("Nenhum vault recente")
                                            .font(theme::font(
                                                theme::font_size::CAPTION,
                                                theme::proportional(),
                                            ))
                                            .color(p.muted),
                                    );
                                }
                                for path in &recent {
                                    let name = path
                                        .file_name()
                                        .and_then(|n| n.to_str())
                                        .unwrap_or("Vault");
                                    let current =
                                        current_root.as_ref().is_some_and(|root| root == path);
                                    let item = ui.selectable_label(
                                        current,
                                        RichText::new(short(name, 30)).font(theme::font(
                                            theme::font_size::CAPTION,
                                            theme::proportional(),
                                        )),
                                    );
                                    if item.on_hover_text(path.display().to_string()).clicked()
                                        && !current
                                    {
                                        action = Some(TopAction::OpenVault(path.clone()));
                                    }
                                }
                                ui.separator();
                                if ui
                                    .selectable_label(
                                        false,
                                        RichText::new("Abrir outro vault…").font(theme::font(
                                            theme::font_size::CAPTION,
                                            theme::proportional(),
                                        )),
                                    )
                                    .clicked()
                                {
                                    action = Some(TopAction::BrowseVaults);
                                }
                            },
                        );
                        resp.on_hover_text("Vault atual — clique para trocar");
                        ui.add_space(8.0);
                        if widgets::icon_button(
                            ui,
                            Icon::More,
                            15.0,
                            p.muted,
                            "Mais opções do vault",
                        )
                        .clicked()
                        {
                            action = Some(TopAction::Settings);
                        }
                    },
                );

                // ------------------------------------------------ search
                ui.allocate_ui_with_layout(
                    Vec2::new(center_w, height),
                    Layout::left_to_right(Align::Center),
                    |ui| {
                        if center_w >= 140.0 {
                            let width = (center_w - 24.0).min(460.0);
                            ui.add_space((center_w - width) * 0.5);
                            search_launcher(ui, &p, &mut action, width);
                        }
                    },
                );

                // ------------------------------------------------ right side
                ui.allocate_ui_with_layout(
                    Vec2::new(right_w, height),
                    Layout::right_to_left(Align::Center),
                    |ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;

                        // Profile: "Pessoal" with a violet P avatar.
                        let (rect, resp) =
                            ui.allocate_exact_size(Vec2::splat(32.0), Sense::click());
                        ui.painter().circle_filled(
                            rect.center(),
                            16.0,
                            theme::tokens::PRIMARY_LIGHT,
                        );
                        ui.painter().text(
                            rect.center(),
                            Align2::CENTER_CENTER,
                            "P",
                            theme::font(theme::font_size::CAPTION, theme::semibold()),
                            theme::tokens::PRIMARY,
                        );
                        focus_if(ui, &resp, rect, &p);
                        let tip = vault_root
                            .as_ref()
                            .map(|root| format!("Pessoal · armazenamento local\n{root}"))
                            .unwrap_or_else(|| "Pessoal · armazenamento local".to_string());
                        if resp.on_hover_text(tip).clicked() {
                            action = Some(TopAction::Settings);
                        }
                        ui.add_space(6.0);
                        ui.label(
                            RichText::new("Pessoal")
                                .font(theme::font(theme::font_size::BUTTON, theme::medium()))
                                .color(p.strong),
                        );

                        ui.add_space(10.0);
                        let (rect, _) =
                            ui.allocate_exact_size(Vec2::new(1.0, 18.0), Sense::hover());
                        ui.painter().rect_filled(rect, 0.0, p.border_soft);
                        ui.add_space(10.0);

                        let (rect, save_resp) =
                            ui.allocate_exact_size(Vec2::splat(8.0), Sense::hover());
                        ui.painter().circle_filled(rect.center(), 4.0, save_color);
                        save_resp.on_hover_text(save_label);
                        ui.add_space(6.0);
                        ui.label(
                            RichText::new(save_label)
                                .font(theme::font(theme::font_size::SMALL, theme::proportional()))
                                .color(p.muted),
                        )
                        .on_hover_text(save_label);
                    },
                );
            });
        });

    match action {
        Some(TopAction::Home) => app.run_command(Command::Home),
        Some(TopAction::Search) => app.run_command(Command::Search),
        Some(TopAction::Settings) => app.run_command(Command::Settings),
        Some(TopAction::OpenVault(path)) => app.open_vault(path),
        Some(TopAction::BrowseVaults) => app.open_browser(BrowserMode::Open),
        None => {}
    }
}

enum TopAction {
    Home,
    Search,
    Settings,
    OpenVault(PathBuf),
    BrowseVaults,
}

fn vault_popup_id() -> egui::Id {
    egui::Id::new("nexus_vault_switcher")
}

fn search_launcher(ui: &mut Ui, p: &theme::Palette, action: &mut Option<TopAction>, width: f32) {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, 32.0), Sense::click());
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
    focus_if(ui, &resp, rect, p);
    icons::paint_at(
        ui.painter(),
        egui::pos2(rect.left() + 16.0, rect.center().y),
        14.0,
        Icon::Search,
        p.muted,
    );
    ui.painter().text(
        egui::pos2(rect.left() + 30.0, rect.center().y),
        Align2::LEFT_CENTER,
        "Pesquisar no Vault…",
        theme::font(theme::font_size::CAPTION, theme::proportional()),
        p.faint,
    );

    if width >= 220.0 {
        let galley = ui.painter().layout_no_wrap(
            "Ctrl F".to_string(),
            theme::font(theme::font_size::SMALL, theme::mono()),
            p.faint,
        );
        let pad = Vec2::new(6.0, 2.0);
        let kbd_size = galley.size() + pad * 2.0;
        let kbd_rect = egui::Rect::from_center_size(
            egui::pos2(rect.right() - 12.0 - kbd_size.x * 0.5, rect.center().y),
            kbd_size,
        );
        ui.painter()
            .rect_filled(kbd_rect, Rounding::same(4.0), p.panel);
        ui.painter().rect_stroke(
            kbd_rect,
            Rounding::same(4.0),
            Stroke::new(1.0_f32, p.border_soft),
        );
        ui.painter().galley(kbd_rect.min + pad, galley, p.faint);
    }

    if hovered {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if resp.clicked() {
        *action = Some(TopAction::Search);
    }
    resp.on_hover_text("Pesquisar em todo o vault  Ctrl+F");
}

// ---------------------------------------------------------------- breadcrumbs

enum CrumbAction {
    Root,
    Dir(String),
}

fn breadcrumb_bar(app: &mut NexusApp, ctx: &egui::Context) {
    let p = app.palette.clone();
    let mut action: Option<CrumbAction> = None;
    let vault_name = app
        .vault
        .as_ref()
        .map(|v| v.name.clone())
        .unwrap_or_else(|| "NEXUS".to_string());
    let active = app.active_tab().map(|t| t.rel.clone());
    let selected = app.selected_dir.clone();
    // The breadcrumb bar is a full-width panel, but its trailing controls belong
    // to the editor column. Reserve the right shell columns so the mode toggle
    // never paints under the context panel or the utility rail.
    let right_reserve = RAIL_WIDTH
        + if app.right_open && ctx.screen_rect().width() >= theme::RIGHT_BREAKPOINT {
            app.right_width
        } else {
            0.0
        }
        + 8.0;

    TopBottomPanel::top("breadcrumb_bar")
        .exact_height(BREADCRUMB_HEIGHT)
        .frame(
            Frame::none()
                .fill(p.bg)
                .stroke(Stroke::new(1.0_f32, p.border_soft))
                .inner_margin(Margin::symmetric(16.0, 0.0)),
        )
        .show(ctx, |ui| {
            ui.horizontal_centered(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                let root = crumb(ui, &p, &short(&vault_name, 24), false, true);
                if root.on_hover_text("Raiz do vault").clicked() {
                    action = Some(CrumbAction::Root);
                }

                if let Some(rel) = active.as_deref() {
                    let parts: Vec<&str> = rel.split('/').filter(|s| !s.is_empty()).collect();
                    let mut acc = String::new();
                    for (i, part) in parts.iter().enumerate() {
                        chevron(ui, &p);
                        acc.push_str(part);
                        let is_last = i + 1 == parts.len();
                        let label = if is_last {
                            short(&widgets::note_title(part), 32)
                        } else {
                            short(part, 24)
                        };
                        let resp = crumb(ui, &p, &label, is_last, !is_last);
                        if resp.clicked() && !is_last {
                            action = Some(CrumbAction::Dir(acc.clone()));
                        }
                        acc.push('/');
                    }
                } else if !selected.is_empty() {
                    let parts: Vec<&str> = selected.split('/').filter(|s| !s.is_empty()).collect();
                    let mut acc = String::new();
                    for (i, part) in parts.iter().enumerate() {
                        chevron(ui, &p);
                        acc.push_str(part);
                        let is_last = i + 1 == parts.len();
                        let resp = crumb(ui, &p, &short(part, 24), is_last, !is_last);
                        if resp.clicked() && !is_last {
                            action = Some(CrumbAction::Dir(acc.clone()));
                        }
                        acc.push('/');
                    }
                }

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.add_space(right_reserve);
                    ui.spacing_mut().item_spacing.x = 4.0;
                    if widgets::icon_button(ui, Icon::More, 13.0, p.faint, "Mais ações  Ctrl+P")
                        .clicked()
                    {
                        app.palette_open = true;
                        app.palette_focus = true;
                    }
                    // Segmented Edição | Leitura, as in the reference breadcrumb.
                    let editing = app
                        .active_tab()
                        .map(|tab| tab.mode == ViewMode::Edit)
                        .unwrap_or(false);
                    let (rect, resp) =
                        ui.allocate_exact_size(Vec2::new(128.0, 32.0), Sense::click());
                    ui.painter().rect_filled(rect, Rounding::same(8.0), p.hover);
                    ui.painter().rect_stroke(
                        rect,
                        Rounding::same(8.0),
                        Stroke::new(1.0_f32, p.border),
                    );
                    let half = rect.width() * 0.5;
                    for (label, active, left) in
                        [("Edição", editing, true), ("Leitura", !editing, false)]
                    {
                        let cell = egui::Rect::from_min_size(
                            egui::pos2(
                                if left {
                                    rect.left()
                                } else {
                                    rect.left() + half
                                },
                                rect.top(),
                            ),
                            Vec2::new(half, rect.height()),
                        );
                        if active {
                            ui.painter()
                                .rect_filled(cell.shrink(1.0), Rounding::same(7.0), p.card);
                            ui.painter().rect_stroke(
                                cell.shrink(1.0),
                                Rounding::same(7.0),
                                Stroke::new(1.0_f32, p.border),
                            );
                        }
                        ui.painter().text(
                            cell.center(),
                            Align2::CENTER_CENTER,
                            label,
                            theme::font(
                                theme::font_size::CAPTION,
                                if active {
                                    theme::medium()
                                } else {
                                    theme::proportional()
                                },
                            ),
                            if active { p.strong } else { p.muted },
                        );
                    }
                    focus_if(ui, &resp, rect, &p);
                    if resp.clicked() {
                        app.run_command(Command::ToggleMode);
                    }
                    resp.on_hover_text("Alternar entre edição e leitura  Ctrl+E");
                });
            });
        });

    match action {
        Some(CrumbAction::Root) => {
            app.selected_dir.clear();
            app.sidebar = Sidebar::Files;
            app.right_open = true;
            app.remember_workspace();
        }
        Some(CrumbAction::Dir(dir)) => {
            app.selected_dir = dir;
            app.sidebar = Sidebar::Files;
            app.right_open = true;
            app.remember_workspace();
        }
        None => {}
    }
}

fn crumb(
    ui: &mut Ui,
    p: &theme::Palette,
    text: &str,
    current: bool,
    clickable: bool,
) -> egui::Response {
    let font = theme::font(
        theme::font_size::CAPTION,
        if current {
            theme::medium()
        } else {
            theme::proportional()
        },
    );
    let color = if current { p.strong } else { p.muted };
    let galley = ui.painter().layout_no_wrap(text.to_string(), font, color);
    let pad = Vec2::new(6.0, 3.0);
    let (rect, resp) = ui.allocate_exact_size(galley.size() + pad * 2.0, Sense::hover());
    // Keep the crumb visually small but give it a 32 px tall hit area inside
    // the 40 px breadcrumb bar.
    let resp = if clickable {
        let hit = ui.interact(
            rect.expand2(Vec2::new(2.0, 6.0)),
            resp.id.with("hit"),
            Sense::click(),
        );
        if hit.hovered() {
            ui.painter().rect_filled(rect, Rounding::same(4.0), p.hover);
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        focus_if(ui, &hit, rect, p);
        hit
    } else {
        resp
    };
    ui.painter().galley(rect.min + pad, galley, color);
    resp
}

fn chevron(ui: &mut Ui, p: &theme::Palette) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(12.0), Sense::hover());
    icons::paint_at(
        ui.painter(),
        rect.center(),
        9.0,
        Icon::ChevronRight,
        p.faint,
    );
}

/// Middle-truncation keeps both the start and the end of long names readable.
fn short(text: &str, max: usize) -> String {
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

enum RailAction {
    Home,
    Sidebar(Sidebar),
    Graph,
    ToggleTheme,
    Settings,
}

fn rail(app: &mut NexusApp, ui: &mut Ui) {
    let mut action: Option<RailAction> = None;
    {
        // Paint from a shared borrow, then apply the click once painting is
        // done: no palette clone per frame, no overlapping mutable borrows.
        let p = &app.palette;
        let dark = app.settings.theme == ThemeMode::Dark;
        let (theme_icon, theme_tip) = if dark {
            (Icon::Sun, "Tema claro")
        } else {
            (Icon::Moon, "Tema escuro")
        };
        ui.with_layout(Layout::top_down(Align::Center), |ui| {
            ui.add_space(2.0);
            let (rect, resp) = ui.allocate_exact_size(Vec2::splat(40.0), Sense::click());
            if resp.hovered() {
                ui.painter().rect_filled(rect, Rounding::same(9.0), p.hover);
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            focus_if(ui, &resp, rect, p);
            icons::paint_at(ui.painter(), rect.center(), 22.0, Icon::Logo, p.accent);
            if resp.on_hover_text("NEXUS — início e vaults").clicked() {
                action = Some(RailAction::Home);
            }

            ui.add_space(10.0);
            // Ctrl+/ toggles the single right contextual panel.
            rail_item(
                ui,
                p,
                Icon::Files,
                Sidebar::Files,
                "Mostrar/ocultar arquivos  Ctrl+/",
                app.left_open,
                &mut action,
            );
            rail_item(
                ui,
                p,
                Icon::Search,
                Sidebar::Search,
                "Busca  Ctrl+F",
                app.sidebar == Sidebar::Search && app.right_open,
                &mut action,
            );
            rail_item(
                ui,
                p,
                Icon::Star,
                Sidebar::Favorites,
                "Favoritos",
                app.sidebar == Sidebar::Favorites && app.right_open,
                &mut action,
            );
            rail_item(
                ui,
                p,
                Icon::Hash,
                Sidebar::Tags,
                "Tags",
                app.sidebar == Sidebar::Tags && app.right_open,
                &mut action,
            );
            rail_item(
                ui,
                p,
                Icon::Clock,
                Sidebar::Today,
                "Hoje  Ctrl+Shift+D",
                app.sidebar == Sidebar::Today && app.right_open,
                &mut action,
            );
            rail_item(
                ui,
                p,
                Icon::Check,
                Sidebar::Tasks,
                "Tarefas",
                app.sidebar == Sidebar::Tasks && app.right_open,
                &mut action,
            );

            // Graph is a central-panel view, not a sidebar tab.
            rail_toggle(
                ui,
                p,
                Icon::Network,
                "Grafo  Ctrl+G",
                app.graph_open,
                || action = Some(RailAction::Graph),
            );

            ui.with_layout(Layout::bottom_up(Align::Center), |ui| {
                ui.add_space(6.0);
                if widgets::icon_button(ui, theme_icon, 18.0, p.muted, theme_tip).clicked() {
                    action = Some(RailAction::ToggleTheme);
                }
                ui.add_space(4.0);
                if widgets::icon_button(ui, Icon::Settings, 18.0, p.muted, "Configurações  Ctrl+,")
                    .clicked()
                {
                    action = Some(RailAction::Settings);
                }
                ui.add_space(6.0);
                ui.label(
                    RichText::new("local")
                        .font(theme::font(theme::font_size::TINY, theme::medium()))
                        .color(p.faint),
                );
                ui.add_space(4.0);
                icons::paint_at(
                    ui.painter(),
                    ui.cursor().min + Vec2::new(RAIL_WIDTH * 0.5 - 6.0, 6.0),
                    12.0,
                    Icon::CloudOff,
                    p.faint,
                );
                ui.add_space(14.0);
            });
        });
    }

    match action {
        Some(RailAction::Home) => app.run_command(Command::Home),
        Some(RailAction::Graph) => app.run_command(Command::ToggleGraph),
        Some(RailAction::ToggleTheme) => app.run_command(Command::ToggleTheme),
        Some(RailAction::Settings) => app.run_command(Command::Settings),
        Some(RailAction::Sidebar(target)) => {
            if target == Sidebar::Files {
                app.left_open = !app.left_open;
                app.sidebar = Sidebar::Files;
                app.remember_workspace();
            } else if app.sidebar == target && app.right_open {
                app.right_open = false;
            } else {
                app.sidebar = target;
                app.right_open = true;
                if target == Sidebar::Search {
                    app.search_focus = true;
                }
                app.remember_workspace();
            }
        }
        None => {}
    }
}

const RAIL_HIT: f32 = 40.0;
const RAIL_ICON: f32 = 18.0;

fn rail_item(
    ui: &mut Ui,
    p: &theme::Palette,
    icon: Icon,
    target: Sidebar,
    tip: &str,
    active: bool,
    action: &mut Option<RailAction>,
) {
    rail_toggle(ui, p, icon, tip, active, || {
        *action = Some(RailAction::Sidebar(target));
    });
}

fn rail_toggle(
    ui: &mut Ui,
    p: &theme::Palette,
    icon: Icon,
    tip: &str,
    active: bool,
    on_click: impl FnOnce(),
) {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(RAIL_HIT), Sense::click());
    if active {
        ui.painter()
            .rect_filled(rect, Rounding::same(8.0), p.active);
        let bar = egui::Rect::from_min_size(
            egui::pos2(rect.left() - 5.0, rect.top() + 8.0),
            Vec2::new(2.5, rect.height() - 16.0),
        );
        ui.painter().rect_filled(bar, Rounding::same(2.0), p.accent);
    } else if resp.hovered() {
        ui.painter().rect_filled(rect, Rounding::same(8.0), p.hover);
    }
    focus_if(ui, &resp, rect, p);
    let color = if active || resp.has_focus() {
        p.accent_text
    } else {
        p.muted
    };
    icons::paint_at(ui.painter(), rect.center(), RAIL_ICON, icon, color);
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if resp.on_hover_text(tip).clicked() {
        on_click();
    }
}

/// Slim utility strip on the right edge. Mirrors the reference shell: note,
/// panels, search, filters, calendar, settings, apps and assistant.
fn far_rail(app: &mut NexusApp, ui: &mut Ui) {
    let mut action: Option<Command> = None;
    let mut open_palette = false;
    {
        let p = &app.palette;
        ui.with_layout(Layout::top_down(Align::Center), |ui| {
            ui.add_space(4.0);
            rail_toggle(ui, p, Icon::File, "Nota ativa", !app.graph_open, || {
                app.graph_open = false
            });
            ui.add_space(2.0);
            if widgets::ghost_icon_button(ui, Icon::PanelRight, p, "Painel de conexões  Ctrl+\\")
                .clicked()
            {
                app.sidebar = Sidebar::Connections;
                action = Some(Command::ToggleRight);
            }
            if widgets::ghost_icon_button(ui, Icon::Search, p, "Buscar no vault  Ctrl+F").clicked()
            {
                action = Some(Command::Search);
            }
            if widgets::ghost_icon_button(ui, Icon::Sliders, p, "Grafo e filtros  Ctrl+G").clicked()
            {
                action = Some(Command::ToggleGraph);
            }
            if widgets::ghost_icon_button(ui, Icon::Calendar, p, "Nota de hoje").clicked() {
                action = Some(Command::DailyNote);
            }
            if widgets::ghost_icon_button(ui, Icon::Settings, p, "Configurações  Ctrl+,").clicked()
            {
                action = Some(Command::Settings);
            }
            ui.with_layout(Layout::bottom_up(Align::Center), |ui| {
                ui.add_space(4.0);
                widgets::ghost_icon_button(ui, Icon::Sparkle, p, "Assistente");
                if widgets::ghost_icon_button(ui, Icon::Command, p, "Abrir paleta  Ctrl+P")
                    .clicked()
                {
                    open_palette = true;
                }
                ui.add_space(4.0);
            });
        });
    }
    if open_palette {
        app.palette_open = true;
        app.palette_query.clear();
        app.palette_sel = 0;
    }
    if let Some(command) = action {
        app.run_command(command);
    }
}

fn status_bar(app: &NexusApp, ui: &mut Ui) {
    let p = &app.palette;
    let words = app
        .active_tab()
        .and_then(|t| t.counts_label().split(' ').next())
        .unwrap_or("0");
    let now = nexus_core::clock::now_secs();
    let local = nexus_core::clock::timestamp(now);
    // `timestamp` is "DD/MM/YYYY HH:MM" — keep only the clock for the status strip.
    let clock = local.rsplit(' ').next().unwrap_or("00:00");
    ui.horizontal_centered(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        ui.add_space(2.0);
        ui.label(
            RichText::new(format!("Markdown · {words} palavras · UTF-8"))
                .font(theme::font(theme::font_size::SMALL, theme::proportional()))
                .color(p.muted),
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.add_space(4.0);
            let (label, color, tip, status) = match &app.save_state {
                SaveState::Saved => (
                    "Salvo",
                    p.positive,
                    "Todas as alterações foram salvas.",
                    format!("Autosave ativo · {clock}"),
                ),
                SaveState::Dirty => (
                    "Não salvo",
                    p.warning,
                    "Alterações não salvas — o autosave entra em instantes.",
                    format!("Autosave pendente · {clock}"),
                ),
                SaveState::Saving => (
                    "Salvando…",
                    p.muted,
                    "Gravando a nota no disco.",
                    "Salvando agora…".to_string(),
                ),
                SaveState::Error(err) => (
                    "Erro ao salvar",
                    p.danger,
                    err.as_str(),
                    "Erro ao salvar".to_string(),
                ),
            };
            let (rect, save_resp) = ui.allocate_exact_size(Vec2::splat(9.0), Sense::hover());
            ui.painter().circle_filled(rect.center(), 3.0, color);
            save_resp.on_hover_text(tip);
            ui.add_space(6.0);
            ui.label(
                RichText::new(status)
                    .font(theme::font(theme::font_size::SMALL, theme::proportional()))
                    .color(p.muted),
            )
            .on_hover_text(format!("Autosave: {label}"));
        });
    });
}

fn toast(app: &NexusApp, ctx: &egui::Context) {
    let Some(toast) = &app.toast else {
        return;
    };
    let p = &app.palette;
    let age = toast.at.elapsed().as_secs_f32();
    // Fade-out is a micro-interaction: with reduced motion the toast simply
    // disappears at its deadline instead of animating over the last 0.6 s.
    let alpha = if ctx.style().animation_time == 0.0 {
        if age >= 6.0 {
            0.0
        } else {
            1.0
        }
    } else if age > 5.4 {
        ((6.0 - age) / 0.6).clamp(0.0, 1.0)
    } else {
        1.0
    };
    let (color, icon) = match toast.kind {
        ToastKind::Success => (p.positive, Icon::Check),
        ToastKind::Error => (p.danger, Icon::Warning),
        ToastKind::Info => (p.info, Icon::Info),
        ToastKind::Warning => (p.warning, Icon::Warning),
    };
    let text = toast.text.as_str();
    let detail = toast.detail.as_deref();
    egui::Area::new(egui::Id::new("nexus_toast"))
        .anchor(egui::Align2::RIGHT_BOTTOM, Vec2::new(-18.0, -44.0))
        .order(egui::Order::Foreground)
        .interactable(false)
        .show(ctx, |ui| {
            let frame = Frame::none()
                .fill(p.card.gamma_multiply(alpha))
                .stroke(Stroke::new(1.0_f32, p.border.gamma_multiply(alpha)))
                .rounding(Rounding::same(9.0))
                .shadow(egui::epaint::Shadow {
                    offset: Vec2::new(0.0, 8.0),
                    blur: 24.0,
                    spread: 0.0,
                    color: Color32::from_black_alpha(((alpha * 90.0) as u8).max(10)),
                })
                .inner_margin(Margin::symmetric(13.0, 10.0));
            frame.show(ui, |ui| {
                ui.set_max_width(330.0);
                ui.horizontal(|ui| {
                    icons::paint_at(
                        ui.painter(),
                        ui.cursor().min + Vec2::new(8.0, 10.0),
                        15.0,
                        icon,
                        color.gamma_multiply(alpha),
                    );
                    ui.add_space(16.0);
                    ui.vertical(|ui| {
                        ui.label(
                            RichText::new(text)
                                .font(theme::font(theme::font_size::BUTTON, theme::semibold()))
                                .color(p.strong.gamma_multiply(alpha)),
                        );
                        if let Some(detail) = detail {
                            ui.label(
                                RichText::new(detail)
                                    .font(theme::font(
                                        theme::font_size::CAPTION,
                                        theme::proportional(),
                                    ))
                                    .color(p.muted.gamma_multiply(alpha)),
                            );
                        }
                    });
                });
            });
        });
}
