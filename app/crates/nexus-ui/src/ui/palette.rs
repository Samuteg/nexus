use crate::app::{Command, NexusApp};
use crate::theme;
use crate::ui::widgets;
use egui::{Align2, Color32, Key, Rounding, Sense, Stroke, Vec2};
use std::sync::Arc;
use std::time::Instant;

const PALETTE_CACHE_ID: &str = "nexus.palette.rows.v1";
/// Candidate cap before ranking, and the number of notes actually displayed.
const MATCH_CAP: usize = 60;
const MAX_NOTES: usize = 12;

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

/// Command metadata is static; build the strings once and reuse them.
struct CommandRow {
    label: &'static str,
    hint: String,
    lower_label: String,
    command: Command,
}

/// Note rows keep pre-lowercased fields so filtering never allocates.
struct NoteRow {
    rel: String,
    title: String,
    hint: String,
    lower_title: String,
    lower_rel: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct PaletteRevision {
    query: String,
    entries_len: usize,
    index_ptr: usize,
    dirty: Option<Instant>,
    recents_sig: u64,
}

#[derive(Clone)]
struct PaletteCache {
    revision: PaletteRevision,
    commands: Arc<Vec<CommandRow>>,
    notes: Arc<Vec<NoteRow>>,
}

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

fn build_command_rows() -> Vec<CommandRow> {
    COMMANDS
        .iter()
        .map(|(command, label, shortcut)| CommandRow {
            label,
            hint: if shortcut.is_empty() {
                "Comando".to_string()
            } else {
                format!("Comando · {shortcut}")
            },
            lower_label: label.to_lowercase(),
            command: *command,
        })
        .collect()
}

fn folder_hint(rel: &str) -> String {
    rel.rsplit_once('/')
        .map(|(dir, _)| dir.to_string())
        .unwrap_or_else(|| "Raiz do vault".to_string())
}

fn build_note_rows(app: &NexusApp) -> Vec<NoteRow> {
    let Some(index) = app.index.as_ref() else {
        return Vec::new();
    };
    index
        .entries
        .values()
        .map(|note| NoteRow {
            rel: note.rel.clone(),
            title: note.title.clone(),
            hint: folder_hint(&note.rel),
            lower_title: note.title.to_lowercase(),
            lower_rel: note.rel.to_lowercase(),
        })
        .collect()
}

fn hash_bytes(hash: &mut u64, bytes: &[u8]) {
    for byte in bytes {
        *hash = hash
            .wrapping_mul(0x1000_0000_01b3)
            .wrapping_add(u64::from(*byte));
    }
    *hash = hash.wrapping_mul(0x1000_0000_01b3).wrapping_add(0xff);
}

fn palette_revision(app: &NexusApp) -> PaletteRevision {
    let mut recents_sig = 0xcbf2_9ce4_8422_2325u64;
    for rel in app.recent_notes.iter() {
        hash_bytes(&mut recents_sig, rel.as_bytes());
    }
    PaletteRevision {
        query: app.palette_query.trim().to_lowercase(),
        entries_len: app.index.as_ref().map_or(0, |i| i.entries.len()),
        index_ptr: app.index.as_ref().map_or(0, |i| i as *const _ as usize),
        dirty: app.index.as_ref().and_then(|i| i.index_dirty_at),
        recents_sig,
    }
}

/// Returns cheaply-clonable handles to the cached command/note rows. The note
/// rows are rebuilt only when the query or the index changes.
fn palette_cache(app: &NexusApp, ctx: &egui::Context) -> (Arc<Vec<CommandRow>>, Arc<Vec<NoteRow>>) {
    let revision = palette_revision(app);
    let id = egui::Id::new(PALETTE_CACHE_ID);
    ctx.memory_mut(|m| {
        if let Some(cache) = m.data.get_temp::<PaletteCache>(id) {
            if cache.revision == revision {
                return (Arc::clone(&cache.commands), Arc::clone(&cache.notes));
            }
        }
        let commands = m
            .data
            .get_temp::<PaletteCache>(id)
            .map(|cache| Arc::clone(&cache.commands))
            .unwrap_or_else(|| Arc::new(build_command_rows()));
        let notes = Arc::new(build_note_rows(app));
        m.data.insert_temp(
            id,
            PaletteCache {
                revision,
                commands: Arc::clone(&commands),
                notes: Arc::clone(&notes),
            },
        );
        (commands, notes)
    })
}

/// Ranking key. The relative path breaks ties so the result matches the old
/// stable sort over the (rel-sorted) index entries.
fn note_key(note: &NoteRow) -> (&str, &str) {
    (note.lower_title.as_str(), note.rel.as_str())
}

/// First 60 matches in index order, then the best 12 by title. `select_nth`
/// avoids sorting all matches; only the selected prefix is sorted.
fn select_notes<'a>(notes: &'a [NoteRow], query: &str) -> Vec<&'a NoteRow> {
    let mut matches: Vec<&NoteRow> = Vec::new();
    for note in notes {
        if note.lower_title.contains(query) || note.lower_rel.contains(query) {
            matches.push(note);
            if matches.len() == MATCH_CAP {
                break;
            }
        }
    }
    if matches.len() > MAX_NOTES {
        matches.select_nth_unstable_by(MAX_NOTES, |a, b| note_key(a).cmp(&note_key(b)));
        matches.truncate(MAX_NOTES);
    }
    matches.sort_by(|a, b| note_key(a).cmp(&note_key(b)));
    matches
}

