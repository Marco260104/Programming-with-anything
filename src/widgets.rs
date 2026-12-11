//! Small custom-drawn controls that reproduce the Electron buttons, pills and rows.

use crate::theme::{self, Palette};
use eframe::egui::{
    self, Align2, Color32, CornerRadius, Response, Sense, Stroke, StrokeKind, Ui, Vec2,
};

/// A square icon button: transparent until hovered, like `.btn` in the top bar.
pub fn icon_button(ui: &mut Ui, p: &Palette, icon: &str, size: f32, tip: &str) -> Response {
    icon_button_colored(ui, p, icon, size, tip, p.soft, false)
}

pub fn icon_button_colored(
    ui: &mut Ui,
    p: &Palette,
    icon: &str,
    size: f32,
    tip: &str,
    color: Color32,
    active: bool,
) -> Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(size), Sense::click());
    let painter = ui.painter();
    if response.hovered() || active {
        painter.rect_filled(rect, CornerRadius::same(theme::R_SM), p.hover);
    }
    let tint = if response.hovered() { p.ink } else { color };
    // Larger buttons (the top bar) get proportionally larger glyphs.
    let glyph = theme::ICON.max((size * 0.56).round());
    painter.text(rect.center(), Align2::CENTER_CENTER, icon, theme::icon(glyph), tint);
    response.on_hover_text(tip).on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// A full-width sidebar row with a leading icon (New chat, Settings, nav items).
pub fn row_button(
    ui: &mut Ui,
    p: &Palette,
    icon: &str,
    label: &str,
    height: f32,
    selected: bool,
    bordered: bool,
) -> Response {
    let width = ui.available_width();
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, height), Sense::click());
    let painter = ui.painter();
    let fill = if selected {
        p.hover
    } else if response.hovered() {
        p.sidebar_hover()
    } else if bordered {
        Palette::mix(p.ink, p.sunk, 0.04)
    } else {
        Color32::TRANSPARENT
    };
    painter.rect_filled(rect, CornerRadius::same(theme::R_SM), fill);
    if bordered {
        painter.rect_stroke(rect, CornerRadius::same(theme::R_SM), Stroke::new(1.0_f32, p.edge), StrokeKind::Inside);
    }
    let ink = if selected || response.hovered() || bordered { p.ink } else { p.soft };
    painter.text(
        egui::pos2(rect.left() + 18.0, rect.center().y),
        Align2::CENTER_CENTER,
        icon,
        theme::icon(15.0),
        ink,
    );
    painter.text(
        egui::pos2(rect.left() + 32.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        if bordered { theme::semibold(theme::px(12.0)) } else { theme::ui(theme::px(12.0)) },
        ink,
    );
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// A rounded pill with an optional leading icon and trailing caret (access picker, chips).
/// `tint` gives it a colour of its own: (text and icon, fill, border).
pub fn pill(
    ui: &mut Ui,
    p: &Palette,
    icon: Option<&str>,
    label: &str,
    caret: bool,
    filled: bool,
    tint: Option<(Color32, Color32, Color32)>,
) -> Response {
    let ink = tint.map_or(p.ink, |t| t.0);
    let font = theme::semibold(theme::px(11.5));
    let galley = ui.painter().layout_no_wrap(label.to_owned(), font.clone(), ink);
    let mut width = galley.size().x + 20.0;
    if icon.is_some() {
        width += 22.0;
    }
    if caret {
        width += 18.0;
    }
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, 32.0), Sense::click());
    let painter = ui.painter();
    let fill = match tint {
        Some((_, wash, _)) if filled => wash,
        _ if response.hovered() => p.hover,
        _ if filled => p.sunk,
        _ => Color32::TRANSPARENT,
    };
    painter.rect_filled(rect, CornerRadius::same(theme::R_SM), fill);
    if filled {
        let edge = match tint {
            Some((_, _, edge)) => edge,
            None => p.line,
        };
        painter.rect_stroke(rect, CornerRadius::same(theme::R_SM), Stroke::new(1.0_f32, edge), StrokeKind::Inside);
    }
    let mut x = rect.left() + 10.0;
    if let Some(icon) = icon {
        painter.text(egui::pos2(x + 8.0, rect.center().y), Align2::CENTER_CENTER, icon, theme::icon(16.0), ink);
        x += 22.0;
    }
    painter.galley(egui::pos2(x, rect.center().y - galley.size().y / 2.0), galley, ink);
    if caret {
        painter.text(
            egui::pos2(rect.right() - 14.0, rect.center().y),
            Align2::CENTER_CENTER,
            egui_phosphor::regular::CARET_DOWN,
            theme::icon(12.0),
            p.soft,
        );
    }
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// The composer footer chips: "folder name", "Files", "Skills".
pub fn footer_chip(ui: &mut Ui, p: &Palette, icon: &str, label: &str, active: bool) -> Response {
    footer_chip_with_active_fill(ui, p, icon, label, active, p.hover)
}

