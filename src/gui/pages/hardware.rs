//! Hardware telemetry pages: CPU, GPU, Memory (RAM/Swap/ZRAM), and Storage.

use crate::sysfs::{fmt_bytes, fmt_freq, fmt_rate, fmt_temp};

use crate::gui::actions::Action;
use crate::gui::canvas::{ButtonStyle, ChartSpec, UiCanvas, UiRect};
use crate::gui::state::RenderCtx;

pub fn render_cpu(c: &mut UiCanvas<'_>, area: UiRect, ctx: &RenderCtx<'_>) {
    let p = c.palette;
    let f = ctx.frame;
    let h = ctx.history;
    let cfg = ctx.cfg;
    let gap = 12.0;

    let top = UiRect::new(area.x, area.y, area.w, 86.0);
    c.draw_card(top, false);
    c.draw_text_clipped(&f.cpu.model, (top.x + 16.0, top.y + 12.0), 16.0, true, p.text_primary, top.w - 32.0);

    let boost_s = match f.cpu.boost {
        Some(true) => " · Boost: ON",
        Some(false) => " · Boost: OFF",
        None => "",
    };
    let specs = format!(
        "{}C / {}T  ·  {}  ·  Driver: {}  ·  Gov: {} ({})  ·  Sched: {}{}",
        f.cpu.physical_cores,
        f.cpu.logical_threads,
        f.cpu.caches,
        f.cpu.driver,
        f.cpu.governor,
        f.cpu.epp,
        f.cpu.sched_ext,
        boost_s,
    );
    c.draw_text_clipped(&specs, (top.x + 16.0, top.y + 38.0), 12.0, false, p.text_secondary, top.w - 32.0);

    let power_s = f
        .cpu
        .power_w
        .map(|w| format!("{:.1} W ({})", w, f.cpu.power_label))
        .unwrap_or_else(|| "N/A".into());
    let stats = format!(
        "{}: {:.1}%   ·   {}: {} (min {} / max {})   ·   {}: {}   ·   {}: {}",
        ctx.tr("Load", "Загрузка"),
        f.cpu.total_load,
        ctx.tr("Clock", "Частота"),
        fmt_freq(f.cpu.avg_freq_mhz),
        fmt_freq(f.cpu.min_freq_mhz),
        fmt_freq(f.cpu.max_freq_mhz),
        ctx.tr("Temp", "Темп"),
        fmt_temp(f.cpu.temp_c, cfg.temp_unit),
        ctx.tr("Power", "Мощность"),
        power_s,
    );
    c.draw_text_clipped(&stats, (top.x + 16.0, top.y + 59.0), 12.0, true, p.accent_primary, top.w - 32.0);

    let mid_y = top.y + top.h + gap;
    let mid_h = 195.0;
    let half_w = (area.w - gap) * 0.5;
    c.draw_area_chart(
        UiRect::new(area.x, mid_y, half_w, mid_h),
        ChartSpec {
            title: ctx.tr("CPU Load History", "История загрузки CPU"),
            unit: "%",
            channel: &h.cpu_load,
            window: cfg.chart_window,
            fixed_max: Some(100.0),
            accent: p.accent_primary,
            temp_unit: None,
        },
    );
    c.draw_area_chart(
        UiRect::new(area.x + half_w + gap, mid_y, half_w, mid_h),
        ChartSpec {
            title: ctx.tr("CPU Temperature", "Температура CPU"),
            unit: " °C",
            channel: &h.cpu_temp,
            window: cfg.chart_window,
            fixed_max: Some(105.0),
            accent: p.status_warn,
            temp_unit: Some(cfg.temp_unit),
        },
    );

    let grid_y = mid_y + mid_h + gap;
    let grid_h = (area.y + area.h - grid_y).max(160.0);
    let gcard = UiRect::new(area.x, grid_y, area.w, grid_h);
    c.draw_card(gcard, false);
    c.draw_text(
        ctx.tr("Per-Thread Load & Clocks", "Загрузка по потокам"),
        gcard.x + 14.0,
        gcard.y + 11.0,
        13.0,
        true,
        p.text_primary,
    );

    let count = f.cpu.cores.len().max(1);
    let cols = if count >= 12 { 4 } else if count >= 6 { 3 } else { 2 };
    let rows = count.div_ceil(cols);
    let pad = 14.0;
    let cell_gap = 8.0;
    let cw = (gcard.w - pad * 2.0 - cell_gap * (cols as f32 - 1.0)) / cols as f32;
    let ch = ((gcard.h - 46.0 - cell_gap * (rows as f32 - 1.0)) / rows as f32).clamp(28.0, 56.0);
    let cell_bg = p.bg_elevated.with_alpha(if c.is_glass() { 155 } else { 255 });

    for (i, core) in f.cpu.cores.iter().enumerate() {
        let x = gcard.x + pad + (cw + cell_gap) * (i % cols) as f32;
        let y = gcard.y + 36.0 + (ch + cell_gap) * (i / cols) as f32;
        if y + ch > gcard.y + gcard.h - 4.0 {
            break;
        }
        c.fill_rounded_rect(UiRect::new(x, y, cw, ch), 6.0, cell_bg);
        c.draw_text(&format!("C{:02}  {:4.0}%", core.id, core.load_pct), x + 8.0, y + 5.0, 11.5, true, p.text_primary);
        let fstr = fmt_freq(core.freq_mhz);
        let fw = c.measure(&fstr, 10.5, false);
        c.draw_text(&fstr, x + cw - fw - 8.0, y + 6.0, 10.5, false, p.text_muted);

        let bar_col = if core.load_pct >= 85.0 {
            p.status_crit
        } else if core.load_pct >= 65.0 {
            p.status_warn
        } else {
            p.accent_primary
        };
        c.draw_progress_bar(UiRect::new(x + 8.0, y + ch - 12.0, cw - 16.0, 6.0), core.load_pct, bar_col);
    }
}

