use eframe::egui::{
    self, pos2, vec2, Align, Align2, Area, Color32, Context, Frame, Id, Layout, Margin, Modal,
    Order, Rect, RichText, ScrollArea, Sense, Stroke, StrokeKind, TopBottomPanel, Ui, WidgetInfo,
    WidgetType,
};

use crate::{database::Palette, timer::clock};

use super::{
    dashboard::surface,
    theme::{self, Colors},
    widgets::{self, ButtonKind as Kind, Controls, Glyph},
    Action, Dialog, TrackerApp,
};

impl TrackerApp {
    pub(super) fn close_drawer(&mut self, ctx: &Context, reduced: bool) {
        self.wide.settings = false;
        self.wide.settings_exit = (!reduced).then(|| ctx.input(|i| i.time));
        if reduced {
            self.restore_focus(ctx);
        }
        ctx.request_repaint();
    }

    pub(super) fn close_dialog(&mut self, ctx: &Context, reduced: bool) {
        if let Some(dialog) = self.dialog.take() {
            self.wide.dialog_exit = (!reduced).then(|| (dialog, ctx.input(|i| i.time)));
        }
        if reduced {
            self.restore_focus(ctx);
        }
        ctx.request_repaint();
    }

    pub(super) fn settings_drawer(&mut self, ctx: &Context, ctl: &Controls) -> Option<Action> {
        let now = ctx.input(|i| i.time);
        let open = self.wide.settings;
        let progress = if open {
            if ctl.reduced {
                1.0
            } else {
                theme::ease(((now - self.wide.settings_since) / 0.42) as f32)
            }
        } else {
            let exit = self.wide.settings_exit?;
            let t = ((now - exit) / 0.25) as f32;
            if ctl.reduced || t >= 1.0 {
                self.wide.settings_exit = None;
                self.restore_focus(ctx);
                return None;
            }
            1.0 - theme::ease(t)
        };
        if progress < 1.0 {
            ctx.request_repaint();
        }
        let viewport = ctx.screen_rect();
        let width = 380.0_f32.min(viewport.width());
        let height = (viewport.height() - 28.0).max(300.0);
        let left = viewport.right() - width * progress;
        let c = ctl.colors;
        let mut action = None;
        let mut cancelled = false;
        let reply = Modal::new(Id::new("wide-prefs"))
            .area(
                Area::new(Id::new("wide-prefs"))
                    .order(Order::Foreground)
                    .fixed_pos(pos2(left, viewport.top()))
                    .constrain(false),
            )
            .frame(surface(c.surface, c.border, Margin::ZERO, 0))
            .backdrop_color(Color32::from_black_alpha((145.0 * progress) as u8))
            .show(ctx, |ui| {
                if !open {
                    ui.disable();
                }
                ui.set_width(width - 2.0);
                ui.set_height(height - 2.0);
                ui.set_opacity(0.38 + 0.62 * progress);
                TopBottomPanel::bottom("wide-prefs-buttons")
                    .exact_height(70.0)
                    .frame(surface(c.chrome, c.border, Margin::symmetric(18, 0), 0))
                    .show_inside(ui, |ui| {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ctl
                                .button(
                                    ui,
                                    "Save settings",
                                    Some(Glyph::Check),
                                    Kind::Primary,
                                    true,
                                )
                                .clicked()
                            {
                                action = Some(Action::SaveSettings);
                            }
                            if ctl
                                .button(ui, "Cancel", None, Kind::Secondary, true)
                                .clicked()
                            {
                                cancelled = true;
                            }
                        });
                    });
                TopBottomPanel::top("wide-prefs-head")
                    .exact_height(117.0)
                    .frame(surface(c.surface, c.border, Margin::symmetric(20, 0), 0))
                    .show_inside(ui, |ui| {
                        ui.horizontal_centered(|ui| {
                            ui.vertical(|ui| {
                                ui.add_space(21.0);
                                widgets::caption(ui, "PREFERENCES", c.muted);
                                ui.add_space(9.0);
                                widgets::title(ui, "Settings", 25.0, c.text);
                                ui.add_space(4.0);
                                widgets::text(ui, "Rajon Tracker for Windows", 11.0, c.muted);
                            });
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if ctl
                                    .button(ui, "", Some(Glyph::Close), Kind::Ghost, true)
                                    .on_hover_text("Close settings")
                                    .clicked()
                                {
                                    cancelled = true;
                                }
                            });
                        });
                    });
                ScrollArea::vertical()
                    .id_salt("wide-prefs-scroll")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        Frame::new()
                            .inner_margin(Margin::symmetric(20, 22))
                            .show(ui, |ui| {
                                ui.set_min_width(ui.available_width());
                                widgets::caption(ui, "APPEARANCE", c.muted);
                                ui.add_space(14.0);
                                swatches(ui, ctl, &mut self.settings_draft.palette);
                                ui.add_space(21.0);
                                widgets::caption(ui, "PROFILE", c.muted);
                                ui.add_space(14.0);
                                input(ui, c, "Display name", &mut self.settings_draft.name, "");
                                ui.add_space(12.0);
                                input(
                                    ui,
                                    c,
                                    "University or organization",
                                    &mut self.settings_draft.organization,
                                    "Independent",
                                );
                                ui.add_space(22.0);
                                widgets::caption(ui, "TRACKING", c.muted);
                                ui.add_space(12.0);
                                let label = ui.label(
                                    RichText::new("Idle timeout (minutes)")
                                        .font(theme::strong(12.0))
                                        .color(c.text),
                                );
                                ui.add_space(6.0);
                                ui.add_sized(
                                    [ui.available_width(), 36.0],
                                    egui::DragValue::new(&mut self.settings_draft.idle_minutes)
                                        .range(1..=120)
                                        .speed(0.5),
                                )
                                .labelled_by(label.id);
                                ui.add_space(10.0);
                                setting_switch(
                                    ui,
                                    ctl,
                                    "Foreground activity",
                                    "Save app names and window titles",
                                    &mut self.settings_draft.record_activity,
                                );
                                let mut reduce = self
                                    .settings_draft
                                    .reduced_motion
                                    .unwrap_or(self.wide.less_motion_from_os);
                                if setting_switch(
                                    ui,
                                    ctl,
                                    "Reduced motion",
                                    "Use still transitions and clock digits",
                                    &mut reduce,
                                ) {
                                    self.settings_draft.reduced_motion = Some(reduce);
                                }
                                ui.add_space(21.0);
                                widgets::caption(ui, "LOCAL STORAGE", c.muted);
                                ui.add_space(10.0);
                                ui.horizontal(|ui| {
                                    widgets::text(ui, "Database backup", 12.0, c.text);
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        if ctl
                                            .button(
                                                ui,
                                                "Back up",
                                                Some(Glyph::Database),
                                                Kind::Secondary,
                                                true,
                                            )
                                            .clicked()
                                        {
                                            action = Some(Action::Backup);
                                        }
                                    });
                                });
                                ui.add_space(10.0);
                                ui.horizontal(|ui| {
                                    widgets::text(ui, "Application data folder", 12.0, c.text);
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        if ctl
                                            .button(
                                                ui,
                                                "Open",
                                                Some(Glyph::Folder),
                                                Kind::Secondary,
                                                true,
                                            )
                                            .clicked()
                                        {
                                            action = Some(Action::Reveal(self.directory.clone()));
                                        }
                                    });
                                });
                                if let Some((message, error)) = &self.wide.overlay_notice {
                                    ui.add_space(10.0);
                                    ui.label(
                                        RichText::new(message)
                                            .font(theme::font(11.0))
                                            .color(if *error { c.error } else { c.muted }),
                                    );
                                }
                            });
                    });
            });
        if open && (cancelled || reply.should_close()) {
            self.close_drawer(ctx, ctl.reduced);
            return None;
        }
        action
    }

    pub(super) fn dialogs(&mut self, ctx: &Context, ctl: &Controls) -> Option<Action> {
        let now = ctx.input(|i| i.time);
        let open = self.dialog.is_some();
        let (dialog, progress) = if let Some(dialog) = self.dialog {
            (
                dialog,
                if ctl.reduced {
                    1.0
                } else {
                    theme::ease(((now - self.wide.dialog_since) / 0.35) as f32)
                },
            )
        } else if let Some((dialog, at)) = self.wide.dialog_exit {
            let t = ((now - at) / 0.20) as f32;
            if ctl.reduced || t >= 1.0 {
                self.wide.dialog_exit = None;
                self.restore_focus(ctx);
                return None;
            }
            (dialog, 1.0 - theme::ease(t))
        } else {
            return None;
        };
        if progress < 1.0 {
            ctx.request_repaint();
        }
        let c = ctl.colors;
        let (title, confirm, mut action) = match dialog {
            Dialog::Project => ("New project", "Create project", Some(Action::AddProject)),
            Dialog::Start => (
                if self.project().is_some_and(|p| p.exam) {
                    "Start exam session"
                } else {
                    "Start session"
                },
                "Start timer",
                Some(Action::Start),
            ),
            Dialog::Stop => (
                if self.project().is_some_and(|p| p.exam) {
                    "Finish exam"
                } else {
                    "End session"
                },
                "Save session",
                Some(Action::Stop),
            ),
            Dialog::Exam => ("Finish exam", "Finish exam", Some(Action::Exam)),
            Dialog::Archive => ("Archive project", "Archive", Some(Action::Archive)),
            Dialog::Recording => (
                "Record your desktop",
                "Start recording",
                Some(Action::Record),
            ),
            Dialog::Close => ("Save and close", "Save and close", Some(Action::Close)),
            Dialog::LinkFile => ("Link local file", "Link file", Some(Action::AddFile)),
            Dialog::ProjectOptions => ("Project options", "Close", None),
        };
        let mut triggered = None;
        let mut cancelled = false;
        let mut archive = None;
        let response = Modal::new(Id::new("wide-dialog"))
            .area(
                Area::new(Id::new("wide-dialog"))
                    .order(Order::Foreground)
                    .anchor(Align2::CENTER_CENTER, vec2(0.0, 14.0 * (1.0 - progress))),
            )
            .frame(surface(c.surface, c.border, Margin::same(16), 12))
            .backdrop_color(Color32::from_black_alpha((140.0 * progress) as u8))
            .show(ctx, |ui| {
                if !open {
                    ui.disable();
                }
                ui.set_opacity(0.15 + 0.85 * progress);
                ui.set_width(
                    (390.0 * (0.95 + 0.05 * progress)).min(ctx.screen_rect().width() - 64.0),
                );
                ui.horizontal(|ui| {
                    widgets::title(ui, title, 19.0, c.text);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ctl
                            .button(ui, "", Some(Glyph::Close), Kind::Ghost, true)
                            .on_hover_text("Close dialog")
                            .clicked()
                        {
                            cancelled = true;
                        }
                    });
                });
                ui.add_space(3.0);
                widgets::rule(ui, c.border);
                ui.add_space(13.0);
                let mut multiline_focused = false;
                match dialog {
                    Dialog::Project => {
                        input(
                            ui,
                            c,
                            "Project name",
                            &mut self.project_name,
                            "Enter a project name",
                        );
                        ui.add_space(10.0);
                        let label =
                            ui.label(RichText::new("Description").font(theme::strong(12.0)));
                        ui.add_space(4.0);
                        multiline_focused = ui
                            .add(
                                egui::TextEdit::multiline(&mut self.description)
                                    .desired_rows(3)
                                    .desired_width(f32::INFINITY),
                            )
                            .labelled_by(label.id)
                            .has_focus();
                        ui.add_space(11.0);
                        widgets::text(ui, "Type", 12.0, c.text);
                        ui.add_space(4.0);
                        egui::ComboBox::from_id_salt("wide-project-type")
                            .width(ui.available_width())
                            .selected_text(if self.exam {
                                "One-session exam"
                            } else {
                                "Regular project"
                            })
                            .show_ui(ui, |ui| {
                                ui.selectable_value(&mut self.exam, false, "Regular project");
                                ui.selectable_value(&mut self.exam, true, "One-session exam");
                            });
                    }
                    Dialog::Start => {
                        input(
                            ui,
                            c,
                            "Earlier start time (optional)",
                            &mut self.custom_start,
                            "YYYY-MM-DD HH:MM",
                        );
                        ui.add_space(8.0);
                        widgets::text(ui, "Leave blank to start now.", 11.0, c.muted);
                    }
                    Dialog::Stop | Dialog::Close => {
                        widgets::title(
                            ui,
                            &clock(self.timer.as_ref().map_or(0, |timer| timer.elapsed())),
                            32.0,
                            c.text,
                        );
                        ui.add_space(8.0);
                        if matches!(dialog, Dialog::Stop) && self.project().is_some_and(|p| p.exam)
                        {
                            widgets::text(
                                ui,
                                "Finishing the exam closes it to further sessions.",
                                11.0,
                                c.muted,
                            );
                            ui.add_space(9.0);
                        }
                        let label =
                            ui.label(RichText::new("Session note").font(theme::strong(12.0)));
                        ui.add_space(4.0);
                        multiline_focused = ui
                            .add(
                                egui::TextEdit::multiline(&mut self.note)
                                    .hint_text("Optional")
                                    .desired_rows(3)
                                    .desired_width(f32::INFINITY),
                            )
                            .labelled_by(label.id)
                            .has_focus();
                    }
                    Dialog::Exam => {
                        widgets::text(ui, "Close this exam to further sessions.", 12.0, c.text);
                    }
                    Dialog::Archive => {
                        widgets::text(
                            ui,
                            "Hide this project while retaining session history and reports.",
                            12.0,
                            c.text,
                        );
                    }
                    Dialog::Recording => {
                        widgets::text(
                            ui,
                            "Capture all visible displays to a local MP4 without audio.",
                            12.0,
                            c.text,
                        );
                    }
                    Dialog::LinkFile => {
                        input(
                            ui,
                            c,
                            "Full Windows file path",
                            &mut self.attachment,
                            r"C:\Files\Document.pdf",
                        );
                    }
                    Dialog::ProjectOptions => {
                        if let Some(project) = self.project() {
                            widgets::truncated(ui, &project.name, 13.0, c.muted, true);
                        }
                        ui.add_space(9.0);
                        let button = ctl.button(
                            ui,
                            "Archive project",
                            Some(Glyph::Archive),
                            Kind::Secondary,
                            true,
                        );
                        if button.clicked() {
                            archive = Some(button.id);
                        }
                    }
                }
                if let Some((message, true)) = &self.wide.overlay_notice {
                    ui.add_space(9.0);
                    ui.label(RichText::new(message).color(c.error));
                }
                ui.add_space(16.0);
                widgets::rule(ui, c.border);
                ui.add_space(11.0);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let accept = ctl.button(ui, confirm, None, Kind::Primary, true);
                    if accept.clicked()
                        || (open
                            && !multiline_focused
                            && ui.input_mut(|i| {
                                i.consume_key(egui::Modifiers::NONE, egui::Key::Enter)
                            }))
                    {
                        triggered = action.take();
                        if triggered.is_none() {
                            cancelled = true;
                        }
                    }
                    if action.is_some()
                        && ctl
                            .button(ui, "Cancel", None, Kind::Secondary, true)
                            .clicked()
                    {
                        cancelled = true;
                    }
                });
            });
        if open {
            if archive.is_some() {
                self.open_dialog(ctx, Dialog::Archive, None);
                return None;
            }
            if cancelled || response.should_close() {
                self.close_dialog(ctx, ctl.reduced);
                return None;
            }
        }
        triggered
    }
}

