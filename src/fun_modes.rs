//! Optional toggleable Chaos / Fun Modes (100% safe, strictly visual/in-app settings):
//! - **Dementia Mode (`dementia_mode`)**: periodically "forgets" visual settings, resets/shuffles
//!   themes/surfaces/units/language, and wanders tabs (never touches OS state or `safe_mode`).
//! - **Dopamine Pit (`dopamine_pit`)**: drains screen saturation & brightness into bleak monochrome
//!   gloom as dopamine decays to 0%, with a glowing "Dopamine Hit" button, tolerance scaling, and
//!   neon burst particles.

use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::config::{AppConfig, ChartWindow, CornerStyle, Lang, SurfaceStyle, TempUnit};
use crate::gui::actions::Action;
use crate::gui::canvas::{UiCanvas, UiRect};
use crate::gui::chrome::SIDEBAR_W;
use crate::gui::state::{AppUiState, Page};
use crate::theme::{Rgba, THEMES};

#[derive(Clone, Debug)]
pub struct DopamineSpark {
    pub x: f32,
    pub y: f32,
    pub vx: f32,
    pub vy: f32,
    pub radius: f32,
    pub color: Rgba,
    pub life: f32,
    pub max_life: f32,
}

#[derive(Clone, Debug)]
struct DementiaBaseline {
    lang: Lang,
    theme: String,
    surface_style: SurfaceStyle,
    corner_style: CornerStyle,
    temp_unit: TempUnit,
    compact_density: bool,
    chart_window: ChartWindow,
    poll_ms: u64,
}

#[derive(Clone, Debug)]
pub struct FunModesState {
    rng: u64,
    next_dementia: Instant,
    dementia_baseline: Option<DementiaBaseline>,
    pub dementia_events: u32,
    pub dementia_confused_subtitle: Option<&'static str>,
    pub dopamine_level: f32,
    pub dopamine_hits: u32,
    last_dopamine_tick: Instant,
    pub sparks: Vec<DopamineSpark>,
}

impl Default for FunModesState {
    fn default() -> Self {
        let seed = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(0x9E37_79B9_7F4A_7C15)
            ^ 0xCAFE_BABE_1337_D00D;
        let now = Instant::now();
        Self {
            rng: seed.max(1),
            next_dementia: now + Duration::from_secs(6),
            dementia_baseline: None,
            dementia_events: 0,
            dementia_confused_subtitle: None,
            dopamine_level: 32.0,
            dopamine_hits: 0,
            last_dopamine_tick: now,
            sparks: Vec::new(),
        }
    }
}

impl FunModesState {
    fn next_u64(&mut self) -> u64 {
        let mut x = self.rng;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.rng = x.max(1);
        x
    }

    fn next_usize(&mut self, bound: usize) -> usize {
        if bound <= 1 {
            return 0;
        }
        (self.next_u64() as usize) % bound
    }

    fn next_f32(&mut self) -> f32 {
        ((self.next_u64() >> 40) as f32) / ((1u64 << 24) as f32)
    }

    pub fn on_dementia_toggled(&mut self, cfg: &mut AppConfig) {
        self.next_dementia = Instant::now() + Duration::from_secs(5);
        if cfg.dementia_mode {
            // Snapshot user's real cosmetic preferences so turning Dementia OFF restores everything cleanly.
            self.dementia_baseline = Some(DementiaBaseline {
                lang: cfg.lang,
                theme: cfg.theme.clone(),
                surface_style: cfg.surface_style,
                corner_style: cfg.corner_style,
                temp_unit: cfg.temp_unit,
                compact_density: cfg.compact_density,
                chart_window: cfg.chart_window,
                poll_ms: cfg.poll_ms,
            });
        } else {
            self.dementia_confused_subtitle = None;
            if let Some(base) = self.dementia_baseline.take() {
                cfg.lang = base.lang;
                cfg.theme = base.theme;
                cfg.surface_style = base.surface_style;
                cfg.corner_style = base.corner_style;
                cfg.temp_unit = base.temp_unit;
                cfg.compact_density = base.compact_density;
                cfg.chart_window = base.chart_window;
                cfg.poll_ms = base.poll_ms;
            }
        }
    }

    pub fn on_dopamine_toggled(&mut self, enabled: bool) {
        self.last_dopamine_tick = Instant::now();
        if enabled {
            // Start slightly above zero so the user visibly watches colors drain into the pit.
            self.dopamine_level = 36.0;
            self.dopamine_hits = 0;
        } else {
            self.sparks.clear();
        }
    }

