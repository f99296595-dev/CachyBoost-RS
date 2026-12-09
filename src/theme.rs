//! All 8 CachyBoost themes + Classic / Liquid Glass / Flat Minimal surface styles.

#[derive(Clone, Copy, Debug)]
pub struct Rgba(pub u8, pub u8, pub u8, pub u8);

impl Rgba {
    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self(r, g, b, 255)
    }
    pub const fn with_alpha(self, a: u8) -> Self {
        Self(self.0, self.1, self.2, a)
    }

    /// BGRA-swizzled color for zero-copy direct rendering into softbuffer XRGB8888 (`[B, G, R, A]`).
    pub fn skia_bgra(self) -> tiny_skia::Color {
        tiny_skia::Color::from_rgba8(self.2, self.1, self.0, self.3)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct ThemePalette {
    pub id: &'static str,
    pub label: &'static str,
    pub is_dark: bool,
    pub sidebar_dark: bool,
    pub bg_main: Rgba,
    pub bg_sidebar: Rgba,
    pub bg_card: Rgba,
    pub bg_elevated: Rgba,
    pub track_bg: Rgba,
    pub border: Rgba,
    pub accent_primary: Rgba,
    pub accent_secondary: Rgba,
    pub primary_fg: Rgba,
    pub text_primary: Rgba,
    pub text_secondary: Rgba,
    pub text_muted: Rgba,
    pub status_warn: Rgba,
    pub status_crit: Rgba,
}

pub const THEMES: &[ThemePalette] = &[
    ThemePalette {
        id: "red_white_lime",
        label: "Red-White-Lime",
        is_dark: false,
        sidebar_dark: false,
        bg_main: Rgba::rgb(0xF2, 0xF6, 0xF0),
        bg_sidebar: Rgba::rgb(0xFF, 0xFF, 0xFF),
        bg_card: Rgba::rgb(0xFF, 0xFF, 0xFF),
        bg_elevated: Rgba::rgb(0xEC, 0xF3, 0xE8),
        track_bg: Rgba::rgb(0xDC, 0xE6, 0xD5),
        border: Rgba::rgb(0xCB, 0xD8, 0xC3),
        accent_primary: Rgba::rgb(0xE1, 0x1D, 0x48),
        accent_secondary: Rgba::rgb(0x4D, 0x7C, 0x0F),
        primary_fg: Rgba::rgb(0xFF, 0xFF, 0xFF),
        text_primary: Rgba::rgb(0x0F, 0x17, 0x2A),
        text_secondary: Rgba::rgb(0x33, 0x41, 0x55),
        text_muted: Rgba::rgb(0x64, 0x74, 0x8B),
        status_warn: Rgba::rgb(0xB4, 0x53, 0x09),
        status_crit: Rgba::rgb(0xDC, 0x26, 0x26),
    },
    ThemePalette {
        id: "dark_red_lime",
        label: "Carbon Red-Lime",
        is_dark: true,
        sidebar_dark: true,
        bg_main: Rgba::rgb(0x0B, 0x0D, 0x10),
        bg_sidebar: Rgba::rgb(0x0F, 0x12, 0x17),
        bg_card: Rgba::rgb(0x14, 0x18, 0x1F),
        bg_elevated: Rgba::rgb(0x1B, 0x21, 0x2B),
        track_bg: Rgba::rgb(0x24, 0x2B, 0x37),
        border: Rgba::rgb(0x28, 0x30, 0x3E),
        accent_primary: Rgba::rgb(0xFF, 0x2E, 0x4D),
        accent_secondary: Rgba::rgb(0xA3, 0xE6, 0x35),
        primary_fg: Rgba::rgb(0xFF, 0xFF, 0xFF),
        text_primary: Rgba::rgb(0xFF, 0xFF, 0xFF),
        text_secondary: Rgba::rgb(0xA1, 0xA9, 0xB8),
        text_muted: Rgba::rgb(0x6B, 0x72, 0x80),
        status_warn: Rgba::rgb(0xF5, 0x9E, 0x0B),
        status_crit: Rgba::rgb(0xEF, 0x44, 0x44),
    },
    ThemePalette {
        id: "pure_white_lime",
        label: "Two-Tone Motorsport",
        is_dark: false,
        sidebar_dark: true,
        bg_main: Rgba::rgb(0xEA, 0xEE, 0xF4),
        bg_sidebar: Rgba::rgb(0x10, 0x13, 0x18),
        bg_card: Rgba::rgb(0xFF, 0xFF, 0xFF),
        bg_elevated: Rgba::rgb(0xF3, 0xF6, 0xFA),
        track_bg: Rgba::rgb(0xDC, 0xE4, 0xEE),
        border: Rgba::rgb(0xCB, 0xD5, 0xE1),
        accent_primary: Rgba::rgb(0xE1, 0x1D, 0x48),
        accent_secondary: Rgba::rgb(0x4D, 0x7C, 0x0F),
        primary_fg: Rgba::rgb(0xFF, 0xFF, 0xFF),
        text_primary: Rgba::rgb(0x0B, 0x11, 0x20),
        text_secondary: Rgba::rgb(0x33, 0x41, 0x55),
        text_muted: Rgba::rgb(0x64, 0x74, 0x8B),
        status_warn: Rgba::rgb(0xB4, 0x53, 0x09),
        status_crit: Rgba::rgb(0xDC, 0x26, 0x26),
    },
    ThemePalette {
        id: "oled_black",
        label: "OLED True Black",
        is_dark: true,
        sidebar_dark: true,
        bg_main: Rgba::rgb(0x00, 0x00, 0x00),
        bg_sidebar: Rgba::rgb(0x04, 0x05, 0x07),
        bg_card: Rgba::rgb(0x0A, 0x0C, 0x10),
        bg_elevated: Rgba::rgb(0x12, 0x15, 0x1C),
        track_bg: Rgba::rgb(0x1A, 0x1F, 0x28),
        border: Rgba::rgb(0x1E, 0x24, 0x2F),
        accent_primary: Rgba::rgb(0xFF, 0x2E, 0x4D),
        accent_secondary: Rgba::rgb(0xBE, 0xF2, 0x64),
        primary_fg: Rgba::rgb(0xFF, 0xFF, 0xFF),
        text_primary: Rgba::rgb(0xF8, 0xFA, 0xFC),
        text_secondary: Rgba::rgb(0x9C, 0xA3, 0xAF),
        text_muted: Rgba::rgb(0x64, 0x74, 0x8B),
        status_warn: Rgba::rgb(0xF5, 0x9E, 0x0B),
        status_crit: Rgba::rgb(0xEF, 0x44, 0x44),
    },
    ThemePalette {
        id: "cachyos_cyan",
        label: "CachyOS Cyan",
        is_dark: true,
        sidebar_dark: true,
        bg_main: Rgba::rgb(0x07, 0x11, 0x17),
        bg_sidebar: Rgba::rgb(0x0A, 0x16, 0x1F),
        bg_card: Rgba::rgb(0x0E, 0x1E, 0x29),
        bg_elevated: Rgba::rgb(0x15, 0x2A, 0x38),
        track_bg: Rgba::rgb(0x1B, 0x34, 0x44),
        border: Rgba::rgb(0x1F, 0x3C, 0x4E),
        accent_primary: Rgba::rgb(0x00, 0xC4, 0xA7),
        accent_secondary: Rgba::rgb(0x67, 0xE8, 0xF9),
        primary_fg: Rgba::rgb(0x04, 0x15, 0x12),
        text_primary: Rgba::rgb(0xF0, 0xFD, 0xFA),
        text_secondary: Rgba::rgb(0x94, 0xB8, 0xC8),
        text_muted: Rgba::rgb(0x64, 0x83, 0x94),
        status_warn: Rgba::rgb(0xF5, 0x9E, 0x0B),
        status_crit: Rgba::rgb(0xFB, 0x71, 0x85),
    },
    ThemePalette {
        id: "nordic_slate",
        label: "Nordic Slate",
        is_dark: true,
        sidebar_dark: true,
        bg_main: Rgba::rgb(0x15, 0x19, 0x22),
        bg_sidebar: Rgba::rgb(0x11, 0x15, 0x1D),
        bg_card: Rgba::rgb(0x1C, 0x22, 0x2E),
        bg_elevated: Rgba::rgb(0x24, 0x2C, 0x3B),
        track_bg: Rgba::rgb(0x2C, 0x35, 0x47),
        border: Rgba::rgb(0x32, 0x3D, 0x52),
        accent_primary: Rgba::rgb(0x3B, 0x82, 0xF6),
        accent_secondary: Rgba::rgb(0x7D, 0xD3, 0xFC),
        primary_fg: Rgba::rgb(0xFF, 0xFF, 0xFF),
        text_primary: Rgba::rgb(0xEC, 0xEF, 0xF4),
        text_secondary: Rgba::rgb(0xA8, 0xB5, 0xC9),
        text_muted: Rgba::rgb(0x73, 0x82, 0x9A),
        status_warn: Rgba::rgb(0xFB, 0xBF, 0x24),
        status_crit: Rgba::rgb(0xF8, 0x71, 0x71),
    },
    ThemePalette {
        id: "amber_carbon",
        label: "Amber Carbon",
        is_dark: true,
        sidebar_dark: true,
        bg_main: Rgba::rgb(0x10, 0x0E, 0x0C),
        bg_sidebar: Rgba::rgb(0x15, 0x12, 0x0F),
        bg_card: Rgba::rgb(0x1A, 0x17, 0x14),
        bg_elevated: Rgba::rgb(0x24, 0x20, 0x1B),
        track_bg: Rgba::rgb(0x2E, 0x29, 0x23),
        border: Rgba::rgb(0x36, 0x30, 0x29),
        accent_primary: Rgba::rgb(0xF5, 0x9E, 0x0B),
        accent_secondary: Rgba::rgb(0xFA, 0xCC, 0x15),
        primary_fg: Rgba::rgb(0x14, 0x0E, 0x05),
        text_primary: Rgba::rgb(0xFA, 0xF7, 0xF2),
        text_secondary: Rgba::rgb(0xB8, 0xAE, 0xA2),
        text_muted: Rgba::rgb(0x7E, 0x75, 0x6B),
        status_warn: Rgba::rgb(0xF5, 0x9E, 0x0B),
        status_crit: Rgba::rgb(0xEF, 0x44, 0x44),
    },
    ThemePalette {
        id: "monochrome_pro",
        label: "Monochrome Pro",
        is_dark: true,
        sidebar_dark: true,
        bg_main: Rgba::rgb(0x0C, 0x0D, 0x0F),
        bg_sidebar: Rgba::rgb(0x11, 0x12, 0x15),
        bg_card: Rgba::rgb(0x16, 0x18, 0x1C),
        bg_elevated: Rgba::rgb(0x1F, 0x22, 0x28),
        track_bg: Rgba::rgb(0x29, 0x2D, 0x35),
        border: Rgba::rgb(0x2D, 0x31, 0x39),
        accent_primary: Rgba::rgb(0xE5, 0xE7, 0xEB),
        accent_secondary: Rgba::rgb(0xD4, 0xD4, 0xD8),
        primary_fg: Rgba::rgb(0x09, 0x0B, 0x0E),
        text_primary: Rgba::rgb(0xF9, 0xFA, 0xFB),
        text_secondary: Rgba::rgb(0xA1, 0xA1, 0xAA),
        text_muted: Rgba::rgb(0x71, 0x71, 0x7A),
        status_warn: Rgba::rgb(0xFB, 0xBF, 0x24),
        status_crit: Rgba::rgb(0xF8, 0x71, 0x71),
    },
];

pub fn get_palette(id: &str) -> &'static ThemePalette {
    THEMES.iter().find(|p| p.id == id).unwrap_or(&THEMES[4])
}

pub fn next_palette(current_id: &str) -> &'static ThemePalette {
    let idx = THEMES.iter().position(|t| t.id == current_id).unwrap_or(0);
    &THEMES[(idx + 1) % THEMES.len()]
}
