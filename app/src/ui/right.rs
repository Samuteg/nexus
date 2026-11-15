use crate::app::{Dialog, NexusApp};
use crate::icons::Icon;
use crate::theme;
use crate::ui::widgets;
use egui::{Align, Layout, RichText, Ui};

/// Right panel: note properties, backlinks, outgoing links (with "create" for
/// unresolved ones) and tag-related notes.
pub fn show(app: &mut NexusApp, ui: &mut Ui) {
    let p = app.palette.clone();
    ui.set_min_width(ui.available_width().min(270.0));

    egui::ScrollArea::vertical().show(ui, |ui| {
        ui.with_layout(Layout::top_down(Align::Min), |ui| {
            ui.add_space(12.0);
            widgets::heading(ui, "Conexões", 20.0, &p);
            ui.add_space(10.0);

            let Some(tab_idx) = app.active else {
                let _ = widgets::empty_state(
                    ui,
                    Icon::Network,
                    "Nenhuma nota aberta",
                    "Abra uma nota para ver backlinks, links de saída e notas relacionadas.",
                    None,
                    &p,
                );
                return;
            };
            let Some(tab_rel) = app.tabs.get(tab_idx).map(|t| t.rel.clone()) else {
                return;
            };

            let title = widgets::note_title(&tab_rel);
            ui.label(
                RichText::new(&title)
                    .font(theme::font(15.0, theme::semibold()))
                    .color(p.strong),
            );
            ui.add_space(12.0);

            // ----------------------------------------------------------------
            // Properties from the index (frontmatter + counters).
            let props = app
                .index
                .as_ref()
                .and_then(|index| index.get(&tab_rel))
                .map(|note| (note.tags.clone(), note.words, note.chars));
            if let Some((tags, words, chars)) = props {
                let mut shown = false;
                if !tags.is_empty() {
                    widgets::section_label(ui, "Tags", &p);
                    ui.add_space(4.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        ui.spacing_mut().item_spacing.y = 4.0;
                        for tag in &tags {
                            let _ = widgets::tag_chip(ui, tag, &p);
                        }
                    });
                    ui.add_space(10.0);
                    shown = true;
                }
                if words > 0 {
                    ui.label(
                        RichText::new(format!("{words} palavras · {chars} caracteres"))
                            .font(theme::font(11.0, theme::proportional()))
                            .color(p.faint),
                    );
                    ui.add_space(10.0);
                    shown = true;
                }
                if shown {
                    widgets::divider(ui, &p);
                    ui.add_space(8.0);
                }
            }

            // ----------------------------------------------------------------
            // Connections. While the background computation is stale, say so
            // instead of showing a blank panel.
            let Some(conn) = app.connections.as_ref().filter(|c| c.rel == tab_rel) else {
                ui.label(
                    RichText::new("Calculando conexões…")
                        .font(theme::font(12.0, theme::proportional()))
                        .color(p.muted),
                );
                ui.add_space(6.0);
                widgets::progress_bar(ui, 0.5, &p);
                return;
            };
            let conn = conn.clone();

            let mut any = false;

            if !conn.backlinks.is_empty() {
                widgets::section_label(ui, "Notas que apontam aqui", &p);
                ui.add_space(4.0);
                for backlink in &conn.backlinks {
                    let rel = backlink.rel.clone();
                    let title = backlink.title.clone();
                    let context = backlink.context.clone();
                    if widgets::ghost_button(ui, &title, &p, false).clicked() {
                        app.open_note(&rel);
                    }
                    if !context.is_empty() {
                        ui.label(
                            RichText::new(context)
                                .font(theme::font(10.5, theme::proportional()))
                                .color(p.muted),
                        );
                    }
                    ui.add_space(6.0);
                }
                ui.add_space(10.0);
                any = true;
            }

            if !conn.outgoing.is_empty() {
                widgets::section_label(ui, "Links desta nota", &p);
                ui.add_space(4.0);
                for (target, resolved) in &conn.outgoing {
                    let label = widgets::note_title(target);
                    match resolved {
                        Some(dst) => {
                            if widgets::ghost_button(ui, &label, &p, false).clicked() {
                                app.open_note(dst);
                            }
                        }
                        None => {
                            // Broken link: offer to create the note where the
                            // link was written.
                            ui.horizontal(|ui| {
                                let label = RichText::new(&label)
                                    .font(theme::font(12.5, theme::medium()))
                                    .color(p.danger);
                                ui.label(label);
                                ui.add_space(6.0);
                                if widgets::subtle_button(ui, "criar", &p).clicked() {
                                    app.dialog = Some(Dialog::Link {
                                        target: target.clone(),
                                        from: tab_rel.clone(),
                                    });
                                }
                            });
                        }
                    }
                    ui.add_space(2.0);
                }
                ui.add_space(10.0);
                any = true;
            }

            if !conn.related.is_empty() {
                widgets::section_label(ui, "Notas relacionadas", &p);
                ui.add_space(4.0);
                for (rel, shared) in &conn.related {
                    let rel = rel.clone();
                    let shared = *shared;
                    let title = widgets::note_title(&rel);
                    if widgets::ghost_button(ui, &title, &p, false).clicked() {
                        app.open_note(&rel);
                    }
                    ui.label(
                        RichText::new(format!("{shared} tags em comum"))
                            .font(theme::font(10.0, theme::proportional()))
                            .color(p.faint),
                    );
                    ui.add_space(4.0);
                }
                any = true;
            }

            if !any {
                ui.label(
                    RichText::new("Sem conexões encontradas")
                        .font(theme::font(12.0, theme::proportional()))
                        .color(p.muted),
                );
                ui.add_space(4.0);
                ui.label(
                    RichText::new("Use [[links]] entre notas para construir o grafo aqui.")
                        .font(theme::font(11.0, theme::proportional()))
                        .color(p.faint),
                );
            }
        });
    });
}
