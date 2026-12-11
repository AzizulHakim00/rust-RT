use std::time::Duration;

use eframe::egui::{
    self, epaint, pos2, vec2, Align2, Color32, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2,
};

use super::theme::{self, digits, font, rgb};

#[derive(Default)]
pub(super) struct ClockMotion {
    old: Vec<char>,
    current: Vec<char>,
    updated: f64,
    project: Option<i64>,
}

pub(super) struct Readout<'a> {
    pub project: i64,
    pub seconds: i64,
    pub live: bool,
    pub state: &'a str,
    pub state_color: Color32,
    pub reduced: bool,
}

impl ClockMotion {
    pub fn show(&mut self, ui: &mut Ui, data: Readout<'_>) {
        let size = vec2(ui.available_width().max(1.0), 168.0);
        let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
        let pointer = response.hover_pos().filter(|_| !data.reduced);
        let aim = pointer.map_or(Vec2::ZERO, |p| (p - rect.center()) / (rect.size() / 2.0));
        let angles = if data.reduced {
            Vec2::ZERO
        } else {
            vec2(
                theme::approach(
                    ui.ctx(),
                    response.id.with("clock-yaw"),
                    aim.x * 4.0,
                    if pointer.is_some() { 0.16 } else { 0.38 },
                    false,
                ),
                theme::approach(
                    ui.ctx(),
                    response.id.with("clock-pitch"),
                    -aim.y * 3.5,
                    if pointer.is_some() { 0.16 } else { 0.38 },
                    false,
                ),
            )
        };
        let outer = rect.shrink(1.0);
        let glass = outer.shrink(6.0);
        let paint = ui.painter();
        let shadow = outer.translate(vec2(0.0, 4.0));
        paint.rect_filled(shadow, 12, Color32::BLACK.gamma_multiply(0.29));
        let project = |point: Pos2| {
            let pos = (point - outer.center()) / (outer.size() / 2.0);
            point
                + vec2(
                    pos.x * pos.y * angles.y * 0.75 + angles.x * 0.52,
                    pos.x * pos.y * angles.x * 0.64 - angles.y * 0.52,
                )
        };
        gradient(
            paint,
            outer,
            12.0,
            &[
                (0.0, 0x5f5d58),
                (0.16, 0x242426),
                (0.76, 0x171719),
                (1.0, 0x504c44),
            ],
            project,
        );
        outline(paint, outer, 12.0, rgb(0x77736c), project);
        gradient(
            paint,
            glass,
            8.0,
            &[(0.0, 0x282823), (0.50, 0x151517), (1.0, 0x0b0b0d)],
            project,
        );
        outline(paint, glass, 8.0, rgb(0x514f48), project);
        reflection(
            paint,
            glass
                .shrink(2.0)
                .translate(vec2(angles.x * 9.0, -angles.y * 2.0)),
            glass,
            project,
        );

        let fg = rgb(0xf3ede2);
        let secondary = rgb(0x9e998e);
        let separator = rgb(0xa59a88);
        let upper = glass.top() + 19.0;
        let lower = glass.bottom() - 16.0;
        let clip = paint.with_clip_rect(glass.shrink(4.0));
        clip.text(
            project(pos2(glass.left() + 19.0, upper)),
            Align2::LEFT_CENTER,
            "R A J O N  /  P R E C I S I O N  T I M E R",
            font(8.5),
            secondary,
        );
        let state = data.state.to_uppercase();
        let state_text = clip.layout_no_wrap(state, font(9.0), secondary);
        let state_x = glass.right() - 18.0 - state_text.size().x;
        clip.circle_filled(project(pos2(state_x - 9.0, upper)), 2.6, data.state_color);
        let state_origin = project(pos2(state_x, upper - state_text.size().y * 0.5));
        clip.galley(state_origin, state_text, secondary);

        let now = ui.input(|input| input.time);
        let target: Vec<_> = crate::timer::clock(data.seconds).chars().collect();
        if self.project != Some(data.project) || self.current.len() != target.len() {
            self.project = Some(data.project);
            self.old.clone_from(&target);
            self.current = target;
            self.updated = now - 1.0;
        } else if target != self.current {
            self.old = std::mem::replace(&mut self.current, target);
            self.updated = now;
        }
        let progress = if data.reduced {
            1.0
        } else {
            ((now - self.updated) / 0.30).clamp(0.0, 1.0) as f32
        };
        if progress < 1.0 {
            ui.ctx().request_repaint();
        }
        let rise = theme::ease(progress);
        let count = self.current.len().saturating_sub(2);
        let size = (glass.width() * 0.79 / (count as f32 * 0.58 + 1.03)).clamp(19.0, 69.0);
        let digit_width = size * 0.58;
        let colon_width = size * 0.49;
        let span = digit_width * count as f32 + colon_width * 2.0;
        let mut x = glass.center().x - span * 0.5;
        let mut group_start = x;
        let mut group = 0;
        let y = glass.center().y - 4.0;
        let draw_label = |x, group: usize| {
            let label = ["H O U R S", "M I N U T E S", "S E C O N D S"][group];
            clip.text(
                project(pos2(x, y + 37.0)),
                Align2::CENTER_CENTER,
                label,
                font(8.6),
                secondary,
            );
        };
        for (index, &digit) in self.current.iter().enumerate() {
            if digit == ':' {
                draw_label((group_start + x) * 0.5, group);
                group += 1;
                clip.text(
                    project(pos2(x + colon_width * 0.5, y - 3.0)),
                    Align2::CENTER_CENTER,
                    ":",
                    digits(size * 0.70),
                    separator,
                );
                x += colon_width;
                group_start = x;
                continue;
            }
            let point = project(pos2(x + digit_width / 2.0, y));
            if rise < 1.0 && self.old[index] != digit {
                clip.text(
                    point - vec2(0.0, 5.0 * rise),
                    Align2::CENTER_CENTER,
                    self.old[index],
                    digits(size),
                    fg.gamma_multiply(1.0 - rise),
                );
                clip.text(
                    point + vec2(0.0, 5.0 * (1.0 - rise)),
                    Align2::CENTER_CENTER,
                    digit,
                    digits(size),
                    fg.gamma_multiply(rise),
                );
            } else {
                clip.text(point, Align2::CENTER_CENTER, digit, digits(size), fg);
            }
            x += digit_width;
        }
        draw_label((group_start + x) * 0.5, group);
        clip.text(
            project(pos2(glass.left() + 19.0, lower)),
            Align2::LEFT_CENTER,
            if data.live {
                "E L A P S E D  S E S S I O N"
            } else {
                "P R O J E C T  T O T A L"
            },
            font(8.0),
            secondary,
        );
        clip.text(
            project(pos2(glass.right() - 18.0, lower)),
            Align2::RIGHT_CENTER,
            "H H  :  M M  :  S S",
            font(7.8),
            secondary,
        );
        if glass.width() >= 300.0 {
            if !data.reduced && data.state == "Running" {
                ui.ctx().request_repaint_after(Duration::from_millis(100));
            }
            for i in 0..12 {
                let x = glass.center().x + (i as f32 - 5.5) * 4.7;
                let wave = if !data.reduced && data.state == "Running" {
                    1.2 * ((now * 4.0 + i as f64).sin() as f32 + 1.0)
                } else {
                    0.0
                };
                clip.line_segment(
                    [
                        project(pos2(x, lower - 1.3 - wave)),
                        project(pos2(x, lower + 1.3 + wave)),
                    ],
                    Stroke::new(1.4_f32, separator),
                );
            }
        }
        response.on_hover_text(if data.live {
            "Elapsed session time"
        } else {
            "Saved project time"
        });
    }
}

