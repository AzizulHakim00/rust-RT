#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod app;
mod database;
mod platform;
mod recorder;
mod reports;
mod timer;

#[cfg(test)]
mod tests;

use std::{
    env,
    fs::{self, OpenOptions},
    path::PathBuf,
};

use anyhow::{anyhow, bail, Context, Result};
use app::TrackerApp;
use database::Database;

fn main() {
    let smoke = env::args_os().any(|arg| arg == "--self-test");
    let result = if smoke { self_test() } else { run() };
    if let Err(error) = result {
        eprintln!("{error:#}");
        if !smoke {
            platform::show_error(&format!("{error:#}"));
        }
        std::process::exit(1);
    }
}

fn run() -> Result<()> {
    let directory = env::var_os("RAJON_RUST_DATA_DIR")
        .map(PathBuf::from)
        .or_else(|| {
            env::var_os("LOCALAPPDATA").map(|base| PathBuf::from(base).join("Rajon Tracker Rust"))
        })
        .or_else(|| {
            env::var_os("XDG_DATA_HOME").map(|base| PathBuf::from(base).join("rajon-tracker"))
        })
        .or_else(|| {
            env::var_os("HOME").map(|base| PathBuf::from(base).join(".local/share/rajon-tracker"))
        })
        .context("Could not locate a local application data directory")?;
    fs::create_dir_all(&directory)?;
    let lock = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(directory.join("instance.rust-lock"))?;
    fs2::FileExt::try_lock_exclusive(&lock)
        .context("Rajon Tracker is already using this data directory")?;

    let db = Database::open(&directory.join("rajon_tracker.db"))
        .context("Could not open Rajon Tracker's database")?;
    let app = TrackerApp::new(db, directory)?;
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_inner_size([1200.0, 720.0])
            .with_min_inner_size([1000.0, 600.0]),
        ..Default::default()
    };
    eframe::run_native(
        "Rajon Tracker",
        options,
        Box::new(|cc| {
            app.style(&cc.egui_ctx);
            Ok(Box::new(app))
        }),
    )
    .map_err(|error| anyhow!("Could not open the desktop dashboard: {error}"))?;
    drop(lock);
    Ok(())
}

fn self_test() -> Result<()> {
    let directory = tempfile::tempdir()?;
    let mut db = Database::open(&directory.path().join("rajon_tracker.db"))?;
    let project = db.add_project("Startup check", "Isolated smoke test", false)?;
    let mut timer = timer::Timer::start(&db, project, "")?;
    timer.pause(&mut db, None)?;
    timer.resume(&mut db)?;
    timer.finish(&mut db, "Verification", false)?;
    let details = db.details(project)?;
    if details.sessions.len() != 1 || details.sessions[0].status != "Completed" {
        bail!("Session completion failed");
    }
    let project = db.projects()?.remove(0);
    let settings = db.settings()?;
    for kind in [reports::FormatKind::Excel, reports::FormatKind::Pdf] {
        let report = reports::save(directory.path(), &project, &settings, &details, kind)?;
        if fs::metadata(report)?.len() == 0 {
            bail!("Report was empty");
        }
    }
    Ok(())
}
