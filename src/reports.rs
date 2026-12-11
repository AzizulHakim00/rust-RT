use std::{
    fs,
    path::{Path, PathBuf},
};

use anyhow::{anyhow, Context, Result};
use chrono::Local;
use krilla::{
    geom::Point,
    page::PageSettings,
    text::{Font, TextDirection},
    Document,
};
use rust_xlsxwriter::{Format, Workbook, Worksheet};
use unicode_segmentation::UnicodeSegmentation;

use crate::{
    database::{Details, Project, Settings},
    timer::clock,
};

#[derive(Clone, Copy)]
pub enum FormatKind {
    Excel,
    Pdf,
}

pub fn save(
    dir: &Path,
    project: &Project,
    settings: &Settings,
    details: &Details,
    kind: FormatKind,
) -> Result<PathBuf> {
    fs::create_dir_all(dir)?;
    let suffix = match kind {
        FormatKind::Excel => ".xlsx",
        FormatKind::Pdf => ".pdf",
    };
    let prefix = format!(
        "Rajon-{}-{}-",
        project.id,
        Local::now().format("%Y%m%d-%H%M%S")
    );
    let target = tempfile::Builder::new()
        .prefix(&prefix)
        .suffix(".part")
        .tempfile_in(dir)?;
    let path = target.path().with_extension(&suffix[1..]);
    let result = match kind {
        FormatKind::Excel => excel(project, settings, details),
        FormatKind::Pdf => pdf(project, settings, details),
    }?;
    let mut target = target;
    use std::io::Write;
    target.write_all(&result)?;
    target.as_file().sync_all()?;
    target
        .persist_noclobber(&path)
        .map_err(|error| error.error)?;
    Ok(path)
}

fn text(sheet: &mut Worksheet, row: u32, col: u16, value: &str) -> Result<()> {
    // Explicit strings keep leading "=" and similar report data literal in Excel.
    let value: String = value.chars().take(32_767).collect();
    sheet.write_string(row, col, value)?;
    Ok(())
}

fn header(sheet: &mut Worksheet, names: &[&str]) -> Result<()> {
    let format = Format::new()
        .set_bold()
        .set_font_color("#FFFFFF")
        .set_background_color("#234D5A");
    for (col, name) in names.iter().enumerate() {
        sheet.write_string_with_format(0, col as u16, *name, &format)?;
    }
    sheet.set_freeze_panes(1, 0)?;
    Ok(())
}

fn excel(project: &Project, settings: &Settings, details: &Details) -> Result<Vec<u8>> {
    let mut book = Workbook::new();
    let sheet = book.add_worksheet().set_name("Overview")?;
    header(sheet, &["Field", "Value"])?;
    for (row, (key, value)) in [
        ("Project", project.name.as_str()),
        ("Description", &project.description),
        ("Organization", &settings.organization),
        ("Name", &settings.name),
        (
            "Time tracked",
            &clock(details.sessions.iter().map(|s| s.seconds).sum()),
        ),
    ]
    .into_iter()
    .enumerate()
    {
        text(sheet, row as u32 + 1, 0, key)?;
        text(sheet, row as u32 + 1, 1, value)?;
    }
    sheet.set_column_width(0, 20)?.set_column_width(1, 55)?;

    let sheet = book.add_worksheet().set_name("Sessions")?;
    header(
        sheet,
        &[
            "Session",
            "Started (local)",
            "Ended (local)",
            "Active seconds",
            "Idle seconds",
            "Status",
            "Note",
        ],
    )?;
    sheet
        .set_column_range_width(1, 2, 26)?
        .set_column_width(6, 60)?;
    for (row, s) in details.sessions.iter().enumerate() {
        let row = u32::try_from(row + 1)?;
        sheet.write_number(row, 0, s.id as f64)?;
        text(sheet, row, 1, &s.start)?;
        text(sheet, row, 2, &s.end)?;
        sheet
            .write_number(row, 3, s.seconds as f64)?
            .write_number(row, 4, s.idle as f64)?;
        text(sheet, row, 5, &s.status)?;
        text(sheet, row, 6, &s.note)?;
    }

    let sheet = book.add_worksheet().set_name("Activity")?;
    header(
        sheet,
        &[
            "Session",
            "App",
            "Window title",
            "Started (local)",
            "Ended (local)",
            "Seconds",
        ],
    )?;
    sheet
        .set_column_width(1, 25)?
        .set_column_width(2, 60)?
        .set_column_range_width(3, 4, 26)?;
    for (row, a) in details.activity.iter().enumerate() {
        let row = u32::try_from(row + 1)?;
        sheet.write_number(row, 0, a.session as f64)?;
        text(sheet, row, 1, &a.window.app)?;
        text(sheet, row, 2, &a.window.title)?;
        text(sheet, row, 3, &a.start)?;
        text(sheet, row, 4, &a.end)?;
        sheet.write_number(row, 5, a.seconds as f64)?;
    }
    Ok(book.save_to_buffer()?)
}

