use egui::{
    epaint::PathShape, Color32, CursorIcon, Pos2, Rect, Response, Rounding, Sense, Shape, Stroke,
    Ui, Vec2,
};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

// The complete glyph set of the app. A few symbols are drawn but not yet
// wired to a screen; they stay here so later phases (graph, canvas, sync)
// reuse the same visual language instead of inventing new icons.
#[allow(dead_code)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    Logo,
    Files,
    Search,
    Tag,
    Star,
    StarFilled,
    Settings,
    Sun,
    Moon,
    Plus,
    Folder,
    FolderOpen,
    File,
    ChevronRight,
    ChevronDown,
    Close,
    Pencil,
    Link,
    Backlink,
    PanelLeft,
    PanelRight,
    Book,
    Trash,
    Copy,
    Refresh,
    More,
    Check,
    Warning,
    External,
    Clock,
    Network,
    Sparkle,
    Save,
    Home,
    ArrowLeft,
    ArrowRight,
    Hash,
    ListTree,
    Info,
    Sliders,
    Lock,
    CloudOff,
    Keyboard,
    Calendar,
    // Reserved for later phases (workspace layout switcher, palette header).
    #[allow(dead_code)]
    Layout,
    #[allow(dead_code)]
    Command,
    #[allow(dead_code)]
    Dot,
}

fn pt(rect: Rect, x: f32, y: f32) -> Pos2 {
    Pos2::new(
        rect.min.x + rect.width() * x,
        rect.min.y + rect.height() * y,
    )
}

fn stroke(color: Color32, rect: Rect) -> Stroke {
    let s = rect.width().min(rect.height());
    Stroke::new((s / 16.0 * 1.55).max(1.0), color)
}

// Shape-building helpers. They accept `impl Into<Shape>` so callers can keep
// the exact same geometry code that previously went straight to the Painter.
fn add(out: &mut Vec<Shape>, shape: impl Into<Shape>) {
    out.push(shape.into());
}

fn ln(out: &mut Vec<Shape>, pts: &[Pos2], stroke: Stroke) {
    out.push(Shape::line(pts.to_vec(), stroke));
}

fn poly(out: &mut Vec<Shape>, rect: Rect, pts: &[(f32, f32)], stroke: Stroke) {
    let points: Vec<Pos2> = pts.iter().map(|(x, y)| pt(rect, *x, *y)).collect();
    out.push(Shape::closed_line(points, stroke));
}

fn line_segment(
    out: &mut Vec<Shape>,
    points: [Pos2; 2],
    stroke: impl Into<egui::epaint::PathStroke>,
) {
    out.push(Shape::line_segment(points, stroke));
}

fn circle_filled(out: &mut Vec<Shape>, center: Pos2, radius: f32, color: Color32) {
    out.push(Shape::circle_filled(center, radius, color));
}

fn circle_stroke(out: &mut Vec<Shape>, center: Pos2, radius: f32, stroke: Stroke) {
    out.push(Shape::circle_stroke(center, radius, stroke));
}

fn rect_stroke(out: &mut Vec<Shape>, rect: Rect, rounding: Rounding, stroke: Stroke) {
    out.push(Shape::rect_stroke(rect, rounding, stroke));
}

