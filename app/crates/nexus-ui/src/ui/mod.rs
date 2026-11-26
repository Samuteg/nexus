pub mod browser;
pub mod completion;
pub mod dialogs;
pub mod editor;
pub mod palette;
pub mod right;
pub mod search;
pub mod settings_ui;
pub mod sidebar;
pub mod welcome;
pub mod widgets;

use crate::app::{NexusApp, SaveState, Screen, Sidebar, ToastKind};
use crate::icons::{self, Icon};
use crate::theme;
use egui::{
    Align, Color32, Frame, Layout, Margin, RichText, Rounding, Sense, Stroke, TopBottomPanel, Ui,
    Vec2,
};
use nexus_storage::settings::ThemeMode;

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
    let p = app.palette.clone();

    TopBottomPanel::bottom("status_bar")
        .exact_height(27.0)
        .frame(
            Frame::none()
                .fill(p.rail)
                .stroke(Stroke::new(1.0_f32, p.border_soft))
                .inner_margin(Margin::symmetric(10.0, 0.0)),
        )
        .show(ctx, |ui| status_bar(app, ui));

    let panel = egui::SidePanel::left("rail")
        .exact_width(50.0)
        .resizable(false)
        .frame(
            Frame::none()
                .fill(p.rail)
                .stroke(Stroke::new(1.0_f32, p.border_soft))
                .inner_margin(Margin::symmetric(5.0, 8.0)),
        );
    panel.show(ctx, |ui| rail(app, ui));

    // Responsive budget: the editor keeps a usable width instead of collapsing to
    // a few pixels when the window (or the screen) is narrow.
    let screen_w = ctx.screen_rect().width();
    let show_sidebar = app.left_open && screen_w >= 700.0;
    let show_right = app.right_open && screen_w >= 900.0;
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
                    .fill(p.panel)
                    .stroke(Stroke::new(1.0_f32, p.border_soft))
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
                    .fill(p.panel)
                    .stroke(Stroke::new(1.0_f32, p.border_soft))
                    .inner_margin(Margin::symmetric(12.0, 8.0)),
            );
        let response = right.show(ctx, |ui| right::show(app, ui));
        let width = response.response.rect.width();
        if width <= right_max {
            app.right_width = width;
        }
    }

    egui::CentralPanel::default()
        .frame(Frame::none().fill(p.bg))
        .show(ctx, |ui| {
            editor::show(app, ui);
        });
}

