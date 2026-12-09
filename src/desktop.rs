//! Cross-platform desktop launcher installer (Linux XDG `.desktop` / Windows Start Menu `.lnk`)
//! and procedural 64×64 RGBA window icon.

use std::env;
use std::fs;
use std::path::PathBuf;

use tiny_skia::{
    Color, FillRule, GradientStop, LinearGradient, Paint, PathBuilder, Pixmap, Point, Rect,
    SpreadMode, Stroke, Transform,
};
use winit::window::Icon;

#[cfg(unix)]
const SVG_ICON: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64">
  <defs>
    <linearGradient id="bg" x1="0" y1="0" x2="1" y2="1">
      <stop offset="0%" stop-color="#07151E"/>
      <stop offset="100%" stop-color="#0E2A38"/>
    </linearGradient>
    <linearGradient id="bolt" x1="0" y1="0" x2="1" y2="1">
      <stop offset="0%" stop-color="#67E8F9"/>
      <stop offset="100%" stop-color="#00C4A7"/>
    </linearGradient>
  </defs>
  <rect x="3" y="3" width="58" height="58" rx="14" fill="url(#bg)" stroke="#00C4A7" stroke-width="2.5"/>
  <path d="M36 11 L17 35 H30 L26 53 L47 28 H34 Z" fill="url(#bolt)"/>
</svg>
"##;

#[cfg(unix)]
fn xdg_data_home() -> PathBuf {
    crate::security::xdg_base_dir("XDG_DATA_HOME", ".local/share")
}

#[cfg(unix)]
pub fn desktop_file_path() -> PathBuf {
    xdg_data_home().join("applications/cachyboost-rs.desktop")
}

#[cfg(unix)]
pub fn icon_file_path() -> PathBuf {
    xdg_data_home().join("icons/hicolor/scalable/apps/cachyboost-rs.svg")
}

#[cfg(windows)]
pub fn desktop_file_path() -> PathBuf {
    crate::security::config_base_dir()
        .join("Microsoft")
        .join("Windows")
        .join("Start Menu")
        .join("Programs")
        .join("CachyBoost-RS.lnk")
}

pub fn is_desktop_installed() -> bool {
    desktop_file_path().is_file()
}

#[cfg(unix)]
pub fn install_desktop_entry() -> Result<String, String> {
    use std::os::unix::fs::PermissionsExt;
    use std::time::Duration;
    use crate::security::{
        escape_desktop_exec, resolve_trusted_bin, run_cmd_timeout, write_private_file_atomic,
    };

    let exe = env::current_exe().map_err(|e| e.to_string())?;
    let exe_str = escape_desktop_exec(&exe.to_string_lossy())?;

    let icon_path = icon_file_path();
    write_private_file_atomic(&icon_path, SVG_ICON.as_bytes())?;
    let _ = fs::set_permissions(&icon_path, fs::Permissions::from_mode(0o644));

    let desktop_path = desktop_file_path();
    let body = format!(
        "[Desktop Entry]\n\
         Type=Application\n\
         Version=1.0\n\
         Name=CachyBoost-RS\n\
         GenericName=System Performance Monitor\n\
         GenericName[ru]=Монитор производительности и оптимизатор\n\
         Comment=Native Rust Performance Control Center for CachyOS & Arch Linux\n\
         Comment[ru]=Нативный центр мониторинга и настройки производительности для CachyOS и Arch Linux\n\
         Exec=\"{exe}\"\n\
         Icon=cachyboost-rs\n\
         Terminal=false\n\
         Categories=System;Monitor;Settings;\n\
         Keywords=cpu;gpu;ram;zram;cachyos;sched_ext;tuned;monitor;performance;\n\
         StartupWMClass=cachyboost-rs\n\
         Actions=MiniHud;Tui;\n\
         \n\
         [Desktop Action MiniHud]\n\
         Name=Floating Mini-HUD\n\
         Name[ru]=Плавающий Mini-HUD\n\
         Exec=\"{exe}\" --hud\n\
         \n\
         [Desktop Action Tui]\n\
         Name=Terminal TUI (~2.5 MiB)\n\
         Name[ru]=Терминальный режим TUI (~2.5 MiB)\n\
         Exec=konsole -e \"{exe}\" --tui\n",
        exe = exe_str
    );
    write_private_file_atomic(&desktop_path, body.as_bytes())?;
    let _ = fs::set_permissions(&desktop_path, fs::Permissions::from_mode(0o644));

    let apps_dir = xdg_data_home().join("applications");
    let apps_str = apps_dir.to_string_lossy().into_owned();
    if let Some(bin) = resolve_trusted_bin("update-desktop-database") {
        let _ = run_cmd_timeout(&bin, &[&apps_str], Duration::from_secs(5));
    }
    if let Some(bin) = resolve_trusted_bin("kbuildsycoca6") {
        let _ = run_cmd_timeout(&bin, &[], Duration::from_secs(8));
    }

    Ok(format!("Installed KDE launcher: {}", desktop_path.display()))
}

#[cfg(unix)]
pub fn uninstall_desktop_entry() -> Result<String, String> {
    use std::time::Duration;
    use crate::security::{resolve_trusted_bin, run_cmd_timeout};

    let _ = fs::remove_file(desktop_file_path());
    let _ = fs::remove_file(icon_file_path());
    let apps_dir = xdg_data_home().join("applications");
    let apps_str = apps_dir.to_string_lossy().into_owned();
    if let Some(bin) = resolve_trusted_bin("update-desktop-database") {
        let _ = run_cmd_timeout(&bin, &[&apps_str], Duration::from_secs(5));
    }
    Ok("Removed KDE launcher entry".into())
}