pub fn render_gpu(c: &mut UiCanvas<'_>, area: UiRect, ctx: &RenderCtx<'_>) {
    let p = c.palette;
    let f = ctx.frame;
    let h = ctx.history;
    let cfg = ctx.cfg;
    let gap = 12.0;

    let top = UiRect::new(area.x, area.y, area.w, 96.0);
    c.draw_card(top, false);
    c.draw_text_clipped(&f.gpu.model, (top.x + 16.0, top.y + 12.0), 16.0, true, p.text_primary, top.w - 220.0);

    let sub = format!(
        "{}: {}  ·  Driver: {}  ·  Vendor: {}  ·  Profile: {}",
        if cfg!(windows) { "Adapter" } else { "DRM" },
        f.gpu.card_id, f.gpu.driver, f.gpu.vendor, f.gpu.power_profile,
    );
    c.draw_text_clipped(&sub, (top.x + 16.0, top.y + 38.0), 12.0, false, p.text_secondary, top.w - 220.0);

    let live = format!(
        "{}: {:.0}%   ·   Core: {}   ·   Mem: {}   ·   Temp: {}   ·   Power: {}   ·   Fan: {}",
        ctx.tr("Load", "Загрузка"),
        f.gpu.load_pct.unwrap_or(0.0),
        fmt_freq(f.gpu.core_mhz),
        fmt_freq(f.gpu.mem_mhz),
        fmt_temp(f.gpu.temp_c, cfg.temp_unit),
        f.gpu.power_w.map(|w| format!("{:.1} W", w)).unwrap_or_else(|| "N/A".into()),
        f.gpu.fan_rpm.map(|r| format!("{} RPM", r)).unwrap_or_else(|| "N/A".into()),
    );
    c.draw_text_clipped(&live, (top.x + 16.0, top.y + 62.0), 12.0, true, p.accent_secondary, top.w - 32.0);

    if ctx.integ.lact_installed {
        c.draw_button(
            UiRect::new(top.x + top.w - 156.0, top.y + 14.0, 140.0, 32.0),
            if cfg!(windows) { "GPU Tool" } else { "Open LACT" },
            ButtonStyle::Primary,
            Some(Action::LaunchLact),
        );
    }

    let mem_y = top.y + top.h + gap;
    let mem_card = UiRect::new(area.x, mem_y, area.w, 114.0);
    c.draw_card(mem_card, false);
    c.draw_text(
        if cfg!(windows) {
            ctx.tr("GPU Memory (Dedicated VRAM / Shared)", "Видеопамять (VRAM / Общая)")
        } else {
            ctx.tr("GPU Memory (VRAM / GTT)", "Видеопамять (VRAM / GTT)")
        },
        mem_card.x + 16.0,
        mem_card.y + 12.0,
        13.0,
        true,
        p.text_primary,
    );

    let (vu, vt) = (f.gpu.vram_used.unwrap_or(0), f.gpu.vram_total.unwrap_or(0));
    let vpct = if vt > 0 { vu as f32 * 100.0 / vt as f32 } else { 0.0 };
    c.draw_text(
        &format!("VRAM: {} / {} ({:.1}%)", fmt_bytes(vu), fmt_bytes(vt), vpct),
        mem_card.x + 16.0,
        mem_card.y + 38.0,
        12.0,
        false,
        p.text_secondary,
    );
    c.draw_progress_bar(UiRect::new(mem_card.x + 16.0, mem_card.y + 56.0, mem_card.w - 32.0, 10.0), vpct, p.accent_primary);

    let (gu, gt) = (f.gpu.gtt_used.unwrap_or(0), f.gpu.gtt_total.unwrap_or(0));
    let gpct = if gt > 0 { gu as f32 * 100.0 / gt as f32 } else { 0.0 };
    let shared_lbl = if cfg!(windows) {
        if gt > 0 {
            format!("Shared: {} / {} ({:.1}%)", fmt_bytes(gu), fmt_bytes(gt), gpct)
        } else {
            format!("Shared: {}", fmt_bytes(gu))
        }
    } else {
        format!("GTT: {} / {} ({:.1}%)", fmt_bytes(gu), fmt_bytes(gt), gpct)
    };
    c.draw_text(
        &shared_lbl,
        mem_card.x + 16.0,
        mem_card.y + 74.0,
        12.0,
        false,
        p.text_secondary,
    );
    c.draw_progress_bar(UiRect::new(mem_card.x + 16.0, mem_card.y + 92.0, mem_card.w - 32.0, 10.0), gpct, p.accent_secondary);

    let ch_y = mem_y + mem_card.h + gap;
    let ch_h = (area.y + area.h - ch_y).max(160.0);
    let half_w = (area.w - gap) * 0.5;
    c.draw_area_chart(
        UiRect::new(area.x, ch_y, half_w, ch_h),
        ChartSpec {
            title: ctx.tr("GPU Utilization", "Загрузка GPU"),
            unit: "%",
            channel: &h.gpu_load,
            window: cfg.chart_window,
            fixed_max: Some(100.0),
            accent: p.accent_primary,
            temp_unit: None,
        },
    );
    c.draw_area_chart(
        UiRect::new(area.x + half_w + gap, ch_y, half_w, ch_h),
        ChartSpec {
            title: ctx.tr("GPU Temperature", "Температура GPU"),
            unit: " °C",
            channel: &h.gpu_temp,
            window: cfg.chart_window,
            fixed_max: Some(105.0),
            accent: p.status_warn,
            temp_unit: Some(cfg.temp_unit),
        },
    );
}

