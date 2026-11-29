use crate::app::{Dialog, NexusApp, ToastKind};
use crate::theme::{self, Palette};
use crate::ui::widgets;
use egui::{Align2, Key, RichText, Ui, Vec2};
use nexus_storage::vault;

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
                Dialog::NewNote { parent, value } => {
                    let mut value = value;
                    let valid = !value.trim().is_empty();
                    let (submit, cancel) = text_dialog(
                        ui,
                        &p,
                        "Nova nota",
                        "Nome da nota:",
                        None,
                        &mut value,
                        "Criar",
                        focus_field,
                        valid,
                    );
                    if submit && value.trim().is_empty() {
                        app.show_toast(ToastKind::Error, "Dê um nome à nota", None);
                    } else if submit {
                        app.dialog = None;
                        app.create_note(&parent, &value);
                    } else if cancel {
                        app.dialog = None;
                    } else {
                        app.dialog = Some(Dialog::NewNote { parent, value });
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
