use crate::icons::{self, Icon};
use crate::theme::{self, Palette};
use egui::{
    pos2, Align2, Color32, Frame, Id, Margin, Response, RichText, Rounding, Sense, Stroke, Ui, Vec2,
};

pub fn primary_button(ui: &mut Ui, label: &str, palette: &Palette) -> Response {
    let button = egui::Button::new(
        RichText::new(label)
            .color(Color32::WHITE)
            .font(theme::font(13.0, theme::semibold())),
    )
    .fill(palette.accent)
    .stroke(Stroke::NONE)
    .rounding(Rounding::same(7.0))
    .min_size(Vec2::new(0.0, 30.0));
    let resp = ui.add(button);
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp
}

pub fn ghost_button(ui: &mut Ui, label: &str, palette: &Palette, active: bool) -> Response {
    let (fill, text) = if active {
        (palette.active, palette.strong)
    } else {
        (Color32::TRANSPARENT, palette.muted)
    };
    let button = egui::Button::new(
        RichText::new(label)
            .font(theme::font(12.5, theme::medium()))
            .color(text),
    )
    .fill(fill)
    .stroke(Stroke::NONE)
    .rounding(Rounding::same(6.0))
    .min_size(Vec2::new(0.0, 26.0));
    let resp = ui.add(button);
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp
}

pub fn ghost_icon_button(ui: &mut Ui, icon: Icon, palette: &Palette, tooltip: &str) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(28.0), Sense::click());
    if resp.hovered() {
        ui.painter()
            .rect_filled(rect, Rounding::same(6.0), palette.hover);
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let color = if resp.hovered() {
        palette.text
    } else {
        palette.muted
    };
    icons::paint_at(ui.painter(), rect.center(), 15.0, icon, color);
    resp.on_hover_text(tooltip)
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
    let font = theme::font(12.5, theme::medium());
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

    let mut resp: Option<Response> = None;
    for (i, (icon, label, _shortcut)) in items.iter().enumerate() {
        let item_resp = if icon_only {
            ghost_icon_button(ui, *icon, palette, label)
        } else {
            ghost_button(ui, label, palette, false)
        };
        let hovered = item_resp.hovered();
        let clicked = item_resp.clicked();
        if clicked {
            ui.memory_mut(|m| {
                m.data.insert_temp(Id::new("ghost_btn_idx"), i as u64);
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
    resp
}

pub fn subtle_button(ui: &mut Ui, label: &str, palette: &Palette) -> Response {
    let button = egui::Button::new(
        RichText::new(label)
            .font(theme::font(12.5, theme::medium()))
            .color(palette.text),
    )
    .fill(palette.hover)
    .stroke(Stroke::new(1.0_f32, palette.border))
    .rounding(Rounding::same(6.0))
    .min_size(Vec2::new(0.0, 28.0));
    let resp = ui.add(button);
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp
}

pub fn danger_button(ui: &mut Ui, label: &str, palette: &Palette) -> Response {
    let button = egui::Button::new(
        RichText::new(label)
            .font(theme::font(13.0, theme::semibold()))
            .color(Color32::WHITE),
    )
    .fill(palette.danger)
    .stroke(Stroke::NONE)
    .rounding(Rounding::same(7.0))
    .min_size(Vec2::new(0.0, 30.0));
    let resp = ui.add(button);
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp
}

pub fn icon_button(ui: &mut Ui, icon: Icon, size: f32, color: Color32, tip: &str) -> Response {
    icons::icon_button(ui, icon, size, color, tip)
}

pub fn section_label(ui: &mut Ui, text: &str, palette: &Palette) {
    ui.add_space(2.0);
    ui.label(
        RichText::new(text.to_uppercase())
            .font(theme::font(10.0, theme::semibold()))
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
                    .font(theme::font(10.5, theme::mono()))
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
                    .font(theme::font(11.0, theme::medium()))
                    .color(palette.accent),
            );
        })
        .response
        .interact(Sense::click());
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
            palette.accent,
        );
        ui.add_space(10.0);
        ui.label(
            RichText::new(title)
                .font(theme::font(17.0, theme::semibold()))
                .color(palette.strong),
        );
        ui.add_space(3.0);
        ui.label(
            RichText::new(body)
                .font(theme::font(12.5, theme::proportional()))
                .color(palette.muted),
        );
        if let Some(action) = action {
            ui.add_space(16.0);
            action_resp = Some(primary_button(ui, action, palette));
        }
    });
    action_resp
}

pub fn progress_bar(ui: &mut Ui, fraction: f32, palette: &Palette) {
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 3.0), Sense::hover());
    ui.painter()
        .rect_filled(rect, Rounding::same(2.0), palette.hover);
    let fill = egui::Rect::from_min_size(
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

/// A full-width list row with an optional second line. Returns the click response.
pub fn list_row(
    ui: &mut Ui,
    title: &str,
    subtitle: Option<&str>,
    active: bool,
    palette: &Palette,
) -> Response {
    let height = if subtitle.is_some() { 44.0 } else { 30.0 };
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
    if subtitle.is_some() {
        ui.painter().text(
            pos2(rect.left() + 8.0, rect.top() + 7.0),
            Align2::LEFT_TOP,
            title,
            theme::font(12.5, theme::medium()),
            if active { palette.strong } else { palette.text },
        );
        ui.painter().text(
            pos2(rect.left() + 8.0, rect.top() + 25.0),
            Align2::LEFT_TOP,
            subtitle.unwrap_or_default(),
            theme::font(10.5, theme::proportional()),
            palette.faint,
        );
    } else {
        ui.painter().text(
            pos2(rect.left() + 8.0, rect.center().y),
            Align2::LEFT_CENTER,
            title,
            theme::font(12.5, theme::medium()),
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
    let row = list_row(ui, title, subtitle, active, palette);
    let rect = row.rect;
    let icon_rect = egui::Rect::from_min_size(
        pos2(rect.right() - 24.0, rect.center().y - 10.0),
        Vec2::splat(20.0),
    );
    let icon_resp = ui.allocate_rect(icon_rect, Sense::click());
    let color = if icon_resp.hovered() {
        palette.strong
    } else {
        palette.faint
    };
    icons::paint_at(ui.painter(), icon_rect.center(), 13.0, trailing, color);
    if icon_resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    (row, icon_resp)
}