fn rail(app: &mut NexusApp, ui: &mut Ui) {
    let p = app.palette.clone();
    ui.with_layout(Layout::top_down(Align::Center), |ui| {
        ui.add_space(2.0);
        let (rect, resp) = ui.allocate_exact_size(Vec2::splat(38.0), Sense::click());
        if resp.hovered() {
            ui.painter().rect_filled(rect, Rounding::same(9.0), p.hover);
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        icons::paint_at(ui.painter(), rect.center(), 27.0, Icon::Logo, p.accent);
        if resp.on_hover_text("NEXUS — início e vaults").clicked() {
            app.run_command(crate::app::Command::Home);
        }

        ui.add_space(12.0);
        rail_item(app, ui, Icon::Files, Sidebar::Files, "Arquivos  Ctrl+/");
        rail_item(app, ui, Icon::Search, Sidebar::Search, "Busca  Ctrl+F");
        rail_item(app, ui, Icon::Star, Sidebar::Favorites, "Favoritos");
        rail_item(app, ui, Icon::Hash, Sidebar::Tags, "Tags");
        rail_item(app, ui, Icon::Clock, Sidebar::Today, "Hoje  Ctrl+Shift+D");
        rail_item(app, ui, Icon::Check, Sidebar::Tasks, "Tarefas");

        ui.with_layout(Layout::bottom_up(Align::Center), |ui| {
            ui.add_space(6.0);
            let icon = if app.settings.theme == ThemeMode::Dark {
                Icon::Sun
            } else {
                Icon::Moon
            };
            let tip = if app.settings.theme == ThemeMode::Dark {
                "Tema claro"
            } else {
                "Tema escuro"
            };
            if widgets::icon_button(ui, icon, 17.0, p.muted, tip).clicked() {
                app.run_command(crate::app::Command::ToggleTheme);
            }
            ui.add_space(4.0);
            if widgets::icon_button(ui, Icon::Settings, 17.0, p.muted, "Configurações  Ctrl+,")
                .clicked()
            {
                app.run_command(crate::app::Command::Settings);
            }
            ui.add_space(6.0);
            ui.label(
                RichText::new("local")
                    .font(theme::font(9.0, theme::medium()))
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

fn rail_item(app: &mut NexusApp, ui: &mut Ui, icon: Icon, target: Sidebar, tip: &str) {
    let p = app.palette.clone();
    let active = app.sidebar == target && app.left_open;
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
    let color = if active { p.accent } else { p.muted };
    icons::paint_at(ui.painter(), rect.center(), 18.0, icon, color);
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let resp = resp.on_hover_text(tip);
    if resp.clicked() {
        if active {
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
}

fn status_bar(app: &mut NexusApp, ui: &mut Ui) {
    let p = app.palette.clone();
    ui.horizontal_centered(|ui| {
        ui.spacing_mut().item_spacing.x = 7.0;
        ui.add_space(2.0);
        icons::paint_at(
            ui.painter(),
            ui.cursor().min + Vec2::new(7.0, 13.0),
            12.0,
            Icon::CloudOff,
            p.faint,
        );
        ui.add_space(14.0);
        ui.label(
            RichText::new(
                app.vault
                    .as_ref()
                    .map(|v| v.name.clone())
                    .unwrap_or_else(|| "NEXUS".into()),
            )
            .font(theme::font(11.0, theme::medium()))
            .color(p.muted),
        );
        ui.label(
            RichText::new("·")
                .font(theme::font(11.0, theme::proportional()))
                .color(p.faint),
        );
        ui.label(
            RichText::new("somente local")
                .font(theme::font(11.0, theme::proportional()))
                .color(p.faint),
        );

        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.add_space(4.0);
            let (label, color) = match &app.save_state {
                SaveState::Saved => ("Salvo", p.positive),
                SaveState::Dirty => ("Alterações não salvas", p.warning),
                SaveState::Saving => ("Salvando…", p.muted),
                SaveState::Error(_) => ("Erro ao salvar", p.danger),
            };
            let (rect, _) = ui.allocate_exact_size(Vec2::new(8.0, 8.0), Sense::hover());
            ui.painter().circle_filled(rect.center(), 2.5, color);
            ui.label(
                RichText::new(label)
                    .font(theme::font(10.5, theme::proportional()))
                    .color(p.muted),
            );
            ui.add_space(6.0);
            ui.label(
                RichText::new("·")
                    .font(theme::font(11.0, theme::proportional()))
                    .color(p.faint),
            );

            let counts = app
                .active_tab()
                .map(|t| t.counts_label().to_string())
                .unwrap_or_else(|| "0 palavras · 0 caracteres".to_string());
            if app.active_tab().is_some() {
                ui.label(
                    RichText::new(counts)
                        .font(theme::font(10.5, theme::proportional()))
                        .color(p.faint),
                );
                ui.add_space(6.0);
                ui.label(
                    RichText::new("·")
                        .font(theme::font(11.0, theme::proportional()))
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
                        .font(theme::font(10.5, theme::proportional()))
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
                        .font(theme::font(10.5, theme::proportional()))
                        .color(p.faint),
                );
            }
        });
    });
}

fn toast(app: &mut NexusApp, ctx: &egui::Context) {
    let Some(toast) = &app.toast else {
        return;
    };
    let p = app.palette.clone();
    let age = toast.at.elapsed().as_secs_f32();
    let alpha = if age > 5.4 {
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
    let text = toast.text.clone();
    let detail = toast.detail.clone();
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
                                .font(theme::font(12.5, theme::semibold()))
                                .color(p.strong.gamma_multiply(alpha)),
                        );
                        if let Some(detail) = &detail {
                            ui.label(
                                RichText::new(detail)
                                    .font(theme::font(11.0, theme::proportional()))
                                    .color(p.muted.gamma_multiply(alpha)),
                            );
                        }
                    });
                });
            });
        });
}
