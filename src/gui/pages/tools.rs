//! Utility pages: Native Benchmarks, Diagnostics (+ live hwmon sensors), and Settings.

use crate::benchmarks::BenchId;
use crate::config::{
    poll_label, ChartWindow, CornerStyle, Lang, SurfaceStyle, TempUnit, POLL_PRESETS,
};
use crate::diagnostics::{run_diagnostics, Severity};
use crate::theme::THEMES;

use crate::gui::actions::Action;
use crate::gui::canvas::{ButtonStyle, UiCanvas, UiRect};
use crate::gui::state::{AppUiState, RenderCtx};

pub fn render_benchmarks(c: &mut UiCanvas<'_>, area: UiRect, state: &AppUiState, ctx: &RenderCtx<'_>) {
    let p = c.palette;
    let lang = ctx.lang();
    let gap = 14.0;

    let bar = UiRect::new(area.x, area.y, area.w, 48.0);
    c.draw_card(bar, false);
    c.draw_text(
        ctx.tr(
            "Native compiled Rust benchmarks (zero interpreter overhead)",
            "Нативные скомпилированные тесты на Rust (без Python-накладных)",
        ),
        bar.x + 16.0,
        bar.y + 16.0,
        13.0,
        true,
        p.text_primary,
    );
    c.draw_button(
        UiRect::new(bar.x + bar.w - 356.0, bar.y + 9.0, 166.0, 30.0),
        ctx.tr("Run All Suite", "Запустить все 4"),
        ButtonStyle::primary_if(state.bench_running.is_none()),
        Some(Action::RunBenchAll),
    );
    c.draw_button(
        UiRect::new(bar.x + bar.w - 180.0, bar.y + 9.0, 166.0, 30.0),
        ctx.tr("Copy Results", "Копировать итоги"),
        ButtonStyle::normal_if(!state.bench_results.is_empty()),
        Some(Action::CopyBenchResults),
    );

    let grid_y = area.y + 60.0;
    let cw = (area.w - gap) * 0.5;
    let ch = 175.0;

    for (i, id) in BenchId::ALL.iter().enumerate() {
        let x = area.x + (cw + gap) * (i % 2) as f32;
        let y = grid_y + (ch + gap) * (i / 2) as f32;
        let r = UiRect::new(x, y, cw, ch);
        c.draw_card(r, false);
        c.draw_text(id.title(lang), r.x + 16.0, r.y + 14.0, 15.0, true, p.text_primary);
        c.draw_text_clipped(id.description(lang), (r.x + 16.0, r.y + 38.0), 12.0, false, p.text_muted, r.w - 32.0);

        let running_this = state.bench_running == Some(*id);
        if running_this {
            c.draw_text(ctx.tr("Running...", "Выполняется..."), r.x + 16.0, r.y + 76.0, 22.0, true, p.status_warn);
        } else if let Some(res) = state.bench_results.get(id) {
            c.draw_text(&res.score, r.x + 16.0, r.y + 72.0, 24.0, true, p.accent_secondary);
            c.draw_text_clipped(&res.detail, (r.x + 16.0, r.y + 105.0), 11.5, false, p.text_secondary, r.w - 32.0);
        } else {
            c.draw_text("—", r.x + 16.0, r.y + 74.0, 24.0, true, p.text_muted);
        }

        let btn_lbl = if running_this {
            ctx.tr("Running...", "Идёт тест...")
        } else {
            ctx.tr("Run Benchmark", "Запустить тест")
        };
        c.draw_button(
            UiRect::new(r.x + 16.0, r.y + r.h - 46.0, 148.0, 32.0),
            btn_lbl,
            ButtonStyle::primary_if(state.bench_running.is_none()),
            Some(Action::RunBench(*id)),
        );
    }
}

