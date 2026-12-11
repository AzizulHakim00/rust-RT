use std::{collections::BTreeMap, path::PathBuf};

use eframe::egui::{
    self, pos2, vec2, Align, Align2, Frame, Layout, Margin, Rect, RichText, ScrollArea, Sense,
    Stroke, StrokeKind, TopBottomPanel, Ui, UiBuilder,
};

use crate::{
    database::Activity,
    timer::{clock, Timer},
};

use super::{
    dashboard::{row, surface},
    icons,
    theme::{self, Colors},
    widgets::{self, ButtonKind as Kind, Controls, Glyph},
    Action, Dialog, TrackerApp,
};

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum Tab {
    Apps,
    Windows,
    Files,
}

impl Tab {
    const ALL: [Self; 3] = [Self::Apps, Self::Windows, Self::Files];
    fn label(self) -> &'static str {
        match self {
            Self::Apps => "Apps",
            Self::Windows => "Windows",
            Self::Files => "Files",
        }
    }
    fn glyph(self) -> Glyph {
        match self {
            Self::Apps => Glyph::Chart,
            Self::Windows => Glyph::Window,
            Self::Files => Glyph::Link,
        }
    }
    fn index(self) -> usize {
        match self {
            Self::Apps => 0,
            Self::Windows => 1,
            Self::Files => 2,
        }
    }
}

fn totals(activity: &[Activity]) -> (i64, Vec<(&str, i64)>) {
    let mut by_app = BTreeMap::<&str, i64>::new();
    for entry in activity {
        if entry.seconds > 0 {
            let seconds = by_app.entry(&entry.window.app).or_default();
            *seconds = seconds.saturating_add(entry.seconds);
        }
    }
    let mut groups: Vec<_> = by_app.into_iter().collect();
    groups.sort_by(|left, right| right.1.cmp(&left.1).then(left.0.cmp(right.0)));
    let total = groups
        .iter()
        .fold(0i64, |sum, (_, seconds)| sum.saturating_add(*seconds));
    (total, groups)
}

fn ai_related(app: &str, title: &str) -> bool {
    let app = app.to_lowercase();
    let title = title.to_lowercase();
    ["chatgpt", "claude", "gemini", "perplexity", "comet"]
        .iter()
        .any(|word| app.contains(word) || title.contains(word))
}

