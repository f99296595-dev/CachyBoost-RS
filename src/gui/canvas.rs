//! True native HiDPI Retina 2D vector + text renderer over `tiny-skia` `PixmapMut` + `fontdue`.
//! Renders directly in BGRA into softbuffer's `XRGB8888` surface (zero extra framebuffer copy).

use tiny_skia::{
    BlendMode, FillRule, GradientStop, LineCap, LineJoin, LinearGradient, Paint, Path, PathBuilder,
    PixmapMut, Point, Rect as SkRect, SpreadMode, Stroke, Transform,
};

use crate::config::{ChartWindow, CornerStyle, SurfaceStyle, TempUnit};
use crate::ring_buffer::RingChannel;
use crate::theme::{Rgba, ThemePalette};

use super::actions::Action;
use super::fonts::FontAtlas;

#[derive(Clone, Copy, Debug)]
pub struct UiRect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl UiRect {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }

    pub fn contains(&self, px: f32, py: f32) -> bool {
        px >= self.x && px <= self.x + self.w && py >= self.y && py <= self.y + self.h
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ButtonStyle {
    Normal,
    Active,
    ActiveLocked,
    Primary,
    Disabled,
}

impl ButtonStyle {
    pub const fn toggle(active: bool) -> Self {
        if active {
            Self::Active
        } else {
            Self::Normal
        }
    }

    pub const fn primary_if(enabled: bool) -> Self {
        if enabled {
            Self::Primary
        } else {
            Self::Disabled
        }
    }

    pub const fn normal_if(enabled: bool) -> Self {
        if enabled {
            Self::Normal
        } else {
            Self::Disabled
        }
    }

    pub const fn toggle_if(active: bool, enabled: bool) -> Self {
        if !enabled {
            if active {
                Self::ActiveLocked
            } else {
                Self::Disabled
            }
        } else if active {
            Self::Active
        } else {
            Self::Normal
        }
    }
}

pub struct GaugeSpec<'a> {
    pub center: (f32, f32),
    pub radius: f32,
    pub pct: f32,
    pub title: &'a str,
    pub subtitle: &'a str,
    pub accent: Rgba,
}

pub struct ChartSpec<'a> {
    pub title: &'a str,
    pub unit: &'a str,
    pub channel: &'a RingChannel,
    pub window: ChartWindow,
    pub fixed_max: Option<f32>,
    pub accent: Rgba,
    /// When set, Celsius samples from `channel` are displayed in the selected temperature unit.
    pub temp_unit: Option<TempUnit>,
}

pub struct UiCanvas<'a> {
    pub pixmap: PixmapMut<'a>,
    pub scale: f32,
    pub fonts: &'a mut FontAtlas,
    pub palette: &'static ThemePalette,
    pub surface_style: SurfaceStyle,
    pub corner_style: CornerStyle,
    pub mouse_x: f32,
    pub mouse_y: f32,
    pub hitboxes: &'a mut Vec<(UiRect, Action)>,
    pub chart_rects: &'a mut Vec<UiRect>,
}

impl<'a> UiCanvas<'a> {
    /// Logical width in density-independent pixels.
    pub fn width(&self) -> f32 {
        self.pixmap.width() as f32 / self.scale
    }

    /// Logical height in density-independent pixels.
    pub fn height(&self) -> f32 {
        self.pixmap.height() as f32 / self.scale
    }

    #[inline]
    pub(super) fn tx(&self) -> Transform {
        Transform::from_scale(self.scale, self.scale)
    }

    pub fn measure(&mut self, text: &str, px: f32, is_bold: bool) -> f32 {
        self.fonts.measure(text, px, self.scale, is_bold)
    }

    pub fn card_radius(&self) -> f32 {
        if self.corner_style.is_sharp() { 3.0 } else { 12.0 }
    }

    pub fn btn_radius(&self) -> f32 {
        if self.corner_style.is_sharp() { 3.0 } else { 8.0 }
    }

    pub fn is_glass(&self) -> bool {
        self.surface_style.is_glass()
    }

    pub fn is_flat(&self) -> bool {
        self.surface_style.is_flat()
    }

    pub fn hovered(&self, r: UiRect) -> bool {
        r.contains(self.mouse_x, self.mouse_y)
    }

    pub fn register_hit(&mut self, r: UiRect, action: Action) {
        self.hitboxes.push((r, action));
    }

