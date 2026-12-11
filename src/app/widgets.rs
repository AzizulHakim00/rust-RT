use eframe::egui::{
    self, pos2, vec2, Align2, Color32, Pos2, Rect, Response, Sense, Shape, Stroke, StrokeKind, Ui,
    Vec2,
};

use super::theme::{self, font, strong, Colors};

#[derive(Clone, Copy)]
pub(super) enum Glyph {
    Plus,
    Sheet,
    File,
    Folder,
    Camera,
    Sun,
    Settings,
    Search,
    Exam,
    Archive,
    Database,
    More,
    Clock,
    Pause,
    Play,
    Stop,
    Record,
    Shield,
    Chart,
    Window,
    Link,
    Check,
    Close,
    Arrow,
    Panel,
}

impl Glyph {
    fn button_label(self) -> &'static str {
        match self {
            Self::More => "Project options",
            Self::Close => "Close",
            Self::Panel => "Activity inspector",
            Self::Camera => "Recordings",
            Self::Folder => "Reports folder",
            _ => "Action",
        }
    }

    pub fn draw(self, p: &egui::Painter, center: Pos2, size: f32, color: Color32) {
        let at = |x, y| center + vec2(x, y) * size / 16.0;
        let stroke = Stroke::new((size / 13.0).max(1.0), color);
        let line = |a: (f32, f32), b: (f32, f32)| {
            p.line_segment([at(a.0, a.1), at(b.0, b.1)], stroke);
        };
        let path = |points: &[(f32, f32)]| {
            p.add(Shape::line(
                points.iter().map(|&(x, y)| at(x, y)).collect(),
                stroke,
            ))
        };
        let rect = |a: (f32, f32), b: (f32, f32), r| {
            p.rect_stroke(
                Rect::from_min_max(at(a.0, a.1), at(b.0, b.1)),
                r,
                stroke,
                StrokeKind::Inside,
            );
        };
        let circle = |x, y, r| {
            p.circle_stroke(at(x, y), r * size / 16.0, stroke);
        };
        match self {
            Self::Plus | Self::Close => {
                let w = if matches!(self, Self::Plus) { 0.0 } else { 4.0 };
                line((-4.5, -w), (4.5, w));
                line((-w, 4.5), (w, -4.5));
            }
            Self::Sheet | Self::Window | Self::Panel => {
                rect((-6.0, -5.8), (6.0, 5.8), 1.0);
                line((-5.7, -2.3), (5.7, -2.3));
                if !matches!(self, Self::Window) {
                    line((-1.5, -2.1), (-1.5, 5.2));
                }
                if matches!(self, Self::Sheet) {
                    line((-5.7, 1.6), (5.7, 1.6));
                }
            }
            Self::Folder => {
                path(&[
                    (-6.5, 5.0),
                    (-6.5, -4.8),
                    (-1.6, -4.8),
                    (0.2, -2.9),
                    (6.5, -2.9),
                    (6.5, 5.0),
                    (-6.5, 5.0),
                ]);
            }
            Self::File | Self::Exam => {
                path(&[
                    (-4.5, 6.3),
                    (-4.5, -6.3),
                    (1.2, -6.3),
                    (4.5, -3.0),
                    (4.5, 6.3),
                    (-4.5, 6.3),
                ]);
                path(&[(1.0, -6.3), (1.0, -2.8), (4.5, -2.8)]);
                line((-2.3, 0.7), (2.3, 0.7));
                line((-2.3, 3.2), (2.3, 3.2));
            }
            Self::Camera => {
                rect((-7.0, -4.0), (2.7, 4.0), 1.0);
                path(&[(3.0, -1.6), (7.0, -4.0), (7.0, 4.0), (3.0, 1.6)]);
            }
            Self::Settings => {
                for (y, x) in [(-4.0, -2.0), (3.0, 2.5)] {
                    line((-6.4, y), (x - 1.6, y));
                    line((x + 1.6, y), (6.4, y));
                    circle(x, y, 1.6);
                }
            }
            Self::Sun => {
                circle(0.0, 0.0, 3.4);
                for i in 0..8 {
                    let a = i as f32 * std::f32::consts::FRAC_PI_4;
                    line(
                        (4.8 * a.cos(), 4.8 * a.sin()),
                        (7.0 * a.cos(), 7.0 * a.sin()),
                    );
                }
            }
            Self::Search => {
                circle(-1.35, -1.45, 4.1);
                line((1.6, 1.6), (6.0, 6.0));
            }
            Self::Archive => {
                rect((-6.0, -5.0), (6.0, -2.3), 1.0);
                rect((-5.0, -2.4), (5.0, 5.5), 0.5);
                line((-2.0, 0.4), (2.0, 0.4));
            }
            Self::Database => {
                for y in [-4.1, -0.5, 3.2] {
                    let pts: Vec<_> = (0..=18)
                        .map(|i| {
                            let a = i as f32 / 18.0 * std::f32::consts::TAU;
                            at(5.0 * a.cos(), y + 1.8 * a.sin())
                        })
                        .collect();
                    p.add(Shape::line(pts, stroke));
                }
                line((-5.0, -4.1), (-5.0, 3.2));
                line((5.0, -4.1), (5.0, 3.2));
            }
            Self::More => {
                for x in [-4.0, 0.0, 4.0] {
                    p.circle_filled(at(x, 0.0), size / 12.0, color);
                }
            }
            Self::Clock => {
                circle(0.0, 1.0, 5.5);
                line((-2.0, -7.0), (2.0, -7.0));
                line((0.0, -3.0), (0.0, 1.0));
                line((0.0, 1.0), (2.1, 2.8));
            }
            Self::Pause => {
                for x in [-2.2, 2.2] {
                    line((x, -5.0), (x, 5.0));
                }
            }
            Self::Play => {
                p.add(Shape::convex_polygon(
                    vec![at(-3.8, -5.6), at(5.5, 0.0), at(-3.8, 5.6)],
                    color,
                    Stroke::NONE,
                ));
            }
            Self::Stop => {
                p.rect_filled(Rect::from_min_max(at(-4.0, -4.0), at(4.0, 4.0)), 1.0, color);
            }
            Self::Record => circle(0.0, 0.0, 4.4),
            Self::Shield => {
                path(&[
                    (-5.1, -4.8),
                    (0.0, -6.7),
                    (5.1, -4.8),
                    (4.4, 2.6),
                    (0.0, 6.5),
                    (-4.4, 2.6),
                    (-5.1, -4.8),
                ]);
                path(&[(-2.0, 0.2), (-0.6, 1.7), (2.4, -1.8)]);
            }
            Self::Chart => {
                path(&[(-5.6, -5.6), (-5.6, 5.1), (6.0, 5.1)]);
                for (x, y) in [(-2.2, -0.4), (1.2, -4.5), (4.6, -2.3)] {
                    line((x, 3.0), (x, y));
                }
            }
            Self::Link => {
                path(&[
                    (-1.3, -4.2),
                    (2.2, -6.2),
                    (5.4, -5.4),
                    (6.2, -2.5),
                    (3.2, 0.4),
                    (1.4, 0.4),
                ]);
                path(&[
                    (1.3, 4.2),
                    (-2.2, 6.2),
                    (-5.4, 5.4),
                    (-6.2, 2.5),
                    (-3.2, -0.4),
                    (-1.4, -0.4),
                ]);
                line((-2.5, 2.5), (2.5, -2.5));
            }
            Self::Check => {
                path(&[(-5.0, 0.0), (-1.5, 3.5), (5.0, -3.8)]);
            }
            Self::Arrow => {
                line((-5.6, 0.0), (5.4, 0.0));
                path(&[(1.2, -4.2), (5.6, 0.0), (1.2, 4.2)]);
            }
        }
    }
}