impl TrackerApp {
    pub(super) fn inspector(
        &mut self,
        ui: &mut Ui,
        ctl: &Controls,
        locked: bool,
    ) -> Option<Action> {
        if locked {
            ui.disable();
        }
        let c = ctl.colors;
        let mut action = None;
        let mut settings = None;
        let mut file_dialog = None;
        TopBottomPanel::bottom("wide-inspector-footer")
            .exact_height(39.0)
            .frame(surface(c.sidebar, c.border, Margin::symmetric(14, 0), 0))
            .show_inside(ui, |ui| {
                ui.horizontal_centered(|ui| {
                    widgets::text(
                        ui,
                        if self.settings.record_activity {
                            "Tracking enabled"
                        } else {
                            "Tracking disabled"
                        },
                        10.0,
                        c.muted,
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let response = ctl.button(ui, "Activity settings", None, Kind::Ghost, true);
                        if response.clicked() {
                            settings = Some(response.id);
                        }
                    });
                });
            });
        ui.add_space(18.0);
        ui.horizontal(|ui| {
            ui.add_space(15.0);
            ui.vertical(|ui| {
                widgets::caption(ui, "ACTIVITY INSPECTOR", c.muted);
                ui.add_space(8.0);
                widgets::title(ui, "Application tracking", 18.0, c.text);
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add_space(7.0);
                let hide = ctl
                    .button(ui, "", Some(Glyph::Panel), Kind::Ghost, true)
                    .on_hover_text("Hide activity inspector");
                if hide.clicked() {
                    self.wide.inspector = Some(false);
                }
            });
        });
        ui.add_space(20.0);
        widgets::rule(ui, c.border);
        Frame::new()
            .inner_margin(Margin::symmetric(14, 0))
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.add_space(14.0);
                let active = self
                    .timer
                    .as_ref()
                    .filter(|t| Some(t.project) == self.selected && t.running());
                let current = active
                    .and_then(Timer::foreground)
                    .filter(|_| self.settings.record_activity)
                    .cloned();
                surface(c.surface, c.border, Margin::symmetric(12, 10), 8).show(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    ui.set_min_height(60.0);
                    widgets::caption(ui, "FOREGROUND APP", c.muted);
                    ui.add_space(7.0);
                    ui.horizontal(|ui| {
                        let (r, _) = ui.allocate_exact_size(vec2(33.0, 33.0), Sense::hover());
                        if let Some(win) = &current {
                            self.wide.icons.paint(ui, r, &win.app, c);
                        } else {
                            ui.painter().rect_filled(r, 7, c.raised);
                            Glyph::Chart.draw(ui.painter(), r.center(), 17.0, c.muted);
                        }
                        ui.vertical(|ui| {
                            if let Some(win) = &current {
                                widgets::truncated(ui, icons::name(&win.app), 12.0, c.text, true);
                                ui.add_space(4.0);
                                widgets::truncated(ui, &win.title, 10.5, c.muted, false);
                            } else {
                                let (heading, description) = if !self.settings.record_activity {
                                    ("Activity tracking off", "Enable in Settings")
                                } else if active.is_some() {
                                    (
                                        "No active foreground app",
                                        "Waiting for a foreground window",
                                    )
                                } else {
                                    ("No active foreground app", "Select the running session")
                                };
                                widgets::truncated(ui, heading, 12.0, c.text, true);
                                ui.add_space(4.0);
                                widgets::truncated(ui, description, 10.5, c.muted, false);
                            }
                        });
                    });
                });
                ui.add_space(14.0);
                let (tabs, _) =
                    ui.allocate_exact_size(vec2(ui.available_width(), 37.0), Sense::hover());
                let tab_width = tabs.width() / 3.0;
                for tab in Tab::ALL {
                    let selected = tab == self.wide.tab;
                    let left = tabs.left() + tab.index() as f32 * tab_width;
                    let rect = Rect::from_min_size(pos2(left, tabs.top()), vec2(tab_width, 36.0));
                    let response = ui.interact(rect, ui.id().with(tab), Sense::click());
                    response.widget_info(|| {
                        egui::WidgetInfo::selected(
                            egui::WidgetType::SelectableLabel,
                            ui.is_enabled(),
                            selected,
                            tab.label(),
                        )
                    });
                    let fg = if selected { c.accent } else { c.muted };
                    if selected || response.hovered() {
                        ui.painter().rect_filled(
                            rect,
                            5,
                            if selected { c.selected } else { c.raised },
                        );
                    }
                    if response.has_focus() {
                        ui.painter().rect_stroke(
                            rect,
                            5,
                            Stroke::new(1.0_f32, c.accent),
                            StrokeKind::Inside,
                        );
                    }
                    let icon = tab.glyph();
                    let galley =
                        ui.painter()
                            .layout_no_wrap(tab.label().into(), theme::font(11.0), fg);
                    let x = rect.center().x - (galley.size().x + 18.0) / 2.0;
                    icon.draw(ui.painter(), pos2(x + 6.0, rect.center().y), 13.0, fg);
                    let height = galley.size().y;
                    ui.painter()
                        .galley(pos2(x + 18.0, rect.center().y - height / 2.0), galley, fg);
                    if response.clicked() && self.wide.tab != tab {
                        self.wide.tab = tab;
                        self.wide.tab_at = ui.input(|i| i.time);
                    }
                }
                ui.painter().hline(
                    tabs.x_range(),
                    tabs.bottom() - 0.5,
                    Stroke::new(1.0_f32, c.border),
                );
                let position = theme::approach(
                    ui.ctx(),
                    ui.id().with("tab-underline"),
                    self.wide.tab.index() as f32,
                    0.30,
                    ctl.reduced,
                );
                let x = tabs.left() + position * tab_width;
                ui.painter().hline(
                    x..=(x + tab_width),
                    tabs.bottom() - 1.0,
                    Stroke::new(2.0_f32, c.accent),
                );
                ui.add_space(11.0);
                let current_tab = self.wide.tab;
                let selected = self.selected;
                let intro = if ctl.reduced {
                    1.0
                } else {
                    theme::ease(((ui.input(|i| i.time) - self.wide.tab_at) / 0.30) as f32)
                };
                if intro < 1.0 {
                    ui.ctx().request_repaint();
                }
                ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .id_salt(("wide-inspector", selected, current_tab))
                    .show(ui, |ui| {
                        ui.set_opacity(0.15 + 0.85 * intro);
                        ui.add_space(7.0 * (1.0 - intro));
                        let Some(details) = &self.details else {
                            empty(ui, c, "Select a project.");
                            return;
                        };
                        if current_tab == Tab::Files {
                            ui.horizontal(|ui| {
                                widgets::title(ui, "Linked files", 14.0, c.text);
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    let link = ctl.button(
                                        ui,
                                        "Link file",
                                        Some(Glyph::Plus),
                                        Kind::Secondary,
                                        true,
                                    );
                                    if link.clicked() {
                                        file_dialog = Some(link.id);
                                    }
                                });
                            });
                            ui.add_space(10.0);
                            if details.files.is_empty() {
                                empty(ui, c, "No linked files.");
                            }
                            for file in &details.files {
                                ui.push_id(file.id, |ui| {
                                    ui.horizontal(|ui| {
                                        let (r, _) = ui
                                            .allocate_exact_size(vec2(34.0, 34.0), Sense::hover());
                                        ui.painter().rect_filled(r, 7, c.raised);
                                        Glyph::File.draw(ui.painter(), r.center(), 18.0, c.muted);
                                        ui.vertical(|ui| {
                                            widgets::truncated(ui, &file.name, 12.0, c.text, true);
                                            ui.add_space(4.0);
                                            widgets::truncated(
                                                ui, &file.path, 10.0, c.muted, false,
                                            );
                                            ui.horizontal(|ui| {
                                                if ctl
                                                    .button(ui, "Open", None, Kind::Ghost, true)
                                                    .clicked()
                                                {
                                                    action = Some(Action::Reveal(PathBuf::from(
                                                        &file.path,
                                                    )));
                                                }
                                                if ctl
                                                    .button(ui, "Unlink", None, Kind::Ghost, true)
                                                    .clicked()
                                                {
                                                    action = Some(Action::RemoveFile(file.id));
                                                }
                                            });
                                        });
                                    });
                                    widgets::rule(ui, c.border);
                                });
                            }
                            return;
                        }

                        let (sum, groups) = totals(&details.activity);
                        if sum == 0 && details.activity.is_empty() {
                            empty(ui, c, "No foreground activity recorded.");
                            return;
                        }
                        row(ui, 60.0, |ui| {
                            ui.vertical(|ui| {
                                widgets::text(ui, "Recorded app usage", 11.0, c.muted);
                                ui.add_space(8.0);
                                widgets::title(ui, &clock(sum), 24.0, c.text);
                            });
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                widgets::text(ui, &format!("{} apps", groups.len()), 10.0, c.muted);
                            });
                        });
                        ui.add_space(12.0);
                        let (bar, _) =
                            ui.allocate_exact_size(vec2(ui.available_width(), 7.0), Sense::hover());
                        ui.painter().rect_filled(bar, 2, c.raised);
                        let started = self.wide.selected_at.max(self.wide.tab_at);
                        let time = ui.input(|input| input.time);
                        let grow = if ctl.reduced {
                            1.0
                        } else {
                            theme::ease(((time - started) / 0.65) as f32)
                        };
                        if grow < 1.0 {
                            ui.ctx().request_repaint();
                        }
                        let mut x = bar.left();
                        for (app, seconds) in &groups {
                            let segment = bar.width() * (*seconds as f64 / sum as f64) as f32;
                            let right = (x + segment * grow - 2.5).max(x);
                            ui.painter().rect_filled(
                                Rect::from_min_max(pos2(x, bar.top()), pos2(right, bar.bottom())),
                                2,
                                icons::usage_color(app),
                            );
                            x += segment * grow;
                        }
                        ui.add_space(7.0);
                        if current_tab == Tab::Apps {
                            for (app, seconds) in groups {
                                let portion = (seconds as f64 / sum as f64) as f32;
                                let (_, row) = ui.allocate_space(vec2(ui.available_width(), 60.0));
                                let right = row.right() - 81.0;
                                let icon = Rect::from_center_size(
                                    row.left_center() + vec2(18.0, 0.0),
                                    vec2(34.0, 34.0),
                                );
                                self.wide.icons.paint(ui, icon, app, c);
                                let mut label = ui.new_child(
                                    UiBuilder::new()
                                        .max_rect(Rect::from_min_max(
                                            pos2(row.left() + 44.0, row.top() + 12.0),
                                            pos2(right, row.top() + 33.0),
                                        ))
                                        .layout(Layout::top_down(Align::Min)),
                                );
                                widgets::truncated(
                                    &mut label,
                                    icons::name(app),
                                    12.0,
                                    c.text,
                                    true,
                                );
                                let bar = Rect::from_min_max(
                                    pos2(row.left() + 44.0, row.bottom() - 17.0),
                                    pos2(right, row.bottom() - 13.0),
                                );
                                let display = theme::approach(
                                    ui.ctx(),
                                    ui.id().with(("usage-width", app)),
                                    portion,
                                    0.67,
                                    ctl.reduced,
                                );
                                ui.painter().rect_filled(bar, 2, c.raised);
                                ui.painter().rect_filled(
                                    Rect::from_min_size(
                                        bar.min,
                                        vec2(bar.width() * display * grow, bar.height()),
                                    ),
                                    2,
                                    icons::usage_color(app),
                                );
                                ui.painter().text(
                                    pos2(row.right(), row.top() + 15.0),
                                    Align2::RIGHT_TOP,
                                    clock(seconds),
                                    theme::strong(11.0),
                                    c.text,
                                );
                                ui.painter().text(
                                    pos2(row.right(), row.top() + 29.0),
                                    Align2::RIGHT_TOP,
                                    format!("{:.1}%", portion * 100.0),
                                    theme::font(10.0),
                                    c.muted,
                                );
                                widgets::rule(ui, c.border);
                            }
                        } else {
                            for entry in &details.activity {
                                ui.add_space(9.0);
                                row(ui, 49.0, |ui| {
                                    let (r, _) =
                                        ui.allocate_exact_size(vec2(34.0, 34.0), Sense::hover());
                                    self.wide.icons.paint(ui, r, &entry.window.app, c);
                                    let data_width = (ui.available_width() - 70.0).max(80.0);
                                    ui.allocate_ui_with_layout(
                                        vec2(data_width, 34.0),
                                        Layout::top_down(Align::Min),
                                        |ui| {
                                            widgets::truncated(
                                                ui,
                                                icons::name(&entry.window.app),
                                                12.0,
                                                c.text,
                                                true,
                                            );
                                            ui.add_space(4.0);
                                            widgets::truncated(
                                                ui,
                                                &entry.window.title,
                                                10.5,
                                                c.muted,
                                                false,
                                            );
                                            if ai_related(&entry.window.app, &entry.window.title) {
                                                ui.add_space(4.0);
                                                widgets::text(ui, "AI-related", 10.0, c.accent);
                                            }
                                        },
                                    );
                                    ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                                        widgets::text(ui, &clock(entry.seconds), 11.0, c.muted)
                                    });
                                });
                                ui.add_space(9.0);
                                widgets::rule(ui, c.border);
                            }
                        }
                    });
            });
        if let Some(id) = file_dialog {
            self.attachment.clear();
            self.open_dialog(ui.ctx(), Dialog::LinkFile, Some(id));
        }
        if let Some(id) = settings {
            self.open_drawer(ui.ctx(), id);
        }
        action
    }
}

fn empty(ui: &mut Ui, c: Colors, message: &str) {
    surface(c.surface, c.border, Margin::same(12), 7).show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        ui.label(
            RichText::new(message)
                .font(theme::font(11.0))
                .color(c.muted),
        );
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::database::Window;

    #[test]
    fn counts_foreground_time_once_under_the_actual_browser() {
        let row = |app: &str, title: &str, seconds| Activity {
            session: 1,
            window: Window {
                app: app.into(),
                title: title.into(),
            },
            start: String::new(),
            end: String::new(),
            seconds,
        };
        let entries = vec![
            row("chrome", "ChatGPT", 21),
            row("chrome", "Search", 5),
            row("ChatGPT", "Own app", 7),
            row("unknown", "Switching", 0),
        ];
        assert!(ai_related("chrome", "ChatGPT"));
        assert_eq!(totals(&entries), (33, vec![("chrome", 26), ("ChatGPT", 7)]));
    }
}
