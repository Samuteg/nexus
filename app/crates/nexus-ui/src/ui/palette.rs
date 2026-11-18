use crate::app::{Command, NexusApp};
use crate::theme;
use crate::ui::widgets;
use egui::{Align2, Color32, Key, Rounding, Sense, Stroke, Vec2};

/// One selectable row of the palette: either a command to run or a note to open.
#[derive(Clone)]
enum Action {
    Command(Command),
    Open(String),
}

struct Row {
    label: String,
    hint: String,
    action: Action,
}

/// Ctrl+K / Ctrl+P palette: fuzzy-ish filter over commands and note titles,
/// with Up/Down/Enter keyboard navigation and mouse selection.
pub fn show(app: &mut NexusApp, ctx: &egui::Context) {
    if !app.palette_open {
        return;
    }
    if app.vault.is_none() {
        app.palette_open = false;
        return;
    }
    let p = app.palette.clone();
    let rows = build_rows(app);

    // Backdrop: dims the workspace and closes the palette on click.
    let backdrop = egui::Area::new(egui::Id::new("paleta_fundo"))
        .order(egui::Order::Foreground)
        .fixed_pos(ctx.screen_rect().min)
        .show(ctx, |ui| {
            let (rect, resp) = ui.allocate_exact_size(ctx.screen_rect().size(), Sense::click());
            ui.painter()
                .rect_filled(rect, Rounding::same(0.0), Color32::from_black_alpha(70));
            resp.clicked()
        });
    if backdrop.inner {
        app.palette_open = false;
        app.palette_focus = false;
        return;
    }

    egui::Area::new(egui::Id::new("paleta_comandos"))
        .order(egui::Order::Tooltip)
        .anchor(Align2::CENTER_TOP, Vec2::new(0.0, 64.0))
        .show(ctx, |ui| {
            let frame = egui::Frame::none()
                .fill(p.card)
                .stroke(Stroke::new(1.0_f32, p.border))
                .rounding(Rounding::same(12.0))
                .shadow(egui::epaint::Shadow {
                    offset: Vec2::new(0.0, 10.0),
                    blur: 32.0,
                    spread: 0.0,
                    color: Color32::from_black_alpha(70),
                })
                .inner_margin(egui::Margin::symmetric(12.0, 12.0));
            frame.show(ui, |ui| {
                let width = ui.available_width().min(540.0);
                ui.set_min_width(width);
                ui.set_max_width(width);

                let mut query = app.palette_query.clone();
                let resp = ui.add(
                    egui::TextEdit::singleline(&mut query)
                        .hint_text("Digite um comando ou o nome de uma nota…")
                        .font(theme::font(14.0, theme::medium()))
                        .desired_width(f32::INFINITY),
                );
                if app.palette_focus {
                    resp.request_focus();
                    app.palette_focus = false;
                }
                let mut sel = app.palette_sel;
                if query != app.palette_query {
                    app.palette_query = query;
                    sel = 0;
                }

                let (up, down, enter) = ui.input(|i| {
                    (
                        i.key_pressed(Key::ArrowUp),
                        i.key_pressed(Key::ArrowDown),
                        i.key_pressed(Key::Enter),
                    )
                });
                let len = rows.len();
                let mut picked: Option<Action> = None;
                if len == 0 {
                    ui.add_space(6.0);
                    ui.label(
                        egui::RichText::new("Nada encontrado para essa busca")
                            .font(theme::font(12.5, theme::proportional()))
                            .color(p.muted),
                    );
                    sel = 0;
                } else {
                    sel = sel.min(len - 1);
                    if up {
                        sel = sel.saturating_sub(1);
                    }
                    if down {
                        sel = (sel + 1).min(len - 1);
                    }
                    ui.add_space(8.0);
                    picked = egui::ScrollArea::vertical()
                        .max_height(360.0)
                        .show(ui, |ui| {
                            let mut chosen: Option<Action> = None;
                            for (i, row) in rows.iter().enumerate() {
                                let active = i == sel;
                                let r =
                                    widgets::list_row(ui, &row.label, Some(&row.hint), active, &p);
                                if r.hovered() {
                                    sel = i;
                                }
                                if r.clicked() {
                                    chosen = Some(row.action.clone());
                                }
                            }
                            chosen
                        })
                        .inner;
                }
                app.palette_sel = sel;

                // Mouse pick and Enter pick share one exit point.
                let picked = picked.or_else(|| {
                    if enter && len > 0 {
                        Some(rows[sel].action.clone())
                    } else {
                        None
                    }
                });
                if let Some(action) = picked {
                    app.palette_open = false;
                    app.palette_query.clear();
                    app.palette_focus = false;
                    apply(app, action);
                }
            });
        });
}

