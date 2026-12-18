//! Shared chart rendering for Overview, hardware details and the live monitor.

use tiny_skia::PathBuilder;

use crate::config::{AppConfig, TempUnit};
use crate::ring_buffer::{HistoryStore, TimeWindow};

use super::canvas::{UiCanvas, UiRect};

#[derive(Clone, Copy)]
pub enum Metric {
    Cpu,
    Gpu,
    Ram,
    Swap,
    CpuTemp,
    CpuClock,
    GpuTemp,
    DiskRead,
    DiskWrite,
    Download,
    Upload,
}

#[derive(Clone, Copy)]
enum Unit {
    Percent,
    Clock,
    Temperature(TempUnit),
    Rate,
}

impl Unit {
    // All values on one chart use the same unit, including its summary.
    fn scale(self, max: f32) -> (f32, &'static str, f32) {
        match self {
            Self::Clock => (0.001," GHz",(max * 1.08).max(1000.)),
            Self::Percent => (1.0, "%", 100.0),
            Self::Temperature(t) => (1.0, t.suffix(), max.max(105.0)),
            Self::Rate => {
                let (factor, label) = match max {
                    v if v >= 1024.0 => (1.0 / 1024.0, " GiB/s"),
                    v if v >= 1.0 => (1.0, " MiB/s"),
                    v if v >= 1.0 / 1024.0 => (1024.0, " KiB/s"),
                    _ => (1048576.0, " B/s"),
                };
                (factor, label, (max * 1.15).max(1.0 / 1048576.0))
            }
        }
    }

    fn display(self, raw: f32, factor: f32) -> f32 {
        match self {
            Self::Temperature(t) => t.convert(raw),
            _ => raw * factor,
        }
    }
}

pub struct Charts<'a> {
    cfg: &'a AppConfig,
    history: &'a HistoryStore,
    pub window: TimeWindow<'a>,
    pub cursor: Option<usize>,
}

impl<'a> Charts<'a> {
    pub fn new(cfg: &'a AppConfig, history: &'a HistoryStore) -> Self {
        Self {
            cfg,
            history,
            window: history.window(cfg.chart_window),
            cursor: None,
        }
    }

    fn plot(r: UiRect) -> UiRect {
        UiRect::new(r.x + 14.0, r.y + 35.0, r.w - 28.0, (r.h - 62.0).max(24.0))
    }

    pub fn hovered_index(&self, c: &UiCanvas<'_>, r: UiRect) -> Option<usize> {
        let plot = Self::plot(r);
        if !c.hovered(plot) {
            return None;
        }
        self.window.nearest((c.mouse_x - plot.x) / plot.w)
    }

