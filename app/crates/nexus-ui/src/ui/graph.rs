//! Graph workspace: a painter-based canvas of notes and their links.
//!
//! All data comes from the index already held by `NexusApp`. Layout and camera
//! are transient UI state: they are never written to the vault or settings.

use crate::app::NexusApp;
use crate::icons::Icon;
use crate::theme::{self, Palette};
use crate::ui::widgets;
use egui::{
    pos2, vec2, Align, Align2, Color32, Frame, Layout, RichText, Rounding, ScrollArea, Sense,
    Stroke, Ui, UiBuilder, Vec2,
};
use nexus_storage::repository::VaultRepository;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::hash::{Hash, Hasher};

#[derive(Clone)]
struct Node {
    rel: String,
    title: String,
    tags: Vec<String>,
    orphan: bool,
    degree: usize,
    pos: Vec2,
}

#[derive(Clone, Copy)]
struct Edge {
    a: usize,
    b: usize,
}

pub struct GraphState {
    signature: u64,
    nodes: Vec<Node>,
    edges: Vec<Edge>,
    by_rel: HashMap<String, usize>,
    camera: Vec2,
    zoom: f32,
    selected: Option<String>,
    hovered: Option<String>,
    filter_tags: BTreeSet<String>,
    filter_folder: String,
    orphans_only: bool,
    local_focus: bool,
    global_scope: bool,
    show_tags: bool,
    fit_requested: bool,
}

impl Default for GraphState {
    fn default() -> Self {
        Self {
            signature: 0,
            nodes: Vec::new(),
            edges: Vec::new(),
            by_rel: HashMap::new(),
            camera: Vec2::ZERO,
            zoom: 1.0,
            selected: None,
            hovered: None,
            filter_tags: BTreeSet::new(),
            filter_folder: String::new(),
            orphans_only: false,
            local_focus: false,
            global_scope: true,
            show_tags: true,
            fit_requested: false,
        }
    }
}

impl GraphState {
    fn clear_filters(&mut self) {
        self.filter_tags.clear();
        self.filter_folder.clear();
        self.orphans_only = false;
        self.local_focus = false;
    }
}

/// Cheap revision of everything that changes the graph. Avoids re-querying
/// SQLite and re-running the layout on every painted frame.
fn signature(app: &NexusApp) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    if let Some(index) = &app.index {
        for (rel, note) in &index.entries {
            rel.hash(&mut hasher);
            note.tags.len().hash(&mut hasher);
            for tag in &note.tags {
                tag.hash(&mut hasher);
            }
            for link in &note.links {
                link.target.hash(&mut hasher);
            }
        }
        index.orphans().len().hash(&mut hasher);
    }
    hasher.finish()
}

fn pair(a: &str, b: &str) -> (String, String) {
    if a <= b {
        (a.to_string(), b.to_string())
    } else {
        (b.to_string(), a.to_string())
    }
}

fn rebuild(app: &NexusApp, state: &mut GraphState) {
    state.nodes.clear();
    state.edges.clear();
    state.by_rel.clear();

    let Some(index) = app.index.as_ref() else {
        return;
    };
    let orphan_set: BTreeSet<String> = index.orphans().into_iter().collect();
    let vault: Option<&dyn VaultRepository> = app.vault.as_ref().map(|v| v as &dyn VaultRepository);

    // One pass over outgoing links gives a deduplicated undirected edge set.
    let mut pairs: BTreeSet<(String, String)> = BTreeSet::new();
    if let Some(vault) = vault {
        for rel in index.entries.keys() {
            for (_, resolved) in index.outgoing(vault, rel) {
                let Some(dst) = resolved else { continue };
                if dst == *rel || !index.entries.contains_key(&dst) {
                    continue;
                }
                pairs.insert(pair(rel, &dst));
            }
        }
    }

    let mut degree: HashMap<&str, usize> = HashMap::new();
    for (a, b) in &pairs {
        *degree.entry(a.as_str()).or_default() += 1;
        *degree.entry(b.as_str()).or_default() += 1;
    }

    let old_pos: HashMap<String, Vec2> = state
        .nodes
        .iter()
        .map(|node| (node.rel.clone(), node.pos))
        .collect();
    let count = index.entries.len();
    let radius = (120.0 + count as f32 * 9.0).clamp(170.0, 520.0);
    for (i, (rel, entry)) in index.entries.iter().enumerate() {
        let pos = old_pos.get(rel).copied().unwrap_or_else(|| {
            let angle = i as f32 / count.max(1) as f32 * std::f32::consts::TAU;
            vec2(angle.cos() * radius, angle.sin() * radius)
        });
        state.by_rel.insert(rel.clone(), state.nodes.len());
        state.nodes.push(Node {
            rel: rel.clone(),
            title: entry.title.clone(),
            tags: entry.tags.clone(),
            orphan: orphan_set.contains(rel),
            degree: degree.get(rel.as_str()).copied().unwrap_or(0),
            pos,
        });
    }
    for (a, b) in pairs {
        if let (Some(a), Some(b)) = (state.by_rel.get(&a), state.by_rel.get(&b)) {
            state.edges.push(Edge { a: *a, b: *b });
        }
    }

    relax(state.nodes.len(), &state.edges, &mut state.nodes);
}

