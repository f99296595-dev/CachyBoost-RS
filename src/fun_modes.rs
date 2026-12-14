//! Optional toggleable Chaos / Fun Modes (100% safe, strictly visual/in-app settings):
//! - **Dementia Mode (`dementia_mode`)**: periodically "forgets" visual settings, resets/shuffles
//!   themes/surfaces/units/language, and wanders tabs (never touches OS state or `safe_mode`).
//! - **Dopamine Pit (`dopamine_pit`)**: drains screen saturation & brightness into bleak monochrome
//!   gloom as dopamine decays to 0%, with a glowing "Dopamine Hit" button, a timing challenge, and
//!   neon burst particles.

use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::config::{
    AppConfig, ChartWindow, CornerStyle, Lang, SurfaceStyle, TempUnit, POLL_PRESETS,
};
use crate::gui::actions::Action;
use crate::gui::canvas::{UiCanvas, UiRect};
use crate::gui::chrome::{sidebar_nav_bottom, SIDEBAR_W};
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
struct VisualPreferences {
    lang: Lang,
    theme: String,
    surface_style: SurfaceStyle,
    corner_style: CornerStyle,
    temp_unit: TempUnit,
    compact_density: bool,
    chart_window: ChartWindow,
    poll_ms: u64,
}

impl VisualPreferences {
    fn capture(cfg: &AppConfig) -> Self {
        Self {
            lang: cfg.lang,
            theme: cfg.theme.clone(),
            surface_style: cfg.surface_style,
            corner_style: cfg.corner_style,
            temp_unit: cfg.temp_unit,
            compact_density: cfg.compact_density,
            chart_window: cfg.chart_window,
            poll_ms: cfg.poll_ms,
        }
    }

    fn restore(self, cfg: &mut AppConfig) {
        cfg.lang = self.lang;
        cfg.theme = self.theme;
        cfg.surface_style = self.surface_style;
        cfg.corner_style = self.corner_style;
        cfg.temp_unit = self.temp_unit;
        cfg.compact_density = self.compact_density;
        cfg.chart_window = self.chart_window;
        cfg.poll_ms = self.poll_ms;
    }
}

#[derive(Clone, Debug)]
struct SurpriseBackup {
    visual: VisualPreferences,
    group_processes: bool,
    dopamine_pit: bool,
    dementia_baseline: Option<VisualPreferences>,
}

const TARGET_LOW: f32 = 35.0;
const TARGET_HIGH: f32 = 55.0;
const COOLDOWN: Duration = Duration::from_millis(650);
pub const PIT_HEIGHT: f32 = 100.0;

#[derive(Clone, Debug)]
pub struct FunModesState {
    rng: u64,
    next_dementia: Instant,
    dementia_baseline: Option<VisualPreferences>,
    pub dementia_events: u32,
    pub dementia_confused_subtitle: Option<&'static str>,
    pub dopamine_level: f32,
    surprise_backup: Option<SurpriseBackup>,
    streak: u32,
    best_streak: u32,
    last_hit: Option<Instant>,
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
            dopamine_level: 72.0,
            surprise_backup: None,
            streak: 0,
            best_streak: 0,
            last_hit: None,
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

    pub fn from_config(cfg: &AppConfig) -> Self {
        Self {
            dementia_baseline: cfg.dementia_mode.then(|| VisualPreferences::capture(cfg)),
            ..Self::default()
        }
    }

    pub fn on_dementia_toggled(&mut self, cfg: &mut AppConfig) {
        self.next_dementia = Instant::now() + Duration::from_secs(5);
        self.dementia_confused_subtitle = None;
        if cfg.dementia_mode {
            self.dementia_baseline = Some(VisualPreferences::capture(cfg));
        } else if let Some(base) = self.dementia_baseline.take() {
            base.restore(cfg);
        }
    }

    /// Return a config snapshot safe to persist to disk: while Dementia Mode is active,
    /// temporary amnesia glitches are NOT written over the user's real visual preferences.
    pub fn config_for_save(&self, cfg: &AppConfig) -> AppConfig {
        let mut out = cfg.clone();
        if out.dementia_mode {
            if let Some(base) = &self.dementia_baseline {
                base.clone().restore(&mut out);
            }
        }
        out
    }

