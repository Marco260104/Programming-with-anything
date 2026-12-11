//! The launch animation from brand/intro.svg: each glyph enters with the timing and
//! easing of the original CSS keyframes, then the overlay fades into the workspace.

use crate::theme::Palette;
use eframe::egui::{self, Color32, Id, Pos2, Rect, Vec2};
use std::time::Instant;

const SOURCE: &str = include_str!("../brand/intro.svg");
const VIEW_X: f32 = 150.0;
const VIEW_Y: f32 = 634.0;
const VIEW_W: f32 = 1236.0;
const VIEW_H: f32 = 270.0;
/// Animation ends at 1.8 s (subtitle: 1150 ms + 650 ms); hold, then fade out.
const PLAYED: f32 = 1.8;
const HOLD_UNTIL: f32 = 2.35;
const FADE: f32 = 0.38;

#[derive(Clone, Copy)]
enum Ease {
    /// cubic-bezier(.22,1,.36,1), the `--ease` of the original.
    Out,
    /// CSS `ease`.
    Standard,
}

#[derive(Clone, Copy)]
struct Motion {
    delay: f32,
    duration: f32,
    ease: Ease,
    dx: f32,
    dy: f32,
    scale: f32,
    rotate: f32,
}

impl Motion {
    const fn new(delay_ms: f32, duration_ms: f32, ease: Ease) -> Self {
        Self { delay: delay_ms / 1000.0, duration: duration_ms / 1000.0, ease, dx: 0.0, dy: 0.0, scale: 1.0, rotate: 0.0 }
    }
    const fn shift(mut self, dx: f32, dy: f32) -> Self {
        self.dx = dx;
        self.dy = dy;
        self
    }
    const fn scale(mut self, scale: f32) -> Self {
        self.scale = scale;
        self
    }
    const fn rotate(mut self, degrees: f32) -> Self {
        self.rotate = degrees;
        self
    }

    /// (opacity, dx, dy, scale, rotation radians) at time `t` seconds, `both` fill mode.
    fn at(&self, t: f32) -> (f32, f32, f32, f32, f32) {
        let raw = ((t - self.delay) / self.duration).clamp(0.0, 1.0);
        let k = match self.ease {
            Ease::Out => bezier(0.22, 1.0, 0.36, 1.0, raw),
            Ease::Standard => bezier(0.25, 0.1, 0.25, 1.0, raw),
        };
        let left = 1.0 - k;
        (
            k,
            self.dx * left,
            self.dy * left,
            self.scale + (1.0 - self.scale) * k,
            (self.rotate * left).to_radians(),
        )
    }
}

/// Glyph id, its motion, and the glyph whose motion it inherits (nested <g> in the CSS).
fn motions() -> Vec<(&'static str, Motion, Option<&'static str>)> {
    let enter = |delay| Motion::new(delay, 650.0, Ease::Out).shift(0.0, 13.0).scale(0.985);
    vec![
        ("brace", Motion::new(40.0, 650.0, Ease::Out).shift(-13.0, 0.0), None),
        ("p", Motion::new(100.0, 650.0, Ease::Out).shift(0.0, 9.0), None),
        ("prompt", Motion::new(300.0, 280.0, Ease::Standard).shift(-4.0, 0.0), Some("p")),
        ("cursor", Motion::new(300.0, 280.0, Ease::Standard).shift(-4.0, 0.0), Some("p")),
        ("r1", enter(200.0), None),
        ("o", enter(280.0), None),
        ("infinity", Motion::new(540.0, 550.0, Ease::Out).scale(0.68), Some("o")),
        ("g1", enter(360.0), None),
        ("r2", enter(440.0), None),
        ("a", enter(520.0), None),
        ("m", enter(600.0), None),
        ("brace-open", Motion::new(700.0, 650.0, Ease::Out).shift(-8.0, 0.0), None),
        ("star", Motion::new(760.0, 720.0, Ease::Out).rotate(-100.0).scale(0.45), None),
        ("brace-close", Motion::new(700.0, 650.0, Ease::Out).shift(8.0, 0.0), None),
        ("i", enter(900.0), None),
        ("n", enter(980.0), None),
        ("g2", enter(1060.0), None),
        ("subtitle", Motion::new(1150.0, 650.0, Ease::Out).shift(0.0, 9.0), None),
    ]
}

