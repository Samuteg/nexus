use crate::app::{Dialog, NexusApp, ToastKind};
use crate::icons::{self, Icon};
use crate::theme::{self, Palette};
use crate::ui::widgets;
use egui::{Align, Align2, Key, Layout, RichText, Ui, Vec2};
use nexus_storage::vault;
use std::time::{SystemTime, UNIX_EPOCH};

/// Modal dialogs. The dialog state lives in `app.dialog`; every frame we take a
/// copy, render, and write the (possibly edited) value back, so typed text is
/// never lost. Only a confirm or cancel closes the dialog.
pub fn show(app: &mut NexusApp, ctx: &egui::Context) {
    let Some(dialog) = app.dialog.clone() else {
        app.dialog_focus_key = None;
        return;
    };
    let p = app.palette.clone();

    // Hand the keyboard to the dialog on the frame it opens. Gating this on
    // "nothing is focused" fails when the shortcut was invoked from the editor:
    // the editor keeps focus and the typed name lands in the note instead.
    let dialog_key = format!("{dialog:?}");
    let focus_field = app.dialog_focus_key.as_deref() != Some(dialog_key.as_str());
    app.dialog_focus_key = Some(dialog_key);

    // Backdrop: dims the app and swallows clicks that would otherwise reach the
    // editor behind the dialog.
    let screen = ctx.screen_rect();
    egui::Area::new(egui::Id::new("nexus_dialog_backdrop"))
        .order(egui::Order::Middle)
        .fixed_pos(screen.min)
        .show(ctx, |ui| {
            let (rect, _) = ui.allocate_exact_size(screen.size(), egui::Sense::click());
            ui.painter().rect_filled(
                rect,
                0.0,
                egui::Color32::from_black_alpha(if p.dark { 90 } else { 40 }),
            );
        });

    egui::Window::new("###dialogo")
        .title_bar(false)
        .collapsible(false)
        .resizable(false)
        .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
        .show(ctx, |ui| {
            ui.set_min_width(380.0);
            match dialog {
                Dialog::NewNote {
                    parent,
                    value,
                    template,
                } => {
                    let mut value = value;
                    let mut template = template;
                    let valid = !value.trim().is_empty();
                    text_field_dialog(
                        ui,
                        &p,
                        "Nova nota",
                        "Nome da nota:",
                        None,
                        &mut value,
                        focus_field,
                    );
                    // The selector only exists when the vault has templates;
                    // otherwise the dialog stays exactly as it was before.
                    let templates = app.discovered_templates();
                    if !templates.is_empty() {
                        ui.add_space(10.0);
                        ui.label(
                            RichText::new("Template")
                                .font(theme::font(12.0, theme::proportional()))
                                .color(p.muted),
                        );
                        let label = template
                            .as_deref()
                            .and_then(|rel| {
                                templates
                                    .iter()
                                    .find(|(candidate, _)| candidate == rel)
                                    .map(|(_, label)| label.clone())
                            })
                            .unwrap_or_else(|| "Nenhuma (nota vazia)".to_string());
                        egui::ComboBox::from_id_salt("nova_nota_template")
                            .selected_text(label)
                            .width(ui.available_width())
                            .show_ui(ui, |ui| {
                                ui.selectable_value(&mut template, None, "Nenhuma (nota vazia)");
                                for (rel, label) in &templates {
                                    ui.selectable_value(&mut template, Some(rel.clone()), label);
                                }
                            });
                    }
                    let (submit, cancel) = dialog_buttons(ui, &p, "Criar", valid);
                    if submit && value.trim().is_empty() {
                        app.show_toast(ToastKind::Error, "Dê um nome à nota", None);
                    } else if submit {
                        app.dialog = None;
                        app.create_note_from_template(&parent, &value, template.as_deref());
                    } else if cancel {
                        app.dialog = None;
                    } else {
                        app.dialog = Some(Dialog::NewNote {
                            parent,
                            value,
                            template,
                        });
                    }
                }
                Dialog::NewFolder { parent, value } => {
                    let mut value = value;
                    let valid = !value.trim().is_empty();
                    let (submit, cancel) = text_dialog(
                        ui,
                        &p,
                        "Nova pasta",
                        "Nome da pasta:",
                        None,
                        &mut value,
                        "Criar",
                        focus_field,
                        valid,
                    );
                    if submit && value.trim().is_empty() {
                        app.show_toast(ToastKind::Error, "Dê um nome à pasta", None);
                    } else if submit {
                        app.dialog = None;
                        app.create_folder(&parent, &value);
                    } else if cancel {
                        app.dialog = None;
                    } else {
                        app.dialog = Some(Dialog::NewFolder { parent, value });
                    }
                }
                Dialog::Rename { rel, is_dir, value } => {
                    let kind = if is_dir { "pasta" } else { "nota" };
                    let mut value = value;
                    let valid = !value.trim().is_empty();
                    let (submit, cancel) = text_dialog(
                        ui,
                        &p,
                        &format!("Renomear {kind}"),
                        "Novo nome:",
                        Some(&rel),
                        &mut value,
                        "Renomear",
                        focus_field,
                        valid,
                    );
                    if submit && value.trim().is_empty() {
                        app.show_toast(ToastKind::Error, "O nome não pode ficar vazio", None);
                    } else if submit {
                        app.dialog = None;
                        app.rename_item(&rel, &value);
                    } else if cancel {
                        app.dialog = None;
                    } else {
                        app.dialog = Some(Dialog::Rename { rel, is_dir, value });
                    }
                }
                Dialog::Trash { rel, is_dir } => {
                    let kind = if is_dir { "pasta" } else { "nota" };
                    ui.label(
                        RichText::new(format!("Mover {kind} para a lixeira?"))
                            .font(theme::font(16.0, theme::semibold()))
                            .color(p.strong),
                    );
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(&rel)
                            .font(theme::font(11.5, theme::proportional()))
                            .color(p.muted),
                    );
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new(
                            "O item vai para a pasta .nexus/trash do vault e pode ser recuperado.",
                        )
                        .font(theme::font(11.5, theme::proportional()))
                        .color(p.muted),
                    );
                    ui.add_space(14.0);
                    let mut done = false;
                    ui.horizontal(|ui| {
                        if widgets::danger_button(ui, "Mover para a lixeira", &p).clicked() {
                            app.trash_item(&rel);
                            app.dialog = None;
                            done = true;
                        }
                        ui.add_space(8.0);
                        if widgets::ghost_button(ui, "Cancelar", &p, false).clicked() {
                            app.dialog = None;
                            done = true;
                        }
                    });
                    if !done {
                        app.dialog = Some(Dialog::Trash { rel, is_dir });
                    }
                }
                Dialog::TrashBin => {
                    ui.set_min_width(520.0);
                    ui.label(
                        RichText::new("Lixeira do vault")
                            .font(theme::font(16.0, theme::semibold()))
                            .color(p.strong),
                    );
                    ui.add_space(3.0);
                    ui.label(
                        RichText::new("Os itens ficam em .nexus/trash até restaurar ou excluir.")
                            .font(theme::font(11.5, theme::proportional()))
                            .color(p.muted),
                    );
                    ui.add_space(10.0);

                    let pending_id = egui::Id::new("nexus_trash_pending_purge");
                    // A fresh dialog must never inherit a half-confirmed purge
                    // left behind by an Escape on a previous visit.
                    if focus_field {
                        ui.ctx().data_mut(|d| d.remove_temp::<String>(pending_id));
                    }
                    let mut pending: Option<String> = ui.ctx().data(|d| d.get_temp(pending_id));

                    let entries = app
                        .vault
                        .as_ref()
                        .map(|v| v.trash_entries())
                        .unwrap_or_else(|| Ok(Vec::new()));
                    match entries {
                        Ok(entries) if entries.is_empty() => {
                            widgets::empty_state(
                                ui,
                                Icon::Trash,
                                "Lixeira vazia",
                                "Itens excluídos aparecem aqui até serem restaurados ou apagados.",
                                None,
                                &p,
                            );
                        }
                        Ok(entries) => {
                            if pending
                                .as_deref()
                                .is_some_and(|name| !entries.iter().any(|e| e.trash_name == name))
                            {
                                pending = None;
                            }
                            egui::ScrollArea::vertical()
                                .max_height(320.0)
                                .auto_shrink([false, false])
                                .show(ui, |ui| {
                                    for entry in &entries {
                                        trash_row(ui, &p, entry, &mut pending, app);
                                    }
                                });
                        }
                        Err(err) => {
                            widgets::error_label(ui, &err, &p);
                        }
                    }

                    ui.ctx().data_mut(|d| match &pending {
                        Some(name) => d.insert_temp(pending_id, name.clone()),
                        None => {
                            d.remove_temp::<String>(pending_id);
                        }
                    });

                    ui.add_space(12.0);
                    if widgets::ghost_button(ui, "Fechar", &p, false).clicked() {
                        ui.ctx().data_mut(|d| d.remove_temp::<String>(pending_id));
                        app.dialog = None;
                    }
                }
                Dialog::Move {
                    rel,
                    is_dir,
                    destination,
                } => {
                    let kind = if is_dir { "pasta" } else { "nota" };
                    ui.label(
                        RichText::new(format!("Mover {kind}?"))
                            .font(theme::font(16.0, theme::semibold()))
                            .color(p.strong),
                    );
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(&rel)
                            .font(theme::font(11.5, theme::proportional()))
                            .color(p.muted),
                    );
                    ui.add_space(10.0);
                    ui.label(
                        RichText::new("Destino")
                            .font(theme::font(12.0, theme::proportional()))
                            .color(p.muted),
                    );
                    let dirs = app
                        .vault
                        .as_ref()
                        .map(|v| vault::collect_dirs(&v.tree))
                        .unwrap_or_default();
                    let mut destination = destination;
                    egui::ComboBox::from_id_salt("mover_destino")
                        .selected_text(display_dir(&destination))
                        .width(ui.available_width())
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut destination, String::new(), "Raiz do vault");
                            for dir in &dirs {
                                if dir != &rel {
                                    ui.selectable_value(&mut destination, dir.clone(), dir);
                                }
                            }
                        });
                    // Moving a folder into itself or a subfolder is invalid; block it.
                    let invalid = is_dir
                        && !destination.is_empty()
                        && (destination == rel || destination.starts_with(&format!("{rel}/")));
                    if invalid {
                        ui.add_space(4.0);
                        widgets::error_label(
                            ui,
                            "Escolha uma pasta fora da pasta selecionada.",
                            &p,
                        );
                    }
                    ui.add_space(14.0);
                    let mut done = false;
                    ui.horizontal(|ui| {
                        if widgets::primary_button_enabled(ui, "Mover", &p, !invalid).clicked() {
                            app.dialog = None;
                            app.move_item(&rel, &destination);
                            done = true;
                        }
                        ui.add_space(8.0);
                        if widgets::ghost_button(ui, "Cancelar", &p, false).clicked() {
                            app.dialog = None;
                            done = true;
                        }
                    });
                    if !done {
                        app.dialog = Some(Dialog::Move {
                            rel,
                            is_dir,
                            destination,
                        });
                    }
                }
                Dialog::Link { target, from } => {
                    ui.label(
                        RichText::new("Link para nota inexistente")
                            .font(theme::font(16.0, theme::semibold()))
                            .color(p.strong),
                    );
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new(&target)
                            .font(theme::font(13.0, theme::medium()))
                            .color(p.accent),
                    );
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(format!(
                            "Nenhuma nota com esse nome existe. Criar na mesma pasta de {}?",
                            widgets::note_title(&from)
                        ))
                        .font(theme::font(11.5, theme::proportional()))
                        .color(p.muted),
                    );
                    ui.add_space(14.0);
                    let folder = from
                        .rsplit_once('/')
                        .map(|(dir, _)| dir.to_string())
                        .unwrap_or_default();
                    let name = target.rsplit('/').next().unwrap_or(&target).to_string();
                    let mut done = false;
                    ui.horizontal(|ui| {
                        if widgets::primary_button(ui, "Criar nota", &p).clicked() {
                            app.dialog = None;
                            app.create_note(&folder, &name);
                            done = true;
                        }
                        ui.add_space(8.0);
                        if widgets::ghost_button(ui, "Cancelar", &p, false).clicked() {
                            app.dialog = None;
                            done = true;
                        }
                    });
                    if !done {
                        app.dialog = Some(Dialog::Link { target, from });
                    }
                }
            }
        });
}

