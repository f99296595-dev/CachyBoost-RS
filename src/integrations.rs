//! Cross-platform on-demand (0% idle CPU) system integrations:
//! - Linux: TuneD, `scxctl` (`sched_ext`), KDE `kscreen-doctor`, LACT, `ananicy-cpp`
//! - Windows: `powercfg` Power Plans, Win32 `EnumDisplaySettingsW`/`ChangeDisplaySettingsExW`,
//!   MSI Afterburner / Task Manager, Game Mode & HAGS status.

use std::collections::BTreeMap;
use std::process::Command;
use std::time::Duration;

use crate::config::Lang;
use crate::security::{resolve_trusted_bin, run_cmd_timeout};
#[cfg(unix)]
use crate::security::{validate_kscreen_token, validate_scx_name, validate_tuned_profile};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TunedProfile {
    PowerSaver,
    Balanced,
    Performance,
    Gaming,
}

impl TunedProfile {
    pub const ALL: [Self; 4] = [
        Self::PowerSaver,
        Self::Balanced,
        Self::Performance,
        Self::Gaming,
    ];

    #[cfg(unix)]
    pub const fn id(self) -> &'static str {
        match self {
            Self::PowerSaver => "power_saver",
            Self::Balanced => "balanced",
            Self::Performance => "performance",
            Self::Gaming => "gaming",
        }
    }

    pub const fn tuned_name(self) -> &'static str {
        #[cfg(unix)]
        match self {
            Self::PowerSaver => "powersave",
            Self::Balanced => "balanced",
            Self::Performance => "throughput-performance",
            Self::Gaming => "latency-performance",
        }
        #[cfg(windows)]
        match self {
            Self::PowerSaver => "power saver",
            Self::Balanced => "balanced",
            Self::Performance => "high performance",
            Self::Gaming => "ultimate performance",
        }
    }

    #[cfg(windows)]
    const fn windows_guid(self) -> &'static str {
        match self {
            Self::PowerSaver => "a1841308-3541-4fab-bc81-f71556f20b4a",
            Self::Balanced => "381b4222-f694-41f0-9685-ff5bb260df5e",
            Self::Performance => "8c5e7fda-e8bf-4a96-9a85-a6e23a8c635c",
            Self::Gaming => "e9a42b02-d5df-448d-aa00-03f14749eb61",
        }
    }

    pub const fn label(self, lang: Lang) -> &'static str {
        match self {
            Self::PowerSaver => lang.tr("Power Saver", "Энергосбережение"),
            Self::Balanced => lang.tr("Balanced", "Сбалансированный"),
            Self::Performance => lang.tr("Performance", "Производительность"),
            Self::Gaming => {
                #[cfg(unix)]
                {
                    lang.tr("Gaming", "Игровой (Low Lat)")
                }
                #[cfg(windows)]
                {
                    lang.tr("Ultimate Perf", "Макс. мощность")
                }
            }
        }
    }
}

#[derive(Clone, Debug)]
pub struct DisplayInfo {
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub current_mode_id: String,
    pub current_hz: f32,
    pub modes: Vec<(String, f32)>,
}

#[derive(Clone, Debug, Default)]
pub struct SystemIntegrations {
    pub tuned_active: bool,
    pub tuned_profile: String,
    pub scx_current: String,
    pub scx_schedulers: Vec<String>,
    pub lact_installed: bool,
    pub lactd_active: bool,
    pub ananicy_active: bool,
    pub display: Option<DisplayInfo>,
}

pub fn has_bin(name: &str) -> bool {
    resolve_trusted_bin(name).is_some()
}

// ── Linux integrations ────────────────────────────────────────────────────────

#[cfg(unix)]
fn is_service_active(unit: &str) -> bool {
    let Some(bin) = resolve_trusted_bin("systemctl") else {
        return false;
    };
    run_cmd_timeout(&bin, &["is-active", "--quiet", unit], Duration::from_secs(4))
        .map(|o| o.status.success())
        .unwrap_or(false)
}