/// Solve a CSS cubic-bezier timing function for progress `x`.
fn bezier(x1: f32, y1: f32, x2: f32, y2: f32, x: f32) -> f32 {
    if x <= 0.0 || x >= 1.0 {
        return x.clamp(0.0, 1.0);
    }
    let curve = |a: f32, b: f32, t: f32| {
        let u = 1.0 - t;
        3.0 * u * u * t * a + 3.0 * u * t * t * b + t * t * t
    };
    let (mut lo, mut hi) = (0.0_f32, 1.0_f32);
    let mut t = x;
    for _ in 0..30 {
        let value = curve(x1, x2, t);
        if (value - x).abs() < 1e-5 {
            break;
        }
        if value < x {
            lo = t;
        } else {
            hi = t;
        }
        t = (lo + hi) / 2.0;
    }
    curve(y1, y2, t)
}

struct Part {
    id: &'static str,
    /// Bounds in SVG units.
    bounds: Rect,
    texture: egui::TextureHandle,
    motion: Motion,
    parent: Option<&'static str>,
}

pub struct Splash {
    started: Instant,
    parts: Vec<Part>,
    raster_width: f32,
    done: bool,
}

impl Splash {
    pub fn new() -> Self {
        Self { started: Instant::now(), parts: Vec::new(), raster_width: 0.0, done: false }
    }

    pub fn finished(&self) -> bool {
        self.done
    }