    pub fn fill_rect(&mut self, r: UiRect, color: Rgba) {
        let Some(sk) = SkRect::from_xywh(r.x, r.y, r.w.max(0.1), r.h.max(0.1)) else {
            return;
        };
        let mut paint = Paint {
            anti_alias: true,
            blend_mode: if color.3 == 255 {
                BlendMode::Source
            } else {
                BlendMode::SourceOver
            },
            ..Paint::default()
        };
        paint.set_color(color.skia_bgra());
        let tx = self.tx();
        self.pixmap.fill_rect(sk, &paint, tx, None);
    }

    pub fn fill_rounded_rect(&mut self, r: UiRect, radius: f32, color: Rgba) {
        let Some(path) = rounded_rect_path(r, radius) else {
            return;
        };
        let mut paint = Paint {
            anti_alias: true,
            blend_mode: if color.3 == 255 {
                BlendMode::Source
            } else {
                BlendMode::SourceOver
            },
            ..Paint::default()
        };
        paint.set_color(color.skia_bgra());
        let tx = self.tx();
        self.pixmap.fill_path(&path, &paint, FillRule::Winding, tx, None);
    }

    pub fn stroke_rounded_rect(&mut self, r: UiRect, radius: f32, color: Rgba, width: f32) {
        let Some(path) = rounded_rect_path(r, radius) else {
            return;
        };
        let mut paint = Paint {
            anti_alias: true,
            ..Paint::default()
        };
        paint.set_color(color.skia_bgra());
        let stroke = Stroke {
            width,
            ..Stroke::default()
        };
        let tx = self.tx();
        self.pixmap.stroke_path(&path, &paint, &stroke, tx, None);
    }

    pub fn draw_line(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, color: Rgba, width: f32) {
        let mut pb = PathBuilder::new();
        pb.move_to(x1, y1);
        pb.line_to(x2, y2);
        let Some(path) = pb.finish() else { return };
        let mut paint = Paint {
            anti_alias: true,
            ..Paint::default()
        };
        paint.set_color(color.skia_bgra());
        let stroke = Stroke {
            width,
            line_cap: LineCap::Round,
            ..Stroke::default()
        };
        let tx = self.tx();
        self.pixmap.stroke_path(&path, &paint, &stroke, tx, None);
    }

    pub fn draw_circle(&mut self, cx: f32, cy: f32, rad: f32, color: Rgba) {
        let Some(path) = PathBuilder::from_circle(cx, cy, rad.max(0.5)) else {
            return;
        };
        let mut paint = Paint {
            anti_alias: true,
            ..Paint::default()
        };
        paint.set_color(color.skia_bgra());
        let tx = self.tx();
        self.pixmap.fill_path(&path, &paint, FillRule::Winding, tx, None);
    }

    pub fn stroke_circle(&mut self, cx: f32, cy: f32, rad: f32, color: Rgba, width: f32) {
        let Some(path) = PathBuilder::from_circle(cx, cy, rad.max(0.5)) else {
            return;
        };
        let mut paint = Paint {
            anti_alias: true,
            ..Paint::default()
        };
        paint.set_color(color.skia_bgra());
        let stroke = Stroke {
            width,
            ..Stroke::default()
        };
        let tx = self.tx();
        self.pixmap.stroke_path(&path, &paint, &stroke, tx, None);
    }

    pub fn draw_segmented_bar(&mut self, r: UiRect, segments: &[(f32, Rgba)]) {
        let rad = (r.h * 0.5).min(if self.corner_style.is_sharp() { 2.0 } else { 6.0 });
        self.fill_rounded_rect(r, rad, self.palette.track_bg);
        let mut cursor = r.x;
        let max_x = r.x + r.w;
        for &(pct, col) in segments {
            let w = (r.w * (pct.clamp(0.0, 100.0) / 100.0)).min(max_x - cursor);
            if w >= 1.5 {
                self.fill_rounded_rect(UiRect::new(cursor, r.y, w, r.h), rad * 0.5, col);
                cursor += w + 1.5;
            }
            if cursor >= max_x {
                break;
            }
        }
    }