#[cfg(unix)]
pub fn probe_integrations() -> SystemIntegrations {
    let tuned_active = is_service_active("tuned");
    let tuned_profile = std::fs::read_to_string("/etc/tuned/active_profile")
        .map(|s| s.trim().to_string())
        .unwrap_or_else(|_| "N/A".into());

    let mut scx_current = std::fs::read_to_string("/sys/kernel/sched_ext/root/ops")
        .map(|s| s.trim().split("_x86_64").next().unwrap_or("").to_string())
        .unwrap_or_else(|_| "EEVDF".into());
    let mut scx_schedulers = Vec::new();

    if let Some(scx_bin) = resolve_trusted_bin("scxctl") {
        if let Ok(out) = run_cmd_timeout(&scx_bin, &["get"], Duration::from_secs(4)) {
            let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
            if !s.is_empty() {
                scx_current = s;
            }
        }
        if let Ok(out) = run_cmd_timeout(&scx_bin, &["list"], Duration::from_secs(4)) {
            let s = String::from_utf8_lossy(&out.stdout);
            if let Some((a, b)) = s.find('[').and_then(|a| s[a..].find(']').map(|r| (a, a + r))) {
                for tok in s[a + 1..b].split(',') {
                    let clean = tok.trim().trim_matches('"').to_string();
                    if validate_scx_name(&clean).is_ok() {
                        scx_schedulers.push(clean);
                    }
                }
            }
        }
    }

    let lact_installed = has_bin("lact");
    let lactd_active = lact_installed && is_service_active("lactd");
    let ananicy_active = is_service_active("ananicy-cpp");
    let display = query_kscreen_display();

    SystemIntegrations {
        tuned_active,
        tuned_profile,
        scx_current,
        scx_schedulers,
        lact_installed,
        lactd_active,
        ananicy_active,
        display,
    }
}

