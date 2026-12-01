use crate::icons::{self, Icon};
use crate::theme::{self, font_size, Palette};
use egui::{
    pos2, Align2, Color32, EventFilter, Frame, Id, Key, Margin, Modifiers, Rect, Response,
    RichText, Rounding, Sense, Stroke, Ui, Vec2,
};
use std::borrow::Cow;

pub fn primary_button(ui: &mut Ui, label: &str, palette: &Palette) -> Response {
    primary_button_enabled(ui, label, palette, true)
}

/// Primary action with an explicit disabled state. Disabled buttons keep the
/// same size and radius (no layout jump) but use surface tokens instead of the
/// accent fill and never show the pointer hand.
pub fn primary_button_enabled(
    ui: &mut Ui,
    label: &str,
    palette: &Palette,
    enabled: bool,
) -> Response {
    let (fill, stroke, text) = if enabled {
        (palette.accent, Stroke::NONE, palette.on_accent)
    } else {
        (
            palette.hover,
            Stroke::new(1.0_f32, palette.border_soft),
            palette.faint,
        )
    };
    let button = egui::Button::new(
        RichText::new(label)
            .color(text)
            .font(theme::font(font_size::BODY, theme::semibold())),
    )
    .fill(fill)
    .stroke(stroke)
    .rounding(Rounding::same(theme::radius::LG))
    .min_size(Vec2::new(0.0, 32.0));
    let resp = ui.add_enabled(enabled, button);
    if enabled && resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp
}

/// Inline error message using the error token and a warning glyph. Consistent
/// with toasts and the save indicator, so a validation failure always reads
/// the same way.
pub fn error_label(ui: &mut Ui, text: &str, palette: &Palette) -> Response {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        icons::paint_at(
            ui.painter(),
            ui.cursor().min + Vec2::new(7.0, 8.0),
            11.0,
            Icon::Warning,
            palette.danger,
        );
        ui.label(
            RichText::new(text)
                .font(theme::font(font_size::CAPTION, theme::proportional()))
                .color(palette.danger),
        )
    })
    .response
}

pub fn ghost_button(ui: &mut Ui, label: &str, palette: &Palette, active: bool) -> Response {
    let (fill, text) = if active {
        (palette.active, palette.strong)
    } else {
        (Color32::TRANSPARENT, palette.muted)
    };
    let button = egui::Button::new(
        RichText::new(label)
            .font(theme::font(font_size::BUTTON, theme::medium()))
            .color(text),
    )
    .fill(fill)
    .stroke(Stroke::NONE)
    .rounding(Rounding::same(theme::radius::MD))
    .min_size(Vec2::new(0.0, 32.0));
    let resp = ui.add(button);
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp
}

pub fn ghost_icon_button(ui: &mut Ui, icon: Icon, palette: &Palette, tooltip: &str) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(32.0), Sense::click());
    if resp.hovered() {
        ui.painter()
            .rect_filled(rect, Rounding::same(theme::radius::MD), palette.hover);
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if resp.has_focus() {
        focus_ring(ui, rect, palette);
    }
    let color = if resp.hovered() || resp.has_focus() {
        palette.text
    } else {
        palette.muted
    };
    icons::paint_at(ui.painter(), rect.center(), 15.0, icon, color);
    resp.on_hover_text(tooltip)
}

/// Stable id for a group, derived from its labels so two groups on screen do
/// not overwrite each other's selected index.
pub fn ghost_button_group_id(items: &[(Icon, &str, &str)]) -> Id {
    let first = items.first().map(|item| item.1).unwrap_or("");
    Id::new("ghost_btn_group").with(items.len()).with(first)
}

/// Index of the last button clicked in this group (0 when nothing clicked).
pub fn ghost_button_group_index(ui: &Ui, items: &[(Icon, &str, &str)]) -> usize {
    let id = ghost_button_group_id(items);
    ui.memory(|m| m.data.get_temp::<u64>(id))
        .unwrap_or_default() as usize
}