    /// Ultra-compact live sparkline (used in floating Mini-HUD).
    pub fn draw_sparkline(
        &mut self,
        r: UiRect,
        channel: &RingChannel,
        window: usize,
        fixed_max: Option<f32>,
        accent: Rgba,
    ) {
        let n = channel.len();
        let take = n.min(window.max(12));
        if take < 2 {
            return;
        }
        let start = n - take;
        let ymax = compute_ymax(channel, start, n, fixed_max, None);

        let mut line_pb = PathBuilder::new();
        let mut area_pb = PathBuilder::new();
        let mut last_x = r.x;
        for idx in 0..take {
            let v = channel.get(start + idx);
            let val = if v.is_nan() { 0.0 } else { v };
            let x = r.x + r.w * (idx as f32 / (take - 1) as f32);
            let y = r.y + r.h * (1.0 - (val / ymax).clamp(0.0, 1.0));
            last_x = x;
            if idx == 0 {
                line_pb.move_to(x, y);
                area_pb.move_to(x, r.y + r.h);
                area_pb.line_to(x, y);
            } else {
                line_pb.line_to(x, y);
                area_pb.line_to(x, y);
            }
        }
        area_pb.line_to(last_x, r.y + r.h);
        area_pb.close();

        self.fill_area_gradient(area_pb, r.y, r.y + r.h, accent, 95, 8);
        self.stroke_chart_line(line_pb, accent, 1.8);
    }

    /// Theme-aware card (Classic / Liquid Glass / Flat Minimal + clickable hover).
    pub fn draw_card(&mut self, r: UiRect, clickable: bool) {
        let rad = self.card_radius();
        let hov = clickable && self.hovered(r);
        let p = self.palette;

        if self.is_glass() {
            let fill = if p.is_dark {
                if hov {
                    p.bg_elevated.with_alpha(208)
                } else {
                    p.bg_card.with_alpha(182)
                }
            } else if hov {
                Rgba(255, 255, 255, 234)
            } else {
                Rgba(255, 255, 255, 208)
            };
            self.fill_rounded_rect(r, rad, fill);

            let rim = if p.is_dark {
                Rgba(255, 255, 255, 44)
            } else {
                Rgba(255, 255, 255, 195)
            };
            let inset = rad.max(4.0);
            self.draw_line(r.x + inset, r.y + 0.8, r.x + r.w - inset, r.y + 0.8, rim, 1.0);

            let border = if hov {
                p.accent_primary.with_alpha(195)
            } else if p.is_dark {
                Rgba(255, 255, 255, 34)
            } else {
                p.border.with_alpha(180)
            };
            self.stroke_rounded_rect(r, rad, border, if hov { 1.4 } else { 1.0 });
        } else if self.is_flat() {
            let fill = if hov { p.bg_elevated } else { p.bg_card };
            self.fill_rounded_rect(r, rad, fill);
            let border = if hov { p.accent_primary } else { p.border };
            self.stroke_rounded_rect(r, rad, border, 1.0);
        } else {
            let shadow = UiRect::new(r.x, r.y + 2.0, r.w, r.h);
            self.fill_rounded_rect(
                shadow,
                rad,
                if p.is_dark {
                    Rgba(0, 0, 0, 75)
                } else {
                    Rgba(15, 23, 42, 18)
                },
            );
            let fill = if hov { p.bg_elevated } else { p.bg_card };
            self.fill_rounded_rect(r, rad, fill);
            let border = if hov { p.accent_primary } else { p.border };
            self.stroke_rounded_rect(r, rad, border, if hov { 1.3 } else { 1.0 });
        }
    }

    pub fn draw_button(
        &mut self,
        r: UiRect,
        label: &str,
        style: ButtonStyle,
        action: Option<Action>,
    ) {
        let p = self.palette;
        let rad = self.btn_radius();
        let disabled = matches!(style, ButtonStyle::Disabled | ButtonStyle::ActiveLocked);
        let active_locked = style == ButtonStyle::ActiveLocked;
        let highlighted = matches!(style, ButtonStyle::Active | ButtonStyle::Primary);
        let hov = !disabled && action.is_some() && self.hovered(r);

        let (bg, fg, border) = if active_locked {
            (
                p.accent_primary.with_alpha(38),
                p.text_primary,
                p.accent_primary.with_alpha(150),
            )
        } else if disabled {
            (p.bg_elevated.with_alpha(120), p.text_muted, p.border.with_alpha(90))
        } else if highlighted {
            let b = if hov {
                p.accent_primary.with_alpha(230)
            } else {
                p.accent_primary
            };
            (b, p.primary_fg, p.accent_primary)
        } else if hov {
            (p.bg_elevated, p.text_primary, p.accent_primary.with_alpha(175))
        } else if self.is_glass() {
            (
                if p.is_dark {
                    p.bg_elevated.with_alpha(152)
                } else {
                    Rgba(255, 255, 255, 192)
                },
                p.text_primary,
                p.border.with_alpha(165),
            )
        } else {
            (p.bg_elevated, p.text_primary, p.border)
        };

        self.fill_rounded_rect(r, rad, bg);
        self.stroke_rounded_rect(r, rad, border, if active_locked { 1.3 } else { 1.0 });

        let bold_text = highlighted || active_locked;
        let tw = self.measure(label, 12.5, bold_text);
        let tx = (r.x + (r.w - tw) * 0.5).max(r.x + 6.0);
        let ty = r.y + (r.h - 12.5) * 0.5 - 1.0;
        self.draw_text_clipped(label, (tx, ty), 12.5, bold_text, fg, r.w - 12.0);

        if !disabled {
            if let Some(act) = action {
                self.register_hit(r, act);
            }
        }
    }