fn build_rows(app: &NexusApp, commands: &[CommandRow], notes: &[NoteRow]) -> Vec<Row> {
    let query = app.palette_query.trim().to_lowercase();
    let mut rows: Vec<Row> = Vec::new();

    for command in commands {
        if !query.is_empty() && !command.lower_label.contains(&query) {
            continue;
        }
        rows.push(Row {
            label: command.label.to_string(),
            hint: command.hint.clone(),
            action: Action::Command(command.command),
        });
    }

    if query.is_empty() {
        // Recent notes first so the palette doubles as a quick switcher.
        for rel in app.recent_notes.iter().take(6) {
            rows.push(Row {
                label: widgets::note_title(rel),
                hint: folder_hint(rel),
                action: Action::Open(rel.clone()),
            });
        }
    } else {
        for note in select_notes(notes, &query) {
            rows.push(Row {
                label: note.title.clone(),
                hint: note.hint.clone(),
                action: Action::Open(note.rel.clone()),
            });
        }
    }

    rows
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
    let (commands, notes) = palette_cache(app, ctx);
    let rows = build_rows(app, &commands, &notes);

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

#[cfg(test)]
mod tests {
    use super::*;

    fn note(title: &str, rel: &str) -> NoteRow {
        NoteRow {
            rel: rel.to_string(),
            title: title.to_string(),
            hint: folder_hint(rel),
            lower_title: title.to_lowercase(),
            lower_rel: rel.to_lowercase(),
        }
    }

    #[test]
    fn command_rows_filter_on_precomputed_lower_label() {
        let commands = build_command_rows();
        assert_eq!(commands.len(), COMMANDS.len());
        let matched: Vec<&str> = commands
            .iter()
            .filter(|c| c.lower_label.contains("nova"))
            .map(|c| c.label)
            .collect();
        assert_eq!(matched, vec!["Nova nota", "Nova pasta"]);
    }

    #[test]
    fn select_notes_caps_candidates_and_sorts_by_lower_title() {
        let notes: Vec<NoteRow> = (0..100)
            .map(|i| note(&format!("Title {i:03}"), &format!("notes/{i:03}.md")))
            .collect();
        let picked = select_notes(&notes, "title");
        assert_eq!(picked.len(), MAX_NOTES);
        assert_eq!(picked[0].rel, "notes/000.md");
        assert_eq!(picked[11].rel, "notes/011.md");
    }

    #[test]
    fn select_notes_uses_rel_as_a_stable_tie_breaker() {
        let notes = vec![
            note("Same", "b/same.md"),
            note("same", "a/same.md"),
            note("Same", "c/same.md"),
        ];
        let picked = select_notes(&notes, "same");
        let rels: Vec<&str> = picked.iter().map(|n| n.rel.as_str()).collect();
        assert_eq!(rels, vec!["a/same.md", "b/same.md", "c/same.md"]);
    }
}
