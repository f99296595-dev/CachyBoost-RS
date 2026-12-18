//! Gaming Hub page: Steam library, GameMode, MangoHud, 1-click presets & Launch Options Builder.

use crate::gaming::{build_launch_command, GamingMode, HudPreset};
use crate::sysfs::{fmt_bytes, fmt_temp};

use crate::gui::actions::Action;
use crate::gui::canvas::{ButtonStyle, UiCanvas, UiRect};
use crate::gui::state::{AppUiState, RenderCtx};

pub fn render(c: &mut UiCanvas<'_>, area: UiRect, state: &mut AppUiState, ctx: &RenderCtx<'_>) {
    #[cfg(unix)]
    if let Some(editor)=&state.editor {return render_rule(c,area,ctx,editor)}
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
                ctx.tr("Steam · Select a game", "Steam · Выберите игру")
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
        #[cfg(unix)]
        if let Ok(id)=gm.app_id.parse::<u32>() {
            let r=UiRect::new(lcard.x+8.0,gy-3.0,lcard.w-16.0,25.0);
            c.register_hit(r,Action::GameRule(RuleAction::Open(id)));
            if c.hovered(r){c.fill_rounded_rect(r,4.0,p.accent_primary.with_alpha(30));}
        }
        let id_s = format!("#{}", gm.app_id);
        let idw = c.measure(&id_s, 11.0, false);
        c.draw_text(&id_s, lcard.x + lcard.w - idw - 16.0, gy + 3.0, 11.0, false, p.text_muted);
        gy += 26.0;
    }
}

#[cfg(unix)]
pub use rules::*;
#[cfg(unix)]
mod rules {
    use super::*;
    use crate::{gui::GuiApp, integrations::TunedProfile as T, sessions::Editor};
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub enum RuleAction {
        Open(u32),
        Back,
        Profile(Option<T>),
        GameMode,
        Hud(Option<HudPreset>),
        Wayland,
        Save,
    }

