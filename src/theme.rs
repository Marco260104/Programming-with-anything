//! Design tokens copied from the Electron stylesheets so the native window matches them.
//! Sizes are CSS pixels: egui points map 1:1 to CSS pixels at the system scale factor.

use eframe::egui::{
    self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Stroke, TextStyle,
};
use std::sync::Arc;

/// `--text-scale` from frontend/styles/foundation.css.
pub const TEXT_SCALE: f32 = 1.15;

pub const fn px(css: f32) -> f32 {
    css * TEXT_SCALE
}

pub const TOPBAR_HEIGHT: f32 = 36.0;
pub const SIDEBAR_WIDTH: f32 = 230.0;
pub const RIGHT_PANEL_WIDTH: f32 = 340.0;
pub const ICON: f32 = 17.0;
pub const R_XS: u8 = 6;
pub const R_SM: u8 = 8;
pub const R_MD: u8 = 10;
pub const R_LG: u8 = 14;
pub const COMPOSER_RADIUS: u8 = 22;
pub const COMPOSER_MAX_WIDTH: f32 = 860.0;

/// One theme's colors. Names follow the CSS custom properties.
#[derive(Clone, Copy, Debug)]
pub struct Palette {
    pub dark: bool,
    pub page: Color32,
    pub card: Color32,
    pub popover: Color32,
    pub ink: Color32,
    pub soft: Color32,
    pub faint: Color32,
    pub line: Color32,
    pub hover: Color32,
    pub sunk: Color32,
    pub edge: Color32,
    pub raise: Color32,
    pub accent: Color32,
    pub accent_wash: Color32,
    pub accent_edge: Color32,
    pub green: Color32,
    pub green_wash: Color32,
    pub green_line: Color32,
    pub red: Color32,
    pub red_wash: Color32,
    pub red_line: Color32,
    pub telegram: Color32,
}

const fn hex(rgb: u32) -> Color32 {
    Color32::from_rgb((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8)
}

/// frontend/styles/programming-with-anything/foundation-and-providers.css, dark.
pub const DARK: Palette = Palette {
    dark: true,
    page: hex(0x171717),
    card: hex(0x202020),
    popover: hex(0x262626),
    ink: hex(0xf4f4f5),
    soft: hex(0xc4c4c7),
    faint: hex(0xa1a1aa),
    line: hex(0x303033),
    hover: hex(0x29292d),
    sunk: hex(0x111112),
    edge: hex(0x3f3f46),
    raise: hex(0x29292d),
    accent: hex(0xd4d4d8),
    accent_wash: hex(0x2b2b2f),
    accent_edge: hex(0x62626a),
    green: hex(0x6fbf8f),
    green_wash: hex(0x163024),
    green_line: hex(0x3d6b52),
    red: hex(0xffb4a8),
    red_wash: hex(0x5a221c),
    red_line: hex(0xc45a4a),
    telegram: hex(0x2aabee),
};

/// frontend/styles/foundation.css plus the light skin overrides.
pub const LIGHT: Palette = Palette {
    dark: false,
    page: hex(0xf4f4f5),
    card: hex(0xfafafa),
    popover: hex(0xffffff),
    ink: hex(0x18181b),
    soft: hex(0x52525b),
    faint: hex(0x71717a),
    line: hex(0xe4e4e7),
    hover: hex(0xededee),
    sunk: hex(0xe9e9eb),
    edge: hex(0xd4d4d8),
    raise: hex(0xffffff),
    accent: hex(0x52525b),
    accent_wash: hex(0xf0f0f1),
    accent_edge: hex(0xb7b7bd),
    green: hex(0x2a7a52),
    green_wash: hex(0xe8f4ec),
    green_line: hex(0xc5dfd0),
    red: hex(0xb42318),
    red_wash: hex(0xffe8e1),
    red_line: hex(0xf0a090),
    telegram: hex(0x2aabee),
};

impl Palette {
    /// `color-mix(in srgb, a p%, b)`.
    pub fn mix(a: Color32, b: Color32, p: f32) -> Color32 {
        let t = p.clamp(0.0, 1.0);
        let lerp = |x: u8, y: u8| (x as f32 * t + y as f32 * (1.0 - t)).round() as u8;
        Color32::from_rgb(lerp(a.r(), b.r()), lerp(a.g(), b.g()), lerp(a.b(), b.b()))
    }

    /// `--composer-edge`: a quiet card border.
    pub fn composer_edge(&self) -> Color32 {
        Self::mix(self.ink, self.card, if self.dark { 0.10 } else { 0.12 })
    }

    /// The sidebar "New chat" hover: `color-mix(accent 22%, sunk)`.
    pub fn sidebar_hover(&self) -> Color32 {
        Self::mix(self.accent, self.sunk, 0.12)
    }
}

pub const UI: &str = "ui";
pub const UI_SEMIBOLD: &str = "ui-semibold";
pub const UI_BOLD: &str = "ui-bold";
pub const MONO: &str = "mono";

pub fn ui(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(UI.into()))
}
pub fn semibold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(UI_SEMIBOLD.into()))
}
pub fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(UI_BOLD.into()))
}
pub fn mono(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(MONO.into()))
}
pub fn icon(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(ICONS.into()))
}
pub fn icon_fill(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(ICONS_FILL.into()))
}