    /// Periodically triggers harmless UI/setting amnesia while `cfg.dementia_mode` is enabled.
    /// Returns `Some((toast_message, visual_chrome_changed))` when an episode occurs.
    pub fn tick_dementia(
        &mut self,
        cfg: &mut AppConfig,
        page: &mut Page,
        search_query: &mut String,
    ) -> Option<(String, bool)> {
        if !cfg.dementia_mode {
            return None;
        }
        let now = Instant::now();
        if now < self.next_dementia {
            return None;
        }
        let delay = 6 + (self.next_u64() % 6); // every 6..11 seconds
        self.next_dementia = now + Duration::from_secs(delay);
        self.dementia_events = self.dementia_events.saturating_add(1);

        let action_idx = self.next_usize(8);
        let mut chrome_changed = false;
        let msg = match action_idx {
            0 => {
                // Forget color theme
                let t = THEMES[self.next_usize(THEMES.len())];
                cfg.theme = t.id.to_string();
                chrome_changed = true;
                self.dementia_confused_subtitle = Some(cfg.tr(
                    "Wait... wasn't this theme blue a second ago?",
                    "Подожди... тема же секунду назад была другая?",
                ));
                cfg.tr(
                    "Dementia: forgot your theme, picked another one...",
                    "Деменция: забыл твою тему, поставил какую-то другую...",
                )
                .to_string()
            }
            1 => {
                // Forget surface style
                cfg.surface_style = SurfaceStyle::ALL[self.next_usize(SurfaceStyle::ALL.len())];
                cfg.tr(
                    "Dementia: forgot surface style, reset it.",
                    "Деменция: забыл стиль интерфейса, сбросил поверхность.",
                )
                .to_string()
            }
            2 => {
                // Forget corner style & density
                cfg.corner_style = match cfg.corner_style {
                    CornerStyle::Rounded => CornerStyle::Sharp,
                    CornerStyle::Sharp => CornerStyle::Rounded,
                };
                cfg.compact_density = !cfg.compact_density;
                chrome_changed = true;
                cfg.tr(
                    "Dementia: were the corners rounded or sharp? Flipped them.",
                    "Деменция: углы были круглые или острые? Поменял наугад.",
                )
                .to_string()
            }
            3 => {
                // Forget temperature units
                cfg.temp_unit = match cfg.temp_unit {
                    TempUnit::Celsius => TempUnit::Fahrenheit,
                    TempUnit::Fahrenheit => TempUnit::Celsius,
                };
                cfg.tr(
                    "Dementia: wait, do we measure temps in °F or °C?",
                    "Деменция: погоди, мы в °C или в °F температуру мерили?",
                )
                .to_string()
            }
            4 => {
                // Forget language
                cfg.lang = cfg.lang.toggle();
                cfg.tr(
                    "Dementia: wait, what language was this app in?",
                    "Деменция: подожди, а на каком языке мы читали?",
                )
                .to_string()
            }
            5 => {
                // Forget why we opened this tab (NEVER pull user away from Settings so they can disable it!)
                if *page != Page::Settings {
                    let choices = [
                        Page::Overview,
                        Page::Cpu,
                        Page::Gpu,
                        Page::Memory,
                        Page::Storage,
                        Page::Diagnostics,
                    ];
                    *page = choices[self.next_usize(choices.len())];
                }
                if !search_query.is_empty() {
                    let keep = search_query.chars().count() / 2;
                    *search_query = search_query.chars().take(keep).collect();
                }
                self.dementia_confused_subtitle = Some(cfg.tr(
                    "Forgot why I walked into this tab...",
                    "Забыл, зачем вообще открыл эту вкладку...",
                ));
                cfg.tr(
                    "Dementia: wait, why did we open this page?",
                    "Деменция: забыл зачем сюда зашёл... о, графики!",
                )
                .to_string()
            }
            6 => {
                // Forget chart window / poll interval
                cfg.chart_window = ChartWindow::ALL[self.next_usize(ChartWindow::ALL.len())];
                let polls = [500u64, 1000, 2000];
                cfg.poll_ms = polls[self.next_usize(polls.len())];
                cfg.tr(
                    "Dementia: reset chart window & refresh rate. Or was it always like this?",
                    "Деменция: сбросил графики и интервал... или так и было?",
                )
                .to_string()
            }
            _ => {
                // Full cosmetic memory wipe (preserves safe_mode, dementia_mode, dopamine_pit!)
                let keep_dem = cfg.dementia_mode;
                let keep_dop = cfg.dopamine_pit;
                let keep_safe = cfg.safe_mode;
                let keep_w = cfg.win_w;
                let keep_h = cfg.win_h;
                *cfg = AppConfig::default();
                cfg.dementia_mode = keep_dem;
                cfg.dopamine_pit = keep_dop;
                cfg.safe_mode = keep_safe;
                cfg.win_w = keep_w;
                cfg.win_h = keep_h;
                chrome_changed = true;
                self.dementia_confused_subtitle = Some(cfg.tr(
                    "Wait... have we met before? Reset all visual settings!",
                    "Подожди... мы раньше встречались? Сбросил все настройки!",
                ));
                cfg.tr(
                    "Dementia: TOTAL MEMORY WIPE! Reset UI settings to defaults.",
                    "Деменция: ПОЛНЫЙ ПРОВАЛ ПАМЯТИ! Сбросил настройки по умолчанию.",
                )
                .to_string()
            }
        };

        Some((msg, chrome_changed))
    }

