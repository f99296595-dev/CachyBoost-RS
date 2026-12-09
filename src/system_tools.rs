//! Cross-platform system inspection tools:
//! - Linux: Startup (`systemd-analyze`), pacman/AUR updates, `paccache`/orphans/shaders, Btrfs snapshots
//! - Windows: Startup (Registry Run + folders), `winget upgrade`, Temp/DirectX Shader caches, OS info

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::config::{AppConfig, Lang};
use crate::diagnostics::{run_diagnostics, Severity};
use crate::integrations::has_bin;
use crate::security::{
    cache_base_dir, home_dir, resolve_trusted_bin, run_cmd_timeout, write_private_file_atomic,
};
use crate::sysfs::{fmt_bytes, fmt_freq, fmt_temp, fmt_uptime};
use crate::telemetry::TelemetryFrame;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MaintAction {
    Cache,
    Orphans,
    Shaders,
}

impl MaintAction {
    pub const ALL: [Self; 3] = [Self::Cache, Self::Orphans, Self::Shaders];

    pub const fn label(self, lang: Lang) -> &'static str {
        #[cfg(unix)]
        match self {
            Self::Cache => lang.tr("Pacman Cache", "Кэш pacman"),
            Self::Orphans => lang.tr("Orphans", "Пакеты-сироты"),
            Self::Shaders => lang.tr("Shader Caches", "Шейдеры Steam/Mesa"),
        }
        #[cfg(windows)]
        match self {
            Self::Cache => lang.tr("Temp Files", "Временные файлы"),
            Self::Orphans => lang.tr("Win Update", "Кэш обновлений"),
            Self::Shaders => lang.tr("Shader Caches", "Кэш шейдеров"),
        }
    }

    pub const fn copy_command(self) -> &'static str {
        #[cfg(unix)]
        match self {
            Self::Cache => "pkexec /usr/bin/paccache -rk2",
            Self::Orphans => "pacman -Qdtq",
            Self::Shaders => {
                "du -sh ~/.cache/mesa_shader_cache* ~/.local/share/Steam/steamapps/shadercache"
            }
        }
        #[cfg(windows)]
        match self {
            Self::Cache => "cleanmgr",
            Self::Orphans => "dism /Online /Cleanup-Image /AnalyzeComponentStore",
            Self::Shaders => r"dir %LOCALAPPDATA%\D3DSCache",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SystemTopic {
    Startup,
    RepoUpdates,
    AurUpdates,
    Maintenance(MaintAction),
    Snapshots,
    SnapshotsPolkit,
    CleanCachePolkit,
}

impl SystemTopic {
    pub fn run(self, lang: Lang) -> String {
        match self {
            Self::Startup => inspect_startup(lang),
            Self::RepoUpdates => inspect_repo_updates(lang),
            Self::AurUpdates => inspect_aur_updates_report(lang),
            Self::Maintenance(act) => inspect_maintenance(act, lang),
            Self::Snapshots => inspect_snapshots(false, lang),
            Self::SnapshotsPolkit => inspect_snapshots(true, lang),
            Self::CleanCachePolkit => clean_cache_action(lang),
        }
    }
}

fn run_cmd(bin: &str, args: &[&str]) -> (i32, String) {
    run_cmd_secs(bin, args, 30)
}

fn run_cmd_secs(bin: &str, args: &[&str], timeout_secs: u64) -> (i32, String) {
    let Some(resolved) = resolve_trusted_bin(bin) else {
        return (127, format!("Command not found in trusted PATH: {}", bin));
    };
    match run_cmd_timeout(&resolved, args, Duration::from_secs(timeout_secs)) {
        Ok(out) => {
            let code = out.status.code().unwrap_or(1);
            let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
            let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
            let body = if code == 0 || !stdout.is_empty() {
                stdout
            } else {
                stderr
            };
            (code, body)
        }
        Err(e) => (124, e),
    }
}

// ── Linux System Tools ────────────────────────────────────────────────────────

#[cfg(unix)]
pub fn inspect_startup(lang: Lang) -> String {
    use crate::security::xdg_base_dir;

    let mut lines = Vec::new();
    let cfg = xdg_base_dir("XDG_CONFIG_HOME", ".config");

    lines.push(
        lang.tr("=== Desktop Autostart ===", "=== Автозагрузка рабочего стола ===")
            .into(),
    );
    let mut found = 0usize;
    for dir in [cfg.join("autostart"), PathBuf::from("/etc/xdg/autostart")] {
        let Ok(rd) = fs::read_dir(&dir) else { continue };
        let mut files: Vec<PathBuf> = rd
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().and_then(|e| e.to_str()) == Some("desktop"))
            .collect();
        files.sort();
        for path in files.into_iter().take(20) {
            let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("app");
            let name = fs::read_to_string(&path)
                .ok()
                .and_then(|t| {
                    t.lines()
                        .find_map(|l| l.strip_prefix("Name=").map(|v| v.trim().to_string()))
                })
                .unwrap_or_else(|| stem.to_string());
            lines.push(format!("  {}  ({})", name, path.display()));
            found += 1;
        }
    }
    if found == 0 {
        lines.push("  —".into());
    }

    lines.push(String::new());
    lines.push(
        lang.tr(
            "=== Boot Timing (systemd-analyze) ===",
            "=== Время загрузки (systemd-analyze) ===",
        )
        .into(),
    );
    let (_, time_out) = run_cmd("systemd-analyze", &["time"]);
    for l in time_out.lines().take(4) {
        lines.push(format!("  {}", l));
    }

    lines.push(String::new());
    lines.push(
        lang.tr(
            "=== Top Boot Services (blame) ===",
            "=== Топ служб по времени старта (blame) ===",
        )
        .into(),
    );
    let (_, blame) = run_cmd("systemd-analyze", &["blame", "--no-pager"]);
    for l in blame.lines().take(12) {
        lines.push(format!("  {}", l.trim()));
    }

    lines.push(String::new());
    lines.push(
        lang.tr(
            "=== Enabled System Services ===",
            "=== Включённые системные службы ===",
        )
        .into(),
    );
    let (_, units) = run_cmd(
        "systemctl",
        &[
            "list-unit-files",
            "--type=service",
            "--state=enabled",
            "--no-pager",
            "--no-legend",
        ],
    );
    for l in units.lines().take(20) {
        lines.push(format!("  {}", l.trim()));
    }
    lines.join("\n")
}

