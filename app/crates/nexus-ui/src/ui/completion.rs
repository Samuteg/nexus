//! Autocomplete popup rendering for the editor.
//!
//! Renders the active `CompletionState` as a floating list anchored at the
//! cursor. Keyboard handling happens in `editor.rs` before the text widget so
//! arrow keys and Enter never leak into the editor buffer.

use crate::application::editor::completion::CompletionState;
use crate::theme::Palette;
use crate::ui::widgets;
use egui::{pos2, Order, Vec2};

/// Renders the completion popup at `anchor` (top-left of the popup).
/// Updates `state.selected` on hover and returns `Some(index)` when clicked.
pub fn show(
    ctx: &egui::Context,
    id: egui::Id,
    palette: &Palette,
    state: &mut CompletionState,
    anchor: egui::Pos2,
) -> Option<usize> {
    if !state.active || state.items.is_empty() {
        return None;
    }

    let p = palette.clone();
    let row_height = 30.0;
    let max_rows = 8usize.min(state.items.len());
    let height = (max_rows as f32) * row_height + 12.0;
    let width = 300.0f32;

    // Keep the popup inside the screen.
    let screen = ctx.screen_rect();
    let x = anchor
        .x
        .min(screen.right() - width - 8.0)
        .max(screen.left() + 8.0);
    let y = if anchor.y + height < screen.bottom() - 8.0 {
        anchor.y + 14.0
    } else {
        (anchor.y - height - 6.0).max(screen.top() + 8.0)
    };

    let mut clicked = None;
    let mut hovered = None;
    egui::Area::new(id)
        .order(Order::Tooltip)
        .fixed_pos(pos2(x, y))
        .show(ctx, |ui| {
            let frame = egui::Frame::none()
                .fill(p.card)
                .stroke(egui::Stroke::new(1.0_f32, p.border))
                .rounding(egui::Rounding::same(10.0))
                .shadow(egui::epaint::Shadow {
                    offset: Vec2::new(0.0, 8.0),
                    blur: 24.0,
                    spread: 0.0,
                    color: egui::Color32::from_black_alpha(70),
                })
                .inner_margin(egui::Margin::symmetric(6.0, 6.0));
            frame.show(ui, |ui| {
                ui.set_min_width(width - 12.0);
                ui.set_max_width(width - 12.0);
                let inner = egui::ScrollArea::vertical()
                    .max_height(height - 12.0)
                    .show(ui, |ui| {
                        let mut chosen = None;
                        let mut hover = None;
                        for (i, item) in state.items.iter().enumerate() {
                            let r = widgets::list_row(
                                ui,
                                &item.label,
                                Some(&item.detail),
                                i == state.selected,
                                &p,
                            );
                            if r.hovered() {
                                hover = Some(i);
                            }
                            if r.clicked() {
                                chosen = Some(i);
                            }
                        }
                        (chosen, hover)
                    })
                    .inner;
                clicked = inner.0;
                hovered = inner.1;
            });
        });

    if let Some(i) = hovered {
        state.selected = i;
    }
    clicked
}
