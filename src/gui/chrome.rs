//! Application window chrome: Sidebar navigation, Top Header bar, Floating Mini-HUD, and Toast.

use crate::sysfs::{fmt_bytes, fmt_freq, fmt_rate, fmt_temp, fmt_uptime};
use crate::theme::Rgba;

use super::actions::Action;
use super::canvas::{ButtonStyle, UiCanvas, UiRect};
use super::state::{AppUiState, Page, RenderCtx};

pub const SIDEBAR_W: f32 = 218.0;
pub const HEADER_H: f32 = 54.0;

pub(crate) fn sidebar_nav_metrics(h: f32, dopamine_pit: bool) -> (f32, f32, f32) {
    let start_y = if dopamine_pit && h < 660.0 { 52.0 } else { 60.0 };
    let gap = if dopamine_pit && h < 680.0 { 2.0 } else { 3.0 };
    let reserved = if dopamine_pit {
        let min_pit = if h < 640.0 { 86.0 } else { crate::fun_modes::PIT_HEIGHT };
        min_pit + 10.0
    } else {
        0.0
    };
    let avail = (h - start_y - 90.0 - reserved).max(14.0 * 19.0);
    let item_h = (avail / Page::ALL.len() as f32 - gap).clamp(19.0, 34.0);
    (start_y, item_h, gap)
}

pub(crate) fn sidebar_nav_bottom(h: f32, dopamine_pit: bool) -> f32 {
    let (start_y, item_h, gap) = sidebar_nav_metrics(h, dopamine_pit);
    start_y + Page::ALL.len() as f32 * (item_h + gap) - gap
}

pub fn render_sidebar(c: &mut UiCanvas<'_>, state: &AppUiState, ctx: &RenderCtx<'_>) {
    let p = c.palette;
    let h = c.height();
    let sb_bg = if c.is_glass() {
        p.bg_sidebar.with_alpha(if p.sidebar_dark { 228 } else { 224 })
    } else {
        p.bg_sidebar
    };
    c.fill_rect(UiRect::new(0.0, 0.0, SIDEBAR_W, h), sb_bg);
    c.draw_line(SIDEBAR_W - 0.5, 0.0, SIDEBAR_W - 0.5, h, p.border, 1.0);

    let sb_fg = if p.sidebar_dark {
        Rgba::rgb(0xF8, 0xFA, 0xFC)
    } else {
        p.text_primary
    };
    let sb_muted = if p.sidebar_dark {
        Rgba::rgb(0x94, 0xA3, 0xB8)
    } else {
        p.text_muted
    };
    let sb_hover = if p.sidebar_dark {
        Rgba(255, 255, 255, 18)
    } else {
        p.bg_elevated
    };

    // Brand block
    c.fill_rounded_rect(UiRect::new(16.0, 13.0, 32.0, 32.0), 8.0, p.accent_primary);
    c.draw_text("CB", 22.0, 21.0, 14.0, true, p.primary_fg);
    c.draw_text("CachyBoost", 56.0, 13.0, 15.0, true, sb_fg);
    let tagline = if ctx.cfg.dementia_mode {
        ctx.tr("WHERE AM I?", "ГДЕ Я?")
    } else {
        "RUST HiDPI"
    };
    c.draw_text(tagline, 56.0, 31.0, 10.0, true, p.accent_secondary);

    let lang = ctx.lang();
    let (mut y, item_h, gap) = sidebar_nav_metrics(h, ctx.cfg.dopamine_pit);
    let rad = c.btn_radius();
    let font_px = if item_h < 22.0 { 11.5 } else { 12.5 };

    for page in Page::navigation() {
        let r = UiRect::new(12.0, y, SIDEBAR_W - 24.0, item_h);
        let active = state.page == page;
        let hov = c.hovered(r);
        let icon_y = r.y + (item_h - 14.0) * 0.5;
        let text_y = r.y + (item_h - font_px) * 0.5 - 1.0;
        let label = page.nav_label(lang);

        if active {
            c.fill_rounded_rect(r, rad, p.accent_primary);
            c.draw_nav_icon(page, r.x + 11.0, icon_y, p.primary_fg);
            c.draw_text_clipped(label, (r.x + 33.0, text_y), font_px, true, p.primary_fg, r.w - 39.0);
        } else {
            if hov {
                c.fill_rounded_rect(r, rad, sb_hover);
            }
            let icon_col = if hov { p.accent_primary } else { sb_muted };
            c.draw_nav_icon(page, r.x + 11.0, icon_y, icon_col);
            c.draw_text_clipped(label, (r.x + 33.0, text_y), font_px, false, sb_fg, r.w - 39.0);
        }
        c.register_hit(r, Action::Nav(page));
        y += item_h + gap;
    }

    // Bottom footprint & safe mode card
    let foot = UiRect::new(12.0, h - 82.0, SIDEBAR_W - 24.0, 70.0);
    let foot_bg = if p.sidebar_dark {
        Rgba(255, 255, 255, 12)
    } else {
        p.bg_elevated
    };
    c.fill_rounded_rect(foot, rad, foot_bg);
    c.stroke_rounded_rect(foot, rad, p.border.with_alpha(120), 1.0);

    let rss_txt = format!("RAM: {:.1} MiB", ctx.frame.self_rss_mib);
    c.draw_circle(foot.x + 14.0, foot.y + 18.0, 4.0, p.accent_secondary);
    c.draw_text(&rss_txt, foot.x + 24.0, foot.y + 11.0, 11.5, true, sb_fg);

    let mode_txt = if ctx.cfg.safe_mode {
        ctx.tr("Safe Monitoring", "Безопасный режим")
    } else {
        ctx.tr("Control Unlocked", "Управление открыто")
    };
    let mode_col = if ctx.cfg.safe_mode {
        p.accent_secondary
    } else {
        p.status_warn
    };
    c.draw_text(mode_txt, foot.x + 12.0, foot.y + 31.0, 11.0, true, mode_col);

    let up_txt = format!(
        "{} · {}",
        ctx.frame.cpu.sched_ext,
        fmt_uptime(ctx.frame.system.uptime_sec, lang),
    );
    c.draw_text_clipped(
        &up_txt,
        (foot.x + 12.0, foot.y + 49.0),
        10.5,
        false,
        sb_muted,
        foot.w - 20.0,
    );
}