fn input(ui: &mut Ui, c: Colors, label: &str, value: &mut String, hint: &str) {
    let caption = ui.label(RichText::new(label).font(theme::strong(12.0)).color(c.text));
    ui.add_space(7.0);
    ui.add_sized(
        [ui.available_width(), 38.0],
        egui::TextEdit::singleline(value)
            .hint_text(hint)
            .margin(Margin::symmetric(10, 5)),
    )
    .labelled_by(caption.id);
}

fn swatches(ui: &mut Ui, ctl: &Controls, selection: &mut Palette) {
    let c = ctl.colors;
    let width = (ui.available_width() - 16.0) / 3.0;
    ui.horizontal(|ui| {
        for palette in Palette::ALL {
            let (id, rect) = ui.allocate_space(vec2(width, 82.0));
            let response = ui.interact(rect, id, Sense::click());
            let selected = *selection == palette;
            response.widget_info(|| {
                WidgetInfo::selected(
                    WidgetType::SelectableLabel,
                    ui.is_enabled(),
                    selected,
                    palette.name(),
                )
            });
            let preview = Colors::for_palette(palette);
            let p = ui.painter();
            p.rect(
                rect,
                8,
                c.raised,
                Stroke::new(
                    if selected { 2.0_f32 } else { 1.0_f32 },
                    if selected || response.has_focus() {
                        c.accent
                    } else {
                        c.border
                    },
                ),
                StrokeKind::Inside,
            );
            let art = Rect::from_min_size(rect.min + vec2(8.0, 9.0), vec2(width - 16.0, 42.0));
            p.rect_filled(art, 4, preview.chrome);
            let sidebar =
                Rect::from_min_size(art.min + vec2(5.0, 5.0), vec2(art.width() * 0.22, 32.0));
            p.rect_filled(sidebar, 2, preview.surface);
            let content = Rect::from_min_max(
                pos2(sidebar.right() + 5.0, sidebar.top()),
                art.max - vec2(5.0, 5.0),
            );
            p.rect_filled(content, 2, preview.surface);
            for (i, color) in [preview.accent, preview.border, preview.muted]
                .into_iter()
                .enumerate()
            {
                let line = Rect::from_min_size(
                    content.min + vec2(5.0, 6.0 + i as f32 * 7.0),
                    vec2(
                        (content.width() - 10.0) * if i == 2 { 0.75 } else { 1.0 },
                        3.0,
                    ),
                );
                p.rect_filled(line, 0, color);
            }
            p.text(
                pos2(rect.center().x, rect.bottom() - 15.0),
                Align2::CENTER_CENTER,
                palette.name(),
                theme::font(11.0),
                c.text,
            );
            if response.clicked() {
                *selection = palette;
            }
        }
    });
}

