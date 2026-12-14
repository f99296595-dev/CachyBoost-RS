//! Strongly-typed, zero-dependency JSON configuration for CachyBoost-RS.

use std::env;
use std::fs;
use std::path::PathBuf;

use crate::security::{config_base_dir, ensure_private_dir, is_safe_ident, write_private_file_atomic};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lang {
    En,
    Ru,
}

impl Lang {
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "ru" => Some(Self::Ru),
            "en" => Some(Self::En),
            _ => None,
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::En => "en",
            Self::Ru => "ru",
        }
    }

    pub const fn toggle(self) -> Self {
        match self {
            Self::En => Self::Ru,
            Self::Ru => Self::En,
        }
    }

    pub const fn tr<'a>(self, en: &'a str, ru: &'a str) -> &'a str {
        match self {
            Self::En => en,
            Self::Ru => ru,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SurfaceStyle {
    Classic,
    LiquidGlass,
    FlatMinimal,
}

impl SurfaceStyle {
    pub const ALL: [Self; 3] = [Self::Classic, Self::LiquidGlass, Self::FlatMinimal];

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "classic" => Some(Self::Classic),
            "liquid_glass" => Some(Self::LiquidGlass),
            "flat_minimal" => Some(Self::FlatMinimal),
            _ => None,
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Classic => "classic",
            Self::LiquidGlass => "liquid_glass",
            Self::FlatMinimal => "flat_minimal",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Classic => "Classic",
            Self::LiquidGlass => "Liquid Glass",
            Self::FlatMinimal => "Flat Minimal",
        }
    }

    pub const fn next(self) -> Self {
        match self {
            Self::Classic => Self::LiquidGlass,
            Self::LiquidGlass => Self::FlatMinimal,
            Self::FlatMinimal => Self::Classic,
        }
    }

    pub const fn is_glass(self) -> bool {
        matches!(self, Self::LiquidGlass)
    }

    pub const fn is_flat(self) -> bool {
        matches!(self, Self::FlatMinimal)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CornerStyle {
    Rounded,
    Sharp,
}

impl CornerStyle {
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "rounded" => Some(Self::Rounded),
            "sharp" => Some(Self::Sharp),
            _ => None,
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Rounded => "rounded",
            Self::Sharp => "sharp",
        }
    }

    pub const fn is_sharp(self) -> bool {
        matches!(self, Self::Sharp)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TempUnit {
    Celsius,
    Fahrenheit,
}

impl TempUnit {
    pub fn parse(s: &str) -> Option<Self> {
        if s.eq_ignore_ascii_case("F") {
            Some(Self::Fahrenheit)
        } else if s.eq_ignore_ascii_case("C") {
            Some(Self::Celsius)
        } else {
            None
        }
    }

    pub const fn as_char(self) -> char {
        match self {
            Self::Celsius => 'C',
            Self::Fahrenheit => 'F',
        }
    }

    pub const fn suffix(self) -> &'static str {
        match self {
            Self::Celsius => " °C",
            Self::Fahrenheit => " °F",
        }
    }

    pub fn convert(self, temp_c: f32) -> f32 {
        match self {
            Self::Celsius => temp_c,
            Self::Fahrenheit => temp_c * 9.0 / 5.0 + 32.0,
        }
    }

    pub fn format(self, temp_c: Option<f32>) -> String {
        match temp_c {
            None => "N/A".to_string(),
            Some(c) => format!("{:.1}{}", self.convert(c), self.suffix()),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChartWindow {
    /// 1 minute (60 samples at 1 Hz).
    Short = 60,
    /// 3 minutes (180 samples at 1 Hz).
    Medium = 180,
    /// 5 minutes (300 samples at 1 Hz).
    Long = 300,
}

impl ChartWindow {
    pub const ALL: [Self; 3] = [Self::Short, Self::Medium, Self::Long];

    pub const fn from_secs(secs: usize) -> Option<Self> {
        match secs {
            60 => Some(Self::Short),
            180 => Some(Self::Medium),
            300 => Some(Self::Long),
            _ => None,
        }
    }

    pub const fn seconds(self) -> usize {
        self as usize
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Short => "1m",
            Self::Medium => "3m",
            Self::Long => "5m",
        }
    }
}

pub const MIN_POLL_MS: u64 = 250;
pub const MAX_POLL_MS: u64 = 5000;
pub const POLL_PRESETS: [u64; 4] = [MIN_POLL_MS, 500, 1000, 2000];
pub const MIN_WIN_W: u32 = 940;
pub const MIN_WIN_H: u32 = 580;
pub const MAX_WIN_W: u32 = 2400;
pub const MAX_WIN_H: u32 = 1600;

pub fn poll_label(ms: u64, lang: Lang) -> String {
    if ms % 1000 == 0 {
        format!("{} {}", ms / 1000, lang.tr("s", "с"))
    } else {
        format!("{} {}", ms, lang.tr("ms", "мс"))
    }
}

#[derive(Clone, Debug)]
pub struct AppConfig {
    pub lang: Lang,
    pub theme: String,
    pub surface_style: SurfaceStyle,
    pub corner_style: CornerStyle,
    pub poll_ms: u64,
    pub temp_unit: TempUnit,
    /// Always resets to `true` on startup so mutating actions require explicit unlock.
    pub safe_mode: bool,
    pub group_processes: bool,
    pub compact_density: bool,
    pub chart_window: ChartWindow,
    pub alerts_enabled: bool,
    pub robux_auto: bool,
    pub dementia_mode: bool,
    pub dopamine_pit: bool,
    pub win_w: u32,
    pub win_h: u32,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            lang: detect_lang(),
            theme: "cachyos_cyan".to_string(),
            surface_style: SurfaceStyle::LiquidGlass,
            corner_style: CornerStyle::Rounded,
            poll_ms: 1000,
            temp_unit: TempUnit::Celsius,
            safe_mode: true,
            group_processes: false,
            compact_density: false,
            chart_window: ChartWindow::Short,
            alerts_enabled: true,
            robux_auto: true,
            dementia_mode: false,
            dopamine_pit: false,
            win_w: 1280,
            win_h: 800,
        }
    }
}

fn detect_lang() -> Lang {
    for key in ["LC_ALL", "LC_MESSAGES", "LANG", "LANGUAGE"] {
        if let Ok(val) = env::var(key) {
            let low = val.to_lowercase();
            if low.starts_with("ru") {
                return Lang::Ru;
            }
            if low.starts_with("en") {
                return Lang::En;
            }
        }
    }
    #[cfg(windows)]
    {
        // Primary language ID 0x19 = LANG_RUSSIAN (Win32 MAKELANGID).
        let lang_id = unsafe { windows_sys::Win32::Globalization::GetUserDefaultUILanguage() };
        if (lang_id & 0x03FF) == 0x0019 {
            return Lang::Ru;
        }
    }
    Lang::En
}

pub fn config_path() -> PathBuf {
    config_base_dir().join("cachyboost-rs").join("settings.json")
}

impl AppConfig {
    pub fn poll_interval(&self) -> std::time::Duration {
        std::time::Duration::from_millis(self.poll_ms.clamp(MIN_POLL_MS, MAX_POLL_MS))
    }

    pub const fn tr<'a>(&self, en: &'a str, ru: &'a str) -> &'a str {
        self.lang.tr(en, ru)
    }

    pub fn load() -> Self {
        let Ok(txt) = fs::read_to_string(config_path()) else {
            return Self::default();
        };
        Self::from_json(&txt)
    }

    pub fn from_json(txt: &str) -> Self {
        let mut cfg = Self::default();
        if let Some(v) = extract_str(txt, "lang").and_then(|s| Lang::parse(&s)) {
            cfg.lang = v;
        }
        if let Some(v) = extract_str(txt, "theme") {
            if is_safe_ident(&v) {
                cfg.theme = v;
            }
        }
        if let Some(v) = extract_str(txt, "surface_style").and_then(|s| SurfaceStyle::parse(&s)) {
            cfg.surface_style = v;
        }
        if let Some(v) = extract_str(txt, "corner_style").and_then(|s| CornerStyle::parse(&s)) {
            cfg.corner_style = v;
        }
        if let Some(v) = extract_u64(txt, "poll_ms") {
            cfg.poll_ms = v.clamp(MIN_POLL_MS, MAX_POLL_MS);
        }
        if let Some(v) = extract_str(txt, "temp_unit").and_then(|s| TempUnit::parse(&s)) {
            cfg.temp_unit = v;
        }
        if let Some(v) = extract_bool(txt, "group_processes") {
            cfg.group_processes = v;
        }
        if let Some(v) = extract_bool(txt, "compact_density") {
            cfg.compact_density = v;
        }
        if let Some(v) = extract_u64(txt, "chart_window")
            .and_then(|n| ChartWindow::from_secs(n as usize))
        {
            cfg.chart_window = v;
        }
        if let Some(v) = extract_bool(txt, "alerts_enabled") {
            cfg.alerts_enabled = v;
        }
        if let Some(v) = extract_bool(txt, "robux_auto") {
            cfg.robux_auto = v;
        }
        if let Some(v) = extract_bool(txt, "dementia_mode") {
            cfg.dementia_mode = v;
        }
        if let Some(v) = extract_bool(txt, "dopamine_pit") {
            cfg.dopamine_pit = v;
        }
        if let Some(v) = extract_u64(txt, "win_w") {
            cfg.win_w = (v as u32).clamp(MIN_WIN_W, MAX_WIN_W);
        }
        if let Some(v) = extract_u64(txt, "win_h") {
            cfg.win_h = (v as u32).clamp(MIN_WIN_H, MAX_WIN_H);
        }
        // Security invariant: always launch in read-only monitoring mode.
        cfg.safe_mode = true;
        cfg
    }

    pub fn to_json(&self) -> String {
        let theme = if is_safe_ident(&self.theme) {
            self.theme.as_str()
        } else {
            "cachyos_cyan"
        };
        format!(
            "{{\n  \
               \"lang\": \"{lang}\",\n  \
               \"theme\": \"{theme}\",\n  \
               \"surface_style\": \"{surface}\",\n  \
               \"corner_style\": \"{corner}\",\n  \
               \"poll_ms\": {poll},\n  \
               \"temp_unit\": \"{unit}\",\n  \
               \"group_processes\": {group},\n  \
               \"compact_density\": {compact},\n  \
               \"chart_window\": {win},\n  \
               \"alerts_enabled\": {alerts},\n  \
               \"robux_auto\": {auto},\n  \
               \"dementia_mode\": {dementia},\n  \
               \"dopamine_pit\": {dopamine},\n  \
               \"win_w\": {w},\n  \
               \"win_h\": {h}\n\
             }}\n",
            lang = self.lang.as_str(),
            theme = theme,
            surface = self.surface_style.as_str(),
            corner = self.corner_style.as_str(),
            poll = self.poll_ms.clamp(MIN_POLL_MS, MAX_POLL_MS),
            unit = self.temp_unit.as_char(),
            group = self.group_processes,
            compact = self.compact_density,
            win = self.chart_window.seconds(),
            alerts = self.alerts_enabled,
            auto = self.robux_auto,
            dementia = self.dementia_mode,
            dopamine = self.dopamine_pit,
            w = self.win_w.clamp(MIN_WIN_W, MAX_WIN_W),
            h = self.win_h.clamp(MIN_WIN_H, MAX_WIN_H),
        )
    }

    pub fn save(&self) {
        let path = config_path();
        if let Some(parent) = path.parent() {
            if ensure_private_dir(parent).is_err() {
                return;
            }
        }
        let _ = write_private_file_atomic(&path, self.to_json().as_bytes());
    }
}

fn find_json_value<'a>(json: &'a str, key: &str) -> Option<&'a str> {
    let needle = format!("\"{}\"", key);
    let idx = json.find(&needle)?;
    Some(json[idx + needle.len()..].trim_start().strip_prefix(':')?.trim_start())
}

