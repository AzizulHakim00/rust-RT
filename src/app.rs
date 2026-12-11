use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver, TryRecvError},
    thread,
    time::{Duration, Instant},
};

use anyhow::{anyhow, Result};
use eframe::egui::{self, Color32, RichText, Vec2};

use crate::{
    database::{Database, Details, Project, Settings},
    platform,
    recorder::{self, Recorder},
    reports::{self, FormatKind},
    timer::{clock, Timer},
};

#[derive(Clone, Copy, PartialEq)]
enum View {
    Activity,
    Windows,
    Files,
}

#[derive(Clone, Copy)]
enum Dialog {
    Project,
    Start,
    Stop,
    Exam,
    Settings,
    Archive,
    Recording,
    Close,
}

enum Action {
    Select(i64),
    Start,
    Pause,
    Resume,
    Stop,
    Exam,
    AddProject,
    SaveSettings,
    Archive,
    Record,
    StopRecording,
    Export(FormatKind),
    Backup,
    Reveal(PathBuf),
    AddFile,
    RemoveFile(i64),
    OpenFolder(&'static str),
    Close,
}

pub struct TrackerApp {
    db: Database,
    directory: PathBuf,
    projects: Vec<Project>,
    selected: Option<i64>,
    details: Option<Details>,
    timer: Option<Timer>,
    settings: Settings,
    settings_draft: Settings,
    query: String,
    show_archived: bool,
    view: View,
    dialog: Option<Dialog>,
    project_name: String,
    description: String,
    exam: bool,
    custom_start: String,
    note: String,
    attachment: String,
    notice: Option<(String, bool)>,
    tick_at: Instant,
    capture: Option<Recorder>,
    export: Option<Receiver<Result<PathBuf>>>,
    closing: bool,
}

impl TrackerApp {
    pub fn new(mut db: Database, directory: PathBuf) -> Result<Self> {
        let recovered = db.recover()?;
        let settings = db.settings()?;
        let projects = db.projects()?;
        let selected = projects.iter().find(|p| !p.archived).map(|p| p.id);
        let details = selected.map(|id| db.details(id)).transpose()?;
        let notice = (recovered > 0).then(|| {
            (
                format!(
                    "Recovered {recovered} interrupted session(s) at the last saved checkpoint."
                ),
                false,
            )
        });
        Ok(Self {
            db,
            directory,
            projects,
            selected,
            details,
            timer: None,
            settings_draft: settings.clone(),
            settings,
            query: String::new(),
            show_archived: false,
            view: View::Activity,
            dialog: None,
            project_name: String::new(),
            description: String::new(),
            exam: false,
            custom_start: String::new(),
            note: String::new(),
            attachment: String::new(),
            notice,
            tick_at: Instant::now(),
            capture: None,
            export: None,
            closing: false,
        })
    }

    pub fn style(&self, ctx: &egui::Context) {
        let mut style = (*ctx.style()).clone();
        let light = self.settings.light_theme;
        let platinum = light && self.settings.platinum_theme;
        let (base, chrome, surface, raised, border, ink, muted, accent, selected) =
            if platinum {
                (
                    rgb(0xeef0f5),
                    rgb(0xe1e4eb),
                    rgb(0xfafbfe),
                    rgb(0xe8ebf1),
                    rgb(0xd5d9e3),
                    rgb(0x272a37),
                    rgb(0x6b7182),
                    rgb(0x675991),
                    rgb(0xe0dced),
                )
            } else if light {
                (
                    rgb(0xf4f3ef),
                    rgb(0xe8e6e1),
                    rgb(0xfffefa),
                    rgb(0xeeece7),
                    rgb(0xdad7cf),
                    rgb(0x282a26),
                    rgb(0x72746e),
                    rgb(0xa36845),
                    rgb(0xe8ded2),
                )
            } else {
                (
                    rgb(0x151517),
                    rgb(0x202022),
                    rgb(0x222225),
                    rgb(0x2c2c30),
                    rgb(0x37373b),
                    rgb(0xf2f0ec),
                    rgb(0x9b9b9e),
                    rgb(0xd8bf9b),
                    rgb(0x37312b),
                )
            };
        style.visuals = if light {
            egui::Visuals::light()
        } else {
            egui::Visuals::dark()
        };
        style.visuals.panel_fill = base;
        style.visuals.window_fill = surface;
        style.visuals.faint_bg_color = surface;
        style.visuals.extreme_bg_color = chrome;
        style.visuals.override_text_color = Some(ink);
        style.visuals.selection.bg_fill = selected;
        style.visuals.selection.stroke = egui::Stroke::new(1.0, accent);
        style.visuals.widgets.noninteractive.bg_stroke = egui::Stroke::new(1.0, border);
        style.visuals.widgets.noninteractive.fg_stroke = egui::Stroke::new(1.0, muted);
        style.visuals.widgets.inactive.bg_fill = raised;
        style.visuals.widgets.inactive.weak_bg_fill = raised;
        style.visuals.widgets.inactive.bg_stroke = egui::Stroke::new(1.0, border);
        style.visuals.widgets.inactive.fg_stroke = egui::Stroke::new(1.0, ink);
        style.visuals.widgets.hovered.bg_fill = selected;
        style.visuals.widgets.hovered.weak_bg_fill = selected;
        style.visuals.widgets.hovered.bg_stroke = egui::Stroke::new(1.0, accent);
        style.visuals.widgets.active.bg_fill = selected;
        style.visuals.widgets.active.weak_bg_fill = selected;
        style.visuals.widgets.active.bg_stroke = egui::Stroke::new(1.0, accent);
        style.visuals.widgets.active.fg_stroke = egui::Stroke::new(1.0, ink);
        style.spacing.item_spacing = Vec2::new(9.0, 8.0);
        style.spacing.button_padding = Vec2::new(12.0, 7.0);
        style.animation_time = 0.22;
        ctx.set_style(style);

        let mut fonts = egui::FontDefinitions::default();
        if let Some(windir) = std::env::var_os("WINDIR") {
            if let Ok(font) = std::fs::read(PathBuf::from(windir).join("Fonts/Nirmala.ttc")) {
                fonts
                    .font_data
                    .insert("Nirmala UI".into(), egui::FontData::from_owned(font).into());
                fonts
                    .families
                    .entry(egui::FontFamily::Proportional)
                    .or_default()
                    .push("Nirmala UI".into());
            }
        }
        ctx.set_fonts(fonts);
    }

