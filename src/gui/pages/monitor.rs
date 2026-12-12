//! Inspect one instant across all nine charts. Recording always uses live telemetry.

use crate::config::{poll_label, ChartWindow, POLL_PRESETS};
use crate::gui::actions::Action;
use crate::gui::canvas::{ButtonStyle, UiCanvas, UiRect};
use crate::gui::charts::{Charts, Metric};
use crate::gui::state::{AppUiState, RenderCtx};

const METRICS: [Metric; 9] = [
    Metric::Cpu,
    Metric::Gpu,
    Metric::Ram,
    Metric::CpuTemp,
    Metric::DiskRead,
    Metric::Download,
    Metric::GpuTemp,
    Metric::DiskWrite,
    Metric::Upload,
];

pub fn render(c: &mut UiCanvas<'_>, area: UiRect, state: &AppUiState, ctx: &RenderCtx<'_>) {
    let cfg = ctx.cfg;
    let p = c.palette;
    let paused = state.paused_monitor.is_some();
    let history = state.paused_monitor.as_ref().unwrap_or(ctx.history);
    let mut charts = Charts::new(cfg, history);
    let gap = if cfg.compact_density { 8.0 } else { 12.0 };
    let w = (area.w - 2.0 * gap) / 3.0;
    let h = (area.h - 28.0 - 3.0 * gap) / 3.0;
    let cell = |i: usize| {
        UiRect::new(
            area.x + (i % 3) as f32 * (w + gap),
            area.y + 28.0 + gap + (i / 3) as f32 * (h + gap),
            w,
            h,
        )
    };
    if !state.palette_open {
        charts.cursor = (0..METRICS.len()).find_map(|i| charts.hovered_index(c, cell(i)));
    }
    let status = if paused {
        ctx.tr("Paused", "Пауза")
    } else {
        ctx.tr("Live", "Активен")
    };
    let color = if paused {
        p.status_warn
    } else {
        p.accent_secondary
    };
    c.draw_circle(area.x + 6.0, area.y + 14.0, 4.0, color);
    c.draw_text(status, area.x + 18.0, area.y + 7.0, 13.0, true, color);

    let detail = match charts.cursor {
        Some(i) => format!(
            "{}  −{:.2} {}",
            ctx.tr("Sample", "Замер"),
            charts.window.age(i).as_secs_f32(),
            ctx.tr("s", "с")
        ),
        None => format!(
            "{}  {:.1} {}",
            ctx.tr("History", "История"),
            charts.window.span().as_secs_f32(),
            ctx.tr("s", "с")
        ),
    };
    c.draw_text(
        &detail,
        area.x + 92.0,
        area.y + 8.0,
        12.0,
        false,
        p.text_secondary,
    );

    let right = area.x + area.w;
    for (i, win) in ChartWindow::ALL.into_iter().enumerate() {
        c.draw_button(
            UiRect::new(right - 550.0 + i as f32 * 50.0, area.y, 44.0, 28.0),
            win.label(),
            ButtonStyle::toggle(cfg.chart_window == win),
            Some(Action::SelectChartWindow(win)),
        );
    }
    for (i, ms) in POLL_PRESETS.into_iter().enumerate() {
        let label = poll_label(ms, ctx.lang());
        c.draw_button(
            UiRect::new(right - 390.0 + i as f32 * 70.0, area.y, 64.0, 28.0),
            &label,
            ButtonStyle::toggle(cfg.poll_ms == ms),
            Some(Action::SelectPollMs(ms)),
        );
    }
    c.draw_button(
        UiRect::new(right - 100.0, area.y, 100.0, 28.0),
        if paused {
            ctx.tr("Resume", "Продолжить")
        } else {
            ctx.tr("Pause", "Пауза")
        },
        ButtonStyle::toggle(paused),
        Some(Action::TogglePauseMonitor),
    );
    for (i, metric) in METRICS.into_iter().enumerate() {
        charts.draw(c, cell(i), metric);
    }
}