#[cfg(unix)]
pub fn apply_tuned_profile(profile: TunedProfile) -> Result<String, String> {
    let target = validate_tuned_profile(profile.id())?;
    let bin = resolve_trusted_bin("tuned-adm").ok_or_else(|| "tuned-adm not found".to_string())?;
    let out = run_cmd_timeout(&bin, &["profile", target], Duration::from_secs(10))?;
    if out.status.success() {
        Ok(format!("TuneD -> {}", target))
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

#[cfg(unix)]
pub fn switch_scx(sched: &str) -> Result<String, String> {
    let valid = validate_scx_name(sched)?;
    let bin = resolve_trusted_bin("scxctl").ok_or_else(|| "scxctl not found".to_string())?;
    let out = run_cmd_timeout(
        &bin,
        &["switch", "--sched", valid, "--mode", "auto"],
        Duration::from_secs(10),
    )?;
    if out.status.success() {
        return Ok(format!("sched_ext -> scx_{}", valid));
    }

    let out2 = run_cmd_timeout(
        &bin,
        &["start", "--sched", valid, "--mode", "auto"],
        Duration::from_secs(10),
    )?;
    if out2.status.success() {
        return Ok(format!("sched_ext -> scx_{}", valid));
    }

    let err2 = String::from_utf8_lossy(&out2.stderr).trim().to_string();
    if err2.is_empty() {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    } else {
        Err(err2)
    }
}

#[cfg(unix)]
pub fn launch_lact() {
    if let Some(bin) = resolve_trusted_bin("lact") {
        if let Ok(mut child) = Command::new(bin).spawn() {
            std::thread::spawn(move || {
                let _ = child.wait();
            });
        }
    }
}

#[cfg(unix)]
pub fn query_kscreen_display() -> Option<DisplayInfo> {
    let bin = resolve_trusted_bin("kscreen-doctor")?;
    let out = run_cmd_timeout(&bin, &["-j"], Duration::from_secs(5)).ok()?;
    if !out.status.success() {
        return None;
    }
    parse_kscreen_primary(&String::from_utf8_lossy(&out.stdout))
}

#[cfg(unix)]
pub fn set_display_mode(output: &str, mode_id: &str) -> Result<String, String> {
    let out_tok = validate_kscreen_token(output)?;
    let mode_tok = validate_kscreen_token(mode_id)?;
    let bin = resolve_trusted_bin("kscreen-doctor")
        .ok_or_else(|| "kscreen-doctor not found".to_string())?;
    let spec = format!("output.{}.mode.{}", out_tok, mode_tok);
    let out = run_cmd_timeout(&bin, &[&spec], Duration::from_secs(6))?;
    if out.status.success() {
        Ok(format!("Display {} switched", out_tok))
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

// ── Windows integrations ──────────────────────────────────────────────────────

#[cfg(windows)]
pub(crate) fn active_windows_power_plan_name() -> String {
    let Some(bin) = resolve_trusted_bin("powercfg") else {
        return "Balanced".into();
    };
    let Ok(out) = run_cmd_timeout(&bin, &["/getactivescheme"], Duration::from_secs(3)) else {
        return "Balanced".into();
    };
    let txt = String::from_utf8_lossy(&out.stdout);
    // Output looks like: "Power Scheme GUID: 381b4222-...  (Balanced)"
    if let (Some(a), Some(b)) = (txt.rfind('('), txt.rfind(')')) {
        if b > a + 1 {
            return txt[a + 1..b].trim().to_string();
        }
    }
    "Balanced".into()
}

#[cfg(windows)]
pub fn probe_integrations() -> SystemIntegrations {
    use std::path::Path;
    use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
    use crate::telemetry::windows::reg_read_u64;

    let tuned_active = resolve_trusted_bin("powercfg").is_some();
    let tuned_profile = active_windows_power_plan_name();

    let hags = reg_read_u64(
        HKEY_LOCAL_MACHINE,
        r"SYSTEM\CurrentControlSet\Control\GraphicsDrivers",
        "HwSchMode",
    ) == Some(2);
    let game_mode = reg_read_u64(
        HKEY_CURRENT_USER,
        r"Software\Microsoft\GameBar",
        "AutoGameModeEnabled",
    ) != Some(0);

    let afterburner =
        Path::new(r"C:\Program Files (x86)\MSI Afterburner\MSIAfterburner.exe").is_file();

    SystemIntegrations {
        tuned_active,
        tuned_profile,
        scx_current: if hags { "NT + HAGS".into() } else { "NT Kernel".into() },
        scx_schedulers: Vec::new(),
        lact_installed: afterburner || resolve_trusted_bin("taskmgr").is_some(),
        lactd_active: afterburner,
        ananicy_active: game_mode,
        display: query_win32_display(),
    }
}

#[cfg(windows)]
pub fn apply_tuned_profile(profile: TunedProfile) -> Result<String, String> {
    let bin = resolve_trusted_bin("powercfg").ok_or_else(|| "powercfg.exe not found".to_string())?;
    let guid = profile.windows_guid();
    let out = run_cmd_timeout(&bin, &["/setactive", guid], Duration::from_secs(6))?;
    if out.status.success() {
        return Ok(format!("Power Plan -> {}", profile.tuned_name()));
    }
    // Ultimate Performance may not be duplicated yet on some Windows 10/11 editions
    if profile == TunedProfile::Gaming {
        let _ = run_cmd_timeout(&bin, &["/duplicatescheme", guid], Duration::from_secs(6));
        let out2 = run_cmd_timeout(&bin, &["/setactive", guid], Duration::from_secs(6))?;
        if out2.status.success() {
            return Ok("Power Plan -> Ultimate Performance".into());
        }
    }
    let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
    let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
    Err(if err.is_empty() { stdout } else { err })
}

#[cfg(windows)]
pub fn switch_scx(_sched: &str) -> Result<String, String> {
    Err("sched_ext is Linux-only".into())
}

#[cfg(windows)]
pub fn launch_lact() {
    let afterburner = std::path::Path::new(r"C:\Program Files (x86)\MSI Afterburner\MSIAfterburner.exe");
    let target = if afterburner.is_file() {
        Some(afterburner.to_path_buf())
    } else {
        resolve_trusted_bin("taskmgr")
    };
    if let Some(bin) = target {
        if let Ok(mut child) = Command::new(bin).spawn() {
            std::thread::spawn(move || {
                let _ = child.wait();
            });
        }
    }
}

#[cfg(windows)]
fn query_win32_display() -> Option<DisplayInfo> {
    use std::mem::{size_of, zeroed};
    use std::ptr::null;
    use windows_sys::Win32::Graphics::Gdi::{
        EnumDisplaySettingsW, DEVMODEW, ENUM_CURRENT_SETTINGS,
    };

    let mut cur: DEVMODEW = unsafe { zeroed() };
    cur.dmSize = size_of::<DEVMODEW>() as u16;
    if unsafe { EnumDisplaySettingsW(null(), ENUM_CURRENT_SETTINGS, &mut cur) } == 0 {
        return None;
    }
    let cw = cur.dmPelsWidth;
    let ch = cur.dmPelsHeight;
    let chz = cur.dmDisplayFrequency;
    if cw == 0 || ch == 0 || chz == 0 {
        return None;
    }

    let mut by_hz: BTreeMap<u32, (String, f32)> = BTreeMap::new();
    let mut mode_idx = 0u32;
    loop {
        let mut dm: DEVMODEW = unsafe { zeroed() };
        dm.dmSize = size_of::<DEVMODEW>() as u16;
        if unsafe { EnumDisplaySettingsW(null(), mode_idx, &mut dm) } == 0 {
            break;
        }
        mode_idx += 1;
        if dm.dmPelsWidth == cw && dm.dmPelsHeight == ch && dm.dmDisplayFrequency >= 30 {
            let hz = dm.dmDisplayFrequency;
            by_hz.entry(hz).or_insert_with(|| (hz.to_string(), hz as f32));
        }
    }

    Some(DisplayInfo {
        name: "Primary Display".into(),
        width: cw,
        height: ch,
        current_mode_id: chz.to_string(),
        current_hz: chz as f32,
        modes: by_hz.into_values().collect(),
    })
}

#[cfg(windows)]
pub fn set_display_mode(_output: &str, mode_id: &str) -> Result<String, String> {
    use std::mem::{size_of, zeroed};
    use std::ptr::null;
    use windows_sys::Win32::Graphics::Gdi::{
        ChangeDisplaySettingsExW, EnumDisplaySettingsW, CDS_UPDATEREGISTRY, DEVMODEW,
        DISP_CHANGE_SUCCESSFUL, DM_DISPLAYFREQUENCY, ENUM_CURRENT_SETTINGS,
    };

    let target_hz: u32 = mode_id
        .parse()
        .map_err(|_| "Invalid refresh rate mode".to_string())?;
    if !(30..=540).contains(&target_hz) {
        return Err("Unsupported refresh rate".into());
    }
    let mut dm: DEVMODEW = unsafe { zeroed() };
    dm.dmSize = size_of::<DEVMODEW>() as u16;
    if unsafe { EnumDisplaySettingsW(null(), ENUM_CURRENT_SETTINGS, &mut dm) } == 0 {
        return Err("Failed to query current display settings".into());
    }
    dm.dmDisplayFrequency = target_hz;
    dm.dmFields = DM_DISPLAYFREQUENCY;
    let rc = unsafe { ChangeDisplaySettingsExW(null(), &dm, std::ptr::null_mut(), CDS_UPDATEREGISTRY, null()) };
    if rc == DISP_CHANGE_SUCCESSFUL {
        Ok(format!("Display switched to {} Hz", target_hz))
    } else {
        Err(format!("ChangeDisplaySettingsEx failed (code {})", rc))
    }
}

// ── Shared kscreen-doctor JSON parser (Linux runtime + cross-platform tests) ─

#[cfg(test)]
pub fn parse_kscreen_primary_pub(json: &str) -> Option<DisplayInfo> {
    parse_kscreen_primary(json)
}

#[cfg(any(unix, test))]
fn parse_kscreen_primary(json: &str) -> Option<DisplayInfo> {
    let outputs_idx = json.find("\"outputs\"")?;
    let arr_open_rel = json[outputs_idx..].find('[')?;
    let arr_slice = extract_balanced(&json[outputs_idx + arr_open_rel..], '[', ']')?;

    let inner = &arr_slice[1..arr_slice.len().saturating_sub(1)];
    let mut best: Option<(u32, DisplayInfo)> = None;
    for out_obj in iter_top_level_objects(inner) {
        let Some(info) = parse_single_kscreen_output(out_obj) else {
            continue;
        };
        let prio = find_json_u32_top(out_obj, "priority")
            .filter(|&p| p > 0)
            .unwrap_or(u32::MAX);
        if best.as_ref().map(|(bp, _)| prio < *bp).unwrap_or(true) {
            best = Some((prio, info));
        }
    }
    best.map(|(_, info)| info)
}

#[cfg(any(unix, test))]
fn parse_single_kscreen_output(obj: &str) -> Option<DisplayInfo> {
    let cur_mode_id = find_json_str(obj, "currentModeId")?;
    if cur_mode_id.is_empty() {
        return None;
    }
    if find_json_bool(obj, "connected") == Some(false)
        || find_json_bool(obj, "enabled") == Some(false)
    {
        return None;
    }

    let modes_key_idx = obj.find("\"modes\"")?;
    let arr_open_rel = obj[modes_key_idx..].find('[')?;
    let arr_start = modes_key_idx + arr_open_rel;
    let modes_arr = extract_balanced(&obj[arr_start..], '[', ']')?;
    let arr_end = arr_start + modes_arr.len();

    let name = find_json_str(&obj[arr_end..], "name")
        .or_else(|| find_json_str(&obj[..modes_key_idx], "name"))
        .unwrap_or_else(|| "eDP-1".into());

    let inner = &modes_arr[1..modes_arr.len().saturating_sub(1)];
    let mut all_modes: Vec<(String, u32, u32, f32)> = Vec::new();
    for mode_obj in iter_top_level_objects(inner) {
        if let (Some(id), Some(hz), Some(w), Some(h)) = (
            find_json_str(mode_obj, "id"),
            find_json_f32(mode_obj, "refreshRate"),
            find_json_u32(mode_obj, "width"),
            find_json_u32(mode_obj, "height"),
        ) {
            all_modes.push((id, w, h, hz));
        }
    }

    let (_, cw, ch, chz) = all_modes.iter().find(|m| m.0 == cur_mode_id)?.clone();
    let mut by_hz: BTreeMap<u32, (String, f32)> = BTreeMap::new();
    for (id, w, h, hz) in all_modes {
        if w == cw && h == ch {
            let bucket = hz.round() as u32;
            if !by_hz.contains_key(&bucket) || id == cur_mode_id {
                by_hz.insert(bucket, (id, hz));
            }
        }
    }

    Some(DisplayInfo {
        name,
        width: cw,
        height: ch,
        current_mode_id: cur_mode_id,
        current_hz: chz,
        modes: by_hz.into_values().collect(),
    })
}

#[cfg(any(unix, test))]
fn extract_balanced(s: &str, open: char, close: char) -> Option<&str> {
    let mut depth = 0i32;
    let mut in_str = false;
    let mut esc = false;
    for (off, ch) in s.char_indices() {
        if in_str {
            if esc {
                esc = false;
            } else if ch == '\\' {
                esc = true;
            } else if ch == '"' {
                in_str = false;
            }
            continue;
        }
        if ch == '"' {
            in_str = true;
        } else if ch == open {
            depth += 1;
        } else if ch == close {
            depth -= 1;
            if depth == 0 {
                return Some(&s[..off + ch.len_utf8()]);
            }
        }
    }
    None
}

#[cfg(any(unix, test))]
fn iter_top_level_objects(s: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut depth = 0i32;
    let mut start = None;
    let mut in_str = false;
    let mut esc = false;
    for (off, ch) in s.char_indices() {
        if in_str {
            if esc {
                esc = false;
            } else if ch == '\\' {
                esc = true;
            } else if ch == '"' {
                in_str = false;
            }
            continue;
        }
        match ch {
            '"' => in_str = true,
            '{' => {
                if depth == 0 {
                    start = Some(off);
                }
                depth += 1;
            }
            '}' => {
                depth -= 1;
                if depth == 0 {
                    if let Some(st) = start.take() {
                        out.push(&s[st..off + 1]);
                    }
                }
            }
            _ => {}
        }
    }
    out
}

#[cfg(any(unix, test))]
fn find_json_u32_top(obj: &str, key: &str) -> Option<u32> {
    let needle = format!("\"{}\"", key);
    let mut depth = 0i32;
    let mut in_str = false;
    let mut esc = false;
    for (off, ch) in obj.char_indices() {
        if in_str {
            if esc {
                esc = false;
            } else if ch == '\\' {
                esc = true;
            } else if ch == '"' {
                in_str = false;
            }
            continue;
        }
        match ch {
            '{' | '[' => depth += 1,
            '}' | ']' => depth -= 1,
            '"' => {
                if depth == 1 && obj[off..].starts_with(&needle) {
                    let after = obj[off + needle.len()..]
                        .trim_start()
                        .strip_prefix(':')?
                        .trim_start();
                    let tok: String = after.chars().take_while(|c| c.is_ascii_digit()).collect();
                    return tok.parse().ok();
                }
                in_str = true;
            }
            _ => {}
        }
    }
    None
}

#[cfg(any(unix, test))]
fn find_json_value<'a>(s: &'a str, key: &str) -> Option<&'a str> {
    let needle = format!("\"{}\"", key);
    let idx = s.find(&needle)?;
    Some(s[idx + needle.len()..].trim_start().strip_prefix(':')?.trim_start())
}

#[cfg(any(unix, test))]
fn find_json_str(s: &str, key: &str) -> Option<String> {
    let after = find_json_value(s, key)?.strip_prefix('"')?;
    let end = after.find('"')?;
    Some(after[..end].to_string())
}

#[cfg(any(unix, test))]
fn find_json_f32(s: &str, key: &str) -> Option<f32> {
    let after = find_json_value(s, key)?;
    let tok: String = after
        .chars()
        .take_while(|c| c.is_ascii_digit() || *c == '.')
        .collect();
    tok.parse().ok()
}

#[cfg(any(unix, test))]
fn find_json_bool(s: &str, key: &str) -> Option<bool> {
    let after = find_json_value(s, key)?;
    if after.starts_with("true") {
        Some(true)
    } else if after.starts_with("false") {
        Some(false)
    } else {
        None
    }
}

#[cfg(any(unix, test))]
fn find_json_u32(s: &str, key: &str) -> Option<u32> {
    find_json_f32(s, key).map(|v| v.round() as u32)
}