    fn project(&self) -> Option<&Project> {
        self.projects.iter().find(|p| Some(p.id) == self.selected)
    }

    fn selected_id(&self) -> Result<i64> {
        self.selected
            .ok_or_else(|| anyhow!("Select a project first."))
    }

    fn refresh(&mut self) -> Result<()> {
        self.projects = self.db.projects()?;
        self.details = self.selected.map(|id| self.db.details(id)).transpose()?;
        Ok(())
    }

    fn banner(&mut self, message: impl Into<String>) {
        self.notice = Some((message.into(), false));
    }

    fn warn(&mut self, error: anyhow::Error) {
        self.notice = Some((format!("{error:#}"), true));
    }

    fn stop_capture(&mut self) {
        if let Some(capture) = &mut self.capture {
            capture.request_stop();
        }
    }

    fn finish_timer(&mut self, exam: bool) -> Result<()> {
        if let Some(timer) = &self.timer {
            timer.finish(&mut self.db, &self.note, exam)?;
            self.timer = None;
            self.note.clear();
            self.stop_capture();
            self.refresh()?;
        }
        Ok(())
    }

    fn tick(&mut self) -> Result<()> {
        let Some(timer) = &mut self.timer else {
            return Ok(());
        };
        if timer.running() {
            let threshold = Duration::from_secs(self.settings.idle_minutes * 60);
            if let Some(idle) = platform::idle().filter(|idle| *idle >= threshold) {
                self.stop_capture();
                if let Some(timer) = &mut self.timer {
                    timer.pause(&mut self.db, Some(idle))?;
                }
                self.banner("Paused because Windows was idle. Resume when you’re ready.");
                self.refresh()?;
                return Ok(());
            }
        }
        let foreground = (timer.running() && self.settings.record_activity)
            .then(platform::foreground)
            .flatten();
        timer.sample(&mut self.db, foreground)?;
        if timer.checkpoint(&mut self.db, false)? {
            self.refresh()?;
        }
        Ok(())
    }

    fn background(&mut self) {
        if self.tick_at.elapsed() >= Duration::from_secs(1) {
            self.tick_at = Instant::now();
            if let Err(error) = self.tick() {
                self.warn(error);
            }
        }
        if let Some(capture) = &mut self.capture {
            match capture.poll() {
                Ok(Some(path)) => {
                    self.capture = None;
                    self.banner(format!("Recording saved to {}", path.display()));
                }
                Ok(None) => {}
                Err(error) => {
                    self.capture = None;
                    self.warn(error);
                }
            }
        }
        if let Some(export) = &self.export {
            match export.try_recv() {
                Ok(result) => {
                    self.export = None;
                    match result {
                        Ok(path) => self.banner(format!("Report saved to {}", path.display())),
                        Err(error) => self.warn(error),
                    }
                }
                Err(TryRecvError::Empty) => {}
                Err(TryRecvError::Disconnected) => {
                    self.export = None;
                    self.warn(anyhow!(
                        "The report worker stopped before saving the report."
                    ));
                }
            }
        }
    }

