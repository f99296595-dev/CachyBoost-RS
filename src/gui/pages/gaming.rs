//! Gaming Hub page: Steam library, GameMode, MangoHud, 1-click presets & Launch Options Builder.

use crate::gaming::{build_launch_command, GamingMode, HudPreset};
use crate::sysfs::{fmt_bytes, fmt_temp};

use crate::gui::actions::Action;
use crate::gui::canvas::{ButtonStyle, UiCanvas, UiRect};
use crate::gui::state::{AppUiState, RenderCtx};

pub fn render(c: &mut UiCanvas<'_>, area: UiRect, state: &mut AppUiState, ctx: &RenderCtx<'_>) {
    let p = c.palette;
    let f = ctx.frame;
    let g = ctx.gaming;
    let cfg = ctx.cfg;
    let lang = ctx.lang();
    let gap = 12.0;

    // Row 1: 4 ecosystem status tiles
    let tile_h = 84.0;
    let tile_w = (area.w - gap * 3.0) / 4.0;
    let tiles = [
        (
            "Steam",
            g.steam_state.clone(),
            format!("{} {}", g.games.len(), ctx.tr("games found", "игр найдено")),
            if g.steam_installed { p.accent_secondary } else { p.text_muted },
        ),
        (
            if cfg!(windows) { "Windows Game Mode" } else { "Feral GameMode" },
            g.gamemode_state.clone(),
            if cfg!(windows) { "-high (Windows Priority)" } else { "gamemoderun %command%" }.into(),
            if g.gamemode_installed { p.accent_secondary } else { p.text_muted },
        ),
        (
            if cfg!(windows) { "GPU Overlay / HAGS" } else { "MangoHud" },
            g.mangohud_version.clone(),
            if cfg!(windows) {
                if g.mangohud_has_conf { "HAGS active" } else { "WDDM standard" }
            } else if g.mangohud_has_conf {
                "MangoHud.conf active"
            } else {
                "default config"
            }
            .into(),
            if g.mangohud_installed { p.accent_primary } else { p.text_muted },
        ),
        (
            ctx.tr("Gaming Headroom", "Игровой запас"),
            format!("CPU {} · GPU {}", fmt_temp(f.cpu.temp_c, cfg.temp_unit), fmt_temp(f.gpu.temp_c, cfg.temp_unit)),
            format!("{}: {}", ctx.tr("Free RAM", "Свободно RAM"), fmt_bytes(f.mem.available)),
            p.accent_primary,
        ),
    ];

    for (i, (title, val, sub, col)) in tiles.iter().enumerate() {
        let r = UiRect::new(area.x + (tile_w + gap) * i as f32, area.y, tile_w, tile_h);
        c.draw_card(r, false);
        c.draw_text(title, r.x + 14.0, r.y + 10.0, 11.5, true, p.text_muted);
        c.draw_text_clipped(val, (r.x + 14.0, r.y + 30.0), 14.5, true, *col, r.w - 28.0);
        c.draw_text_clipped(sub, (r.x + 14.0, r.y + 56.0), 11.0, false, p.text_secondary, r.w - 28.0);
    }

    // Row 2: Quick Gaming Mode Presets bar
    let mode_y = area.y + tile_h + gap;
    let mode_card = UiRect::new(area.x, mode_y, area.w, 86.0);
    c.draw_card(mode_card, false);
    c.draw_text(
        ctx.tr(
            "Gaming Mode Presets (1-click Steam launch preset)",
            "Пресеты игровых режимов (1 клик -> параметры Steam)",
        ),
        mode_card.x + 16.0,
        mode_card.y + 11.0,
        13.5,
        true,
        p.text_primary,
    );
    c.draw_button(
        UiRect::new(mode_card.x + mode_card.w - 132.0, mode_card.y + 9.0, 116.0, 26.0),
        ctx.tr("Refresh", "Обновить"),
        ButtonStyle::Normal,
        Some(Action::RefreshGaming),
    );

    let pbw = (mode_card.w - 32.0 - 30.0) / GamingMode::ALL.len() as f32;
    for (i, mode) in GamingMode::ALL.iter().enumerate() {
        let bx = mode_card.x + 16.0 + (pbw + 10.0) * i as f32;
        c.draw_button(
            UiRect::new(bx, mode_card.y + 42.0, pbw, 32.0),
            mode.label(lang),
            ButtonStyle::Normal,
            Some(Action::ApplyGamingMode(*mode)),
        );
    }

    // Row 3: Left Launch Options Builder | Right Steam Library
    let r3_y = mode_y + mode_card.h + gap;
    let r3_h = (area.y + area.h - r3_y).max(200.0);
    let left_w = area.w * 0.58;
    let right_w = area.w - left_w - gap;

    let bcard = UiRect::new(area.x, r3_y, left_w, r3_h);
    c.draw_card(bcard, false);
    c.draw_text(
        ctx.tr("Steam Launch Options Builder", "Конструктор параметров запуска Steam"),
        bcard.x + 16.0,
        bcard.y + 12.0,
        14.0,
        true,
        p.text_primary,
    );

    let ty = bcard.y + 44.0;
    c.draw_button(
        UiRect::new(bcard.x + 16.0, ty, 138.0, 32.0),
        if cfg!(windows) { "High Priority" } else { "GameMode" },
        ButtonStyle::toggle(state.gaming_gamemode),
        Some(Action::ToggleGamingGamemode),
    );
    c.draw_button(
        UiRect::new(bcard.x + 164.0, ty, 138.0, 32.0),
        if cfg!(windows) { "FPS Counter" } else { "MangoHud" },
        ButtonStyle::toggle(state.gaming_mangohud),
        Some(Action::ToggleGamingMangohud),
    );
    c.draw_button(
        UiRect::new(bcard.x + 312.0, ty, 152.0, 32.0),
        if cfg!(windows) { "Force DX12" } else { "Proton Wayland" },
        ButtonStyle::toggle(state.gaming_wayland),
        Some(Action::ToggleGamingWayland),
    );

    let hy = ty + 46.0;
    c.draw_text(
        if cfg!(windows) { "FPS / HUD Preset:" } else { "MangoHud Preset:" },
        bcard.x + 16.0,
        hy + 7.0,
        12.0,
        true,
        p.text_secondary,
    );
    let hw = (bcard.w - 150.0 - 32.0) / HudPreset::ALL.len() as f32;
    for (i, preset) in HudPreset::ALL.iter().enumerate() {
        c.draw_button(
            UiRect::new(bcard.x + 136.0 + (hw + 6.0) * i as f32, hy, hw, 28.0),
            preset.label(),
            ButtonStyle::toggle_if(state.gaming_hud_preset == *preset, state.gaming_mangohud),
            Some(Action::SelectGamingHudPreset(*preset)),
        );
    }

    let cmd = build_launch_command(
        state.gaming_gamemode,
        state.gaming_mangohud,
        state.gaming_hud_preset,
        state.gaming_wayland,
    );
    let py = hy + 44.0;
    c.draw_text(
        ctx.tr(
            "Ready for Steam -> Game Properties -> Launch Options:",
            "Готовая строка для Steam -> Свойства игры -> Параметры запуска:",
        ),
        bcard.x + 16.0,
        py,
        11.5,
        false,
        p.text_muted,
    );
    let cmd_box = UiRect::new(bcard.x + 16.0, py + 22.0, bcard.w - 32.0, 38.0);
    c.fill_rounded_rect(cmd_box, 8.0, p.bg_elevated);
    c.stroke_rounded_rect(cmd_box, 8.0, p.accent_primary.with_alpha(120), 1.0);
    c.draw_text_clipped(&cmd, (cmd_box.x + 12.0, cmd_box.y + 11.0), 12.0, true, p.accent_secondary, cmd_box.w - 24.0);

    let by = cmd_box.y + cmd_box.h + 16.0;
    c.draw_button(
        UiRect::new(bcard.x + 16.0, by, 196.0, 34.0),
        ctx.tr("Copy Launch Command", "Копировать команду"),
        ButtonStyle::Primary,
        Some(Action::CopyLaunchCmd),
    );
    if !cfg!(windows) {
        c.draw_button(
            UiRect::new(bcard.x + 224.0, by, 210.0, 34.0),
            ctx.tr("Save MangoHud.conf", "Записать MangoHud.conf"),
            ButtonStyle::Normal,
            Some(Action::WriteMangohudConf),
        );
    }

    // Installed Games Library
    let lcard = UiRect::new(area.x + left_w + gap, r3_y, right_w, r3_h);
    c.draw_card(lcard, false);
    c.draw_text(
        &format!(
            "{} ({})",
            if cfg!(windows) {
                ctx.tr("Game Library (Steam/Epic/GOG)", "Игры (Steam / Epic / GOG)")
            } else {
                ctx.tr("Steam Library", "Библиотека Steam")
            },
            g.games.len()
        ),
        lcard.x + 16.0,
        lcard.y + 12.0,
        14.0,
        true,
        p.text_primary,
    );

    if g.games.is_empty() {
        c.draw_text(
            ctx.tr(
                "No installed Steam games detected (read-only scan).",
                "Установленные игры Steam не найдены (read-only скан).",
            ),
            lcard.x + 16.0,
            lcard.y + 46.0,
            12.0,
            false,
            p.text_muted,
        );
        return;
    }

    let max_rows = ((lcard.h - 54.0) / 26.0).floor().max(1.0) as usize;
    state.gaming_games_scroll = state
        .gaming_games_scroll
        .min(g.games.len().saturating_sub(max_rows));
    let mut gy = lcard.y + 40.0;
    for (i, gm) in g.games.iter().skip(state.gaming_games_scroll).take(max_rows).enumerate() {
        if i % 2 == 1 {
            c.fill_rounded_rect(
                UiRect::new(lcard.x + 10.0, gy - 2.0, lcard.w - 20.0, 24.0),
                5.0,
                p.bg_elevated.with_alpha(95),
            );
        }
        c.draw_text_clipped(&gm.name, (lcard.x + 16.0, gy + 2.0), 12.0, false, p.text_primary, lcard.w - 110.0);
        let id_s = format!("#{}", gm.app_id);
        let idw = c.measure(&id_s, 11.0, false);
        c.draw_text(&id_s, lcard.x + lcard.w - idw - 16.0, gy + 3.0, 11.0, false, p.text_muted);
        gy += 26.0;
    }
}