/// A few force iterations turn the initial circle into a readable shape.
/// Iterations are capped so large vaults stay responsive.
fn relax(count: usize, edges: &[Edge], nodes: &mut [Node]) {
    if count < 2 {
        return;
    }
    let iterations = if count > 180 { 10 } else { 45 };
    for _ in 0..iterations {
        let mut delta = vec![Vec2::ZERO; count];
        for i in 0..count {
            for j in (i + 1)..count {
                let away = nodes[j].pos - nodes[i].pos;
                let dist = away.length();
                if dist > 0.01 && dist < 140.0 {
                    let push = away / dist * (140.0 - dist) * 0.08;
                    delta[i] -= push;
                    delta[j] += push;
                }
            }
            // Gentle pull towards the centre keeps components from drifting.
            delta[i] -= nodes[i].pos * 0.0015;
        }
        for edge in edges {
            let along = nodes[edge.b].pos - nodes[edge.a].pos;
            let dist = along.length();
            if dist > 170.0 {
                let pull = along / dist * (dist - 170.0) * 0.025;
                delta[edge.a] += pull;
                delta[edge.b] -= pull;
            }
        }
        for (node, move_by) in nodes.iter_mut().zip(delta) {
            let len = move_by.length();
            node.pos += if len > 6.0 {
                move_by * (6.0 / len)
            } else {
                move_by
            };
        }
    }
}

fn visible_nodes(state: &GraphState) -> Vec<usize> {
    state
        .nodes
        .iter()
        .enumerate()
        .filter(|(_, node)| {
            if state.orphans_only && !node.orphan {
                return false;
            }
            if !state.filter_folder.is_empty()
                && node.rel != state.filter_folder
                && !node.rel.starts_with(&format!("{}/", state.filter_folder))
            {
                return false;
            }
            state.filter_tags.is_empty()
                || node.tags.iter().any(|tag| state.filter_tags.contains(tag))
        })
        .map(|(i, _)| i)
        .collect()
}

fn suggestions(app: &NexusApp, state: &GraphState) -> Vec<(String, String, usize)> {
    let Some(index) = app.index.as_ref() else {
        return Vec::new();
    };
    let connected: HashSet<(String, String)> = state
        .edges
        .iter()
        .map(|edge| pair(&state.nodes[edge.a].rel, &state.nodes[edge.b].rel))
        .collect();
    let rels: Vec<&String> = index.entries.keys().collect();
    if rels.len() > 250 {
        return Vec::new();
    }
    let mut out = Vec::new();
    for (i, a) in rels.iter().enumerate() {
        let note_a = &index.entries[*a];
        for b in rels.iter().skip(i + 1) {
            if connected.contains(&pair(a, b)) {
                continue;
            }
            let note_b = &index.entries[*b];
            let shared = note_a
                .tags
                .iter()
                .filter(|tag| note_b.tags.contains(tag))
                .count();
            if shared > 0 {
                out.push(((*a).clone(), (*b).clone(), shared));
            }
        }
    }
    out.sort_by(|x, y| y.2.cmp(&x.2).then_with(|| x.0.cmp(&y.0)));
    out.truncate(5);
    out
}