#[derive(Clone, Copy)]
pub(super) enum ButtonKind {
    Primary,
    Secondary,
    Ghost,
    Recording(bool),
}

pub(super) struct Controls {
    pub colors: Colors,
    pub reduced: bool,
}

impl Controls {
    pub fn button(
        &self,
        ui: &mut Ui,
        label: &str,
        icon: Option<Glyph>,
        kind: ButtonKind,
        enabled: bool,
    ) -> Response {
        let c = self.colors;
        let height = if matches!(kind, ButtonKind::Ghost) {
            34.0
        } else {
            36.0
        };
        let fg = match kind {
            ButtonKind::Primary => c.on_primary,
            ButtonKind::Ghost => c.muted,
            ButtonKind::Recording(true) => c.error,
            _ => c.text,
        };
        let mut caption = ui.painter().layout_no_wrap(label.into(), strong(12.0), fg);
        let mut icon_width = if icon.is_some() {
            16.0 + if label.is_empty() { 0.0 } else { 7.0 }
        } else {
            0.0
        };
        let compact = matches!(kind, ButtonKind::Recording(_))
            && icon.is_some()
            && caption.size().x + icon_width + 22.0 > ui.available_width();
        let display_label = if compact { "" } else { label };
        if compact {
            caption = ui.painter().layout_no_wrap(String::new(), strong(12.0), fg);
            icon_width = 16.0;
        }
        let size = vec2((caption.size().x + icon_width + 22.0).max(34.0), height);
        let (auto, rect) = ui.allocate_space(size);
        let response = ui.interact(
            rect,
            auto,
            if enabled {
                Sense::click()
            } else {
                Sense::hover()
            },
        );
        let label_for_assistive_tech = if label.is_empty() {
            icon.map_or("Action", Glyph::button_label)
        } else {
            label
        };
        response.widget_info(|| {
            egui::WidgetInfo::labeled(
                egui::WidgetType::Button,
                enabled && ui.is_enabled(),
                label_for_assistive_tech,
            )
        });
        let enabled = enabled && ui.is_enabled();
        if enabled && response.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        let now = ui.input(|i| i.time);
        let stamp_key = response.id.with("ripple");
        if !self.reduced && enabled && response.clicked() {
            let origin = response.interact_pointer_pos().unwrap_or(rect.center());
            ui.ctx()
                .data_mut(|d| d.insert_temp(stamp_key, (now, origin)));
        }
        let stamp = (!self.reduced)
            .then(|| ui.ctx().data(|d| d.get_temp::<(f64, Pos2)>(stamp_key)))
            .flatten();
        let t = stamp.map_or(1.0, |(at, _)| ((now - at) / 0.5).clamp(0.0, 1.0) as f32);
        if t < 1.0 {
            ui.ctx().request_repaint();
        }
        let held = response.is_pointer_button_down_on() && !self.reduced;
        let scale = if held {
            0.96
        } else {
            1.0 - 0.04 * (1.0 - theme::ease(t / 0.4))
        };
        let face = Rect::from_center_size(rect.center(), rect.size() * scale);
        let mut fill = match kind {
            ButtonKind::Primary => c.primary,
            ButtonKind::Secondary => c.raised,
            ButtonKind::Recording(true) => theme::tint(c.surface, c.error, 0.14),
            ButtonKind::Ghost => Color32::TRANSPARENT,
            ButtonKind::Recording(false) => c.surface,
        };
        let hover = enabled && (response.hovered() || response.has_focus());
        if hover {
            fill = if matches!(kind, ButtonKind::Ghost) {
                c.raised
            } else {
                theme::tint(fill, c.accent, 0.15)
            };
        }
        let painter = ui.painter();
        let border = if response.has_focus() {
            Stroke::new(1.0_f32, c.accent)
        } else if matches!(kind, ButtonKind::Ghost) {
            Stroke::NONE
        } else {
            Stroke::new(1.0_f32, c.border)
        };
        let opacity = if enabled { 1.0 } else { 0.5 };
        painter.rect(
            face,
            6,
            fill.gamma_multiply(opacity),
            border,
            StrokeKind::Inside,
        );
        if let Some((_, origin)) = stamp.filter(|_| t < 1.0) {
            painter.with_clip_rect(face.shrink(2.0)).circle_filled(
                origin,
                face.width() * theme::ease(t),
                c.accent.gamma_multiply(0.24 * (1.0 - t)),
            );
        }
        let x = face.center().x - (caption.size().x + icon_width) * 0.5;
        if let Some(icon) = icon {
            let color = match kind {
                ButtonKind::Recording(_) => c.error,
                ButtonKind::Primary => fg,
                _ => {
                    if hover {
                        c.accent
                    } else {
                        fg
                    }
                }
            };
            icon.draw(
                painter,
                pos2(x + 8.0, face.center().y),
                16.0,
                color.gamma_multiply(opacity),
            );
        }
        let caption_position = pos2(x + icon_width, face.center().y - caption.size().y * 0.5);
        if enabled {
            painter.galley(caption_position, caption, fg);
        } else {
            painter.text(
                caption_position,
                Align2::LEFT_TOP,
                display_label,
                strong(12.0),
                fg.gamma_multiply(0.52),
            );
        }
        if compact {
            response.on_hover_text(label)
        } else {
            response
        }
    }
}

