//! Hardware telemetry pages: CPU, GPU, Memory (RAM/Swap/ZRAM), and Storage.

use crate::sysfs::{fmt_bytes, fmt_freq, fmt_rate, fmt_temp};

use crate::gui::actions::Action;
use crate::gui::canvas::{ButtonStyle, UiCanvas, UiRect};
use crate::gui::charts::{Charts, Metric};
use crate::gui::state::RenderCtx;

pub fn render_cpu(c: &mut UiCanvas<'_>, area: UiRect, ctx: &RenderCtx<'_>) {
    let p = c.palette;
    let f = ctx.frame;
    let cfg = ctx.cfg;
    let charts = Charts::new(cfg, ctx.history);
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
    charts.draw(c, UiRect::new(area.x, mid_y, half_w, mid_h), Metric::Cpu);
    charts.draw(
        c,
        UiRect::new(area.x + half_w + gap, mid_y, half_w, mid_h),
        Metric::CpuTemp,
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
    let cfg = ctx.cfg;
    let charts = Charts::new(cfg, ctx.history);
    let gap = 12.0;

    let top = UiRect::new(area.x, area.y, area.w, 126.0);
    c.draw_card(top, false);
    let text_width = top.w
        - if ctx.integ.lact_installed {
            190.0
        } else {
            32.0
        };
    c.draw_text_clipped(
        &f.gpu.model,
        (top.x + 16.0, top.y + 12.0),
        16.0,
        true,
        p.text_primary,
        text_width,
    );
    let sub = format!(
        "{}  ·  {}  ·  {}  ·  {}",
        f.gpu.card_id, f.gpu.driver, f.gpu.vendor, f.gpu.power_profile,
    );
    c.draw_text_clipped(
        &sub,
        (top.x + 16.0, top.y + 38.0),
        12.0,
        false,
        p.text_secondary,
        text_width,
    );

    let mut temperature = fmt_temp(f.gpu.temp_c, cfg.temp_unit);
    if let Some(source) = f.gpu.temp_source {
        temperature.push_str(&format!(" ({source})"));
    }
    let readings = [
        (ctx.tr("Temperature", "Температура"), temperature),
        (ctx.tr("Load", "Загрузка"), f.gpu.load_text()),
        (
            ctx.tr("Power", "Мощность"),
            f.gpu
                .power_w
                .map_or_else(|| "N/A".into(), |w| format!("{w:.1} W")),
        ),
        (
            ctx.tr("Core clock", "Частота ядра"),
            fmt_freq(f.gpu.core_mhz),
        ),
        (
            ctx.tr("Memory clock", "Частота памяти"),
            fmt_freq(f.gpu.mem_mhz),
        ),
        (ctx.tr("Fan", "Вентилятор"), f.gpu.fan_text()),
    ];
    let col = (top.w - 24.0) / 3.0;
    for (i, (label, value)) in readings.iter().enumerate() {
        let x = top.x + 16.0 + (i % 3) as f32 * col;
        let y = top.y + 65.0 + (i / 3) as f32 * 27.0;
        c.draw_text_clipped(
            &format!("{label}: {value}"),
            (x, y),
            12.0,
            true,
            p.accent_secondary,
            col - 8.0,
        );
    }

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

    let shared = if cfg!(windows) {
        ctx.tr("Shared", "Общая")
    } else {
        "GTT"
    };
    for (label, used, total, row, color) in [
        (
            "VRAM",
            f.gpu.vram_used,
            f.gpu.vram_total,
            38.0,
            p.accent_primary,
        ),
        (
            shared,
            f.gpu.gtt_used,
            f.gpu.gtt_total,
            74.0,
            p.accent_secondary,
        ),
    ] {
        let mut text = format!("{label}: {}", used.map_or_else(|| "N/A".into(), fmt_bytes));
        let mut pct = 0.0;
        if let Some(t) = total.filter(|t| *t > 0) {
            text.push_str(&format!(" / {}", fmt_bytes(t)));
            if let Some(u) = used {
                pct = u as f32 * 100.0 / t as f32;
                text.push_str(&format!(" ({pct:.1}%)"));
            }
        }
        let y = mem_card.y + row;
        c.draw_text(&text, mem_card.x + 16.0, y, 12.0, false, p.text_secondary);
        c.draw_progress_bar(
            UiRect::new(mem_card.x + 16.0, y + 18.0, mem_card.w - 32.0, 10.0),
            pct,
            color,
        );
    }

    let ch_y = mem_y + mem_card.h + gap;
    let ch_h = (area.y + area.h - ch_y).max(160.0);
    let half_w = (area.w - gap) * 0.5;
    charts.draw(c, UiRect::new(area.x, ch_y, half_w, ch_h), Metric::Gpu);
    charts.draw(
        c,
        UiRect::new(area.x + half_w + gap, ch_y, half_w, ch_h),
        Metric::GpuTemp,
    );
}

pub fn render_memory(c: &mut UiCanvas<'_>, area: UiRect, ctx: &RenderCtx<'_>) {
    let p = c.palette;
    let f = ctx.frame;
    let cfg = ctx.cfg;
    let charts = Charts::new(cfg, ctx.history);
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
    charts.draw(c, UiRect::new(area.x, cy, half_w, ch), Metric::Ram);
    charts.draw(
        c,
        UiRect::new(area.x + half_w + gap, cy, half_w, ch),
        Metric::Swap,
    );
}

pub fn render_storage(c: &mut UiCanvas<'_>, area: UiRect, ctx: &RenderCtx<'_>) {
    let p = c.palette;
    let f = ctx.frame;
    let cfg = ctx.cfg;
    let charts = Charts::new(cfg, ctx.history);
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
    charts.draw(c, UiRect::new(area.x, cy, half_w, ch), Metric::DiskRead);
    charts.draw(
        c,
        UiRect::new(area.x + half_w + gap, cy, half_w, ch),
        Metric::DiskWrite,
    );
}