/// Public entry point: the graph replaces the editor while it is open.
pub fn show(app: &mut NexusApp, ui: &mut Ui) {
    let sig = signature(app);
    let mut state = std::mem::take(&mut app.graph);
    if state.signature != sig {
        rebuild(app, &mut state);
        state.signature = sig;
    }

    let p = app.palette.clone();
    let tags_all: Vec<(String, usize)> = app
        .index
        .as_ref()
        .map(|index| index.all_tags())
        .unwrap_or_default();
    let mut folders: BTreeSet<String> = app
        .index
        .as_ref()
        .map(|index| {
            index
                .entries
                .keys()
                .filter_map(|rel| rel.split('/').next())
                .filter(|name| !name.is_empty())
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();
    folders.insert(String::new());
    let suggestions = suggestions(app, &state);

    let visible = visible_nodes(&state);
    let edge_count = state
        .edges
        .iter()
        .filter(|edge| visible.contains(&edge.a) && visible.contains(&edge.b))
        .count();
    let orphan_count = visible.iter().filter(|i| state.nodes[**i].orphan).count();
    let density = if visible.len() > 1 {
        edge_count as f32 * 2.0 / (visible.len() * (visible.len() - 1)) as f32 * 100.0
    } else {
        0.0
    };

    let mut open_note: Option<String> = None;
    // Toolbar: Global | Local, Filtros and overflow (reference layout).
    ui.horizontal(|ui| {
        ui.add_space(12.0);
        let (rect, resp) = ui.allocate_exact_size(vec2(132.0, 26.0), Sense::click());
        ui.painter().rect_filled(rect, Rounding::same(6.0), p.hover);
        let half = rect.width() * 0.5;
        for (label, active, left) in [
            ("Global", state.global_scope, true),
            ("Local", !state.global_scope, false),
        ] {
            let cell = egui::Rect::from_min_size(
                pos2(
                    if left {
                        rect.left()
                    } else {
                        rect.left() + half
                    },
                    rect.top(),
                ),
                vec2(half, rect.height()),
            );
            if active {
                ui.painter()
                    .rect_filled(cell.shrink(1.0), Rounding::same(5.0), p.card);
                ui.painter().rect_stroke(
                    cell.shrink(1.0),
                    Rounding::same(5.0),
                    Stroke::new(1.0_f32, p.border),
                );
            }
            ui.painter().text(
                cell.center(),
                Align2::CENTER_CENTER,
                label,
                theme::font(theme::font_size::BUTTON, theme::medium()),
                if active { p.accent_text } else { p.muted },
            );
        }
        if resp.clicked() {
            state.global_scope = !state.global_scope;
        }
        ui.add_space(8.0);
        if widgets::ghost_button(ui, "Filtros", &p, false).clicked() {
            state.clear_filters();
        }
        ui.add_space(6.0);
        widgets::icon_button(ui, Icon::More, 15.0, p.muted, "Mais opções do grafo");
    });
    // Explicit rects: `available_height()` inside a horizontal layout is only
    // the current row, so the canvas must be given the full panel area.
    let area = ui.available_rect_before_wrap();
    let side_w = 260.0_f32.min(area.width() * 0.42);
    let side_rect = egui::Rect::from_min_size(area.min, vec2(side_w, area.height()));
    let canvas_rect = egui::Rect::from_min_size(
        pos2(area.min.x + side_w, area.min.y),
        vec2(area.width() - side_w, area.height()),
    );
    ui.allocate_new_ui(
        UiBuilder::new()
            .max_rect(side_rect)
            .layout(Layout::top_down(Align::Min)),
        |ui| {
            sidebar(
                ui,
                &p,
                &mut state,
                &tags_all,
                &folders,
                &suggestions,
                visible.len(),
                edge_count,
                orphan_count,
                density,
            );
        },
    );
    ui.allocate_new_ui(
        UiBuilder::new()
            .max_rect(canvas_rect)
            .layout(Layout::top_down(Align::Min)),
        |ui| {
            canvas(ui, &p, &mut state, &visible, &mut open_note);
        },
    );

    app.graph = state;
    if let Some(rel) = open_note {
        // A node click is an intent to read the note, so hand the workspace
        // back to the editor with that note active.
        app.open_note(&rel);
        app.graph_open = false;
    }
}

#[allow(clippy::too_many_arguments)]
fn sidebar(
    ui: &mut Ui,
    p: &Palette,
    state: &mut GraphState,
    tags_all: &[(String, usize)],
    folders: &BTreeSet<String>,
    suggestions: &[(String, String, usize)],
    notes: usize,
    edges: usize,
    orphans: usize,
    density: f32,
) {
    Frame::none().fill(p.panel).show(ui, |ui| {
        ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.add_space(12.0);
                widgets::heading(ui, "Grafo", theme::font_size::HEADING, p);
                ui.add_space(10.0);

                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    stat_card(ui, p, "Notas", &notes.to_string());
                    stat_card(ui, p, "Conexões", &edges.to_string());
                    stat_card(ui, p, "Órfãs", &orphans.to_string());
                });
                ui.add_space(6.0);
                ui.label(
                    RichText::new("Densidade média")
                        .font(theme::font(
                            theme::font_size::CAPTION,
                            theme::proportional(),
                        ))
                        .color(p.muted),
                );
                ui.label(
                    RichText::new(format!(
                        "{:.2} links / nota",
                        if notes > 0 {
                            edges as f32 * 2.0 / notes as f32
                        } else {
                            0.0
                        }
                    ))
                    .font(theme::font(theme::font_size::BUTTON, theme::semibold()))
                    .color(p.strong),
                );
                let _ = density;
                ui.add_space(6.0);
                ui.label(
                    RichText::new(
                        "Clique num nó para abrir · arraste para mover · scroll para ampliar",
                    )
                    .font(theme::font(
                        theme::font_size::CAPTION,
                        theme::proportional(),
                    ))
                    .color(p.faint),
                );
                ui.add_space(12.0);

                widgets::section_label(ui, "Filtros", p);
                ui.add_space(4.0);
                switch(ui, p, "Mostrar tags", &mut state.show_tags);
                switch(ui, p, "Mostrar órfãs", &mut state.orphans_only);
                switch(ui, p, "Agrupar por pasta", &mut state.global_scope);

                let current = if state.filter_folder.is_empty() {
                    "Todas as pastas"
                } else {
                    state.filter_folder.as_str()
                };
                egui::ComboBox::from_id_salt("graph_folder")
                    .selected_text(current)
                    .width(ui.available_width())
                    .show_ui(ui, |ui| {
                        for folder in folders {
                            let label = if folder.is_empty() {
                                "Todas as pastas"
                            } else {
                                folder.as_str()
                            };
                            if ui
                                .selectable_label(state.filter_folder == *folder, label)
                                .clicked()
                            {
                                state.filter_folder = folder.clone();
                            }
                        }
                    });

                ui.add_space(6.0);
                ui.label(
                    RichText::new("Tags")
                        .font(theme::font(theme::font_size::CAPTION, theme::medium()))
                        .color(p.muted),
                );
                ui.add_space(4.0);
                if tags_all.is_empty() {
                    ui.label(
                        RichText::new("Sem tags no vault")
                            .font(theme::font(
                                theme::font_size::CAPTION,
                                theme::proportional(),
                            ))
                            .color(p.faint),
                    );
                }
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                    for (tag, _) in tags_all.iter().take(16) {
                        let active = state.filter_tags.contains(tag);
                        let color = if active { p.on_accent } else { p.accent_text };
                        let fill = if active { p.accent } else { p.accent_soft };
                        let button = egui::Button::new(
                            RichText::new(format!("#{tag}"))
                                .font(theme::font(theme::font_size::CAPTION, theme::medium()))
                                .color(color),
                        )
                        .fill(fill)
                        .stroke(Stroke::new(1.0_f32, p.border_soft))
                        .rounding(Rounding::same(999.0));
                        if ui.add(button).clicked() {
                            if active {
                                state.filter_tags.remove(tag);
                            } else {
                                state.filter_tags.insert(tag.clone());
                            }
                        }
                    }
                });

                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if widgets::ghost_button(ui, "Enquadrar", p, false).clicked() {
                        state.fit_requested = true;
                    }
                    ui.add_space(6.0);
                    if widgets::ghost_button(ui, "Limpar", p, false).clicked() {
                        state.clear_filters();
                    }
                });

                ui.add_space(16.0);
                widgets::section_label(ui, "Sugestões", p);
                ui.add_space(4.0);
                if suggestions.is_empty() {
                    ui.label(
                        RichText::new("Nenhuma conexão sugerida")
                            .font(theme::font(
                                theme::font_size::CAPTION,
                                theme::proportional(),
                            ))
                            .color(p.faint),
                    );
                }
                for (a, b, shared) in suggestions.iter().take(5) {
                    let title_a = state
                        .by_rel
                        .get(a)
                        .map(|i| state.nodes[*i].title.clone())
                        .unwrap_or_else(|| a.clone());
                    let title_b = state
                        .by_rel
                        .get(b)
                        .map(|i| state.nodes[*i].title.clone())
                        .unwrap_or_else(|| b.clone());
                    let label = format!("{title_a} ↔ {title_b}");
                    if widgets::ghost_button(ui, &label, p, false)
                        .on_hover_text(format!("{shared} tag(s) em comum — sem ligação direta"))
                        .clicked()
                    {
                        state.selected = Some(a.clone());
                        if let Some(i) = state.by_rel.get(a) {
                            state.camera = state.nodes[*i].pos;
                        }
                    }
                }

                ui.add_space(16.0);
                widgets::section_label(ui, "Legenda", p);
                ui.add_space(4.0);
                legend(ui, p, p.card, "Nota");
                legend(ui, p, p.warning, "Órfã");
                legend(ui, p, p.accent, "Selecionada / foco");
                ui.horizontal(|ui| {
                    let (rect, _) = ui.allocate_exact_size(vec2(18.0, 2.0), Sense::hover());
                    ui.painter().line_segment(
                        [rect.left_center(), rect.right_center()],
                        Stroke::new(2.0_f32, p.border),
                    );
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new("Ligação")
                            .font(theme::font(
                                theme::font_size::CAPTION,
                                theme::proportional(),
                            ))
                            .color(p.muted),
                    );
                });
                ui.add_space(12.0);
            });
    });
}

