use std::{path::Path, time::Duration};

use anyhow::{bail, Result};
use chrono::Local;
use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior::Immediate};

const OPEN: &str = "status IN ('Active','Paused','Idle')";

pub fn timestamp() -> String {
    Local::now().format("%Y-%m-%dT%H:%M:%S%.3f").to_string()
}

#[derive(Clone)]
pub struct Project {
    pub id: i64,
    pub name: String,
    pub description: String,
    pub exam: bool,
    pub completed: bool,
    pub archived: bool,
    pub seconds: i64,
}

pub struct Session {
    pub id: i64,
    pub start: String,
    pub end: String,
    pub seconds: i64,
    pub idle: i64,
    pub status: String,
    pub note: String,
}

#[derive(Clone, PartialEq, Eq)]
pub struct Window {
    pub app: String,
    pub title: String,
}

pub struct Activity {
    pub session: i64,
    pub window: Window,
    pub start: String,
    pub end: String,
    pub seconds: i64,
}

pub struct Attachment {
    pub id: i64,
    pub name: String,
    pub path: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Palette {
    #[default]
    Obsidian,
    Porcelain,
    Platinum,
}

impl Palette {
    pub const ALL: [Self; 3] = [Self::Obsidian, Self::Porcelain, Self::Platinum];

    pub fn name(self) -> &'static str {
        match self {
            Self::Obsidian => "Obsidian",
            Self::Porcelain => "Porcelain",
            Self::Platinum => "Platinum",
        }
    }

    pub fn from_setting(value: &str) -> Self {
        match value {
            "light" | "porcelain" => Self::Porcelain,
            "silver" | "platinum" => Self::Platinum,
            _ => Self::Obsidian,
        }
    }

    fn setting(self) -> &'static str {
        match self {
            Self::Obsidian => "dark",
            Self::Porcelain | Self::Platinum => "light",
        }
    }
}

#[derive(Clone)]
pub struct Settings {
    pub organization: String,
    pub name: String,
    pub idle_minutes: u64,
    pub record_activity: bool,
    pub palette: Palette,
    pub reduced_motion: Option<bool>,
}

pub struct Details {
    pub sessions: Vec<Session>,
    pub activity: Vec<Activity>,
    pub files: Vec<Attachment>,
}

#[derive(Clone, Copy)]
pub struct ActivityUpdate<'a> {
    pub id: i64,
    pub elapsed: i64,
    pub end: Option<&'a str>,
}

pub struct Checkpoint<'a> {
    pub id: i64,
    pub status: &'a str,
    pub elapsed: i64,
    pub idle: i64,
    pub at: &'a str,
    pub note: Option<&'a str>,
    pub finish_exam: bool,
    pub activity: Option<ActivityUpdate<'a>>,
}

pub struct Database(Connection);