#[cfg(unix)]
fn inspect_repo_updates(lang: Lang) -> String {
    if !has_bin("checkupdates") {
        return lang
            .tr(
                "Install `pacman-contrib` to enable `checkupdates`.",
                "Для проверки обновлений репозиториев установите пакет pacman-contrib (`checkupdates`).",
            )
            .into();
    }

    let (code, out) = run_cmd("checkupdates", &[]);
    if code == 2 || (code == 0 && out.is_empty()) {
        return lang
            .tr(
                "All repository packages are up to date (0 updates).",
                "Все системные пакеты актуальны (0 обновлений).",
            )
            .into();
    }
    if code != 0 {
        return format!(
            "{} (code {}):\n{}",
            lang.tr("checkupdates failed", "Ошибка checkupdates"),
            code,
            out
        );
    }

    let pkgs: Vec<&str> = out.lines().filter(|l| l.contains(" -> ")).collect();
    let kernels: Vec<&str> = pkgs
        .iter()
        .copied()
        .filter(|l| l.starts_with("linux-cachyos") && !l.contains("-headers") && !l.contains("-docs"))
        .collect();

    let mut res = vec![format!(
        "{}: {}",
        lang.tr("Pending repository updates", "Доступно обновлений пакетов"),
        pkgs.len()
    )];
    if !kernels.is_empty() {
        res.push(String::new());
        res.push(
            lang.tr("=== CachyOS Kernel Updates ===", "=== Обновления ядра CachyOS ===")
                .into(),
        );
        for k in kernels {
            res.push(format!("  * {}", k));
        }
    }
    res.push(String::new());
    for p in pkgs.iter().take(60) {
        res.push(format!("  {}", p));
    }
    if pkgs.len() > 60 {
        res.push(format!("  ... (+{} more)", pkgs.len() - 60));
    }
    res.join("\n")
}