fn stat_card(ui: &mut Ui, p: &Palette, label: &str, value: &str) {
    let (rect, _) = ui.allocate_exact_size(vec2(82.0, 62.0), Sense::hover());
    ui.painter().rect_filled(rect, Rounding::same(8.0), p.hover);
    ui.painter().rect_stroke(
        rect,
        Rounding::same(8.0),
        Stroke::new(1.0_f32, p.border_soft),
    );
    ui.painter().text(
        pos2(rect.left() + 12.0, rect.center().y - 10.0),
        Align2::LEFT_CENTER,
        value,
        theme::font(20.0, theme::semibold()),
        p.strong,
    );
    ui.painter().text(
        pos2(rect.left() + 12.0, rect.center().y + 12.0),
        Align2::LEFT_CENTER,
        label,
        theme::font(theme::font_size::CAPTION, theme::proportional()),
        p.muted,
    );
}

fn switch(ui: &mut Ui, p: &Palette, label: &str, on: &mut bool) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        let (rect, resp) = ui.allocate_exact_size(vec2(30.0, 16.0), Sense::click());
        ui.painter().rect_filled(
            rect,
            Rounding::same(8.0),
            if *on { p.accent } else { p.border },
        );
        let knob = if *on {
            rect.right() - 8.0
        } else {
            rect.left() + 8.0
        };
        ui.painter()
            .circle_filled(pos2(knob, rect.center().y), 6.0, Color32::WHITE);
        if resp.clicked() {
            *on = !*on;
        }
        resp.on_hover_text(label);
        ui.label(
            RichText::new(label)
                .font(theme::font(theme::font_size::BUTTON, theme::proportional()))
                .color(p.text),
        );
    });
}

