use crate::app::{BrowserMode, NexusApp};
use crate::icons::{self, Icon};
use crate::theme::{self, Palette};
use crate::ui::widgets;
use egui::{pos2, Align2, Color32, RichText, Rounding, ScrollArea, Sense, Ui, Vec2};

/// The folder picker used to open, import or create vaults from the welcome screen.
pub fn show(app: &mut NexusApp, ctx: &egui::Context) {
    if app.browser.is_none() {
        return;
    }
    let p = app.palette.clone();

    // Snapshot the fields we need for labels before the mutable UI closure.
    let (mode, path_display, typed, name, error) = {
        let b = app.browser.as_ref().unwrap();
        (
            b.mode.clone(),
            b.path.display().to_string(),
            b.typed_path.clone(),
            b.name.clone(),
            b.error.clone(),
        )
    };

    let title = match mode {
        BrowserMode::Open => "Abrir pasta existente",
        BrowserMode::Import => "Importar vault do Obsidian",
        BrowserMode::Create => "Criar novo vault",
    };
    let confirm_label = match mode {
        BrowserMode::Open => "Abrir esta pasta",
        BrowserMode::Import => "Importar esta pasta",
        BrowserMode::Create => "Criar vault aqui",
    };

    let mut open = true;
    egui::Window::new(RichText::new(title).font(theme::font(16.0, theme::semibold())).color(p.strong))
        .open(&mut open)
        .collapsible(false)
        .resizable(false)
        .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
        .min_width(ctx.screen_rect().width().min(560.0))
        .show(ctx, |ui| {
            ui.set_min_width(ui.available_width().min(560.0));

            if mode == BrowserMode::Import {
                ui.label(
                    RichText::new(
                        "A pasta é aberta como está — o NEXUS não modifica os arquivos originais e reconhece links, tags e o .obsidian que já existirem.",
                    )
                    .font(theme::font(11.5, theme::proportional()))
                    .color(p.muted),
                );
                ui.add_space(6.0);
            }

            breadcrumb(app, ui, &path_display, &p);
            ui.add_space(6.0);

            if let Some(err) = &error {
                ui.label(
                    RichText::new(format!("Não foi possível ler a pasta: {err}"))
                        .font(theme::font(11.5, theme::proportional()))
                        .color(p.danger),
                );
                ui.add_space(6.0);
            }

            ScrollArea::vertical()
                .max_height(280.0)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    let entries = app.browser.as_ref().map(|b| b.entries.clone()).unwrap_or_default();
                    let selected = app.browser.as_ref().and_then(|b| b.selected.clone());
                    if entries.is_empty() {
                        ui.label(
                            RichText::new("Sem subpastas aqui. Você pode usar a pasta atual.")
                                .font(theme::font(12.0, theme::proportional()))
                                .color(p.faint),
                        );
                    }
                    for entry in entries {
                        let is_sel = selected.as_ref() == Some(&entry);
                        let name = entry
                            .file_name()
                            .map(|n| n.to_string_lossy().to_string())
                            .unwrap_or_else(|| entry.display().to_string());
                        let width = ui.available_width();
                        let (rect, resp) =
                            ui.allocate_exact_size(Vec2::new(width, 28.0), Sense::click());
                        let fill = if is_sel {
                            p.selection
                        } else if resp.hovered() {
                            p.hover
                        } else {
                            Color32::TRANSPARENT
                        };
                        if fill != Color32::TRANSPARENT {
                            ui.painter()
                                .rect_filled(rect, Rounding::same(6.0), fill);
                        }
                        icons::paint_at(
                            ui.painter(),
                            pos2(rect.left() + 14.0, rect.center().y),
                            14.0,
                            Icon::Folder,
                            if is_sel { p.accent } else { p.muted },
                        );
                        ui.painter().text(
                            pos2(rect.left() + 30.0, rect.center().y),
                            Align2::LEFT_CENTER,
                            &name,
                            theme::font(12.5, theme::medium()),
                            if is_sel { p.strong } else { p.text },
                        );
                        if resp.hovered() {
                            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                        }
                        if resp.clicked() {
                            if let Some(b) = app.browser.as_mut() {
                                b.selected = Some(entry.clone());
                            }
                        }
                        if resp.double_clicked() {
                            app.browser_navigate(entry.clone());
                        }
                    }
                });
            ui.add_space(8.0);

            ui.horizontal(|ui| {
                if widgets::subtle_button(ui, "Pasta acima", &p).clicked() {
                    app.browser_up();
                }
                ui.add_space(6.0);
                let mut typed = typed;
                let resp = ui.add(
                    egui::TextEdit::singleline(&mut typed)
                        .hint_text("Cole ou digite um caminho (ex.: ~/Documentos)")
                        .desired_width(ui.available_width()),
                );
                if typed != app.browser.as_ref().map(|b| b.typed_path.clone()).unwrap_or_default() {
                    if let Some(b) = app.browser.as_mut() {
                        b.typed_path = typed.clone();
                    }
                }
                if resp.lost_focus()
                    && ui.input(|i| i.key_pressed(egui::Key::Enter))
                {
                    if let Some(path) = crate::app::expand_tilde(&typed) {
                        app.browser_navigate(path);
                    }
                }
            });
            ui.add_space(6.0);

            if mode == BrowserMode::Create {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("Nome:")
                            .font(theme::font(12.5, theme::medium()))
                            .color(p.text),
                    );
                    let mut name = name;
                    let resp = ui.add(
                        egui::TextEdit::singleline(&mut name)
                            .hint_text("ex.: Anotações pessoais")
                            .desired_width(ui.available_width()),
                    );
                    if name != app.browser.as_ref().map(|b| b.name.clone()).unwrap_or_default() {
                        if let Some(b) = app.browser.as_mut() {
                            b.name = name.clone();
                        }
                    }
                    if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        app.browser_confirm();
                    }
                });
                ui.add_space(4.0);
                ui.label(
                    RichText::new("A pasta será criada com notas de exemplo em Markdown.")
                        .font(theme::font(11.0, theme::proportional()))
                        .color(p.faint),
                );
            }
            ui.add_space(10.0);

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if widgets::primary_button(ui, confirm_label, &p).clicked() {
                    app.browser_confirm();
                }
                ui.add_space(8.0);
                if widgets::ghost_button(ui, "Cancelar", &p, false).clicked() {
                    app.browser = None;
                }
            });
        });

    if !open {
        app.browser = None;
    }
}

