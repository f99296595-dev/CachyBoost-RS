//! Performance (TuneD, sched_ext, KDE Display Hz, LACT, ananicy-cpp) & System (Arch/CachyOS) pages.

use crate::integrations::TunedProfile;
use crate::system_tools::{MaintAction, SystemTopic};

use crate::gui::actions::Action;
use crate::gui::canvas::{ButtonStyle, UiCanvas, UiRect};
use crate::gui::state::{AppUiState, Page, RenderCtx, SystemTab};

pub fn render_performance(c: &mut UiCanvas<'_>, area: UiRect, state: &AppUiState, ctx: &RenderCtx<'_>) {
    let p = c.palette;
    let cfg = ctx.cfg;
    let integ = ctx.integ;
    let lang = ctx.lang();
    let gap = 12.0;

    // Safe Monitoring Mode banner
    let sm = UiRect::new(area.x, area.y, area.w, 64.0);
    c.draw_card(sm, false);
    let sm_col = if cfg.safe_mode {
        p.accent_secondary
    } else {
        p.status_warn
    };
    c.draw_lock(sm.x + 16.0, sm.y + 13.0, cfg.safe_mode, sm_col);
    let sm_title = if cfg.safe_mode {
        ctx.tr(
            "Safe Monitoring Mode active (read-only)",
            "Безопасный режим мониторинга активен (только чтение)",
        )
    } else {
        ctx.tr(
            "Active tuning unlocked for this session",
            "Активное управление разблокировано на текущую сессию",
        )
    };
    c.draw_text(sm_title, sm.x + 34.0, sm.y + 13.0, 13.5, true, sm_col);
    c.draw_text(
        if cfg!(windows) {
            ctx.tr(
                "Protects against accidental Power Plan changes, Temp cleanup & process termination.",
                "Защищает от случайной смены плана питания, очистки Temp и завершения процессов.",
            )
        } else {
            ctx.tr(
                "Protects against accidental TuneD, sched_ext, cache cleanup & process signals.",
                "Защищает от случайного переключения профилей, sched_ext, очистки кэша и остановки процессов.",
            )
        },
        sm.x + 16.0,
        sm.y + 36.0,
        11.5,
        false,
        p.text_muted,
    );
    let sm_btn = if cfg.safe_mode {
        ctx.tr("Unlock Controls", "Разблокировать")
    } else {
        ctx.tr("Lock Safe Mode", "Вернуть защиту")
    };
    c.draw_button(
        UiRect::new(sm.x + sm.w - 208.0, sm.y + 16.0, 192.0, 32.0),
        sm_btn,
        ButtonStyle::toggle(!cfg.safe_mode),
        Some(Action::ToggleSafeMode),
    );

    let strip = UiRect::new(area.x, sm.y + sm.h + 6.0, area.w, 44.0);
    let (pick, why) = crate::boost::suggestion(ctx.frame, lang);
    let mut line = format!(
        "Smart Boost   ·   {}   /   {}   ·   {}",
        pick.label(lang),
        why,
        crate::boost::reason(pick, lang)
    );
    #[cfg(unix)]
    if !integ.tuned_active||!integ.available.contains(&pick) {
        line=ctx.tr("Smart Boost · TuneD or the suggested profile is unavailable","Smart Boost · служба TuneD или предложенный профиль недоступны").into();
    }
    if let Some(target) = state.preview {
        line = format!(
            "{}   ·   {} → {}   /   {}",
            if cfg!(windows) { "Power plan" } else { "TuneD" },
            integ.tuned_profile,
            target.tuned_name(),
            crate::boost::reason(target, lang)
        );
        c.draw_button(
            UiRect::new(strip.x + strip.w - 152.0, strip.y + 5.0, 152.0, 32.0),
            ctx.tr("Confirm", "Подтвердить"),
            ButtonStyle::primary_if(!cfg.safe_mode),
            Some(Action::ConfirmTuned),
        );
    }
    #[cfg(unix)]
    if state.pending_restore {
        line = ctx
            .tr(
                "Smart Boost · Saved profile available. Unlock to restore.",
                "Smart Boost · Исходный профиль сохранён. Разблокируйте для отката.",
            )
            .into();
        c.draw_button(
            UiRect::new(strip.x + strip.w - 152.0, strip.y + 5.0, 152.0, 32.0),
            ctx.tr("Restore", "Восстановить"),
            ButtonStyle::primary_if(!cfg.safe_mode),
            Some(Action::RestoreTuned),
        );
    }
    c.draw_text_clipped(
        &line,
        (strip.x + 4.0, strip.y + 13.0),
        12.5,
        true,
        p.text_primary,
        strip.w
            - if state.pending_restore || state.preview.is_some() {
                162.0
            } else {
                6.0
            },
    );
    let r2_y = strip.y + strip.h + 4.0;
    let r2_h = 164.0;
    let half_w = (area.w - gap) * 0.5;

    // Power Profile card (TuneD on Linux, powercfg Power Plans on Windows)
    let td = UiRect::new(area.x, r2_y, half_w, r2_h);
    c.draw_card(td, false);
    c.draw_text(
        if cfg!(windows) {
            ctx.tr(
                "Windows Power Plans (powercfg)",
                "Схемы питания Windows (powercfg)",
            )
        } else {
            "TuneD Power Profiles"
        },
        td.x + 16.0,
        td.y + 12.0,
        14.0,
        true,
        p.text_primary,
    );
    c.draw_text(
        &format!(
            "{}: {}  ·  {}: {}",
            ctx.tr("Active", "Активный"),
            integ.tuned_profile,
            if cfg!(windows) { "API" } else { "Service" },
            if integ.tuned_active { "active" } else { "inactive" },
        ),
        td.x + 16.0,
        td.y + 36.0,
        12.0,
        false,
        p.accent_secondary,
    );
    let bw = (td.w - 42.0) * 0.5;
    let active_low = integ.tuned_profile.to_lowercase();
    for (i, prof) in TunedProfile::ALL.iter().enumerate() {
        let bx = td.x + 16.0 + (bw + 10.0) * (i % 2) as f32;
        let by = td.y + 66.0 + 42.0 * (i / 2) as f32;
        #[cfg(unix)]
        let supported = integ.available.contains(prof) && !state.pending_restore;
        #[cfg(windows)]
        let supported = true;
        let is_cur = active_low == prof.tuned_name()
            || (cfg!(windows)
                && match prof {
                    TunedProfile::PowerSaver => active_low.contains("экономия"),
                    TunedProfile::Balanced => active_low.contains("сбалансирован"),
                    TunedProfile::Performance => active_low.contains("высокая производит"),
                    TunedProfile::Gaming => active_low.contains("максимальная производит"),
                });
        c.draw_button(
            UiRect::new(bx, by, bw, 34.0),
            prof.label(lang),
            ButtonStyle::toggle_if(
                is_cur || state.preview == Some(*prof),
                supported && !cfg.safe_mode && integ.tuned_active,
            ),
            Some(Action::ApplyTuned(*prof)),
        );
    }

    // Scheduler card (sched_ext on Linux, native Windows Tuning Controls on Windows)
    let scx = UiRect::new(area.x + half_w + gap, r2_y, half_w, r2_h);
    c.draw_card(scx, false);
    if cfg!(windows) {
        c.draw_text(
            ctx.tr("Windows Gaming & Memory Tuning", "Тюнинг Windows (Игры и ОЗУ)"),
            scx.x + 16.0,
            scx.y + 12.0,
            14.0,
            true,
            p.text_primary,
        );
        c.draw_text(
            &format!(
                "{}  ·  Game Mode: {}",
                integ.scx_current,
                if integ.ananicy_active { "ON" } else { "OFF" },
            ),
            scx.x + 16.0,
            scx.y + 36.0,
            12.0,
            false,
            p.accent_primary,
        );
        let wbw = (scx.w - 42.0) * 0.5;
        let gm_lbl = if integ.ananicy_active {
            ctx.tr("Game Mode: ON", "Игровой режим: ВКЛ")
        } else {
            ctx.tr("Game Mode: OFF", "Игровой режим: ВЫКЛ")
        };
        c.draw_button(
            UiRect::new(scx.x + 16.0, scx.y + 66.0, wbw, 34.0),
            gm_lbl,
            ButtonStyle::toggle_if(integ.ananicy_active, !cfg.safe_mode),
            Some(Action::SwitchScx("win_game_mode".into())),
        );
        c.draw_button(
            UiRect::new(scx.x + 26.0 + wbw, scx.y + 66.0, wbw, 34.0),
            ctx.tr("Trim RAM (Free)", "Очистить ОЗУ (Trim)"),
            ButtonStyle::normal_if(!cfg.safe_mode),
            Some(Action::SwitchScx("win_trim_ram".into())),
        );
        c.draw_button(
            UiRect::new(scx.x + 16.0, scx.y + 108.0, wbw, 34.0),
            ctx.tr("Graphics / HAGS", "Графика / HAGS"),
            ButtonStyle::Normal,
            Some(Action::SwitchScx("win_settings_gpu".into())),
        );
        c.draw_button(
            UiRect::new(scx.x + 26.0 + wbw, scx.y + 108.0, wbw, 34.0),
            ctx.tr("Game Mode Settings", "Настройки Game Mode"),
            ButtonStyle::Normal,
            Some(Action::SwitchScx("win_settings_game".into())),
        );
    } else {
        c.draw_text(
            "CachyOS sched_ext (scxctl)",
            scx.x + 16.0,
            scx.y + 12.0,
            14.0,
            true,
            p.text_primary,
        );
        c.draw_text(
            &format!(
                "{}: {}  ·  Kernel: {}",
                ctx.tr("Current", "Текущий"),
                integ.scx_current,
                ctx.frame.cpu.sched_ext,
            ),
            scx.x + 16.0,
            scx.y + 36.0,
            12.0,
            false,
            p.accent_primary,
        );
        let sched_list = prioritized_schedulers(&integ.scx_schedulers, &integ.scx_current);
        let sbw = (scx.w - 48.0) / 3.0;
        for (i, sname) in sched_list.iter().enumerate() {
            let bx = scx.x + 16.0 + (sbw + 8.0) * (i % 3) as f32;
            let by = scx.y + 66.0 + 42.0 * (i / 3) as f32;
            let is_cur = integ.scx_current.to_lowercase().contains(&sname.to_lowercase());
            c.draw_button(
                UiRect::new(bx, by, sbw, 34.0),
                sname,
                ButtonStyle::toggle_if(is_cur, !cfg.safe_mode),
                Some(Action::SwitchScx(sname.clone())),
            );
        }
    }

    // Row 3: Display Hz + Platform Integrations
    let r3_y = r2_y + r2_h + gap;
    let r3_h = (area.y + area.h - r3_y).max(170.0);

    let kde = UiRect::new(area.x, r3_y, half_w, r3_h);
    c.draw_card(kde, false);
    c.draw_text(
        if cfg!(windows) {
            ctx.tr(
                "Windows Display Refresh Rate (Win32)",
                "Частота экрана Windows (Win32)",
            )
        } else {
            ctx.tr(
                "KDE Plasma Display (kscreen-doctor)",
                "Дисплей KDE Plasma (kscreen-doctor)",
            )
        },
        kde.x + 16.0,
        kde.y + 12.0,
        14.0,
        true,
        p.text_primary,
    );
    if let Some(ref disp) = integ.display {
        c.draw_text(
            &format!(
                "{}  ·  {}x{}  ·  {:.0} Hz",
                disp.name, disp.width, disp.height, disp.current_hz
            ),
            kde.x + 16.0,
            kde.y + 40.0,
            13.0,
            true,
            p.accent_secondary,
        );
        c.draw_text(
            ctx.tr(
                "Instant on-demand refresh rate switching (0% idle CPU):",
                "Мгновенное переключение герцовки экрана (0% нагрузки в фоне):",
            ),
            kde.x + 16.0,
            kde.y + 64.0,
            11.5,
            false,
            p.text_muted,
        );
        let mut mx = kde.x + 16.0;
        let step = ((kde.w - 24.0) / disp.modes.len().max(1) as f32).min(106.);
        for (mid, hz) in &disp.modes {
            c.draw_button(
                UiRect::new(mx, kde.y + 88.0, step-8., 32.0),
                &format!("{:.0} Hz", hz),
                ButtonStyle::toggle(*mid == disp.current_mode_id),
                Some(Action::SetDisplayMode(disp.name.clone(), mid.clone())),
            );
            mx += step;
        }
    } else {
        c.draw_text(
            if cfg!(windows) {
                ctx.tr(
                    "No switchable display modes reported.",
                    "Режимы дисплея не обнаружены.",
                )
            } else {
                ctx.tr("kscreen-doctor not detected.", "kscreen-doctor не найден.")
            },
            kde.x + 16.0,
            kde.y + 44.0,
            12.0,
            false,
            p.text_muted,
        );
    }
    c.draw_button(
        UiRect::new(kde.x + 16.0, kde.y + kde.h - 44.0, 150.0, 30.0),
        ctx.tr("Refresh Status", "Обновить статус"),
        ButtonStyle::Normal,
        Some(Action::RefreshIntegrations),
    );

    let ext = UiRect::new(area.x + half_w + gap, r3_y, half_w, r3_h);
    c.draw_card(ext, false);
    c.draw_text(
        if cfg!(windows) {
            ctx.tr("Windows Integrations", "Интеграции Windows")
        } else {
            ctx.tr("CachyOS / Arch Integrations", "Интеграции CachyOS / Arch")
        },
        ext.x + 16.0,
        ext.y + 12.0,
        14.0,
        true,
        p.text_primary,
    );
    let mut ey = ext.y + 44.0;
    let lstat = if cfg!(windows) {
        if integ.lactd_active {
            "GPU Suite Detected"
        } else {
            "Task Manager"
        }
    } else if integ.lactd_active {
        "lactd: active"
    } else if integ.lact_installed {
        "installed"
    } else {
        "not installed"
    };
    let gpu_tool_lbl = if cfg!(windows) {
        "GPU / System Tool"
    } else {
        "LACT GPU Control"
    };
    c.draw_text(
        &format!("{}:  {}", gpu_tool_lbl, lstat),
        ext.x + 16.0,
        ey,
        12.0,
        false,
        p.text_primary,
    );
    if integ.lact_installed {
        c.draw_button(
            UiRect::new(ext.x + ext.w - 134.0, ey - 6.0, 118.0, 28.0),
            if cfg!(windows) { "Launch Tool" } else { "Open LACT" },
            ButtonStyle::Normal,
            Some(Action::LaunchLact),
        );
    }
    ey += 36.0;
    c.draw_text(
        &format!(
            "{}:  {}",
            if cfg!(windows) {
                "Windows Game Mode"
            } else {
                "ananicy-cpp Auto-Nice"
            },
            if integ.ananicy_active {
                "active"
            } else {
                "inactive"
            },
        ),
        ext.x + 16.0,
        ey,
        12.0,
        false,
        if integ.ananicy_active {
            p.accent_secondary
        } else {
            p.text_muted
        },
    );
    ey += 36.0;
    c.draw_button(
        UiRect::new(ext.x + 16.0, ey, 224.0, 32.0),
        if cfg!(windows) {
            ctx.tr("Open Windows System Tools", "Инструменты и winget")
        } else {
            ctx.tr("Open System Updates & AUR", "Перейти к обновлениям и AUR")
        },
        ButtonStyle::Normal,
        Some(Action::Nav(Page::System)),
    );
}