pub fn ghost_button_group(
    ui: &mut Ui,
    items: &[(Icon, &str, &str)],
    palette: &Palette,
) -> Option<Response> {
    // Group of ghost buttons that track which one was clicked by index.
    //
    // Labels give way to icons when the row would not fit: a too-wide row
    // overflows the panel, and egui then hands the overflow to the next panel,
    // squeezing the editor down to a few pixels.
    let n = items.len();
    let font = theme::font(font_size::BUTTON, theme::medium());
    let needed: f32 = items
        .iter()
        .map(|(_, label, _)| {
            ui.painter()
                .layout_no_wrap((*label).to_string(), font.clone(), palette.text)
                .size()
                .x
                + 18.0
        })
        .sum::<f32>()
        + 4.0 * (n.saturating_sub(1)) as f32;
    let icon_only = needed > ui.available_width();
    let previous_spacing = ui.spacing().item_spacing.x;

    let mut resp: Option<Response> = None;
    for (i, (icon, label, shortcut)) in items.iter().enumerate() {
        let tip: Cow<'_, str> = if shortcut.is_empty() {
            Cow::Borrowed(label)
        } else {
            Cow::Owned(format!("{label}  {shortcut}"))
        };
        let item_resp = if icon_only {
            ghost_icon_button(ui, *icon, palette, &tip)
        } else {
            ghost_button(ui, label, palette, false).on_hover_text(tip.as_ref())
        };
        let hovered = item_resp.hovered();
        let clicked = item_resp.clicked();
        if clicked {
            let id = ghost_button_group_id(items);
            ui.memory_mut(|m| {
                m.data.insert_temp(id, i as u64);
            });
            resp = Some(item_resp);
        }
        if hovered || clicked {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        if i < n - 1 {
            ui.spacing_mut().item_spacing.x = 4.0;
        }
    }
    ui.spacing_mut().item_spacing.x = previous_spacing;
    resp
}

pub fn subtle_button(ui: &mut Ui, label: &str, palette: &Palette) -> Response {
    let button = egui::Button::new(
        RichText::new(label)
            .font(theme::font(font_size::BUTTON, theme::medium()))
            .color(palette.text),
    )
    .fill(palette.hover)
    .stroke(Stroke::new(1.0_f32, palette.border))
    .rounding(Rounding::same(theme::radius::MD))
    .min_size(Vec2::new(0.0, 32.0));
    let resp = ui.add(button);
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp
}

pub fn danger_button(ui: &mut Ui, label: &str, palette: &Palette) -> Response {
    let button = egui::Button::new(
        RichText::new(label)
            .font(theme::font(font_size::BODY, theme::semibold()))
            .color(palette.on_danger),
    )
    .fill(palette.danger)
    .stroke(Stroke::NONE)
    .rounding(Rounding::same(theme::radius::LG))
    .min_size(Vec2::new(0.0, 32.0));
    let resp = ui.add(button);
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp
}

/// Icon-only button with a comfortable (>= 24px) hit target. The glyph keeps
/// the requested `size`; only the interactive area grows.
pub fn icon_button(ui: &mut Ui, icon: Icon, size: f32, color: Color32, tip: &str) -> Response {
    icon_button_enabled(ui, icon, size, color, tip, true)
}

/// Same as [`icon_button`], with a shared disabled state: no hover fill, no
/// pointer hand and a faint glyph, while the tooltip stays available.
pub fn icon_button_enabled(
    ui: &mut Ui,
    icon: Icon,
    size: f32,
    color: Color32,
    tip: &str,
    enabled: bool,
) -> Response {
    let hit = (size + 12.0).max(32.0);
    let (rect, resp) = ui.allocate_exact_size(
        Vec2::splat(hit),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    let hovered = enabled && resp.hovered();
    if hovered {
        ui.painter().rect_filled(
            rect,
            Rounding::same(theme::radius::MD),
            ui.visuals().widgets.hovered.weak_bg_fill,
        );
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if enabled && resp.has_focus() {
        ui.painter().rect_stroke(
            rect.shrink(1.0),
            Rounding::same(theme::radius::MD),
            ui.visuals().selection.stroke,
        );
    }
    let glyph = Rect::from_center_size(rect.center(), Vec2::splat(size));
    icons::paint(
        ui.painter(),
        glyph,
        icon,
        if hovered || resp.has_focus() {
            ui.visuals().strong_text_color()
        } else if enabled {
            color
        } else {
            color.gamma_multiply(0.5)
        },
    );
    if tip.is_empty() {
        resp
    } else {
        resp.on_hover_text(tip)
    }
}

pub fn section_label(ui: &mut Ui, text: &str, palette: &Palette) {
    ui.add_space(2.0);
    ui.label(
        RichText::new(text.to_uppercase())
            .font(theme::font(font_size::MICRO, theme::semibold()))
            .color(palette.faint),
    );
}

pub fn divider(ui: &mut Ui, palette: &Palette) {
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 1.0), Sense::hover());
    ui.painter().rect_filled(rect, 0.0, palette.border_soft);
}

