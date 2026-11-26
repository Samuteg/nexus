use crate::app::NexusApp;
use crate::icons::Icon;
use crate::theme::{self, font_size};
use crate::ui::widgets;
use egui::{Align, Id, Layout, RichText, ScrollArea, Ui};
use std::time::Instant;

pub fn show(app: &mut NexusApp, ui: &mut Ui) {
    // Actions are applied after rendering so hits and the palette can be
    // borrowed by reference for the whole frame.
    let mut pending_open: Option<String> = None;
    let nav = widgets::ListNav::new("nexus.search.results");

    ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.label(
                RichText::new("Busca")
                    .font(theme::font(font_size::SUBTITLE, theme::semibold()))
                    .color(app.palette.strong),
            );
            ui.add_space(6.0);

            // Edit the live query instead of cloning it each frame.
            let field = egui::TextEdit::singleline(&mut app.search_query)
                .hint_text("Buscar títulos, textos e #tags…")
                .desired_width(ui.available_width())
                .id(Id::new("nexus_search_field"));
            let resp = ui.add(field);
            if resp.changed() {
                app.search_due = Some(Instant::now());
                nav.reset(ui);
            }
            if app.search_focus {
                resp.request_focus();
                app.search_focus = false;
            }
            // While typing, the field and the result list share the keyboard:
            // arrows move the highlighted hit and Enter opens it.
            let field_focused = resp.has_focus();
            ui.add_space(8.0);

            let p = &app.palette;
            if app.index.is_none() {
                widgets::loading_state(
                    ui,
                    "Indexando o vault…",
                    "A busca fica disponível em instantes.",
                    p,
                );
                return;
            }

            if app.search_query.is_empty() {
                ui.label(
                    RichText::new("Digite para pesquisar em todo o vault.")
                        .font(theme::font(font_size::LABEL, theme::proportional()))
                        .color(p.muted),
                );
                ui.add_space(6.0);
                widgets::kbd(ui, "Ctrl+F", p);
                ui.label(
                    RichText::new(" abre a busca")
                        .font(theme::font(font_size::CAPTION, theme::proportional()))
                        .color(p.faint),
                );
                return;
            }

            let count = app.search_results.len();
            ui.label(
                RichText::new(format!(
                    "{} resultado(s) para “{}”",
                    count, app.search_query
                ))
                .font(theme::font(font_size::CAPTION, theme::proportional()))
                .color(p.faint),
            );
            ui.add_space(4.0);

            if count == 0 {
                widgets::empty_state(
                    ui,
                    Icon::Search,
                    "Nada encontrado",
                    "Tente outra palavra ou busque por uma #tag.",
                    None,
                    p,
                );
                return;
            }

            let (selected, activate) = nav.handle_or(ui, count, field_focused);
            let focused = nav.focused(ui) || field_focused;

            for (i, hit) in app.search_results.iter().enumerate() {
                let active = app
                    .active
                    .and_then(|i| app.tabs.get(i))
                    .map(|t| t.rel == hit.rel)
                    .unwrap_or(false);
                let row = widgets::list_row_focused(
                    ui,
                    &hit.title,
                    Some(&hit.snippet),
                    active,
                    focused && i == selected,
                    p,
                );
                if row.clicked() {
                    nav.select(ui, i);
                    pending_open = Some(hit.rel.clone());
                }
                if focused && i == selected {
                    ui.scroll_to_rect(row.rect, None);
                }
                let path = RichText::new(hit.rel.as_str())
                    .font(theme::font(theme::font_size::TINY, theme::proportional()))
                    .color(p.faint);
                ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                    ui.label(path);
                });
            }
            if activate {
                if let Some(hit) = app.search_results.get(selected) {
                    pending_open = Some(hit.rel.clone());
                }
            }
        });

    if let Some(rel) = pending_open {
        app.open_note(&rel);
    }
}