#[cfg(unix)]
fn inspect_aur_updates_report(lang: Lang) -> String {
    let helper = if has_bin("paru") {
        "paru"
    } else if has_bin("yay") {
        "yay"
    } else {
        return lang
            .tr(
                "Install paru or yay to check AUR updates.",
                "Установите paru или yay для проверки обновлений AUR.",
            )
            .into();
    };

    let (code, out) = run_cmd(helper, &["-Qua"]);
    if code != 0 && code != 1 {
        return format!(
            "{} {} -Qua (code {}):\n{}",
            lang.tr("Failed:", "Ошибка"),
            helper,
            code,
            out
        );
    }
    let pkgs: Vec<&str> = out.lines().filter(|l| l.contains(" -> ")).collect();
    if pkgs.is_empty() {
        return match lang {
            Lang::Ru => format!("Все AUR-пакеты актуальны ({} -Qua: 0 обновлений).", helper),
            Lang::En => format!("All AUR packages are up to date ({} -Qua: 0 updates).", helper),
        };
    }

    let mut res = vec![format!(
        "{} ({}): {}",
        lang.tr("AUR updates", "Обновления AUR"),
        helper,
        pkgs.len()
    )];
    res.push(String::new());
    for p in pkgs.iter().take(50) {
        res.push(format!("  {}", p));
    }
    res.join("\n")
}

#[cfg(unix)]
fn inspect_maintenance(action: MaintAction, lang: Lang) -> String {
    match action {
        MaintAction::Cache => {
            if !has_bin("paccache") {
                return "paccache not installed (pacman-contrib)".into();
            }
            let (_, out) = run_cmd("paccache", &["-dvk2"]);
            if out.is_empty() {
                lang.tr(
                    "Pacman cache clean (nothing to remove).",
                    "Кэш pacman чист (удалять нечего).",
                )
                .into()
            } else {
                format!("Preview: pkexec /usr/bin/paccache -rk2\n\n{}", out)
            }
        }
        MaintAction::Orphans => {
            let (_, out) = run_cmd("pacman", &["-Qdtq"]);
            if out.is_empty() {
                return lang
                    .tr("No orphan packages found.", "Пакеты-сироты не найдены (OK).")
                    .into();
            }
            format!(
                "{}: {}\n\n{}",
                lang.tr("Orphan packages (pacman -Qdtq)", "Пакетов-сирот (pacman -Qdtq)"),
                out.lines().count(),
                out
            )
        }
        MaintAction::Shaders => {
            let home = home_dir();
            let cache = cache_base_dir();
            let mut dirs = Vec::new();
            if let Ok(rd) = fs::read_dir(&cache) {
                for e in rd.flatten() {
                    if e.file_name().to_string_lossy().starts_with("mesa_shader_cache")
                        && e.path().is_dir()
                    {
                        dirs.push(e.path());
                    }
                }
            }
            for sc in [
                home.join(".local/share/Steam/steamapps/shadercache"),
                home.join(".steam/steam/steamapps/shadercache"),
            ] {
                if sc.is_dir() && !dirs.contains(&sc) {
                    dirs.push(sc);
                }
            }
            summarize_cache_dirs(
                &dirs,
                lang.tr("=== Steam / Mesa Shader Caches ===", "=== Кэш шейдеров Steam / Mesa ==="),
                lang.tr("No Steam / Mesa shader caches found.", "Кэши шейдеров Steam / Mesa не найдены."),
                lang,
            )
        }
    }
}

#[cfg(unix)]
fn clean_cache_action(_lang: Lang) -> String {
    let (_, out) = run_cmd_secs("pkexec", &["/usr/bin/paccache", "-rk2"], 90);
    if out.is_empty() {
        "paccache -rk2 completed.".into()
    } else {
        out
    }
}