pub fn render_header(c: &mut UiCanvas<'_>, state: &AppUiState, ctx: &RenderCtx<'_>) {
    let p = c.palette;
    let f = ctx.frame;
    let hr = UiRect::new(SIDEBAR_W, 0.0, c.width() - SIDEBAR_W, HEADER_H);
    let bg = if c.is_glass() {
        p.bg_card.with_alpha(if p.is_dark { 172 } else { 208 })
    } else {
        p.bg_card
    };
    c.fill_rect(hr, bg);
    c.draw_line(SIDEBAR_W, HEADER_H - 0.5, c.width(), HEADER_H - 0.5, p.border, 1.0);

    let pill_alpha = if c.is_glass() { 185 } else { 255 };

    // Ctrl+K Command Palette pill
    let pal_r = UiRect::new(c.width() - 110.0, 13.0, 94.0, 28.0);
    let pal_hov = c.hovered(pal_r);
    c.fill_rounded_rect(
        pal_r,
        8.0,
        if pal_hov {
            p.accent_primary.with_alpha(45)
        } else {
            p.bg_elevated.with_alpha(pill_alpha)
        },
    );
    c.stroke_rounded_rect(pal_r, 8.0, if pal_hov { p.accent_primary } else { p.border }, 1.0);
    c.draw_search_icon(
        pal_r.x + 9.0,
        pal_r.y + 8.0,
        if pal_hov { p.accent_primary } else { p.text_muted },
    );
    c.draw_text("Ctrl+K", pal_r.x + 26.0, pal_r.y + 7.0, 11.5, true, p.text_primary);
    c.register_hit(pal_r, Action::OpenPalette);

    // Floating Mini-HUD pill (Ctrl+H)
    let hud_r = UiRect::new(pal_r.x - 74.0, 13.0, 66.0, 28.0);
    let hud_hov = c.hovered(hud_r);
    c.fill_rounded_rect(
        hud_r,
        8.0,
        if hud_hov {
            p.accent_secondary.with_alpha(45)
        } else {
            p.bg_elevated.with_alpha(pill_alpha)
        },
    );
    c.stroke_rounded_rect(hud_r, 8.0, if hud_hov { p.accent_secondary } else { p.border }, 1.0);
    c.draw_hud_icon(
        hud_r.x + 8.0,
        hud_r.y + 8.5,
        if hud_hov { p.accent_secondary } else { p.text_muted },
    );
    c.draw_text("HUD", hud_r.x + 26.0, hud_r.y + 7.0, 11.5, true, p.text_primary);
    c.register_hit(hud_r, Action::ToggleMiniHud);

    // CSV Recorder pill (Ctrl+R)
    let rec_lbl = match state.recording_secs {
        Some(n) => format!("{}:{:02}", n / 60, n % 60),
        None => "REC".into(),
    };
    let rec_active = state.recording_secs.is_some();
    let rec_w = (c.measure(&rec_lbl, 11.0, true) + 30.0).max(58.0);
    let rec_r = UiRect::new(hud_r.x - rec_w - 8.0, 13.0, rec_w, 28.0);
    let rec_hov = c.hovered(rec_r);
    let rec_bg = if rec_active {
        p.status_crit.with_alpha(48)
    } else if rec_hov {
        p.status_crit.with_alpha(26)
    } else {
        p.bg_elevated.with_alpha(pill_alpha)
    };
    c.fill_rounded_rect(rec_r, 8.0, rec_bg);
    c.stroke_rounded_rect(
        rec_r,
        8.0,
        if rec_active || rec_hov { p.status_crit } else { p.border },
        1.0,
    );
    c.draw_circle(
        rec_r.x + 12.0,
        rec_r.y + 14.0,
        3.8,
        if rec_active { p.status_crit } else { p.text_muted },
    );
    c.draw_text(
        &rec_lbl,
        rec_r.x + 21.0,
        rec_r.y + 7.0,
        11.0,
        true,
        if rec_active { p.status_crit } else { p.text_primary },
    );
    c.register_hit(rec_r, Action::ToggleRecording);

    // Color-coded thermal & load telemetry strip
    let cpu_col = match f.cpu.temp_c {
        Some(t) if t >= 90.0 => p.status_crit,
        Some(t) if t >= 80.0 => p.status_warn,
        _ => p.text_primary,
    };
    let gpu_col = match f.gpu.temp_c {
        Some(t) if t >= 88.0 => p.status_crit,
        Some(t) if t >= 78.0 => p.status_warn,
        _ => p.text_primary,
    };
    let ram_col = if f.mem.percent_used >= 90.0 {
        p.status_crit
    } else if f.mem.percent_used >= 80.0 {
        p.status_warn
    } else {
        p.text_primary
    };

    let s_cpu = format!(
        "CPU {:.0}% ({})",
        f.cpu.total_load,
        fmt_temp(f.cpu.temp_c, ctx.cfg.temp_unit),
    );
    let s_gpu = f
        .gpu
        .load_pct
        .map_or_else(|| "GPU —".into(), |v| format!("GPU {v:.0}%"));
    let s_ram = format!("RAM {:.0}%", f.mem.percent_used);
    let s_pwr = f.cpu.power_w.map(|w| format!("{:.0}W", w)).unwrap_or_default();
    let sep = "  ·  ";

    let w_cpu = c.measure(&s_cpu, 11.5, true);
    let w_gpu = c.measure(&s_gpu, 11.5, true);
    let w_ram = c.measure(&s_ram, 11.5, true);
    let w_sep = c.measure(sep, 11.5, false);
    let w_pwr = if s_pwr.is_empty() {
        0.0
    } else {
        w_sep + c.measure(&s_pwr, 11.5, true)
    };
    let total_w = w_cpu + w_sep + w_gpu + w_sep + w_ram + w_pwr + 24.0;

    let pill = UiRect::new(rec_r.x - total_w - 10.0, 13.0, total_w, 28.0);
    // Reserve room for the actual telemetry width, including long temperatures and REC.
    let (title, base_sub) = state.page.title_and_subtitle(ctx.lang());
    let text_w = (pill.x - SIDEBAR_W - 30.0).max(48.0);
    let subtitle = if ctx.cfg.dementia_mode {
        state.fun.dementia_confused_subtitle.unwrap_or(base_sub)
    } else if state.page == Page::Monitor && c.measure(base_sub, 11.5, false) > text_w {
        ctx.tr("Space to pause", "Пробел для паузы")
    } else {
        base_sub
    };
    c.draw_text_clipped(
        title,
        (SIDEBAR_W + 20.0, 9.0),
        17.0,
        true,
        p.text_primary,
        text_w,
    );
    c.draw_text_clipped(
        subtitle,
        (SIDEBAR_W + 20.0, 31.0),
        11.5,
        false,
        p.text_muted,
        text_w,
    );

    let alert_border = if f.cpu.temp_c.unwrap_or(0.0) >= 90.0 || f.mem.percent_used >= 90.0 {
        p.status_crit
    } else if f.cpu.temp_c.unwrap_or(0.0) >= 80.0 || f.mem.percent_used >= 80.0 {
        p.status_warn
    } else {
        p.border
    };
    c.fill_rounded_rect(pill, 14.0, p.bg_elevated.with_alpha(pill_alpha));
    c.stroke_rounded_rect(pill, 14.0, alert_border, 1.0);

    let mut sx = pill.x + 12.0;
    let sy = pill.y + 7.0;
    c.draw_text(&s_cpu, sx, sy, 11.5, true, cpu_col);
    sx += w_cpu;
    c.draw_text(sep, sx, sy, 11.5, false, p.text_muted);
    sx += w_sep;
    c.draw_text(&s_gpu, sx, sy, 11.5, true, gpu_col);
    sx += w_gpu;
    c.draw_text(sep, sx, sy, 11.5, false, p.text_muted);
    sx += w_sep;
    c.draw_text(&s_ram, sx, sy, 11.5, true, ram_col);
    if !s_pwr.is_empty() {
        sx += w_ram;
        c.draw_text(sep, sx, sy, 11.5, false, p.text_muted);
        sx += w_sep;
        c.draw_text(&s_pwr, sx, sy, 11.5, true, p.accent_secondary);
    }
}