    fn run(&mut self, action: Action) -> Result<()> {
        match action {
            Action::Select(id) => {
                self.selected = Some(id);
                self.attachment.clear();
                self.refresh()?;
            }
            Action::Start => {
                self.timer = Some(Timer::start(
                    &self.db,
                    self.selected_id()?,
                    &self.custom_start,
                )?);
                self.custom_start.clear();
                self.tick_at = Instant::now() - Duration::from_secs(1);
                self.refresh()?;
            }
            Action::Pause => {
                if let Some(timer) = &mut self.timer {
                    timer.pause(&mut self.db, None)?;
                }
                self.stop_capture();
                self.refresh()?;
            }
            Action::Resume => {
                if let Some(timer) = &mut self.timer {
                    timer.resume(&mut self.db)?;
                }
                self.tick_at = Instant::now() - Duration::from_secs(1);
                self.refresh()?;
            }
            Action::Stop => self.finish_timer(self.project().is_some_and(|p| p.exam))?,
            Action::Exam => {
                self.db.finish_exam(self.selected_id()?)?;
                self.refresh()?;
            }
            Action::AddProject => {
                let id = self
                    .db
                    .add_project(&self.project_name, &self.description, self.exam)?;
                self.project_name.clear();
                self.description.clear();
                self.query.clear();
                self.exam = false;
                self.selected = Some(id);
                self.view = View::Activity;
                self.refresh()?;
            }
            Action::SaveSettings => {
                self.db.save_settings(&self.settings_draft)?;
                self.settings = self.db.settings()?;
                self.tick_at = Instant::now() - Duration::from_secs(1);
                self.banner("Settings saved.");
            }
            Action::Archive => {
                self.db.archive(self.selected_id()?)?;
                if !self.show_archived {
                    self.selected = self
                        .projects
                        .iter()
                        .find(|p| !p.archived && Some(p.id) != self.selected)
                        .map(|p| p.id);
                }
                self.refresh()?;
                self.banner("Project archived.");
            }
            Action::Record => {
                if let Some(timer) = self.timer.as_ref().filter(|t| t.running()) {
                    self.capture = Some(Recorder::start(
                        &self.directory.join("recordings"),
                        timer.id,
                    )?);
                }
            }
            Action::StopRecording => self.stop_capture(),
            Action::Export(kind) => {
                if let Some(timer) = &mut self.timer {
                    if Some(timer.project) == self.selected {
                        timer.checkpoint(&mut self.db, true)?;
                    }
                }
                let project = self
                    .project()
                    .cloned()
                    .ok_or_else(|| anyhow!("Select a project first."))?;
                let details = self.db.details(project.id)?;
                let settings = self.settings.clone();
                let directory = self.directory.join("exports");
                let (send, receive) = mpsc::channel();
                thread::spawn(move || {
                    let _ = send.send(reports::save(
                        &directory, &project, &settings, &details, kind,
                    ));
                });
                self.export = Some(receive);
                self.banner("Preparing report…");
            }
            Action::Backup => {
                let backups = self.directory.join("backups");
                std::fs::create_dir_all(&backups)?;
                let destination = tempfile::Builder::new()
                    .prefix("rajon-tracker-")
                    .suffix(".sqlite")
                    .tempfile_in(&backups)?;
                self.db.backup(destination.path())?;
                let (_, path) = destination.keep().map_err(|error| error.error)?;
                self.banner(format!("Backup saved to {}", path.display()));
            }
            Action::Reveal(path) => platform::reveal(&path)?,
            Action::OpenFolder(folder) => {
                let path = self.directory.join(folder);
                std::fs::create_dir_all(&path)?;
                platform::reveal(&path)?;
            }
            Action::AddFile => {
                self.db.add_file(
                    self.selected_id()?,
                    Path::new(self.attachment.trim().trim_matches('"')),
                )?;
                self.attachment.clear();
                self.refresh()?;
            }
            Action::RemoveFile(id) => {
                self.db.remove_file(id)?;
                self.refresh()?;
            }
            Action::Close => {
                self.finish_timer(false)?;
                self.stop_capture();
                self.closing = true;
            }
        }
        Ok(())
    }

    fn open_settings(&mut self) {
        self.settings_draft = self.settings.clone();
        self.dialog = Some(Dialog::Settings);
    }