fn extract_str(json: &str, key: &str) -> Option<String> {
    let after = find_json_value(json, key)?.strip_prefix('"')?;
    let end = after.find('"')?;
    Some(after[..end].to_string())
}

fn extract_u64(json: &str, key: &str) -> Option<u64> {
    let after = find_json_value(json, key)?;
    let num: String = after.chars().take_while(|c| c.is_ascii_digit()).collect();
    num.parse().ok()
}

fn extract_bool(json: &str, key: &str) -> Option<bool> {
    let after = find_json_value(json, key)?;
    if after.starts_with("true") {
        Some(true)
    } else if after.starts_with("false") {
        Some(false)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_json_roundtrip_and_safe_mode_invariant() {
        let cfg = AppConfig {
            lang: Lang::Ru,
            theme: "nordic_slate".into(),
            surface_style: SurfaceStyle::FlatMinimal,
            corner_style: CornerStyle::Sharp,
            poll_ms: 500,
            temp_unit: TempUnit::Fahrenheit,
            chart_window: ChartWindow::Medium,
            compact_density: true,
            safe_mode: false,
            robux_auto: false,
            ..Default::default()
        };

        let parsed = AppConfig::from_json(&cfg.to_json());
        assert_eq!(parsed.lang, Lang::Ru);
        assert_eq!(parsed.theme, "nordic_slate");
        assert_eq!(parsed.surface_style, SurfaceStyle::FlatMinimal);
        assert_eq!(parsed.corner_style, CornerStyle::Sharp);
        assert_eq!(parsed.poll_ms, 500);
        assert_eq!(parsed.temp_unit, TempUnit::Fahrenheit);
        assert_eq!(parsed.chart_window, ChartWindow::Medium);
        assert!(parsed.compact_density);
        assert!(!parsed.robux_auto);
        assert!(parsed.safe_mode, "safe_mode must always reset to true on load");
    }

    #[test]
    fn temp_unit_conversion() {
        assert_eq!(TempUnit::Celsius.format(Some(40.0)), "40.0 °C");
        assert_eq!(TempUnit::Fahrenheit.format(Some(100.0)), "212.0 °F");
        assert_eq!(TempUnit::Fahrenheit.format(None), "N/A");
    }
}