/// Title, optional path hint, a text field bound back to the dialog state, and
/// Confirm/Cancel buttons. Returns `(confirm, cancel)`.
#[allow(clippy::too_many_arguments)]
fn text_dialog(
    ui: &mut Ui,
    p: &Palette,
    title: &str,
    label: &str,
    hint: Option<&str>,
    value: &mut String,
    confirm_label: &str,
    focus: bool,
    enabled: bool,
) -> (bool, bool) {
    text_field_dialog(ui, p, title, label, hint, value, focus);
    dialog_buttons(ui, p, confirm_label, enabled)
}

/// Title, label and single-line text field shared by every text dialog.
fn text_field_dialog(
    ui: &mut Ui,
    p: &Palette,
    title: &str,
    label: &str,
    hint: Option<&str>,
    value: &mut String,
    focus: bool,
) {
    ui.label(
        RichText::new(title)
            .font(theme::font(16.0, theme::semibold()))
            .color(p.strong),
    );
    ui.add_space(4.0);
    if let Some(hint) = hint {
        ui.label(
            RichText::new(hint)
                .font(theme::font(11.5, theme::proportional()))
                .color(p.muted),
        );
        ui.add_space(8.0);
    }
    ui.label(
        RichText::new(label)
            .font(theme::font(12.0, theme::proportional()))
            .color(p.muted),
    );
    let resp = ui.add(
        egui::TextEdit::singleline(value)
            .font(theme::font(13.5, theme::medium()))
            .desired_width(f32::INFINITY),
    );
    // Focus only on the opening frame: requesting focus every frame made it
    // impossible to select another field with the mouse.
    if focus {
        resp.request_focus();
    }
}