    fn toolbar(&mut self, ctx: &egui::Context) -> Option<Action> {
        let mut action = None;
        egui::TopBottomPanel::top("wide-toolbar").show(ctx, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.strong("Rajon Tracker");
                ui.separator();
                if ui.button("+ New project").clicked() {
                    self.dialog = Some(Dialog::Project);
                }
                ui.separator();
                let ready = self.project().is_some() && self.export.is_none();
                if ui.add_enabled(ready, egui::Button::new("Excel")).clicked() {
                    action = Some(Action::Export(FormatKind::Excel));
                }
                if ui.add_enabled(ready, egui::Button::new("PDF")).clicked() {
                    action = Some(Action::Export(FormatKind::Pdf));
                }
                ui.separator();
                if ui.button("Reports folder").clicked() {
                    action = Some(Action::OpenFolder("exports"));
                }
                if ui.button("Recordings").clicked() {
                    action = Some(Action::OpenFolder("recordings"));
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("Settings").clicked() || ui.button("Appearance").clicked() {
                        self.open_settings();
                    }
                });
            });
        });
        action
    }

    fn navigation(&mut self, ctx: &egui::Context) -> Option<Action> {
        let mut action = None;
        egui::SidePanel::left("projects")
            .resizable(true)
            .default_width(202.0)
            .width_range(170.0..=260.0)
            .show(ctx, |ui| {
                ui.add_space(10.0);
                ui.label(RichText::new("PROJECT EXPLORER").small().strong());
                ui.add_space(8.0);
                ui.add(
                    egui::TextEdit::singleline(&mut self.query)
                        .hint_text("Search projects")
                        .desired_width(f32::INFINITY),
                );
                ui.add_space(4.0);
                let query = self.query.trim().to_lowercase();
                let height = (ui.available_height() - 108.0).max(70.0);
                egui::ScrollArea::vertical()
                    .id_salt("project-list")
                    .max_height(height)
                    .show(ui, |ui| {
                        for p in self.projects.iter().filter(|p| {
                            (self.show_archived || !p.archived)
                                && (p.name.to_lowercase().contains(&query)
                                    || p.description.to_lowercase().contains(&query))
                        }) {
                            ui.push_id(p.id, |ui| {
                                let active = self.timer.as_ref().filter(|t| t.project == p.id);
                                let label = format!(
                                    "{}\n{}  ·  {}",
                                    p.name,
                                    mode(p),
                                    active.map_or_else(
                                        || clock(p.seconds),
                                        |t| t.status().to_owned()
                                    )
                                );
                                if ui
                                    .add_sized(
                                        [ui.available_width(), 52.0],
                                        egui::Button::new(label)
                                            .selected(self.selected == Some(p.id)),
                                    )
                                    .clicked()
                                {
                                    action = Some(Action::Select(p.id));
                                }
                            });
                        }
                    });
                ui.add_space(4.0);
                ui.separator();
                let was_showing = self.show_archived;
                ui.checkbox(&mut self.show_archived, "Show archived");
                if was_showing && !self.show_archived && self.project().is_some_and(|p| p.archived)
                {
                    self.selected = None;
                    self.details = None;
                }
                if ui.button("Settings").clicked() {
                    self.open_settings();
                }
                ui.label(RichText::new("Local database · Offline").small());
            });
        action
    }

    fn inspector(&mut self, ctx: &egui::Context) -> Option<Action> {
        let mut action = None;
        egui::SidePanel::right("activity-inspector")
            .resizable(true)
            .default_width(342.0)
            .width_range(260.0..=400.0)
            .show(ctx, |ui| {
                ui.add_space(10.0);
                ui.label(RichText::new("ACTIVITY INSPECTOR").small().strong());
                ui.heading("Application tracking");
                ui.add_space(6.0);
                panel(ui).show(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    let foreground = self
                        .timer
                        .as_ref()
                        .filter(|t| Some(t.project) == self.selected && t.running())
                        .and_then(Timer::foreground);
                    if let Some(window) = foreground {
                        ui.horizontal(|ui| {
                            app_icon(ui, &window.app);
                            ui.vertical(|ui| {
                                ui.label(RichText::new("FOREGROUND APPLICATION").small());
                                ui.strong(friendly_app(&window.app));
                                ui.add(egui::Label::new(&window.title).truncate());
                            });
                        });
                    } else {
                        ui.label(if self.settings.record_activity {
                            "No active foreground application"
                        } else {
                            "Foreground activity tracking is off"
                        });
                    }
                });
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    ui.selectable_value(&mut self.view, View::Activity, "Apps");
                    ui.selectable_value(&mut self.view, View::Windows, "Windows");
                    ui.selectable_value(&mut self.view, View::Files, "Files");
                });
                ui.separator();
                let available = (ui.available_height() - 38.0).max(40.0);
                egui::ScrollArea::vertical()
                    .id_salt("wide-inspector-scroll")
                    .max_height(available)
                    .show(ui, |ui| {
                        if let Some(details) = &self.details {
                            match self.view {
                                View::Activity => usage(ui, details, false),
                                View::Windows => usage(ui, details, true),
                                View::Files => {
                                    ui.heading("Linked files");
                                    ui.add(
                                        egui::TextEdit::singleline(&mut self.attachment)
                                            .hint_text("Full path to an existing file")
                                            .desired_width(f32::INFINITY),
                                    );
                                    if ui.button("Link file").clicked() {
                                        action = Some(Action::AddFile);
                                    }
                                    ui.separator();
                                    for file in &details.files {
                                        ui.push_id(file.id, |ui| {
                                            if ui.button(&file.name).on_hover_text(&file.path).clicked()
                                            {
                                                action =
                                                    Some(Action::Reveal(PathBuf::from(&file.path)));
                                            }
                                            ui.label(RichText::new(&file.path).small());
                                            if ui.small_button("Unlink").clicked() {
                                                action = Some(Action::RemoveFile(file.id));
                                            }
                                            ui.separator();
                                        });
                                    }
                                }
                            }
                        } else {
                            ui.label("Select a project to see its activity and files.");
                        }
                    });
                ui.separator();
                ui.horizontal(|ui| {
                    ui.label(RichText::new(if self.settings.record_activity {
                        "Tracking enabled"
                    } else {
                        "Tracking disabled"
                    }).small());
                    if ui.small_button("Settings").clicked() {
                        self.open_settings();
                    }
                });
            });
        action
    }

    fn dashboard(&mut self, ctx: &egui::Context) -> Option<Action> {
        let mut action = None;
        egui::CentralPanel::default().show(ctx, |ui| {
            ui.add_space(10.0);
            let Some(project) = self.project().cloned() else {
                ui.heading("Select a project");
                ui.label("Create or select a project to start tracking.");
                if ui.button("New project").clicked() {
                    self.dialog = Some(Dialog::Project);
                }
                return;
            };
            if let Some(timer) = &self.timer {
                if Some(timer.project) != self.selected {
                    ui.horizontal_wrapped(|ui| {
                        let name = self
                            .projects
                            .iter()
                            .find(|p| p.id == timer.project)
                            .map_or("Project", |p| &p.name);
                        ui.label(format!(
                            "{} · {} · {}",
                            name,
                            timer.status(),
                            clock(timer.elapsed())
                        ));
                        if ui.button("Show timer").clicked() {
                            action = Some(Action::Select(timer.project));
                        }
                    });
                    ui.separator();
                }
            }
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(RichText::new(mode(&project).to_uppercase()).small().strong());
                    ui.heading(RichText::new(&project.name).size(29.0).strong());
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if !project.archived
                        && self.timer.as_ref().is_none_or(|t| t.project != project.id)
                        && ui.button("Archive").clicked()
                    {
                        self.dialog = Some(Dialog::Archive);
                    }
                    ui.vertical(|ui| {
                        ui.label(RichText::new("TOTAL TRACKED").small());
                        ui.label(RichText::new(clock(project.seconds)).size(20.0).monospace());
                    });
                });
            });
            if !project.description.is_empty() {
                ui.label(&project.description);
            }
            ui.add_space(10.0);
            let active = self.timer.as_ref().filter(|t| t.project == project.id);
            panel(ui).show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.strong("Session timer");
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let status = active.map_or("Ready", Timer::status);
                        let color = if active.is_some_and(Timer::running) {
                            rgb(0x83c9a6)
                        } else {
                            ui.visuals().weak_text_color()
                        };
                        ui.colored_label(color, status);
                    });
                });
                digital_clock(
                    ui,
                    project.id,
                    active.map_or(project.seconds, Timer::elapsed),
                    active.map_or("PROJECT TOTAL", Timer::status),
                    active.is_some_and(Timer::running),
                );
                ui.add_space(5.0);
                ui.horizontal_wrapped(|ui| {
                    if let Some(timer) = active {
                        let (label, intent) = if timer.running() {
                            ("Pause", Action::Pause)
                        } else {
                            ("Resume", Action::Resume)
                        };
                        if primary_button(ui, label, true).clicked() {
                            action = Some(intent);
                        }
                        if ui.button(if project.exam { "Finish exam" } else { "End session" }).clicked()
                        {
                            self.note.clear();
                            self.dialog = Some(Dialog::Stop);
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            match &self.capture {
                                Some(capture) if capture.saving() => {
                                    ui.label("Saving video…");
                                }
                                Some(_) => {
                                    if ui.button("Stop recording").clicked() {
                                        action = Some(Action::StopRecording);
                                    }
                                }
                                None if timer.running() && cfg!(windows) => {
                                    if ui.button("Record screen").clicked() {
                                        self.dialog = Some(Dialog::Recording);
                                    }
                                }
                                None => {}
                            }
                        });
                    } else if !project.archived && !project.completed {
                        let interrupted = project.exam
                            && self.details.as_ref().is_some_and(|d| {
                                d.sessions.iter().any(|s| s.status == "Interrupted")
                            });
                        let label = if interrupted { "Continue exam" } else { "Start session" };
                        if primary_button(ui, label, self.timer.is_none()).clicked() {
                            self.custom_start.clear();
                            self.dialog = Some(Dialog::Start);
                        }
                        if project.exam
                            && self.details.as_ref().is_some_and(|d| !d.sessions.is_empty())
                            && ui.button("Finish exam").clicked()
                        {
                            self.dialog = Some(Dialog::Exam);
                        }
                    }
                });
                ui.separator();
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(if active.is_some_and(Timer::running) {
                        "Auto-save every 5 seconds"
                    } else {
                        "Local session storage"
                    }).small());
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(RichText::new(if self.settings.record_activity {
                            "Activity on"
                        } else {
                            "Activity off"
                        }).small());
                    });
                });
            });
            ui.add_space(10.0);
            panel(ui).show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.set_min_height((ui.available_height() - 12.0).max(70.0));
                ui.horizontal(|ui| {
                    ui.strong("Session history");
                    if let Some(details) = &self.details {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(format!("{} sessions", details.sessions.len()));
                        });
                    }
                });
                ui.separator();
                if let Some(details) = &self.details {
                    history(ui, details, active);
                }
            });
        });
        action
    }

    fn modal(&mut self, ctx: &egui::Context) -> Option<Action> {
        let dialog = self.dialog?;
        let mut action = None;
        let mut close = false;
        let id = egui::Id::new("tracker-dialog");
        let settings = matches!(dialog, Dialog::Settings);
        let mut modal = egui::Modal::new(id);
        if settings {
            let area = egui::Modal::default_area(id)
                .anchor(egui::Align2::RIGHT_TOP, egui::vec2(-8.0, 8.0))
                .fade_in(true);
            modal = modal.area(area);
        }
        modal.show(ctx, |ui| {
            ui.set_width(if settings { 380.0 } else { 390.0 });
            let (title, button, intent) = match dialog {
                Dialog::Project => ("New project", "Create", Action::AddProject),
                Dialog::Start => ("Start session", "Start", Action::Start),
                Dialog::Stop => ("End session", "Save session", Action::Stop),
                Dialog::Exam => ("Finish exam", "Finish exam", Action::Exam),
                Dialog::Settings => ("Settings", "Save", Action::SaveSettings),
                Dialog::Archive => ("Archive project", "Archive", Action::Archive),
                Dialog::Recording => ("Record your desktop", "Start recording", Action::Record),
                Dialog::Close => ("Close Rajon Tracker", "Save and close", Action::Close),
            };
            ui.heading(title);
            match dialog {
                Dialog::Project => {
                    ui.label("Name");
                    ui.text_edit_singleline(&mut self.project_name);
                    ui.label("Description");
                    ui.text_edit_multiline(&mut self.description);
                    ui.checkbox(&mut self.exam, "One-session exam");
                }
                Dialog::Start => {
                    ui.label("Optional earlier start time (local)");
                    ui.add(
                        egui::TextEdit::singleline(&mut self.custom_start)
                            .hint_text("YYYY-MM-DD HH:MM"),
                    );
                }
                Dialog::Stop | Dialog::Close => {
                    if matches!(dialog, Dialog::Stop) && self.project().is_some_and(|p| p.exam) {
                        ui.label("Finishing the exam closes it to further sessions.");
                    }
                    ui.label("Session note");
                    ui.text_edit_multiline(&mut self.note);
                }
                Dialog::Exam => {
                    ui.label("Finishing the exam closes it to further sessions.");
                }
                Dialog::Settings => {
                    ui.label("University or organization");
                    ui.text_edit_singleline(&mut self.settings_draft.organization);
                    ui.label("Display name");
                    ui.text_edit_singleline(&mut self.settings_draft.name);
                    ui.horizontal(|ui| {
                        ui.label("Idle timeout (minutes)");
                        ui.add(
                            egui::DragValue::new(&mut self.settings_draft.idle_minutes)
                                .range(1..=120),
                        );
                    });
                    ui.checkbox(
                        &mut self.settings_draft.record_activity,
                        "Save foreground apps and window titles",
                    );
                    ui.separator();
                    ui.label("Appearance");
                    ui.horizontal_wrapped(|ui| {
                        let light = self.settings_draft.light_theme;
                        let platinum = self.settings_draft.platinum_theme;
                        if ui.selectable_label(!light, "Obsidian").clicked() {
                            self.settings_draft.light_theme = false;
                            self.settings_draft.platinum_theme = false;
                        }
                        if ui.selectable_label(light && !platinum, "Porcelain").clicked() {
                            self.settings_draft.light_theme = true;
                            self.settings_draft.platinum_theme = false;
                        }
                        if ui.selectable_label(light && platinum, "Platinum").clicked() {
                            self.settings_draft.light_theme = true;
                            self.settings_draft.platinum_theme = true;
                        }
                    });
                    if ui.button("Back up database").clicked() {
                        action = Some(Action::Backup);
                    }
                    if ui.button("Open data folder").clicked() {
                        action = Some(Action::Reveal(self.directory.clone()));
                    }
                }
                Dialog::Archive => {
                    ui.label("Archived projects keep their history and can still be exported.");
                }
                Dialog::Recording => {
                    ui.label("Capture all visible displays to a local MP4 file without audio.");
                }
            }
            if let Some((message, error)) = &self.notice {
                if *error || matches!(dialog, Dialog::Settings) {
                    ui.label(message);
                }
            }
            ui.horizontal(|ui| {
                if ui.button(button).clicked() {
                    action = Some(intent);
                }
                if ui.button("Cancel").clicked() {
                    close = true;
                }
            });
        });
        if close || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.dialog = None;
        }
        action
    }
}