    /// Keep the Dementia baseline in sync when the user explicitly changes a visual setting.
    pub fn note_user_theme(&mut self, theme: &str) {
        if let Some(b) = &mut self.dementia_baseline {
            b.theme = theme.to_string();
        }
    }

    pub fn note_user_surface(&mut self, surface: SurfaceStyle) {
        if let Some(b) = &mut self.dementia_baseline {
            b.surface_style = surface;
        }
    }

    pub fn note_user_corner(&mut self, corner: CornerStyle) {
        if let Some(b) = &mut self.dementia_baseline {
            b.corner_style = corner;
        }
    }

    pub fn note_user_density(&mut self, compact: bool) {
        if let Some(b) = &mut self.dementia_baseline {
            b.compact_density = compact;
        }
    }

    pub fn note_user_lang(&mut self, lang: Lang) {
        if let Some(b) = &mut self.dementia_baseline {
            b.lang = lang;
        }
    }

    pub fn note_user_temp_unit(&mut self, unit: TempUnit) {
        if let Some(b) = &mut self.dementia_baseline {
            b.temp_unit = unit;
        }
    }

    pub fn note_user_poll_ms(&mut self, ms: u64) {
        if let Some(b) = &mut self.dementia_baseline {
            b.poll_ms = ms;
        }
    }

    pub fn note_user_chart_window(&mut self, win: ChartWindow) {
        if let Some(b) = &mut self.dementia_baseline {
            b.chart_window = win;
        }
    }

    pub fn can_undo_surprise(&self) -> bool {
        self.surprise_backup.is_some()
    }

    // Only the listed app preferences participate. Never copy security or OS state.
    pub fn surprise(&mut self, cfg: &mut AppConfig) {
        self.surprise_backup.get_or_insert_with(|| SurpriseBackup {
            visual: VisualPreferences::capture(cfg),
            group_processes: cfg.group_processes,
            dopamine_pit: cfg.dopamine_pit,
            dementia_baseline: self.dementia_baseline.clone(),
        });
        let old = THEMES.iter().position(|t| t.id == cfg.theme).unwrap_or(0);
        let next = (old + 1 + self.next_usize(THEMES.len() - 1)) % THEMES.len();
        cfg.theme = THEMES[next].id.into();
        cfg.surface_style = SurfaceStyle::ALL[self.next_usize(SurfaceStyle::ALL.len())];
        cfg.corner_style = [CornerStyle::Rounded, CornerStyle::Sharp][self.next_usize(2)];
        cfg.lang = [Lang::Ru, Lang::En][self.next_usize(2)];
        cfg.temp_unit = [TempUnit::Celsius, TempUnit::Fahrenheit][self.next_usize(2)];
        cfg.compact_density = self.next_usize(2) == 1;
        cfg.group_processes = self.next_usize(2) == 1;
        cfg.chart_window = ChartWindow::ALL[self.next_usize(ChartWindow::ALL.len())];
        cfg.poll_ms = POLL_PRESETS[self.next_usize(POLL_PRESETS.len())];
        cfg.dementia_mode = self.next_usize(2) == 1;
        cfg.dopamine_pit = self.next_usize(2) == 1;
        self.dementia_baseline = None;
        self.on_dementia_toggled(cfg);
        self.on_dopamine_toggled(cfg.dopamine_pit);
    }

    pub fn undo_surprise(&mut self, cfg: &mut AppConfig) {
        let Some(old) = self.surprise_backup.take() else {
            return;
        };
        old.visual.restore(cfg);
        cfg.group_processes = old.group_processes;
        cfg.dopamine_pit = old.dopamine_pit;
        cfg.dementia_mode = old.dementia_baseline.is_some();
        self.dementia_baseline = old.dementia_baseline;
        self.dementia_confused_subtitle = None;
        self.next_dementia = Instant::now() + Duration::from_secs(5);
        self.on_dopamine_toggled(cfg.dopamine_pit);
    }