fn prioritized_schedulers(available: &[String], current: &str) -> Vec<String> {
    const PRIORITY: [&str; 6] = ["lavd", "bpfland", "rusty", "cosmos", "flash", "cake"];
    if available.is_empty() {
        return PRIORITY.iter().map(|&s| s.to_string()).collect();
    }
    let cur_low = current.to_lowercase();
    let mut sorted = available.to_vec();
    sorted.sort_by_key(|s| {
        let sl = s.to_lowercase();
        if cur_low.contains(&sl) {
            0usize
        } else if let Some(idx) = PRIORITY.iter().position(|&p| p == sl) {
            idx + 1
        } else {
            100
        }
    });
    sorted.into_iter().take(6).collect()
}

pub fn render_system(c: &mut UiCanvas<'_>, area: UiRect, state: &mut AppUiState, ctx: &RenderCtx<'_>) {
    let p = c.palette;
    let lang = ctx.lang();

    // Sub-tab bar
    let bar = UiRect::new(area.x, area.y, area.w, 46.0);
    c.draw_card(bar, false);
    let tw = (bar.w - 20.0 - 24.0) / SystemTab::ALL.len() as f32;
    for (i, tab) in SystemTab::ALL.iter().enumerate() {
        c.draw_button(
            UiRect::new(bar.x + 10.0 + (tw + 8.0) * i as f32, bar.y + 8.0, tw, 30.0),
            tab.label(lang),
            ButtonStyle::toggle(state.sys_tab == *tab),
            Some(Action::SystemSubTab(*tab)),
        );
    }

    // Action bar for active sub-tab
    let act_y = area.y + 56.0;
    let act = UiRect::new(area.x, act_y, area.w, 50.0);
    c.draw_card(act, false);
    let mut bx = act.x + 12.0;
    let idle = !state.sys_busy;

    match state.sys_tab {
        SystemTab::Startup => {
            c.draw_button(
                UiRect::new(bx, act.y + 10.0, 190.0, 30.0),
                ctx.tr("Inspect Startup", "Проверить автозагрузку"),
                ButtonStyle::primary_if(idle),
                Some(Action::SystemRunTopic(SystemTopic::Startup)),
            );
        }
        SystemTab::Updates => {
            c.draw_button(
                UiRect::new(bx, act.y + 10.0, 210.0, 30.0),
                if cfg!(windows) {
                    ctx.tr("Check winget Updates", "Проверить winget")
                } else {
                    ctx.tr("Check Repo Updates", "Проверить репозитории")
                },
                ButtonStyle::primary_if(idle),
                Some(Action::SystemRunTopic(SystemTopic::RepoUpdates)),
            );
            if !cfg!(windows) {
                bx += 220.0;
                c.draw_button(
                    UiRect::new(bx, act.y + 10.0, 200.0, 30.0),
                    ctx.tr("Check AUR (paru/yay)", "Проверить AUR (paru/yay)"),
                    ButtonStyle::normal_if(idle),
                    Some(Action::SystemRunTopic(SystemTopic::AurUpdates)),
                );
            }
        }
        SystemTab::Maintenance => {
            for ma in MaintAction::ALL {
                c.draw_button(
                    UiRect::new(bx, act.y + 10.0, 142.0, 30.0),
                    ma.label(lang),
                    ButtonStyle::toggle_if(state.sys_maint_action == ma, idle),
                    Some(Action::SystemMaint(ma)),
                );
                bx += 150.0;
            }
            c.draw_button(
                UiRect::new(bx, act.y + 10.0, 118.0, 30.0),
                ctx.tr("Inspect", "Проверить"),
                ButtonStyle::primary_if(idle),
                Some(Action::SystemRunTopic(SystemTopic::Maintenance(state.sys_maint_action))),
            );
            bx += 126.0;
            c.draw_button(
                UiRect::new(bx, act.y + 10.0, 118.0, 30.0),
                ctx.tr("Copy Cmd", "Копировать"),
                ButtonStyle::Normal,
                Some(Action::SystemCopyMaintCmd),
            );
            if state.sys_maint_action == MaintAction::Cache {
                bx += 126.0;
                c.draw_button(
                    UiRect::new(bx, act.y + 10.0, 152.0, 30.0),
                    if cfg!(windows) {
                        ctx.tr("Clean %TEMP%", "Очистить %TEMP%")
                    } else {
                        ctx.tr("Clean (Polkit)", "Очистить (Polkit)")
                    },
                    ButtonStyle::normal_if(idle && !ctx.cfg.safe_mode),
                    Some(Action::SystemCleanCachePolkit),
                );
            }
        }
        SystemTab::Snapshots => {
            c.draw_button(
                UiRect::new(bx, act.y + 10.0, 180.0, 30.0),
                if cfg!(windows) {
                    ctx.tr("Inspect OS Info", "Сведения об ОС")
                } else {
                    ctx.tr("Inspect Snapshots", "Проверить снимки")
                },
                ButtonStyle::primary_if(idle),
                Some(Action::SystemRunTopic(SystemTopic::Snapshots)),
            );
            if !cfg!(windows) {
                bx += 190.0;
                c.draw_button(
                    UiRect::new(bx, act.y + 10.0, 210.0, 30.0),
                    ctx.tr("Read Snapper via Polkit", "Snapper через Polkit"),
                    ButtonStyle::normal_if(idle),
                    Some(Action::SystemRunTopic(SystemTopic::SnapshotsPolkit)),
                );
            }
        }
    }

    // Output console viewer
    let out_y = act_y + 60.0;
    let out_card = UiRect::new(area.x, out_y, area.w, (area.y + area.h - out_y).max(180.0));
    c.draw_card(out_card, false);

    if state.sys_busy {
        c.draw_text(
            ctx.tr(
                "Running read-only inspection in background...",
                "Выполнение команды в фоне...",
            ),
            out_card.x + 16.0,
            out_card.y + 18.0,
            13.0,
            true,
            p.status_warn,
        );
    } else if state.sys_output.is_empty() {
        c.draw_text(
            ctx.tr(
                "Click an inspection button above to run on-demand (0% idle CPU overhead).",
                "Нажмите кнопку выше, чтобы запустить проверку (0% нагрузки в простое).",
            ),
            out_card.x + 16.0,
            out_card.y + 18.0,
            12.5,
            false,
            p.text_muted,
        );
    } else {
        let lines: Vec<&str> = state.sys_output.lines().collect();
        let line_h = 19.0;
        let max_lines = ((out_card.h - 28.0) / line_h).floor().max(1.0) as usize;
        state.sys_scroll = state.sys_scroll.min(lines.len().saturating_sub(max_lines));
        let mut ly = out_card.y + 14.0;
        for line in lines.iter().skip(state.sys_scroll).take(max_lines) {
            let is_hdr = line.starts_with("===") || line.starts_with("  * ");
            let col = if line.starts_with("===") {
                p.accent_primary
            } else if line.starts_with("  * ") {
                p.accent_secondary
            } else {
                p.text_primary
            };
            c.draw_text_clipped(line, (out_card.x + 16.0, ly), 12.0, is_hdr, col, out_card.w - 32.0);
            ly += line_h;
        }
    }
}
