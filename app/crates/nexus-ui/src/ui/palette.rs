use crate::app::{Command, NexusApp};
use crate::icons::{self, Icon};
use crate::theme;
use crate::ui::widgets;
use egui::{
    Align, Align2, Color32, Key, Layout, Modifiers, RichText, Rounding, Sense, Stroke, Vec2,
};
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

#[derive(Clone, Copy, PartialEq, Eq)]
enum RowKind {
    Note,
    Command,
    Link,
}

struct Row {
    label: String,
    hint: String,
    action: Action,
    kind: RowKind,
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
    (Command::ToggleGraph, "Abrir grafo", "Ctrl+G"),
    (
        Command::ToggleOutline,
        "Mostrar estrutura da nota",
        "Ctrl+Shift+O",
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
            kind: RowKind::Command,
        });
    }

    if query.is_empty() {
        // Recent notes first so the palette doubles as a quick switcher.
        for rel in app.recent_notes.iter().take(6) {
            rows.push(Row {
                label: widgets::note_title(rel),
                hint: folder_hint(rel),
                action: Action::Open(rel.clone()),
                kind: RowKind::Note,
            });
        }
    } else {
        for note in select_notes(notes, &query) {
            rows.push(Row {
                label: note.title.clone(),
                hint: note.hint.clone(),
                action: Action::Open(note.rel.clone()),
                kind: RowKind::Note,
            });
        }
    }

    // Links of the active note, resolved outgoing links first, then backlinks.
    if let Some(tab) = app.active.and_then(|idx| app.tabs.get(idx)) {
        if let Some(conn) = app.connections.as_ref().filter(|c| c.rel == tab.rel) {
            for (_, resolved) in &conn.outgoing {
                let Some(dst) = resolved else { continue };
                let row = Row {
                    label: widgets::note_title(dst),
                    hint: format!("Link de saída · {}", folder_hint(dst)),
                    action: Action::Open(dst.clone()),
                    kind: RowKind::Link,
                };
                if query.is_empty() || row.label.to_lowercase().contains(&query) {
                    rows.push(row);
                }
            }
            for backlink in &conn.backlinks {
                if conn
                    .outgoing
                    .iter()
                    .any(|(_, resolved)| resolved.as_deref() == Some(backlink.rel.as_str()))
                {
                    continue;
                }
                let row = Row {
                    label: backlink.title.clone(),
                    hint: format!("Backlink · {}", folder_hint(&backlink.rel)),
                    action: Action::Open(backlink.rel.clone()),
                    kind: RowKind::Link,
                };
                if query.is_empty() || row.label.to_lowercase().contains(&query) {
                    rows.push(row);
                }
            }
        }
    }

    rows
}

fn tab_kind(tab: u8) -> RowKind {
    match tab {
        0 => RowKind::Note,
        1 => RowKind::Command,
        _ => RowKind::Link,
    }
}

