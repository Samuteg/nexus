use crate::app::{Dialog, NexusApp};
use crate::icons::Icon;
use crate::theme::{self, font_size};
use crate::ui::widgets;
use egui::{Align, Layout, RichText, Ui};

enum Action {
    Open(String),
    CreateLink { target: String, from: String },
}

/// Right panel: note properties, backlinks, outgoing links (with "create" for
/// unresolved ones) and tag-related notes.
pub fn show(app: &mut NexusApp, ui: &mut Ui) {
    let mut action: Option<Action> = None;
    {
        // Shared borrow for the whole rendering pass: no palette or connection
        // clone per frame. Clicks are queued and applied after the borrow ends.
        let view: &NexusApp = app;
        let p = &view.palette;
        ui.set_min_width(ui.available_width().min(270.0));

        egui::ScrollArea::vertical().show(ui, |ui| {
            ui.with_layout(Layout::top_down(Align::Min), |ui| {
                ui.add_space(12.0);
                widgets::heading(ui, "Conexões", theme::font_size::HEADING, p);
                ui.add_space(10.0);

                let Some(tab_idx) = view.active else {
                    widgets::empty_state(
                        ui,
                        Icon::Network,
                        "Nenhuma nota aberta",
                        "Abra uma nota para ver backlinks, links de saída e notas relacionadas.",
                        None,
                        p,
                    );
                    return;
                };
                let Some(tab_rel) = view.tabs.get(tab_idx).map(|t| t.rel.as_str()) else {
                    return;
                };

                let title = widgets::note_title(tab_rel);
                ui.label(
                    RichText::new(&title)
                        .font(theme::font(font_size::SUBTITLE, theme::semibold()))
                        .color(p.strong),
                );
                ui.add_space(12.0);

                // ------------------------------------------------------------
                // Properties from the index (frontmatter + counters), borrowed.
                let props = view
                    .index
                    .as_ref()
                    .and_then(|index| index.get(tab_rel))
                    .map(|note| (&note.tags, note.words, note.chars));
                if let Some((tags, words, chars)) = props {
                    let mut shown = false;
                    if !tags.is_empty() {
                        widgets::section_label(ui, "Tags", p);
                        ui.add_space(4.0);
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            ui.spacing_mut().item_spacing.y = 4.0;
                            for tag in tags {
                                widgets::tag_chip(ui, tag, p);
                            }
                        });
                        ui.add_space(10.0);
                        shown = true;
                    }
                    if words > 0 {
                        ui.label(
                            RichText::new(format!("{words} palavras · {chars} caracteres"))
                                .font(theme::font(font_size::CAPTION, theme::proportional()))
                                .color(p.faint),
                        );
                        ui.add_space(10.0);
                        shown = true;
                    }
                    if shown {
                        widgets::divider(ui, p);
                        ui.add_space(8.0);
                    }
                }

                // ------------------------------------------------------------
                // Connections. While the background computation is stale, say
                // so with a real indeterminate indicator (no fake 50% bar).
                let Some(conn) = view.connections.as_ref().filter(|c| c.rel == tab_rel) else {
                    widgets::loading_state(
                        ui,
                        "Calculando conexões…",
                        "As conexões aparecem em instantes.",
                        p,
                    );
                    return;
                };

                let mut any = false;

                if !conn.backlinks.is_empty() {
                    widgets::section_label(ui, "Notas que apontam aqui", p);
                    ui.add_space(4.0);
                    let nav = widgets::ListNav::new("nexus.right.backlinks");
                    let (selected, activate) = nav.handle(ui, conn.backlinks.len());
                    let focused = nav.focused(ui);
                    for (i, backlink) in conn.backlinks.iter().enumerate() {
                        let is_focused = focused && i == selected;
                        let btn = widgets::ghost_button(ui, &backlink.title, p, is_focused);
                        if is_focused {
                            widgets::focus_ring(ui, btn.rect, p);
                            ui.scroll_to_rect(btn.rect, None);
                        }
                        if btn.clicked() {
                            nav.select(ui, i);
                            action = Some(Action::Open(backlink.rel.clone()));
                        }
                        if !backlink.context.is_empty() {
                            ui.label(
                                RichText::new(backlink.context.as_str())
                                    .font(theme::font(font_size::SMALL, theme::proportional()))
                                    .color(p.muted),
                            );
                        }
                        ui.add_space(6.0);
                    }
                    if activate {
                        if let Some(backlink) = conn.backlinks.get(selected) {
                            action = Some(Action::Open(backlink.rel.clone()));
                        }
                    }
                    ui.add_space(10.0);
                    any = true;
                }

                if !conn.outgoing.is_empty() {
                    widgets::section_label(ui, "Links desta nota", p);
                    ui.add_space(4.0);
                    let nav = widgets::ListNav::new("nexus.right.outgoing");
                    let (selected, activate) = nav.handle(ui, conn.outgoing.len());
                    let focused = nav.focused(ui);
                    for (i, (target, resolved)) in conn.outgoing.iter().enumerate() {
                        let label = widgets::note_title(target);
                        let is_focused = focused && i == selected;
                        match resolved {
                            Some(dst) => {
                                let btn = widgets::ghost_button(ui, &label, p, is_focused);
                                if is_focused {
                                    widgets::focus_ring(ui, btn.rect, p);
                                    ui.scroll_to_rect(btn.rect, None);
                                }
                                if btn.clicked() {
                                    nav.select(ui, i);
                                    action = Some(Action::Open(dst.clone()));
                                }
                            }
                            None => {
                                // Broken link: offer to create the note where the
                                // link was written.
                                let row = ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new(label.as_str())
                                            .font(theme::font(font_size::BUTTON, theme::medium()))
                                            .color(p.danger),
                                    );
                                    ui.add_space(6.0);
                                    if widgets::subtle_button(ui, "criar", p).clicked() {
                                        nav.select(ui, i);
                                        action = Some(Action::CreateLink {
                                            target: target.clone(),
                                            from: tab_rel.to_string(),
                                        });
                                    }
                                });
                                if is_focused {
                                    widgets::focus_ring(ui, row.response.rect, p);
                                    ui.scroll_to_rect(row.response.rect, None);
                                }
                                if row.response.clicked() {
                                    nav.select(ui, i);
                                }
                            }
                        }
                        ui.add_space(2.0);
                    }
                    if activate {
                        if let Some((target, resolved)) = conn.outgoing.get(selected) {
                            action = match resolved {
                                Some(dst) => Some(Action::Open(dst.clone())),
                                None => Some(Action::CreateLink {
                                    target: target.clone(),
                                    from: tab_rel.to_string(),
                                }),
                            };
                        }
                    }
                    ui.add_space(10.0);
                    any = true;
                }

                if !conn.related.is_empty() {
                    widgets::section_label(ui, "Notas relacionadas", p);
                    ui.add_space(4.0);
                    let nav = widgets::ListNav::new("nexus.right.related");
                    let (selected, activate) = nav.handle(ui, conn.related.len());
                    let focused = nav.focused(ui);
                    for (i, (rel, shared)) in conn.related.iter().enumerate() {
                        let title = widgets::note_title(rel);
                        let is_focused = focused && i == selected;
                        let btn = widgets::ghost_button(ui, &title, p, is_focused);
                        if is_focused {
                            widgets::focus_ring(ui, btn.rect, p);
                            ui.scroll_to_rect(btn.rect, None);
                        }
                        if btn.clicked() {
                            nav.select(ui, i);
                            action = Some(Action::Open(rel.clone()));
                        }
                        ui.label(
                            RichText::new(format!("{shared} tags em comum"))
                                .font(theme::font(font_size::MICRO, theme::proportional()))
                                .color(p.faint),
                        );
                        ui.add_space(4.0);
                    }
                    if activate {
                        if let Some((rel, _)) = conn.related.get(selected) {
                            action = Some(Action::Open(rel.clone()));
                        }
                    }
                    any = true;
                }

                // Notas orfas (globais): nao linkadas por nenhuma outra nota.
                let orphans = view.index.as_ref().map(|i| i.orphans()).unwrap_or_default();
                if !orphans.is_empty() {
                    widgets::section_label(ui, "Notas órfãs", p);
                    ui.add_space(4.0);
                    for rel in &orphans {
                        let title = widgets::note_title(rel);
                        if widgets::ghost_button(ui, &title, p, false).clicked() {
                            action = Some(Action::Open(rel.clone()));
                        }
                        ui.add_space(2.0);
                    }
                    ui.add_space(10.0);
                    any = true;
                }

                if !any {
                    widgets::empty_state(
                        ui,
                        Icon::Network,
                        "Sem conexões encontradas",
                        "Use [[links]] entre notas para construir o grafo aqui.",
                        None,
                        p,
                    );
                }
            });
        });
    }

    match action {
        Some(Action::Open(rel)) => app.open_note(&rel),
        Some(Action::CreateLink { target, from }) => {
            app.dialog = Some(Dialog::Link { target, from });
        }
        None => {}
    }
}