/// Confirm/cancel row shared by every dialog.
fn dialog_buttons(ui: &mut Ui, p: &Palette, confirm_label: &str, enabled: bool) -> (bool, bool) {
    ui.add_space(14.0);
    let enter = enabled && ui.input(|i| i.key_pressed(Key::Enter));
    let mut confirm = enter;
    let mut cancel = false;
    ui.horizontal(|ui| {
        if widgets::primary_button_enabled(ui, confirm_label, p, enabled).clicked() {
            confirm = true;
        }
        ui.add_space(8.0);
        if widgets::ghost_button(ui, "Cancelar", p, false).clicked() {
            cancel = true;
        }
    });
    (confirm, cancel)
}

fn display_dir(dir: &str) -> String {
    if dir.is_empty() {
        "Raiz do vault".to_string()
    } else {
        dir.to_string()
    }
}

/// One bin row: icon, original name/path/date, and its two actions. Purging
/// needs a second click on the same row, so a single click never deletes.
fn trash_row(
    ui: &mut Ui,
    p: &Palette,
    entry: &vault::TrashEntry,
    pending: &mut Option<String>,
    app: &mut NexusApp,
) {
    ui.horizontal(|ui| {
        let (icon_rect, _) = ui.allocate_exact_size(Vec2::splat(18.0), egui::Sense::hover());
        icons::paint_at(
            ui.painter(),
            icon_rect.center(),
            14.0,
            if entry.is_dir {
                Icon::Folder
            } else {
                Icon::File
            },
            p.muted,
        );
        ui.vertical(|ui| {
            ui.label(
                RichText::new(trash_display_name(entry))
                    .font(theme::font(12.5, theme::medium()))
                    .color(p.strong),
            );
            let path = entry
                .original_rel
                .as_deref()
                .unwrap_or("local original desconhecido");
            ui.label(
                RichText::new(path)
                    .font(theme::font(10.5, theme::proportional()))
                    .color(p.muted),
            );
            if let Some(when) = entry.trashed_at.and_then(format_trash_time) {
                ui.label(
                    RichText::new(when)
                        .font(theme::font(10.5, theme::proportional()))
                        .color(p.faint),
                );
            }
        });
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if pending.as_deref() == Some(entry.trash_name.as_str()) {
                if widgets::ghost_button(ui, "Cancelar", p, false).clicked() {
                    *pending = None;
                }
                if widgets::danger_button(ui, "Confirmar", p).clicked() {
                    app.purge_trash_item(&entry.trash_name);
                    *pending = None;
                }
                ui.label(
                    RichText::new("Excluir permanentemente?")
                        .font(theme::font(10.5, theme::proportional()))
                        .color(p.danger),
                );
            } else {
                if widgets::danger_button(ui, "Excluir permanentemente", p).clicked() {
                    *pending = Some(entry.trash_name.clone());
                }
                if widgets::ghost_button(ui, "Restaurar", p, false).clicked() {
                    app.restore_trash_item(&entry.trash_name);
                    *pending = None;
                }
            }
        });
    });
    widgets::divider(ui, p);
}

fn trash_display_name(entry: &vault::TrashEntry) -> String {
    if let Some(rel) = &entry.original_rel {
        return rel.rsplit('/').next().unwrap_or(rel).to_string();
    }
    match entry.trash_name.split_once('-') {
        Some((stamp, rest))
            if !stamp.is_empty()
                && !rest.is_empty()
                && stamp.chars().all(|c| c.is_ascii_digit()) =>
        {
            rest.to_string()
        }
        _ => entry.trash_name.clone(),
    }
}

fn format_trash_time(at: SystemTime) -> Option<String> {
    let secs = at.duration_since(UNIX_EPOCH).ok()?.as_secs();
    Some(nexus_core::clock::timestamp(secs))
}