    /// Claim a temporary burst of neon dopamine (with growing tolerance!).
    pub fn claim_dopamine_hit(&mut self, origin_x: f32, origin_y: f32, lang: Lang) -> String {
        self.dopamine_hits = self.dopamine_hits.saturating_add(1);
        let boost = (62.0 / (1.0 + self.dopamine_hits as f32 * 0.10)).max(18.0);
        self.dopamine_level = (self.dopamine_level + boost).min(100.0);
        self.last_dopamine_tick = Instant::now();

        const NEON: [Rgba; 6] = [
            Rgba::rgb(0x00, 0xF5, 0xD4),
            Rgba::rgb(0xFF, 0x2E, 0x97),
            Rgba::rgb(0xFF, 0xD1, 0x66),
            Rgba::rgb(0x38, 0xBD, 0xF8),
            Rgba::rgb(0xA8, 0x55, 0xF7),
            Rgba::rgb(0x4A, 0xDE, 0x80),
        ];

        for i in 0..20 {
            let angle = (i as f32 / 20.0) * std::f32::consts::TAU + self.next_f32() * 0.4;
            let speed = 90.0 + self.next_f32() * 190.0;
            let radius = 2.5 + self.next_f32() * 3.5;
            let life = 0.75 + self.next_f32() * 0.45;
            self.sparks.push(DopamineSpark {
                x: origin_x,
                y: origin_y,
                vx: angle.cos() * speed,
                vy: angle.sin() * speed - 95.0,
                radius,
                color: NEON[i % NEON.len()],
                life,
                max_life: 1.2,
            });
        }
        if self.sparks.len() > 80 {
            let drop_n = self.sparks.len() - 80;
            self.sparks.drain(0..drop_n);
        }

        if self.dopamine_hits >= 8 {
            lang.tr(
                "Dopamine tolerance high... the rush barely lasts now.",
                "Толерантность выросла... доза уже почти не вставляет.",
            )
            .to_string()
        } else {
            format!(
                "{} (+{:.0}%)",
                lang.tr("DOPAMINE HIT!", "ДОЗА ДОФАМИНА!"),
                boost
            )
        }
    }

    /// Advances dopamine decay and spark physics. Returns `true` when smooth animation frames are needed.
    pub fn tick_dopamine(&mut self, active: bool) -> bool {
        let now = Instant::now();
        let dt = now
            .duration_since(self.last_dopamine_tick)
            .as_secs_f32()
            .clamp(0.0, 0.25);
        self.last_dopamine_tick = now;

        if !active {
            self.sparks.clear();
            return false;
        }

        let decay_per_sec = 6.0 + (self.dopamine_hits.min(14) as f32) * 0.65;
        let prev = self.dopamine_level;
        self.dopamine_level = (self.dopamine_level - decay_per_sec * dt).max(0.0);

        for sp in &mut self.sparks {
            sp.x += sp.vx * dt;
            sp.y += sp.vy * dt;
            sp.vy += 320.0 * dt;
            sp.life -= dt;
        }
        self.sparks.retain(|s| s.life > 0.0);

        !self.sparks.is_empty() || (prev > 0.05 && self.dopamine_level != prev)
    }

    pub fn is_dopamine_animating(&self, active: bool) -> bool {
        active && (!self.sparks.is_empty() || self.dopamine_level > 0.05)
    }