    fn path_of(id: &str) -> Option<&'static str> {
        let start = SOURCE.find(&format!("<g id=\"{id}\">"))?;
        let rest = &SOURCE[start..];
        let d = rest.find(" d=\"")? + 4;
        let end = rest[d..].find('"')?;
        Some(&rest[d..d + end])
    }

    fn bounds_of(path: &str) -> Rect {
        let numbers: Vec<f32> = path
            .split(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-'))
            .filter_map(|n| n.parse().ok())
            .collect();
        let mut rect = Rect::NOTHING;
        for pair in numbers.chunks_exact(2) {
            rect.extend_with(Pos2::new(pair[0], pair[1]));
        }
        rect.expand(1.0)
    }

    /// Rasterize every glyph once, white on transparent, at the size it will be shown.
    fn prepare(&mut self, ctx: &egui::Context, width: f32) {
        let pixels = width * ctx.pixels_per_point();
        if (pixels - self.raster_width).abs() < 1.0 && !self.parts.is_empty() {
            return;
        }
        self.raster_width = pixels;
        let scale = pixels / VIEW_W;
        let mut parts = Vec::new();
        for (id, motion, parent) in motions() {
            let Some(path) = Self::path_of(id) else { continue };
            let bounds = Self::bounds_of(path);
            let w = (bounds.width() * scale).ceil().max(1.0) as u32;
            let h = (bounds.height() * scale).ceil().max(1.0) as u32;
            let svg = format!(
                "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"{} {} {} {}\" width=\"{w}\" height=\"{h}\"><path fill=\"#fff\" fill-rule=\"evenodd\" d=\"{path}\"/></svg>",
                bounds.min.x, bounds.min.y, bounds.width(), bounds.height()
            );
            let Ok(tree) = resvg::usvg::Tree::from_str(&svg, &resvg::usvg::Options::default()) else { continue };
            let Some(mut pixmap) = resvg::tiny_skia::Pixmap::new(w, h) else { continue };
            resvg::render(&tree, resvg::tiny_skia::Transform::default(), &mut pixmap.as_mut());
            let image = egui::ColorImage::from_rgba_premultiplied([w as usize, h as usize], pixmap.data());
            let texture = ctx.load_texture(format!("intro-{id}"), image, egui::TextureOptions::LINEAR);
            parts.push(Part { id, bounds, texture, motion, parent });
        }
        self.parts = parts;
    }

    /// Draw the overlay. Returns true while it still covers the window.
    pub fn show(&mut self, ctx: &egui::Context, p: &Palette) -> bool {
        if self.done {
            return false;
        }
        let reduced = std::env::var_os("PROGRAMMING_WITH_ANYTHING_REDUCED_MOTION").is_some();
        let mut t = self.started.elapsed().as_secs_f32();
        if reduced {
            t = t.max(PLAYED);
        }
        // Debug builds can freeze a frame to inspect the animation.
        #[cfg(debug_assertions)]
        if let Some(frozen) = std::env::var("PROGRAMMING_WITH_ANYTHING_INTRO_AT").ok().and_then(|v| v.parse::<f32>().ok()) {
            t = frozen;
        }
        // The animation always plays in full; only the pause after it can be skipped.
        let skip = t >= PLAYED && ctx.input(|i| i.pointer.any_click() || !i.keys_down.is_empty());
        if skip && t < HOLD_UNTIL {
            // Jump straight to the fade.
            self.started -= std::time::Duration::from_secs_f32(HOLD_UNTIL - t);
            t = HOLD_UNTIL;
        }
        let fade = ((t - HOLD_UNTIL) / FADE).clamp(0.0, 1.0);
        if fade >= 1.0 {
            self.done = true;
            self.parts.clear();
            return false;
        }
        let screen = ctx.content_rect();
        let width = (screen.width() * 0.72).min(980.0).max(240.0);
        self.prepare(ctx, width);
        let scale = width / VIEW_W;
        let origin = Pos2::new(
            screen.center().x - width / 2.0,
            screen.center().y - VIEW_H * scale / 2.0 - 12.0,
        );
        let alpha = 1.0 - bezier(0.25, 0.1, 0.25, 1.0, fade);
        let to_screen = |x: f32, y: f32| Pos2::new(origin.x + (x - VIEW_X) * scale, origin.y + (y - VIEW_Y) * scale);

        egui::Area::new(Id::new("intro"))
            .order(egui::Order::Foreground)
            .fixed_pos(screen.min)
            .interactable(true)
            .show(ctx, |ui| {
                let (rect, _) = ui.allocate_exact_size(screen.size(), egui::Sense::click());
                ui.painter().rect_filled(rect, 0.0, p.page.gamma_multiply(alpha));
                let states: Vec<(&str, (f32, f32, f32, f32, f32))> =
                    self.parts.iter().map(|part| (part.id, part.motion.at(t))).collect();
                let state_of = |id: &str| states.iter().find(|(i, _)| *i == id).map(|(_, s)| *s);
                for (index, part) in self.parts.iter().enumerate() {
                    let (mut opacity, mut dx, mut dy, mut zoom, rot) = states[index].1;
                    if let Some(parent) = part.parent.and_then(state_of) {
                        opacity *= parent.0;
                        dx += parent.1;
                        dy += parent.2;
                        zoom *= parent.3;
                    }
                    if part.id == "cursor" {
                        // Two 360 ms blinks starting at 640 ms: 1 → .18 → 1.
                        let blink = t - 0.64;
                        if (0.0..0.72).contains(&blink) {
                            let phase = (blink % 0.36) / 0.36;
                            let wave = 1.0 - (phase * std::f32::consts::TAU).cos();
                            opacity *= 1.0 - 0.41 * wave;
                        }
                    }
                    if opacity <= 0.001 {
                        continue;
                    }
                    let center = part.bounds.center();
                    let size = part.bounds.size() * scale * zoom;
                    let at = to_screen(center.x + dx, center.y + dy);
                    let target = Rect::from_center_size(at, size);
                    // The infinity is cut out of the "o", so it takes the page colour.
                    let base = if part.id == "infinity" { p.page } else { p.ink };
                    let tint = base.gamma_multiply(opacity * alpha);
                    let mut image = egui::Image::new(&part.texture).tint(tint);
                    if rot.abs() > 1e-4 {
                        image = image.rotate(rot, Vec2::splat(0.5));
                    }
                    image.paint_at(ui, target);
                }
            });
        ctx.request_repaint();
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_glyph_is_in_the_artwork() {
        for (id, ..) in motions() {
            let path = Splash::path_of(id).unwrap_or_else(|| panic!("missing {id}"));
            let bounds = Splash::bounds_of(path);
            assert!(bounds.width() > 5.0 && bounds.height() > 3.0, "{id}");
            assert!(bounds.min.x >= VIEW_X && bounds.max.x <= VIEW_X + VIEW_W, "{id}");
        }
    }

    #[test]
    fn easing_matches_css_endpoints() {
        assert_eq!(bezier(0.22, 1.0, 0.36, 1.0, 0.0), 0.0);
        assert_eq!(bezier(0.22, 1.0, 0.36, 1.0, 1.0), 1.0);
        // The ease-out curve is well past halfway at the midpoint.
        assert!(bezier(0.22, 1.0, 0.36, 1.0, 0.5) > 0.85);
        let (opacity, dx, ..) = Motion::new(0.0, 650.0, Ease::Out).shift(-13.0, 0.0).at(0.0);
        assert_eq!((opacity, dx), (0.0, -13.0));
    }
}