/// Ultra-compact borderless floating Mini-HUD (~11.5 MiB PSS, draggable anywhere).
pub fn render_mini_hud(c: &mut UiCanvas<'_>, ctx: &RenderCtx<'_>) {
    let p = c.palette;
    let f = ctx.frame;
    let card = UiRect::new(
        6.0,
        6.0,
        (c.width() - 12.0).max(200.0),
        (c.height() - 12.0).max(70.0),
    );
    c.draw_card(card, false);
    c.fill_rounded_rect(
        UiRect::new(card.x + 12.0, card.y + 1.5, 58.0, 2.5),
        1.5,
        p.accent_primary,
    );

    // Column 1: CPU + live sparkline
    let c1x = card.x + 14.0;
    let cpu_col = match f.cpu.temp_c {
        Some(t) if t >= 90.0 => p.status_crit,
        Some(t) if t >= 80.0 => p.status_warn,
        _ => p.accent_primary,
    };
    c.draw_text("CPU", c1x, card.y + 11.0, 10.5, true, p.text_muted);
    c.register_hit(UiRect::new(c1x, card.y + 10.0, 44.0, 16.0), Action::MiniHudJump(Page::Cpu));
    c.draw_text(&format!("{:.0}%", f.cpu.total_load), c1x, card.y + 25.0, 20.0, true, cpu_col);

    let cpu_sub = format!(
        "{} · {}",
        fmt_temp(f.cpu.temp_c, ctx.cfg.temp_unit),
        f.cpu
            .power_w
            .map(|w| format!("{:.0}W", w))
            .unwrap_or_else(|| fmt_freq(f.cpu.avg_freq_mhz)),
    );
    c.draw_text_clipped(&cpu_sub, (c1x, card.y + 52.0), 10.5, false, p.text_secondary, 112.0);
    c.draw_sparkline(
        UiRect::new(c1x, card.y + 70.0, 112.0, 20.0),
        &ctx.history.cpu_load,
        45,
        100.0,
        cpu_col,
    );

    // Column 2: GPU + RAM
    let c2x = card.x + 142.0;
    let div_col = p.border.with_alpha(120);
    c.draw_line(c2x - 10.0, card.y + 14.0, c2x - 10.0, card.y + card.h - 14.0, div_col, 1.0);
    c.draw_text("GPU", c2x, card.y + 11.0, 10.5, true, p.text_muted);
    c.register_hit(UiRect::new(c2x, card.y + 10.0, 44.0, 16.0), Action::MiniHudJump(Page::Gpu));
    c.draw_text(
        &f.gpu.load_text(),
        c2x,
        card.y + 25.0,
        18.0,
        true,
        p.accent_secondary,
    );
    c.draw_text(
        &fmt_temp(f.gpu.temp_c, ctx.cfg.temp_unit),
        c2x + 56.0,
        card.y + 30.0,
        11.5,
        true,
        p.text_secondary,
    );
    c.draw_text(
        &format!("RAM {:.0}%", f.mem.percent_used),
        c2x,
        card.y + 54.0,
        12.0,
        true,
        p.text_primary,
    );
    c.register_hit(
        UiRect::new(c2x, card.y + 52.0, 66.0, 16.0),
        Action::MiniHudJump(Page::Memory),
    );
    c.draw_text(&fmt_bytes(f.mem.used), c2x + 70.0, card.y + 54.5, 11.0, false, p.text_muted);
    c.draw_progress_bar(
        UiRect::new(c2x, card.y + 74.0, 132.0, 6.0),
        f.mem.percent_used,
        p.accent_secondary,
    );

    // Column 3: Net + Fan + Minimize & Expand buttons
    let c3x = card.x + 292.0;
    let c3_w = (card.x + card.w - c3x - 10.0).max(80.0);
    c.draw_line(c3x - 10.0, card.y + 14.0, c3x - 10.0, card.y + card.h - 14.0, div_col, 1.0);
    c.draw_text("NET", c3x, card.y + 11.0, 10.5, true, p.text_muted);

    let full_btn = UiRect::new(card.x + card.w - 58.0, card.y + 8.0, 48.0, 20.0);
    let min_btn = UiRect::new(full_btn.x - 28.0, card.y + 8.0, 22.0, 20.0);
    c.draw_button(min_btn, "-", ButtonStyle::Normal, Some(Action::MinimizeWindow));
    c.draw_button(full_btn, "Full", ButtonStyle::Primary, Some(Action::ToggleMiniHud));

    c.draw_text_clipped(
        &format!("RX {}", fmt_rate(f.net.rx_bps)),
        (c3x, card.y + 32.0),
        11.0,
        false,
        p.accent_secondary,
        c3_w,
    );
    c.draw_text_clipped(
        &format!("TX {}", fmt_rate(f.net.tx_bps)),
        (c3x, card.y + 48.0),
        11.0,
        false,
        p.text_secondary,
        c3_w,
    );
    if let Some((_, rpm)) = f.system.fans.first() {
        c.draw_text_clipped(
            &format!("Fan: {} RPM", rpm),
            (c3x, card.y + 64.0),
            10.5,
            false,
            p.text_muted,
            c3_w,
        );
    } else {
        c.draw_text_clipped(&f.cpu.sched_ext, (c3x, card.y + 64.0), 10.5, false, p.text_muted, c3_w);
    }
    c.draw_text(
        ctx.tr("Drag bg", "Тяни за фон"),
        card.x + card.w - 64.0,
        card.y + card.h - 17.0,
        9.5,
        false,
        p.text_muted,
    );
}

pub fn render_toast(c: &mut UiCanvas<'_>, msg: &str) {
    let tw = c.measure(msg, 12.0, true) + 28.0;
    let tr = UiRect::new(c.width() - tw - 20.0, c.height() - 42.0, tw, 30.0);
    c.fill_rounded_rect(tr, 8.0, c.palette.bg_elevated.with_alpha(244));
    c.stroke_rounded_rect(tr, 8.0, c.palette.accent_primary, 1.4);
    c.draw_text(msg, tr.x + 14.0, tr.y + 8.0, 12.0, true, c.palette.text_primary);
}
