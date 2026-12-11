use eframe::egui::{self, Color32, FontData, FontFamily, FontId, Id, Stroke, Vec2};

use crate::database::Palette;

#[derive(Clone, Copy)]
pub(super) struct Colors {
    pub background: Color32,
    pub chrome: Color32,
    pub sidebar: Color32,
    pub surface: Color32,
    pub raised: Color32,
    pub border: Color32,
    pub text: Color32,
    pub muted: Color32,
    pub accent: Color32,
    pub selected: Color32,
    pub primary: Color32,
    pub on_primary: Color32,
    pub active: Color32,
    pub error: Color32,
}

pub(super) const fn rgb(value: u32) -> Color32 {
    Color32::from_rgb((value >> 16) as u8, (value >> 8) as u8, value as u8)
}

impl Colors {
    pub fn for_palette(palette: Palette) -> Self {
        let values = match palette {
            Palette::Obsidian => [
                0x151517, 0x202022, 0x1b1b1d, 0x222225, 0x2c2c30, 0x37373b, 0xf2f0ec, 0x9b9b9e,
                0xd8bf9b, 0x37312b, 0xe6d5bc, 0x29241c, 0x83c9a6, 0xef8b8b,
            ],
            Palette::Porcelain => [
                0xf4f3ef, 0xe8e6e1, 0xeceae6, 0xfffefa, 0xeeece7, 0xdad7cf, 0x282a26, 0x72746e,
                0xa36845, 0xe8ded2, 0x2d302c, 0xffffff, 0x297b59, 0xbd4545,
            ],
            Palette::Platinum => [
                0xeef0f5, 0xe1e4eb, 0xe8eaf0, 0xfafbfe, 0xe8ebf1, 0xd5d9e3, 0x272a37, 0x6b7182,
                0x675991, 0xe0dced, 0x353344, 0xffffff, 0x28775c, 0xbd4545,
            ],
        };
        Self::from_values(values.map(rgb))
    }

    fn values(self) -> [Color32; 14] {
        [
            self.background,
            self.chrome,
            self.sidebar,
            self.surface,
            self.raised,
            self.border,
            self.text,
            self.muted,
            self.accent,
            self.selected,
            self.primary,
            self.on_primary,
            self.active,
            self.error,
        ]
    }

    fn from_values(
        [background, chrome, sidebar, surface, raised, border, text, muted, accent, selected, primary, on_primary, active, error]: [Color32; 14],
    ) -> Self {
        Self {
            background,
            chrome,
            sidebar,
            surface,
            raised,
            border,
            text,
            muted,
            accent,
            selected,
            primary,
            on_primary,
            active,
            error,
        }
    }

    pub fn mix(self, target: Self, amount: f32) -> Self {
        let target = target.values();
        Self::from_values(std::array::from_fn(|i| {
            tint(self.values()[i], target[i], amount)
        }))
    }

    pub fn set_style(self, ctx: &egui::Context, dark: bool) {
        let mut style = (*ctx.style()).clone();
        let mut visuals = if dark {
            egui::Visuals::dark()
        } else {
            egui::Visuals::light()
        };
        visuals.override_text_color = Some(self.text);
        visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, self.muted);
        visuals.panel_fill = self.background;
        visuals.window_fill = self.surface;
        visuals.window_stroke = Stroke::new(1.0_f32, self.border);
        visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, self.border);
        visuals.faint_bg_color = self.raised;
        visuals.extreme_bg_color = self.background;
        visuals.error_fg_color = self.error;
        visuals.selection.bg_fill = self.selected;
        visuals.selection.stroke = Stroke::new(1.0_f32, self.accent);
        for widget in [
            &mut visuals.widgets.inactive,
            &mut visuals.widgets.hovered,
            &mut visuals.widgets.active,
        ] {
            widget.bg_fill = self.raised;
            widget.weak_bg_fill = self.raised;
            widget.fg_stroke = Stroke::new(1.0_f32, self.text);
            widget.bg_stroke = Stroke::new(1.0_f32, self.border);
            widget.corner_radius = 6.into();
            widget.expansion = 0.0;
        }
        visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, self.accent);
        style.visuals = visuals;
        style.spacing.item_spacing = Vec2::new(8.0, 0.0);
        style.spacing.button_padding = Vec2::new(10.0, 5.0);
        style.spacing.interact_size.y = 26.0;
        style.spacing.scroll.bar_width = 5.0;
        style.text_styles.insert(egui::TextStyle::Body, font(12.0));
        style
            .text_styles
            .insert(egui::TextStyle::Button, strong(12.0));
        ctx.set_style(style);
    }
}