fn load_font(path: &Path) -> Option<Font> {
    Font::new(fs::read(path).ok()?.into(), 0)
}

fn append_times(lines: &mut Vec<String>, start: &str, end: &str) {
    lines.push(format!("Started  {}", start.replacen('T', " ", 1)));
    if !end.is_empty() {
        lines.push(format!("Ended    {}", end.replacen('T', " ", 1)));
    }
}

fn pdf(project: &Project, settings: &Settings, details: &Details) -> Result<Vec<u8>> {
    let windows_fonts = std::env::var_os("WINDIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Windows"))
        .join("Fonts");
    let primary = std::env::var_os("RAJON_TRACKER_PDF_FONT")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            if cfg!(windows) {
                windows_fonts.join("arial.ttf")
            } else {
                PathBuf::from("/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf")
            }
        });
    let font = load_font(&primary)
        .with_context(|| format!("Unable to load PDF font {}", primary.display()))?;
    let bangla = load_font(&windows_fonts.join("Nirmala.ttc")).unwrap_or_else(|| font.clone());
    let mut lines = vec![
        project.name.clone(),
        project.description.clone(),
        format!("Organization  {}", settings.organization),
        format!("Prepared for  {}", settings.name),
        format!(
            "Total time  {}",
            clock(details.sessions.iter().map(|s| s.seconds).sum())
        ),
        String::new(),
        "SESSION HISTORY".into(),
    ];
    if details.sessions.is_empty() {
        lines.push("No sessions yet.".into());
    }
    for session in &details.sessions {
        lines.push(format!(
            "#{}  {}   {}",
            session.id,
            session.status,
            clock(session.seconds)
        ));
        append_times(&mut lines, &session.start, &session.end);
        if !session.note.is_empty() {
            lines.push(format!("Note  {}", session.note));
        }
        lines.push(String::new());
    }
    lines.push("FOREGROUND ACTIVITY".into());
    if details.activity.is_empty() {
        lines.push("No foreground activity was recorded.".into());
    }
    for activity in &details.activity {
        lines.push(format!(
            "#{}  {}    {}",
            activity.session,
            activity.window.app,
            clock(activity.seconds)
        ));
        lines.push(activity.window.title.clone());
        append_times(&mut lines, &activity.start, &activity.end);
        lines.push(String::new());
    }

    let lines: Vec<_> = lines
        .iter()
        .flat_map(|line| {
            line.split('\n').flat_map(|line| {
                let graphemes: Vec<_> = line.graphemes(true).collect();
                if graphemes.is_empty() {
                    return vec![String::new()];
                }
                graphemes.chunks(52).map(|chunk| chunk.concat()).collect()
            })
        })
        .collect();
    let mut document = Document::new();
    for (index, lines) in lines.chunks(47).enumerate() {
        let mut page = document.start_page_with(PageSettings::new(595.0, 842.0));
        let mut surface = page.surface();
        surface.draw_text(
            Point::from_xy(42.0, 48.0),
            font.clone(),
            22.0,
            "Rajon Tracker",
            false,
            TextDirection::Auto,
        );
        surface.draw_text(
            Point::from_xy(42.0, 68.0),
            font.clone(),
            11.0,
            "Project usage report",
            false,
            TextDirection::Auto,
        );
        for (row, line) in lines.iter().enumerate() {
            let font = if line.chars().any(|c| ('\u{0980}'..='\u{09ff}').contains(&c)) {
                &bangla
            } else {
                &font
            };
            surface.draw_text(
                Point::from_xy(42.0, 100.0 + row as f32 * 15.0),
                font.clone(),
                10.0,
                &line.replace(['\r', '\t'], " "),
                false,
                TextDirection::Auto,
            );
        }
        surface.draw_text(
            Point::from_xy(42.0, 817.0),
            font.clone(),
            9.0,
            &format!("Page {}", index + 1),
            false,
            TextDirection::Auto,
        );
        surface.finish();
        page.finish();
    }
    document
        .finish()
        .map_err(|error| anyhow!("PDF generation failed: {error:?}"))
}