    pub fn dopamine_mood_text(&self, lang: Lang) -> &'static str {
        let lvl = self.dopamine_level;
        if lvl >= 75.0 {
            lang.tr(
                "PURE DOPAMINE RUSH!! (enjoy the next 3 seconds)",
                "ЧИСТЫЙ ДОФАМИН!! (хватит примерно на 3 секунды)",
            )
        } else if lvl >= 40.0 {
            lang.tr(
                "Dopamine draining fast... need another click...",
                "Дофамин стремительно утекает... нужен ещё клик...",
            )
        } else if lvl >= 15.0 {
            lang.tr(
                "Colors are fading. Even 165 Hz feels empty inside.",
                "Краски тускнеют. Даже 165 Гц больше не радуют.",
            )
        } else {
            lang.tr(
                "DOPAMINE PIT. Staring at CPU graphs in a gray void.",
                "ДОФАМИНОВАЯ ЯМА. Смотришь на графики CPU в серой пустоте.",
            )
        }
    }
}

/// Fast single-pass BGRA framebuffer shader for Dopamine Pit:
/// drains saturation + adds moody vignette as dopamine approaches 0%,
/// or briefly boosts saturation >100% during a fresh Dopamine Hit!
pub fn apply_dopamine_postprocess(buf_bgra: &mut [u8], width: u32, height: u32, dopamine_level: f32) {
    let lvl = dopamine_level.clamp(0.0, 100.0);
    // Saturation fixed-point (256 = 1.0x): 0% -> 0.05x gray, 80% -> 1.0x, 100% -> 1.38x neon rush
    let sat_fp: i32 = if lvl <= 80.0 {
        (12.0 + (lvl / 80.0) * 244.0) as i32
    } else {
        (256.0 + ((lvl - 80.0) / 20.0) * 98.0) as i32
    };
    // Global brightness (256 = 1.0x): 0% -> 0.78x gloomy, 100% -> 1.04x bright
    let bright_fp: i32 = (200.0 + (lvl / 100.0) * 66.0) as i32;
    // Edge vignette intensity (stronger the deeper you are in the pit)
    let vig_strength: i32 = (((100.0 - lvl) / 100.0) * 92.0) as i32;

    let w = width as usize;
    let h = height as usize;
    if w == 0 || h == 0 || buf_bgra.len() < w * h * 4 {
        return;
    }
    let half_w = (w as i32 / 2).max(1);
    let half_h = (h as i32 / 2).max(1);

    for y in 0..h {
        let dy = ((y as i32 - half_h) * 256) / half_h;
        let dy2 = (dy * dy) >> 8;
        let row = &mut buf_bgra[y * w * 4..(y + 1) * w * 4];
        for (x, px) in row.chunks_exact_mut(4).enumerate() {
            let b = px[0] as i32;
            let g = px[1] as i32;
            let r = px[2] as i32;

            let luma = (77 * r + 150 * g + 29 * b) >> 8;
            let mut nr = luma + (((r - luma) * sat_fp) >> 8);
            let mut ng = luma + (((g - luma) * sat_fp) >> 8);
            let mut nb = luma + (((b - luma) * sat_fp) >> 8);

            let shade = if vig_strength > 2 {
                let dx = ((x as i32 - half_w) * 256) / half_w;
                let dist2 = (((dx * dx) >> 8) + dy2).min(512);
                let vig = (dist2 * vig_strength) >> 9;
                (bright_fp - vig).max(72)
            } else {
                bright_fp
            };

            nr = (nr * shade) >> 8;
            ng = (ng * shade) >> 8;
            nb = (nb * shade) >> 8;

            px[0] = nb.clamp(0, 255) as u8;
            px[1] = ng.clamp(0, 255) as u8;
            px[2] = nr.clamp(0, 255) as u8;
        }
    }
}

