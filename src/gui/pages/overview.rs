//! Overview page: KPI cards, real-time load gauges, system/network/power info, and live charts.

use crate::config::ChartWindow;
use crate::sysfs::{fmt_bytes, fmt_duration_hm, fmt_freq, fmt_rate, fmt_temp, fmt_uptime};

use crate::gui::actions::Action;
use crate::gui::canvas::{ButtonStyle, ChartSpec, GaugeSpec, UiCanvas, UiRect};
use crate::gui::state::{AppUiState, OverviewChartGroup, Page, RenderCtx};

pub fn render(c: &mut UiCanvas<'_>, area: UiRect, state: &AppUiState, ctx: &RenderCtx<'_>) {
    let p = c.palette;
    let cfg = ctx.cfg;
    let f = ctx.frame;
    let h = ctx.history;
    let lang = ctx.lang();
    let gap = if cfg.compact_density { 8.0 } else { 12.0 };

    // Row 1: 4 clickable KPI cards
    let kpi_h = if cfg.compact_density { 94.0 } else { 104.0 };
    let kpi_w = (area.w - gap * 3.0) / 4.0;
    let kpis = [
        (
            "CPU",
            format!("{:.1}%", f.cpu.total_load),
            format!("{}  ·  {}", fmt_freq(f.cpu.avg_freq_mhz), fmt_temp(f.cpu.temp_c, cfg.temp_unit)),
            f.cpu
                .power_w
                .map(|w| format!("{} · {:.1} W", f.cpu.sched_ext, w))
                .unwrap_or_else(|| f.cpu.sched_ext.clone()),
            p.accent_primary,
            Page::Cpu,
        ),
        (
            "GPU",
            format!("{:.0}%", f.gpu.load_pct.unwrap_or(0.0)),
            if f.gpu.core_mhz.is_some() || f.gpu.temp_c.is_some() {
                format!("{}  ·  {}", fmt_freq(f.gpu.core_mhz), fmt_temp(f.gpu.temp_c, cfg.temp_unit))
            } else {
                format!(
                    "VRAM {} / {}",
                    fmt_bytes(f.gpu.vram_used.unwrap_or(0)),
                    fmt_bytes(f.gpu.vram_total.unwrap_or(0))
                )
            },
            if f.gpu.present { f.gpu.model.clone() } else { "N/A".into() },
            p.accent_secondary,
            Page::Gpu,
        ),
        (
            ctx.tr("Memory (RAM)", "Память (RAM)"),
            format!("{:.1}%", f.mem.percent_used),
            format!("{} / {}", fmt_bytes(f.mem.used), fmt_bytes(f.mem.total)),
            f.mem
                .zram
                .as_ref()
                .map(|z| format!("ZRAM {} ({:.2}x)", z.algo, z.ratio))
                .unwrap_or_else(|| {
                    format!(
                        "{} {:.0}%",
                        if cfg!(windows) { "Pagefile" } else { "Swap" },
                        f.mem.swap_pct
                    )
                }),
            p.accent_secondary,
            Page::Memory,
        ),
        (
            if cfg!(windows) {
                ctx.tr("Storage (C:)", "Накопитель (C:)")
            } else {
                ctx.tr("Storage (/)", "Накопитель (/)")
            },
            format!("{:.1}%", f.storage.root_pct),
            format!(
                "R {} · W {}",
                fmt_rate(f.storage.total_read_bps),
                fmt_rate(f.storage.total_write_bps),
            ),
            format!("{} / {}", fmt_bytes(f.storage.root_used), fmt_bytes(f.storage.root_total)),
            p.accent_primary,
            Page::Storage,
        ),
    ];

    for (i, (label, big, sub1, sub2, accent, target)) in kpis.iter().enumerate() {
        let r = UiRect::new(area.x + (kpi_w + gap) * i as f32, area.y, kpi_w, kpi_h);
        c.draw_card(r, true);
        c.register_hit(r, Action::Nav(*target));
        c.draw_text(label, r.x + 14.0, r.y + 10.0, 12.0, true, p.text_secondary);
        let arr_col = if c.hovered(r) { p.accent_primary } else { p.text_muted };
        c.draw_arrow_ne(r.x + r.w - 22.0, r.y + 12.0, arr_col);
        c.draw_text(big, r.x + 14.0, r.y + 28.0, 26.0, true, *accent);
        c.draw_text_clipped(sub1, (r.x + 14.0, r.y + kpi_h - 38.0), 11.5, false, p.text_primary, r.w - 28.0);
        c.draw_text_clipped(sub2, (r.x + 14.0, r.y + kpi_h - 21.0), 10.5, false, p.text_muted, r.w - 28.0);
    }

    // Row 2: Left real-time arc gauges | Right network, power & system summary
    let row2_y = area.y + kpi_h + gap;
    let row2_h = if cfg.compact_density { 174.0 } else { 188.0 };
    let left_w = area.w * 0.56;
    let right_w = area.w - left_w - gap;

    let gcard = UiRect::new(area.x, row2_y, left_w, row2_h);
    c.draw_card(gcard, false);
    c.draw_text(
        ctx.tr("Real-Time Load Gauges", "Мгновенная нагрузка"),
        gcard.x + 14.0,
        gcard.y + 12.0,
        13.0,
        true,
        p.text_primary,
    );
    let slot_w = gcard.w / 3.0;
    let radius = (slot_w * 0.28).clamp(38.0, 52.0);
    let cy = gcard.y + row2_h * 0.56;
    let cpu_t = if f.cpu.temp_c.is_some() {
        fmt_temp(f.cpu.temp_c, cfg.temp_unit)
    } else {
        fmt_freq(f.cpu.avg_freq_mhz)
    };
    let gpu_t = if f.gpu.temp_c.is_some() {
        fmt_temp(f.gpu.temp_c, cfg.temp_unit)
    } else {
        fmt_bytes(f.gpu.vram_used.unwrap_or(0))
    };
    let ram_u = fmt_bytes(f.mem.used);

    c.draw_arc_gauge(GaugeSpec {
        center: (gcard.x + slot_w * 0.5, cy),
        radius,
        pct: f.cpu.total_load,
        title: "CPU",
        subtitle: &cpu_t,
        accent: p.accent_primary,
    });
    c.draw_arc_gauge(GaugeSpec {
        center: (gcard.x + slot_w * 1.5, cy),
        radius,
        pct: f.gpu.load_pct.unwrap_or(0.0),
        title: "GPU",
        subtitle: &gpu_t,
        accent: p.accent_secondary,
    });
    c.draw_arc_gauge(GaugeSpec {
        center: (gcard.x + slot_w * 2.5, cy),
        radius,
        pct: f.mem.percent_used,
        title: "RAM",
        subtitle: &ram_u,
        accent: p.accent_secondary,
    });

    let icard = UiRect::new(area.x + left_w + gap, row2_y, right_w, row2_h);
    c.draw_card(icard, true);
    c.register_hit(icard, Action::Nav(Page::Performance));
    c.draw_text(
        ctx.tr("Network, Power & System", "Сеть, питание и система"),
        icard.x + 14.0,
        icard.y + 12.0,
        13.0,
        true,
        p.text_primary,
    );
    let ic_arr = if c.hovered(icard) { p.accent_primary } else { p.text_muted };
    c.draw_arrow_ne(icard.x + icard.w - 22.0, icard.y + 14.0, ic_arr);

    let rows_info = [
        (ctx.tr("Network", "Сеть"), format_net_summary(f)),
        (ctx.tr("Battery", "Батарея"), format_battery_summary(f, lang)),
        (ctx.tr("System", "Система"), format!("{} · {}", f.system.distro, f.system.session)),
        (ctx.tr("Kernel", "Ядро"), f.system.kernel.clone()),
        (ctx.tr("Profile", "Профиль"), format_profile_summary(f)),
        (ctx.tr("Uptime", "Аптайм"), format_uptime_summary(f, lang)),
    ];

    let mut iy = icard.y + 38.0;
    let step = if cfg.compact_density { 21.0 } else { 23.0 };
    for (k, v) in rows_info {
        c.draw_text(k, icard.x + 14.0, iy, 11.5, true, p.text_muted);
        c.draw_text_clipped(&v, (icard.x + 86.0, iy), 11.5, false, p.text_primary, icard.w - 100.0);
        iy += step;
    }

    // Row 3 toolbar: history window (1m | 3m | 5m) + chart group switcher
    let win_y = row2_y + row2_h + (gap * 0.65);
    c.draw_text(ctx.tr("Live History:", "Живые графики:"), area.x + 2.0, win_y + 4.0, 11.5, true, p.text_muted);
    for (i, win) in ChartWindow::ALL.iter().enumerate() {
        c.draw_button(
            UiRect::new(area.x + 114.0 + i as f32 * 48.0, win_y, 42.0, 22.0),
            win.label(),
            ButtonStyle::toggle(cfg.chart_window == *win),
            Some(Action::SelectChartWindow(*win)),
        );
    }

    let gx = area.x + area.w - 296.0;
    c.draw_button(
        UiRect::new(gx, win_y, 134.0, 22.0),
        "CPU · GPU · RAM",
        ButtonStyle::toggle(state.overview_chart_group == OverviewChartGroup::Core),
        Some(Action::OverviewChartGroup(OverviewChartGroup::Core)),
    );
    c.draw_button(
        UiRect::new(gx + 142.0, win_y, 154.0, 22.0),
        ctx.tr("Net · Disk · Temp", "Сеть · Диск · Темп"),
        ButtonStyle::toggle(state.overview_chart_group == OverviewChartGroup::IoAndThermals),
        Some(Action::OverviewChartGroup(OverviewChartGroup::IoAndThermals)),
    );

    // Row 3: 3 live gradient area charts
    let row3_y = win_y + 28.0;
    let row3_h = (area.y + area.h - row3_y).max(140.0);
    let ch_w = (area.w - gap * 2.0) / 3.0;
    let r0 = UiRect::new(area.x, row3_y, ch_w, row3_h);
    let r1 = UiRect::new(area.x + ch_w + gap, row3_y, ch_w, row3_h);
    let r2 = UiRect::new(area.x + (ch_w + gap) * 2.0, row3_y, ch_w, row3_h);

    match state.overview_chart_group {
        OverviewChartGroup::Core => {
            c.draw_area_chart(r0, ChartSpec {
                title: ctx.tr("CPU Load", "Загрузка CPU"),
                unit: "%",
                channel: &h.cpu_load,
                window: cfg.chart_window,
                fixed_max: Some(100.0),
                accent: p.accent_primary,
                temp_unit: None,
            });
            c.draw_area_chart(r1, ChartSpec {
                title: ctx.tr("GPU Load", "Загрузка GPU"),
                unit: "%",
                channel: &h.gpu_load,
                window: cfg.chart_window,
                fixed_max: Some(100.0),
                accent: p.accent_secondary,
                temp_unit: None,
            });
            c.draw_area_chart(r2, ChartSpec {
                title: ctx.tr("RAM Usage", "Использование RAM"),
                unit: "%",
                channel: &h.ram_pct,
                window: cfg.chart_window,
                fixed_max: Some(100.0),
                accent: p.accent_secondary,
                temp_unit: None,
            });
        }
        OverviewChartGroup::IoAndThermals => {
            c.draw_area_chart(r0, ChartSpec {
                title: ctx.tr("Network RX (MiB/s)", "Сеть RX (MiB/s)"),
                unit: " MiB/s",
                channel: &h.net_rx_mbps,
                window: cfg.chart_window,
                fixed_max: None,
                accent: p.accent_secondary,
                temp_unit: None,
            });
            c.draw_area_chart(r1, ChartSpec {
                title: ctx.tr("Disk Write (MiB/s)", "Диск Запись (MiB/s)"),
                unit: " MiB/s",
                channel: &h.disk_write_mbps,
                window: cfg.chart_window,
                fixed_max: None,
                accent: p.accent_primary,
                temp_unit: None,
            });
            c.draw_area_chart(r2, ChartSpec {
                title: ctx.tr("CPU Temperature", "Температура CPU"),
                unit: " °C",
                channel: &h.cpu_temp,
                window: cfg.chart_window,
                fixed_max: Some(105.0),
                accent: p.status_warn,
                temp_unit: Some(cfg.temp_unit),
            });
        }
    }
}

