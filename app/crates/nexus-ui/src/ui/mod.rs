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

use crate::app::{BrowserMode, Command, NexusApp, SaveState, Screen, Sidebar, ToastKind};
use crate::icons::{self, Icon};
use crate::theme;
use egui::{
    Align, Align2, Color32, Frame, Layout, Margin, Rect, Response, RichText, Rounding, Sense,
    Stroke, TopBottomPanel, Ui, Vec2,
};
use nexus_storage::settings::ThemeMode;
use std::path::PathBuf;

const TOP_BAR_HEIGHT: f32 = 46.0;
const BREADCRUMB_HEIGHT: f32 = 30.0;

/// Visible keyboard focus for hand-painted buttons. egui makes any
/// `Sense::click()` widget focusable and activates it on Enter/Space, but only
/// draws a focus ring for its own widgets — custom-painted ones need this.
fn focus_if(ui: &Ui, resp: &Response, rect: Rect, p: &theme::Palette) {
    if resp.has_focus() {
        widgets::focus_ring(ui, rect, p);
    }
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

    // Colour32 is Copy: keep the values we need for the panel frames instead
    // of cloning the whole palette every frame (and holding a borrow of app
    // across panels that need &mut app).
    let rail_fill = app.palette.rail;
    let panel_fill = app.palette.panel;
    let border_soft = app.palette.border_soft;
    let bg = app.palette.bg;

    TopBottomPanel::bottom("status_bar")
        .exact_height(27.0)
        .frame(
            Frame::none()
                .fill(rail_fill)
                .stroke(Stroke::new(1.0_f32, border_soft))
                .inner_margin(Margin::symmetric(10.0, 0.0)),
        )
        .show(ctx, |ui| status_bar(app, ui));

    let panel = egui::SidePanel::left("rail")
        .exact_width(50.0)
        .resizable(false)
        .frame(
            Frame::none()
                .fill(rail_fill)
                .stroke(Stroke::new(1.0_f32, border_soft))
                .inner_margin(Margin::symmetric(5.0, 8.0)),
        );
    panel.show(ctx, |ui| rail(app, ui));

    // Responsive budget: the editor keeps a usable width instead of collapsing to
    // a few pixels when the window (or the screen) is narrow.
    let screen_w = ctx.screen_rect().width();
    let show_sidebar = app.left_open && screen_w >= theme::SIDEBAR_BREAKPOINT;
    let show_right = app.right_open && screen_w >= theme::RIGHT_BREAKPOINT;
    let budget = (screen_w - 50.0 - 420.0).max(0.0);
    let left_max = budget.clamp(220.0, 430.0);
    let right_max = (budget - app.left_width.min(left_max)).clamp(240.0, 430.0);

    if show_sidebar {
        let sidebar = egui::SidePanel::left("sidebar")
            .resizable(true)
            .default_width(app.left_width)
            .width_range(220.0..=left_max)
            .frame(
                Frame::none()
                    .fill(panel_fill)
                    .stroke(Stroke::new(1.0_f32, border_soft))
                    .inner_margin(Margin::symmetric(10.0, 8.0)),
            );
        let response = sidebar.show(ctx, |ui| sidebar::show(app, ui));
        let width = response.response.rect.width();
        // Only remember widths the person actually chose; a clamped width would
        // otherwise stick after the window grows again.
        if width <= left_max {
            app.left_width = width;
        }
    }

    if show_right {
        let right = egui::SidePanel::right("right_panel")
            .resizable(true)
            .default_width(app.right_width.min(right_max))
            .width_range(240.0..=right_max)
            .frame(
                Frame::none()
                    .fill(panel_fill)
                    .stroke(Stroke::new(1.0_f32, border_soft))
                    .inner_margin(Margin::symmetric(12.0, 8.0)),
            );
        let response = right.show(ctx, |ui| right::show(app, ui));
        let width = response.response.rect.width();
        if width <= right_max {
            app.right_width = width;
        }
    }

    egui::CentralPanel::default()
        .frame(Frame::none().fill(bg))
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
        SaveState::Saved => ("Salvo", p.positive),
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
                .inner_margin(Margin::symmetric(14.0, 0.0)),
        )
        .show(ctx, |ui| {
            let height = ui.available_height();
            let full = ui.available_width();
            let left_w = 280.0_f32.min(full * 0.40);
            let right_w = 300.0_f32.min(full * 0.36);
            let center_w = (full - left_w - right_w).max(0.0);

            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 0.0;

                // ------------------------------------------------- brand
                ui.allocate_ui_with_layout(
                    Vec2::new(left_w, height),
                    Layout::left_to_right(Align::Center),
                    |ui| {
                        ui.spacing_mut().item_spacing.x = 7.0;
                        let (rect, resp) =
                            ui.allocate_exact_size(Vec2::splat(26.0), Sense::click());
                        if resp.hovered() {
                            ui.painter().rect_filled(rect, Rounding::same(6.0), p.hover);
                            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                        }
                        focus_if(ui, &resp, rect, &p);
                        icons::paint_at(ui.painter(), rect.center(), 22.0, Icon::Logo, p.accent);
                        if resp.on_hover_text("Início").clicked() {
                            action = Some(TopAction::Home);
                        }

                        let brand = ui.add(
                            egui::Label::new(
                                RichText::new("NEXUS")
                                    .font(theme::font(theme::font_size::BUTTON, theme::semibold()))
                                    .color(p.strong),
                            )
                            .sense(Sense::click()),
                        );
                        focus_if(ui, &brand, brand.rect, &p);
                        if brand.on_hover_text("Início").clicked() {
                            action = Some(TopAction::Home);
                        }

                        ui.add_space(2.0);
                        let (rect, _) =
                            ui.allocate_exact_size(Vec2::new(1.0, 18.0), Sense::hover());
                        ui.painter().rect_filled(rect, 0.0, p.border_soft);
                        ui.add_space(2.0);

                        // --------------------------------------- vault selector
                        let width = (left_w - 128.0).clamp(84.0, 160.0);
                        let (rect, resp) =
                            ui.allocate_exact_size(Vec2::new(width, 28.0), Sense::click());
                        let hovered = resp.hovered();
                        ui.painter().rect_filled(
                            rect,
                            Rounding::same(7.0),
                            if hovered { p.hover } else { p.card },
                        );
                        ui.painter().rect_stroke(
                            rect,
                            Rounding::same(7.0),
                            Stroke::new(1.0_f32, p.border_soft),
                        );
                        focus_if(ui, &resp, rect, &p);
                        icons::paint_at(
                            ui.painter(),
                            egui::pos2(rect.left() + 14.0, rect.center().y),
                            13.0,
                            Icon::Folder,
                            p.muted,
                        );
                        let text_rect = egui::Rect::from_min_max(
                            egui::pos2(rect.left() + 25.0, rect.top()),
                            egui::pos2(rect.right() - 22.0, rect.bottom()),
                        );
                        ui.painter().with_clip_rect(text_rect).text(
                            text_rect.left_center(),
                            Align2::LEFT_CENTER,
                            short(&vault_name, 18),
                            theme::font(theme::font_size::CAPTION, theme::medium()),
                            p.text,
                        );
                        icons::paint_at(
                            ui.painter(),
                            egui::pos2(rect.right() - 12.0, rect.center().y),
                            10.0,
                            Icon::ChevronDown,
                            p.faint,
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
                    },
                );

                // ------------------------------------------------ search
                ui.allocate_ui_with_layout(
                    Vec2::new(center_w, height),
                    Layout::left_to_right(Align::Center),
                    |ui| {
                        if center_w >= 140.0 {
                            let width = (center_w - 24.0).min(420.0);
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

                        // Context / profile: local vault initial.
                        let (rect, resp) =
                            ui.allocate_exact_size(Vec2::splat(26.0), Sense::click());
                        ui.painter()
                            .circle_filled(rect.center(), 13.0, p.accent_soft);
                        let initial = vault_name
                            .chars()
                            .next()
                            .map(|c| c.to_uppercase().next().unwrap_or(c))
                            .unwrap_or('N')
                            .to_string();
                        ui.painter().text(
                            rect.center(),
                            Align2::CENTER_CENTER,
                            initial,
                            theme::font(theme::font_size::CAPTION, theme::semibold()),
                            p.accent_text,
                        );
                        focus_if(ui, &resp, rect, &p);
                        if resp.hovered() {
                            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                        }
                        if resp.clicked() {
                            action = Some(TopAction::Settings);
                        }
                        let tip = vault_root
                            .as_ref()
                            .map(|root| format!("Contexto local\n{root}"))
                            .unwrap_or_else(|| "Contexto local".to_string());
                        resp.on_hover_text(tip);

                        if widgets::icon_button(
                            ui,
                            Icon::Settings,
                            15.0,
                            p.muted,
                            "Configurações  Ctrl+,",
                        )
                        .clicked()
                        {
                            action = Some(TopAction::Settings);
                        }
                        let (theme_icon, theme_tip) = if app.settings.theme == ThemeMode::Dark {
                            (Icon::Sun, "Tema claro")
                        } else {
                            (Icon::Moon, "Tema escuro")
                        };
                        if widgets::icon_button(ui, theme_icon, 15.0, p.muted, theme_tip).clicked()
                        {
                            action = Some(TopAction::ToggleTheme);
                        }

                        let (rect, _) =
                            ui.allocate_exact_size(Vec2::new(1.0, 18.0), Sense::hover());
                        ui.painter().rect_filled(rect, 0.0, p.border_soft);

                        let (rect, save_resp) =
                            ui.allocate_exact_size(Vec2::splat(7.0), Sense::hover());
                        ui.painter().circle_filled(rect.center(), 3.0, save_color);
                        save_resp.on_hover_text(save_label);
                        if right_w > 240.0 {
                            ui.label(
                                RichText::new(save_label)
                                    .font(theme::font(
                                        theme::font_size::SMALL,
                                        theme::proportional(),
                                    ))
                                    .color(p.muted),
                            );
                        }
                    },
                );
            });
        });

    match action {
        Some(TopAction::Home) => app.run_command(Command::Home),
        Some(TopAction::Search) => app.run_command(Command::Search),
        Some(TopAction::ToggleTheme) => app.run_command(Command::ToggleTheme),
        Some(TopAction::Settings) => app.run_command(Command::Settings),
        Some(TopAction::OpenVault(path)) => app.open_vault(path),
        Some(TopAction::BrowseVaults) => app.open_browser(BrowserMode::Open),
        None => {}
    }
}