/// Builds the icon geometry in a local rectangle (top-left at the origin).
/// Called once per `(icon, color, size)` and then cached.
fn build_shapes(rect: Rect, icon: Icon, color: Color32) -> Vec<Shape> {
    let mut out = Vec::new();

    let st = stroke(color, rect);
    let w = st.width;
    match icon {
        Icon::Logo => {
            let c = pt(rect, 0.5, 0.5);
            let r = rect.width() * 0.34;
            let mut points = Vec::new();
            for i in 0..6 {
                let a = std::f32::consts::FRAC_PI_2 + i as f32 * std::f32::consts::TAU / 6.0;
                let node = Pos2::new(c.x + a.cos() * r, c.y + a.sin() * r * 0.92);
                points.push(node);
                line_segment(
                    &mut out,
                    [c, node],
                    Stroke::new(w * 0.8, color.gamma_multiply(0.55)),
                );
            }
            for i in 0..6 {
                line_segment(
                    &mut out,
                    [points[i], points[(i + 1) % 6]],
                    Stroke::new(w * 0.65, color.gamma_multiply(0.30)),
                );
                circle_filled(&mut out, points[i], rect.width() * 0.075, color);
            }
            circle_filled(&mut out, c, rect.width() * 0.11, color);
        }
        Icon::Files => {
            poly(
                &mut out,
                rect,
                &[
                    (0.30, 0.18),
                    (0.62, 0.18),
                    (0.74, 0.31),
                    (0.74, 0.76),
                    (0.30, 0.76),
                ],
                st,
            );
            ln(
                &mut out,
                &[
                    pt(rect, 0.62, 0.18),
                    pt(rect, 0.62, 0.31),
                    pt(rect, 0.74, 0.31),
                ],
                st,
            );
            ln(
                &mut out,
                &[
                    pt(rect, 0.22, 0.28),
                    pt(rect, 0.22, 0.84),
                    pt(rect, 0.66, 0.84),
                ],
                st,
            );
        }
        Icon::File => {
            poly(
                &mut out,
                rect,
                &[
                    (0.28, 0.14),
                    (0.60, 0.14),
                    (0.74, 0.30),
                    (0.74, 0.86),
                    (0.28, 0.86),
                ],
                st,
            );
            ln(
                &mut out,
                &[
                    pt(rect, 0.60, 0.14),
                    pt(rect, 0.60, 0.30),
                    pt(rect, 0.74, 0.30),
                ],
                st,
            );
            ln(&mut out, &[pt(rect, 0.38, 0.50), pt(rect, 0.64, 0.50)], st);
            ln(&mut out, &[pt(rect, 0.38, 0.65), pt(rect, 0.58, 0.65)], st);
        }
        Icon::Search => {
            circle_stroke(&mut out, pt(rect, 0.44, 0.43), rect.width() * 0.23, st);
            ln(&mut out, &[pt(rect, 0.62, 0.62), pt(rect, 0.82, 0.82)], st);
        }
        Icon::Tag => {
            poly(
                &mut out,
                rect,
                &[
                    (0.16, 0.46),
                    (0.46, 0.16),
                    (0.86, 0.16),
                    (0.86, 0.56),
                    (0.56, 0.86),
                ],
                st,
            );
            circle_filled(&mut out, pt(rect, 0.66, 0.34), rect.width() * 0.055, color);
        }
        Icon::Star | Icon::StarFilled => {
            let c = pt(rect, 0.5, 0.52);
            let outer = rect.width() * 0.37;
            let inner = outer * 0.45;
            let mut points = Vec::new();
            for i in 0..10 {
                let a = -std::f32::consts::FRAC_PI_2 + i as f32 * std::f32::consts::PI / 5.0;
                let r = if i % 2 == 0 { outer } else { inner };
                points.push(Pos2::new(c.x + a.cos() * r, c.y + a.sin() * r));
            }
            if icon == Icon::StarFilled {
                add(&mut out, Shape::convex_polygon(points, color, Stroke::NONE));
            } else {
                add(&mut out, Shape::closed_line(points, st));
            }
        }
        Icon::Settings => {
            let c = pt(rect, 0.5, 0.5);
            circle_stroke(&mut out, c, rect.width() * 0.16, st);
            for i in 0..8 {
                let a = i as f32 * std::f32::consts::TAU / 8.0;
                let from = Pos2::new(
                    c.x + a.cos() * 0.27 * rect.width(),
                    c.y + a.sin() * 0.27 * rect.width(),
                );
                let to = Pos2::new(
                    c.x + a.cos() * 0.38 * rect.width(),
                    c.y + a.sin() * 0.38 * rect.width(),
                );
                ln(&mut out, &[from, to], st);
            }
        }
        Icon::Sun => {
            let c = pt(rect, 0.5, 0.5);
            circle_stroke(&mut out, c, rect.width() * 0.18, st);
            for i in 0..8 {
                let a = i as f32 * std::f32::consts::TAU / 8.0;
                let from = Pos2::new(
                    c.x + a.cos() * 0.30 * rect.width(),
                    c.y + a.sin() * 0.30 * rect.width(),
                );
                let to = Pos2::new(
                    c.x + a.cos() * 0.41 * rect.width(),
                    c.y + a.sin() * 0.41 * rect.width(),
                );
                ln(&mut out, &[from, to], stroke(color, rect));
            }
        }
        Icon::Moon => {
            let c = pt(rect, 0.52, 0.5);
            let r = rect.width() * 0.32;
            let mut pts = Vec::new();
            for i in 0..=18 {
                let a = 0.55 + i as f32 / 18.0 * (std::f32::consts::TAU - 1.1);
                pts.push(Pos2::new(c.x + a.cos() * r, c.y + a.sin() * r));
            }
            for i in 0..=14 {
                let a = 0.55 + (14 - i) as f32 / 14.0 * (std::f32::consts::TAU - 1.1);
                pts.push(Pos2::new(
                    c.x + r * 0.62 + a.cos() * r * 0.78,
                    c.y - r * 0.18 + a.sin() * r * 0.78,
                ));
            }
            add(&mut out, PathShape::closed_line(pts, st));
        }
        Icon::Plus => {
            ln(&mut out, &[pt(rect, 0.5, 0.18), pt(rect, 0.5, 0.82)], st);
            ln(&mut out, &[pt(rect, 0.18, 0.5), pt(rect, 0.82, 0.5)], st);
        }
        Icon::Folder | Icon::FolderOpen => {
            if icon == Icon::Folder {
                poly(
                    &mut out,
                    rect,
                    &[
                        (0.12, 0.30),
                        (0.12, 0.80),
                        (0.88, 0.80),
                        (0.88, 0.36),
                        (0.48, 0.36),
                        (0.40, 0.26),
                        (0.12, 0.26),
                    ],
                    st,
                );
            } else {
                poly(
                    &mut out,
                    rect,
                    &[
                        (0.12, 0.30),
                        (0.12, 0.78),
                        (0.22, 0.78),
                        (0.36, 0.46),
                        (0.94, 0.46),
                        (0.80, 0.78),
                        (0.88, 0.78),
                        (0.88, 0.34),
                        (0.48, 0.34),
                        (0.40, 0.24),
                        (0.12, 0.24),
                    ],
                    st,
                );
                ln(&mut out, &[pt(rect, 0.36, 0.46), pt(rect, 0.80, 0.78)], st);
            }
        }
        Icon::ChevronRight => {
            ln(
                &mut out,
                &[
                    pt(rect, 0.38, 0.24),
                    pt(rect, 0.64, 0.5),
                    pt(rect, 0.38, 0.76),
                ],
                st,
            );
        }
        Icon::ChevronDown => {
            ln(
                &mut out,
                &[
                    pt(rect, 0.24, 0.38),
                    pt(rect, 0.5, 0.64),
                    pt(rect, 0.76, 0.38),
                ],
                st,
            );
        }
        Icon::Close => {
            ln(&mut out, &[pt(rect, 0.26, 0.26), pt(rect, 0.74, 0.74)], st);
            ln(&mut out, &[pt(rect, 0.74, 0.26), pt(rect, 0.26, 0.74)], st);
        }
        Icon::Pencil => {
            ln(&mut out, &[pt(rect, 0.18, 0.82), pt(rect, 0.70, 0.30)], st);
            ln(&mut out, &[pt(rect, 0.63, 0.22), pt(rect, 0.78, 0.37)], st);
            ln(&mut out, &[pt(rect, 0.18, 0.82), pt(rect, 0.28, 0.78)], st);
        }
        Icon::Link => {
            let a = stroke(color, rect);
            add(
                &mut out,
                Shape::line_segment([pt(rect, 0.28, 0.72), pt(rect, 0.50, 0.50)], a),
            );
            circle_stroke(&mut out, pt(rect, 0.32, 0.56), rect.width() * 0.15, st);
            circle_stroke(&mut out, pt(rect, 0.68, 0.44), rect.width() * 0.15, st);
        }
        Icon::Backlink => {
            ln(&mut out, &[pt(rect, 0.72, 0.50), pt(rect, 0.22, 0.50)], st);
            ln(
                &mut out,
                &[
                    pt(rect, 0.42, 0.30),
                    pt(rect, 0.22, 0.50),
                    pt(rect, 0.42, 0.70),
                ],
                st,
            );
        }
        Icon::ArrowRight => {
            ln(&mut out, &[pt(rect, 0.22, 0.50), pt(rect, 0.78, 0.50)], st);
            ln(
                &mut out,
                &[
                    pt(rect, 0.58, 0.30),
                    pt(rect, 0.78, 0.50),
                    pt(rect, 0.58, 0.70),
                ],
                st,
            );
        }
        Icon::ArrowLeft => {
            ln(&mut out, &[pt(rect, 0.78, 0.50), pt(rect, 0.22, 0.50)], st);
            ln(
                &mut out,
                &[
                    pt(rect, 0.42, 0.30),
                    pt(rect, 0.22, 0.50),
                    pt(rect, 0.42, 0.70),
                ],
                st,
            );
        }
        Icon::PanelLeft | Icon::PanelRight => {
            rect_stroke(
                &mut out,
                Rect::from_min_max(pt(rect, 0.16, 0.20), pt(rect, 0.84, 0.80)),
                Rounding::same(2.0),
                st,
            );
            let x = if icon == Icon::PanelLeft { 0.38 } else { 0.62 };
            ln(&mut out, &[pt(rect, x, 0.20), pt(rect, x, 0.80)], st);
        }
        Icon::Book => {
            ln(&mut out, &[pt(rect, 0.50, 0.26), pt(rect, 0.50, 0.80)], st);
            ln(
                &mut out,
                &[
                    pt(rect, 0.50, 0.26),
                    pt(rect, 0.26, 0.22),
                    pt(rect, 0.14, 0.26),
                    pt(rect, 0.14, 0.74),
                    pt(rect, 0.26, 0.70),
                    pt(rect, 0.50, 0.78),
                ],
                st,
            );
            ln(
                &mut out,
                &[
                    pt(rect, 0.50, 0.26),
                    pt(rect, 0.74, 0.22),
                    pt(rect, 0.86, 0.26),
                    pt(rect, 0.86, 0.74),
                    pt(rect, 0.74, 0.70),
                    pt(rect, 0.50, 0.78),
                ],
                st,
            );
        }
        Icon::Trash => {
            ln(&mut out, &[pt(rect, 0.22, 0.30), pt(rect, 0.78, 0.30)], st);
            ln(
                &mut out,
                &[
                    pt(rect, 0.40, 0.30),
                    pt(rect, 0.42, 0.20),
                    pt(rect, 0.58, 0.20),
                    pt(rect, 0.60, 0.30),
                ],
                st,
            );
            poly(
                &mut out,
                rect,
                &[(0.28, 0.30), (0.34, 0.84), (0.66, 0.84), (0.72, 0.30)],
                st,
            );
            ln(&mut out, &[pt(rect, 0.44, 0.42), pt(rect, 0.46, 0.72)], st);
            ln(&mut out, &[pt(rect, 0.56, 0.42), pt(rect, 0.54, 0.72)], st);
        }
        Icon::Copy => {
            rect_stroke(
                &mut out,
                Rect::from_min_max(pt(rect, 0.18, 0.18), pt(rect, 0.64, 0.64)),
                Rounding::same(1.0),
                st,
            );
            rect_stroke(
                &mut out,
                Rect::from_min_max(pt(rect, 0.36, 0.36), pt(rect, 0.82, 0.82)),
                Rounding::same(1.0),
                st,
            );
        }
        Icon::Refresh => {
            let c = pt(rect, 0.5, 0.5);
            let r = rect.width() * 0.30;
            let mut pts = Vec::new();
            for i in 0..=20 {
                let a = -0.5 + i as f32 / 20.0 * 5.1;
                pts.push(Pos2::new(c.x + a.cos() * r, c.y + a.sin() * r));
            }
            add(&mut out, PathShape::line(pts, st));
            let end = pt(rect, 0.70, 0.24);
            ln(
                &mut out,
                &[
                    Pos2::new(end.x - 0.10 * rect.width(), end.y),
                    end,
                    Pos2::new(end.x, end.y + 0.12 * rect.width()),
                ],
                st,
            );
        }
        Icon::More => {
            for x in [0.28, 0.5, 0.72] {
                circle_filled(&mut out, pt(rect, x, 0.5), rect.width() * 0.055, color);
            }
        }
        Icon::Check => {
            ln(
                &mut out,
                &[
                    pt(rect, 0.20, 0.52),
                    pt(rect, 0.42, 0.74),
                    pt(rect, 0.80, 0.28),
                ],
                st,
            );
        }
        Icon::Warning => {
            poly(
                &mut out,
                rect,
                &[(0.50, 0.14), (0.90, 0.84), (0.10, 0.84)],
                st,
            );
            ln(&mut out, &[pt(rect, 0.50, 0.40), pt(rect, 0.50, 0.62)], st);
            circle_filled(&mut out, pt(rect, 0.50, 0.73), rect.width() * 0.045, color);
        }
        Icon::External => {
            poly(
                &mut out,
                rect,
                &[(0.40, 0.18), (0.82, 0.18), (0.82, 0.60)],
                st,
            );
            ln(&mut out, &[pt(rect, 0.82, 0.18), pt(rect, 0.48, 0.52)], st);
            poly(
                &mut out,
                rect,
                &[(0.62, 0.50), (0.18, 0.50), (0.18, 0.86), (0.54, 0.86)],
                st,
            );
        }
        Icon::Clock => {
            circle_stroke(&mut out, pt(rect, 0.5, 0.5), rect.width() * 0.34, st);
            ln(
                &mut out,
                &[
                    pt(rect, 0.5, 0.30),
                    pt(rect, 0.5, 0.52),
                    pt(rect, 0.66, 0.62),
                ],
                st,
            );
        }
        Icon::Network => {
            let a = pt(rect, 0.50, 0.22);
            let b = pt(rect, 0.22, 0.70);
            let c = pt(rect, 0.78, 0.70);
            ln(
                &mut out,
                &[a, b, c, a],
                Stroke::new(w * 0.8, color.gamma_multiply(0.6)),
            );
            for n in [a, b, c] {
                circle_filled(&mut out, n, rect.width() * 0.085, color);
            }
        }
        Icon::Sparkle => {
            ln(
                &mut out,
                &[
                    pt(rect, 0.50, 0.10),
                    pt(rect, 0.58, 0.42),
                    pt(rect, 0.90, 0.50),
                    pt(rect, 0.58, 0.58),
                    pt(rect, 0.50, 0.90),
                    pt(rect, 0.42, 0.58),
                    pt(rect, 0.10, 0.50),
                    pt(rect, 0.42, 0.42),
                    pt(rect, 0.50, 0.10),
                ],
                st,
            );
        }
        Icon::Save => {
            poly(
                &mut out,
                rect,
                &[
                    (0.20, 0.18),
                    (0.74, 0.18),
                    (0.82, 0.28),
                    (0.82, 0.82),
                    (0.18, 0.82),
                    (0.18, 0.26),
                ],
                st,
            );
            rect_stroke(
                &mut out,
                Rect::from_min_max(pt(rect, 0.32, 0.18), pt(rect, 0.66, 0.40)),
                Rounding::ZERO,
                st,
            );
            rect_stroke(
                &mut out,
                Rect::from_min_max(pt(rect, 0.30, 0.56), pt(rect, 0.70, 0.82)),
                Rounding::same(1.0),
                st,
            );
        }
        Icon::Home => {
            poly(
                &mut out,
                rect,
                &[(0.14, 0.48), (0.50, 0.16), (0.86, 0.48)],
                st,
            );
            poly(
                &mut out,
                rect,
                &[(0.24, 0.44), (0.24, 0.84), (0.76, 0.84), (0.76, 0.44)],
                st,
            );
            rect_stroke(
                &mut out,
                Rect::from_min_max(pt(rect, 0.42, 0.60), pt(rect, 0.58, 0.84)),
                Rounding::ZERO,
                st,
            );
        }
        Icon::Hash => {
            ln(&mut out, &[pt(rect, 0.34, 0.18), pt(rect, 0.28, 0.82)], st);
            ln(&mut out, &[pt(rect, 0.66, 0.18), pt(rect, 0.60, 0.82)], st);
            ln(&mut out, &[pt(rect, 0.18, 0.38), pt(rect, 0.82, 0.38)], st);
            ln(&mut out, &[pt(rect, 0.16, 0.64), pt(rect, 0.80, 0.64)], st);
        }
        Icon::ListTree => {
            ln(&mut out, &[pt(rect, 0.18, 0.20), pt(rect, 0.82, 0.20)], st);
            ln(&mut out, &[pt(rect, 0.30, 0.42), pt(rect, 0.82, 0.42)], st);
            ln(&mut out, &[pt(rect, 0.30, 0.64), pt(rect, 0.82, 0.64)], st);
            ln(&mut out, &[pt(rect, 0.18, 0.84), pt(rect, 0.82, 0.84)], st);
        }
        Icon::Info => {
            circle_stroke(&mut out, pt(rect, 0.5, 0.5), rect.width() * 0.34, st);
            circle_filled(&mut out, pt(rect, 0.5, 0.32), rect.width() * 0.045, color);
            ln(&mut out, &[pt(rect, 0.5, 0.44), pt(rect, 0.5, 0.70)], st);
        }
        Icon::Sliders => {
            for (x, y) in [(0.30, 0.40), (0.50, 0.62), (0.70, 0.32)] {
                ln(&mut out, &[pt(rect, x, 0.16), pt(rect, x, 0.84)], st);
                circle_filled(&mut out, pt(rect, x, y), rect.width() * 0.07, color);
            }
        }
        Icon::Lock => {
            rect_stroke(
                &mut out,
                Rect::from_min_max(pt(rect, 0.24, 0.46), pt(rect, 0.76, 0.84)),
                Rounding::same(1.5),
                st,
            );
            let c = pt(rect, 0.5, 0.46);
            let mut pts = Vec::new();
            for i in 0..=10 {
                let a = std::f32::consts::PI + i as f32 * std::f32::consts::PI / 10.0;
                pts.push(Pos2::new(
                    c.x + a.cos() * 0.18 * rect.width(),
                    c.y + a.sin() * 0.18 * rect.width(),
                ));
            }
            add(&mut out, PathShape::line(pts, st));
            circle_filled(&mut out, pt(rect, 0.5, 0.64), rect.width() * 0.05, color);
        }
        Icon::CloudOff => {
            let c = pt(rect, 0.48, 0.48);
            circle_stroke(&mut out, c, rect.width() * 0.20, st);
            circle_stroke(&mut out, pt(rect, 0.64, 0.42), rect.width() * 0.15, st);
            ln(&mut out, &[pt(rect, 0.18, 0.82), pt(rect, 0.82, 0.18)], st);
        }
        Icon::Keyboard => {
            rect_stroke(
                &mut out,
                Rect::from_min_max(pt(rect, 0.10, 0.30), pt(rect, 0.90, 0.72)),
                Rounding::same(3.0),
                st,
            );
            for x in [0.24, 0.36, 0.48, 0.60, 0.72] {
                ln(
                    &mut out,
                    &[pt(rect, x, 0.42), pt(rect, x, 0.44)],
                    Stroke::new(w * 1.2, color),
                );
            }
            ln(&mut out, &[pt(rect, 0.30, 0.58), pt(rect, 0.70, 0.58)], st);
        }
        Icon::Calendar => {
            rect_stroke(
                &mut out,
                Rect::from_min_max(pt(rect, 0.16, 0.26), pt(rect, 0.84, 0.86)),
                Rounding::same(2.0),
                st,
            );
            ln(&mut out, &[pt(rect, 0.16, 0.44), pt(rect, 0.84, 0.44)], st);
            ln(&mut out, &[pt(rect, 0.34, 0.14), pt(rect, 0.34, 0.36)], st);
            ln(&mut out, &[pt(rect, 0.66, 0.14), pt(rect, 0.66, 0.36)], st);
        }
        Icon::Layout => {
            rect_stroke(
                &mut out,
                Rect::from_min_max(pt(rect, 0.12, 0.18), pt(rect, 0.88, 0.82)),
                Rounding::same(2.0),
                st,
            );
            ln(&mut out, &[pt(rect, 0.36, 0.18), pt(rect, 0.36, 0.82)], st);
            ln(&mut out, &[pt(rect, 0.36, 0.42), pt(rect, 0.88, 0.42)], st);
        }
        Icon::Command => {
            circle_stroke(&mut out, pt(rect, 0.32, 0.32), rect.width() * 0.10, st);
            circle_stroke(&mut out, pt(rect, 0.68, 0.32), rect.width() * 0.10, st);
            circle_stroke(&mut out, pt(rect, 0.32, 0.68), rect.width() * 0.10, st);
            circle_stroke(&mut out, pt(rect, 0.68, 0.68), rect.width() * 0.10, st);
        }
        Icon::Dot => {
            circle_filled(&mut out, pt(rect, 0.5, 0.5), rect.width() * 0.22, color);
        }
    }
    out
}