pub fn kbd(ui: &mut Ui, label: &str, palette: &Palette) {
    Frame::none()
        .fill(palette.hover)
        .stroke(Stroke::new(1.0_f32, palette.border))
        .rounding(Rounding::same(4.0))
        .inner_margin(Margin::symmetric(5.0, 2.0))
        .show(ui, |ui| {
            ui.label(
                RichText::new(label)
                    .font(theme::font(font_size::SMALL, theme::mono()))
                    .color(palette.muted),
            );
        });
}

pub fn tag_chip(ui: &mut Ui, tag: &str, palette: &Palette) -> Response {
    let resp = Frame::none()
        .fill(palette.accent_soft)
        .stroke(Stroke::new(
            1.0_f32,
            Color32::from_rgba_unmultiplied(
                palette.accent.r(),
                palette.accent.g(),
                palette.accent.b(),
                60,
            ),
        ))
        .rounding(Rounding::same(999.0))
        .inner_margin(Margin::symmetric(8.0, 3.0))
        .show(ui, |ui| {
            ui.label(
                RichText::new(format!("#{tag}"))
                    .font(theme::font(font_size::CAPTION, theme::medium()))
                    .color(palette.accent_text),
            );
        })
        .response;
    // The pill stays visually compact; the hit area is padded to the 32 px
    // minimum without changing the row rhythm.
    let resp = ui.interact(
        resp.rect.expand2(Vec2::new(2.0, 4.0)),
        resp.id.with("hit"),
        Sense::click(),
    );
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp
}

pub fn empty_state(
    ui: &mut Ui,
    icon: Icon,
    title: &str,
    body: &str,
    action: Option<&str>,
    palette: &Palette,
) -> Option<Response> {
    let mut action_resp = None;
    ui.vertical_centered(|ui| {
        ui.add_space(52.0);
        let size = 44.0;
        let (rect, _) = ui.allocate_exact_size(Vec2::splat(size + 16.0), Sense::hover());
        ui.painter()
            .circle_filled(rect.center(), size * 0.72, palette.accent_soft);
        icons::paint_at(
            ui.painter(),
            rect.center(),
            size * 0.52,
            icon,
            palette.accent_text,
        );
        ui.add_space(10.0);
        ui.label(
            RichText::new(title)
                .font(theme::font(font_size::TITLE, theme::semibold()))
                .color(palette.strong),
        );
        ui.add_space(3.0);
        ui.add(
            egui::Label::new(
                RichText::new(body)
                    .font(theme::font(font_size::BUTTON, theme::proportional()))
                    .color(palette.muted),
            )
            .wrap(),
        );
        if let Some(action) = action {
            ui.add_space(16.0);
            action_resp = Some(primary_button(ui, action, palette));
        }
    });
    action_resp
}

/// An indeterminate indicator for work with no known completion fraction.
/// Respects reduced motion (style.animation_time == 0) by drawing a static bar.
pub fn indeterminate_progress(ui: &mut Ui, palette: &Palette) {
    let width = ui.available_width().min(220.0);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 4.0), Sense::hover());
    ui.painter()
        .rect_filled(rect, Rounding::same(2.0), palette.hover);
    let segment = (width * 0.35).clamp(24.0, width);
    let x = if ui.ctx().style().animation_time > 0.0 {
        let period = 1.2_f64;
        let phase = (ui.input(|i| i.time) % period) as f32 / period as f32;
        let travel = if phase < 0.5 {
            phase * 2.0
        } else {
            (1.0 - phase) * 2.0
        };
        ui.ctx().request_repaint();
        rect.left() + travel * (width - segment)
    } else {
        rect.center().x - segment * 0.5
    };
    let fill = Rect::from_min_size(pos2(x, rect.top()), Vec2::new(segment, rect.height()));
    ui.painter()
        .rect_filled(fill, Rounding::same(2.0), palette.accent);
}

