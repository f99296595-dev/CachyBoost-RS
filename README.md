# CachyBoost-RS

[![CI](https://img.shields.io/badge/CI-Linux%20%2B%20Windows-00C4A7?style=flat-square)](#)
[![Rust](https://img.shields.io/badge/Rust-1.78%2B-orange?style=flat-square)](https://www.rust-lang.org/)
[![License: MIT](https://img.shields.io/badge/License-MIT-blue?style=flat-square)](LICENSE)
[![Platforms](https://img.shields.io/badge/Platforms-Linux%20%7C%20Windows%2010%2F11-1793D1?style=flat-square)](#)

**CachyBoost-RS** is an ultra-low-RAM, native HiDPI Retina system monitor and performance control center built in pure **Rust** for **Linux (CachyOS / Arch)** and **Windows 10 / 11** — with **zero Python, Qt6, GTK4, Electron, .NET, or OpenGL/Vulkan driver overhead**.

---

## Why CachyBoost-RS?

| Mode | Real Memory (`PSS` / Working Set) | Idle CPU (1 Hz) | Binary Size |
| :--- | :---: | :---: | :---: |
| **Native Retina GUI** (`2560×1600`, 2× HiDPI) | **~42 MiB** *(~7 MiB app heap)* | **~0.06% total** | **~3.4 MiB** |
| **Floating Mini-HUD** (`--hud`) | **~11.3 MiB** | **~0.02% total** | **~3.4 MiB** |
| **Terminal TUI** (`--tui`) | **~2.5 MiB** | **<0.02% total** | **~3.4 MiB** |
| **One-shot CLI** (`--once`) | **~2.3 MiB** | ~1 ms sweep | **~3.4 MiB** |

- **Zero-Copy Direct HiDPI Rendering**: `tiny-skia` renders directly into `softbuffer`'s Wayland `wl_shm`, X11 SHM, or Win32 GDI surface at native physical resolution with `fontdue` typography and vector icons.
- **Native OS APIs (No Polling Subprocesses)**:
  - **Linux**: direct `/proc`, `/sys`, `hwmon`, DRM, `statvfs`, `pidfd_open`, `kscreen-doctor`, `scxctl`, `tuned-adm`.
  - **Windows**: direct Win32/NT/PDH/IP Helper APIs (`NtQuerySystemInformation`, `CallNtPowerInformation`, `PdhAddEnglishCounterW`, `GlobalMemoryStatusEx`, `GetIfTable2`, `CreateToolhelp32Snapshot`, `ChangeDisplaySettingsExW`, `powercfg`).
- **Zero Idle Hover Waste**: smart hitbox dirty-tracking means moving the mouse over static areas triggers **0 redraws/sec**, and hiding/minimizing the window pauses rendering completely.

---

## Features (12 Pages + Floating Mini-HUD + TUI)

1. **Overview**: clickable KPI cards (`CPU`, `GPU`, `RAM`, `Storage`), 240° arc gauges, Wi-Fi / VPN / Battery / Fan info, `1m` / `3m` / `5m` chart window switcher, and `CPU · GPU · RAM` / `Net · Disk · Temp` chart groups.
2. **CPU**: per-thread load & live MHz grid, L1/L2/L3 caches, governor/power plan, Boost state, power (Linux RAPL / APU PPT), `sched_ext` / NT scheduler, and history charts.
3. **GPU**: AMD/Intel/NVIDIA telemetry — Linux DRM (clocks, VRAM/GTT, temp, power, fan, **LACT**) & Windows WDDM/PDH (utilization, Dedicated VRAM & Shared memory, **MSI Afterburner / Task Manager**).
4. **Memory**: multi-segment composition bar (`Active Used / Cache / Buffers / Free`), Swap / Windows Pagefile I/O, Linux ZRAM compression ratio, and history charts.
5. **Storage**: drives & volumes (Btrfs-deduplicated partitions on Linux; NTFS/FAT logical volumes on Windows), NVMe temperatures (Linux), and live Read/Write I/O charts.
6. **Processes**: native `/proc` (Linux) & `ToolHelp32` (Windows) scanner, live search, `Group by App`, `Pause (Space)`, sortable columns, **right-click context menu**, **Selected Process Inspector** (`PPID`, disk `I/O`, executable path / `cmdline`), and PID-reuse-safe termination & priority lowering.
7. **Gaming Hub**: Steam library scanner (`appmanifest_*.acf`, Registry on Windows), GameMode / Windows Game Mode, MangoHud / HAGS & RTSS detection, 1-click presets, Launch Options builder, and native clipboard copy.
8. **Performance**: Safe Monitoring Mode lock, TuneD / Windows Power Plans (`Power Saver`, `Balanced`, `High/Ultimate Performance`), CachyOS `sched_ext` (`scxctl`), instant Display Refresh Rate switching (`kscreen-doctor` on KDE, `ChangeDisplaySettingsExW` on Windows), LACT / MSI Afterburner.
9. **System**:
   - **Linux**: Startup & `systemd-analyze`, Repo (`checkupdates`) + AUR (`paru`/`yay`) updates, Maintenance (`paccache`, orphans, shader caches, Polkit cleanup), Btrfs Snapshots (`snapper`/`timeshift`).
   - **Windows**: Startup apps (Registry Run + Startup folders), `winget upgrade`, Temp / Windows Update / DirectX+NVIDIA+AMD+Steam shader caches, safe `%TEMP%` cleanup, and OS info.
10. **Benchmarks**: native Rust CPU 1T, CPU MT, Memory Stream, and private-cache Storage I/O benchmarks + 1-click **Run All Suite** & clipboard copy.
11. **Diagnostics**: real-time health audit, live `hwmon` / Windows system sensors panel, Spec Card copy, and `.txt` report export.
12. **Settings (`Appearance & Design`)**: 8 visual theme swatches, `Classic` / `Liquid Glass` / `Flat Minimal`, `Rounded` / `Sharp`, `Standard` / `Compact` density, `RU`/`EN`, `°C`/`°F`, poll rate, alerts, and 1-click **KDE App Menu / Windows Start Menu** shortcut installer.
- **Global `Ctrl+K` Command Palette**, **Live CSV Telemetry Recorder (`REC` / `Ctrl+R`)**, and **Floating Mini-HUD (`--hud` / `Ctrl+H`)**.

---

## Security & Privacy

See [SECURITY.md](SECURITY.md) for the complete threat model. Highlights:
- Always starts in **Safe Monitoring Mode** (`safe_mode = true`) and refuses to run as `root` on Linux by default.
- PID-reuse-safe process control (`pidfd_open`/`pidfd_send_signal` on Linux; `creation_time` verification on Windows) with critical OS process protection.
- Zero shell invocation (`sh -c` / `cmd /c`), trusted binary path resolution, strict allowlists/validators, hard subprocess timeouts, and `CREATE_NO_WINDOW` on Windows.
- Private owner-only config/log/benchmark files — no predictable `/tmp` writes, zero outbound telemetry, 100% anti-cheat safe.

---

## Download or Build

### Prebuilt Binaries (GitHub Releases)

Pushing a version tag (e.g. `git tag v0.3.0 && git push origin v0.3.0`) triggers `.github/workflows/release.yml`, automatically building and publishing:
- **`cachyboost-rs-windows-x86_64.zip`** — standalone portable `cachyboost-rs.exe` (Windows 10/11 x64, zero DLL dependencies)
- **`cachyboost-rs-linux-x86_64.tar.gz`** — native x86_64 Linux binary
- **`SHA256SUMS.txt`** — verification checksums

### Build from Source — Linux (CachyOS / Arch)

```bash
# Required: Rust toolchain + a TrueType Sans font (already present on CachyOS KDE)
sudo pacman -S --needed rust ttf-opensans

git clone https://github.com/<your-username>/CachyBoost-RS.git
cd CachyBoost-RS
cargo build --release
./target/release/cachyboost-rs
```

### Build from Source — Windows 10 / 11

Install [Rust (rustup)](https://rustup.rs/) with the MSVC toolchain (Visual Studio Build Tools), then in PowerShell:

```powershell
git clone https://github.com/<your-username>/CachyBoost-RS.git
cd CachyBoost-RS
cargo build --release

# Double-click target\release\cachyboost-rs.exe (no console window)
# Or run CLI modes from PowerShell / Windows Terminal:
.\target\release\cachyboost-rs.exe --once
.\target\release\cachyboost-rs.exe --hud
.\target\release\cachyboost-rs.exe --tui
.\target\release\cachyboost-rs.exe --install-desktop
```

### CLI Modes

| Command | Description |
| :--- | :--- |
| `cachyboost-rs` | Launch native HiDPI Retina GUI |
| `cachyboost-rs --hud` | Launch compact borderless Floating Mini-HUD |
| `cachyboost-rs --tui` | Launch ultra-light interactive terminal UI |
| `cachyboost-rs --once` | Print single live telemetry snapshot & exit |
| `cachyboost-rs --install-desktop` | Add KDE/XDG App Menu or Windows Start Menu shortcut |
| `cachyboost-rs --uninstall-desktop` | Remove desktop / Start Menu shortcut |
| `cachyboost-rs --screenshot <file.png>` | Render GUI frame offscreen to PNG |

### Keyboard Shortcuts

| Shortcut | Action |
| :--- | :--- |
| `Ctrl+K` | Open Command Palette |
| `Ctrl+H` | Toggle Floating Mini-HUD |
| `Ctrl+R` | Start / Stop CSV Telemetry Recording |
| `Ctrl+T` | Cycle Color Theme |
| `Ctrl+G` | Cycle Surface Style (`Classic` / `Liquid Glass` / `Flat Minimal`) |
| `Space` | Pause / Resume Processes list |
| `F5` | Force refresh system integrations, Steam library & processes |
| `1`–`9`, `0` | Jump directly between tabs |

---

## License

MIT — see [LICENSE](LICENSE).
