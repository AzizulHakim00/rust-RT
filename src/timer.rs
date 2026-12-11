use std::time::{Duration, Instant};

use anyhow::{bail, Result};
use chrono::{Local, NaiveDateTime};

use crate::database::{timestamp, ActivityUpdate, Checkpoint, Database, Window};

const SAVE_EVERY: Duration = Duration::from_secs(5);

struct Segment {
    id: i64,
    window: Window,
    since: Instant,
}

pub struct Timer {
    pub id: i64,
    pub project: i64,
    base: Duration,
    running_since: Option<Instant>,
    idle_since: Option<Instant>,
    idle: Duration,
    saved: Instant,
    segment: Option<Segment>,
}

impl Timer {
    pub fn start(db: &Database, project: i64, custom_start: &str) -> Result<Self> {
        let (start, base) = if custom_start.trim().is_empty() {
            (timestamp(), Duration::ZERO)
        } else {
            let start = NaiveDateTime::parse_from_str(custom_start.trim(), "%Y-%m-%d %H:%M")
                .map_err(|_| anyhow::anyhow!("Use YYYY-MM-DD HH:MM for the start time."))?;
            let elapsed = (Local::now().naive_local() - start)
                .to_std()
                .map_err(|_| anyhow::anyhow!("The start time must be in the past."))?;
            (start.format("%Y-%m-%dT%H:%M:%S%.3f").to_string(), elapsed)
        };
        let id = db.start(project, &start, base.as_secs() as i64)?;
        let now = Instant::now();
        Ok(Self {
            id,
            project,
            base,
            running_since: Some(now),
            idle_since: None,
            idle: Duration::ZERO,
            saved: now,
            segment: None,
        })
    }

    pub fn running(&self) -> bool {
        self.running_since.is_some()
    }

    pub fn status(&self) -> &'static str {
        if self.running() {
            "Active"
        } else if self.idle_since.is_some() {
            "Idle"
        } else {
            "Paused"
        }
    }

    pub fn elapsed(&self) -> i64 {
        self.duration_at(Instant::now()).as_secs() as i64
    }

    pub fn checkpoint_progress(&self) -> f32 {
        self.saved
            .elapsed()
            .as_secs_f32()
            .min(SAVE_EVERY.as_secs_f32())
    }

    fn duration_at(&self, now: Instant) -> Duration {
        self.base
            + self
                .running_since
                .map_or(Duration::ZERO, |since| now.saturating_duration_since(since))
    }

    pub fn foreground(&self) -> Option<&Window> {
        self.segment.as_ref().map(|segment| &segment.window)
    }

    pub fn sample(&mut self, db: &mut Database, window: Option<Window>) -> Result<()> {
        if window.as_ref() == self.foreground() {
            return Ok(());
        }
        let now = Instant::now();
        let at = timestamp();
        let current = self.activity_update(now, Some(&at));
        let id = db.switch_window(self.id, current, window.as_ref(), &at)?;
        self.segment = id.zip(window).map(|(id, window)| Segment {
            id,
            window,
            since: now,
        });
        Ok(())
    }

    fn activity_update<'a>(
        &self,
        now: Instant,
        end: Option<&'a str>,
    ) -> Option<ActivityUpdate<'a>> {
        self.segment.as_ref().map(|segment| ActivityUpdate {
            id: segment.id,
            elapsed: now.saturating_duration_since(segment.since).as_secs() as i64,
            end,
        })
    }

    pub fn checkpoint(&mut self, db: &mut Database, force: bool) -> Result<bool> {
        let now = Instant::now();
        if !force && (!self.running() || now.duration_since(self.saved) < SAVE_EVERY) {
            return Ok(false);
        }
        let at = timestamp();
        db.checkpoint(&Checkpoint {
            id: self.id,
            status: self.status(),
            elapsed: self.duration_at(now).as_secs() as i64,
            idle: self.idle_at(now).as_secs() as i64,
            at: &at,
            note: None,
            finish_exam: false,
            activity: self.activity_update(now, None),
        })?;
        self.saved = now;
        Ok(true)
    }

    fn idle_at(&self, now: Instant) -> Duration {
        self.idle
            + self
                .idle_since
                .map_or(Duration::ZERO, |since| now.saturating_duration_since(since))
    }

    pub fn pause(&mut self, db: &mut Database, late: Option<Duration>) -> Result<()> {
        let Some(since) = self.running_since else {
            bail!("The timer is already paused.");
        };
        let now = Instant::now();
        let late_by = late.unwrap_or_default().min(now.duration_since(since));
        let stop = now - late_by;
        let elapsed = self.duration_at(stop);
        let at = (Local::now() - chrono::Duration::from_std(late_by)?)
            .format("%Y-%m-%dT%H:%M:%S%.3f")
            .to_string();
        let activity = self.activity_update(stop, Some(&at));
        db.checkpoint(&Checkpoint {
            id: self.id,
            status: if late.is_some() { "Idle" } else { "Paused" },
            elapsed: elapsed.as_secs() as i64,
            idle: (self.idle + late_by).as_secs() as i64,
            at: &at,
            note: None,
            finish_exam: false,
            activity,
        })?;
        self.base = elapsed;
        self.running_since = None;
        self.idle_since = late.map(|_| stop);
        self.segment = None;
        Ok(())
    }

    pub fn resume(&mut self, db: &mut Database) -> Result<()> {
        if self.running() {
            bail!("The timer is already running.");
        }
        let now = Instant::now();
        let idle = self.idle_at(now);
        let at = timestamp();
        db.checkpoint(&Checkpoint {
            id: self.id,
            status: "Active",
            elapsed: self.base.as_secs() as i64,
            idle: idle.as_secs() as i64,
            at: &at,
            note: None,
            finish_exam: false,
            activity: None,
        })?;
        self.running_since = Some(now);
        self.idle_since = None;
        self.idle = idle;
        self.saved = now;
        Ok(())
    }

    pub fn finish(&self, db: &mut Database, note: &str, exam: bool) -> Result<()> {
        let now = Instant::now();
        let at = timestamp();
        db.checkpoint(&Checkpoint {
            id: self.id,
            status: "Completed",
            elapsed: self.duration_at(now).as_secs() as i64,
            idle: self.idle_at(now).as_secs() as i64,
            at: &at,
            note: Some(note.trim()),
            finish_exam: exam,
            activity: self.activity_update(now, Some(&at)),
        })
    }
}

pub fn clock(seconds: i64) -> String {
    let seconds = seconds.max(0);
    format!(
        "{:02}:{:02}:{:02}",
        seconds / 3600,
        seconds % 3600 / 60,
        seconds % 60
    )
}