    pub fn edit_rule(app: &mut GuiApp, a: RuleAction) -> Result<(), String> {
        let state = &mut app.state;
        if let RuleAction::Open(id) = a {
            let name = app
                .gaming
                .games
                .iter()
                .find(|g| g.app_id == id.to_string())
                .ok_or("Steam AppID")?
                .name
                .clone();
            state.editor = Some(Editor::open(id, name)?);
            return Ok(());
        }
        let Some(editor) = state.editor.as_mut() else {
            return Ok(());
        };
        let rule = &mut editor.rule;
        match a {
            RuleAction::Open(_) => (),
            RuleAction::Back => state.editor = None,
            RuleAction::Profile(p) => {
                rule.profile = p;
                if p.is_some() {
                    rule.gamemode = false;
                }
            }
            RuleAction::GameMode => {
                rule.gamemode = !rule.gamemode;
                if rule.gamemode {
                    rule.profile = None;
                }
            }
            RuleAction::Hud(h) => rule.hud = h,
            RuleAction::Wayland => rule.wayland = !rule.wayland,
            RuleAction::Save => {
                let cmd = editor.save_command(app.cfg.safe_mode)?;
                crate::gaming::copy_to_clipboard(&cmd).map_err(|e|format!("{} · {e}",app.cfg.tr("Rule saved, clipboard failed","Правило сохранено, не удалось скопировать")))?;
                app.set_toast(
                    app.cfg
                        .tr(
                            "Saved · Paste into Steam launch options",
                            "Сохранено · Вставьте в параметры запуска Steam",
                        )
                        .into(),
                );
            }
        }
        Ok(())
    }
    pub fn render_rule(c: &mut UiCanvas<'_>, area: UiRect, ctx: &RenderCtx<'_>, e: &Editor) {
        let p = c.palette;
        let r = &e.rule;
        let x = area.x + 14.;
        let y = area.y + 12.;
        let w = area.w - 28.;
        let act = |a| Some(Action::GameRule(a));
        c.draw_card(UiRect::new(area.x, area.y, area.w, 258.), false);
        c.draw_button(
            UiRect::new(x, y, 104., 30.),
            ctx.tr("Library", "К списку"),
            ButtonStyle::Normal,
            act(RuleAction::Back),
        );
        c.draw_text_clipped(
            &format!("{}  ·  #{}", e.name, e.id),
            (x + 120., y + 6.),
            16.,
            true,
            p.text_primary,
            w - 120.,
        );
        c.draw_text_clipped(ctx.tr("TuneD · apply at launch and restore on exit. Unlock under Performance first.","TuneD · применить при запуске и вернуть при выходе. Разблокировка в разделе «Производительность»."),(x,y+44.),12.,false,p.text_secondary,w);
        let bw = (w - 32.) / 5.;
        for (i, prof) in std::iter::once(None).chain(T::ALL.map(Some)).enumerate() {
            let label = match prof {
                None => ctx.tr("Keep current", "Без смены"),
                Some(T::PowerSaver) => "Eco",
                Some(T::Balanced) => "Balanced",
                Some(T::Performance) => "Performance",
                Some(T::Gaming) => "Gaming",
            };
            c.draw_button(
                UiRect::new(x + i as f32 * (bw + 8.), y + 65., bw, 30.),
                label,
                ButtonStyle::toggle_if(r.profile == prof, prof.is_none() || !ctx.cfg.safe_mode),
                act(RuleAction::Profile(prof)),
            );
        }
        let hw = (w - 30.) / 6.;
        for (i, h) in std::iter::once(None).chain(HudPreset::ALL.map(Some)).enumerate() {
            c.draw_button(
                UiRect::new(x + i as f32 * (hw + 6.), y + 106., hw, 30.),
                h.map(HudPreset::label).unwrap_or("HUD off"),
                ButtonStyle::toggle(r.hud == h),
                act(RuleAction::Hud(h)),
            );
        }
        c.draw_button(
            UiRect::new(x, y + 148., 128., 30.),
            "GameMode",
            ButtonStyle::toggle(r.gamemode),
            act(RuleAction::GameMode),
        );
        c.draw_button(
            UiRect::new(x + 136., y + 148., 150., 30.),
            "Proton Wayland",
            ButtonStyle::toggle(r.wayland),
            act(RuleAction::Wayland),
        );
        c.draw_button(
            UiRect::new(x + w - 280., y + 148., 280., 30.),
            ctx.tr("Save & copy Steam command", "Сохранить и скопировать для Steam"),
            ButtonStyle::primary_if(!ctx.cfg.safe_mode || r.profile.is_none()),
            act(RuleAction::Save),
        );
        c.draw_text_clipped(
            ctx.tr(
                "Paste once into Steam launch options. TuneD and GameMode are mutually exclusive.",
                "Вставьте команду в параметры запуска Steam один раз. Выберите либо GameMode, либо TuneD.",
            ),
            (x, y + 201.),
            12.,
            false,
            p.text_secondary,
            w,
        );
        c.draw_text_clipped(
            ctx.tr(
                "Recent sessions · min / mean / max · σ = clock variation",
                "Последние сессии · мин / среднее / макс · σ частоты в МГц",
            ),
            (x, y + 268.),
            14.,
            true,
            p.text_primary,
            w,
        );
        let cols = [0., 0.22, 0.37, 0.52, 0.67, 0.9, 1.];
        let row = |c: &mut UiCanvas<'_>, top: f32, items: [String; 6]| {
            for (i, v) in items.iter().enumerate() {
                c.draw_text_clipped(
                    v,
                    (x + w * cols[i], top),
                    11.5,
                    false,
                    p.text_secondary,
                    w * (cols[i + 1] - cols[i]) - 4.,
                );
            }
        };
        row(
            c,
            y + 300.,
            [
                ctx.tr("Time · profile", "Время · профиль"),
                "CPU %",
                "GPU %",
                "CPU °C",
                "MHz",
                "σ",
            ]
            .map(str::to_string),
        );
        for (i, s) in e.history.iter().enumerate() {
            let top = y + 329. + i as f32 * 40.;
            if top + 30. > area.y + area.h {
                break;
            }
            let age=std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default().as_secs().saturating_sub(s.started);
            let stamp=if age<60 {ctx.tr("Just now","Только что").to_owned()}
                else {format!("{} {}",age/60,ctx.tr("min ago","мин назад"))};
            c.draw_text_clipped(&format!("{}   ·   {}",s.profile,stamp),(x,top+15.),10.5,false,p.text_muted,w*0.52);
            row(
                c,
                top,
                [
                    format!("{} · {} {}", i+1, s.secs, ctx.tr("s","с")),
                    s.cpu.summary(),
                    s.gpu.summary(),
                    s.temp.summary(),
                    s.mhz.summary(),
                    s.mhz
                        .deviation()
                        .map(|d| format!("{d:.0}"))
                        .unwrap_or("N/A".into()),
                ],
            );
        }
        if e.history.is_empty() {
            c.draw_text(
                ctx.tr("No sessions yet", "Сессий пока нет"),
                x,
                y + 330.,
                13.,
                false,
                p.text_muted,
            );
        }
    }
}