impl eframe::App for TrackerApp {
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        self.background();
        let title = match self.capture.as_ref() {
            Some(capture) if capture.saving() => "Rajon Tracker — Saving video",
            Some(_) => "Rajon Tracker — Recording",
            None => "Rajon Tracker",
        };
        ctx.send_viewport_cmd(egui::ViewportCommand::Title(title.into()));
        if self.closing && self.capture.is_none() && self.export.is_none() {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        }
        if ctx.input(|input| input.viewport().close_requested())
            && (self.timer.is_some() || self.capture.is_some() || self.export.is_some())
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            if let Some(timer) = &self.timer {
                if self
                    .projects
                    .iter()
                    .any(|p| p.id == timer.project && p.exam)
                {
                    self.notice =
                        Some(("Finish the exam before closing Rajon Tracker.".into(), true));
                } else {
                    self.note.clear();
                    self.dialog = Some(Dialog::Close);
                }
            } else {
                self.stop_capture();
                self.closing = true;
            }
        }
        egui::TopBottomPanel::bottom("status").show(ctx, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("SQLite · Offline").small());
                ui.separator();
                if self.export.is_some() {
                    ui.label("Preparing report…");
                }
                if self.capture.is_some() {
                    ui.strong(if self.capture.as_ref().is_some_and(Recorder::saving) {
                        "Saving video"
                    } else {
                        "Recording desktop"
                    });
                }
                if let Some((notice, error)) = &self.notice {
                    let color = if *error {
                        ui.visuals().error_fg_color
                    } else {
                        ui.visuals().text_color()
                    };
                    ui.colored_label(color, notice);
                    if ui.small_button("Dismiss").clicked() {
                        self.notice = None;
                    }
                } else {
                    ui.label(&self.settings.organization);
                }
            });
        });
        let toolbar = self.toolbar(ctx);
        let navigation = self.navigation(ctx);
        let inspector = self.inspector(ctx);
        let dashboard = self.dashboard(ctx);
        let modal = self.modal(ctx);
        if let Some(action) = modal.or(dashboard).or(inspector).or(navigation).or(toolbar) {
            let restyle = matches!(&action, Action::SaveSettings);
            let keep_dialog = matches!(&action, Action::Backup | Action::Reveal(_));
            self.notice = None;
            match self.run(action) {
                Ok(()) => {
                    if !keep_dialog {
                        self.dialog = None;
                    }
                    if restyle {
                        self.style(ctx);
                    }
                }
                Err(error) => self.warn(error),
            }
        }
        if self.timer.is_some() || self.capture.is_some() || self.export.is_some() {
            ctx.request_repaint_after(recorder::POLL);
        }
    }
}