    pub fn on_dopamine_toggled(&mut self, enabled: bool) {
        self.last_dopamine_tick = Instant::now();
        self.last_hit = None;
        self.streak = 0;
        self.sparks.clear();
        if enabled {
            self.dopamine_level = 72.0;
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
                let polls = POLL_PRESETS;
                cfg.poll_ms = polls[self.next_usize(polls.len())];
                cfg.tr(
                    "Dementia: reset chart window & refresh rate. Or was it always like this?",
                    "Деменция: сбросил графики и интервал... или так и было?",
                )
                .to_string()
            }
            _ => {
                VisualPreferences::capture(&AppConfig::default()).restore(cfg);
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

    fn in_target(&self) -> bool {
        (TARGET_LOW..=TARGET_HIGH).contains(&self.dopamine_level)
    }

    fn cooling_down(&self, now: Instant) -> bool {
        self.last_hit
            .is_some_and(|t| now.duration_since(t) < COOLDOWN)
    }

    pub fn claim_dopamine_hit(&mut self, origin_x: f32, origin_y: f32) {
        self.hit_at(Instant::now(), origin_x, origin_y);
    }

    fn hit_at(&mut self, now: Instant, origin_x: f32, origin_y: f32) {
        if self.cooling_down(now) {
            return;
        }
        self.advance(now);
        let perfect = self.in_target();
        let boost = if perfect {
            self.streak = self.streak.saturating_add(1);
            self.best_streak = self.best_streak.max(self.streak);
            36.0 + self.streak.min(4) as f32 * 2.0
        } else {
            self.streak = 0;
            22.0
        };
        self.dopamine_level = (self.dopamine_level + boost).min(100.0);
        self.last_hit = Some(now);

        const NEON: [Rgba; 6] = [
            Rgba::rgb(0x00, 0xF5, 0xD4),
            Rgba::rgb(0xFF, 0x2E, 0x97),
            Rgba::rgb(0xFF, 0xD1, 0x66),
            Rgba::rgb(0x38, 0xBD, 0xF8),
            Rgba::rgb(0xA8, 0x55, 0xF7),
            Rgba::rgb(0x4A, 0xDE, 0x80),
        ];

        let count = if perfect { 32 } else { 10 };
        for i in 0..count {
            let angle = (i as f32 / count as f32) * std::f32::consts::TAU + self.next_f32() * 0.4;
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
                max_life: life,
            });
        }
        if self.sparks.len() > 80 {
            let drop_n = self.sparks.len() - 80;
            self.sparks.drain(0..drop_n);
        }
    }

    pub fn tick_dopamine(&mut self, active: bool) -> bool {
        active && self.advance(Instant::now())
    }

    fn advance(&mut self, now: Instant) -> bool {
        // Use real elapsed time even across slow telemetry ticks and minimized windows.
        let dt = now.duration_since(self.last_dopamine_tick).as_secs_f32();
        self.last_dopamine_tick = now;
        let prev = self.dopamine_level;
        let decay = 7.0 + self.streak.min(6) as f32 * 0.6;
        self.dopamine_level = (prev - decay * dt).max(0.0);
        if self.dopamine_level < TARGET_LOW {
            self.streak = 0;
        }
        let had_sparks = !self.sparks.is_empty();
        self.sparks.retain_mut(|sp| {
            sp.life -= dt;
            if sp.life <= 0.0 {
                return false;
            }
            sp.x += sp.vx * dt;
            sp.y += sp.vy * dt + 160.0 * dt * dt;
            sp.vy += 320.0 * dt;
            true
        });
        had_sparks || self.dopamine_level != prev
    }

    pub fn is_dopamine_animating(&self, active: bool) -> bool {
        active && (!self.sparks.is_empty() || self.dopamine_level > 0.0)
    }
}