#[cfg(unix)]
fn inspect_snapshots(use_polkit: bool, lang: Lang) -> String {
    let mut lines = Vec::new();
    if let Ok(log) = fs::read_to_string("/var/log/pacman.log") {
        if let Some(last) = log.lines().rev().find(|l| l.contains("] [ALPM] upgraded ")) {
            if let Some(ts) = last.strip_prefix('[').and_then(|s| s.split(']').next()) {
                lines.push(format!(
                    "{}: {}",
                    lang.tr("Last pacman upgrade", "Последнее обновление pacman"),
                    ts
                ));
            }
        }
    }
    lines.push(String::new());

    if has_bin("snapper") {
        lines.push("=== Snapper (Btrfs) ===".into());
        let (code, out) = if use_polkit {
            run_cmd_secs(
                "pkexec",
                &["/usr/bin/snapper", "list", "--columns", "number,date,description"],
                60,
            )
        } else {
            run_cmd("snapper", &["list", "--columns", "number,date,description"])
        };
        if code == 0 && !out.is_empty() {
            for l in out.lines().take(28) {
                lines.push(format!("  {}", l));
            }
        } else {
            lines.push(
                lang.tr(
                    "  Snapper requires root privileges — click 'Read Snapper via Polkit'.",
                    "  Для чтения снимков Snapper требуются права root — нажмите «Snapper через Polkit».",
                )
                .into(),
            );
        }
    } else if has_bin("timeshift") {
        lines.push("=== Timeshift ===".into());
        let (_, out) = run_cmd("timeshift", &["--list"]);
        for l in out.lines().take(25) {
            lines.push(format!("  {}", l));
        }
    } else {
        lines.push(
            lang.tr(
                "Neither Snapper nor Timeshift was found.",
                "Менеджер снимков Snapper / Timeshift не найден.",
            )
            .into(),
        );
    }
    lines.join("\n")
}

// ── Windows System Tools ──────────────────────────────────────────────────────