fn legend(ui: &mut Ui, p: &Palette, color: Color32, label: &str) {
    ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
        ui.painter().circle_filled(rect.center(), 5.0, color);
        ui.add_space(6.0);
        ui.label(
            RichText::new(label)
                .font(theme::font(
                    theme::font_size::CAPTION,
                    theme::proportional(),
                ))
                .color(p.muted),
        );
    });
}

fn canvas(
    ui: &mut Ui,
    p: &Palette,
    state: &mut GraphState,
    visible: &[usize],
    open: &mut Option<String>,
) {
    let rect = ui.available_rect_before_wrap();
    let response = ui.allocate_rect(rect, Sense::click_and_drag());
    let fill = if p.dark { p.bg } else { theme::tokens::CANVAS };
    ui.painter().rect_filled(rect, 0.0, fill);

    if state.fit_requested {
        state.fit_requested = false;
        fit(rect, state, visible);
    }

    // Dotted grid in graph space, so panning and zooming move it with the notes.
    let world_step = if state.zoom < 0.5 { 64.0 } else { 32.0 };
    let step = (world_step * state.zoom).max(10.0);
    let origin = rect.center() - state.camera * state.zoom;
    let start_x = origin.x - (origin.x - rect.left()).rem_euclid(step);
    let start_y = origin.y - (origin.y - rect.top()).rem_euclid(step);
    let mut y = start_y;
    while y <= rect.bottom() {
        let mut x = start_x;
        while x <= rect.right() {
            ui.painter()
                .circle_filled(pos2(x, y), 1.0, p.border_soft.gamma_multiply(0.9));
            x += step;
        }
        y += step;
    }

    let to_screen = |pos: Vec2| rect.center() + (pos - state.camera) * state.zoom;
    let neighbors: HashSet<String> = state
        .selected
        .as_ref()
        .map(|sel| {
            let mut set = HashSet::new();
            for edge in &state.edges {
                let a = &state.nodes[edge.a].rel;
                let b = &state.nodes[edge.b].rel;
                if a == sel {
                    set.insert(b.clone());
                } else if b == sel {
                    set.insert(a.clone());
                }
            }
            set
        })
        .unwrap_or_default();
    let dim = state.local_focus && state.selected.is_some();

    for edge in &state.edges {
        if !visible.contains(&edge.a) || !visible.contains(&edge.b) {
            continue;
        }
        let a = &state.nodes[edge.a];
        let b = &state.nodes[edge.b];
        let focused = state.selected.as_deref().is_some_and(|sel| {
            a.rel == sel || b.rel == sel || neighbors.contains(&a.rel) && neighbors.contains(&b.rel)
        });
        let color = if state.local_focus && !focused {
            p.border_soft
        } else if focused {
            p.accent
        } else {
            p.border
        };
        ui.painter().line_segment(
            [to_screen(a.pos), to_screen(b.pos)],
            Stroke::new((1.2 * state.zoom).clamp(1.0, 2.5), color),
        );
    }

    let mouse = ui.input(|i| i.pointer.hover_pos());
    let mut hovered: Option<String> = None;
    let radius = (18.0 * state.zoom).clamp(9.0, 32.0);
    for idx in visible {
        let node = &state.nodes[*idx];
        let center = to_screen(node.pos);
        if !rect.contains(center) {
            continue;
        }
        let hit = mouse
            .map(|m| (m - center).length() <= radius + 5.0)
            .unwrap_or(false);
        if hit {
            hovered = Some(node.rel.clone());
        }
        let selected = state.selected.as_deref() == Some(node.rel.as_str());
        let related = neighbors.contains(&node.rel);
        let fade = dim && !selected && !related;
        let fill = if selected {
            p.accent
        } else if node.orphan {
            p.warning.gamma_multiply(0.30)
        } else {
            p.card
        };
        let ink = if selected { p.on_accent } else { p.text };
        let stroke_color = if selected {
            p.accent
        } else if hovered.as_deref() == Some(node.rel.as_str()) {
            p.accent_text
        } else if node.orphan {
            p.warning
        } else {
            p.border
        };
        let alpha = if fade { 0.35 } else { 1.0 };
        ui.painter()
            .circle_filled(center, radius, fill.gamma_multiply(alpha));
        ui.painter().circle_stroke(
            center,
            radius,
            Stroke::new(
                if selected { 2.5 } else { 1.0_f32 },
                stroke_color.gamma_multiply(alpha),
            ),
        );
        if selected {
            ui.painter().circle_stroke(
                center,
                radius + 4.0,
                Stroke::new(1.0_f32, p.accent.gamma_multiply(0.45)),
            );
        }
        let label = if hovered.as_deref() == Some(node.rel.as_str()) {
            format!("{} · {}", short(&node.title, 16), node.degree)
        } else {
            short(&node.title, 20)
        };
        ui.painter().text(
            pos2(center.x, center.y + radius + 5.0),
            Align2::CENTER_TOP,
            label,
            theme::font(theme::font_size::CAPTION, theme::medium()),
            if fade { p.faint } else { ink },
        );
    }
    state.hovered = hovered.clone();

    if response.clicked() {
        if let Some(rel) = hovered {
            state.selected = Some(rel.clone());
            *open = Some(rel);
        } else {
            state.selected = None;
        }
    }
    if response.dragged() {
        state.camera -= response.drag_delta() / state.zoom;
    }
    if rect.contains(mouse.unwrap_or_default()) {
        let scroll = ui.input(|i| i.raw_scroll_delta.y);
        if scroll != 0.0 {
            ui.input_mut(|i| i.raw_scroll_delta = Vec2::ZERO);
            let pointer = mouse.unwrap_or_else(|| rect.center());
            let before = (pointer - rect.center()) / state.zoom + state.camera;
            let factor = if scroll > 0.0 { 1.12 } else { 1.0 / 1.12 };
            state.zoom = (state.zoom * factor).clamp(0.25, 3.0);
            state.camera = before - (pointer - rect.center()) / state.zoom;
        }
    }
}

