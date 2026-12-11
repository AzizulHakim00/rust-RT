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
    History,
    Activity,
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
            view: View::History,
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
        style.visuals = if self.settings.light_theme {
            egui::Visuals::light()
        } else {
            egui::Visuals::dark()
        };
        if self.settings.light_theme {
            style.visuals.panel_fill = Color32::from_rgb(244, 247, 249);
            style.visuals.faint_bg_color = Color32::from_rgb(230, 239, 241);
            style.visuals.selection.bg_fill = Color32::from_rgb(188, 222, 226);
        } else {
            style.visuals.panel_fill = Color32::from_rgb(19, 26, 34);
            style.visuals.window_fill = Color32::from_rgb(26, 36, 47);
            style.visuals.faint_bg_color = Color32::from_rgb(26, 36, 47);
            style.visuals.selection.bg_fill = Color32::from_rgb(35, 83, 86);
        }
        style.spacing.item_spacing = Vec2::new(9.0, 8.0);
        style.spacing.button_padding = Vec2::new(12.0, 7.0);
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
                self.view = View::History;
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

    fn navigation(&mut self, ctx: &egui::Context) -> Option<Action> {
        let mut action = None;
        egui::SidePanel::left("projects")
            .resizable(true)
            .default_width(272.0)
            .width_range(210.0..=320.0)
            .show(ctx, |ui| {
                ui.add_space(14.0);
                ui.horizontal(|ui| {
                    ui.heading(RichText::new("Rajon Tracker").strong().size(23.0));
                });
                if ui.button("Settings").clicked() {
                    self.settings_draft = self.settings.clone();
                    self.dialog = Some(Dialog::Settings);
                }
                ui.add_space(20.0);
                ui.horizontal(|ui| {
                    ui.heading("Projects");
                    if ui.button("+ New").clicked() {
                        self.dialog = Some(Dialog::Project);
                    }
                });
                ui.add(
                    egui::TextEdit::singleline(&mut self.query)
                        .hint_text("Search projects")
                        .desired_width(f32::INFINITY),
                );
                let was_showing = self.show_archived;
                ui.checkbox(&mut self.show_archived, "Show archived");
                if was_showing && !self.show_archived && self.project().is_some_and(|p| p.archived)
                {
                    self.selected = None;
                    self.details = None;
                }
                ui.separator();
                let query = self.query.trim().to_lowercase();
                egui::ScrollArea::vertical().show(ui, |ui| {
                    for p in self.projects.iter().filter(|p| {
                        (self.show_archived || !p.archived)
                            && (p.name.to_lowercase().contains(&query)
                                || p.description.to_lowercase().contains(&query))
                    }) {
                        ui.push_id(p.id, |ui| {
                            let live = self.timer.as_ref().filter(|t| t.project == p.id);
                            let label = format!(
                                "{}\n{}  ·  {}",
                                p.name,
                                mode(p),
                                live.map_or_else(|| clock(p.seconds), |t| t.status().to_owned())
                            );
                            if ui
                                .add_sized(
                                    [ui.available_width(), 48.0],
                                    egui::Button::new(label).selected(self.selected == Some(p.id)),
                                )
                                .clicked()
                            {
                                action = Some(Action::Select(p.id));
                            }
                        });
                    }
                });
            });
        action
    }

    fn dashboard(&mut self, ctx: &egui::Context) -> Option<Action> {
        let mut action = None;
        egui::CentralPanel::default().show(ctx, |ui| {
            if let Some(timer) = &self.timer {
                if Some(timer.project) != self.selected {
                    ui.horizontal(|ui| {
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
            let Some(project) = self.project().cloned() else {
                ui.add_space(30.0);
                ui.heading("Your time, by project");
                ui.label("Select a project or create one to start tracking.");
                if ui.button("New project").clicked() {
                    self.dialog = Some(Dialog::Project);
                }
                return;
            };
            ui.add_space(14.0);
            ui.label(RichText::new(mode(&project)).strong());
            ui.heading(RichText::new(&project.name).size(30.0).strong());
            if !project.description.is_empty() {
                ui.label(&project.description);
            }
            let active = self.timer.as_ref().filter(|t| t.project == project.id);
            ui.add_space(12.0);
            egui::Frame::new()
                .fill(ui.visuals().faint_bg_color)
                .corner_radius(10.0)
                .inner_margin(18.0)
                .show(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    ui.horizontal_wrapped(|ui| {
                        ui.vertical(|ui| {
                            ui.label(active.map_or("Project total", Timer::status));
                            ui.label(
                                RichText::new(clock(
                                    active.map_or(project.seconds, Timer::elapsed),
                                ))
                                .monospace()
                                .size(36.0),
                            );
                        });
                        ui.add_space(14.0);
                        if let Some(timer) = active {
                            if timer.running() {
                                if ui.button("Pause").clicked() {
                                    action = Some(Action::Pause);
                                }
                            } else if ui.button("Resume").clicked() {
                                action = Some(Action::Resume);
                            }
                            if ui
                                .button(if project.exam { "Finish exam" } else { "Stop" })
                                .clicked()
                            {
                                self.note.clear();
                                self.dialog = Some(Dialog::Stop);
                            }
                            match &self.capture {
                                Some(capture) if capture.saving() => {
                                    ui.label("Saving video…");
                                }
                                Some(_) => {
                                    if ui
                                        .button(RichText::new("Stop recording").strong())
                                        .clicked()
                                    {
                                        action = Some(Action::StopRecording);
                                    }
                                }
                                None if timer.running()
                                    && cfg!(windows)
                                    && ui.button("Record screen").clicked() =>
                                {
                                    self.dialog = Some(Dialog::Recording);
                                }
                                None => {}
                            }
                        } else if !project.archived && !project.completed {
                            if ui
                                .add_enabled(
                                    self.timer.is_none(),
                                    egui::Button::new("Start session"),
                                )
                                .clicked()
                            {
                                self.custom_start.clear();
                                self.dialog = Some(Dialog::Start);
                            }
                            if project.exam
                                && self
                                    .details
                                    .as_ref()
                                    .is_some_and(|d| !d.sessions.is_empty())
                                && ui.button("Finish exam").clicked()
                            {
                                self.dialog = Some(Dialog::Exam);
                            }
                        }
                    });
                    if let Some(timer) = active {
                        if let Some(window) = timer.foreground() {
                            let title = format!("{}  ·  {}", window.app, window.title);
                            ui.add(egui::Label::new(title).truncate());
                        } else if !self.settings.record_activity {
                            ui.label("Foreground activity recording is off");
                        }
                    }
                });

            ui.horizontal_wrapped(|ui| {
                let ready = self.export.is_none();
                if ui
                    .add_enabled(ready, egui::Button::new("Export Excel"))
                    .clicked()
                {
                    action = Some(Action::Export(FormatKind::Excel));
                }
                if ui
                    .add_enabled(ready, egui::Button::new("Export PDF"))
                    .clicked()
                {
                    action = Some(Action::Export(FormatKind::Pdf));
                }
                for (label, folder) in [
                    ("Reports folder", "exports"),
                    ("Recordings folder", "recordings"),
                ] {
                    if ui.button(label).clicked() {
                        action = Some(Action::OpenFolder(folder));
                    }
                }
                if !project.archived && active.is_none() && ui.button("Archive").clicked() {
                    self.dialog = Some(Dialog::Archive);
                }
            });

            ui.add_space(10.0);
            ui.horizontal(|ui| {
                ui.selectable_value(&mut self.view, View::History, "Sessions");
                ui.selectable_value(&mut self.view, View::Activity, "Usage breakdown");
                ui.selectable_value(&mut self.view, View::Files, "Linked files");
            });
            ui.separator();
            if let Some(details) = &self.details {
                match self.view {
                    View::History => history(ui, details),
                    View::Activity => usage(ui, details),
                    View::Files => {
                        ui.horizontal(|ui| {
                            ui.add(
                                egui::TextEdit::singleline(&mut self.attachment)
                                    .hint_text("Full path to an existing file")
                                    .desired_width(300.0),
                            );
                            if ui.button("Link file").clicked() {
                                action = Some(Action::AddFile);
                            }
                        });
                        egui::ScrollArea::vertical().show(ui, |ui| {
                            for file in &details.files {
                                ui.push_id(file.id, |ui| {
                                    ui.horizontal(|ui| {
                                        if ui.button(&file.name).on_hover_text(&file.path).clicked()
                                        {
                                            action =
                                                Some(Action::Reveal(PathBuf::from(&file.path)));
                                        }
                                        if ui.small_button("Unlink").clicked() {
                                            action = Some(Action::RemoveFile(file.id));
                                        }
                                    });
                                });
                            }
                        });
                    }
                }
            }
        });
        action
    }

    fn modal(&mut self, ctx: &egui::Context) -> Option<Action> {
        let dialog = self.dialog?;
        let mut action = None;
        let mut close = false;
        egui::Modal::new(egui::Id::new("tracker-dialog")).show(ctx, |ui| {
            ui.set_width(390.0);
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
                    ui.checkbox(&mut self.settings_draft.light_theme, "Light theme");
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
        let navigation = self.navigation(ctx);
        let dashboard = self.dashboard(ctx);
        let modal = self.modal(ctx);
        if let Some(action) = modal.or(dashboard).or(navigation) {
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

fn history(ui: &mut egui::Ui, details: &Details) {
    if details.sessions.is_empty() {
        ui.label("No sessions yet.");
        return;
    }
    egui::ScrollArea::vertical()
        .id_salt("history")
        .show(ui, |ui| {
            for s in &details.sessions {
                ui.horizontal_wrapped(|ui| {
                    ui.strong(clock(s.seconds));
                    ui.label(&s.status);
                    ui.label(s.start.replacen('T', " ", 1));
                });
                if !s.note.is_empty() {
                    ui.label(&s.note);
                }
                ui.separator();
            }
        });
}

fn usage(ui: &mut egui::Ui, details: &Details) {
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
    egui::ScrollArea::vertical()
        .id_salt("activity")
        .show(ui, |ui| {
            for (app, seconds) in totals {
                ui.horizontal_wrapped(|ui| {
                    ui.strong(app);
                    ui.label(clock(seconds));
                });
            }
            ui.separator();
            for entry in &details.activity {
                let title = entry.window.title.to_lowercase();
                let ai = ["chatgpt", "claude", "gemini", "perplexity", "comet"]
                    .iter()
                    .any(|word| {
                        title.contains(word) || entry.window.app.to_lowercase().contains(word)
                    });
                ui.horizontal_wrapped(|ui| {
                    ui.strong(&entry.window.app);
                    ui.label(clock(entry.seconds));
                    if ai {
                        ui.label("AI-related");
                    }
                });
                ui.label(&entry.window.title);
                ui.separator();
            }
        });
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
