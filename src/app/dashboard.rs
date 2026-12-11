use eframe::egui::{
    self, pos2, vec2, Align, Align2, Context, Frame, Id, Layout, Margin, Rect, RichText,
    ScrollArea, Sense, Stroke, StrokeKind, TopBottomPanel, Ui, UiBuilder, WidgetInfo, WidgetType,
};

use super::{
    digital::{self, ClockMotion, Readout},
    icons::Icons,
    inspector::Tab,
    theme::{self, Colors, Theme},
    widgets::{self, ButtonKind as Kind, Controls, Glyph},
    Action, Dialog, TrackerApp,
};
use crate::{
    database::{Details, Palette, Project},
    recorder::Recorder,
    reports::FormatKind,
    timer::{clock, Timer},
};

pub(super) struct Wide {
    pub theme: Theme,
    pub sum: ClockMotion,
    pub tab: Tab,
    pub icons: Icons,
    pub settings: bool,
    pub settings_since: f64,
    pub settings_exit: Option<f64>,
    pub overlay_notice: Option<(String, bool)>,
    pub dialog_since: f64,
    pub dialog_exit: Option<(Dialog, f64)>,
    pub home_focus: Option<Id>,
    pub inspector: Option<bool>,
    pub less_motion_from_os: bool,
    pub selected_at: f64,
    pub tab_at: f64,
}

impl Wide {
    pub fn new(palette: Palette) -> Self {
        Self {
            theme: Theme::new(palette),
            sum: ClockMotion::default(),
            tab: Tab::Apps,
            icons: Icons::new(),
            settings: false,
            settings_since: 0.0,
            settings_exit: None,
            overlay_notice: None,
            dialog_since: 0.0,
            dialog_exit: None,
            home_focus: None,
            inspector: None,
            less_motion_from_os: crate::platform::reduce_motion(),
            selected_at: -1.0,
            tab_at: -1.0,
        }
    }
}

pub(super) fn surface(
    color: egui::Color32,
    border: egui::Color32,
    margin: Margin,
    rounding: u8,
) -> Frame {
    Frame::new()
        .fill(color)
        .stroke(Stroke::new(1.0_f32, border))
        .corner_radius(rounding)
        .inner_margin(margin)
}

pub(super) fn short(seconds: i64) -> String {
    let minutes = seconds.max(0) / 60;
    if minutes >= 60 {
        format!("{}h {:02}m", minutes / 60, minutes % 60)
    } else if minutes > 0 {
        format!("{minutes}m")
    } else {
        format!("{}s", seconds.max(0))
    }
}

fn kind(project: &Project) -> &'static str {
    if project.archived {
        "Archived"
    } else if project.completed {
        "Completed exam"
    } else if project.exam {
        "Exam"
    } else {
        "Project"
    }
}

impl TrackerApp {
    pub(super) fn open_drawer(&mut self, ctx: &Context, trigger: Id) {
        self.wide.overlay_notice = None;
        self.settings_draft = self.settings.clone();
        self.wide.settings = true;
        self.wide.settings_since = ctx.input(|i| i.time);
        self.wide.settings_exit = None;
        self.wide.home_focus = Some(trigger);
    }

    pub(super) fn open_dialog(&mut self, ctx: &Context, dialog: Dialog, trigger: Option<Id>) {
        self.wide.overlay_notice = None;
        self.dialog = Some(dialog);
        self.wide.dialog_since = ctx.input(|i| i.time);
        self.wide.dialog_exit = None;
        if trigger.is_some() {
            self.wide.home_focus = trigger;
        }
    }

    pub(super) fn restore_focus(&mut self, ctx: &Context) {
        if let Some(id) = self.wide.home_focus.take() {
            ctx.memory_mut(|memory| memory.request_focus(id));
        }
    }

    pub(super) fn reduced_motion(&self) -> bool {
        let preference = if self.wide.settings {
            self.settings_draft.reduced_motion
        } else {
            self.settings.reduced_motion
        };
        preference.unwrap_or(self.wide.less_motion_from_os)
    }