type IconKey = (usize, Color32, u32, u32);

thread_local! {
    static ICON_SHAPES: RefCell<HashMap<IconKey, Rc<Vec<Shape>>>> = RefCell::new(HashMap::new());
}

/// Cached, position-independent shapes keyed by icon, color and pixel size.
fn cached_shapes(rect: Rect, icon: Icon, color: Color32) -> Rc<Vec<Shape>> {
    let key = (
        icon as usize,
        color,
        rect.width().to_bits(),
        rect.height().to_bits(),
    );
    ICON_SHAPES.with(|cache| {
        if let Some(shapes) = cache.borrow().get(&key) {
            return Rc::clone(shapes);
        }
        let local = Rect::from_min_size(Pos2::ZERO, rect.size());
        let shapes = Rc::new(build_shapes(local, icon, color));
        cache.borrow_mut().insert(key, Rc::clone(&shapes));
        shapes
    })
}

pub fn paint(p: &egui::Painter, rect: Rect, icon: Icon, color: Color32) {
    let shapes = cached_shapes(rect, icon, color);
    // egui's Painter takes shapes by value: clone the cached batch once and
    // translate it in place instead of rebuilding every path and circle.
    let mut batch = Shape::Vec((*shapes).clone());
    batch.translate(rect.min.to_vec2());
    p.add(batch);
}