fn fit(rect: egui::Rect, state: &mut GraphState, visible: &[usize]) {
    let Some(first) = visible.first() else { return };
    let mut min = state.nodes[*first].pos;
    let mut max = min;
    for idx in visible {
        let pos = state.nodes[*idx].pos;
        min = min.min(pos);
        max = max.max(pos);
    }
    let span = (max - min) + vec2(140.0, 140.0);
    let zoom = (rect.width() / span.x)
        .min(rect.height() / span.y)
        .clamp(0.25, 1.6);
    state.camera = (min + max) * 0.5;
    state.zoom = zoom;
}

fn short(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_string();
    }
    let start: String = text.chars().take(max.saturating_sub(1)).collect();
    format!("{start}…")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node(rel: &str, tags: &[&str], orphan: bool) -> Node {
        Node {
            rel: rel.to_string(),
            title: rel.to_string(),
            tags: tags.iter().map(|tag| (*tag).to_string()).collect(),
            orphan,
            degree: 0,
            pos: Vec2::ZERO,
        }
    }

    #[test]
    fn edge_pairs_are_direction_independent() {
        assert_eq!(pair("b", "a"), pair("a", "b"));
        assert_eq!(pair("a", "a"), ("a".to_string(), "a".to_string()));
    }

    #[test]
    fn filters_combine_as_and() {
        let mut state = GraphState::default();
        state.nodes.push(node("Projetos/A.md", &["plano"], false));
        state.nodes.push(node("Projetos/B.md", &["outro"], true));
        state.nodes.push(node("Inbox/C.md", &["plano"], true));

        let visible = visible_nodes(&state);
        assert_eq!(visible, vec![0, 1, 2]);

        state.filter_folder = "Projetos".to_string();
        assert_eq!(visible_nodes(&state), vec![0, 1]);

        state.orphans_only = true;
        assert_eq!(visible_nodes(&state), vec![1]);

        state.filter_tags.insert("plano".to_string());
        assert!(visible_nodes(&state).is_empty());
    }
}