/// Renders the vibrant floating Dopamine Pit bar + neon burst sparks AFTER desaturation,
/// so the glowing "Claim Dopamine Hit" button stands out vividly against the gray pit!
pub fn render_dopamine_overlay(c: &mut UiCanvas<'_>, state: &AppUiState, lang: Lang) {
    let fun = &state.fun;
    let w = c.width();
    let h = c.height();

    // Neon burst particles
    for sp in &fun.sparks {
        let alpha = ((sp.life / sp.max_life).clamp(0.0, 1.0) * 255.0) as u8;
        c.draw_circle(sp.x, sp.y, sp.radius, sp.color.with_alpha(alpha));
    }

    if state.mini_hud {
        return;
    }

    let bar_w = (w - SIDEBAR_W - 44.0).clamp(420.0, 660.0);
    let bar_h = 42.0;
    let bar_x = SIDEBAR_W + ((w - SIDEBAR_W) - bar_w) * 0.5;
    let bar_y = h - bar_h - 8.0;
    let rect = UiRect::new(bar_x, bar_y, bar_w, bar_h);

    let in_pit = fun.dopamine_level < 15.0;
    let neon = if in_pit {
        Rgba::rgb(0xFF, 0x2E, 0x97)
    } else if fun.dopamine_level >= 70.0 {
        Rgba::rgb(0x00, 0xF5, 0xD4)
    } else {
        Rgba::rgb(0x38, 0xBD, 0xF8)
    };

    c.fill_rounded_rect(rect, 10.0, Rgba(12, 16, 24, 238));
    c.stroke_rounded_rect(rect, 10.0, neon.with_alpha(205), 1.5);

    let meter_lbl = format!(
        "{}: {:.0}%  ·  {}: {}",
        lang.tr("Dopamine", "Дофамин"),
        fun.dopamine_level,
        lang.tr("Hits", "Доз"),
        fun.dopamine_hits,
    );
    c.draw_text(&meter_lbl, rect.x + 14.0, rect.y + 6.0, 11.5, true, neon);
    c.draw_text_clipped(
        fun.dopamine_mood_text(lang),
        (rect.x + 14.0, rect.y + 22.0),
        10.5,
        false,
        Rgba::rgb(0xCB, 0xD5, 0xE1),
        rect.w - 200.0,
    );

    // Compact live bar
    let prog_r = UiRect::new(rect.x + 196.0, rect.y + 10.0, (rect.w - 390.0).max(60.0), 6.0);
    c.draw_progress_bar(prog_r, fun.dopamine_level, neon);

    // Glowing "Claim Dopamine Hit" button
    let btn = UiRect::new(rect.x + rect.w - 178.0, rect.y + 7.0, 166.0, 28.0);
    let hov = c.hovered(btn);
    c.fill_rounded_rect(btn, 8.0, if hov { neon } else { neon.with_alpha(220) });
    let btn_txt = lang.tr("+ DOPAMINE HIT", "+ ДОЗА ДОФАМИНА");
    let tw = c.measure(btn_txt, 11.5, true);
    c.draw_text(
        btn_txt,
        btn.x + (btn.w - tw) * 0.5,
        btn.y + 7.0,
        11.5,
        true,
        Rgba::rgb(0x06, 0x0B, 0x12),
    );
    c.register_hit(btn, Action::ClaimDopamineHit);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dementia_preserves_safety_and_settings_page() {
        let mut cfg = AppConfig {
            lang: Lang::Ru,
            theme: "nordic_slate".into(),
            dementia_mode: true,
            dopamine_pit: true,
            safe_mode: true,
            ..Default::default()
        };
        let mut fun = FunModesState::default();
        fun.on_dementia_toggled(&mut cfg);
        let mut page = Page::Settings;
        let mut search = String::from("firefox");

        for _ in 0..24 {
            fun.next_dementia = Instant::now() - Duration::from_secs(1);
            let res = fun.tick_dementia(&mut cfg, &mut page, &mut search);
            assert!(res.is_some());
            assert!(cfg.safe_mode, "dementia must never unlock safe_mode");
            assert!(cfg.dementia_mode, "dementia must not disable itself");
            assert!(cfg.dopamine_pit, "dementia must not reset dopamine_pit");
            assert_eq!(page, Page::Settings, "dementia must never yank user off Settings");
        }

        // Turning Dementia OFF restores user's original settings cleanly
        cfg.dementia_mode = false;
        fun.on_dementia_toggled(&mut cfg);
        assert_eq!(cfg.lang, Lang::Ru);
        assert_eq!(cfg.theme, "nordic_slate");
    }

    #[test]
    fn dopamine_hit_and_postprocess_work() {
        let mut fun = FunModesState {
            dopamine_level: 0.0,
            ..Default::default()
        };
        let msg = fun.claim_dopamine_hit(100.0, 100.0, Lang::Ru);
        assert!(!msg.is_empty());
        assert!(fun.dopamine_level > 40.0);
        assert!(!fun.sparks.is_empty());

        // Verify postprocess drains bright red pixel near gray at 0% dopamine
        let mut px = [0u8, 0u8, 240u8, 255u8]; // BGRA pure red
        apply_dopamine_postprocess(&mut px, 1, 1, 0.0);
        let spread = px[2].abs_diff(px[0]);
        assert!(spread < 25, "expected near-monochrome at 0% dopamine, got {:?}", px);
    }
}