fn breadcrumb(app: &mut NexusApp, ui: &mut Ui, path_display: &str, p: &Palette) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        let parts: Vec<&str> = path_display.split('/').filter(|s| !s.is_empty()).collect();
        ui.label(
            RichText::new("Pasta:")
                .font(theme::font(11.5, theme::medium()))
                .color(p.faint),
        );
        // Clicking any segment navigates to that ancestor.
        let mut acc = String::new();
        for (i, part) in parts.iter().enumerate() {
            acc = if acc.is_empty() {
                format!("/{part}")
            } else {
                format!("{acc}/{part}")
            };
            let is_root = i == 0;
            let label = if is_root {
                "/".to_string()
            } else {
                part.to_string()
            };
            if ui
                .link(
                    RichText::new(format!("{label} "))
                        .font(theme::font(11.5, theme::proportional()))
                        .color(if i + 1 == parts.len() {
                            p.strong
                        } else {
                            p.accent
                        }),
                )
                .clicked()
            {
                let path = if is_root {
                    std::path::PathBuf::from("/")
                } else {
                    std::path::PathBuf::from(&acc)
                };
                app.browser_navigate(path);
            }
            if i + 1 < parts.len() {
                ui.label(
                    RichText::new("›")
                        .font(theme::font(11.0, theme::proportional()))
                        .color(p.faint),
                );
            }
        }
    });
}