pub const ICONS: &str = "phosphor";
pub const ICONS_FILL: &str = "phosphor-fill";

/// The first system font file that exists, in CSS fallback order.
fn system_font(candidates: &[&str]) -> Option<Vec<u8>> {
    let roots: Vec<std::path::PathBuf> = if cfg!(windows) {
        let windir = std::env::var_os("WINDIR").unwrap_or_else(|| "C:\\Windows".into());
        let mut roots = vec![std::path::Path::new(&windir).join("Fonts")];
        if let Some(local) = std::env::var_os("LOCALAPPDATA") {
            roots.push(std::path::Path::new(&local).join("Microsoft\\Windows\\Fonts"));
        }
        roots
    } else if cfg!(target_os = "macos") {
        vec!["/System/Library/Fonts".into(), "/Library/Fonts".into()]
    } else {
        vec!["/usr/share/fonts/truetype".into(), "/usr/share/fonts".into()]
    };
    candidates.iter().find_map(|name| {
        roots.iter().find_map(|root| std::fs::read(root.join(name)).ok())
    })
}

/// `--ui-font` (Segoe UI Variable Text, Segoe UI …) and `--mono` (Cascadia Mono, Consolas …).
pub fn install_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    let mut add = |key: &str, data: Option<Vec<u8>>| -> bool {
        match data {
            Some(bytes) => {
                fonts.font_data.insert(key.to_owned(), Arc::new(FontData::from_owned(bytes)));
                true
            }
            None => false,
        }
    };
    let regular = add("ui-regular", system_font(&["SegUIVar.ttf", "segoeui.ttf", "SFNS.ttf", "DejaVuSans.ttf"]));
    let semi = add("ui-semi", system_font(&["seguisb.ttf", "segoeui.ttf", "DejaVuSans.ttf"]));
    let bolded = add("ui-bold", system_font(&["segoeuib.ttf", "DejaVuSans-Bold.ttf"]));
    let monospace = add("mono", system_font(&["CascadiaMono.ttf", "consola.ttf", "Menlo.ttc", "DejaVuSansMono.ttf"]));
    let emoji = add("emoji", system_font(&["seguiemj.ttf"]));
    let symbols = add("symbols", system_font(&["seguisym.ttf"]));

    fonts.font_data.insert(
        "phosphor".to_owned(),
        Arc::new(egui_phosphor::Variant::Regular.font_data()),
    );
    fonts.font_data.insert(
        "phosphor-fill-data".to_owned(),
        Arc::new(egui_phosphor::Variant::Fill.font_data()),
    );
    let phosphor_key = "phosphor".to_owned();
    let fill_key = "phosphor-fill-data".to_owned();

    let fallbacks: Vec<String> = [("emoji", emoji), ("symbols", symbols)]
        .into_iter()
        .filter(|(_, ok)| *ok)
        .map(|(key, _)| key.to_owned())
        .chain(fonts.families[&FontFamily::Proportional].iter().cloned())
        .chain(std::iter::once("phosphor".to_owned()))
        .collect();
    let family = |primary: Option<&str>| -> Vec<String> {
        primary.into_iter().map(str::to_owned).chain(fallbacks.iter().cloned()).collect()
    };
    let regular_key = regular.then_some("ui-regular");
    fonts.families.insert(FontFamily::Name(UI.into()), family(regular_key));
    fonts.families.insert(
        FontFamily::Name(UI_SEMIBOLD.into()),
        family(if semi { Some("ui-semi") } else { regular_key }),
    );
    fonts.families.insert(
        FontFamily::Name(UI_BOLD.into()),
        family(if bolded { Some("ui-bold") } else { regular_key }),
    );
    let mut mono_family: Vec<String> = monospace.then(|| "mono".to_owned()).into_iter().collect();
    mono_family.extend(fonts.families[&FontFamily::Monospace].iter().cloned());
    fonts.families.insert(FontFamily::Name(MONO.into()), mono_family.clone());
    fonts.families.insert(FontFamily::Monospace, mono_family);
    fonts.families.insert(FontFamily::Name(ICONS.into()), vec![phosphor_key]);
    fonts.families.insert(FontFamily::Name(ICONS_FILL.into()), vec![fill_key]);
    let proportional = family(regular_key);
    fonts.families.insert(FontFamily::Proportional, proportional);
    ctx.set_fonts(fonts);
}