    pub fn draw(&self, c: &mut UiCanvas<'_>, r: UiRect, metric: Metric) {
        let p = c.palette;
        let h = self.history;
        let lang = self.cfg.lang;
        let temp = Unit::Temperature(self.cfg.temp_unit);
        let (title, channel, unit, accent) = match metric {
            Metric::Cpu => (
                lang.tr("CPU load", "Загрузка CPU"),
                &h.cpu_load,
                Unit::Percent,
                p.accent_primary,
            ),
            Metric::Gpu => (
                lang.tr("GPU load", "Загрузка GPU"),
                &h.gpu_load,
                Unit::Percent,
                p.accent_secondary,
            ),
            Metric::Ram => (
                lang.tr("RAM usage", "Память RAM"),
                &h.ram_pct,
                Unit::Percent,
                p.accent_primary,
            ),
            Metric::Swap => (
                if cfg!(windows) { "Pagefile" } else { "Swap" },
                &h.swap_pct,
                Unit::Percent,
                p.accent_secondary,
            ),
            Metric::CpuClock => (lang.tr("CPU clock","Частота CPU"),&h.cpu_clock,Unit::Clock,p.accent_secondary),
            Metric::CpuTemp => (
                lang.tr("CPU temperature", "Температура CPU"),
                &h.cpu_temp,
                temp,
                p.status_warn,
            ),
            Metric::GpuTemp => (
                lang.tr("GPU temperature", "Температура GPU"),
                &h.gpu_temp,
                temp,
                p.status_warn,
            ),
            Metric::DiskRead => (
                lang.tr("Disk read", "Чтение диска"),
                &h.disk_read_mbps,
                Unit::Rate,
                p.accent_secondary,
            ),
            Metric::DiskWrite => (
                lang.tr("Disk write", "Запись на диск"),
                &h.disk_write_mbps,
                Unit::Rate,
                p.accent_primary,
            ),
            Metric::Download => (
                lang.tr("Download", "Сеть · приём"),
                &h.net_rx_mbps,
                Unit::Rate,
                p.accent_secondary,
            ),
            Metric::Upload => (
                lang.tr("Upload", "Сеть · отдача"),
                &h.net_tx_mbps,
                Unit::Rate,
                p.accent_primary,
            ),
        };

        c.draw_card(r, false);
        let plot = Self::plot(r);
        c.chart_rects.push(plot);
        let stats = channel.stats(self.window.indices().len());
        let Some((min, avg, max)) = stats else {
            c.draw_text(title, plot.x, r.y + 11.0, 13.0, true, p.text_primary);
            let msg = lang.tr("No data", "Нет данных");
            let w = c.measure(msg, 12.0, false);
            c.draw_text(
                msg,
                plot.x + (plot.w - w) * 0.5,
                plot.y + plot.h * 0.5 - 6.0,
                12.0,
                false,
                p.text_muted,
            );
            return;
        };
        let (factor, suffix, ymax) = unit.scale(max);
        let display = |v| unit.display(v, factor);
        let cursor = self.cursor.or_else(|| self.hovered_index(c, r));
        let index = cursor.unwrap_or(channel.len() - 1);
        let value = channel.get(index);
        let label = if value.is_finite() {
            format!("{:.1}{}", display(value), suffix)
        } else {
            "—".into()
        };
        let w = c.measure(&label, 14.0, true);
        c.draw_text_clipped(
            title,
            (plot.x, r.y + 11.0),
            13.0,
            true,
            p.text_primary,
            plot.w - w - 6.0,
        );
        c.draw_text(&label, plot.x + plot.w - w, r.y + 10.0, 14.0, true, accent);

        let floor = plot.y + plot.h;
        let grid = p.border.with_alpha(if p.is_dark { 100 } else { 145 });
        for i in 0..=3 {
            let y = plot.y + plot.h * (i as f32 / 3.0);
            c.draw_line(plot.x, y, plot.x + plot.w, y, grid, 1.0);
        }
        let x_at = |i| plot.x + plot.w * self.window.position(i);
        let y_at = |v: f32| floor - plot.h * (v / ymax).clamp(0.0, 1.0);
        let mut line = PathBuilder::new();
        let mut area = PathBuilder::new();
        let mut connected = false;
        // Start a new subpath after every unavailable reading. Never draw a drop to zero.
        for i in self.window.indices() {
            let raw = channel.get(i);
            if !raw.is_finite() {
                continue;
            }
            let (x, y) = (x_at(i), y_at(raw));
            let next = channel.get(i + 1).is_finite();
            if connected {
                line.line_to(x, y);
                area.line_to(x, y);
            } else if next {
                line.move_to(x, y);
                area.move_to(x, floor);
                area.line_to(x, y);
            } else {
                c.draw_circle(x, y, 2.5, accent);
            }
            if connected && !next {
                area.line_to(x, floor);
                area.close();
            }
            connected = next;
        }
        c.fill_area_gradient(area, plot.y, floor, accent, 96, 6);
        c.stroke_chart_line(line, accent, 2.0);
        let x = x_at(index);
        if cursor.is_some() {
            c.draw_line(x, plot.y, x, floor, p.text_muted, 1.0);
        }
        if value.is_finite() {
            c.draw_circle(x, y_at(value), 3.6, accent);
            c.draw_circle(x, y_at(value), 1.6, p.bg_card);
        }
        let footer = format!(
            "{} {:.1}   ·   {} {:.1}   ·   {} {:.1}",
            lang.tr("Min", "Мин"),
            display(min),
            lang.tr("Avg", "Сред"),
            display(avg),
            lang.tr("Max", "Макс"),
            display(max)
        );
        let tag = match cursor {
            Some(i) => format!(
                "−{:.1} {}",
                self.window.age(i).as_secs_f32(),
                lang.tr("s", "с")
            ),
            None => self.cfg.chart_window.label().to_string(),
        };
        let tag_w = c.measure(&tag, 10.5, true);
        let y = r.y + r.h - 19.0;
        let show_tag = c.measure(&footer, 10.5, false) + tag_w + 8.0 <= plot.w;
        c.draw_text_clipped(&footer, (plot.x, y), 10.5, false, p.text_muted, plot.w);
        if show_tag {
            c.draw_text(&tag, plot.x + plot.w - tag_w, y, 10.5, true, p.text_muted);
        }
    }
}