pub fn render_diagnostics(c: &mut UiCanvas<'_>, area: UiRect, state: &AppUiState, ctx: &RenderCtx<'_>) {
    let p = c.palette;
    let gap = 12.0;

    let bar = UiRect::new(area.x, area.y, area.w, 46.0);
    c.draw_card(bar, false);
    c.draw_text(
        if cfg!(windows) {
            ctx.tr("Real-Time Health Audit & System Sensors", "Диагностика системы и датчики Windows")
        } else {
            ctx.tr("Real-Time Health Audit & Live hwmon Sensors", "Диагностика системы и все датчики hwmon")
        },
        bar.x + 16.0,
        bar.y + 15.0,
        13.0,
        true,
        p.text_primary,
    );
    c.draw_button(
        UiRect::new(bar.x + bar.w - 376.0, bar.y + 8.0, 174.0, 30.0),
        ctx.tr("Copy Spec Card", "Копировать Spec Card"),
        ButtonStyle::Normal,
        Some(Action::ExportSpecCard),
    );
    c.draw_button(
        UiRect::new(bar.x + bar.w - 192.0, bar.y + 8.0, 180.0, 30.0),
        ctx.tr("Export Report (.txt)", "Экспорт отчёта (.txt)"),
        ButtonStyle::Primary,
        Some(Action::ExportDiagReport),
    );

    let body_y = area.y + 56.0;
    let body_h = (area.y + area.h - body_y).max(200.0);
    let left_w = area.w * 0.63;
    let right_w = area.w - left_w - gap;

    // Left: Health findings
    let findings = run_diagnostics(ctx.frame, ctx.cfg);
    let card_h = 68.0;
    let mut y = body_y;
    for item in findings {
        if y + card_h > area.y + area.h + 4.0 {
            break;
        }
        let r = UiRect::new(area.x, y, left_w, card_h);
        c.draw_card(r, false);
        let (lbl, col) = match item.severity {
            Severity::Ok => ("OK", p.accent_secondary),
            Severity::Warn => ("WARN", p.status_warn),
            Severity::Crit => ("CRIT", p.status_crit),
        };
        let bw = c.draw_badge(r.x + 12.0, r.y + 12.0, lbl, col.with_alpha(38), col);
        c.draw_text_clipped(&item.title, (r.x + 20.0 + bw, r.y + 14.0), 13.0, true, p.text_primary, r.w - bw - 165.0);
        let sw = c.measure(&item.summary, 11.5, true);
        c.draw_text(&item.summary, r.x + r.w - sw - 14.0, r.y + 14.0, 11.5, true, col);
        c.draw_text_clipped(&item.recommendation, (r.x + 12.0, r.y + 42.0), 11.5, false, p.text_secondary, r.w - 24.0);
        y += card_h + 9.0;
    }

    // Right: All live Linux hwmon sensors table
    let scard = UiRect::new(area.x + left_w + gap, body_y, right_w, body_h);
    c.draw_card(scard, false);
    c.draw_text(
        &format!(
            "{} ({})",
            if cfg!(windows) {
                ctx.tr("System Sensors", "Датчики Windows")
            } else {
                ctx.tr("Hardware Sensors", "Датчики hwmon")
            },
            state.hwmon_sensors.len()
        ),
        scard.x + 14.0,
        scard.y + 12.0,
        13.5,
        true,
        p.text_primary,
    );
    let mut sy = scard.y + 40.0;
    for (idx, s) in state.hwmon_sensors.iter().enumerate() {
        if sy + 24.0 > scard.y + scard.h - 10.0 {
            break;
        }
        if idx % 2 == 1 {
            c.fill_rounded_rect(
                UiRect::new(scard.x + 8.0, sy - 2.0, scard.w - 16.0, 23.0),
                4.0,
                p.bg_elevated.with_alpha(95),
            );
        }
        let name = format!("{} · {}", s.chip, s.label);
        c.draw_text_clipped(&name, (scard.x + 14.0, sy + 2.0), 11.5, false, p.text_secondary, scard.w - 106.0);
        let vw = c.measure(&s.value, 11.5, true);
        let val_col = if s.hot { p.status_warn } else { p.accent_secondary };
        c.draw_text(&s.value, scard.x + scard.w - vw - 14.0, sy + 2.0, 11.5, true, val_col);
        sy += 24.0;
    }
}