/// Empty state for an operation still in progress: no fake percentage, just
/// a message and an indeterminate indicator.
pub fn loading_state(ui: &mut Ui, title: &str, body: &str, palette: &Palette) {
    ui.vertical_centered(|ui| {
        ui.add_space(28.0);
        ui.label(
            RichText::new(title)
                .font(theme::font(font_size::TITLE, theme::semibold()))
                .color(palette.strong),
        );
        ui.add_space(4.0);
        ui.label(
            RichText::new(body)
                .font(theme::font(font_size::BUTTON, theme::proportional()))
                .color(palette.muted),
        );
        ui.add_space(14.0);
        indeterminate_progress(ui, palette);
    });
}

pub fn progress_bar(ui: &mut Ui, fraction: f32, palette: &Palette) {
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 3.0), Sense::hover());
    ui.painter()
        .rect_filled(rect, Rounding::same(2.0), palette.hover);
    let fill = Rect::from_min_size(
        rect.min,
        Vec2::new(rect.width() * fraction.clamp(0.0, 1.0), rect.height()),
    );
    ui.painter()
        .rect_filled(fill, Rounding::same(2.0), palette.accent);
}

pub fn heading(ui: &mut Ui, text: &str, size: f32, palette: &Palette) {
    ui.label(
        RichText::new(text)
            .font(theme::font(size, theme::semibold()))
            .color(palette.strong),
    );
}

pub fn app_icon(ui: &mut Ui, size: f32, palette: &Palette) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    icons::paint_at(
        ui.painter(),
        rect.center(),
        size,
        Icon::Logo,
        palette.accent,
    );
}

pub fn note_title(rel: &str) -> String {
    rel.rsplit('/')
        .next()
        .unwrap_or(rel)
        .trim_end_matches(".md")
        .trim_end_matches(".markdown")
        .to_string()
}

// ------------------------------------------------------------------ list navigation

/// A navigation step for a focusable list. Kept separate from egui so the
/// state machine can be unit tested without a context.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListNavKey {
    Up,
    Down,
    Home,
    End,
    Activate,
}

/// Selection stored in `ui.memory` under a [`ListNav`]'s id. Only the selected
/// index lives here: whether the list owns the keyboard is egui's focus id.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct ListNavState {
    pub selected: usize,
}

impl ListNavState {
    /// Keep the selection inside the current item count (lists shrink as the
    /// tree folds or a search query changes).
    pub fn clamp(&mut self, items: usize) {
        self.selected = self.selected.min(items.saturating_sub(1));
    }

    /// Apply one navigation step. Returns `true` only for activation on a
    /// non-empty list. Up/Down wrap at the ends, like a roving selection.
    pub fn apply(&mut self, items: usize, key: ListNavKey) -> bool {
        if items == 0 {
            self.selected = 0;
            return false;
        }
        self.clamp(items);
        match key {
            ListNavKey::Up => {
                self.selected = if self.selected == 0 {
                    items - 1
                } else {
                    self.selected - 1
                };
            }
            ListNavKey::Down => self.selected = (self.selected + 1) % items,
            ListNavKey::Home => self.selected = 0,
            ListNavKey::End => self.selected = items - 1,
            ListNavKey::Activate => return true,
        }
        false
    }
}

/// Shared keyboard navigation for every list surface (sidebar tree, favorites,
/// tags, tasks, recents, search results and the right-hand connection lists).
///
/// `handle` registers a focusable anchor with its own id, so only the focused
/// list consumes arrows/Enter/Space. Clicking a row calls [`Self::select`],
/// which moves the selection and hands keyboard focus to the list.
pub struct ListNav {
    id: Id,
}

impl ListNav {
    pub fn new(id: impl std::hash::Hash) -> Self {
        Self { id: Id::new(id) }
    }

    pub fn state(&self, ui: &Ui) -> ListNavState {
        ui.memory(|m| m.data.get_temp::<ListNavState>(self.id))
            .unwrap_or_default()
    }

    fn store(&self, ui: &Ui, state: ListNavState) {
        ui.memory_mut(|m| m.data.insert_temp(self.id, state));
    }

    pub fn reset(&self, ui: &Ui) {
        self.store(ui, ListNavState::default());
    }

    /// Select a row from a mouse click and give the list keyboard focus.
    pub fn select(&self, ui: &Ui, index: usize) {
        let mut state = self.state(ui);
        state.selected = index;
        self.store(ui, state);
        ui.memory_mut(|m| m.request_focus(self.id));
    }

    /// True while this list (rather than another widget) owns the keyboard.
    pub fn focused(&self, ui: &Ui) -> bool {
        ui.memory(|m| m.has_focus(self.id))
    }

