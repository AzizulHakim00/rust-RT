use std::{
    collections::{HashMap, VecDeque},
    path::PathBuf,
    sync::mpsc,
};

use eframe::egui::{self, pos2, vec2, Color32, Rect, Stroke, StrokeKind, TextureHandle};

use crate::platform::{self, IconSource};

use super::{
    theme::{rgb, Colors},
    widgets::Glyph,
};

const LIMIT: usize = 96;
const SIZE: usize = 32;

#[derive(Clone, Hash, PartialEq, Eq)]
enum Identity {
    Exe(PathBuf),
    Historical(String),
}

struct Request {
    key: Identity,
    app: String,
    source: Option<IconSource>,
    context: egui::Context,
}

enum Entry {
    Pending,
    Ready(Option<TextureHandle>),
}

type Pixels = (Identity, Option<Vec<u8>>);

pub(super) struct Icons {
    input: mpsc::SyncSender<Request>,
    output: mpsc::Receiver<Pixels>,
    entries: HashMap<Identity, Entry>,
    order: VecDeque<Identity>,
    hints: HashMap<String, IconSource>,
}

impl Icons {
    pub fn new() -> Self {
        let (input, demands) = mpsc::sync_channel::<Request>(16);
        let (answers, output) = mpsc::channel();
        std::thread::spawn(move || {
            platform::icon_worker(|| {
                for Request {
                    key,
                    app,
                    source,
                    context,
                } in demands
                {
                    let pixels = platform::load_icon(&app, source.as_ref());
                    if answers.send((key, pixels)).is_err() {
                        break;
                    }
                    context.request_repaint();
                }
            })
        });
        Self {
            input,
            output,
            entries: HashMap::new(),
            order: VecDeque::new(),
            hints: HashMap::new(),
        }
    }

    pub fn observe(&mut self, app: &str, source: IconSource) {
        if self.hints.len() >= LIMIT && !self.hints.contains_key(app) {
            self.hints.clear();
        }
        self.hints.insert(app.into(), source);
    }

    pub fn update(&mut self, ctx: &egui::Context) {
        for (key, pixels) in self.output.try_iter() {
            if let Some(entry) = self.entries.get_mut(&key) {
                let texture = pixels
                    .filter(|rgba| rgba.len() == SIZE * SIZE * 4)
                    .map(|rgba| {
                        ctx.load_texture(
                            "Installed app icon",
                            egui::ColorImage::from_rgba_unmultiplied([SIZE, SIZE], &rgba),
                            egui::TextureOptions::LINEAR,
                        )
                    });
                *entry = Entry::Ready(texture);
            }
        }
    }

    pub fn paint(&mut self, ui: &egui::Ui, at: Rect, app: &str, colors: Colors) {
        ui.painter().rect(
            at,
            8,
            colors.raised,
            Stroke::new(1.0_f32, colors.border),
            StrokeKind::Inside,
        );
        let hint = self.hints.get(app);
        let key = hint
            .and_then(|positive| positive.path.clone())
            .map_or_else(|| Identity::Historical(app.to_owned()), Identity::Exe);
        if let Some(Entry::Ready(Some(image))) = self.entries.get(&key) {
            ui.painter().image(
                image.id(),
                Rect::from_center_size(at.center(), vec2(25.0, 25.0)),
                Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                Color32::WHITE,
            );
            return;
        }
        if !self.entries.contains_key(&key)
            && self
                .input
                .try_send(Request {
                    key: key.clone(),
                    app: app.into(),
                    source: hint.cloned(),
                    context: ui.ctx().clone(),
                })
                .is_ok()
        {
            if self.entries.len() >= LIMIT {
                if let Some(old) = self.order.pop_front() {
                    self.entries.remove(&old);
                }
            }
            self.order.push_back(key.clone());
            self.entries.insert(key, Entry::Pending);
        }
        Glyph::Window.draw(ui.painter(), at.center(), 18.0, colors.muted);
    }
}

pub(super) fn name(app: &str) -> &str {
    match app.trim_end_matches(".exe").to_ascii_lowercase().as_str() {
        "chatgpt" => "ChatGPT",
        "chrome" => "Chrome",
        "msedge" => "Microsoft Edge",
        "code" => "VS Code",
        "notepad" => "Notepad",
        "windowsterminal" | "wt" => "Windows Terminal",
        "explorer" => "File Explorer",
        "winword" => "Word",
        "excel" => "Excel",
        "powerpnt" => "PowerPoint",
        "powershell" | "pwsh" => "PowerShell",
        "cmd" => "Command Prompt",
        _ => app,
    }
}

pub(super) fn usage_color(app: &str) -> Color32 {
    let colors = [
        rgb(0x73bba6),
        rgb(0x63a0db),
        rgb(0xd6af66),
        rgb(0x8faee0),
        rgb(0x9c9fa6),
        rgb(0xaa92be),
    ];
    match app.trim_end_matches(".exe").to_ascii_lowercase().as_str() {
        "chatgpt" => colors[0],
        "code" => colors[1],
        "chrome" => colors[2],
        "notepad" => colors[3],
        "windowsterminal" | "wt" => colors[4],
        _ => {
            colors[app.as_bytes().iter().fold(0usize, |sum, next| {
                sum.wrapping_mul(31).wrapping_add(usize::from(*next))
            }) % colors.len()]
        }
    }
}