/// egui widgets that are not custom-drawn still pick up the CSS tokens.
pub fn apply(ctx: &egui::Context, p: &Palette) {
    let mut style = (*ctx.style()).clone();
    style.text_styles = [
        (TextStyle::Small, ui(px(11.0))),
        (TextStyle::Body, ui(px(13.0))),
        (TextStyle::Button, ui(px(12.0))),
        (TextStyle::Heading, semibold(px(17.0))),
        (TextStyle::Monospace, mono(px(12.0))),
    ]
    .into();
    style.spacing.item_spacing = egui::vec2(6.0, 6.0);
    style.spacing.button_padding = egui::vec2(10.0, 5.0);
    style.spacing.interact_size.y = 30.0;
    style.spacing.scroll.floating = true;
    style.spacing.scroll.bar_width = 8.0;
    style.interaction.selectable_labels = true;

    let mut v = if p.dark { egui::Visuals::dark() } else { egui::Visuals::light() };
    v.override_text_color = Some(p.ink);
    v.panel_fill = p.page;
    v.window_fill = p.popover;
    v.window_stroke = Stroke::new(1.0_f32, p.edge);
    v.window_corner_radius = CornerRadius::same(R_LG);
    v.menu_corner_radius = CornerRadius::same(R_LG);
    v.extreme_bg_color = p.sunk;
    v.faint_bg_color = p.card;
    v.code_bg_color = p.sunk;
    v.hyperlink_color = p.ink;
    v.selection.bg_fill = Palette::mix(p.accent, p.page, 0.30);
    v.selection.stroke = Stroke::new(1.0_f32, p.ink);
    v.window_shadow = egui::Shadow { offset: [0, 8], blur: 30, spread: 0, color: Color32::from_black_alpha(80) };
    v.popup_shadow = v.window_shadow;
    v.text_cursor.stroke = Stroke::new(1.5_f32, p.ink);
    let radius = CornerRadius::same(R_SM);
    for (w, fill, stroke) in [
        (&mut v.widgets.noninteractive, p.page, p.line),
        (&mut v.widgets.inactive, p.card, p.edge),
        (&mut v.widgets.hovered, p.hover, p.accent_edge),
        (&mut v.widgets.active, p.raise, p.accent_edge),
        (&mut v.widgets.open, p.hover, p.edge),
    ] {
        w.bg_fill = fill;
        w.weak_bg_fill = fill;
        w.bg_stroke = Stroke::new(1.0_f32, stroke);
        w.corner_radius = radius;
        w.fg_stroke = Stroke::new(1.0_f32, p.ink);
        w.expansion = 0.0;
    }
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, p.soft);
    style.visuals = v;
    ctx.set_style(style);
}