pub fn render_settings(
    c: &mut UiCanvas<'_>,
    area: UiRect,
    state: &mut AppUiState,
    ctx: &RenderCtx<'_>,
) {
    let p = c.palette;
    let cfg = ctx.cfg;
    let gap = 10.0;
    let gcard_h = 200.0;
    let fcard_h = 92.0;
    let acard_min_h = 282.0;
    let acard_h = (area.h - gcard_h - fcard_h - gap * 2.0).clamp(acard_min_h, 348.0);
    let total_h = acard_h + gap + gcard_h + gap + fcard_h;

    let max_scroll = (total_h - area.h).max(0.0);
    state.settings_max_scroll = max_scroll;
    state.settings_scroll = state.settings_scroll.clamp(0.0, max_scroll);
    let scrollable = max_scroll > 0.5;
    let inner_w = if scrollable {
        (area.w - 10.0).max(380.0)
    } else {
        area.w
    };
    if scrollable {
        c.set_clip(area);
    }

    let y0 = area.y - state.settings_scroll;

    // Appearance & Design card
    let acard = UiRect::new(area.x, y0, inner_w, acard_h);
    c.draw_card(acard, false);
    c.draw_text(
        ctx.tr("Appearance & Design", "Внешний вид"),
        acard.x + 18.0,
        acard.y + 12.0,
        15.5,
        true,
        p.text_primary,
    );
    c.draw_text_clipped(
        ctx.tr(
            "Customize color theme, surface finish (Liquid Glass), corner geometry & layout density",
            "Выберите цветовую палитру, стиль поверхностей (Liquid Glass), геометрию углов и плотность",
        ),
        (acard.x + 18.0, acard.y + 32.0),
        11.5,
        false,
        p.text_muted,
        acard.w - 36.0,
    );

    let cols = 4usize;
    let sw_gap = 10.0;
    let sw_w = (acard.w - 36.0 - sw_gap * 3.0) / cols as f32;
    let sw_h = ((acard.h - 160.0) * 0.5).max(58.0);
    let preview_h = (sw_h - 30.0).max(24.0);
    let dot_r = (preview_h * 0.24).clamp(4.0, 6.0);
    for (i, theme) in THEMES.iter().enumerate() {
        let x = acard.x + 18.0 + (sw_w + sw_gap) * (i % cols) as f32;
        let y = acard.y + 52.0 + (sw_h + sw_gap) * (i / cols) as f32;
        let r = UiRect::new(x, y, sw_w, sw_h);
        let active = cfg.theme == theme.id;
        let hov = c.hovered(r);

        c.fill_rounded_rect(r, 10.0, theme.bg_main);
        c.fill_rounded_rect(
            UiRect::new(r.x + 6.0, r.y + 6.0, 24.0, preview_h),
            5.0,
            theme.bg_sidebar,
        );
        c.fill_rounded_rect(
            UiRect::new(r.x + 36.0, r.y + 6.0, (r.w - 42.0).max(24.0), preview_h),
            5.0,
            theme.bg_card,
        );
        let dot_y = r.y + 6.0 + preview_h * 0.5;
        c.draw_circle(r.x + 50.0, dot_y, dot_r, theme.accent_primary);
        c.draw_circle(r.x + 68.0, dot_y, dot_r, theme.accent_secondary);

        c.draw_text_clipped(
            theme.label,
            (r.x + 10.0, r.y + sw_h - 20.0),
            12.0,
            true,
            theme.text_primary,
            r.w - 30.0,
        );
        if active {
            c.draw_check(r.x + r.w - 24.0, r.y + sw_h - 19.0, theme.accent_primary);
        }
        let border = if active {
            p.accent_primary
        } else if hov {
            p.accent_secondary
        } else {
            theme.border
        };
        c.stroke_rounded_rect(r, 10.0, border, if active { 2.4 } else { 1.2 });
        c.register_hit(r, Action::SelectTheme(theme.id));
    }

    let ctrl_x = acard.x + 136.0;
    let ctrl_avail = (acard.x + acard.w - 18.0 - ctrl_x).max(320.0);

    let sy = acard.y + acard.h - 78.0;
    c.draw_text_clipped(
        ctx.tr("Surface style", "Поверхность"),
        (acard.x + 18.0, sy),
        12.5,
        true,
        p.text_secondary,
        112.0,
    );
    let surf_w = ((ctrl_avail - 20.0) / 3.0).clamp(108.0, 134.0);
    for (i, surface) in SurfaceStyle::ALL.into_iter().enumerate() {
        c.draw_button(
            UiRect::new(ctrl_x + (surf_w + 10.0) * i as f32, sy - 6.0, surf_w, 29.0),
            surface.label(),
            ButtonStyle::toggle(cfg.surface_style == surface),
            Some(Action::SelectSurface(surface)),
        );
    }

    let cy = acard.y + acard.h - 39.0;
    c.draw_text_clipped(
        ctx.tr("Layout", "Оформление"),
        (acard.x + 18.0, cy),
        12.5,
        true,
        p.text_secondary,
        112.0,
    );
    let lay_w = ((ctrl_avail - 32.0) / 3.0).clamp(108.0, 134.0);
    let dens_w = (ctrl_avail - (lay_w + 10.0) * 2.0 - 12.0).clamp(112.0, 152.0);
    c.draw_button(
        UiRect::new(ctrl_x, cy - 6.0, lay_w, 29.0),
        ctx.tr("Rounded", "Скругление"),
        ButtonStyle::toggle(cfg.corner_style == CornerStyle::Rounded),
        Some(Action::SelectCorner(CornerStyle::Rounded)),
    );
    c.draw_button(
        UiRect::new(ctrl_x + lay_w + 10.0, cy - 6.0, lay_w, 29.0),
        ctx.tr("Sharp", "Прямые углы"),
        ButtonStyle::toggle(cfg.corner_style == CornerStyle::Sharp),
        Some(Action::SelectCorner(CornerStyle::Sharp)),
    );
    c.draw_button(
        UiRect::new(ctrl_x + (lay_w + 10.0) * 2.0 + 12.0, cy - 6.0, dens_w, 29.0),
        if cfg.compact_density {
            ctx.tr("Compact", "Компактно")
        } else {
            ctx.tr("Standard", "Стандартно")
        },
        ButtonStyle::toggle(cfg.compact_density),
        Some(Action::ToggleDensity),
    );

    // General preferences & desktop integration card (strictly non-overlapping responsive columns)
    let gcard = UiRect::new(area.x, acard.y + acard.h + gap, inner_w, gcard_h);
    c.draw_card(gcard, false);
    c.draw_text_clipped(
        if cfg!(windows) {
            ctx.tr(
                "General Preferences, Windows Integration & Export",
                "Общие настройки, интеграция Windows и экспорт",
            )
        } else {
            ctx.tr(
                "General Preferences, KDE Integration & Export",
                "Общие настройки, интеграция KDE и экспорт",
            )
        },
        (gcard.x + 18.0, gcard.y + 12.0),
        14.5,
        true,
        p.text_primary,
        gcard.w - 36.0,
    );

    let right_w = (gcard.w * 0.29).clamp(204.0, 238.0);
    let rx = gcard.x + gcard.w - right_w - 18.0;
    let lx = gcard.x + 136.0;
    let left_avail = (rx - 18.0 - lx).max(260.0);

    let ly = gcard.y + 46.0;
    c.draw_text_clipped(
        ctx.tr("Language", "Язык"),
        (gcard.x + 18.0, ly),
        12.5,
        true,
        p.text_secondary,
        112.0,
    );
    let lang_w = ((left_avail - 10.0) * 0.5).clamp(96.0, 118.0);
    c.draw_button(
        UiRect::new(lx, ly - 6.0, lang_w, 29.0),
        "Русский",
        ButtonStyle::toggle(cfg.lang == Lang::Ru),
        Some(Action::SelectLang(Lang::Ru)),
    );
    c.draw_button(
        UiRect::new(lx + lang_w + 10.0, ly - 6.0, lang_w, 29.0),
        "English",
        ButtonStyle::toggle(cfg.lang == Lang::En),
        Some(Action::SelectLang(Lang::En)),
    );

    let ty = gcard.y + 84.0;
    c.draw_text_clipped(
        ctx.tr("Temperature", "Температура"),
        (gcard.x + 18.0, ty),
        12.5,
        true,
        p.text_secondary,
        112.0,
    );
    let unit_w = (left_avail * 0.20).clamp(54.0, 80.0);
    let unit_gap = 8.0;
    c.draw_button(
        UiRect::new(lx, ty - 6.0, unit_w, 29.0),
        "°C",
        ButtonStyle::toggle(cfg.temp_unit == TempUnit::Celsius),
        Some(Action::SelectTempUnit(TempUnit::Celsius)),
    );
    c.draw_button(
        UiRect::new(lx + unit_w + unit_gap, ty - 6.0, unit_w, 29.0),
        "°F",
        ButtonStyle::toggle(cfg.temp_unit == TempUnit::Fahrenheit),
        Some(Action::SelectTempUnit(TempUnit::Fahrenheit)),
    );
    let alerts_lbl = if cfg!(windows) {
        if cfg.alerts_enabled {
            ctx.tr("System Alerts: ON", "Уведомления: ВКЛ")
        } else {
            ctx.tr("System Alerts: OFF", "Уведомления: ВЫКЛ")
        }
    } else if cfg.alerts_enabled {
        ctx.tr("KDE Alerts: ON", "Уведомления: ВКЛ")
    } else {
        ctx.tr("KDE Alerts: OFF", "Уведомления: ВЫКЛ")
    };
    let alerts_x = lx + (unit_w + unit_gap) * 2.0 + 4.0;
    let alerts_w = (lx + left_avail - alerts_x).clamp(124.0, 192.0);
    c.draw_button(
        UiRect::new(alerts_x, ty - 6.0, alerts_w, 29.0),
        alerts_lbl,
        ButtonStyle::toggle(cfg.alerts_enabled),
        Some(Action::ToggleAlerts),
    );

    let py = gcard.y + 122.0;
    c.draw_text_clipped(
        ctx.tr("Refresh Rate", "Интервал"),
        (gcard.x + 18.0, py),
        12.5,
        true,
        p.text_secondary,
        112.0,
    );
    let pb_gap = 8.0;
    let pb_w = ((left_avail - pb_gap * 3.0) / 4.0).clamp(58.0, 74.0);
    for (i, ms) in POLL_PRESETS.into_iter().enumerate() {
        c.draw_button(
            UiRect::new(lx + (pb_w + pb_gap) * i as f32, py - 6.0, pb_w, 29.0),
            &poll_label(ms, cfg.lang),
            ButtonStyle::toggle(cfg.poll_ms == ms),
            Some(Action::SelectPollMs(ms)),
        );
    }

    let wy = gcard.y + 160.0;
    c.draw_text_clipped(
        ctx.tr("Chart Window", "Окно графиков"),
        (gcard.x + 18.0, wy),
        12.5,
        true,
        p.text_secondary,
        112.0,
    );
    let wb_gap = 10.0;
    let wb_w = ((left_avail - wb_gap * 2.0) / 3.0).clamp(66.0, 82.0);
    for (i, win) in ChartWindow::ALL.iter().enumerate() {
        c.draw_button(
            UiRect::new(lx + (wb_w + wb_gap) * i as f32, wy - 6.0, wb_w, 29.0),
            win.label(),
            ButtonStyle::toggle(cfg.chart_window == *win),
            Some(Action::SelectChartWindow(*win)),
        );
    }

    // Right column quick actions (horizontally aligned with left rows)
    let desk_lbl = if cfg!(windows) {
        if state.desktop_installed {
            ctx.tr("Remove Start Shortcut", "Удалить ярлык из Пуск")
        } else {
            ctx.tr("Add to Start Menu", "Добавить в меню Пуск")
        }
    } else if state.desktop_installed {
        ctx.tr("Remove KDE Shortcut", "Удалить ярлык KDE")
    } else {
        ctx.tr("Add to KDE App Menu", "Добавить ярлык KDE")
    };
    c.draw_button(
        UiRect::new(rx, ly - 6.0, right_w, 29.0),
        desk_lbl,
        ButtonStyle::toggle(state.desktop_installed),
        Some(Action::ToggleDesktopEntry),
    );
    c.draw_button(
        UiRect::new(rx, ty - 6.0, right_w, 29.0),
        ctx.tr("Floating Mini-HUD (Ctrl+H)", "Плавающий Mini-HUD (Ctrl+H)"),
        ButtonStyle::Normal,
        Some(Action::ToggleMiniHud),
    );
    c.draw_button(
        UiRect::new(rx, py - 6.0, right_w, 29.0),
        ctx.tr("Copy Hardware Spec", "Копировать Spec Card"),
        ButtonStyle::Primary,
        Some(Action::ExportSpecCard),
    );
    c.draw_button(
        UiRect::new(rx, wy - 6.0, right_w, 29.0),
        ctx.tr("Command palette (Ctrl+K)", "Палитра команд (Ctrl+K)"),
        ButtonStyle::Normal,
        Some(Action::OpenPalette),
    );

    let fy = gcard.y + gcard.h + gap;
    let card = UiRect::new(area.x, fy, inner_w, fcard_h);
    c.draw_card(card, false);
    let x = card.x + 18.0;
    c.draw_text(
        ctx.tr("Fun modes", "Игровые режимы"),
        x,
        fy + 10.0,
        14.0,
        true,
        p.text_primary,
    );
    let hint = if cfg.dopamine_pit {
        ctx.tr(
            "Press Ctrl+D in the green zone (35–55%) to build a streak.",
            "Жми Ctrl+D в зелёной зоне (35–55%), чтобы продлить серию.",
        )
    } else {
        ctx.tr(
            "Surprise shuffles app settings. Undo restores the original set during this session.",
            "Сюрприз перемешает настройки приложения. Вернуть исходные можно до выхода.",
        )
    };
    c.draw_text_clipped(
        hint,
        (x, fy + 30.0),
        11.5,
        false,
        p.text_secondary,
        card.w - 36.0,
    );
    let choices = [
        (
            ctx.tr("Dementia mode", "Деменция"),
            ButtonStyle::toggle(cfg.dementia_mode),
            Action::ToggleDementiaMode,
        ),
        (
            ctx.tr("Dopamine pit", "Дофаминовая яма"),
            ButtonStyle::toggle(cfg.dopamine_pit),
            Action::ToggleDopaminePit,
        ),
        (
            ctx.tr("Surprise", "Сюрприз"),
            ButtonStyle::Primary,
            Action::Surprise,
        ),
        (
            ctx.tr("Undo surprise", "Вернуть настройки"),
            ButtonStyle::normal_if(state.fun.can_undo_surprise()),
            Action::UndoSurprise,
        ),
    ];
    let width = (card.w - 36.0 - 3.0 * gap) / 4.0;
    for (i, (label, style, action)) in choices.into_iter().enumerate() {
        c.draw_button(
            UiRect::new(x + (width + gap) * i as f32, fy + 50.0, width, 31.0),
            label,
            style,
            Some(action),
        );
    }

    if scrollable {
        c.clear_clip();
        let track = UiRect::new(area.x + area.w - 5.0, area.y + 2.0, 4.0, area.h - 4.0);
        c.fill_rounded_rect(track, 2.0, p.track_bg);
        let ratio = (area.h / total_h).clamp(0.18, 0.92);
        let thumb_h = (track.h * ratio).max(28.0);
        let frac = if max_scroll > 0.0 {
            (state.settings_scroll / max_scroll).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let thumb_y = track.y + (track.h - thumb_h) * frac;
        c.fill_rounded_rect(
            UiRect::new(track.x, thumb_y, track.w, thumb_h),
            2.0,
            p.accent_primary.with_alpha(190),
        );
    }
}