pub fn render_memory(c: &mut UiCanvas<'_>, area: UiRect, ctx: &RenderCtx<'_>) {
    let p = c.palette;
    let f = ctx.frame;
    let h = ctx.history;
    let cfg = ctx.cfg;
    let gap = 12.0;

    let top = UiRect::new(area.x, area.y, area.w, 152.0);
    c.draw_card(top, false);
    c.draw_text(
        ctx.tr("Memory Composition", "Состав оперативной памяти"),
        top.x + 16.0,
        top.y + 12.0,
        14.0,
        true,
        p.text_primary,
    );

    let ram_line = format!(
        "{}: {} / {} ({:.1}%)   ·   {}: {}   ·   {}: {}   ·   Buffers: {}",
        ctx.tr("Used", "Занято"),
        fmt_bytes(f.mem.used),
        fmt_bytes(f.mem.total),
        f.mem.percent_used,
        ctx.tr("Available", "Доступно"),
        fmt_bytes(f.mem.available),
        ctx.tr("Cached", "Кэш"),
        fmt_bytes(f.mem.cached),
        fmt_bytes(f.mem.buffers),
    );
    c.draw_text_clipped(&ram_line, (top.x + 16.0, top.y + 36.0), 12.0, false, p.text_secondary, top.w - 32.0);

    let tot = f.mem.total.max(1) as f32;
    let used_pct = f.mem.used as f32 * 100.0 / tot;
    let cache_pct = (f.mem.cached as f32 * 100.0 / tot).min((100.0 - used_pct).max(0.0));
    let buf_pct = (f.mem.buffers as f32 * 100.0 / tot).min((100.0 - used_pct - cache_pct).max(0.0));
    c.draw_segmented_bar(
        UiRect::new(top.x + 16.0, top.y + 58.0, top.w - 32.0, 13.0),
        &[
            (used_pct, p.accent_primary),
            (cache_pct, p.accent_secondary),
            (buf_pct, p.status_warn),
        ],
    );

    let leg_y = top.y + 78.0;
    let mut lx = top.x + 16.0;
    let legend = [
        (p.accent_primary, ctx.tr("Active Used", "Активная")),
        (p.accent_secondary, ctx.tr("Page Cache", "Файловый кэш")),
        (p.status_warn, "Buffers"),
        (p.track_bg, ctx.tr("Free", "Свободно")),
    ];
    for (col, lbl) in legend {
        c.draw_circle(lx + 4.0, leg_y + 6.0, 4.0, col);
        c.draw_text(lbl, lx + 12.0, leg_y, 10.5, false, p.text_muted);
        lx += c.measure(lbl, 10.5, false) + 28.0;
    }

    let swap_name = if cfg!(windows) { "Pagefile" } else { "Swap" };
    let swap_line = format!(
        "{}: {} / {} ({:.1}%)   ·   In: {}   ·   Out: {}",
        swap_name,
        fmt_bytes(f.mem.swap_used),
        fmt_bytes(f.mem.swap_total),
        f.mem.swap_pct,
        fmt_rate(f.mem.swap_in_bps),
        fmt_rate(f.mem.swap_out_bps),
    );
    c.draw_text_clipped(&swap_line, (top.x + 16.0, top.y + 102.0), 12.0, false, p.text_secondary, top.w - 32.0);
    c.draw_progress_bar(UiRect::new(top.x + 16.0, top.y + 124.0, top.w - 32.0, 10.0), f.mem.swap_pct, p.accent_secondary);

    let zy = top.y + top.h + gap;
    let zcard = UiRect::new(area.x, zy, area.w, 80.0);
    c.draw_card(zcard, false);
    c.draw_text(
        if cfg!(windows) { "Memory Compression / Pagefile" } else { "ZRAM" },
        zcard.x + 16.0,
        zcard.y + 12.0,
        14.0,
        true,
        p.accent_secondary,
    );
    if let Some(ref z) = f.mem.zram {
        let ztxt = format!(
            "{}  ·  Algorithm: {}  ·  Original: {}  ->  Compressed: {}  ({:.2}x ratio)",
            z.name,
            z.algo,
            fmt_bytes(z.orig_bytes),
            fmt_bytes(z.compr_bytes),
            z.ratio,
        );
        c.draw_text_clipped(&ztxt, (zcard.x + 16.0, zcard.y + 40.0), 12.5, false, p.text_primary, zcard.w - 32.0);
    } else {
        c.draw_text(
            if cfg!(windows) {
                ctx.tr(
                    "Windows Memory Compression is managed automatically by NT Kernel",
                    "Сжатие памяти Windows управляется ядром NT автоматически",
                )
            } else {
                ctx.tr("No active ZRAM devices detected", "Устройства ZRAM не обнаружены")
            },
            zcard.x + 16.0,
            zcard.y + 40.0,
            12.5,
            false,
            p.text_muted,
        );
    }

    let cy = zy + zcard.h + gap;
    let ch = (area.y + area.h - cy).max(160.0);
    let half_w = (area.w - gap) * 0.5;
    c.draw_area_chart(
        UiRect::new(area.x, cy, half_w, ch),
        ChartSpec {
            title: ctx.tr("RAM Usage (%)", "Использование RAM (%)"),
            unit: "%",
            channel: &h.ram_pct,
            window: cfg.chart_window,
            fixed_max: Some(100.0),
            accent: p.accent_primary,
            temp_unit: None,
        },
    );
    c.draw_area_chart(
        UiRect::new(area.x + half_w + gap, cy, half_w, ch),
        ChartSpec {
            title: ctx.tr("Swap Usage (%)", "Использование Swap (%)"),
            unit: "%",
            channel: &h.swap_pct,
            window: cfg.chart_window,
            fixed_max: Some(100.0),
            accent: p.accent_secondary,
            temp_unit: None,
        },
    );
}