fn mode(project: &Project) -> &'static str {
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

fn rgb(value: u32) -> Color32 {
    Color32::from_rgb((value >> 16) as u8, (value >> 8) as u8, value as u8)
}

fn panel(ui: &egui::Ui) -> egui::Frame {
    egui::Frame::new()
        .fill(ui.visuals().faint_bg_color)
        .stroke(ui.visuals().widgets.noninteractive.bg_stroke)
        .corner_radius(10.0)
        .inner_margin(13.0)
}

fn primary_button(ui: &mut egui::Ui, label: &str, enabled: bool) -> egui::Response {
    let light = !ui.visuals().dark_mode;
    let (fill, ink) = if light {
        (rgb(0x33332f), Color32::WHITE)
    } else {
        (rgb(0xe6d5bc), rgb(0x29241c))
    };
    ui.add_enabled(
        enabled,
        egui::Button::new(RichText::new(label).color(ink).strong()).fill(fill),
    )
}

fn digital_clock(ui: &mut egui::Ui, project: i64, seconds: i64, status: &str, running: bool) {
    let width = ui.available_width().max(120.0);
    let (rect, response) =
        ui.allocate_exact_size(egui::vec2(width, 146.0), egui::Sense::hover());
    let painter = ui.painter();
    let hover = ui.ctx().animate_bool(response.id.with("clock-hover"), response.hovered());
    let shift = response
        .hover_pos()
        .map_or(0.0, |p| ((p.x - rect.center().x) / width).clamp(-0.5, 0.5));
    let face = rect.shrink(7.0);
    painter.rect_filled(rect.translate(egui::vec2(0.0, 3.0)), 12.0, rgb(0x101010));
    painter.rect_filled(rect, 12.0, rgb(0x77736c));
    painter.rect_filled(rect.shrink(1.0), 11.0, rgb(0x393835));
    painter.rect_filled(rect.shrink(4.0), 9.0, rgb(0x171719));
    painter.rect_filled(face, 8.0, rgb(0x0d0d0f));
    painter.rect_filled(
        egui::Rect::from_min_size(
            face.min + egui::vec2(9.0 + (shift + 0.5) * hover * 12.0, 2.0),
            egui::vec2((face.width() - 42.0).max(1.0), 1.5),
        ),
        1.0,
        rgb(0x69645c),
    );
    painter.text(
        face.left_top() + egui::vec2(12.0, 8.0),
        egui::Align2::LEFT_TOP,
        "RAJON / PRECISION TIMER",
        egui::FontId::proportional(10.0),
        rgb(0xaaa69e),
    );
    painter.text(
        face.right_top() + egui::vec2(-12.0, 8.0),
        egui::Align2::RIGHT_TOP,
        status.to_uppercase(),
        egui::FontId::proportional(10.0),
        if running { rgb(0x83c9a6) } else { rgb(0xaaa69e) },
    );
    let value = clock(seconds);
    let font_size = (face.width() / (value.len() as f32 * 0.65)).clamp(18.0, 69.0);
    let advance = font_size * 0.61;
    let first = face.center().x - advance * (value.chars().count() as f32 - 1.0) * 0.5;
    let time = ui.input(|i| i.time);
    for (index, character) in value.chars().enumerate() {
        let id = egui::Id::new(("wide-digit", project, index));
        let changed_at = ui.ctx().data_mut(|data| {
            let old = data.get_temp::<(char, f64)>(id);
            let changed = old.map_or(time - 1.0, |(previous, at)| {
                if previous == character { at } else { time }
            });
            data.insert_temp(id, (character, changed));
            changed
        });
        let progress = ((time - changed_at) / 0.28).clamp(0.0, 1.0) as f32;
        if progress < 1.0 {
            ui.ctx().request_repaint_after(Duration::from_millis(16));
        }
        let offset = (1.0 - progress).powi(3) * 8.0;
        let position = egui::pos2(first + index as f32 * advance, face.center().y + offset);
        painter.text(
            position,
            egui::Align2::CENTER_CENTER,
            character,
            egui::FontId::monospace(font_size),
            Color32::from_rgba_unmultiplied(
                243,
                237,
                226,
                (160.0 + 95.0 * progress) as u8,
            ),
        );
    }
    painter.text(
        face.center_bottom() - egui::vec2(0.0, 12.0),
        egui::Align2::CENTER_BOTTOM,
        "HOURS     ·     MINUTES     ·     SECONDS",
        egui::FontId::proportional(10.0),
        rgb(0xaaa69e),
    );
}

