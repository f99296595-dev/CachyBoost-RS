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
    let x = area.x;
    let y = area.y;
    let w = area.w;
    let busy = state.bench_running.is_some();
    let n = state.bench_history.len();
    let lab = state.efficiency.is_some();
    let tr = |en, ru| ctx.tr(en, ru);
    c.draw_button(
        UiRect::new(x, y, 118., 32.),
        tr("Tests", "Тесты"),
        ButtonStyle::toggle(!lab),
        Some(Action::Efficiency(None)),
    );
    c.draw_button(
        UiRect::new(x + 126., y, 138., 32.),
        "Efficiency Lab",
        ButtonStyle::toggle(lab),
        Some(Action::Efficiency(Some(BenchId::CpuSingle))),
    );
    let right = x + w;
    for (i, label) in ["JSON", "CSV", tr("Copy", "Копировать")].into_iter().enumerate() {
        let action = if i == 2 {
            Action::CopyBenchResults
        } else {
            Action::ExportBench { csv: i == 1 }
        };
        c.draw_button(
            UiRect::new(
                right - 400. + i as f32 * 68.,
                y,
                if i == 2 { 104. } else { 62. },
                32.,
            ),
            label,
            ButtonStyle::normal_if(n > 0 || i == 2 && !state.bench_results.is_empty()),
            Some(action),
        );
    }
    c.draw_button(
        UiRect::new(right - 150., y, 150., 32.),
        if busy {
            tr("Stop", "Остановить")
        } else {
            tr("Run all", "Запустить все")
        },
        ButtonStyle::Primary,
        Some(if busy {
            Action::CancelBench
        } else {
            Action::RunBenchAll
        }),
    );
    let title = if state.bench_history_error {
        tr("History unavailable", "Ошибка истории").to_owned()
    } else if let Some(running) = state.bench_running {
        format!(
            "{}  ·  CPU {}  /  GPU {}",
            running.title(ctx.lang()),
            crate::sysfs::fmt_temp(ctx.frame.cpu.temp_c, ctx.cfg.temp_unit),
            crate::sysfs::fmt_temp(ctx.frame.gpu.temp_c, ctx.cfg.temp_unit)
        )
    } else {
        format!(
            "{}  ·  {} / 128     ·     {}",
            tr("History", "История"),
            n,
            ctx.frame.system.active_profile
        )
    };
    c.draw_text_clipped(
        &title,
        (x + 3., y + 48.),
        13.,
        true,
        if state.bench_history_error {
            p.status_warn
        } else {
            p.text_secondary
        },
        w - 8.,
    );
    if let Some(id) = state.efficiency {
        return efficiency(c, area, state, ctx, id);
    }
    let h = ((area.h - 136.) / BenchId::ALL.len() as f32).clamp(54., 77.);
    let start = y + 77.;
    c.draw_card(
        UiRect::new(x, start, w, h * BenchId::ALL.len() as f32 + 32.),
        false,
    );
    for (label, pos) in [
        (tr("WORKLOAD", "НАГРУЗКА"), 0.02),
        (tr("LAST", "РЕЗУЛЬТАТ"), 0.34),
        (tr("VS PREVIOUS", "К ПРЕДЫДУЩЕМУ"), 0.61),
    ] {
        c.draw_text(label, x + w * pos, start + 12., 11., true, p.text_muted);
    }
    for (i, &id) in BenchId::ALL.iter().enumerate() {
        let top = start + 32. + i as f32 * h;
        c.fill_rect(UiRect::new(x + 12., top, w - 24., 1.), p.border);
        let mut rows = state.bench_history.iter().rev().filter(|e| e.id == id);
        let latest = rows.next();
        let before = rows.next();
        let running = state.bench_running == Some(id);
        let res = state.bench_results.get(&id);
        let failed = res.is_some_and(|r| r.value.is_none());
        let score = if running {
            tr("Running…", "Выполняется…").into()
        } else if let Some(r) = res {
            r.score.clone()
        } else {
            latest.map(|e| e.score()).unwrap_or("—".into())
        };
        let detail = if failed {
            res.unwrap().detail.clone()
        } else {
            latest
                .map(|e| format!("{} · {}", e.profile, peak(e)))
                .unwrap_or_default()
        };
        let delta = if failed || running || state.bench_history_error {
            None
        } else {
            latest.zip(before).and_then(|(a, b)| a.delta(b))
        };
        let base = delta.as_ref().and(before).map(|e| e.score()).unwrap_or_default();
        let a = top + h / 2. - 16.;
        for (pos, width, text, desc, color) in [
            (
                0.02,
                0.31,
                id.title(ctx.lang()),
                id.description(ctx.lang()),
                p.text_primary,
            ),
            (
                0.34,
                0.26,
                &score,
                &detail,
                if failed { p.status_warn } else { p.accent_secondary },
            ),
            (0.61, 0.21, delta.as_deref().unwrap_or("—"), &base, p.text_primary),
        ] {
            c.draw_text_clipped(text, (x + w * pos, a), 13.5, true, color, w * width);
            c.draw_text_clipped(desc, (x + w * pos, a + 20.), 11., false, p.text_muted, w * width);
        }
        c.draw_button(
            UiRect::new(right - w * 0.16, top + h / 2. - 16., w * 0.14, 32.),
            tr("Run", "Запуск"),
            ButtonStyle::normal_if(!busy),
            Some(Action::RunBench(id)),
        );
    }
    let bottom = start + 45. + h * BenchId::ALL.len() as f32;
    c.draw_text_clipped(
        tr(
            "CPU / GPU peak °C · Lower latency is better. GLX measures a synthetic scene.",
            "Пики CPU / GPU в °C · Меньше задержка — лучше. GLX измеряет синтетическую сцену.",
        ),
        (x + 3., bottom),
        12.,
        false,
        p.text_secondary,
        w,
    );
    if bottom + 65. < y + area.h {
        c.draw_text(
            tr("Recent runs", "Последние запуски"),
            x + 3.,
            bottom + 31.,
            14.,
            true,
            p.text_primary,
        );
        for (i, e) in state.bench_history.iter().rev().enumerate() {
            let ty = bottom + 56. + 25. * i as f32;
            if ty + 16. > y + area.h {
                break;
            }
            c.draw_text_clipped(
                &format!(
                    "{}    ·    {}    ·    {}    ·    {}",
                    e.id.title(ctx.lang()),
                    e.score(),
                    e.profile,
                    peak(e)
                ),
                (x + 3., ty),
                12.,
                false,
                p.text_secondary,
                w - 6.,
            );
        }
    }
}

