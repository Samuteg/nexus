use crate::app::{NexusApp, ToastKind};
use crate::theme::{self, Palette};
use crate::ui::widgets;
use egui::{Align, Layout, Margin, RichText, Ui};
use nexus_storage::settings::ThemeMode;

pub fn show(app: &mut NexusApp, ctx: &egui::Context) {
    if !app.show_settings {
        return;
    }

    let mut open = app.show_settings;
    let p = app.palette.clone();
    egui::Window::new("Configurações")
        .open(&mut open)
        .default_size([520.0, 420.0])
        .show(ctx, |ui| {
            ui.set_min_width(ui.available_width().min(420.0));

            ui.horizontal(|ui| {
                if widgets::ghost_button(ui, "Aparência", &p, app.settings_tab == 0).clicked() {
                    app.settings_tab = 0;
                }
                if widgets::ghost_button(ui, "Editor", &p, app.settings_tab == 1).clicked() {
                    app.settings_tab = 1;
                }
                if widgets::ghost_button(ui, "Geral", &p, app.settings_tab == 2).clicked() {
                    app.settings_tab = 2;
                }
            });
            ui.add_space(12.0);
            egui::Frame::none()
                .fill(p.card)
                .stroke(egui::Stroke::new(1.0_f32, p.border))
                .rounding(egui::Rounding::same(6.0))
                .inner_margin(Margin::same(12.0))
                .show(ui, |ui| match app.settings_tab {
                    0 => settings_appearance(app, ui, &p),
                    1 => settings_editor(app, ui, &p),
                    _ => settings_general(app, ui, &p),
                });
        });
    app.show_settings = open;
}

fn settings_appearance(app: &mut NexusApp, ui: &mut Ui, p: &Palette) {
    ui.with_layout(Layout::top_down(Align::Min), |ui| {
        ui.label(
            RichText::new("Tema")
                .font(theme::font(13.0, theme::semibold()))
                .color(p.strong),
        );
        ui.add_space(6.0);

        let mut theme = app.settings.theme;
        if widgets::ghost_button(ui, "Escuro", p, theme == ThemeMode::Dark).clicked() {
            theme = ThemeMode::Dark;
        }
        ui.add_space(6.0);
        if widgets::ghost_button(ui, "Claro", p, theme == ThemeMode::Light).clicked() {
            theme = ThemeMode::Light;
        }
        if theme != app.settings.theme {
            app.settings.theme = theme;
            app.sync_theme(ui.ctx());
            app.mark_settings_dirty();
        }

        ui.add_space(16.0);
        ui.label(
            RichText::new("Acento")
                .font(theme::font(13.0, theme::semibold()))
                .color(p.strong),
        );
        ui.add_space(6.0);
        egui::ComboBox::from_label("")
            .selected_text(crate::theme::ACCENTS[app.settings.accent].0.to_string())
            .show_ui(ui, |ui| {
                for (i, (name, _color)) in crate::theme::ACCENTS.iter().enumerate() {
                    let selected = app.settings.accent == i;
                    if ui.selectable_label(selected, *name).clicked() {
                        app.settings.accent = i;
                        app.sync_theme(ui.ctx());
                        app.mark_settings_dirty();
                    }
                }
            });

        ui.add_space(16.0);
        ui.label(
            RichText::new("Tamanho da fonte da interface")
                .font(theme::font(13.0, theme::semibold()))
                .color(p.strong),
        );
        ui.add_space(6.0);
        let mut size = app.settings.font_size;
        ui.add(
            egui::DragValue::new(&mut size)
                .range(10.0..=24.0)
                .speed(0.5),
        );
        if size != app.settings.font_size {
            app.settings.font_size = size;
            app.mark_settings_dirty();
        }
    });
}

fn settings_editor(app: &mut NexusApp, ui: &mut Ui, p: &Palette) {
    ui.with_layout(Layout::top_down(Align::Min), |ui| {
        ui.label(
            RichText::new("Tamanho da fonte de leitura")
                .font(theme::font(13.0, theme::semibold()))
                .color(p.strong),
        );
        ui.add_space(6.0);
        let mut size = app.settings.reading_size;
        ui.add(
            egui::DragValue::new(&mut size)
                .range(10.0..=30.0)
                .speed(0.5),
        );
        if size != app.settings.reading_size {
            app.settings.reading_size = size;
            app.mark_settings_dirty();
        }

        ui.add_space(16.0);
        ui.label(
            RichText::new("Autosave (ms)")
                .font(theme::font(13.0, theme::semibold()))
                .color(p.strong),
        );
        ui.add_space(6.0);
        let mut ms = app.settings.autosave_ms;
        ui.add(
            egui::DragValue::new(&mut ms)
                .range(300..=10_000)
                .speed(50.0),
        );
        if ms != app.settings.autosave_ms {
            app.settings.autosave_ms = ms;
            app.mark_settings_dirty();
        }
    });
}