    /// Process keyboard input. `also_focused` lets a search field share the
    /// list's keyboard (arrows still move the highlighted hit while typing).
    /// Returns `(selected, activate)`.
    pub fn handle_or(&self, ui: &Ui, items: usize, also_focused: bool) -> (usize, bool) {
        let anchor = Rect::from_min_size(ui.cursor().min, Vec2::ZERO);
        let anchor = ui.interact(anchor, self.id, Sense::focusable_noninteractive());
        let active = anchor.has_focus() || also_focused;
        let mut state = self.state(ui);
        state.clamp(items);
        let mut activate = false;

        if active && items > 0 {
            // Keep egui from moving focus with arrows: the list consumes them.
            ui.memory_mut(|m| {
                m.set_focus_lock_filter(
                    self.id,
                    EventFilter {
                        horizontal_arrows: true,
                        vertical_arrows: true,
                        tab: false,
                        escape: false,
                    },
                );
            });
            ui.input_mut(|input| {
                if input.consume_key(Modifiers::NONE, Key::ArrowUp) {
                    state.apply(items, ListNavKey::Up);
                }
                if input.consume_key(Modifiers::NONE, Key::ArrowDown) {
                    state.apply(items, ListNavKey::Down);
                }
                if input.consume_key(Modifiers::NONE, Key::Home) {
                    state.apply(items, ListNavKey::Home);
                }
                if input.consume_key(Modifiers::NONE, Key::End) {
                    state.apply(items, ListNavKey::End);
                }
                let enter = input.consume_key(Modifiers::NONE, Key::Enter);
                // Space must still reach a shared text field (typing spaces).
                let space = !also_focused && input.consume_key(Modifiers::NONE, Key::Space);
                if enter || space {
                    activate = state.apply(items, ListNavKey::Activate);
                }
            });
        }
        self.store(ui, state);
        (state.selected, activate)
    }

    /// Process keyboard input when the list itself owns the keyboard.
    pub fn handle(&self, ui: &Ui, items: usize) -> (usize, bool) {
        self.handle_or(ui, items, false)
    }

    /// Scroll a virtualized (`show_rows`) list so row `selected` is visible.
    /// `content_top` is the unscrolled top of the scroll area's content and
    /// `pitch` is the row height plus the ui's vertical item spacing.
    pub fn ensure_visible_virtual(
        &self,
        ui: &Ui,
        selected: usize,
        content_top: f32,
        pitch: f32,
        row_height: f32,
    ) {
        let rect = Rect::from_min_size(
            pos2(ui.max_rect().left(), content_top + selected as f32 * pitch),
            Vec2::new(ui.available_width(), row_height),
        );
        ui.scroll_to_rect(rect, None);
    }
}

/// Accent outline for the row that currently owns keyboard focus.
pub fn focus_ring(ui: &Ui, rect: Rect, palette: &Palette) {
    ui.painter().rect_stroke(
        rect.shrink(1.0),
        Rounding::same(6.0),
        Stroke::new(1.5_f32, palette.accent),
    );
}

/// A full-width list row with an optional second line. Returns the click response.
pub fn list_row(
    ui: &mut Ui,
    title: &str,
    subtitle: Option<&str>,
    active: bool,
    palette: &Palette,
) -> Response {
    list_row_focused(ui, title, subtitle, active, false, palette)
}