/// Indices of the rows visible in one palette tab, in display order.
fn rows_for_tab(rows: &[Row], tab: u8) -> Vec<usize> {
    let wanted = tab_kind(tab);
    rows.iter()
        .enumerate()
        .filter(|(_, row)| row.kind == wanted)
        .map(|(i, _)| i)
        .collect()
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
    let tab_id = egui::Id::new("nexus.palette.tab");
    let mut tab = ctx.data(|d| d.get_temp::<u8>(tab_id).unwrap_or(0));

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

    let (up, down, enter) = ctx.input_mut(|i| {
        (
            i.consume_key(Modifiers::NONE, Key::ArrowUp),
            i.consume_key(Modifiers::NONE, Key::ArrowDown),
            i.consume_key(Modifiers::NONE, Key::Enter),
        )
    });
    // Shift+Tab must win over Tab: `consume_key` ignores extra Shift/Alt.
    let prev_tab = ctx.input_mut(|i| i.consume_key(Modifiers::SHIFT, Key::Tab));
    let next_tab = ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Tab));
    if prev_tab || next_tab {
        tab = if prev_tab {
            (tab + 2) % 3
        } else {
            (tab + 1) % 3
        };
        app.palette_sel = 0;
        app.palette_focus = true;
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
                let mut sel = app.palette_sel;
                let width = 680.0_f32.min(ctx.screen_rect().width() - 48.0);
                ui.set_min_width(width);
                ui.set_max_width(width);

                // Search row: magnifier, query, result count and ESC badge.
                let visible_count = rows_for_tab(&rows, tab).len();
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    icons::paint_at(
                        ui.painter(),
                        ui.cursor().min + Vec2::new(9.0, 9.0),
                        14.0,
                        Icon::Search,
                        p.muted,
                    );
                    ui.add_space(22.0);
                    let mut query = app.palette_query.clone();
                    let resp = ui.add(
                        egui::TextEdit::singleline(&mut query)
                            .hint_text("Buscar notas, comandos e links…")
                            .font(theme::font(16.0, theme::proportional()))
                            .desired_width(f32::INFINITY)
                            .frame(false),
                    );
                    if app.palette_focus {
                        resp.request_focus();
                        app.palette_focus = false;
                    }
                    if query != app.palette_query {
                        app.palette_query = query;
                        sel = 0;
                    }
                    let count = if visible_count == 1 {
                        "1 resultado".to_string()
                    } else {
                        format!("{visible_count} resultados")
                    };
                    ui.label(
                        RichText::new(count)
                            .font(theme::font(theme::font_size::SMALL, theme::proportional()))
                            .color(p.muted),
                    );
                    widgets::kbd(ui, "ESC", &p);
                });
                ui.add_space(6.0);
                ui.separator();
                ui.add_space(4.0);

                // Groups: Notas / Ações / Links (mirrors the reference tabs).
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    for (idx, label, icon) in [
                        (0u8, "Notas", Icon::File),
                        (1, "Ações", Icon::Command),
                        (2, "Links", Icon::Link),
                    ] {
                        let active = tab == idx;
                        let (rect, resp) =
                            ui.allocate_exact_size(Vec2::new(96.0, 32.0), Sense::click());
                        if active {
                            ui.painter()
                                .rect_filled(rect, Rounding::same(8.0), p.accent_soft);
                            ui.painter().rect_stroke(
                                rect,
                                Rounding::same(8.0),
                                Stroke::new(1.0_f32, p.border),
                            );
                        } else if resp.hovered() {
                            ui.painter().rect_filled(rect, Rounding::same(8.0), p.hover);
                        }
                        if resp.has_focus() {
                            widgets::focus_ring(ui, rect, &p);
                        }
                        icons::paint_at(
                            ui.painter(),
                            egui::pos2(rect.left() + 16.0, rect.center().y),
                            12.0,
                            icon,
                            if active { p.accent_text } else { p.muted },
                        );
                        ui.painter().text(
                            egui::pos2(rect.left() + 28.0, rect.center().y),
                            Align2::LEFT_CENTER,
                            label,
                            theme::font(theme::font_size::BUTTON, theme::medium()),
                            if active { p.strong } else { p.muted },
                        );
                        if resp.clicked() && tab != idx {
                            tab = idx;
                            sel = 0;
                        }
                    }
                });
                ui.add_space(8.0);

                let visible = rows_for_tab(&rows, tab);
                let len = visible.len();
                let moved = up || down || next_tab || prev_tab;
                let mut picked: Option<Action> = None;
                if len == 0 {
                    ui.add_space(6.0);
                    let message = if app.palette_query.trim().is_empty() {
                        match tab {
                            0 => "Nenhuma nota recente — digite para buscar no vault.",
                            1 => "Nenhuma ação disponível.",
                            _ => "Abra uma nota para ver seus links aqui.",
                        }
                    } else {
                        "Nada encontrado para essa busca."
                    };
                    ui.label(
                        egui::RichText::new(message)
                            .font(theme::font(theme::font_size::BODY, theme::proportional()))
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
                    let section = match tab_kind(tab) {
                        RowKind::Note => "ABRIR NOTA",
                        RowKind::Command => "AÇÕES",
                        RowKind::Link => "LINKS",
                    };
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(section)
                            .font(theme::font(theme::font_size::MICRO, theme::semibold()))
                            .color(p.faint),
                    );
                    ui.add_space(2.0);
                    picked = egui::ScrollArea::vertical()
                        .max_height(360.0)
                        .show(ui, |ui| {
                            let mut chosen: Option<Action> = None;
                            for (vi, &i) in visible.iter().enumerate() {
                                let row = &rows[i];
                                let active = vi == sel;
                                let icon = match row.kind {
                                    RowKind::Note => Icon::File,
                                    RowKind::Command => Icon::Command,
                                    RowKind::Link => Icon::Link,
                                };
                                let (rect, resp) = ui.allocate_exact_size(
                                    Vec2::new(ui.available_width(), 40.0),
                                    Sense::click(),
                                );
                                if active {
                                    ui.painter().rect_filled(
                                        rect,
                                        Rounding::same(8.0),
                                        p.accent_soft,
                                    );
                                } else if resp.hovered() {
                                    ui.painter().rect_filled(rect, Rounding::same(8.0), p.hover);
                                    sel = vi;
                                }
                                if resp.has_focus() {
                                    widgets::focus_ring(ui, rect, &p);
                                }
                                if active && moved {
                                    ui.scroll_to_rect(rect, None);
                                }
                                let icon_rect = egui::Rect::from_min_size(
                                    egui::pos2(rect.left() + 8.0, rect.center().y - 12.0),
                                    Vec2::splat(24.0),
                                );
                                ui.painter().rect_filled(
                                    icon_rect,
                                    Rounding::same(6.0),
                                    if active { p.accent } else { p.hover },
                                );
                                icons::paint_at(
                                    ui.painter(),
                                    icon_rect.center(),
                                    13.0,
                                    icon,
                                    if active { p.on_accent } else { p.muted },
                                );
                                ui.painter().text(
                                    egui::pos2(rect.left() + 42.0, rect.top() + 7.0),
                                    Align2::LEFT_TOP,
                                    &row.label,
                                    theme::font(theme::font_size::BODY, theme::medium()),
                                    if active { p.accent_text } else { p.text },
                                );
                                ui.painter().text(
                                    egui::pos2(rect.left() + 42.0, rect.top() + 24.0),
                                    Align2::LEFT_TOP,
                                    &row.hint,
                                    theme::font(theme::font_size::SMALL, theme::proportional()),
                                    p.muted,
                                );
                                if active {
                                    ui.painter().text(
                                        egui::pos2(rect.right() - 14.0, rect.center().y),
                                        Align2::RIGHT_CENTER,
                                        "↩",
                                        theme::font(theme::font_size::BUTTON, theme::mono()),
                                        p.muted,
                                    );
                                }
                                if resp.clicked() {
                                    chosen = Some(row.action.clone());
                                }
                            }
                            chosen
                        })
                        .inner;
                }
                ctx.data_mut(|d| d.insert_temp(tab_id, tab));

                // Footer with keyboard hints.
                ui.add_space(8.0);
                ui.separator();
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    widgets::kbd(ui, "↑ ↓", &p);
                    ui.label(
                        RichText::new("navegar")
                            .font(theme::font(theme::font_size::SMALL, theme::proportional()))
                            .color(p.muted),
                    );
                    widgets::kbd(ui, "Tab", &p);
                    ui.label(
                        RichText::new("próximo grupo")
                            .font(theme::font(theme::font_size::SMALL, theme::proportional()))
                            .color(p.muted),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(
                            RichText::new("Abrir: Enter · Fechar: Esc")
                                .font(theme::font(theme::font_size::SMALL, theme::proportional()))
                                .color(p.faint),
                        );
                    });
                });

                app.palette_sel = sel;

                // Mouse pick and Enter pick share one exit point.
                let picked = picked.or_else(|| {
                    if enter {
                        visible.get(sel).map(|i| rows[*i].action.clone())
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

    #[test]
    fn link_rows_cover_outgoing_and_backlinks_without_duplicates() {
        use crate::app::{Connections, Tab};
        use nexus_storage::index::Backlink;
        use nexus_storage::settings::Settings;
        use std::time::Instant;

        let mut app = NexusApp::new(Settings::default(), None);
        app.tabs.push(Tab::new(
            "notes/a.md",
            "# A\n\n[[c]] e [[missing]]".to_string(),
            false,
        ));
        app.active = Some(0);
        app.palette_query = String::new();
        app.connections = Some(Connections {
            rel: "notes/a.md".to_string(),
            backlinks: vec![
                Backlink {
                    rel: "notes/b.md".to_string(),
                    title: "B".to_string(),
                    context: String::new(),
                },
                Backlink {
                    rel: "notes/c.md".to_string(),
                    title: "C".to_string(),
                    context: String::new(),
                },
            ],
            outgoing: vec![
                ("C".to_string(), Some("notes/c.md".to_string())),
                ("missing".to_string(), None),
            ],
            related: Vec::new(),
            built_at: Instant::now(),
        });

        let rows = build_rows(&app, &[], &[]);
        let links: Vec<&Row> = rows.iter().filter(|r| r.kind == RowKind::Link).collect();
        assert_eq!(links.len(), 2, "c aparece uma vez; link não resolvido sai");
        assert_eq!(links[0].label, "c");
        assert_eq!(links[1].label, "B");
        assert!(links[0].hint.contains("Link de saída"));
        assert!(links[1].hint.contains("Backlink"));

        app.palette_query = "b".to_string();
        let filtered = build_rows(&app, &[], &[]);
        let links: Vec<&Row> = filtered
            .iter()
            .filter(|r| r.kind == RowKind::Link)
            .collect();
        assert_eq!(links.len(), 1);
        assert_eq!(links[0].label, "B");
    }

    #[test]
    fn tabs_keep_only_their_own_kind_and_reset_indices() {
        let rows = vec![
            Row {
                label: "Nota".to_string(),
                hint: String::new(),
                action: Action::Open("a.md".to_string()),
                kind: RowKind::Note,
            },
            Row {
                label: "Ação".to_string(),
                hint: String::new(),
                action: Action::Command(Command::Save),
                kind: RowKind::Command,
            },
            Row {
                label: "Link".to_string(),
                hint: String::new(),
                action: Action::Open("b.md".to_string()),
                kind: RowKind::Link,
            },
            Row {
                label: "Outra nota".to_string(),
                hint: String::new(),
                action: Action::Open("c.md".to_string()),
                kind: RowKind::Note,
            },
        ];
        assert_eq!(rows_for_tab(&rows, 0), vec![0, 3]);
        assert_eq!(rows_for_tab(&rows, 1), vec![1]);
        assert_eq!(rows_for_tab(&rows, 2), vec![2]);
    }
}