pub fn footer_chip_with_active_fill(ui: &mut Ui, p: &Palette, icon: &str, label: &str, active: bool, active_fill: egui::Color32) -> Response {
    let font = theme::ui(theme::px(11.0));
    let galley = ui.painter().layout_no_wrap(label.to_owned(), font, p.soft);
    let width = galley.size().x + 34.0;
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, 28.0), Sense::click());
    let painter = ui.painter();
    if response.hovered() || active {
        painter.rect_filled(rect, CornerRadius::same(theme::R_SM), if active { active_fill } else { p.hover });
    }
    let ink = if response.hovered() || active { p.ink } else { p.soft };
    painter.text(egui::pos2(rect.left() + 14.0, rect.center().y), Align2::CENTER_CENTER, icon, theme::icon(15.0), ink);
    painter.galley_with_override_text_color(
        egui::pos2(rect.left() + 26.0, rect.center().y - galley.size().y / 2.0),
        galley,
        ink,
    );
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Primary (light on dark) or quiet button with text, like `.btn` / `.btn-solid`.
pub fn text_button(ui: &mut Ui, p: &Palette, label: &str, solid: bool, icon: Option<&str>) -> Response {
    let font = theme::semibold(theme::px(11.5));
    let (bg, ink) = if solid { (p.ink, p.page) } else { (p.card, p.ink) };
    let galley = ui.painter().layout_no_wrap(label.to_owned(), font, ink);
    let width = galley.size().x + 24.0 + if icon.is_some() { 22.0 } else { 0.0 };
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, 32.0), Sense::click());
    let painter = ui.painter();
    let fill = if response.hovered() {
        if solid { Palette::mix(p.ink, p.page, 0.86) } else { p.hover }
    } else {
        bg
    };
    painter.rect_filled(rect, CornerRadius::same(theme::R_SM), fill);
    if !solid {
        painter.rect_stroke(rect, CornerRadius::same(theme::R_SM), Stroke::new(1.0_f32, p.edge), StrokeKind::Inside);
    }
    let mut x = rect.left() + 12.0;
    if let Some(icon) = icon {
        painter.text(egui::pos2(x + 8.0, rect.center().y), Align2::CENTER_CENTER, icon, theme::icon(15.0), ink);
        x += 22.0;
    }
    painter.galley_with_override_text_color(egui::pos2(x, rect.center().y - galley.size().y / 2.0), galley, ink);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, label));
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// The round send button at the end of the composer.
pub fn send_button(ui: &mut Ui, p: &Palette, enabled: bool) -> Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(34.0), if enabled { Sense::click() } else { Sense::hover() });
    let painter = ui.painter();
    let fill = if !enabled {
        Palette::mix(p.ink, p.card, 0.30)
    } else if response.hovered() {
        p.ink
    } else {
        Palette::mix(p.ink, p.card, 0.88)
    };
    painter.rect_filled(rect, CornerRadius::same(theme::R_MD), fill);
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        egui_phosphor::regular::ARROW_UP,
        theme::icon(18.0),
        p.page,
    );
    if enabled {
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        response
    }
}

/// A collapsible sidebar section header: caret, label and a trailing "+".
pub fn section_header(ui: &mut Ui, p: &Palette, label: &str, open: bool) -> (Response, Response) {
    let width = ui.available_width();
    let (rect, header) = ui.allocate_exact_size(egui::vec2(width - 28.0, 26.0), Sense::click());
    let painter = ui.painter();
    painter.text(
        egui::pos2(rect.left() + 8.0, rect.center().y),
        Align2::CENTER_CENTER,
        if open { egui_phosphor::regular::CARET_DOWN } else { egui_phosphor::regular::CARET_RIGHT },
        theme::icon(12.0),
        p.faint,
    );
    painter.text(
        egui::pos2(rect.left() + 22.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        theme::ui(theme::px(11.0)),
        p.faint,
    );
    let rect_add = egui::Rect::from_min_size(egui::pos2(rect.right() + 2.0, rect.top()), Vec2::splat(26.0));
    let add = ui.interact(rect_add, header.id.with("add"), Sense::click());
    if add.hovered() {
        ui.painter().rect_filled(rect_add, CornerRadius::same(theme::R_XS), p.hover);
    }
    ui.painter().text(
        rect_add.center(),
        Align2::CENTER_CENTER,
        egui_phosphor::regular::PLUS,
        theme::icon(16.0),
        if add.hovered() { p.ink } else { p.faint },
    );
    (header.on_hover_cursor(egui::CursorIcon::PointingHand), add.on_hover_cursor(egui::CursorIcon::PointingHand))
}

/// A card with the composer look: rounded, `--card` fill and a quiet border.
pub fn card_frame(p: &Palette, radius: u8) -> egui::Frame {
    egui::Frame::new()
        .fill(p.card)
        .stroke(Stroke::new(1.0_f32, p.composer_edge()))
        .corner_radius(CornerRadius::same(radius))
        .inner_margin(egui::Margin::symmetric(12, 10))
}