pub(super) fn tint(a: Color32, b: Color32, t: f32) -> Color32 {
    let byte = |a: u8, b: u8| egui::lerp(f32::from(a)..=f32::from(b), t).round() as u8;
    Color32::from_rgb(byte(a.r(), b.r()), byte(a.g(), b.g()), byte(a.b(), b.b()))
}

pub(super) fn font(points: f32) -> FontId {
    FontId::proportional(points)
}
pub(super) fn strong(points: f32) -> FontId {
    FontId::new(points, FontFamily::Name("weight".into()))
}
pub(super) fn digits(points: f32) -> FontId {
    FontId::new(points, FontFamily::Name("clock".into()))
}

pub(super) fn install_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    let proportional = fonts.families[&FontFamily::Proportional].clone();
    let monospace = fonts.families[&FontFamily::Monospace].clone();
    if let Some(root) = std::env::var_os("WINDIR").map(std::path::PathBuf::from) {
        let root = root.join("Fonts");
        for (name, filenames) in [
            ("Segoe", &["SegoeUI-VF.ttf", "segoeui.ttf"][..]),
            ("Segoe semibold", &["seguisb.ttf", "segoeuib.ttf"][..]),
            ("Bahnschrift", &["bahnschrift.ttf"][..]),
            ("Nirmala UI", &["Nirmala.ttc", "Nirmala.ttf"][..]),
        ] {
            if let Some(data) = filenames
                .iter()
                .find_map(|name| std::fs::read(root.join(name)).ok())
            {
                fonts
                    .font_data
                    .insert(name.into(), FontData::from_owned(data).into());
            }
        }
    }
    let chain = |names: &[&str], fallback: Vec<String>| {
        names
            .iter()
            .filter(|name| fonts.font_data.contains_key(**name))
            .map(ToString::to_string)
            .chain(fallback)
            .collect::<Vec<_>>()
    };
    let regular = chain(&["Segoe", "Nirmala UI"], proportional.clone());
    let semibold = chain(&["Segoe semibold", "Segoe", "Nirmala UI"], proportional);
    let clock = chain(&["Bahnschrift", "Segoe"], monospace);
    fonts.families.insert(FontFamily::Proportional, regular);
    fonts
        .families
        .insert(FontFamily::Name("weight".into()), semibold);
    fonts
        .families
        .insert(FontFamily::Name("clock".into()), clock);
    ctx.set_fonts(fonts);
}

pub(super) struct Theme {
    from: Colors,
    target: Palette,
    changed: f64,
}

impl Theme {
    pub fn new(palette: Palette) -> Self {
        Self {
            from: Colors::for_palette(palette),
            target: palette,
            changed: -1.0,
        }
    }

    fn current(&self, time: f64, reduced: bool) -> Colors {
        self.from.mix(
            Colors::for_palette(self.target),
            if reduced {
                1.0
            } else {
                ease(((time - self.changed) / 0.30) as f32)
            },
        )
    }

    pub fn update(&mut self, ctx: &egui::Context, target: Palette, reduced: bool) -> Colors {
        let time = ctx.input(|input| input.time);
        if target != self.target {
            self.from = self.current(time, reduced);
            self.target = target;
            self.changed = time;
        }
        let colors = self.current(time, reduced);
        if !reduced && time - self.changed < 0.30 {
            ctx.request_repaint();
        }
        let applied = Id::new("wide-applied-theme");
        let marker = if reduced || time - self.changed >= 0.3 {
            -1.0
        } else {
            time
        };
        let state = (self.target, self.changed, marker);
        if ctx.data(|data| data.get_temp::<(Palette, f64, f64)>(applied)) != Some(state) {
            colors.set_style(ctx, target == Palette::Obsidian);
            ctx.data_mut(|data| data.insert_temp(applied, state));
        }
        colors
    }
}

pub(super) fn ease(t: f32) -> f32 {
    1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(3)
}

pub(super) fn approach(ctx: &egui::Context, id: Id, value: f32, time: f32, reduced: bool) -> f32 {
    if reduced {
        ctx.data_mut(|data| data.remove::<f32>(id));
        value
    } else {
        ctx.animate_value_with_time(id, value, time)
    }
}
