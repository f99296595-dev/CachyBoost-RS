//! Ctrl+K Command Palette item builder, multi-word fuzzy filter, and modal overlay.

use crate::config::{AppConfig, ChartWindow, SurfaceStyle};
use crate::integrations::SystemIntegrations;
use crate::theme::{Rgba, THEMES};

use super::actions::Action;
use super::canvas::{UiCanvas, UiRect};
use super::state::{AppUiState, Page, PaletteItem};

pub fn build_palette_items(
    cfg: &AppConfig,
    integ: &SystemIntegrations,
    desktop_installed: bool,
) -> Vec<PaletteItem> {
    let lang = cfg.lang;
    let mut items = Vec::with_capacity(36);

    for page in Page::navigation() {
        items.push(PaletteItem {
            label: page.palette_label(lang).into(),
            keywords: page.palette_keywords().into(),
            action: Action::Nav(page),
        });
    }

    for theme in THEMES {
        items.push(PaletteItem {
            label: format!("{}: {}", lang.tr("Theme", "Тема"), theme.label),
            keywords: format!("theme color {} {}", theme.id, theme.label.to_lowercase()),
            action: Action::SelectTheme(theme.id),
        });
    }

    for surface in SurfaceStyle::ALL {
        items.push(PaletteItem {
            label: format!("Surface: {}", surface.label()),
            keywords: format!("surface style {} {}", surface.as_str(), surface.label().to_lowercase()),
            action: Action::SelectSurface(surface),
        });
    }

    items.push(PaletteItem {
        label: lang
            .tr("Toggle Safe Monitoring Mode", "Переключить безопасный режим")
            .into(),
        keywords: "safe mode unlock lock безопасность".into(),
        action: Action::ToggleSafeMode,
    });
    items.push(PaletteItem {
        label: lang
            .tr("Copy Hardware Spec Card", "Скопировать карточку железа (Spec Card)")
            .into(),
        keywords: "spec card export hardware copy".into(),
        action: Action::ExportSpecCard,
    });
    items.push(PaletteItem {
        label: lang
            .tr("Export Diagnostics Report", "Сохранить отчёт диагностики")
            .into(),
        keywords: "diagnostics export report save".into(),
        action: Action::ExportDiagReport,
    });

    if let Some(ref disp) = integ.display {
        for (mid, hz) in &disp.modes {
            items.push(PaletteItem {
                label: format!("Display {}: {:.0} Hz", disp.name, hz),
                keywords: format!("display refresh rate hz {} {:.0}", disp.name, hz),
                action: Action::SetDisplayMode(disp.name.clone(), mid.clone()),
            });
        }
    }
    if integ.lact_installed {
        items.push(PaletteItem {
            label: if cfg!(windows) {
                "Open GPU Tool (Afterburner / Adrenalin / NVIDIA / TaskMgr)".into()
            } else {
                "Open LACT GPU Control".into()
            },
            keywords: "lact afterburner adrenalin nvidia gpu fan overclock taskmgr".into(),
            action: Action::LaunchLact,
        });
    }
    if cfg!(windows) {
        items.push(PaletteItem {
            label: lang
                .tr("Toggle Windows Game Mode", "Переключить игровой режим Windows")
                .into(),
            keywords: "windows game mode gaming режим игры".into(),
            action: Action::SwitchScx("win_game_mode".into()),
        });
        items.push(PaletteItem {
            label: lang
                .tr("Trim RAM Working Sets (Free Memory)", "Очистить ОЗУ (Trim Working Sets)")
                .into(),
            keywords: "ram memory trim clean optimize flush память озу очистить".into(),
            action: Action::SwitchScx("win_trim_ram".into()),
        });
        items.push(PaletteItem {
            label: lang
                .tr("Open Windows Graphics / HAGS Settings", "Открыть настройки графики / HAGS")
                .into(),
            keywords: "hags graphics settings gpu windows настройки графики".into(),
            action: Action::SwitchScx("win_settings_gpu".into()),
        });
    }

    items.push(PaletteItem {
        label: lang
            .tr("Toggle Floating Mini-HUD (Ctrl+H)", "Плавающий Mini-HUD (Ctrl+H)")
            .into(),
        keywords: "hud mini overlay floating window компакт".into(),
        action: Action::ToggleMiniHud,
    });
    items.push(PaletteItem {
        label: lang
            .tr("Start/Stop CSV Telemetry Log (Ctrl+R)", "Запись телеметрии в CSV (Ctrl+R)")
            .into(),
        keywords: "record rec csv log export telemetry запись лог".into(),
        action: Action::ToggleRecording,
    });
    items.push(PaletteItem {
        label: if cfg!(windows) {
            lang.tr("Toggle Thermal/RAM Alerts", "Уведомления о перегреве/ОЗУ")
        } else {
            lang.tr("Toggle KDE Thermal/RAM Alerts", "Уведомления о перегреве/ОЗУ (KDE)")
        }
        .into(),
        keywords: "alerts notify notifications warning уведомления перегрев".into(),
        action: Action::ToggleAlerts,
    });
    items.push(PaletteItem {
        label: lang
            .tr("Cycle Next Theme (Ctrl+T)", "Следующая тема (Ctrl+T)")
            .into(),
        keywords: "theme next cycle color тема".into(),
        action: Action::CycleTheme,
    });
    items.push(PaletteItem {
        label: lang
            .tr("Cycle Surface Style (Ctrl+G)", "Сменить стиль поверхности (Ctrl+G)")
            .into(),
        keywords: "surface liquid glass classic flat стиль".into(),
        action: Action::CycleSurface,
    });

    for win in ChartWindow::ALL {
        items.push(PaletteItem {
            label: format!("{}: {}", lang.tr("Chart History", "Окно графиков"), win.label()),
            keywords: format!("chart history window time {}", win.label()),
            action: Action::SelectChartWindow(win),
        });
    }

    items.push(PaletteItem {
        label: lang
            .tr("Run All Benchmarks Suite", "Запустить все бенчмарки")
            .into(),
        keywords: "benchmark run all suite cpu gpu ram latency disk".into(),
        action: Action::RunBenchAll,
    });

    let desk_label = if cfg!(windows) {
        if desktop_installed {
            lang.tr("Remove Start Menu Shortcut", "Удалить ярлык из меню Пуск")
        } else {
            lang.tr("Install Start Menu Shortcut", "Добавить ярлык в меню Пуск")
        }
    } else if desktop_installed {
        lang.tr("Remove KDE Menu Shortcut", "Удалить ярлык из меню KDE")
    } else {
        lang.tr("Install KDE Menu Shortcut", "Добавить ярлык в меню KDE")
    };
    items.push(PaletteItem {
        label: desk_label.into(),
        keywords: "desktop shortcut icon start menu kde launcher ярлык пуск".into(),
        action: Action::ToggleDesktopEntry,
    });

    items.push(PaletteItem {
        label: lang
            .tr(
                "Surprise · Shuffle settings",
                "Сюрприз · Перемешать настройки",
            )
            .into(),
        keywords: "surprise random shuffle настройки случайно сюрприз".into(),
        action: Action::Surprise,
    });
    items.push(PaletteItem {
        label: lang
            .tr("Toggle Dementia Mode (Settings Amnesia)", "Режим «Деменция» (забывает настройки)")
            .into(),
        keywords: "dementia amnesia forget chaos fun деменция дименция склероз забыл".into(),
        action: Action::ToggleDementiaMode,
    });
    items.push(PaletteItem {
        label: lang
            .tr(
                "Toggle Dopamine Pit (timing game)",
                "Режим «Дофаминовая яма» (игра на точность)",
            )
            .into(),
        keywords: "dopamine pit gray void clicker chaos fun дофамин дофаминовая яма доза".into(),
        action: Action::ToggleDopaminePit,
    });
    if cfg.dopamine_pit {
        items.push(PaletteItem {
            label: lang
                .tr("Dopamine boost (Ctrl+D)", "Импульс дофамина (Ctrl+D)")
                .into(),
            keywords: "dopamine hit boost click доза дофамин".into(),
            action: Action::ClaimDopamineHit,
        });
    }

    items.push(PaletteItem {
        label: lang
            .tr("Switch Language (EN / RU)", "Переключить язык (RU / EN)")
            .into(),
        keywords: "language lang ru en язык".into(),
        action: Action::SelectLang(lang.toggle()),
    });

    items
}