fn settings_general(app: &mut NexusApp, ui: &mut Ui, p: &Palette) {
    ui.with_layout(Layout::top_down(Align::Min), |ui| {
        ui.label(
            RichText::new("Vault atual")
                .font(theme::font(13.0, theme::semibold()))
                .color(p.strong),
        );
        ui.add_space(6.0);
        if let Some(vault) = &app.vault {
            ui.label(
                RichText::new(&vault.name)
                    .font(theme::font(13.0, theme::proportional()))
                    .color(p.text),
            );
            ui.label(
                RichText::new(vault.root.display().to_string())
                    .font(theme::font(11.0, theme::proportional()))
                    .color(p.muted),
            );
        } else {
            ui.label(RichText::new("Nenhum vault aberto").color(p.muted));
        }

        ui.add_space(16.0);
        ui.label(
            RichText::new("Pasta da nota de hoje")
                .font(theme::font(13.0, theme::semibold()))
                .color(p.strong),
        );
        ui.add_space(6.0);
        folder_field(app, ui, SettingsFolderField::Daily);

        ui.add_space(12.0);
        ui.label(
            RichText::new("Pasta de templates")
                .font(theme::font(13.0, theme::semibold()))
                .color(p.strong),
        );
        ui.add_space(6.0);
        folder_field(app, ui, SettingsFolderField::Templates);

        ui.add_space(12.0);
        ui.label(
            RichText::new("Modelo da nota de hoje")
                .font(theme::font(13.0, theme::semibold()))
                .color(p.strong),
        );
        ui.add_space(6.0);
        let templates = app.discovered_templates();
        let current = app.settings.daily_template.clone();
        let selected = current
            .as_deref()
            .and_then(|rel| {
                templates
                    .iter()
                    .find(|(candidate, _)| candidate == rel)
                    .map(|(_, label)| label.to_string())
            })
            .unwrap_or_else(|| "Nenhum (padrão interno)".to_string());
        egui::ComboBox::from_id_salt("modelo_nota_hoje")
            .selected_text(selected)
            .width(ui.available_width())
            .show_ui(ui, |ui| {
                ui.selectable_value(
                    &mut app.settings.daily_template,
                    None,
                    "Nenhum (padrão interno)",
                );
                for (rel, label) in &templates {
                    ui.selectable_value(&mut app.settings.daily_template, Some(rel.clone()), label);
                }
            });
        if app.settings.daily_template != current {
            app.mark_settings_dirty();
        }

        ui.add_space(16.0);
        ui.label(
            RichText::new("Sobre")
                .font(theme::font(13.0, theme::semibold()))
                .color(p.strong),
        );
        ui.add_space(6.0);
        ui.label(
            RichText::new("NEXUS — sistema de conhecimento pessoal local-first")
                .font(theme::font(12.0, theme::proportional()))
                .color(p.text),
        );
        ui.add_space(4.0);
        ui.label(
            RichText::new("Versão 0.1.0 — Linux desktop, local-first")
                .font(theme::font(11.0, theme::proportional()))
                .color(p.faint),
        );
    });
}

/// Which settings folder a text field edits.
#[derive(Clone, Copy)]
enum SettingsFolderField {
    Daily,
    Templates,
}

/// Text field bound to a settings folder. Typed text lives in a persistent
/// draft so it is never lost between frames; losing focus (Enter included)
/// commits a valid value (trimmed) and reverts an invalid one with a warning.
fn folder_field(app: &mut NexusApp, ui: &mut Ui, field: SettingsFolderField) {
    // Work on a local copy of the draft: the borrow must not span the commit.
    let (mut edited, current, id) = match field {
        SettingsFolderField::Daily => (
            std::mem::take(&mut app.daily_folder_draft),
            app.settings.daily_folder.clone(),
            "daily_folder_draft",
        ),
        SettingsFolderField::Templates => (
            std::mem::take(&mut app.templates_folder_draft),
            app.settings.templates_folder.clone(),
            "templates_folder_draft",
        ),
    };
    let resp = ui.add(
        egui::TextEdit::singleline(&mut edited)
            .id(egui::Id::new(id))
            .font(theme::font(13.0, theme::proportional()))
            .desired_width(ui.available_width()),
    );
    // Persist the draft so typing survives between frames.
    match field {
        SettingsFolderField::Daily => app.daily_folder_draft = edited.clone(),
        SettingsFolderField::Templates => app.templates_folder_draft = edited.clone(),
    }
    if resp.lost_focus() {
        let typed = edited.trim();
        if nexus_storage::settings::valid_folder_segment(typed).is_some() {
            if typed != current {
                match field {
                    SettingsFolderField::Daily => app.settings.daily_folder = typed.to_string(),
                    SettingsFolderField::Templates => {
                        app.settings.templates_folder = typed.to_string();
                    }
                }
                app.mark_settings_dirty();
            }
        } else if typed != current {
            app.show_toast(
                ToastKind::Error,
                "Pasta inválida: use um nome simples, sem / ou ..",
                None,
            );
        }
        // Revert the draft to the committed value either way.
        match field {
            SettingsFolderField::Daily => app.daily_folder_draft = current,
            SettingsFolderField::Templates => app.templates_folder_draft = current,
        }
    }
}