#[cfg(windows)]
pub fn install_desktop_entry() -> Result<String, String> {
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};

    let exe = env::current_exe().map_err(|e| e.to_string())?;
    let lnk = desktop_file_path();
    if let Some(parent) = lnk.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let ps = crate::security::resolve_trusted_bin("powershell")
        .ok_or_else(|| "powershell.exe not found".to_string())?;
    // Pass paths strictly via environment variables (zero string interpolation / injection).
    let script = "$s=(New-Object -COM WScript.Shell).CreateShortcut($env:CB_LNK);\
                  $s.TargetPath=$env:CB_EXE;\
                  $s.Description='CachyBoost-RS Performance Control Center';\
                  $s.Save()";
    let status = Command::new(ps)
        .args(["-NoProfile", "-NonInteractive", "-Command", script])
        .env("CB_LNK", &lnk)
        .env("CB_EXE", &exe)
        .creation_flags(0x0800_0000)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map_err(|e| e.to_string())?;
    if status.success() {
        Ok(format!("Added Start Menu shortcut: {}", lnk.display()))
    } else {
        Err("Failed to create Start Menu shortcut".into())
    }
}

#[cfg(windows)]
pub fn uninstall_desktop_entry() -> Result<String, String> {
    let _ = fs::remove_file(desktop_file_path());
    Ok("Removed Start Menu shortcut".into())
}

/// Procedurally render a crisp 64×64 RGBA window icon via `tiny-skia` (zero external PNG assets).
pub fn build_window_icon() -> Option<Icon> {
    let mut pm = Pixmap::new(64, 64)?;
    let mut bg_pb = PathBuilder::new();
    let r = 14.0f32;
    let k = 0.5522848 * r;
    let (x0, y0, x1, y1) = (3.0f32, 3.0f32, 61.0f32, 61.0f32);
    bg_pb.move_to(x0 + r, y0);
    bg_pb.line_to(x1 - r, y0);
    bg_pb.cubic_to(x1 - r + k, y0, x1, y0 + r - k, x1, y0 + r);
    bg_pb.line_to(x1, y1 - r);
    bg_pb.cubic_to(x1, y1 - r + k, x1 - r + k, y1, x1 - r, y1);
    bg_pb.line_to(x0 + r, y1);
    bg_pb.cubic_to(x0 + r - k, y1, x0, y1 - r + k, x0, y1 - r);
    bg_pb.line_to(x0, y0 + r);
    bg_pb.cubic_to(x0, y0 + r - k, x0 + r - k, y0, x0 + r, y0);
    bg_pb.close();
    let bg_path = bg_pb.finish()?;

    let mut bg_paint = Paint {
        anti_alias: true,
        ..Paint::default()
    };
    if let Some(g) = LinearGradient::new(
        Point::from_xy(0.0, 0.0),
        Point::from_xy(64.0, 64.0),
        vec![
            GradientStop::new(0.0, Color::from_rgba8(0x07, 0x15, 0x1E, 255)),
            GradientStop::new(1.0, Color::from_rgba8(0x0E, 0x2A, 0x38, 255)),
        ],
        SpreadMode::Pad,
        Transform::identity(),
    ) {
        bg_paint.shader = g;
    } else {
        bg_paint.set_color(Color::from_rgba8(0x0A, 0x1E, 0x29, 255));
    }
    pm.fill_path(&bg_path, &bg_paint, FillRule::Winding, Transform::identity(), None);

    let mut border_paint = Paint {
        anti_alias: true,
        ..Paint::default()
    };
    border_paint.set_color(Color::from_rgba8(0x00, 0xC4, 0xA7, 255));
    let stroke = Stroke {
        width: 2.6,
        ..Stroke::default()
    };
    pm.stroke_path(&bg_path, &border_paint, &stroke, Transform::identity(), None);

    let mut bolt = PathBuilder::new();
    bolt.move_to(36.0, 11.0);
    bolt.line_to(17.0, 35.0);
    bolt.line_to(30.0, 35.0);
    bolt.line_to(26.0, 53.0);
    bolt.line_to(47.0, 28.0);
    bolt.line_to(34.0, 28.0);
    bolt.close();
    if let Some(bolt_path) = bolt.finish() {
        let mut bp = Paint {
            anti_alias: true,
            ..Paint::default()
        };
        if let Some(g) = LinearGradient::new(
            Point::from_xy(17.0, 11.0),
            Point::from_xy(47.0, 53.0),
            vec![
                GradientStop::new(0.0, Color::from_rgba8(0x67, 0xE8, 0xF9, 255)),
                GradientStop::new(1.0, Color::from_rgba8(0x00, 0xC4, 0xA7, 255)),
            ],
            SpreadMode::Pad,
            Transform::identity(),
        ) {
            bp.shader = g;
        }
        pm.fill_path(&bolt_path, &bp, FillRule::Winding, Transform::identity(), None);
    }

    let _ = Rect::from_xywh(0.0, 0.0, 64.0, 64.0);
    let mut rgba = pm.take();
    for px in rgba.chunks_exact_mut(4) {
        let a = px[3] as u16;
        if a > 0 && a < 255 {
            px[0] = ((px[0] as u16 * 255) / a).min(255) as u8;
            px[1] = ((px[1] as u16 * 255) / a).min(255) as u8;
            px[2] = ((px[2] as u16 * 255) / a).min(255) as u8;
        }
    }
    Icon::from_rgba(rgba, 64, 64).ok()
}