fn history(ui: &mut egui::Ui, details: &Details, active: Option<&Timer>) {
    if details.sessions.is_empty() {
        ui.label("No sessions yet.");
        return;
    }
    egui::ScrollArea::both()
        .id_salt("wide-history")
        .show(ui, |ui| {
            egui::Grid::new("session-table")
                .striped(true)
                .min_col_width(75.0)
                .spacing(egui::vec2(15.0, 9.0))
                .show(ui, |ui| {
                    for label in ["DATE", "START", "DURATION", "STATUS"] {
                        ui.label(RichText::new(label).small().strong());
                    }
                    ui.end_row();
                    for s in &details.sessions {
                        let start = s.start.replacen('T', " ", 1);
                        let (date, time) = start.split_once(' ').unwrap_or((&start, ""));
                        ui.label(date);
                        ui.label(time.get(..5).unwrap_or(time));
                        let duration = active
                            .filter(|t| t.id == s.id)
                            .map_or(s.seconds, Timer::elapsed);
                        ui.label(RichText::new(clock(duration)).monospace().strong());
                        let status = active
                            .filter(|t| t.id == s.id)
                            .map_or(s.status.as_str(), Timer::status);
                        ui.label(status).on_hover_text(&s.note);
                        ui.end_row();
                        if !s.note.is_empty() {
                            ui.label(RichText::new("Note").small());
                            ui.label(RichText::new(&s.note).small());
                            ui.label("");
                            ui.label("");
                            ui.end_row();
                        }
                    }
                });
        });
}

fn friendly_app(app: &str) -> &str {
    match app.to_ascii_lowercase().as_str() {
        "chatgpt" => "ChatGPT",
        "notepad" => "Notepad",
        "code" => "Visual Studio Code",
        "chrome" => "Google Chrome",
        "windowsterminal" | "wt" => "Windows Terminal",
        "msedge" => "Microsoft Edge",
        "winword" => "Microsoft Word",
        "excel" => "Microsoft Excel",
        _ => app,
    }
}

fn app_color(app: &str) -> Color32 {
    match app.to_ascii_lowercase().as_str() {
        "chatgpt" => rgb(0x73b9a3),
        "notepad" => rgb(0x8ca9dd),
        "code" => rgb(0x649fda),
        "chrome" => rgb(0xd9b46c),
        "msedge" => rgb(0x65b8bd),
        "excel" => rgb(0x71ad88),
        _ => rgb(0x999ba4),
    }
}