fn peak(e: &crate::bench_history::Entry) -> String {
    let t = |v: Option<f64>| v.map(|n| format!("{n:.0}°")).unwrap_or("—".into());
    format!("{} / {}", t(e.sensors.cpu_c), t(e.sensors.gpu_c))
}

fn efficiency(c: &mut UiCanvas<'_>, area: UiRect, state: &AppUiState, ctx: &RenderCtx<'_>, id: BenchId) {
    let p = c.palette;
    let x = area.x;
    let w = area.w;
    let y = area.y + 80.;
    let tr = |en, ru| ctx.tr(en, ru);
    let supported: Vec<_> = BenchId::ALL
        .iter()
        .copied()
        .filter(|k| !matches!(k, BenchId::Storage | BenchId::Latency))
        .collect();
    let bw = (w + 8.) / supported.len() as f32;
    for (i, k) in supported.iter().enumerate() {
        c.draw_button(
            UiRect::new(x + i as f32 * bw, y, bw - 8., 32.),
            match k {
                BenchId::CpuSingle=>"CPU · 1T",
                BenchId::CpuMulti=>"CPU · MT",
                BenchId::MemStream=>"RAM",
                _=>"GPU · GLX",
            },
            ButtonStyle::toggle(*k == id),
            Some(Action::Efficiency(Some(*k))),
        );
    }
    c.draw_text_clipped(
        tr(
            "Throughput / mean AMD PPT · last measured run per profile",
            "Скорость / средняя мощность AMD PPT · последний замер для каждого профиля",
        ),
        (x, y + 52.),
        14.,
        true,
        p.text_primary,
        w,
    );
    let mut profiles: Vec<(&crate::bench_history::Entry, f64)> = Vec::new();
    for e in state.bench_history.iter().rev().filter(|e| e.id == id) {
        if let Some(v) = e.efficiency() {
            if !profiles
                .iter()
                .any(|(s, _)| s.profile == e.profile)
            {
                profiles.push((e, v));
            }
        }
    }
    profiles.sort_by(|a, b| b.1.total_cmp(&a.1));
    let Some((_, best)) = profiles.first() else {
        c.draw_text_clipped(
            tr(
                "Run this test with a readable PPT sensor. Missing power is never estimated.",
                "Запустите тест с доступным датчиком PPT. Без замеров мощности расчёт недоступен.",
            ),
            (x, y + 97.),
            13.,
            false,
            p.text_secondary,
            w,
        );
        return;
    };
    if let Some(pick)=crate::lab::balanced(&profiles) {
        let hint=format!("{} · {}   /   {}",tr("Coolest near peak","Холоднее при близкой скорости"),pick.profile,
          tr("≥95% of peak speed and ≥90% of best efficiency","≥95% макс. скорости и ≥90% лучшей эффективности"));
        c.draw_text_clipped(&hint,(x,y+84.),12.,true,p.accent_secondary,w);
    }
    for (i, (e, v)) in profiles.iter().enumerate() {
        let top = y + 123. + i as f32 * 68.;
        if top + 60. > area.y + area.h {
            break;
        }
        c.draw_text_clipped(&e.profile, (x, top), 14., true, p.text_primary, w * 0.24);
        c.draw_text_clipped(
            &format!(
                "{}    ·    {:.1} W    ·    {}    ·    {:.2} {}/W",
                e.score(),
                e.sensors.watts.unwrap_or_default(),
                peak(e),
                v,
                e.unit
            ),
            (x + w * 0.25, top),
            13.,
            true,
            p.text_secondary,
            w * 0.74,
        );
        c.fill_rounded_rect(UiRect::new(x, top + 29., w, 7.), 3., p.track_bg);
        c.fill_rounded_rect(
            UiRect::new(x, top + 29., w * (v / best) as f32, 7.),
            3.,
            if i == 0 {
                p.accent_secondary
            } else {
                p.accent_primary
            },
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
            ctx.tr(
                "Real-Time Health Audit & System Sensors",
                "Диагностика системы и датчики Windows",
            )
        } else {
            ctx.tr(
                "Real-Time Health Audit & Live hwmon Sensors",
                "Диагностика системы и все датчики hwmon",
            )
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

    let mut body_y = area.y + 56.0;
    if cfg!(target_os = "linux") {
        let (mut warn, mut tip) = state.pressure.advice(ctx.cfg);
        if !warn && ctx.frame.cpu.total_load < 70.0 {
            if let Some(core)=ctx.frame.cpu.cores.iter().find(|c|c.load_pct>=95.0) {
                warn=true;
                tip=format!("CPU {} · {:.0}% · {}",core.id,core.load_pct,ctx.tr("Possible thread bottleneck","Возможен упор в один поток"));
            }
        }
        let fg = if warn { p.status_warn } else { p.text_secondary };
        let line = format!(
            "{}   ·   {}",
            ctx.tr("PSI · 10 s", "PSI · 10 с"),
            state.pressure.summary()
        );
        c.draw_text_clipped(
            &line,
            (area.x + 4.0, body_y + 4.0),
            12.0,
            true,
            p.text_primary,
            area.w * 0.53,
        );
        c.draw_text_clipped(
            &tip,
            (area.x + area.w * 0.55, body_y + 4.0),
            12.0,
            false,
            fg,
            area.w * 0.45,
        );
        body_y += 30.0;
    }
    let body_h = (area.y + area.h - body_y).max(200.0);
    let left_w = area.w * 0.63;
    let right_w = area.w - left_w - gap;

    // Left: Health findings
    let mut findings = run_diagnostics(ctx.frame, ctx.cfg);
    if crate::diagnostics::possible_throttling(ctx.history) {
        if let Some(item) = findings.first_mut().filter(|_| ctx.frame.cpu.temp_c.is_some()) {
            if item.severity == Severity::Ok {
                item.severity = Severity::Warn;
            }
            item.recommendation = ctx
                .tr(
                    "Possible thermal limit · moderate confidence. Compare clocks and cooling.",
                    "Возможен троттлинг · средняя уверенность. Проверьте охлаждение и частоту.",
                )
                .into();
        }
    }
    let spacing = 6.0;
    let card_h = ((body_h + spacing) / findings.len() as f32 - spacing).clamp(46.0, 68.0);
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
        c.draw_text_clipped(
            &item.title,
            (r.x + 20.0 + bw, r.y + 14.0),
            13.0,
            true,
            p.text_primary,
            r.w - bw - 165.0,
        );
        let sw = c.measure(&item.summary, 11.5, true);
        c.draw_text(&item.summary, r.x + r.w - sw - 14.0, r.y + 14.0, 11.5, true, col);
        c.draw_text_clipped(
            &item.recommendation,
            (r.x + 12.0, r.y + card_h - 21.0),
            11.5,
            false,
            p.text_secondary,
            r.w - 24.0,
        );
        y += card_h + spacing;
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
        c.draw_text_clipped(
            &name,
            (scard.x + 14.0, sy + 2.0),
            11.5,
            false,
            p.text_secondary,
            scard.w - 106.0,
        );
        let vw = c.measure(&s.value, 11.5, true);
        let val_col = if s.hot { p.status_warn } else { p.accent_secondary };
        c.draw_text(
            &s.value,
            scard.x + scard.w - vw - 14.0,
            sy + 2.0,
            11.5,
            true,
            val_col,
        );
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