impl Database {
    pub fn open(path: &Path) -> Result<Self> {
        let mut connection = Connection::open(path)?;
        connection.busy_timeout(Duration::from_secs(5))?;
        connection.pragma_update(None, "foreign_keys", true)?;
        let tx = connection.transaction_with_behavior(Immediate)?;
        tx.execute_batch(include_str!("schema.sql"))?;
        for (table, column, declaration) in [
            ("projects", "mode", "TEXT NOT NULL DEFAULT 'normal'"),
            ("projects", "exam_completed", "INTEGER NOT NULL DEFAULT 0"),
            ("sessions", "checkpoint_at", "TEXT"),
        ] {
            let exists: bool = tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM pragma_table_info(?1) WHERE name=?2)",
                [table, column],
                |row| row.get(0),
            )?;
            if !exists {
                tx.execute_batch(&format!(
                    "ALTER TABLE {table} ADD COLUMN {column} {declaration}"
                ))?;
            }
        }
        tx.execute("UPDATE projects SET mode='normal' WHERE mode IS NULL OR lower(mode) NOT IN ('normal','exam')", [])?;
        tx.execute(
            "UPDATE projects SET exam_completed=0 WHERE exam_completed IS NULL",
            [],
        )?;
        tx.execute(
            "INSERT OR IGNORE INTO task_types(id,name,created_at) VALUES(0,'General',?1)",
            [timestamp()],
        )?;
        tx.commit()?;
        Ok(Self(connection))
    }

    pub fn recover(&mut self) -> Result<usize> {
        let tx = self.0.transaction_with_behavior(Immediate)?;
        tx.execute(&format!(
            "UPDATE activity_logs AS a SET end_time=MAX(a.start_time,
                 (SELECT COALESCE(checkpoint_at,start_time) FROM sessions WHERE id=a.session_id)),
             duration_seconds=MAX(a.duration_seconds,0,COALESCE(CAST(ROUND(
                 (julianday((SELECT COALESCE(checkpoint_at,start_time) FROM sessions WHERE id=a.session_id))
                  - julianday(a.start_time))*86400) AS INTEGER),0))
             WHERE a.end_time IS NULL AND a.session_id IN (SELECT id FROM sessions WHERE {OPEN})"
        ), [])?;
        let count = tx.execute(
            &format!("UPDATE sessions SET status='Interrupted',end_time=COALESCE(checkpoint_at,start_time) WHERE {OPEN}"),
            [],
        )?;
        tx.commit()?;
        Ok(count)
    }

    pub fn projects(&self) -> Result<Vec<Project>> {
        let mut stmt = self.0.prepare(
            "SELECT p.id,p.name,COALESCE(p.description,''),lower(p.mode)='exam',p.exam_completed,
             NOT p.is_active,COALESCE(SUM(s.duration_seconds),0)
             FROM projects p LEFT JOIN sessions s ON s.project_id=p.id
             GROUP BY p.id ORDER BY p.name COLLATE NOCASE,p.id",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(Project {
                id: r.get(0)?,
                name: r.get(1)?,
                description: r.get(2)?,
                exam: r.get(3)?,
                completed: r.get(4)?,
                archived: r.get(5)?,
                seconds: r.get(6)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn add_project(&self, name: &str, description: &str, exam: bool) -> Result<i64> {
        let name = name.trim();
        if name.is_empty() {
            bail!("Enter a project name.");
        }
        let changed = self.0.execute(
            "INSERT INTO projects(name,description,mode,created_at) VALUES(?1,?2,?3,?4)
             ON CONFLICT(name) DO NOTHING",
            params![
                name,
                description.trim(),
                if exam { "exam" } else { "normal" },
                timestamp()
            ],
        )?;
        if changed == 0 {
            bail!("A project named {name} already exists.");
        }
        Ok(self.0.last_insert_rowid())
    }

    pub fn archive(&self, project: i64) -> Result<()> {
        let changed = self.0.execute(
            &format!(
                "UPDATE projects SET is_active=0,updated_at=?2 WHERE id=?1 AND is_active=1
                      AND NOT EXISTS(SELECT 1 FROM sessions WHERE project_id=?1 AND {OPEN})"
            ),
            params![project, timestamp()],
        )?;
        if changed != 1 {
            bail!("The project is already archived or has an unfinished session.");
        }
        Ok(())
    }

    pub fn finish_exam(&self, project: i64) -> Result<()> {
        let changed = self.0.execute(&format!(
            "UPDATE projects SET exam_completed=1,updated_at=?2
             WHERE id=?1 AND lower(mode)='exam' AND is_active=1 AND exam_completed=0
             AND EXISTS(SELECT 1 FROM sessions WHERE project_id=?1 AND status IN ('Completed','Interrupted'))
             AND NOT EXISTS(SELECT 1 FROM sessions WHERE project_id=?1 AND {OPEN})"
        ), params![project, timestamp()])?;
        if changed != 1 {
            bail!("This exam needs a finished session before it can be closed.");
        }
        Ok(())
    }

    pub fn start(&self, project: i64, start: &str, elapsed: i64) -> Result<i64> {
        let changed = self.0.execute(&format!(
            "INSERT INTO sessions(project_id,task_type_id,start_time,status,created_at,checkpoint_at,duration_seconds)
             SELECT id,(SELECT id FROM task_types WHERE id=0 OR name='General' ORDER BY id LIMIT 1),
                    ?2,'Active',?3,?3,?4 FROM projects
             WHERE id=?1 AND is_active=1 AND (lower(mode)!='exam' OR exam_completed=0)
             AND NOT EXISTS(SELECT 1 FROM sessions WHERE {OPEN})"
        ), params![project, start, timestamp(), elapsed])?;
        if changed != 1 {
            bail!("This project is unavailable or another session is unfinished.");
        }
        Ok(self.0.last_insert_rowid())
    }

    pub fn checkpoint(&mut self, update: &Checkpoint<'_>) -> Result<()> {
        let tx = self.0.transaction_with_behavior(Immediate)?;
        let changed = tx.execute(
            &format!(
            "UPDATE sessions SET status=?2,duration_seconds=?3,idle_seconds=?4,checkpoint_at=?5,
             is_auto_paused=?6,end_time=?7,note=COALESCE(?8,note) WHERE id=?1 AND {OPEN}"
        ),
            params![
                update.id,
                update.status,
                update.elapsed,
                update.idle,
                update.at,
                update.status == "Idle",
                update.note.map(|_| update.at),
                update.note
            ],
        )?;
        if changed != 1 {
            bail!("The session is no longer available.");
        }
        if update.finish_exam {
            let changed = tx.execute(
                "UPDATE projects SET exam_completed=1,updated_at=?2 WHERE lower(mode)='exam'
                 AND exam_completed=0 AND id=(SELECT project_id FROM sessions WHERE id=?1)",
                params![update.id, update.at],
            )?;
            if changed != 1 {
                bail!("This exam is no longer available.");
            }
        }
        if let Some(a) = update.activity {
            tx.execute(
                "UPDATE activity_logs SET duration_seconds=?2,end_time=MAX(start_time,?3) WHERE id=?1 AND end_time IS NULL",
                params![a.id, a.elapsed, a.end],
            )?;
        }
        if update.status == "Idle" {
            tx.execute(
                "UPDATE activity_logs SET end_time=MAX(start_time,?2),
                 duration_seconds=MIN(duration_seconds,MAX(0,CAST(ROUND(
                     (julianday(?2)-julianday(start_time))*86400) AS INTEGER)))
                 WHERE session_id=?1 AND end_time>?2",
                params![update.id, update.at],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn switch_window(
        &mut self,
        session: i64,
        old: Option<ActivityUpdate<'_>>,
        window: Option<&Window>,
        at: &str,
    ) -> Result<Option<i64>> {
        let tx = self.0.transaction_with_behavior(Immediate)?;
        if let Some(a) = old {
            tx.execute(
                "UPDATE activity_logs SET duration_seconds=?2,end_time=MAX(start_time,?3) WHERE id=?1 AND end_time IS NULL",
                params![a.id, a.elapsed, a.end],
            )?;
        }
        let next = if let Some(window) = window {
            tx.execute(
                "INSERT INTO activity_logs(session_id,app_name,process_name,window_title,start_time,created_at)
                 VALUES(?1,?2,?2,?3,?4,?4)",
                params![session, window.app, window.title, at],
            )?;
            Some(tx.last_insert_rowid())
        } else {
            None
        };
        tx.commit()?;
        Ok(next)
    }

    pub fn details(&self, project: i64) -> Result<Details> {
        let tx = self.0.unchecked_transaction()?;
        let sessions = {
            let mut stmt = tx.prepare(
                "SELECT id,start_time,COALESCE(end_time,''),duration_seconds,idle_seconds,status,COALESCE(note,'')
                 FROM sessions WHERE project_id=?1 ORDER BY start_time DESC,id DESC",
            )?;
            let rows = stmt.query_map([project], |r| {
                Ok(Session {
                    id: r.get(0)?,
                    start: r.get(1)?,
                    end: r.get(2)?,
                    seconds: r.get(3)?,
                    idle: r.get(4)?,
                    status: r.get(5)?,
                    note: r.get(6)?,
                })
            })?;
            rows.collect::<rusqlite::Result<_>>()?
        };
        let activity = {
            let mut stmt = tx.prepare(
                "SELECT a.session_id,COALESCE(NULLIF(a.app_name,''),a.process_name,'Unknown'),
                 COALESCE(NULLIF(a.window_title,''),a.website_domain,''),a.start_time,
                 COALESCE(a.end_time,''),a.duration_seconds
                 FROM activity_logs a JOIN sessions s ON s.id=a.session_id WHERE s.project_id=?1
                 ORDER BY a.start_time DESC,a.id DESC",
            )?;
            let rows = stmt.query_map([project], |r| {
                Ok(Activity {
                    session: r.get(0)?,
                    window: Window {
                        app: r.get(1)?,
                        title: r.get(2)?,
                    },
                    start: r.get(3)?,
                    end: r.get(4)?,
                    seconds: r.get(5)?,
                })
            })?;
            rows.collect::<rusqlite::Result<_>>()?
        };
        let files = {
            let mut stmt = tx.prepare(
                "SELECT id,file_name,file_path FROM project_files WHERE project_id=?1 ORDER BY id DESC",
            )?;
            let rows = stmt.query_map([project], |r| {
                Ok(Attachment {
                    id: r.get(0)?,
                    name: r.get(1)?,
                    path: r.get(2)?,
                })
            })?;
            rows.collect::<rusqlite::Result<_>>()?
        };
        tx.commit()?;
        Ok(Details {
            sessions,
            activity,
            files,
        })
    }

    pub fn add_file(&self, project: i64, path: &Path) -> Result<()> {
        if !path.is_absolute() || !path.is_file() {
            bail!("Enter the full path to an existing file.");
        }
        let name = path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("File");
        self.0.execute(
            "INSERT INTO project_files(project_id,file_name,file_path,created_at) VALUES(?1,?2,?3,?4)",
            params![project, name, path.to_string_lossy(), timestamp()],
        )?;
        Ok(())
    }

    pub fn remove_file(&self, id: i64) -> Result<()> {
        self.0
            .execute("DELETE FROM project_files WHERE id=?1", [id])?;
        Ok(())
    }

    pub fn settings(&self) -> Result<Settings> {
        let setting = |key: &str| -> Result<String> {
            Ok(self
                .0
                .query_row("SELECT value FROM settings WHERE key=?1", [key], |r| {
                    r.get(0)
                })
                .optional()?
                .unwrap_or_default())
        };
        let organization = setting("university_name")?;
        let theme = setting("theme")?;
        let palette = if theme == "light" && setting("wide_palette")? == "platinum" {
            Palette::Platinum
        } else {
            Palette::from_setting(&theme)
        };
        Ok(Settings {
            organization: if organization.trim().is_empty() {
                "Independent".into()
            } else {
                organization
            },
            name: setting("display_name")?,
            idle_minutes: setting("idle_timeout_minutes")?
                .parse::<u64>()
                .unwrap_or(10)
                .clamp(1, 120),
            record_activity: setting("record_activity")? == "1",
            palette,
            reduced_motion: match setting("reduced_motion")?.as_str() {
                "1" => Some(true),
                "0" => Some(false),
                _ => None,
            },
        })
    }

    pub fn save_settings(&mut self, settings: &Settings) -> Result<()> {
        let tx = self.0.transaction_with_behavior(Immediate)?;
        let at = timestamp();
        for (key, value) in [
            ("university_name", settings.organization.trim().to_owned()),
            ("display_name", settings.name.trim().to_owned()),
            ("idle_timeout_minutes", settings.idle_minutes.to_string()),
            (
                "record_activity",
                u8::from(settings.record_activity).to_string(),
            ),
            ("theme", settings.palette.setting().into()),
            (
                "wide_palette",
                if settings.palette == Palette::Platinum {
                    "platinum"
                } else {
                    ""
                }
                .into(),
            ),
            (
                "reduced_motion",
                match settings.reduced_motion {
                    Some(true) => "1",
                    Some(false) => "0",
                    None => "",
                }
                .into(),
            ),
            ("onboarding_complete", "1".into()),
        ] {
            tx.execute(
                "INSERT INTO settings(key,value,updated_at) VALUES(?1,?2,?3)
                 ON CONFLICT(key) DO UPDATE SET value=excluded.value,updated_at=excluded.updated_at",
                params![key, value, at],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn backup(&self, path: &Path) -> Result<()> {
        self.0.backup(rusqlite::DatabaseName::Main, path, None)?;
        Ok(())
    }
}