    pub fn draw_badge(&mut self, x: f32, y: f32, label: &str, bg: Rgba, fg: Rgba) -> f32 {
        let tw = self.measure(label, 11.0, true);
        let w = tw + 16.0;
        let r = UiRect::new(x, y, w, 22.0);
        let rad = if self.corner_style.is_sharp() { 3.0 } else { 11.0 };
        self.fill_rounded_rect(r, rad, bg);
        self.draw_text(label, x + 8.0, y + 4.5, 11.0, true, fg);
        w
    }

    pub fn draw_progress_bar(&mut self, r: UiRect, pct: f32, fill_color: Rgba) {
        let rad = (r.h * 0.5).min(if self.corner_style.is_sharp() { 2.0 } else { 6.0 });
        self.fill_rounded_rect(r, rad, self.palette.track_bg);
        let fw = r.w * (pct.clamp(0.0, 100.0) / 100.0);
        if fw >= 2.0 {
            self.fill_rounded_rect(UiRect::new(r.x, r.y, fw, r.h), rad, fill_color);
        }
    }

    /// 240° anti-aliased Retina Arc Gauge.
    pub fn draw_arc_gauge(&mut self, spec: GaugeSpec<'_>) {
        let p = self.palette;
        let (cx, cy) = spec.center;
        let start_deg = 150.0f32;
        let sweep_deg = 240.0f32;
        let thick = (spec.radius * 0.17).clamp(7.0, 12.0);

        self.stroke_arc((cx, cy), spec.radius, start_deg, sweep_deg, p.track_bg, thick);

        let clamped = spec.pct.clamp(0.0, 100.0);
        let col = if clamped >= 90.0 {
            p.status_crit
        } else if clamped >= 75.0 {
            p.status_warn
        } else {
            spec.accent
        };

        let val_sweep = sweep_deg * (clamped / 100.0);
        if val_sweep > 1.0 {
            self.stroke_arc((cx, cy), spec.radius, start_deg, val_sweep, col, thick);
        }

        let val_str = format!("{:.0}%", clamped);
        let vw = self.measure(&val_str, 22.0, true);
        self.draw_text(&val_str, cx - vw * 0.5, cy - 14.0, 22.0, true, p.text_primary);

        let tw = self.measure(spec.title, 11.5, true);
        self.draw_text(spec.title, cx - tw * 0.5, cy + 12.0, 11.5, true, p.text_secondary);

        if !spec.subtitle.is_empty() {
            let sw = self.measure(spec.subtitle, 10.5, false);
            self.draw_text(
                spec.subtitle,
                cx - sw * 0.5,
                cy + spec.radius * 0.68,
                10.5,
                false,
                p.text_muted,
            );
        }
    }

    pub(super) fn stroke_arc(
        &mut self,
        center: (f32, f32),
        radius: f32,
        start_deg: f32,
        sweep_deg: f32,
        color: Rgba,
        width: f32,
    ) {
        let (cx, cy) = center;
        let steps = ((sweep_deg.abs() / 3.5).ceil() as usize).clamp(4, 108);
        let mut pb = PathBuilder::new();
        for i in 0..=steps {
            let a = (start_deg + sweep_deg * (i as f32 / steps as f32)).to_radians();
            let x = cx + radius * a.cos();
            let y = cy + radius * a.sin();
            if i == 0 {
                pb.move_to(x, y);
            } else {
                pb.line_to(x, y);
            }
        }
        let Some(path) = pb.finish() else { return };
        let mut paint = Paint {
            anti_alias: true,
            ..Paint::default()
        };
        paint.set_color(color.skia_bgra());
        let stroke = Stroke {
            width,
            line_cap: LineCap::Round,
            line_join: LineJoin::Round,
            ..Stroke::default()
        };
        let tx = self.tx();
        self.pixmap.stroke_path(&path, &paint, &stroke, tx, None);
    }