/// Fast single-pass BGRA framebuffer shader for Dopamine Pit:
/// drains saturation + adds moody vignette as dopamine approaches 0%,
/// or briefly boosts saturation >100% during a fresh Dopamine Hit!
pub fn apply_dopamine_postprocess(
    buf_bgra: &mut [u8],
    width: u32,
    height: u32,
    dopamine_level: f32,
) {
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

/// Keep the timing challenge in its own sidebar slot, above the safety indicator.
pub fn render_dopamine_overlay(c: &mut UiCanvas<'_>, state: &AppUiState, lang: Lang) {
    if state.mini_hud || state.palette_open {
        return;
    }
    let fun = &state.fun;
    let nav_bottom = sidebar_nav_bottom(c.height(), true);
    let max_pit_h = (c.height() - 90.0 - nav_bottom - 6.0).clamp(78.0, PIT_HEIGHT);
    let compact_pit = max_pit_h < 94.0;
    let r = UiRect::new(
        12.0,
        c.height() - 90.0 - max_pit_h,
        SIDEBAR_W - 24.0,
        max_pit_h,
    );
    let green = Rgba::rgb(0x39, 0xEF, 0xB0);
    let neon = if fun.in_target() {
        green
    } else if fun.dopamine_level < TARGET_LOW {
        Rgba::rgb(0xFF, 0x70, 0xA7)
    } else {
        Rgba::rgb(0x65, 0xCE, 0xFF)
    };
    let white = Rgba::rgb(0xEE, 0xF5, 0xFF);
    c.fill_rounded_rect(r, 9.0, Rgba::rgb(12, 16, 24));
    c.stroke_rounded_rect(r, 9.0, neon.with_alpha(170), 1.0);
    let label = format!(
        "{}  {:.0}%",
        lang.tr("Dopamine", "Дофамин"),
        fun.dopamine_level
    );
    let top_y = if compact_pit { 6.0 } else { 8.0 };
    c.draw_text(&label, r.x + 10.0, r.y + top_y, 11.5, true, neon);
    c.draw_text("Ctrl+D", r.x + 139.0, r.y + top_y + 1.0, 10.5, true, white);
    let track_y = if compact_pit { 24.0 } else { 28.0 };
    let track = UiRect::new(r.x + 10.0, r.y + track_y, r.w - 20.0, 7.0);
    c.fill_rounded_rect(track, 3.5, Rgba::rgb(56, 65, 84));
    let x = |v: f32| track.x + track.w * v / 100.0;
    c.fill_rect(
        UiRect::new(
            x(TARGET_LOW),
            track.y,
            x(TARGET_HIGH) - x(TARGET_LOW),
            track.h,
        ),
        green,
    );
    let marker = x(fun.dopamine_level);
    c.draw_circle(marker, track.y + 3.5, 5.5, Rgba::rgb(12, 16, 24));
    c.draw_circle(marker, track.y + 3.5, 3.8, white);
    let score = format!(
        "{} {}   ·   {} {}",
        lang.tr("Streak", "Серия"),
        fun.streak,
        lang.tr("Best", "Рекорд"),
        fun.best_streak
    );
    let score_y = if compact_pit { 37.0 } else { 44.0 };
    c.draw_text_clipped(&score, (r.x + 10.0, r.y + score_y), 11.0, true, white, track.w);
    let btn_h = if compact_pit { 24.0 } else { 28.0 };
    let btn = UiRect::new(track.x, r.y + r.h - btn_h - 7.0, track.w, btn_h);
    let label = if fun.cooling_down(Instant::now()) {
        lang.tr("Recharging…", "Зарядка…")
    } else if fun.in_target() {
        lang.tr("Hit now!", "Жми сейчас!")
    } else if fun.dopamine_level < TARGET_LOW {
        lang.tr("Boost +22", "Поднять +22")
    } else {
        lang.tr("Wait for green", "Дождись зелёного")
    };
    c.fill_rounded_rect(
        btn,
        6.0,
        if c.hovered(btn) {
            neon
        } else {
            neon.with_alpha(215)
        },
    );
    let text_w = c.measure(label, 11.5, true);
    c.draw_text(
        label,
        btn.x + (btn.w - text_w) * 0.5,
        btn.y + (btn.h - 12.0) * 0.5,
        11.5,
        true,
        Rgba::rgb(6, 11, 18),
    );
    c.register_hit(btn, Action::ClaimDopamineHit);
    for sp in &fun.sparks {
        let alpha = ((sp.life / sp.max_life).clamp(0.0, 1.0) * 255.0) as u8;
        c.draw_circle(sp.x, sp.y, sp.radius, sp.color.with_alpha(alpha));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timed_hits_reward_accuracy_and_ignore_repeat_input() {
        let mut fun = FunModesState::default();
        let start = fun.last_dopamine_tick;
        let hit = start + Duration::from_secs(4);
        fun.hit_at(hit, 0.0, 0.0);
        assert_eq!(fun.streak, 1);
        assert_eq!(fun.dopamine_level, 82.0);
        fun.hit_at(hit + Duration::from_millis(100), 0.0, 0.0);
        assert_eq!(fun.streak, 1);
        assert_eq!(fun.sparks.len(), 32);
        fun.hit_at(hit + Duration::from_secs(5), 0.0, 0.0);
        assert_eq!(fun.streak, 2);
        assert!(fun.dopamine_level <= 100.0);
        fun.advance(hit + Duration::from_secs(30));
        assert_eq!(fun.dopamine_level, 0.0);
        assert_eq!(fun.streak, 0);
        assert_eq!(fun.best_streak, 2);
        assert!(!fun.is_dopamine_animating(true));
        fun.on_dopamine_toggled(false);
        assert!(fun.last_hit.is_none());
    }

    #[test]
    fn repeated_surprises_restore_preferences_without_touching_safety() {
        let mut cfg = AppConfig {
            lang: Lang::Ru,
            safe_mode: true,
            alerts_enabled: false,
            group_processes: true,
            win_w: 1050,
            win_h: 690,
            dementia_mode: true,
            ..Default::default()
        };
        let mut fun = FunModesState::from_config(&cfg);
        fun.rng = 12345;
        cfg.lang = Lang::En; // an active amnesia episode
        let before = cfg.to_json();
        for _ in 0..50 {
            let old_theme = cfg.theme.clone();
            fun.surprise(&mut cfg);
            assert_ne!(old_theme, cfg.theme);
            assert!(fun.can_undo_surprise());
            assert!(POLL_PRESETS.contains(&cfg.poll_ms));
            assert!(cfg.safe_mode);
            assert!(!cfg.alerts_enabled);
            assert_eq!((cfg.win_w, cfg.win_h), (1050, 690));
        }
        fun.undo_surprise(&mut cfg);
        assert!(!fun.can_undo_surprise());
        assert_eq!(cfg.to_json(), before);
        cfg.dementia_mode = false;
        fun.on_dementia_toggled(&mut cfg);
        assert_eq!(cfg.lang, Lang::Ru);
    }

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
            assert_eq!(
                page,
                Page::Settings,
                "dementia must never yank user off Settings"
            );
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
        fun.claim_dopamine_hit(100.0, 100.0);
        assert_eq!(fun.dopamine_level, 22.0);
        assert!(!fun.sparks.is_empty());

        // Verify postprocess drains bright red pixel near gray at 0% dopamine
        let mut px = [0u8, 0u8, 240u8, 255u8]; // BGRA pure red
        apply_dopamine_postprocess(&mut px, 1, 1, 0.0);
        let spread = px[2].abs_diff(px[0]);
        assert!(
            spread < 25,
            "expected near-monochrome at 0% dopamine, got {:?}",
            px
        );
    }

    #[test]
    fn dementia_save_preserves_user_baseline_and_explicit_edits() {
        let mut cfg = AppConfig {
            lang: Lang::Ru,
            theme: "nordic_slate".into(),
            dementia_mode: true,
            ..Default::default()
        };
        let mut fun = FunModesState::from_config(&cfg);
        // Simulate Dementia scrambling language and theme temporarily
        cfg.lang = Lang::En;
        cfg.theme = "amber_carbon".into();

        // Saving while Dementia is active must keep the user's real baseline
        let saved = fun.config_for_save(&cfg);
        assert_eq!(saved.lang, Lang::Ru);
        assert_eq!(saved.theme, "nordic_slate");
        assert!(saved.dementia_mode);

        // Explicit manual theme change updates the saved baseline without leaking scrambled lang
        cfg.theme = "oled_black".into();
        fun.note_user_theme(&cfg.theme);
        let saved_after_edit = fun.config_for_save(&cfg);
        assert_eq!(saved_after_edit.theme, "oled_black");
        assert_eq!(saved_after_edit.lang, Lang::Ru);

        // Turning Dementia OFF restores user's baseline including the deliberate theme pick
        cfg.dementia_mode = false;
        fun.on_dementia_toggled(&mut cfg);
        assert_eq!(cfg.lang, Lang::Ru);
        assert_eq!(cfg.theme, "oled_black");
    }
}