fn setting_switch(
    ui: &mut Ui,
    ctl: &Controls,
    heading: &str,
    detail: &str,
    value: &mut bool,
) -> bool {
    let c = ctl.colors;
    widgets::rule(ui, c.border);
    let (id, rect) = ui.allocate_space(vec2(ui.available_width(), 60.0));
    let mut response = ui.interact(rect, id, Sense::click());
    if response.clicked() {
        *value = !*value;
        response.mark_changed();
    }
    response.widget_info(|| {
        WidgetInfo::selected(WidgetType::Checkbox, ui.is_enabled(), *value, heading)
    });
    let p = ui.painter();
    p.text(
        rect.left_top() + vec2(0.0, 13.0),
        Align2::LEFT_TOP,
        heading,
        theme::strong(12.0),
        c.text,
    );
    p.text(
        rect.left_top() + vec2(0.0, 32.0),
        Align2::LEFT_TOP,
        detail,
        theme::font(10.5),
        c.muted,
    );
    let track = Rect::from_center_size(rect.right_center() - vec2(20.0, 0.0), vec2(40.0, 22.0));
    let progress = theme::approach(
        ui.ctx(),
        id.with("switch"),
        f32::from(*value),
        0.30,
        ctl.reduced,
    );
    p.rect(
        track,
        11,
        theme::tint(c.raised, c.accent, progress),
        Stroke::new(
            1.0_f32,
            if response.has_focus() {
                c.accent
            } else {
                c.border
            },
        ),
        StrokeKind::Inside,
    );
    p.circle_filled(
        pos2(
            egui::lerp(track.left() + 11.0..=track.right() - 11.0, progress),
            track.center().y,
        ),
        7.0,
        theme::tint(c.muted, c.surface, progress),
    );
    response.changed()
}