pub fn filter_palette_items(items: &[PaletteItem], query: &str) -> Vec<PaletteItem> {
    let words: Vec<String> = query
        .split_whitespace()
        .map(str::to_lowercase)
        .collect();
    if words.is_empty() {
        return items.to_vec();
    }
    items
        .iter()
        .filter(|it| {
            let hay = format!("{} {}", it.label.to_lowercase(), it.keywords.to_lowercase());
            words.iter().all(|w| hay.contains(w))
        })
        .cloned()
        .collect()
}

pub fn render_command_palette(
    c: &mut UiCanvas<'_>,
    state: &AppUiState,
    cfg: &AppConfig,
    integ: &SystemIntegrations,
) {
    let p = c.palette;
    let lang = cfg.lang;

    // Dim backdrop
    let full = UiRect::new(0.0, 0.0, c.width(), c.height());
    c.fill_rect(full, Rgba(0, 0, 0, 128));
    c.register_hit(full, Action::ClosePalette);

    let (mw, mh) = (520.0, 390.0);
    let modal = UiRect::new((c.width() - mw) * 0.5, (c.height() - mh) * 0.36, mw, mh);
    c.fill_rounded_rect(modal, 14.0, p.bg_card.with_alpha(248));
    c.stroke_rounded_rect(modal, 14.0, p.accent_primary, 1.8);
    // Absorb clicks inside the modal so they don't dismiss it.
    c.register_hit(modal, Action::OpenPalette);

    // Search input field
    let ir = UiRect::new(modal.x + 14.0, modal.y + 14.0, modal.w - 28.0, 38.0);
    c.fill_rounded_rect(ir, 8.0, p.bg_elevated);
    c.stroke_rounded_rect(ir, 8.0, p.accent_primary, 1.4);
    c.draw_search_icon(ir.x + 12.0, ir.y + 12.0, p.accent_primary);

    let (disp, col) = if state.palette_query.is_empty() {
        (
            lang.tr(
                "Jump to page, theme, Liquid Glass, 60/90 Hz...",
                "Найти вкладку, тему, Liquid Glass, 60/90 Hz...",
            )
            .to_string(),
            p.text_muted,
        )
    } else {
        (format!("{}|", state.palette_query), p.text_primary)
    };
    c.draw_text_clipped(&disp, (ir.x + 32.0, ir.y + 11.0), 13.0, false, col, ir.w - 44.0);

    let all = build_palette_items(cfg, integ, state.desktop_installed);
    let filtered = filter_palette_items(&all, &state.palette_query);
    let max_vis = 9usize;
    let sel = state.palette_selected.min(filtered.len().saturating_sub(1));
    let scroll = sel.saturating_sub(max_vis - 1);

    let mut ry = ir.y + ir.h + 12.0;
    for (vis_idx, item) in filtered.iter().enumerate().skip(scroll).take(max_vis) {
        let rr = UiRect::new(modal.x + 14.0, ry, modal.w - 28.0, 32.0);
        let is_sel = vis_idx == sel;
        if is_sel || c.hovered(rr) {
            c.fill_rounded_rect(rr, 7.0, p.accent_primary.with_alpha(if is_sel { 55 } else { 32 }));
        }
        c.draw_text_clipped(
            &item.label,
            (rr.x + 12.0, rr.y + 8.5),
            12.5,
            is_sel,
            p.text_primary,
            rr.w - 24.0,
        );
        c.register_hit(rr, Action::PaletteSelect(vis_idx));
        ry += 34.0;
    }

    c.draw_text(
        lang.tr(
            "Up/Down navigate  ·  Enter execute  ·  Esc close",
            "Вверх/Вниз выбор  ·  Enter выполнить  ·  Esc закрыть",
        ),
        modal.x + 16.0,
        modal.y + modal.h - 24.0,
        11.0,
        false,
        p.text_muted,
    );
}