/// Same as `list_row`, with an accent outline while the list owns the keyboard.
pub fn list_row_focused(
    ui: &mut Ui,
    title: &str,
    subtitle: Option<&str>,
    active: bool,
    focused: bool,
    palette: &Palette,
) -> Response {
    let height = if subtitle.is_some() { 48.0 } else { 32.0 };
    let width = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, height), Sense::click());
    let fill = if active {
        palette.active
    } else if resp.hovered() {
        palette.hover
    } else {
        Color32::TRANSPARENT
    };
    if fill != Color32::TRANSPARENT {
        ui.painter().rect_filled(rect, Rounding::same(6.0), fill);
    }
    if active {
        // Same accent indicator as the navigation rail, so "selected" reads
        // consistently in every list panel.
        let bar = Rect::from_min_size(
            pos2(rect.left(), rect.top() + 6.0),
            Vec2::new(2.5, rect.height() - 12.0),
        );
        ui.painter()
            .rect_filled(bar, Rounding::same(2.0), palette.accent);
    }
    if focused {
        focus_ring(ui, rect, palette);
    }
    if subtitle.is_some() {
        ui.painter().text(
            pos2(rect.left() + 8.0, rect.top() + 8.0),
            Align2::LEFT_TOP,
            title,
            theme::font(font_size::BUTTON, theme::medium()),
            if active { palette.strong } else { palette.text },
        );
        ui.painter().text(
            pos2(rect.left() + 8.0, rect.top() + 27.0),
            Align2::LEFT_TOP,
            subtitle.unwrap_or_default(),
            theme::font(font_size::SMALL, theme::proportional()),
            palette.faint,
        );
    } else {
        ui.painter().text(
            pos2(rect.left() + 8.0, rect.center().y),
            Align2::LEFT_CENTER,
            title,
            theme::font(font_size::BUTTON, theme::medium()),
            if active { palette.strong } else { palette.text },
        );
    }
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp
}

/// Same as `list_row`, plus a small trailing icon button (for stars, close…).
/// Returns `(row, trailing_icon)`.
pub fn list_row_trailing(
    ui: &mut Ui,
    title: &str,
    subtitle: Option<&str>,
    active: bool,
    trailing: Icon,
    palette: &Palette,
) -> (Response, Response) {
    list_row_trailing_focused(ui, title, subtitle, active, false, trailing, palette)
}

/// Same as `list_row_trailing`, with an accent outline for the focused row.
pub fn list_row_trailing_focused(
    ui: &mut Ui,
    title: &str,
    subtitle: Option<&str>,
    active: bool,
    focused: bool,
    trailing: Icon,
    palette: &Palette,
) -> (Response, Response) {
    let row = list_row_focused(ui, title, subtitle, active, focused, palette);
    let rect = row.rect;
    let icon_rect = Rect::from_min_size(
        pos2(rect.right() - 26.0, rect.center().y - 12.0),
        Vec2::splat(24.0),
    );
    let icon_resp = ui.allocate_rect(icon_rect, Sense::click());
    let color = if icon_resp.hovered() {
        palette.strong
    } else {
        palette.faint
    };
    if icon_resp.hovered() {
        ui.painter()
            .rect_filled(icon_rect, Rounding::same(theme::radius::MD), palette.hover);
    }
    if icon_resp.has_focus() {
        focus_ring(ui, icon_rect, palette);
    }
    icons::paint_at(ui.painter(), icon_rect.center(), 13.0, trailing, color);
    if icon_resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let tip = match trailing {
        Icon::Star => "Adicionar aos favoritos",
        Icon::StarFilled => "Remover dos favoritos",
        Icon::Close => "Esquecer este vault",
        Icon::Trash => "Excluir",
        _ => "Ação",
    };
    (row, icon_resp.on_hover_text(tip))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arrows_wrap_at_both_ends() {
        let mut nav = ListNavState { selected: 0 };
        nav.apply(4, ListNavKey::Up);
        assert_eq!(nav.selected, 3);
        nav.apply(4, ListNavKey::Down);
        assert_eq!(nav.selected, 0);
        nav.apply(4, ListNavKey::Down);
        assert_eq!(nav.selected, 1);
    }

    #[test]
    fn home_end_and_bounds_clamp() {
        let mut nav = ListNavState { selected: 2 };
        nav.apply(5, ListNavKey::Home);
        assert_eq!(nav.selected, 0);
        nav.apply(5, ListNavKey::End);
        assert_eq!(nav.selected, 4);
        // The list shrank (folder collapsed / search narrowed): stay in range.
        nav.clamp(2);
        assert_eq!(nav.selected, 1);
        nav.apply(2, ListNavKey::Down);
        assert_eq!(nav.selected, 0);
        // An empty list has no selectable row.
        nav.apply(0, ListNavKey::Down);
        assert_eq!(nav.selected, 0);
        nav.apply(0, ListNavKey::Activate);
        assert_eq!(nav.selected, 0);
    }

    #[test]
    fn activation_reports_only_on_a_nonempty_list() {
        let mut nav = ListNavState { selected: 1 };
        assert!(nav.apply(3, ListNavKey::Activate));
        assert_eq!(nav.selected, 1);
        assert!(!nav.apply(0, ListNavKey::Activate));
        assert!(!nav.apply(3, ListNavKey::Down));
    }
}