fn gradient(
    paint: &egui::Painter,
    rect: Rect,
    radius: f32,
    stops: &[(f32, u32)],
    project: impl Fn(Pos2) -> Pos2,
) {
    const ROWS: u32 = 32;
    let mut mesh = epaint::Mesh::default();
    for row in 0..=ROWS {
        let t = row as f32 / ROWS as f32;
        let y = rect.top() + t * rect.height();
        let dy = (radius - (y - rect.top()).min(rect.bottom() - y)).max(0.0);
        let shrink = radius - (radius * radius - dy * dy).max(0.0).sqrt();
        let [(a, first), (b, last)] = stops
            .windows(2)
            .find(|w| t <= w[1].0)
            .unwrap_or(&stops[stops.len() - 2..])
        else {
            continue;
        };
        let color = theme::tint(rgb(*first), rgb(*last), (t - a) / (b - a));
        mesh.colored_vertex(project(pos2(rect.left() + shrink, y)), color);
        mesh.colored_vertex(project(pos2(rect.right() - shrink, y)), color);
        if row > 0 {
            let previous = (row - 1) * 2;
            mesh.add_triangle(previous, previous + 1, previous + 2);
            mesh.add_triangle(previous + 1, previous + 3, previous + 2);
        }
    }
    paint.add(epaint::Shape::mesh(mesh));
}