pub fn paint_at(p: &egui::Painter, center: Pos2, size: f32, icon: Icon, color: Color32) {
    paint(
        p,
        Rect::from_center_size(center, Vec2::splat(size)),
        icon,
        color,
    );
}

pub fn icon_button(ui: &mut Ui, icon: Icon, size: f32, color: Color32, tip: &str) -> Response {
    icon_button_filled(ui, icon, size, color, None, tip)
}

pub fn icon_button_filled(
    ui: &mut Ui,
    icon: Icon,
    size: f32,
    color: Color32,
    fill: Option<Color32>,
    tip: &str,
) -> Response {
    let hit = size + 12.0;
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(hit), Sense::click());
    let hovered = resp.hovered();
    if let Some(fill) = fill {
        ui.painter().rect_filled(rect, Rounding::same(6.0), fill);
    } else if hovered {
        ui.painter().rect_filled(
            rect,
            Rounding::same(6.0),
            ui.visuals().widgets.hovered.weak_bg_fill,
        );
    }
    let icon_rect = Rect::from_center_size(rect.center(), Vec2::splat(size));
    paint(
        ui.painter(),
        icon_rect,
        icon,
        if hovered {
            ui.visuals().strong_text_color()
        } else {
            color
        },
    );
    if hovered {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    if tip.is_empty() {
        resp
    } else {
        resp.on_hover_text(tip)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shapes_are_cached_per_icon_color_and_size() {
        let rect = Rect::from_center_size(Pos2::ZERO, Vec2::splat(16.0));
        let first = cached_shapes(rect, Icon::File, Color32::WHITE);
        let second = cached_shapes(rect, Icon::File, Color32::WHITE);
        assert!(Rc::ptr_eq(&first, &second));

        let other_color = cached_shapes(rect, Icon::File, Color32::BLACK);
        assert!(!Rc::ptr_eq(&first, &other_color));
        let other_size = cached_shapes(
            Rect::from_center_size(Pos2::ZERO, Vec2::splat(14.0)),
            Icon::File,
            Color32::WHITE,
        );
        assert!(!Rc::ptr_eq(&first, &other_size));
    }
}