pub fn render_storage(c: &mut UiCanvas<'_>, area: UiRect, ctx: &RenderCtx<'_>) {
    let p = c.palette;
    let f = ctx.frame;
    let h = ctx.history;
    let cfg = ctx.cfg;
    let gap = 12.0;

    let dcard = UiRect::new(area.x, area.y, area.w, 155.0);
    c.draw_card(dcard, false);
    c.draw_text(
        ctx.tr("Physical Drives", "Физические накопители"),
        dcard.x + 14.0,
        dcard.y + 11.0,
        13.5,
        true,
        p.text_primary,
    );

    let mut dy = dcard.y + 38.0;
    for (ox, title) in [
        (14.0, "DEV"),
        (100.0, "MODEL"),
        (360.0, "SIZE"),
        (470.0, "READ"),
        (590.0, "WRITE"),
        (715.0, "TEMP"),
    ] {
        c.draw_text(title, dcard.x + ox, dy, 11.0, true, p.text_muted);
    }
    dy += 20.0;
    for d in f.storage.disks.iter().take(4) {
        c.draw_text(&d.name, dcard.x + 14.0, dy, 12.0, true, p.accent_primary);
        c.draw_text_clipped(
            &format!("{} ({})", d.model, d.dtype),
            (dcard.x + 100.0, dy),
            12.0,
            false,
            p.text_primary,
            250.0,
        );
        c.draw_text(&fmt_bytes(d.size_bytes), dcard.x + 360.0, dy, 12.0, false, p.text_secondary);
        c.draw_text(&fmt_rate(d.read_bps), dcard.x + 470.0, dy, 12.0, false, p.accent_secondary);
        c.draw_text(&fmt_rate(d.write_bps), dcard.x + 590.0, dy, 12.0, false, p.status_warn);
        c.draw_text(&fmt_temp(d.temp_c, cfg.temp_unit), dcard.x + 715.0, dy, 12.0, true, p.text_primary);
        dy += 24.0;
    }

    let py = area.y + dcard.h + gap;
    let pcard = UiRect::new(area.x, py, area.w, 190.0);
    c.draw_card(pcard, false);
    c.draw_text(
        if cfg!(windows) {
            ctx.tr("Logical Drives & Volumes", "Логические диски и тома")
        } else {
            ctx.tr("Mounted Partitions (Btrfs-Deduplicated)", "Смонтированные разделы (без дублей Btrfs)")
        },
        pcard.x + 14.0,
        pcard.y + 11.0,
        13.5,
        true,
        p.text_primary,
    );
    let mut row_y = pcard.y + 38.0;
    for part in f.storage.partitions.iter().take(5) {
        c.draw_text_clipped(&part.mount, (pcard.x + 14.0, row_y), 12.0, true, p.text_primary, 160.0);
        c.draw_text(&part.fstype, pcard.x + 184.0, row_y, 11.5, false, p.text_muted);
        let bar_w = (pcard.w - 490.0).clamp(110.0, 320.0);
        let bar_col = if part.pct >= 90.0 {
            p.status_crit
        } else if part.pct >= 80.0 {
            p.status_warn
        } else {
            p.accent_secondary
        };
        c.draw_progress_bar(UiRect::new(pcard.x + 255.0, row_y + 3.0, bar_w, 9.0), part.pct, bar_col);
        let stat = format!("{:.1}%  ({} / {})", part.pct, fmt_bytes(part.used), fmt_bytes(part.total));
        c.draw_text(&stat, pcard.x + 265.0 + bar_w, row_y, 11.5, false, p.text_secondary);
        row_y += 28.0;
    }

    let cy = py + pcard.h + gap;
    let ch = (area.y + area.h - cy).max(145.0);
    let half_w = (area.w - gap) * 0.5;
    c.draw_area_chart(
        UiRect::new(area.x, cy, half_w, ch),
        ChartSpec {
            title: ctx.tr("Disk Read (MiB/s)", "Чтение с диска (MiB/s)"),
            unit: " MiB/s",
            channel: &h.disk_read_mbps,
            window: cfg.chart_window,
            fixed_max: None,
            accent: p.accent_secondary,
            temp_unit: None,
        },
    );
    c.draw_area_chart(
        UiRect::new(area.x + half_w + gap, cy, half_w, ch),
        ChartSpec {
            title: ctx.tr("Disk Write (MiB/s)", "Запись на диск (MiB/s)"),
            unit: " MiB/s",
            channel: &h.disk_write_mbps,
            window: cfg.chart_window,
            fixed_max: None,
            accent: p.accent_primary,
            temp_unit: None,
        },
    );
}