    /// Live Retina gradient area chart with configurable time window, gridlines, stats & crosshair.
    pub fn draw_area_chart(&mut self, r: UiRect, spec: ChartSpec<'_>) {
        let p = self.palette;
        self.draw_card(r, false);
        self.draw_text(spec.title, r.x + 14.0, r.y + 11.0, 13.0, true, p.text_primary);

        let unit = spec.temp_unit.map(TempUnit::suffix).unwrap_or(spec.unit);
        let convert = |v: f32| match spec.temp_unit {
            Some(tu) => tu.convert(v),
            None => v,
        };

        let n = spec.channel.len();
        let latest = if n > 0 {
            let v = spec.channel.get(n - 1);
            if v.is_nan() { 0.0 } else { convert(v) }
        } else {
            0.0
        };
        let cur_txt = format!("{:.1}{}", latest, unit);
        let cw = self.measure(&cur_txt, 13.0, true);
        self.draw_text(&cur_txt, r.x + r.w - cw - 14.0, r.y + 11.0, 13.0, true, spec.accent);

        let plot = UiRect::new(r.x + 14.0, r.y + 34.0, r.w - 28.0, (r.h - 60.0).max(24.0));
        self.chart_rects.push(plot);

        let grid_col = p.border.with_alpha(if p.is_dark { 80 } else { 120 });
        for i in 0..=3 {
            let gy = plot.y + plot.h * (i as f32 / 3.0);
            self.draw_line(plot.x, gy, plot.x + plot.w, gy, grid_col, 1.0);
        }

        let window = spec.window.samples();
        let take = n.min(window);
        let start = n.saturating_sub(take);
        let ymax = compute_ymax(spec.channel, start, n, spec.fixed_max, spec.temp_unit);

        if take >= 2 {
            let mut line_pb = PathBuilder::new();
            let mut area_pb = PathBuilder::new();
            let mut pts: Vec<(f32, f32, f32)> = Vec::with_capacity(take);
            for idx in 0..take {
                let raw = spec.channel.get(start + idx);
                let val = if raw.is_nan() { 0.0 } else { convert(raw) };
                let x = plot.x + plot.w * (idx as f32 / (take - 1) as f32);
                let y = plot.y + plot.h * (1.0 - (val / ymax).clamp(0.0, 1.0));
                pts.push((x, y, val));
                if idx == 0 {
                    line_pb.move_to(x, y);
                    area_pb.move_to(x, plot.y + plot.h);
                    area_pb.line_to(x, y);
                } else {
                    line_pb.line_to(x, y);
                    area_pb.line_to(x, y);
                }
            }
            if let Some(&(lx, _, _)) = pts.last() {
                area_pb.line_to(lx, plot.y + plot.h);
                area_pb.close();
            }

            self.fill_area_gradient(area_pb, plot.y, plot.y + plot.h, spec.accent, 96, 6);
            self.stroke_chart_line(line_pb, spec.accent, 2.0);

            if self.hovered(plot) {
                let rel = ((self.mouse_x - plot.x) / plot.w).clamp(0.0, 1.0);
                let i = (rel * (pts.len() - 1) as f32).round() as usize;
                let (hx, hy, hv) = pts[i.min(pts.len() - 1)];
                self.draw_line(hx, plot.y, hx, plot.y + plot.h, p.text_muted.with_alpha(150), 1.0);
                self.draw_circle(hx, hy, 4.0, spec.accent);
                self.draw_circle(hx, hy, 2.0, p.bg_card);

                let tip = format!("{:.1}{}", hv, unit);
                let tw = self.measure(&tip, 11.0, true) + 12.0;
                let tx_pos = (hx + 8.0).min(plot.x + plot.w - tw);
                let ty_pos = (hy - 22.0).max(plot.y);
                let tip_r = UiRect::new(tx_pos, ty_pos, tw, 19.0);
                self.fill_rounded_rect(tip_r, 4.0, p.bg_elevated.with_alpha(238));
                self.stroke_rounded_rect(tip_r, 4.0, spec.accent, 1.0);
                self.draw_text(&tip, tx_pos + 6.0, ty_pos + 3.5, 11.0, true, p.text_primary);
            }
        }

        if let Some((mn, av, mx)) = spec.channel.stats(window) {
            let foot = format!(
                "Min {:.1}{}  ·  Avg {:.1}{}  ·  Max {:.1}{}",
                convert(mn),
                unit,
                convert(av),
                unit,
                convert(mx),
                unit,
            );
            self.draw_text(&foot, r.x + 14.0, r.y + r.h - 20.0, 10.5, false, p.text_muted);
            let win_tag = spec.window.label();
            let ww = self.measure(win_tag, 10.0, true);
            self.draw_text(win_tag, r.x + r.w - ww - 14.0, r.y + r.h - 20.0, 10.0, true, p.text_muted);
        }
    }