#[cfg(windows)]
pub fn inspect_startup(lang: Lang) -> String {
    let mut lines = vec![lang
        .tr("=== Windows Startup (Registry Run) ===", "=== Автозагрузка Windows (Реестр Run) ===")
        .into()];

    for (label, key) in [
        ("HKCU", r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run"),
        ("HKLM", r"HKLM\Software\Microsoft\Windows\CurrentVersion\Run"),
    ] {
        let (_, out) = run_cmd("reg", &["query", key]);
        let mut any = false;
        for l in out.lines().map(str::trim) {
            if l.contains("REG_SZ") || l.contains("REG_EXPAND_SZ") {
                lines.push(format!("  [{}] {}", label, l));
                any = true;
            }
        }
        if !any {
            lines.push(format!("  [{}] —", label));
        }
    }

    lines.push(String::new());
    lines.push(
        lang.tr("=== Startup Folder ===", "=== Папка автозагрузки ===")
            .into(),
    );
    let startup_dir = crate::security::config_base_dir()
        .join("Microsoft")
        .join("Windows")
        .join("Start Menu")
        .join("Programs")
        .join("Startup");
    let mut found = 0usize;
    if let Ok(rd) = fs::read_dir(&startup_dir) {
        for e in rd.flatten().take(20) {
            lines.push(format!("  {}", e.file_name().to_string_lossy()));
            found += 1;
        }
    }
    if found == 0 {
        lines.push("  —".into());
    }
    lines.join("\n")
}

#[cfg(windows)]
fn inspect_repo_updates(lang: Lang) -> String {
    if !has_bin("winget") {
        return lang
            .tr(
                "`winget` was not found (install App Installer from Microsoft Store).",
                "`winget` не найден (установите App Installer из Microsoft Store).",
            )
            .into();
    }
    let (code, out) = run_cmd_secs(
        "winget",
        &["upgrade", "--accept-source-agreements", "--disable-interactivity"],
        45,
    );
    if code != 0 && out.is_empty() {
        return format!("{} (code {})", lang.tr("winget failed", "Ошибка winget"), code);
    }
    let mut res = vec![lang
        .tr("=== Available Windows Package Updates (winget) ===", "=== Доступные обновления пакетов (winget) ===")
        .into()];
    res.push(String::new());
    for l in out.lines().filter(|l| !l.trim().is_empty()).take(50) {
        res.push(format!("  {}", l));
    }
    res.join("\n")
}

#[cfg(windows)]
fn inspect_aur_updates_report(lang: Lang) -> String {
    let (_, out) = run_cmd_secs("powercfg", &["/list"], 10);
    let mut res = vec![lang
        .tr("=== Windows Power Plans (powercfg /list) ===", "=== Схемы электропитания Windows (powercfg /list) ===")
        .into()];
    res.push(String::new());
    for l in out.lines() {
        if !l.trim().is_empty() {
            res.push(format!("  {}", l.trim()));
        }
    }
    res.join("\n")
}

#[cfg(windows)]
fn inspect_maintenance(action: MaintAction, lang: Lang) -> String {
    let local = cache_base_dir();
    match action {
        MaintAction::Cache => {
            let temp = std::env::temp_dir();
            let dirs = if temp.is_dir() { vec![temp] } else { Vec::new() };
            summarize_cache_dirs(
                &dirs,
                lang.tr("=== Windows User Temp Directory ===", "=== Временные файлы пользователя (%TEMP%) ==="),
                lang.tr("Temp directory not found.", "Временная папка не найдена."),
                lang,
            )
        }
        MaintAction::Orphans => {
            let dirs = [
                PathBuf::from(r"C:\Windows\SoftwareDistribution\Download"),
                local.join("Temp"),
            ]
            .into_iter()
            .filter(|d| d.is_dir())
            .collect::<Vec<_>>();
            summarize_cache_dirs(
                &dirs,
                lang.tr("=== Windows Update & Temp Caches ===", "=== Кэш Windows Update и Temp ==="),
                lang.tr("No caches accessible.", "Кэши не найдены."),
                lang,
            )
        }
        MaintAction::Shaders => {
            let dirs = [
                local.join("D3DSCache"),
                local.join("NVIDIA").join("DXCache"),
                local.join("AMD").join("DxCache"),
                PathBuf::from(r"C:\Program Files (x86)\Steam\steamapps\shadercache"),
            ]
            .into_iter()
            .filter(|d| d.is_dir())
            .collect::<Vec<_>>();
            summarize_cache_dirs(
                &dirs,
                lang.tr("=== DirectX / GPU / Steam Shader Caches ===", "=== Кэш шейдеров DirectX / GPU / Steam ==="),
                lang.tr("No GPU/Steam shader caches found.", "Кэши шейдеров не найдены."),
                lang,
            )
        }
    }
}

#[cfg(windows)]
fn clean_cache_action(lang: Lang) -> String {
    let temp = std::env::temp_dir();
    let mut removed = 0usize;
    let mut freed = 0u64;
    if let Ok(rd) = fs::read_dir(&temp) {
        for entry in rd.flatten() {
            let p = entry.path();
            if let Ok(meta) = fs::symlink_metadata(&p) {
                if meta.file_type().is_symlink() {
                    continue;
                }
                if meta.is_file() {
                    let sz = meta.len();
                    if fs::remove_file(&p).is_ok() {
                        removed += 1;
                        freed = freed.saturating_add(sz);
                    }
                }
            }
        }
    }
    format!(
        "{}: {} ({})",
        lang.tr("Cleaned %TEMP% files", "Удалено файлов из %TEMP%"),
        removed,
        fmt_bytes(freed),
    )
}

#[cfg(windows)]
fn inspect_snapshots(_use_polkit: bool, lang: Lang) -> String {
    let (_, out) = run_cmd_secs("systeminfo", &[], 20);
    let mut res = vec![lang
        .tr("=== Windows System Information ===", "=== Сведения о системе Windows ===")
        .into()];
    res.push(String::new());
    for l in out.lines().take(35) {
        if !l.trim().is_empty() {
            res.push(format!("  {}", l));
        }
    }
    res.join("\n")
}

// ── Shared helpers & Spec/Report Export ───────────────────────────────────────

fn summarize_cache_dirs(dirs: &[PathBuf], title: &str, empty_msg: &str, lang: Lang) -> String {
    if dirs.is_empty() {
        return empty_msg.into();
    }
    let mut lines = vec![title.to_string()];
    let mut total = 0u64;
    for dir in dirs {
        let sz = dir_size(dir, 0);
        total = total.saturating_add(sz);
        lines.push(format!("  {:>10}  {}", fmt_bytes(sz), dir.display()));
    }
    lines.push(format!("\n{}: {}", lang.tr("Total", "Итого"), fmt_bytes(total)));
    lines.join("\n")
}

pub fn build_spec_card(f: &TelemetryFrame, cfg: &AppConfig) -> String {
    let zram = f
        .mem
        .zram
        .as_ref()
        .map(|z| format!("{} ({:.2}x)", z.algo, z.ratio))
        .unwrap_or_else(|| "none".into());
    format!(
        "=== CachyBoost-RS System Spec Card ===\n\
         OS:       {} ({})\n\
         Kernel:   {}\n\
         Uptime:   {}\n\
         CPU:      {} ({}C/{}T) @ {} | {} | Sched: {}\n\
         GPU:      {} ({}) | VRAM {} / {} | {}\n\
         Memory:   {} / {} ({:.1}%) | ZRAM: {}\n\
         Storage:  {} / {} ({:.1}%)\n\
         Network:  {} ({})\n\
         Profile:  {} | Gov {} ({})\n",
        f.system.distro,
        f.system.session,
        f.system.kernel,
        fmt_uptime(f.system.uptime_sec, cfg.lang),
        f.cpu.model,
        f.cpu.physical_cores,
        f.cpu.logical_threads,
        fmt_freq(f.cpu.avg_freq_mhz),
        fmt_temp(f.cpu.temp_c, cfg.temp_unit),
        f.cpu.sched_ext,
        f.gpu.model,
        f.gpu.driver,
        fmt_bytes(f.gpu.vram_used.unwrap_or(0)),
        fmt_bytes(f.gpu.vram_total.unwrap_or(0)),
        fmt_temp(f.gpu.temp_c, cfg.temp_unit),
        fmt_bytes(f.mem.used),
        fmt_bytes(f.mem.total),
        f.mem.percent_used,
        zram,
        fmt_bytes(f.storage.root_used),
        fmt_bytes(f.storage.root_total),
        f.storage.root_pct,
        f.net.primary_iface,
        f.net.ipv4,
        f.system.active_profile,
        f.cpu.governor,
        f.cpu.epp,
    )
}

pub fn export_diagnostics_report(f: &TelemetryFrame, cfg: &AppConfig) -> Result<PathBuf, String> {
    let path = home_dir().join("cachyboost-rs-report.txt");
    let mut txt = build_spec_card(f, cfg);
    txt.push_str("\n=== Diagnostics Findings ===\n");
    for d in run_diagnostics(f, cfg) {
        let sev = match d.severity {
            Severity::Ok => "OK",
            Severity::Warn => "WARN",
            Severity::Crit => "CRIT",
        };
        txt.push_str(&format!(
            "[{}] {}: {} — {}\n",
            sev, d.title, d.summary, d.recommendation
        ));
    }
    write_private_file_atomic(&path, txt.as_bytes())?;
    Ok(path)
}

fn dir_size(path: &Path, depth: usize) -> u64 {
    if depth > 4 {
        return 0;
    }
    let Ok(rd) = fs::read_dir(path) else {
        return 0;
    };
    let mut sum = 0u64;
    for entry in rd.flatten() {
        let Ok(meta) = entry.metadata() else { continue };
        if meta.is_file() {
            sum = sum.saturating_add(meta.len());
        } else if meta.is_dir() {
            sum = sum.saturating_add(dir_size(&entry.path(), depth + 1));
        }
    }
    sum
}