    pub(super) fn wide_dashboard(&mut self, ctx: &Context, ctl: &Controls) -> Option<Action> {
        self.wide.icons.update(ctx);
        let c = ctl.colors;
        let width = ctx.screen_rect().width();
        let inspector = self.wide.inspector.unwrap_or(width >= 1020.0);
        let locked = self.dialog.is_some() || self.wide.settings || self.closing;
        let already_busy = self.export.is_some() || self.selected.is_none();
        let mut action = None;
        TopBottomPanel::top("wide-toolbar")
            .exact_height(49.0)
            .frame(surface(c.chrome, c.border, Margin::symmetric(11, 5), 0))
            .show(ctx, |ui| {
                if locked {
                    ui.disable();
                }
                ui.horizontal_centered(|ui| {
                    let new =
                        ctl.button(ui, "New project", Some(Glyph::Plus), Kind::Secondary, true);
                    if new.clicked() {
                        self.open_dialog(ctx, Dialog::Project, Some(new.id));
                    }
                    ui.separator();
                    for (label, icon, format) in [
                        ("Excel", Glyph::Sheet, FormatKind::Excel),
                        ("PDF", Glyph::File, FormatKind::Pdf),
                    ] {
                        if ctl
                            .button(ui, label, Some(icon), Kind::Ghost, !already_busy)
                            .clicked()
                        {
                            action = Some(Action::Export(format));
                        }
                    }
                    ui.separator();
                    let compact = width < 1050.0;
                    for (label, icon, folder) in [
                        ("Reports folder", Glyph::Folder, "exports"),
                        ("Recordings", Glyph::Camera, "recordings"),
                    ] {
                        if ctl
                            .button(
                                ui,
                                if compact { "" } else { label },
                                Some(icon),
                                Kind::Ghost,
                                true,
                            )
                            .on_hover_text(label)
                            .clicked()
                        {
                            action = Some(Action::OpenFolder(folder));
                        }
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let settings =
                            ctl.button(ui, "Settings", Some(Glyph::Settings), Kind::Ghost, true);
                        if settings.clicked() {
                            self.open_drawer(ctx, settings.id);
                        }
                        let appearance =
                            ctl.button(ui, "Appearance", Some(Glyph::Sun), Kind::Ghost, true);
                        if appearance.clicked() {
                            self.open_drawer(ctx, appearance.id);
                        }
                        if !inspector
                            && ctl
                                .button(ui, "Inspector", Some(Glyph::Panel), Kind::Ghost, true)
                                .clicked()
                        {
                            self.wide.inspector = Some(true);
                        }
                    });
                });
            });
        self.status_bar(ctx, ctl, locked);
        let left = egui::SidePanel::left("wide-project-explorer")
            .resizable(true)
            .default_width(202.0)
            .width_range(165.0..=245.0)
            .frame(surface(c.sidebar, c.border, Margin::symmetric(10, 0), 0))
            .show(ctx, |ui| self.explorer(ui, ctl, locked))
            .inner;
        let right = if inspector {
            let right_width: f32 = if width < 1020.0 { 270.0 } else { 342.0 };
            let maximum = (width - 605.0).clamp(270.0, 425.0);
            egui::SidePanel::right("wide-activity-inspector")
                .resizable(true)
                .default_width(right_width.min(maximum))
                .width_range(250.0..=maximum)
                .frame(surface(c.sidebar, c.border, Margin::ZERO, 0))
                .show(ctx, |ui| self.inspector(ui, ctl, locked))
                .inner
        } else {
            None
        };
        let center = egui::CentralPanel::default()
            .frame(Frame::new().fill(c.background).inner_margin(Margin {
                left: 20,
                right: 20,
                top: 20,
                bottom: 12,
            }))
            .show(ctx, |ui| {
                let height = ui.available_height();
                ScrollArea::vertical()
                    .id_salt("wide-workspace")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        let viewport = Rect::from_min_size(
                            ui.cursor().min,
                            vec2(ui.available_width(), height),
                        );
                        ui.scope_builder(UiBuilder::new().max_rect(viewport), |ui| {
                            self.workspace(ui, ctl, locked)
                        })
                        .inner
                    })
                    .inner
            })
            .inner;
        action.or(center).or(right).or(left)
    }

    fn status_bar(&mut self, ctx: &Context, ctl: &Controls, locked: bool) {
        let c = ctl.colors;
        TopBottomPanel::bottom("wide-status")
            .exact_height(29.0)
            .frame(surface(c.chrome, c.border, Margin::symmetric(12, 0), 0))
            .show(ctx, |ui| {
                if locked {
                    ui.disable();
                }
                ui.horizontal_centered(|ui| {
                    let full = ui.available_width();
                    ui.allocate_ui_with_layout(
                        vec2(107.0, 26.0),
                        Layout::left_to_right(Align::Center),
                        |ui| {
                            let (icon, _) =
                                ui.allocate_exact_size(vec2(13.0, 14.0), Sense::hover());
                            Glyph::Database.draw(ui.painter(), icon.center(), 12.0, c.muted);
                            widgets::text(ui, "SQLite · Offline", 10.0, c.muted);
                        },
                    );
                    let notice = if let Some(capture) = &self.capture {
                        Some((
                            if capture.saving() {
                                "Saving video…"
                            } else {
                                "Recording desktop"
                            },
                            !capture.saving(),
                        ))
                    } else if self.export.is_some() {
                        Some(("Preparing report…", false))
                    } else {
                        self.notice
                            .as_ref()
                            .map(|(message, error)| (message.as_str(), *error))
                    };
                    let fallback = self.timer.as_ref().map_or("Ready", |t| match t.status() {
                        "Active" => "Session active",
                        "Idle" => "Session idle",
                        _ => "Session paused",
                    });
                    let (message, error) = notice.unwrap_or((fallback, false));
                    let message = message.to_owned();
                    let center = (full - 286.0).max(160.0);
                    ui.allocate_ui_with_layout(
                        vec2(center, 26.0),
                        Layout::left_to_right(Align::Center),
                        |ui| {
                            let dismiss = self.notice.is_some()
                                && self.capture.is_none()
                                && self.export.is_none();
                            let width = (center - if dismiss { 66.0 } else { 0.0 }).max(100.0);
                            let label = egui::Label::new(
                                RichText::new(&message)
                                    .font(theme::font(10.5))
                                    .color(if error { c.error } else { c.muted }),
                            )
                            .truncate();
                            ui.add_sized([width, 22.0], label).on_hover_text(&message);
                            if dismiss && ui.small_button("Dismiss").clicked() {
                                self.notice = None;
                            }
                        },
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        widgets::truncated(ui, &self.settings.organization, 10.5, c.muted, false);
                    });
                });
            });
    }

    fn explorer(&mut self, ui: &mut Ui, ctl: &Controls, locked: bool) -> Option<Action> {
        if locked {
            ui.disable();
        }
        let c = ctl.colors;
        let mut action = None;
        let mut showing = self.show_archived;
        TopBottomPanel::bottom("wide-explorer-footer")
            .frame(Frame::new())
            .show_inside(ui, |ui| {
                ui.add_space(8.0);
                if ctl
                    .button(
                        ui,
                        if self.show_archived {
                            "Hide archived"
                        } else {
                            "Show archived"
                        },
                        Some(Glyph::Archive),
                        Kind::Ghost,
                        true,
                    )
                    .clicked()
                {
                    showing = !showing;
                }
                let settings = ctl.button(ui, "Settings", Some(Glyph::Settings), Kind::Ghost, true);
                if settings.clicked() {
                    self.open_drawer(ui.ctx(), settings.id);
                }
                ui.add_space(13.0);
                widgets::rule(ui, c.border);
                ui.add_space(14.0);
                ui.horizontal(|ui| {
                    widgets::dot(ui, c.active, false);
                    widgets::text(ui, "Local database", 11.0, c.text);
                });
                ui.add_space(5.0);
                widgets::text(ui, "SQLite · Offline storage", 10.0, c.muted);
                ui.add_space(16.0);
            });
        if showing != self.show_archived {
            self.show_archived = showing;
            if !showing && self.project().is_some_and(|p| p.archived) {
                if let Some(next) = self.projects.iter().find(|p| !p.archived) {
                    action = Some(Action::Select(next.id));
                } else {
                    self.selected = None;
                    self.details = None;
                }
            }
        }
        ui.add_space(16.0);
        ui.horizontal(|ui| {
            widgets::caption(ui, "PROJECT EXPLORER", c.muted);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                widgets::text(
                    ui,
                    &self
                        .projects
                        .iter()
                        .filter(|p| showing || !p.archived)
                        .count()
                        .to_string(),
                    10.0,
                    c.muted,
                );
            });
        });
        ui.add_space(14.0);
        surface(c.background, c.border, Margin::symmetric(10, 0), 6).show(ui, |ui| {
            row(ui, 38.0, |ui| {
                let (icon, _) = ui.allocate_exact_size(vec2(17.0, 15.0), Sense::hover());
                Glyph::Search.draw(ui.painter(), icon.center(), 15.0, c.muted);
                ui.add(
                    egui::TextEdit::singleline(&mut self.query)
                        .frame(false)
                        .hint_text("Search projects")
                        .margin(Margin::ZERO)
                        .desired_width(f32::INFINITY),
                );
            });
        });
        ui.add_space(14.0);
        let query = self.query.trim().to_lowercase();
        ScrollArea::vertical()
            .id_salt("wide-project-list")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let projects = self.projects.iter().filter(|p| {
                    (showing || !p.archived)
                        && (p.name.to_lowercase().contains(&query)
                            || p.description.to_lowercase().contains(&query))
                });
                for p in projects {
                    let selected = self.selected == Some(p.id);
                    let running = self
                        .timer
                        .as_ref()
                        .is_some_and(|t| t.project == p.id && t.running());
                    ui.push_id(p.id, |ui| {
                        let (id, rect) = ui.allocate_space(vec2(ui.available_width(), 61.0));
                        let response = ui.interact(rect, id, Sense::click());
                        response.widget_info(|| {
                            WidgetInfo::selected(
                                WidgetType::SelectableLabel,
                                ui.is_enabled(),
                                selected,
                                &p.name,
                            )
                        });
                        let amount = theme::approach(
                            ui.ctx(),
                            id.with("project-selection"),
                            f32::from(selected),
                            0.33,
                            ctl.reduced,
                        );
                        let painter = ui.painter().with_clip_rect(rect);
                        if selected || amount > 0.005 || response.hovered() {
                            painter.rect_filled(
                                rect,
                                7,
                                if response.hovered() && !selected {
                                    c.raised
                                } else {
                                    theme::tint(c.sidebar, c.selected, amount)
                                },
                            );
                        }
                        if amount > 0.01 {
                            painter.rect_filled(
                                Rect::from_min_size(
                                    rect.left_top() + vec2(1.0, 12.0),
                                    vec2(3.0, 37.0 * amount),
                                ),
                                2,
                                c.accent.gamma_multiply(amount),
                            );
                        }
                        if response.has_focus() {
                            painter.rect_stroke(
                                rect.shrink(1.0),
                                7,
                                Stroke::new(1.0_f32, c.accent),
                                StrokeKind::Inside,
                            );
                        }
                        let icon = Rect::from_center_size(
                            pos2(rect.left() + 24.0, rect.center().y),
                            vec2(30.0, 30.0),
                        );
                        painter.rect_filled(icon, 7, c.raised);
                        (if p.exam { Glyph::Exam } else { Glyph::Folder }).draw(
                            &painter,
                            icon.center(),
                            15.0,
                            if selected { c.accent } else { c.muted },
                        );
                        ui.scope_builder(
                            UiBuilder::new().max_rect(Rect::from_min_max(
                                pos2(rect.left() + 48.0, rect.top() + 11.0),
                                pos2(rect.right() - 17.0, rect.bottom() - 4.0),
                            )),
                            |ui| {
                                widgets::truncated(ui, &p.name, 12.0, c.text, true);
                                ui.add_space(4.0);
                                widgets::truncated(
                                    ui,
                                    &format!("{} · {}", kind(p), short(p.seconds)),
                                    10.0,
                                    c.muted,
                                    false,
                                );
                            },
                        );
                        if running {
                            painter.circle_filled(
                                pos2(rect.right() - 12.0, rect.center().y),
                                3.5,
                                c.active,
                            );
                        }
                        if response.on_hover_text(&p.name).clicked() {
                            action = Some(Action::Select(p.id));
                        }
                        ui.add_space(4.0);
                    });
                }
                if self.projects.is_empty() {
                    widgets::text(ui, "No projects yet", 11.0, c.muted);
                }
            });
        action
    }

    fn workspace(&mut self, ui: &mut Ui, ctl: &Controls, locked: bool) -> Option<Action> {
        if locked {
            ui.disable();
        }
        let c = ctl.colors;
        let mut action = None;
        let Some(project) = self.project().cloned() else {
            widgets::title(ui, "Select a project", 29.0, c.text);
            ui.add_space(8.0);
            widgets::text(
                ui,
                "Select a project or create one to start tracking.",
                12.0,
                c.muted,
            );
            ui.add_space(15.0);
            let button = ctl.button(ui, "New project", Some(Glyph::Plus), Kind::Primary, true);
            if button.clicked() {
                self.open_dialog(ui.ctx(), Dialog::Project, Some(button.id));
            }
            return None;
        };
        let own = self.timer.as_ref().filter(|t| t.project == project.id);
        let own_id = own.map(|t| t.id);
        let running = own.is_some_and(Timer::running);
        let elapsed = own.map_or(project.seconds, Timer::elapsed);
        let checkpoint = own.map_or(0.0, Timer::checkpoint_progress);
        let has_timer = self.timer.is_some();
        let saved = self.details.as_ref().map_or(project.seconds, |details| {
            details
                .sessions
                .iter()
                .filter(|s| Some(s.id) != own_id)
                .map(|s| s.seconds)
                .sum()
        });
        let total = if own_id.is_some() {
            saved.saturating_add(elapsed)
        } else {
            project.seconds
        };
        let state = match own.map(Timer::status) {
            Some("Active") => "Running",
            Some("Idle") => "Idle paused",
            Some(_) => "Paused",
            None if project.archived => "Archived",
            None if project.completed => "Exam completed",
            None => "Ready",
        };
        let state_color = if running || project.completed {
            c.active
        } else {
            c.muted
        };
        let can_start = !has_timer && !project.archived && !project.completed;
        let has_history = self.details.as_ref().is_some_and(|d| {
            d.sessions
                .iter()
                .any(|s| matches!(s.status.as_str(), "Completed" | "Interrupted"))
        });
        let continuing = project.exam
            && self
                .details
                .as_ref()
                .is_some_and(|d| d.sessions.iter().any(|s| s.status == "Interrupted"));
        let total_font = theme::strong(24.0);
        let total_value = short(total);
        let total_width = ui
            .painter()
            .layout_no_wrap(total_value.clone(), total_font.clone(), c.text)
            .size()
            .x
            .max(100.0);
        row(ui, 63.0, |ui| {
            let text_width = (ui.available_width() - total_width - 57.0).max(120.0);
            ui.allocate_ui_with_layout(
                vec2(text_width, 63.0),
                Layout::top_down(Align::Min),
                |ui| {
                    ui.horizontal(|ui| {
                        let (r, _) = ui.allocate_exact_size(vec2(18.0, 16.0), Sense::hover());
                        (if project.exam {
                            Glyph::Exam
                        } else {
                            Glyph::Folder
                        })
                        .draw(ui.painter(), r.center(), 16.0, c.muted);
                        widgets::caption(
                            ui,
                            if project.archived {
                                "ARCHIVED PROJECT"
                            } else if project.exam {
                                "ONE-SESSION EXAM"
                            } else {
                                "REGULAR PROJECT"
                            },
                            c.muted,
                        );
                    });
                    ui.add_space(5.0);
                    widgets::truncated(ui, &project.name, 29.0, c.text, true);
                    if !project.description.is_empty() {
                        ui.add_space(3.0);
                        widgets::truncated(ui, &project.description, 11.0, c.muted, false);
                    }
                },
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let more = ctl
                    .button(
                        ui,
                        "",
                        Some(Glyph::More),
                        Kind::Ghost,
                        !project.archived && own_id.is_none(),
                    )
                    .on_hover_text("Project options");
                if more.clicked() {
                    self.open_dialog(ui.ctx(), Dialog::ProjectOptions, Some(more.id));
                }
                ui.vertical(|ui| {
                    ui.with_layout(Layout::top_down(Align::Max), |ui| {
                        widgets::caption(ui, "TOTAL TRACKED", c.muted);
                        ui.add_space(5.0);
                        widgets::title(ui, &total_value, 24.0, c.text);
                    });
                });
            });
        });
        if let Some(timer) = self.timer.as_ref().filter(|t| t.project != project.id) {
            let name = self
                .projects
                .iter()
                .find(|p| p.id == timer.project)
                .map_or("Project", |p| p.name.as_str());
            let other_id = timer.project;
            ui.add_space(5.0);
            surface(c.surface, c.border, Margin::symmetric(8, 0), 6).show(ui, |ui| {
                ui.horizontal(|ui| {
                    if ctl
                        .button(ui, "Show timer", Some(Glyph::Arrow), Kind::Ghost, true)
                        .clicked()
                    {
                        action = Some(Action::Select(other_id));
                    }
                    widgets::truncated(
                        ui,
                        &format!("Session in {name} · {}", clock(timer.elapsed())),
                        11.0,
                        c.muted,
                        false,
                    );
                });
            });
        }
        ui.add_space(13.0);
        let now = ui.input(|i| i.time);
        let entrance = if ctl.reduced {
            1.0
        } else {
            theme::ease(((now - self.wide.selected_at) / 0.35) as f32)
        };
        if entrance < 1.0 {
            ui.ctx().request_repaint();
        }
        ui.scope(|ui| {
            ui.set_opacity(0.12 + 0.88 * entrance);
            let inset = (12.0 * (1.0 - entrance)).round() as i8;
            surface(
                c.surface,
                c.border,
                Margin {
                    left: 15 + inset,
                    right: 15 - inset,
                    top: 13,
                    bottom: 11,
                },
                10,
            )
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                row(ui, 22.0, |ui| {
                    let (r, _) = ui.allocate_exact_size(vec2(19.0, 20.0), Sense::hover());
                    Glyph::Clock.draw(ui.painter(), r.center(), 17.0, c.accent);
                    widgets::title(ui, "Session timer", 14.0, c.text);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        widgets::text(ui, state, 11.0, state_color);
                        widgets::dot(ui, state_color, running && !ctl.reduced);
                    });
                });
                ui.add_space(12.0);
                self.wide.sum.show(
                    ui,
                    Readout {
                        project: project.id,
                        seconds: elapsed,
                        live: own_id.is_some(),
                        state,
                        state_color,
                        reduced: ctl.reduced,
                    },
                );
                ui.add_space(16.0);
                row(ui, 36.0, |ui| {
                    if own_id.is_some() {
                        if ctl
                            .button(
                                ui,
                                if running { "Pause" } else { "Resume" },
                                Some(if running { Glyph::Pause } else { Glyph::Play }),
                                Kind::Primary,
                                true,
                            )
                            .clicked()
                        {
                            action = Some(if running {
                                Action::Pause
                            } else {
                                Action::Resume
                            });
                        }
                        let end = ctl.button(
                            ui,
                            if project.exam {
                                "Finish exam"
                            } else {
                                "End session"
                            },
                            Some(Glyph::Stop),
                            Kind::Secondary,
                            true,
                        );
                        if end.clicked() {
                            self.note.clear();
                            self.open_dialog(ui.ctx(), Dialog::Stop, Some(end.id));
                        }
                    } else {
                        let start = ctl.button(
                            ui,
                            if continuing {
                                "Continue exam"
                            } else {
                                "Start session"
                            },
                            Some(Glyph::Play),
                            Kind::Primary,
                            can_start,
                        );
                        if start.clicked() {
                            self.custom_start.clear();
                            self.open_dialog(ui.ctx(), Dialog::Start, Some(start.id));
                        }
                        if project.exam && !project.completed && !project.archived && has_history {
                            let exam = ctl.button(
                                ui,
                                "Finish exam",
                                Some(Glyph::Check),
                                Kind::Secondary,
                                true,
                            );
                            if exam.clicked() {
                                self.open_dialog(ui.ctx(), Dialog::Exam, Some(exam.id));
                            }
                        }
                    }
                    let saving = self.capture.as_ref().is_some_and(Recorder::saving);
                    let recording = self.capture.is_some() && !saving;
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let label = if saving {
                            "Saving video…"
                        } else if recording {
                            "Stop recording"
                        } else {
                            "Record screen"
                        };
                        let record = ctl.button(
                            ui,
                            label,
                            Some(Glyph::Record),
                            Kind::Recording(recording),
                            cfg!(windows) && (recording || running) && !saving,
                        );
                        if record.clicked() {
                            if recording {
                                action = Some(Action::StopRecording);
                            } else {
                                self.open_dialog(ui.ctx(), Dialog::Recording, Some(record.id));
                            }
                        }
                    });
                });
                ui.add_space(12.0);
                widgets::rule(ui, c.border);
                ui.add_space(8.0);
                row(ui, 19.0, |ui| {
                    let (r, _) = ui.allocate_exact_size(vec2(14.0, 18.0), Sense::hover());
                    Glyph::Shield.draw(ui.painter(), r.center(), 12.0, c.muted);
                    widgets::text(
                        ui,
                        if running {
                            "Auto-save every 5 seconds"
                        } else if state == "Idle paused" {
                            "Automatically paused"
                        } else {
                            "Local session storage"
                        },
                        10.0,
                        c.muted,
                    );
                    if ui.available_width() > 145.0 {
                        ui.add_space((ui.available_width() - 241.0).max(0.0) * 0.5);
                        digital::checkpoints(ui, checkpoint, running, c);
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        widgets::text(
                            ui,
                            if self.settings.record_activity {
                                "Activity on"
                            } else {
                                "Activity off"
                            },
                            10.0,
                            c.muted,
                        );
                        let (r, _) = ui.allocate_exact_size(vec2(14.0, 15.0), Sense::hover());
                        Glyph::Chart.draw(ui.painter(), r.center(), 12.0, c.muted);
                    });
                });
            });
            ui.add_space(15.0);
            if let Some(details) = &self.details {
                history(ui, c, &project, details, own_id, elapsed, saved);
            }
        });
        action
    }
}

