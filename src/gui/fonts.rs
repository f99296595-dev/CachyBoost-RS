//! Cross-platform system TrueType font loader & Retina glyph cache.
//! - Linux: OpenSans / Liberation / Noto / DejaVu + `fc-match`
//! - Windows: Segoe UI (`%WINDIR%\Fonts\segoeui.ttf`) + Arial / Tahoma / Calibri fallbacks

use std::collections::HashMap;
use std::fs;
#[cfg(windows)]
use std::path::PathBuf;

use fontdue::{Font, FontSettings, Metrics};

use crate::security::trim_heap;

#[cfg(unix)]
const REGULAR_CANDIDATES: &[&str] = &[
    "/usr/share/fonts/TTF/OpenSans-Regular.ttf",
    "/usr/share/fonts/liberation/LiberationSans-Regular.ttf",
    "/usr/share/fonts/noto/NotoSans-Regular.ttf",
    "/usr/share/fonts/TTF/DejaVuSans.ttf",
    "/usr/share/fonts/gnu-free/FreeSans.ttf",
    "/usr/share/fonts/truetype/open-sans/OpenSans-Regular.ttf",
    "/usr/share/fonts/truetype/liberation/LiberationSans-Regular.ttf",
    "/usr/share/fonts/truetype/noto/NotoSans-Regular.ttf",
    "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
    "/usr/share/fonts/open-sans/OpenSans-Regular.ttf",
    "/usr/share/fonts/liberation-sans/LiberationSans-Regular.ttf",
    "/usr/share/fonts/google-noto/NotoSans-Regular.ttf",
    "/usr/share/fonts/dejavu-sans-fonts/DejaVuSans.ttf",
];

#[cfg(unix)]
const BOLD_CANDIDATES: &[&str] = &[
    "/usr/share/fonts/TTF/OpenSans-Bold.ttf",
    "/usr/share/fonts/liberation/LiberationSans-Bold.ttf",
    "/usr/share/fonts/noto/NotoSans-Bold.ttf",
    "/usr/share/fonts/TTF/DejaVuSans-Bold.ttf",
    "/usr/share/fonts/gnu-free/FreeSansBold.ttf",
    "/usr/share/fonts/truetype/open-sans/OpenSans-Bold.ttf",
    "/usr/share/fonts/truetype/liberation/LiberationSans-Bold.ttf",
    "/usr/share/fonts/truetype/noto/NotoSans-Bold.ttf",
    "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf",
    "/usr/share/fonts/open-sans/OpenSans-Bold.ttf",
    "/usr/share/fonts/liberation-sans/LiberationSans-Bold.ttf",
    "/usr/share/fonts/google-noto/NotoSans-Bold.ttf",
    "/usr/share/fonts/dejavu-sans-fonts/DejaVuSans-Bold.ttf",
];

pub struct FontAtlas {
    regular: Font,
    bold: Font,
    glyphs: HashMap<(char, u16, bool), (Metrics, Vec<u8>)>,
}

impl FontAtlas {
    pub fn load_system() -> Self {
        let (reg_bytes, bold_bytes) = load_platform_fonts();

        let settings = FontSettings {
            scale: 48.0, // crisp up to 2.5x HiDPI headings
            load_substitutions: false,
            ..FontSettings::default()
        };
        let regular = match Font::from_bytes(reg_bytes, settings) {
            Ok(f) => f,
            Err(e) => {
                eprintln!("cachyboost-rs: failed to parse UI font: {}", e);
                std::process::exit(1);
            }
        };
        let bold = Font::from_bytes(bold_bytes, settings).unwrap_or_else(|_| regular.clone());
        trim_heap();
        Self {
            regular,
            bold,
            glyphs: HashMap::with_capacity(640),
        }
    }

    pub fn glyph(&mut self, ch: char, px_q: u16, is_bold: bool) -> &(Metrics, Vec<u8>) {
        if self.glyphs.len() > 1600 {
            self.glyphs.clear();
        }
        let key = (ch, px_q, is_bold);
        self.glyphs.entry(key).or_insert_with(|| {
            let font = if is_bold { &self.bold } else { &self.regular };
            font.rasterize(ch, px_q as f32)
        })
    }

    /// Measure text width in logical pixels (computed from physical HiDPI raster metrics).
    pub fn measure(&mut self, text: &str, px: f32, scale: f32, is_bold: bool) -> f32 {
        let px_q = (px * scale).round().clamp(10.0, 96.0) as u16;
        let mut w_phys = 0.0f32;
        for ch in text.chars() {
            let (m, _) = self.glyph(ch, px_q, is_bold);
            w_phys += m.advance_width;
        }
        w_phys / scale
    }
}

#[cfg(unix)]
fn load_platform_fonts() -> (Vec<u8>, Vec<u8>) {
    let reg = REGULAR_CANDIDATES
        .iter()
        .find_map(|p| fs::read(p).ok())
        .or_else(|| fontconfig_match("sans-serif:style=Regular"))
        .unwrap_or_else(|| {
            eprintln!(
                "cachyboost-rs: no usable TrueType font found. Install one of: \
                 ttf-opensans, ttf-liberation, noto-fonts, ttf-dejavu."
            );
            std::process::exit(1);
        });
    let bold = BOLD_CANDIDATES
        .iter()
        .find_map(|p| fs::read(p).ok())
        .or_else(|| fontconfig_match("sans-serif:style=Bold"))
        .unwrap_or_else(|| reg.clone());
    (reg, bold)
}

#[cfg(unix)]
fn fontconfig_match(pattern: &str) -> Option<Vec<u8>> {
    use std::time::Duration;
    use crate::security::{resolve_trusted_bin, run_cmd_timeout};

    let bin = resolve_trusted_bin("fc-match")?;
    let out = run_cmd_timeout(&bin, &["-f", "%{file}", pattern], Duration::from_secs(3)).ok()?;
    let path = String::from_utf8_lossy(&out.stdout).trim().to_string();
    let low = path.to_lowercase();
    if !path.starts_with('/') || !(low.ends_with(".ttf") || low.ends_with(".otf")) {
        return None;
    }
    fs::read(&path).ok()
}

#[cfg(windows)]
fn load_platform_fonts() -> (Vec<u8>, Vec<u8>) {
    let windir = std::env::var_os("WINDIR")
        .or_else(|| std::env::var_os("SystemRoot"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
    let fonts_dir = windir.join("Fonts");

    let reg = ["segoeui.ttf", "arial.ttf", "tahoma.ttf", "calibri.ttf"]
        .iter()
        .find_map(|f| fs::read(fonts_dir.join(f)).ok())
        .unwrap_or_else(|| {
            eprintln!("cachyboost-rs: no TrueType font found in {}", fonts_dir.display());
            std::process::exit(1);
        });
    let bold = ["seguisb.ttf", "segoeuib.ttf", "arialbd.ttf", "tahomabd.ttf", "calibrib.ttf"]
        .iter()
        .find_map(|f| fs::read(fonts_dir.join(f)).ok())
        .unwrap_or_else(|| reg.clone());
    (reg, bold)
}
