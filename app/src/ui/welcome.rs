use crate::app::{BrowserMode, NexusApp};
use crate::theme;
use crate::ui::widgets;
use egui::{Align, Layout, RichText, Ui};
use std::path::PathBuf;

/// First screen. Every button opens the real folder picker (browser.rs);
/// nothing here is a placeholder.
pub fn show(app: &mut NexusApp, ui: &mut Ui) {
    let p = app.palette.clone();
    ui.set_min_width(260.0);

    egui::ScrollArea::vertical().show(ui, |ui| {
        ui.with_layout(Layout::top_down(Align::Center), |ui| {
            ui.add_space(42.0);

            widgets::app_icon(ui, 64.0, &p);
            ui.add_space(16.0);

            ui.label(
                RichText::new("NEXUS")
                    .font(theme::font(32.0, theme::semibold()))
                    .color(p.strong),
            );
            ui.add_space(4.0);
            ui.label(
                RichText::new("Seu espaço de conhecimento local")
                    .font(theme::font(13.0, theme::proportional()))
                    .color(p.muted),
            );
            ui.add_space(30.0);
            ui.set_min_width(300.0);

            if widgets::primary_button(ui, "Criar novo vault", &p).clicked() {
                app.open_browser(BrowserMode::Create);
            }
            ui.add_space(10.0);
            if widgets::ghost_button(ui, "Abrir pasta existente", &p, false).clicked() {
                app.open_browser(BrowserMode::Open);
            }
            ui.add_space(10.0);
            if widgets::subtle_button(ui, "Importar vault do Obsidian", &p).clicked() {
                app.open_browser(BrowserMode::Import);
            }
            ui.add_space(26.0);

            // The seeded sample vault, when it exists, is one click away.
            let demo: PathBuf = app.demo_vault_path();
            if demo.is_dir() {
                widgets::section_label(ui, "Experimente", &p);
                ui.add_space(6.0);
                if widgets::ghost_button(ui, "Abrir vault de exemplo", &p, false).clicked() {
                    app.open_vault(demo);
                }
                ui.add_space(20.0);
            }

            widgets::section_label(ui, "Vaults recentes", &p);
            ui.add_space(6.0);

            let recent: Vec<PathBuf> = app
                .settings
                .recent_vaults
                .iter()
                .map(PathBuf::from)
                .collect();

            if recent.is_empty() {
                ui.label(
                    RichText::new("Nenhum vault recente")
                        .font(theme::font(12.0, theme::proportional()))
                        .color(p.muted),
                );
            } else {
                for path in recent {
                    let name = path
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("Vault")
                        .to_string();
                    let subtitle = path.display().to_string();
                    let (row, forget) = widgets::list_row_trailing(
                        ui,
                        &name,
                        Some(&subtitle),
                        false,
                        crate::icons::Icon::Close,
                        &p,
                    );
                    if row.clicked() {
                        if path.is_dir() {
                            app.open_vault(path.clone());
                        } else {
                            app.show_toast(
                                crate::app::ToastKind::Error,
                                "Pasta não encontrada",
                                Some(subtitle.clone()),
                            );
                        }
                    }
                    if forget.clicked() {
                        app.settings.forget_recent(&path);
                    }
                    ui.add_space(2.0);
                }
            }

            ui.add_space(26.0);
            ui.label(
                RichText::new(
                    "Notas são arquivos Markdown comuns — sem banco de dados proprietário.",
                )
                .font(theme::font(11.0, theme::proportional()))
                .color(p.faint),
            );
        });
    });
}
