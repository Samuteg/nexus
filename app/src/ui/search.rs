use crate::app::NexusApp;
use crate::theme;
use crate::ui::widgets;
use egui::{Align, Id, Key, Layout, RichText, ScrollArea, Ui};

pub fn show(app: &mut NexusApp, ui: &mut Ui) {
    let p = app.palette.clone();
    ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.label(
                RichText::new("Busca")
                    .font(theme::font(15.0, theme::semibold()))
                    .color(p.strong),
            );
            ui.add_space(6.0);

            let mut query = app.search_query.clone();
            let field = egui::TextEdit::singleline(&mut query)
                .hint_text("Buscar títulos, textos e #tags…")
                .desired_width(ui.available_width())
                .id(Id::new("nexus_search_field"));
            let resp = ui.add(field);
            if query != app.search_query {
                app.note_search_query(&query);
            }
            if app.search_focus {
                resp.request_focus();
                app.search_focus = false;
            }
            if resp.has_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                if let Some(first) = app.search_results.first() {
                    let rel = first.rel.clone();
                    app.open_note(&rel);
                }
            }
            ui.add_space(8.0);

            if app.index.is_none() {
                ui.label(
                    RichText::new("Indexando o vault… a busca fica disponível em instantes.")
                        .font(theme::font(12.0, theme::proportional()))
                        .color(p.faint),
                );
                return;
            }

            if app.search_query.is_empty() {
                ui.label(
                    RichText::new("Digite para pesquisar em todo o vault.")
                        .font(theme::font(12.0, theme::proportional()))
                        .color(p.muted),
                );
                ui.add_space(6.0);
                widgets::kbd(ui, "Ctrl+F", &p);
                ui.label(
                    RichText::new(" abre a busca")
                        .font(theme::font(11.0, theme::proportional()))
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
                .font(theme::font(11.0, theme::proportional()))
                .color(p.faint),
            );
            ui.add_space(4.0);

            if count == 0 {
                ui.add_space(10.0);
                ui.label(
                    RichText::new("Nada encontrado.")
                        .font(theme::font(12.5, theme::medium()))
                        .color(p.muted),
                );
                ui.label(
                    RichText::new("Tente outra palavra ou busque por uma #tag.")
                        .font(theme::font(11.0, theme::proportional()))
                        .color(p.faint),
                );
                return;
            }

            for hit in app.search_results.clone() {
                let active = app
                    .active
                    .and_then(|i| app.tabs.get(i))
                    .map(|t| t.rel == hit.rel)
                    .unwrap_or(false);
                let row = widgets::list_row(ui, &hit.title, Some(&hit.snippet), active, &p);
                if row.clicked() {
                    app.open_note(&hit.rel);
                }
                let path = RichText::new(&hit.rel)
                    .font(theme::font(9.5, theme::proportional()))
                    .color(p.faint);
                ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                    ui.label(path);
                });
            }
        });
}