pub(super) fn row(ui: &mut Ui, height: f32, content: impl FnOnce(&mut Ui)) {
    ui.allocate_ui_with_layout(
        vec2(ui.available_width(), height),
        Layout::left_to_right(Align::Center),
        content,
    );
}

fn history(
    ui: &mut Ui,
    c: Colors,
    project: &Project,
    details: &Details,
    active: Option<i64>,
    elapsed: i64,
    saved: i64,
) {
    let width = ui.available_width();
    let heading_height = 44.0;
    let columns_height = 35.0;
    let footer_height = 33.0;
    let row_height = 40.0;
    let minimum_height = heading_height + columns_height + footer_height + row_height + 2.0;
    let height = ui.available_height().max(minimum_height);
    let (rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    ui.painter().rect(
        rect,
        9,
        c.surface,
        Stroke::new(1.0_f32, c.border),
        StrokeKind::Inside,
    );
    let inner = rect.shrink(1.0);
    let head = Rect::from_min_size(inner.min, vec2(inner.width(), heading_height));
    let columns = Rect::from_min_size(head.left_bottom(), vec2(inner.width(), columns_height));
    let footer = Rect::from_min_max(
        pos2(inner.left(), inner.bottom() - footer_height),
        inner.max,
    );
    let body = Rect::from_min_max(columns.left_bottom(), footer.right_top());
    let p = ui.painter();
    p.text(
        head.left_center() + vec2(13.0, 0.0),
        Align2::LEFT_CENTER,
        "Session history",
        theme::strong(14.0),
        c.text,
    );
    p.text(
        head.right_center() - vec2(13.0, 0.0),
        Align2::RIGHT_CENTER,
        format!("{} sessions", details.sessions.len()),
        theme::font(11.0),
        c.muted,
    );
    p.rect_filled(columns, 0, c.raised);
    for y in [columns.top(), columns.bottom(), footer.top()] {
        p.hline(inner.x_range(), y, Stroke::new(1.0_f32, c.border));
    }
    let fractions = [0.0, 0.29, 0.47, 0.71];
    for (label, part) in ["DATE", "START", "DURATION", "STATUS"]
        .into_iter()
        .zip(fractions)
    {
        p.text(
            pos2(
                columns.left() + 12.0 + (columns.width() - 24.0) * part,
                columns.center().y,
            ),
            Align2::LEFT_CENTER,
            label,
            theme::strong(10.0),
            c.muted,
        );
    }
    p.text(
        footer.left_center() + vec2(12.0, 0.0),
        Align2::LEFT_CENTER,
        format!(
            "{} saved records",
            details.sessions.len()
                - usize::from(
                    active.is_some() && details.sessions.iter().any(|s| Some(s.id) == active)
                )
        ),
        theme::font(10.0),
        c.muted,
    );
    p.text(
        footer.right_center() - vec2(12.0, 0.0),
        Align2::RIGHT_CENTER,
        format!("Saved time: {}", clock(saved)),
        theme::font(10.0),
        c.muted,
    );
    ui.scope_builder(
        UiBuilder::new()
            .max_rect(body)
            .layout(Layout::top_down(Align::Min)),
        |ui| {
            ui.set_clip_rect(body.intersect(ui.clip_rect()));
            ScrollArea::vertical()
                .id_salt(("wide-history", project.id))
                .max_height(body.height())
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    if details.sessions.is_empty() {
                        ui.add_space(10.0);
                        ui.label(RichText::new("No recorded sessions yet.").color(c.muted));
                    }
                    for session in &details.sessions {
                        let seconds = if Some(session.id) == active {
                            elapsed
                        } else {
                            session.seconds
                        };
                        let date = time_display(&session.start, "%d %b %Y");
                        let time = time_display(&session.start, "%H:%M");
                        let (row, _) =
                            ui.allocate_exact_size(vec2(body.width(), row_height), Sense::hover());
                        let text = [date, time, clock(seconds), session.status.clone()];
                        let text_colors = [
                            c.text,
                            c.muted,
                            c.text,
                            match session.status.as_str() {
                                "Active" | "Completed" => c.active,
                                "Interrupted" => c.accent,
                                _ => c.muted,
                            },
                        ];
                        for i in 0..4 {
                            let x = row.left() + 12.0 + (row.width() - 24.0) * fractions[i];
                            let right = if i == 3 {
                                row.right() - 7.0
                            } else {
                                row.left() + 8.0 + (row.width() - 24.0) * fractions[i + 1]
                            };
                            ui.scope_builder(
                                UiBuilder::new().max_rect(Rect::from_min_max(
                                    pos2(x, row.top() + 12.0),
                                    pos2(right, row.bottom()),
                                )),
                                |ui| {
                                    widgets::truncated(ui, &text[i], 11.5, text_colors[i], i == 2);
                                },
                            );
                        }
                        if !session.note.is_empty() {
                            ui.add_space(2.0);
                            ui.horizontal(|ui| {
                                ui.add_space(12.0);
                                ui.label(
                                    RichText::new(&session.note)
                                        .font(theme::font(11.0))
                                        .color(c.muted),
                                );
                            });
                            ui.add_space(7.0);
                        }
                        widgets::rule(ui, c.border);
                    }
                });
        },
    );
}

fn time_display(value: &str, format: &str) -> String {
    chrono::NaiveDateTime::parse_from_str(value, "%Y-%m-%dT%H:%M:%S%.f")
        .map(|dt| dt.format(format).to_string())
        .unwrap_or_else(|_| value.to_owned())
}