enum TopAction {
    Home,
    Search,
    ToggleTheme,
    Settings,
    OpenVault(PathBuf),
    BrowseVaults,
}

fn vault_popup_id() -> egui::Id {
    egui::Id::new("nexus_vault_switcher")
}

fn search_launcher(ui: &mut Ui, p: &theme::Palette, action: &mut Option<TopAction>, width: f32) {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, 30.0), Sense::click());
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
        "Buscar no vault…",
        theme::font(theme::font_size::CAPTION, theme::proportional()),
        p.faint,
    );

    if width >= 220.0 {
        let galley = ui.painter().layout_no_wrap(
            "Ctrl+F".to_string(),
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
    resp.on_hover_text("Buscar em todo o vault  Ctrl+F");
}

// ---------------------------------------------------------------- breadcrumbs

enum CrumbAction {
    Root,
    Dir(String),
    ToggleSidebar,
    ToggleRight,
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

    TopBottomPanel::top("breadcrumb_bar")
        .exact_height(BREADCRUMB_HEIGHT)
        .frame(
            Frame::none()
                .fill(p.bg)
                .stroke(Stroke::new(1.0_f32, p.border_soft))
                .inner_margin(Margin::symmetric(14.0, 0.0)),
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
                    ui.spacing_mut().item_spacing.x = 4.0;
                    if widgets::icon_button(
                        ui,
                        Icon::PanelRight,
                        13.0,
                        p.faint,
                        "Mostrar/ocultar painel direito  Ctrl+\\",
                    )
                    .clicked()
                    {
                        action = Some(CrumbAction::ToggleRight);
                    }
                    if widgets::icon_button(
                        ui,
                        Icon::PanelLeft,
                        13.0,
                        p.faint,
                        "Mostrar/ocultar painel esquerdo  Ctrl+/",
                    )
                    .clicked()
                    {
                        action = Some(CrumbAction::ToggleSidebar);
                    }
                });
            });
        });

    match action {
        Some(CrumbAction::Root) => {
            app.selected_dir.clear();
            app.sidebar = Sidebar::Files;
            app.left_open = true;
            app.remember_workspace();
        }
        Some(CrumbAction::Dir(dir)) => {
            app.selected_dir = dir;
            app.sidebar = Sidebar::Files;
            app.left_open = true;
            app.remember_workspace();
        }
        Some(CrumbAction::ToggleSidebar) => app.run_command(Command::ToggleSidebar),
        Some(CrumbAction::ToggleRight) => app.run_command(Command::ToggleRight),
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
    let (rect, resp) = ui.allocate_exact_size(
        galley.size() + pad * 2.0,
        if clickable {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    if clickable && resp.hovered() {
        ui.painter().rect_filled(rect, Rounding::same(4.0), p.hover);
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if clickable {
        focus_if(ui, &resp, rect, p);
    }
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
            let (rect, resp) = ui.allocate_exact_size(Vec2::splat(38.0), Sense::click());
            if resp.hovered() {
                ui.painter().rect_filled(rect, Rounding::same(9.0), p.hover);
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            focus_if(ui, &resp, rect, p);
            icons::paint_at(ui.painter(), rect.center(), 27.0, Icon::Logo, p.accent);
            if resp.on_hover_text("NEXUS — início e vaults").clicked() {
                action = Some(RailAction::Home);
            }

            ui.add_space(12.0);
            // Ctrl+/ only toggles the panel; it does not select the Files view.
            rail_item(
                ui,
                p,
                Icon::Files,
                Sidebar::Files,
                "Mostrar/ocultar painel  Ctrl+/",
                app.sidebar == Sidebar::Files && app.left_open,
                &mut action,
            );
            rail_item(
                ui,
                p,
                Icon::Search,
                Sidebar::Search,
                "Busca  Ctrl+F",
                app.sidebar == Sidebar::Search && app.left_open,
                &mut action,
            );
            rail_item(
                ui,
                p,
                Icon::Star,
                Sidebar::Favorites,
                "Favoritos",
                app.sidebar == Sidebar::Favorites && app.left_open,
                &mut action,
            );
            rail_item(
                ui,
                p,
                Icon::Hash,
                Sidebar::Tags,
                "Tags",
                app.sidebar == Sidebar::Tags && app.left_open,
                &mut action,
            );
            rail_item(
                ui,
                p,
                Icon::Clock,
                Sidebar::Today,
                "Hoje  Ctrl+Shift+D",
                app.sidebar == Sidebar::Today && app.left_open,
                &mut action,
            );
            rail_item(
                ui,
                p,
                Icon::Check,
                Sidebar::Tasks,
                "Tarefas",
                app.sidebar == Sidebar::Tasks && app.left_open,
                &mut action,
            );

            // Graph is a central-panel view, not a sidebar tab.
            let (rect, resp) = ui.allocate_exact_size(Vec2::new(40.0, 36.0), Sense::click());
            if app.graph_open {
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
            let color = if app.graph_open {
                p.accent_text
            } else {
                p.muted
            };
            icons::paint_at(ui.painter(), rect.center(), 18.0, Icon::Network, color);
            if resp.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            if resp.on_hover_text("Grafo  Ctrl+G").clicked() {
                action = Some(RailAction::Graph);
            }

            ui.with_layout(Layout::bottom_up(Align::Center), |ui| {
                ui.add_space(6.0);
                if widgets::icon_button(ui, theme_icon, 17.0, p.muted, theme_tip).clicked() {
                    action = Some(RailAction::ToggleTheme);
                }
                ui.add_space(4.0);
                if widgets::icon_button(ui, Icon::Settings, 17.0, p.muted, "Configurações  Ctrl+,")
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
                    ui.cursor().min + Vec2::new(19.0, 6.0),
                    10.0,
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
            if app.sidebar == target && app.left_open {
                app.left_open = false;
            } else {
                app.sidebar = target;
                app.left_open = true;
                if target == Sidebar::Search {
                    app.search_focus = true;
                }
                app.remember_workspace();
            }
        }
        None => {}
    }
}

fn rail_item(
    ui: &mut Ui,
    p: &theme::Palette,
    icon: Icon,
    target: Sidebar,
    tip: &str,
    active: bool,
    action: &mut Option<RailAction>,
) {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(40.0, 36.0), Sense::click());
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
    icons::paint_at(ui.painter(), rect.center(), 18.0, icon, color);
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if resp.on_hover_text(tip).clicked() {
        *action = Some(RailAction::Sidebar(target));
    }
}

fn status_bar(app: &NexusApp, ui: &mut Ui) {
    let p = &app.palette;
    ui.horizontal_centered(|ui| {
        ui.spacing_mut().item_spacing.x = 7.0;
        ui.add_space(2.0);
        let (cloud_rect, cloud_resp) = ui.allocate_exact_size(Vec2::splat(14.0), Sense::hover());
        icons::paint_at(
            ui.painter(),
            cloud_rect.center(),
            12.0,
            Icon::CloudOff,
            p.faint,
        );
        cloud_resp.on_hover_text("Somente local — nada é enviado para a nuvem");
        ui.add_space(12.0);
        let vault_name = app
            .vault
            .as_ref()
            .map(|v| v.name.as_str())
            .unwrap_or("NEXUS");
        ui.label(
            RichText::new(vault_name)
                .font(theme::font(theme::font_size::CAPTION, theme::medium()))
                .color(p.muted),
        );
        ui.label(
            RichText::new("·")
                .font(theme::font(
                    theme::font_size::CAPTION,
                    theme::proportional(),
                ))
                .color(p.faint),
        );
        ui.label(
            RichText::new("somente local")
                .font(theme::font(
                    theme::font_size::CAPTION,
                    theme::proportional(),
                ))
                .color(p.faint),
        );

        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.add_space(4.0);
            let (label, color, tip) = match &app.save_state {
                SaveState::Saved => ("Salvo", p.positive, "Todas as alterações foram salvas."),
                SaveState::Dirty => (
                    "Não salvo",
                    p.warning,
                    "Alterações não salvas — o autosave entra em instantes.",
                ),
                SaveState::Saving => ("Salvando…", p.muted, "Gravando a nota no disco."),
                SaveState::Error(err) => ("Erro ao salvar", p.danger, err.as_str()),
            };
            let (rect, save_resp) = ui.allocate_exact_size(Vec2::splat(10.0), Sense::hover());
            ui.painter().circle_filled(rect.center(), 2.5, color);
            save_resp.on_hover_text(tip);
            ui.label(
                RichText::new(label)
                    .font(theme::font(theme::font_size::SMALL, theme::proportional()))
                    .color(color),
            )
            .on_hover_text(tip);
            ui.add_space(6.0);
            ui.label(
                RichText::new("·")
                    .font(theme::font(
                        theme::font_size::CAPTION,
                        theme::proportional(),
                    ))
                    .color(p.faint),
            );

            if let Some(counts) = app.active_tab().map(|t| t.counts_label()) {
                ui.label(
                    RichText::new(counts)
                        .font(theme::font(theme::font_size::SMALL, theme::proportional()))
                        .color(p.faint),
                );
                ui.add_space(6.0);
                ui.label(
                    RichText::new("·")
                        .font(theme::font(
                            theme::font_size::CAPTION,
                            theme::proportional(),
                        ))
                        .color(p.faint),
                );
            }

            if app.index_rx.is_some() {
                let (done, total) = app.index_progress;
                let fraction = if total > 0 {
                    done as f32 / total as f32
                } else {
                    0.0
                };
                ui.label(
                    RichText::new(format!("Indexando {done}/{total}"))
                        .font(theme::font(theme::font_size::SMALL, theme::proportional()))
                        .color(p.muted),
                );
                ui.add_space(4.0);
                let (rect, _) = ui.allocate_exact_size(Vec2::new(52.0, 3.0), Sense::hover());
                ui.painter().rect_filled(rect, Rounding::same(2.0), p.hover);
                let fill =
                    egui::Rect::from_min_size(rect.min, Vec2::new(rect.width() * fraction, 3.0));
                ui.painter()
                    .rect_filled(fill, Rounding::same(2.0), p.accent);
            } else if let Some(index) = &app.index {
                ui.label(
                    RichText::new(format!("Indexado · {} notas", index.entries.len()))
                        .font(theme::font(theme::font_size::SMALL, theme::proportional()))
                        .color(p.faint),
                );
            }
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