fn apply(app: &mut NexusApp, action: Action) {
    match action {
        Action::Command(command) => app.run_command(command),
        Action::Open(rel) => app.open_note(&rel),
    }
}

fn build_rows(app: &NexusApp) -> Vec<Row> {
    let query = app.palette_query.trim().to_lowercase();
    let mut rows: Vec<Row> = Vec::new();

    const COMMANDS: &[(Command, &str, &str)] = &[
        (Command::NewNote, "Nova nota", "Ctrl+N"),
        (Command::NewFolder, "Nova pasta", ""),
        (Command::DailyNote, "Nota de hoje", "Ctrl+Shift+D"),
        (Command::Search, "Buscar em todo o vault", "Ctrl+F"),
        (Command::Save, "Salvar nota ativa", "Ctrl+S"),
        (Command::ToggleMode, "Alternar leitura/edição", "Ctrl+E"),
        (Command::ToggleTheme, "Alternar tema claro/escuro", ""),
        (Command::CloseTab, "Fechar aba atual", "Ctrl+W"),
        (Command::NextTab, "Próxima aba", "Ctrl+Tab"),
        (Command::PrevTab, "Aba anterior", ""),
        (Command::Reindex, "Reindexar o vault", "Ctrl+Shift+R"),
        (
            Command::ToggleSidebar,
            "Mostrar/ocultar barra lateral",
            "Ctrl+/",
        ),
        (
            Command::ToggleRight,
            "Mostrar/ocultar painel direito",
            "Ctrl+\\",
        ),
        (Command::Settings, "Configurações", "Ctrl+,"),
        (Command::Home, "Voltar à tela inicial", ""),
    ];
    for (command, label, shortcut) in COMMANDS {
        if !query.is_empty() && !label.to_lowercase().contains(&query) {
            continue;
        }
        let hint = if shortcut.is_empty() {
            "Comando".to_string()
        } else {
            format!("Comando · {shortcut}")
        };
        rows.push(Row {
            label: (*label).to_string(),
            hint,
            action: Action::Command(*command),
        });
    }

    let push_note = |rows: &mut Vec<Row>, rel: &str, title: &str| {
        let folder = rel
            .rsplit_once('/')
            .map(|(dir, _)| dir.to_string())
            .unwrap_or_else(|| "Raiz do vault".to_string());
        rows.push(Row {
            label: title.to_string(),
            hint: folder,
            action: Action::Open(rel.to_string()),
        });
    };

    if query.is_empty() {
        // Recent notes first so the palette doubles as a quick switcher.
        let recents: Vec<String> = app.recent_notes.iter().take(6).cloned().collect();
        for rel in &recents {
            let title = widgets::note_title(rel);
            push_note(&mut rows, rel, &title);
        }
    } else if let Some(index) = app.index.as_ref() {
        let mut matches: Vec<(&String, &nexus_storage::index::IndexedNote)> = index
            .entries
            .iter()
            .filter(|(_, note)| {
                note.title.to_lowercase().contains(&query)
                    || note.rel.to_lowercase().contains(&query)
            })
            .take(60)
            .collect();
        matches.sort_by_key(|a| a.1.title.to_lowercase());
        for (rel, note) in matches.into_iter().take(12) {
            push_note(&mut rows, rel, &note.title);
        }
    }

    rows
}