fn app_icon(ui: &mut egui::Ui, app: &str) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(34.0, 34.0), egui::Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, 8.0, ui.visuals().widgets.inactive.bg_fill);
    if let Some(texture) = platform::icon_texture(ui.ctx(), app) {
        painter.image(
            texture,
            rect.shrink(4.0),
            egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)),
            Color32::WHITE,
        );
        return;
    }
    let color = app_color(app);
    let letter = friendly_app(app).chars().next().unwrap_or('?');
    painter.rect_filled(rect.shrink(4.0), 5.0, color);
    painter.text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        letter.to_uppercase().to_string(),
        egui::FontId::proportional(15.0),
        rgb(0x151517),
    );
}

fn usage(ui: &mut egui::Ui, details: &Details, windows: bool) {
    if details.activity.is_empty() {
        ui.label("No foreground activity has been recorded.");
        return;
    }
    let mut totals = BTreeMap::new();
    for entry in &details.activity {
        *totals.entry(entry.window.app.as_str()).or_insert(0) += entry.seconds;
    }
    let mut totals: Vec<_> = totals.into_iter().collect();
    totals.sort_by(|left, right| right.1.cmp(&left.1).then(left.0.cmp(right.0)));
    let sum: i64 = totals.iter().map(|(_, seconds)| *seconds).sum();
    ui.label(RichText::new("Recorded app usage").small());
    ui.label(RichText::new(clock(sum)).monospace().size(25.0).strong());
    ui.label(format!("{} applications", totals.len()));
    let (rect, _) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), 7.0), egui::Sense::hover());
    let mut left = rect.left();
    for (app, seconds) in &totals {
        let width = rect.width() * (*seconds as f32 / sum.max(1) as f32);
        let segment = egui::Rect::from_min_size(
            egui::pos2(left, rect.top()),
            egui::vec2(width.max(0.0), rect.height()),
        );
        ui.painter().rect_filled(segment, 2.0, app_color(app));
        left += width;
    }
    ui.add_space(5.0);
    if windows {
        for entry in &details.activity {
            let title = entry.window.title.to_lowercase();
            let ai = ["chatgpt", "claude", "gemini", "perplexity", "comet"]
                .iter()
                .any(|word| {
                    title.contains(word) || entry.window.app.to_lowercase().contains(word)
                });
            ui.horizontal(|ui| {
                app_icon(ui, &entry.window.app);
                ui.vertical(|ui| {
                    ui.strong(friendly_app(&entry.window.app));
                    ui.label(RichText::new(&entry.window.title).small());
                    ui.label(clock(entry.seconds));
                    if ai {
                        ui.colored_label(app_color("chatgpt"), "AI-related");
                    }
                });
            });
            ui.separator();
        }
    } else {
        for (app, seconds) in totals {
            ui.horizontal(|ui| {
                app_icon(ui, app);
                ui.vertical(|ui| {
                    ui.strong(friendly_app(app));
                    ui.label(format!(
                        "{} · {:.1}%",
                        clock(seconds),
                        seconds as f64 * 100.0 / sum.max(1) as f64
                    ));
                    let fraction = (seconds as f32 / sum.max(1) as f32).clamp(0.0, 1.0);
                    ui.add(egui::ProgressBar::new(fraction).fill(app_color(app)));
                });
            });
            ui.separator();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dashboard_actions_preserve_files_history_and_settings() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let root = directory.path();
        let db = Database::open(&root.join("rajon_tracker.db"))?;
        let mut app = TrackerApp::new(db, root.to_owned())?;

        app.project_name = "Exam report".into();
        app.exam = true;
        app.run(Action::AddProject)?;
        let project = app.selected_id()?;

        let attachment = root.join("notes.txt");
        std::fs::write(&attachment, "Synthetic notes")?;
        app.attachment = attachment.to_string_lossy().into_owned();
        app.run(Action::AddFile)?;
        assert_eq!(app.db.details(project)?.files[0].name, "notes.txt");

        app.settings_draft.organization = "Test organization".into();
        app.settings_draft.idle_minutes = 1;
        app.run(Action::SaveSettings)?;
        assert_eq!(app.db.settings()?.organization, "Test organization");
        assert_eq!(app.db.settings()?.idle_minutes, 1);

        app.run(Action::Start)?;
        assert!(app.run(Action::Archive).is_err());
        app.run(Action::Pause)?;
        app.run(Action::Resume)?;
        app.note = "Verified".into();
        app.run(Action::Stop)?;
        assert!(app.project().is_some_and(|p| p.completed));
        assert!(app.run(Action::Start).is_err());

        app.run(Action::Archive)?;
        assert!(app.project().is_none());
        app.run(Action::Select(project))?;
        assert!(app.project().is_some_and(|p| p.archived));
        let record = &app.db.details(project)?.sessions[0];
        assert_eq!(record.status, "Completed");
        assert_eq!(record.note, "Verified");

        app.run(Action::Export(FormatKind::Excel))?;
        let report = app
            .export
            .take()
            .expect("export worker started")
            .recv_timeout(Duration::from_secs(10))??;
        assert_eq!(
            report.extension().and_then(|suffix| suffix.to_str()),
            Some("xlsx")
        );
        assert!(std::fs::read(report)?.starts_with(b"PK\x03\x04"));

        let linked_file = app.db.details(project)?.files[0].id;
        app.run(Action::RemoveFile(linked_file))?;
        assert!(app.db.details(project)?.files.is_empty());
        assert!(attachment.is_file());
        app.run(Action::Backup)?;
        let backup = std::fs::read_dir(root.join("backups"))?
            .next()
            .expect("database backup was created")?
            .path();
        let backup = Database::open(&backup)?;
        assert_eq!(backup.details(project)?.sessions[0].note, "Verified");
        assert!(backup.projects()?[0].completed);
        Ok(())
    }
}