fn format_net_summary(f: &crate::telemetry::TelemetryFrame) -> String {
    let mut s = format!(
        "{} ({}) · D:{} U:{}",
        f.net.primary_iface,
        f.net.ipv4,
        fmt_rate(f.net.rx_bps),
        fmt_rate(f.net.tx_bps),
    );
    if let Some(dbm) = f.net.wifi_dbm {
        s.push_str(&format!(" · {:.0}dBm", dbm));
    }
    if !f.net.vpn_iface.is_empty() {
        s.push_str(&format!(" · VPN:{}", f.net.vpn_iface));
    }
    s
}

fn format_battery_summary(f: &crate::telemetry::TelemetryFrame, lang: crate::config::Lang) -> String {
    if !f.power.has_battery {
        return "AC Power".into();
    }
    let mut s = format!(
        "{:.0}% · {} · {}",
        f.power.capacity_pct.unwrap_or(0.0),
        f.power.status,
        f.power
            .power_w
            .map(|w| format!("{:.1}W", w))
            .unwrap_or_else(|| "AC".into()),
    );
    if let Some(rem) = f.power.time_rem_sec {
        s.push_str(&format!(" · {}", fmt_duration_hm(rem, lang)));
    } else if let (Some(now), Some(full)) = (f.power.energy_now_wh, f.power.energy_full_wh) {
        s.push_str(&format!(" · {:.1}/{:.1}Wh", now, full));
    }
    s.push_str(&format!(
        " · {} {:.0}%",
        lang.tr("Health", "Износ"),
        f.power.health_pct.unwrap_or(100.0),
    ));
    s
}

fn format_profile_summary(f: &crate::telemetry::TelemetryFrame) -> String {
    if cfg!(windows) {
        return format!("{} · {}", f.system.active_profile, f.cpu.sched_ext);
    }
    let epp_short = match f.cpu.epp.as_str() {
        "balance_performance" => "bal_perf",
        "balance_power" => "bal_pwr",
        other => other,
    };
    format!("TuneD: {} · {} ({})", f.system.active_profile, f.cpu.governor, epp_short)
}

fn format_uptime_summary(f: &crate::telemetry::TelemetryFrame, lang: crate::config::Lang) -> String {
    let up = fmt_uptime(f.system.uptime_sec, lang);
    if let Some((_, rpm)) = f.system.fans.iter().find(|(_, rpm)| *rpm > 0) {
        format!("{}  ·  Fan: {} RPM", up, rpm)
    } else if !f.system.fans.is_empty() {
        format!("{}  ·  Fan: {}", up, lang.tr("Idle", "Тихий"))
    } else {
        up
    }
}
