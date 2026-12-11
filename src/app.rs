mod dashboard;
mod digital;
mod icons;
mod inspector;
mod overlays;
mod theme;
mod widgets;

use std::{
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver, TryRecvError},
    thread,
    time::{Duration, Instant},
};

use anyhow::{anyhow, Result};
use eframe::egui;

use dashboard::Wide;
use widgets::Controls;

use crate::{
    database::{Database, Details, Project, Settings},
    platform,
    recorder::{self, Recorder},
    reports::{self, FormatKind},
    timer::Timer,
};

#[derive(Clone, Copy)]
enum Dialog {
    Project,
    Start,
    Stop,
    Exam,
    ProjectOptions,
    LinkFile,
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
    wide: Wide,
    window_title: &'static str,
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
        let wide = Wide::new(settings.palette);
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
            wide,
            window_title: "",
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
        theme::install_fonts(ctx);
        theme::Colors::for_palette(self.settings.palette).set_style(
            ctx,
            self.settings.palette == crate::database::Palette::Obsidian,
        );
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
        let foreground = foreground.map(|foreground| {
            self.wide
                .icons
                .observe(&foreground.window.app, foreground.icon);
            foreground.window
        });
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
                self.wide.tab = inspector::Tab::Apps;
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
                if self.capture.is_some() || self.closing {
                    anyhow::bail!("Wait for the current recording to finish saving.");
                }
                if let Some(timer) = self
                    .timer
                    .as_ref()
                    .filter(|t| t.running() && Some(t.project) == self.selected)
                {
                    self.capture = Some(Recorder::start(
                        &self.directory.join("recordings"),
                        timer.id,
                    )?);
                } else {
                    anyhow::bail!("Start or resume the selected session before recording.");
                }
            }
            Action::StopRecording => self.stop_capture(),
            Action::Export(kind) => {
                if self.export.is_some() {
                    anyhow::bail!("Wait for the current report to finish saving.");
                }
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
}

impl eframe::App for TrackerApp {
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        self.background();
        let title = match self.capture.as_ref() {
            Some(capture) if capture.saving() => "Rajon Tracker — Saving video",
            Some(_) => "Rajon Tracker — Recording",
            None => "Rajon Tracker — Rust Edition",
        };
        if self.window_title != title {
            self.window_title = title;
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title.into()));
        }

        if self.closing && self.capture.is_none() && self.export.is_none() {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        }
        let reduced = self.reduced_motion();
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
                    self.warn(anyhow!("Finish the exam before closing Rajon Tracker."));
                } else if !matches!(self.dialog, Some(Dialog::Close)) {
                    if self.wide.settings {
                        self.close_drawer(ctx, true);
                    }
                    self.note.clear();
                    self.open_dialog(ctx, Dialog::Close, None);
                }
            } else {
                self.stop_capture();
                self.closing = true;
            }
        }

        let palette = if self.wide.settings {
            self.settings_draft.palette
        } else {
            self.settings.palette
        };
        let ctl = Controls {
            colors: self.wide.theme.update(ctx, palette, reduced),
            reduced,
        };
        let dashboard = self.wide_dashboard(ctx, &ctl);
        let dialog = self.dialogs(ctx, &ctl);
        let drawer = self.settings_drawer(ctx, &ctl);
        let overlay_action = dialog.or(drawer);
        let from_overlay = overlay_action.is_some();
        if let Some(action) = overlay_action.or(dashboard) {
            let keep_overlay = matches!(&action, Action::Backup | Action::Reveal(_));
            let saving_settings = matches!(&action, Action::SaveSettings);
            let changed_project = matches!(
                &action,
                Action::Select(_) | Action::AddProject | Action::Archive
            );
            self.notice = None;
            if let Err(error) = self.run(action) {
                self.warn(error);
            } else {
                if self.dialog.is_some() && !keep_overlay {
                    self.close_dialog(ctx, reduced);
                }
                if saving_settings {
                    self.close_drawer(ctx, reduced);
                }
                if changed_project {
                    self.wide.selected_at = ctx.input(|i| i.time);
                }
            }
            if from_overlay {
                self.wide.overlay_notice = self.notice.clone();
            }
        }

        if self.timer.as_ref().is_some_and(Timer::running)
            || self.capture.is_some()
            || self.export.is_some()
        {
            ctx.request_repaint_after(recorder::POLL);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opening_a_new_dialog_clears_only_the_previous_inline_notice() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let db = Database::open(&directory.path().join("rajon_tracker.db"))?;
        let mut app = TrackerApp::new(db, directory.path().to_owned())?;
        app.warn(anyhow!("Could not start FFmpeg."));
        app.wide.overlay_notice = app.notice.clone();

        app.open_dialog(&egui::Context::default(), Dialog::Close, None);

        assert!(app.wide.overlay_notice.is_none());
        assert_eq!(app.notice, Some(("Could not start FFmpeg.".into(), true)));
        Ok(())
    }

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