pub(super) fn caption(ui: &mut Ui, text: &str, color: Color32) {
    ui.label(
        egui::RichText::new(text)
            .font(strong(10.0))
            .color(color)
            .extra_letter_spacing(1.0),
    );
}

pub(super) fn text(ui: &mut Ui, value: &str, size: f32, color: Color32) {
    ui.label(egui::RichText::new(value).font(font(size)).color(color));
}

pub(super) fn title(ui: &mut Ui, value: &str, size: f32, color: Color32) {
    ui.label(egui::RichText::new(value).font(strong(size)).color(color));
}

pub(super) fn truncated(ui: &mut Ui, value: &str, size: f32, color: Color32, emphasized: bool) {
    ui.add(
        egui::Label::new(
            egui::RichText::new(value)
                .font(if emphasized { strong(size) } else { font(size) })
                .color(color),
        )
        .truncate(),
    )
    .on_hover_text(value);
}

pub(super) fn rule(ui: &mut Ui, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
    ui.painter()
        .hline(rect.x_range(), rect.center().y, Stroke::new(1.0_f32, color));
}

pub(super) fn dot(ui: &mut Ui, color: Color32, pulse: bool) {
    let (rect, _) = ui.allocate_exact_size(vec2(8.0, 10.0), Sense::hover());
    let amount = if pulse {
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(90));
        ((ui.input(|i| i.time) * 3.4).sin() as f32 + 1.0) * 0.5
    } else {
        0.0
    };
    if pulse {
        ui.painter().circle_filled(
            rect.center(),
            3.5 + 3.0 * amount,
            color.gamma_multiply(0.20 * (1.0 - amount)),
        );
    }
    ui.painter().circle_filled(rect.center(), 3.4, color);
}
