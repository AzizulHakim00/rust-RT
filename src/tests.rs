use std::{fs, path::Path};

use anyhow::Result;
use rusqlite::Connection;

use crate::{
    database::{Database, Window},
    reports::{self, FormatKind},
    timer::Timer,
};

#[test]
fn only_one_session_and_completed_exams_stay_closed() -> Result<()> {
    let directory = tempfile::tempdir()?;
    let path = directory.path().join("profile.db");
    let mut db = Database::open(&path)?;
    let other = Database::open(&path)?;
    let exam = db.add_project("Exam", "", true)?;
    let project = db.add_project("Research", "", false)?;
    let mut timer = Timer::start(&db, exam, "")?;
    assert!(Timer::start(&other, project, "").is_err());
    assert!(other.archive(exam).is_err());
    timer.pause(&mut db, None)?;
    assert_eq!(db.details(exam)?.sessions[0].status, "Paused");
    assert!(other.finish_exam(exam).is_err());
    timer.resume(&mut db)?;
    timer.finish(&mut db, "Reviewed", true)?;
    assert!(Timer::start(&other, exam, "").is_err());
    let session = &db.details(exam)?.sessions[0];
    assert_eq!(
        (session.status.as_str(), session.note.as_str()),
        ("Completed", "Reviewed")
    );
    db.archive(exam)?;
    assert_eq!(db.details(exam)?.sessions.len(), 1);
    Timer::start(&db, project, "")?.finish(&mut db, "", false)?;
    Ok(())
}

#[test]
fn activity_closes_at_pause_and_recovery_never_counts_downtime() -> Result<()> {
    let path = tempfile::tempdir()?;
    let file = path.path().join("profile.db");
    let mut db = Database::open(&file)?;
    let exam = db.add_project("Exam", "", true)?;
    let mut timer = Timer::start(&db, exam, "")?;
    let window = Window {
        app: "browser".into(),
        title: "ChatGPT".into(),
    };
    timer.sample(&mut db, Some(window.clone()))?;
    timer.sample(&mut db, Some(window.clone()))?;
    timer.pause(&mut db, None)?;
    assert_eq!(db.details(exam)?.activity.len(), 1);
    assert!(!db.details(exam)?.activity[0].end.is_empty());
    timer.resume(&mut db)?;
    timer.sample(&mut db, Some(window))?;
    timer.checkpoint(&mut db, true)?;
    drop(db);
    let mut db = Database::open(&file)?;
    assert_eq!(db.recover()?, 1);
    assert_eq!(db.recover()?, 0);
    let details = db.details(exam)?;
    assert_eq!(details.sessions[0].status, "Interrupted");
    assert!(details.activity.iter().all(|entry| !entry.end.is_empty()));
    assert_eq!(details.activity.len(), 2);
    assert!(!db.projects()?[0].completed);
    Timer::start(&db, exam, "")?.finish(&mut db, "", true)?;
    Ok(())
}

#[test]
fn legacy_database_migrates_without_losing_existing_rows() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("legacy.db");
    let schema = include_str!("schema.sql")
        .replace("\r\n", "\n")
        .replace("    mode TEXT NOT NULL DEFAULT 'normal',\n", "")
        .replace("    exam_completed INTEGER NOT NULL DEFAULT 0,\n", "")
        .replace(
            "    created_at TEXT NOT NULL,\n    checkpoint_at TEXT\n",
            "    created_at TEXT NOT NULL\n",
        );
    let old = Connection::open(&path)?;
    old.execute_batch(&schema)?;
    old.execute_batch(
        "INSERT INTO projects(id,name,created_at) VALUES(1,'Existing','2024-01-02');
         INSERT INTO task_types(id,name,created_at) VALUES(4,'General','2024-01-02');
         INSERT INTO sessions(id,project_id,task_type_id,start_time,status,duration_seconds,created_at)
           VALUES(2,1,4,'2024-01-02T10:00:00','Active',123,'2024-01-02T10:00:00');",
    )?;
    drop(old);
    let mut db = Database::open(&path)?;
    assert_eq!(db.recover()?, 1);
    assert_eq!(db.projects()?[0].seconds, 123);
    assert_eq!(db.details(1)?.sessions[0].end, "2024-01-02T10:00:00");
    Timer::start(&db, 1, "")?.finish(&mut db, "Ported", false)?;
    let backup = dir.path().join("backup.sqlite");
    db.backup(&backup)?;
    assert_eq!(Database::open(&backup)?.details(1)?.sessions.len(), 2);
    Ok(())
}