    fn fill_area_gradient(
        &mut self,
        pb: PathBuilder,
        y0: f32,
        y1: f32,
        accent: Rgba,
        top_alpha: u8,
        bot_alpha: u8,
    ) {
        let tx = self.tx();
        if let (Some(path), Some(grad)) = (
            pb.finish(),
            LinearGradient::new(
                Point::from_xy(0.0, y0),
                Point::from_xy(0.0, y1),
                vec![
                    GradientStop::new(0.0, accent.with_alpha(top_alpha).skia_bgra()),
                    GradientStop::new(1.0, accent.with_alpha(bot_alpha).skia_bgra()),
                ],
                SpreadMode::Pad,
                Transform::identity(),
            ),
        ) {
            let paint = Paint {
                shader: grad,
                anti_alias: true,
                ..Paint::default()
            };
            self.pixmap.fill_path(&path, &paint, FillRule::Winding, tx, None);
        }
    }

    fn stroke_chart_line(&mut self, pb: PathBuilder, accent: Rgba, width: f32) {
        let Some(path) = pb.finish() else { return };
        let mut paint = Paint {
            anti_alias: true,
            ..Paint::default()
        };
        paint.set_color(accent.skia_bgra());
        let stroke = Stroke {
            width,
            line_cap: LineCap::Round,
            line_join: LineJoin::Round,
            ..Stroke::default()
        };
        let tx = self.tx();
        self.pixmap.stroke_path(&path, &paint, &stroke, tx, None);
    }

    pub fn draw_text(&mut self, text: &str, x: f32, y: f32, px: f32, is_bold: bool, color: Rgba) {
        self.draw_text_clipped(text, (x, y), px, is_bold, color, f32::INFINITY);
    }