fn outline(
    paint: &egui::Painter,
    rect: Rect,
    radius: f32,
    color: Color32,
    project: impl Fn(Pos2) -> Pos2,
) {
    use std::f32::consts::{FRAC_PI_2, PI};
    let mut points = Vec::with_capacity(32);
    for (corner, start) in [
        (rect.right_top() + vec2(-radius, radius), -FRAC_PI_2),
        (rect.right_bottom() - vec2(radius, radius), 0.0),
        (rect.left_bottom() + vec2(radius, -radius), FRAC_PI_2),
        (rect.left_top() + vec2(radius, radius), PI),
    ] {
        for i in 0..=7 {
            let angle = start + FRAC_PI_2 * (i as f32 / 7.0);
            points.push(project(corner + vec2(angle.cos(), angle.sin()) * radius));
        }
    }
    paint.add(epaint::Shape::closed_line(
        points,
        Stroke::new(1.0_f32, color),
    ));
}

fn reflection(paint: &egui::Painter, rect: Rect, clip: Rect, project: impl Fn(Pos2) -> Pos2) {
    let mut mesh = epaint::Mesh::default();
    let glow = Color32::from_rgba_unmultiplied(235, 222, 194, 20);
    mesh.colored_vertex(
        project(rect.left_top() + vec2(rect.width() * 0.16, 0.0)),
        Color32::TRANSPARENT,
    );
    mesh.colored_vertex(
        project(rect.left_top() + vec2(rect.width() * 0.74, 0.0)),
        Color32::TRANSPARENT,
    );
    mesh.colored_vertex(
        project(rect.left_top() + vec2(rect.width() * 0.33, rect.height() * 0.66)),
        Color32::TRANSPARENT,
    );
    mesh.colored_vertex(
        project(rect.left_top() + vec2(rect.width() * 0.84, rect.height() * 0.30)),
        Color32::TRANSPARENT,
    );
    mesh.colored_vertex(
        project(rect.left_top() + vec2(rect.width() * 0.54, rect.height() * 0.20)),
        glow,
    );
    for (a, b) in [(0, 1), (1, 3), (3, 2), (2, 0)] {
        mesh.add_triangle(a, b, 4);
    }
    paint
        .with_clip_rect(clip.shrink(3.0))
        .add(epaint::Shape::mesh(mesh));
}

pub(super) fn checkpoints(ui: &mut Ui, seconds: f32, active: bool, colors: theme::Colors) {
    let (rect, _) = ui.allocate_exact_size(vec2(57.0, 8.0), Sense::hover());
    for i in 0..5 {
        let x = rect.left() + i as f32 * 12.0;
        let bar = Rect::from_min_size(pos2(x, rect.center().y - 1.4), vec2(8.0, 3.0));
        ui.painter().rect(
            bar,
            2,
            if active && i as f32 <= seconds {
                colors.active
            } else {
                colors.border
            },
            Stroke::NONE,
            StrokeKind::Inside,
        );
    }
}