#[test]
fn exports_are_valid_and_each_gets_its_own_file() -> Result<()> {
    let directory = tempfile::tempdir()?;
    let mut db = Database::open(&directory.path().join("profile.db"))?;
    let id = db.add_project("=SUM(A1:A2)", "পরীক্ষা", false)?;
    Timer::start(&db, id, "")?.finish(&mut db, "=1+1", false)?;
    let project = db.projects()?.remove(0);
    let settings = db.settings()?;
    let details = db.details(id)?;
    let xlsx = reports::save(
        directory.path(),
        &project,
        &settings,
        &details,
        FormatKind::Excel,
    )?;
    let next = reports::save(
        directory.path(),
        &project,
        &settings,
        &details,
        FormatKind::Excel,
    )?;
    assert_ne!(xlsx, next);
    assert!(fs::read(&xlsx)?.starts_with(b"PK\x03\x04"));
    assert!(has_extension(&xlsx, "xlsx"));
    #[cfg(windows)]
    {
        let pdf = reports::save(
            directory.path(),
            &project,
            &settings,
            &details,
            FormatKind::Pdf,
        )?;
        assert!(fs::read(pdf)?.starts_with(b"%PDF-"));
    }
    Ok(())
}

fn has_extension(path: &Path, extension: &str) -> bool {
    path.extension().is_some_and(|value| value == extension)
}

#[test]
fn backdated_progress_is_saved_immediately_and_survives_idle_pause() -> Result<()> {
    let directory = tempfile::tempdir()?;
    let mut db = Database::open(&directory.path().join("profile.db"))?;
    let project = db.add_project("Timed work", "", false)?;
    let earlier = (chrono::Local::now().naive_local() - chrono::Duration::minutes(3))
        .format("%Y-%m-%d %H:%M")
        .to_string();
    let mut timer = Timer::start(&db, project, &earlier)?;
    let initial = db.details(project)?.sessions[0].seconds;
    assert!((180..240).contains(&initial));
    timer.pause(&mut db, Some(std::time::Duration::from_secs(600)))?;
    let sessions = db.details(project)?.sessions;
    assert_eq!(sessions[0].status, "Idle");
    assert_eq!(sessions[0].seconds, initial);
    timer.resume(&mut db)?;
    timer.finish(&mut db, "", false)?;
    assert_eq!(db.details(project)?.sessions[0].status, "Completed");
    Ok(())
}

#[test]
fn preferences_round_trip_legacy_themes_and_explicit_motion() -> Result<()> {
    use crate::database::Palette;
    let directory = tempfile::tempdir()?;
    let path = directory.path().join("profile.db");
    let mut db = Database::open(&path)?;
    let fresh = db.settings()?;
    assert_eq!(fresh.palette, Palette::Obsidian);
    assert_eq!(fresh.reduced_motion, None);
    assert!(!fresh.record_activity);

    let conn = Connection::open(&path)?;
    conn.execute(
        "INSERT INTO settings VALUES('theme', 'light', '2026-01-01T12:00:00')",
        [],
    )?;
    let mut draft = db.settings()?;
    assert_eq!(draft.palette, Palette::Porcelain);
    conn.execute(
        "INSERT INTO settings VALUES('wide_palette', 'platinum', '2026-01-01T12:00:00')",
        [],
    )?;
    assert_eq!(db.settings()?.palette, Palette::Platinum);
    conn.execute("DELETE FROM settings WHERE key='wide_palette'", [])?;
    draft.palette = Palette::Platinum;
    draft.reduced_motion = Some(true);
    assert_eq!(db.settings()?.palette, Palette::Porcelain);
    db.save_settings(&draft)?;
    drop(db);
    let mut db = Database::open(&path)?;
    assert_eq!(db.settings()?.palette, Palette::Platinum);
    assert_eq!(db.settings()?.reduced_motion, Some(true));
    for palette in Palette::ALL {
        draft.palette = palette;
        draft.reduced_motion = Some(false);
        db.save_settings(&draft)?;
        assert_eq!(Database::open(&path)?.settings()?.palette, palette);
    }
    assert_eq!(Palette::from_setting("platinum"), Palette::Platinum);
    assert_eq!(Palette::from_setting("a future value"), Palette::Obsidian);
    assert_eq!(db.settings()?.reduced_motion, Some(false));
    assert_eq!(crate::timer::clock(371_999), "103:19:59");
    Ok(())
}