    /// Physical-pixel HiDPI font blitter directly into BGRA `PixmapMut` (zero-copy Retina text).
    pub fn draw_text_clipped(
        &mut self,
        text: &str,
        pos: (f32, f32),
        px: f32,
        is_bold: bool,
        color: Rgba,
        max_w: f32,
    ) {
        if text.is_empty() || max_w <= 4.0 {
            return;
        }
        let (x, y) = pos;
        let s = self.scale;
        let px_q = (px * s).round().clamp(10.0, 96.0) as u16;
        let baseline = (y + px * 0.84) * s;
        let pw = self.pixmap.width() as i32;
        let ph = self.pixmap.height() as i32;
        let dst = self.pixmap.data_mut();
        // BGRA byte order matching softbuffer XRGB8888 (little-endian u32).
        let (cb, cg, cr, ca) = (color.2 as u32, color.1 as u32, color.0 as u32, color.3 as u32);

        let mut pen_x = x * s;
        let max_x = if max_w.is_finite() {
            (x + max_w) * s
        } else {
            f32::INFINITY
        };

        for ch in text.chars() {
            let (m, bitmap) = self.fonts.glyph(ch, px_q, is_bold);
            let adv = m.advance_width;
            if pen_x + adv > max_x && pen_x > x * s {
                break;
            }
            if m.width > 0 && m.height > 0 {
                let gx0 = (pen_x + m.xmin as f32).round() as i32;
                let gy0 = (baseline - m.height as f32 - m.ymin as f32).round() as i32;
                let gw = m.width as i32;
                let gh = m.height as i32;

                // Pre-clip glyph rectangle outside pixel loop to avoid per-pixel bounds checks.
                let row_start = (-gy0).max(0) as usize;
                let row_end = (ph - gy0).clamp(0, gh) as usize;
                let col_start = (-gx0).max(0) as usize;
                let col_end = (pw - gx0).clamp(0, gw) as usize;

                if row_start < row_end && col_start < col_end {
                    let stride = (pw as usize) * 4;
                    let dx_base = (gx0 + col_start as i32) as usize * 4;
                    let span_bytes = (col_end - col_start) * 4;

                    for row in row_start..row_end {
                        let dy = (gy0 + row as i32) as usize;
                        let src_off = row * m.width;
                        let src_span = &bitmap[src_off + col_start..src_off + col_end];
                        let dst_off = dy * stride + dx_base;
                        let dst_span = &mut dst[dst_off..dst_off + span_bytes];

                        for (px, &cov_u8) in dst_span.chunks_exact_mut(4).zip(src_span.iter()) {
                            let cov = cov_u8 as u32;
                            if cov == 0 {
                                continue;
                            }
                            if cov == 255 && ca == 255 {
                                px[0] = cb as u8;
                                px[1] = cg as u8;
                                px[2] = cr as u8;
                                px[3] = 255;
                                continue;
                            }
                            let a = if ca == 255 {
                                cov
                            } else {
                                let t = cov.wrapping_mul(ca).wrapping_add(128);
                                t.wrapping_add(t >> 8) >> 8
                            };
                            let inv = 255u32.wrapping_sub(a);
                            let rb = cb
                                .wrapping_mul(a)
                                .wrapping_add((px[0] as u32).wrapping_mul(inv))
                                .wrapping_add(128);
                            let rg = cg
                                .wrapping_mul(a)
                                .wrapping_add((px[1] as u32).wrapping_mul(inv))
                                .wrapping_add(128);
                            let rr = cr
                                .wrapping_mul(a)
                                .wrapping_add((px[2] as u32).wrapping_mul(inv))
                                .wrapping_add(128);
                            px[0] = (rb.wrapping_add(rb >> 8) >> 8) as u8;
                            px[1] = (rg.wrapping_add(rg >> 8) >> 8) as u8;
                            px[2] = (rr.wrapping_add(rr >> 8) >> 8) as u8;
                            px[3] = 255;
                        }
                    }
                }
            }
            pen_x += adv;
        }
    }
}

fn compute_ymax(
    channel: &RingChannel,
    start: usize,
    end: usize,
    fixed_max: Option<f32>,
    temp_unit: Option<TempUnit>,
) -> f32 {
    if let Some(m) = fixed_max {
        return match temp_unit {
            Some(tu) => tu.convert(m),
            None => m,
        };
    }
    let mut ymax = 10.0f32;
    for i in start..end {
        let raw = channel.get(i);
        if !raw.is_nan() {
            let v = match temp_unit {
                Some(tu) => tu.convert(raw),
                None => raw,
            };
            if v > ymax {
                ymax = v;
            }
        }
    }
    (ymax * 1.15).max(1.0)
}

fn rounded_rect_path(r: UiRect, radius: f32) -> Option<Path> {
    if r.w <= 0.1 || r.h <= 0.1 {
        return None;
    }
    let rad = radius.min(r.w * 0.5).min(r.h * 0.5).max(0.0);
    let mut pb = PathBuilder::new();
    if rad < 0.5 {
        pb.push_rect(SkRect::from_xywh(r.x, r.y, r.w, r.h)?);
        return pb.finish();
    }
    let k = 0.5522848 * rad;
    let (x0, y0, x1, y1) = (r.x, r.y, r.x + r.w, r.y + r.h);
    pb.move_to(x0 + rad, y0);
    pb.line_to(x1 - rad, y0);
    pb.cubic_to(x1 - rad + k, y0, x1, y0 + rad - k, x1, y0 + rad);
    pb.line_to(x1, y1 - rad);
    pb.cubic_to(x1, y1 - rad + k, x1 - rad + k, y1, x1 - rad, y1);
    pb.line_to(x0 + rad, y1);
    pb.cubic_to(x0 + rad - k, y1, x0, y1 - rad + k, x0, y1 - rad);
    pb.line_to(x0, y0 + rad);
    pb.cubic_to(x0, y0 + rad - k, x0 + rad - k, y0, x0 + rad, y0);
    pb.close();
    pb.finish()
}
