# CachyBoost-RS

[![CI](https://img.shields.io/badge/CI-Linux%20%2B%20Windows-00C4A7?style=flat-square)](#)
[![Rust](https://img.shields.io/badge/Rust-1.78%2B-orange?style=flat-square)](https://www.rust-lang.org/)
[![License: MIT](https://img.shields.io/badge/License-MIT-blue?style=flat-square)](LICENSE)
[![Platforms](https://img.shields.io/badge/Platforms-Linux%20%7C%20Windows%2010%2F11-1793D1?style=flat-square)](#)

**CachyBoost-RS** is an ultra-low-RAM, native HiDPI Retina system monitor and performance control center built in pure **Rust** for **Linux (CachyOS / Arch)** and **Windows 10 / 11** — with **zero Python, Qt6, GTK4, Electron, .NET, or OpenGL/Vulkan driver overhead**.

---

## Why CachyBoost-RS?

The table below contains historical measurements. See [ROADMAP.md](ROADMAP.md) for recent runs normalized to one logical CPU.

| Mode | Real Memory (`PSS` / Working Set) | Idle CPU (1 Hz) | Binary Size |
| :--- | :---: | :---: | :---: |
| **Native Retina GUI** (`2560×1600`, 2× HiDPI) | **~42 MiB** *(~7 MiB app heap)* | **~0.06% total** | **~3.4 MiB** |
| **Floating Mini-HUD** (`--hud`) | **~11.3 MiB** | **~0.02% total** | **~3.4 MiB** |
| **Terminal TUI** (`--tui`) | **~2.5 MiB** | **<0.02% total** | **~3.4 MiB** |
| **One-shot CLI** (`--once`) | **~2.3 MiB** | ~1 ms sweep | **~3.4 MiB** |

- **Zero-Copy Direct HiDPI Rendering**: `tiny-skia` renders directly into `softbuffer`'s Wayland `wl_shm`, X11 SHM, or Win32 GDI surface at native physical resolution with `fontdue` typography and vector icons. On **Windows 10/11**, `build.rs` embeds a native `.ico` executable icon, `PerMonitorV2` HiDPI manifest & version metadata, and DWM dynamically syncs Dark Title Bar, Caption Color, and Rounded/Sharp corners to your active theme!
- **Native OS APIs (No Polling Subprocesses)**:
  - **Linux**: direct `/proc`, `/sys`, `hwmon`, DRM, `statvfs`, `pidfd_open`, `kscreen-doctor`, `scxctl`, `tuned-adm`.
  - **Windows**: direct Win32/NT/PDH/NVML/WLAN/Storage-IOCTL APIs — dynamic **NVIDIA NVML** (`nvml.dll`: GPU temp, core/mem clocks, power W, fan %, P-state, 64-bit VRAM), Task-Manager-accurate PDH GPU/Turbo Boost clocks & ACPI thermal zones, `IOCTL_STORAGE_QUERY_PROPERTY` real NVMe/SSD/HDD models + per-volume R/W throughput, `SystemBatteryState` live battery Watts & Wh, dynamic `wlanapi.dll` Wi-Fi dBm, `PowerGetActiveScheme`, `ChangeDisplaySettingsExW`, `OpenProcessToken` real process owners, graceful `WM_CLOSE`, `EmptyWorkingSet` RAM trimmer, and Action Center notifications!
- **Zero Idle Hover Waste**: smart hitbox dirty-tracking means moving the mouse over static areas triggers **0 redraws/sec**, and hiding/minimizing the window pauses rendering completely.

---

## Features (14 Pages + Floating Mini-HUD + TUI)

1. **Overview**: clickable KPI cards (`CPU`, `GPU`, `RAM`, `Storage`), 240° arc gauges, Wi-Fi / VPN / Battery / Fan info, `1m` / `3m` / `5m` chart window switcher, and `CPU · GPU · RAM` / `Net · Disk · Temp` chart groups.
2. **CPU**: per-thread load & live MHz grid, L1/L2/L3 caches, governor/power plan, Boost state, power (Linux RAPL / APU PPT), `sched_ext` / NT scheduler, and history charts.
3. **GPU**: AMD/Intel/NVIDIA telemetry — Linux DRM (clocks, VRAM/GTT, temp, power, fan, **LACT**) & Windows WDDM/PDH (utilization, Dedicated VRAM & Shared memory, **MSI Afterburner / Task Manager**).
4. **Memory**: multi-segment composition bar (`Active Used / Cache / Buffers / Free`), Swap / Windows Pagefile I/O, Linux ZRAM compression ratio, and history charts.
5. **Storage**: drives & volumes (Btrfs-deduplicated partitions on Linux; NTFS/FAT logical volumes on Windows), NVMe temperatures (Linux), and live Read/Write I/O charts.
6. **Processes**: native `/proc` (Linux) & `ToolHelp32` + `OpenProcessToken` (Windows) scanner with real owners & priority classes, live search, `Group by App`, `Pause (Space)`, sortable columns, **right-click context menu**, **Selected Process Inspector** (`PPID`, disk `I/O`, executable path / `cmdline`), graceful `WM_CLOSE` vs Force Kill (`TerminateProcess`), and PID-reuse guards.
7. **Gaming Hub**: multi-store read-only library scanner (**Steam**, **Epic Games**, **GOG Galaxy** on Windows; Steam on Linux), live running state, GameMode / Windows Game Mode, MangoHud / RTSS / Afterburner / NVIDIA Overlay / AMD Adrenalin / HAGS detection, 1-click presets, Launch Options builder, and native clipboard copy.
8. **Performance**: Safe Monitoring Mode lock, TuneD / Windows Power Plans (`Power Saver`, `Balanced`, `High/Ultimate Performance` with auto-duplication), CachyOS `sched_ext` (`scxctl`), **Windows 1-click Game Mode toggle & `EmptyWorkingSet` RAM Trimmer**, instant Display Refresh Rate switching (`kscreen-doctor` on KDE, `CDS_TEST`-validated `ChangeDisplaySettingsExW` on Windows), LACT / MSI Afterburner / Adrenalin / NVIDIA App.
9. **System**:
   - **Linux**: Startup & `systemd-analyze`, Repo (`checkupdates`) + AUR (`paru`/`yay`) updates, Maintenance (`paccache`, orphans, shader caches, Polkit cleanup), Btrfs Snapshots (`snapper`/`timeshift`).
   - **Windows**: zero-subprocess UTF-8 Registry Startup inspector (`HKCU`/`HKLM`/`WOW64` + folders), cleaned `winget upgrade`, Temp / Update / CrashDumps / DirectX+NVIDIA+AMD+Intel+Steam shader caches, recursive `%TEMP%` cleanup, and instant Win32 OS / BIOS / Motherboard / Secure Boot / HVCI / HAGS info.
10. **Benchmarks**: CPU 1T, CPU MT, memory bandwidth, random-access latency, temporary-file storage I/O and a Linux GLX scene. History, cancellation, JSON/CSV and Efficiency Lab.
11. **Diagnostics**: real-time health audit, live `hwmon` / Windows system sensors panel, Spec Card copy, and `.txt` report export.
12. **Settings (`Appearance & Design`)**: 8 visual theme swatches, `Classic` / `Liquid Glass` / `Flat Minimal`, `Rounded` / `Sharp`, `Standard` / `Compact` density, `RU`/`EN`, `°C`/`°F`, poll rate, alerts, 1-click **KDE App Menu / Windows Start Menu** shortcut installer, and optional toggleable **Chaos & Fun Modes** (*Dementia Mode* & *Dopamine Pit*).
13. **Live monitor** (`Ctrl+M` or `--monitor`) shows CPU and GPU load, RAM usage, CPU and GPU temperatures, disk reads and writes, and network download and upload on one timeline.
14. **Robux prices** compares one-time web packages of 500, 1,000 or 2,000 Robux in Canada, the US, the UK and Germany. Adjust your own USD price per 500 to compare the cost of the same quantity.

### Smart Boost and recovery on Linux

Open **Performance**. Smart Boost suggests a profile from the latest CPU/GPU activity, temperature and battery state. It shows a reason and the underlying TuneD profile before confirmation. Unlock controls, select a profile and confirm. Use **Restore** to return to the previous setting. The app supports one outstanding change at a time. Manual changes persist across GUI exit. After a crash the next launch displays a reminder. A changed external profile blocks automatic restoration.

Supported manual TuneD profiles are powersave (Eco), balanced, throughput-performance and latency-performance (Gaming). Backend availability, installed files, manual mode and the active profile are checked before changing the system. The app never writes RyzenAdj, power limits or firmware settings. TuneD controls the actual policy and may require authorization. Other controls such as the scheduler remain independent.

### Steam rules and session comparison on Linux

1. Open **Gaming** and select a title in the Steam list. Select HUD, Proton Wayland and either GameMode or a temporary TuneD profile. To authorize a TuneD rule, unlock controls under Performance first. Select **Keep current** for monitoring without a power change.
2. Save and copy the command. Paste it once into that game's Steam launch options. The command points at this executable. Copy again if you move it. The app does not edit Steam settings.
3. At launch the wrapper checks SteamAppId, loads that AppID's local rule and passes arguments directly to the process. A saved rule is a standing authorization independent of the GUI lock. If prerequisites fail, the game can start without tuning. After the launched process exits the wrapper checks and restores TuneD. Launchers that detach may end monitoring early. Reopen the title to compare recent sessions. Remove the launch option to stop using the wrapper.

Session summaries include CPU and GPU load, CPU temperature, average core clock and clock deviation. The wrapper samples approximately every two seconds. It keeps at most 100 summaries across games. The summaries describe system activity and contain no game frame-time measurements. Profiles live in steam-APPID.json and summaries in game-sessions.json alongside settings. No game files are modified.

### Workloads and Efficiency Lab

Use the **Benchmarks** page or run `./cachyboost-rs --benchmark KEY` with cpu_1t, cpu_mt, mem_stream, latency, storage or gpu (Linux). CPU and memory bandwidth runs repeat for approximately two seconds. Latency uses a randomized dependent chain over 32 MiB. The disk test checks for 256 MiB free on Linux, writes 128 MiB, requests cache eviction and verifies the read length. Filesystem caches or compression may affect results.

The Linux GPU test requires glxgears and stdbuf with X11 or XWayland. Keep the 640×480 window open and unchanged. The score is a five-second synthetic GLX throughput measurement, sensitive to the compositor, driver and CPU. Do not interpret it as game FPS. A recognized software renderer or a missing tool produces no score.

Linux samples available CPU and AMD GPU temperatures every 100 ms. At 90 °C, cancellation or the 15-second deadline, the current result is discarded and the suite stops at a cooperative checkpoint. Blocking I/O can finish later. Missing sensors stay unavailable. This check is supplementary to firmware protections.

Efficiency Lab ranks the latest measured result per profile for the selected test by throughput divided by sampled mean AMD PPT. The calculation requires one readable amdgpu PPT source and at least ten positive readings. CPU and integrated GPU power are never added. The displayed value estimates performance per watt of that power domain. Other system activity can skew it. When temperatures are available for two or more profiles, the lowest measured peak among runs within 5% of maximum speed and 10% of best efficiency is highlighted.

### Benchmark history and comparison

The Benchmarks page keeps the last 128 successful test results in `benchmarks-v1.json` next to the app settings. Run the same test twice to see the percentage change from the previous successful run. Storage write and read speeds are compared separately. Results survive restart. The Linux TuneD label is sampled before each workload. A change in score alone cannot identify its cause.

**JSON** and **CSV** export the complete retained history into a new private file in the home directory. Times are Unix milliseconds. The value column holds throughput in the indicated unit, or write speed for storage. Storage reads use the separate read_mib_s column. If the history file is invalid, the app leaves it untouched and shows an error. Move the file aside to start a new log.

### Linux resource stalls and background sampling

Diagnostics and the text report show [Linux PSI](https://docs.kernel.org/accounting/psi.html) for CPU, RAM and I/O. The values use `some avg10`. At least one task was waiting for the resource for the reported fraction of time. A moderate signal begins at 5%, a strong signal at 15%. These thresholds are heuristics. The recommendation highlights the largest observed stall fraction. Diagnostics also checks single-thread saturation and sustained high CPU load with rising heat and a clock drop. This is a correlation, not hardware confirmation of throttling. Unavailable readings show N/A.

When the window system reports the app as minimized or occluded, the GUI samples every 2 seconds with alerts enabled and every 10 seconds otherwise. An active recording or benchmark retains the configured sampling interval. Restoring the window returns to normal polling. On the focused Overview page at 1 Hz, after 12 seconds without input and with low load and temperature, the GUI paints every second sample. Underlying data collection continues at 1 Hz. Input, high utilization or heat restores normal painting. An unfocused visible window keeps sampling and limits periodic painting to once per eight seconds, except for the live monitor, HUD and active benchmarks.

### GPU sensor support

The GPU page identifies the temperature source next to the reading. On Windows the app first tries the NVIDIA driver's [NVML temperature APIs](https://docs.nvidia.com/deploy/nvml-api/latest/api/group__nvmlDeviceQueries.html), then checks [NVAPI](https://docs.nvidia.com/nvapi/group__gputhermal.html) for missing GeForce readings. It also queries [Windows driver performance data](https://learn.microsoft.com/en-us/windows-hardware/drivers/ddi/d3dkmdt/ns-d3dkmdt-_dxgk_adapter_perfdata) for supported NVIDIA, AMD and Intel adapters. The Windows power percentage cannot supply board watts. Linux uses NVIDIA NVML when available, with DRM and hwmon support for other drivers.

The app monitors one GPU at a time, preferring the first accessible NVML device. When Windows identifies a matching adapter, GPU counters are filtered by its LUID. Sensor availability depends on the GPU and driver. Missing GPU values appear as N/A on the GPU page and blank fields in CSV recordings. A reported fan speed of 0% remains valid.

### Live monitor

Hover over a graph to compare all nine readings at the same instant. Press **Space** to freeze the graphs while alerts, CSV recording and the header continue updating. Press **Space** again to catch up with the live data. Leaving the page clears the frozen view.

The 1, 3 and 5 minute windows use elapsed time, including when you change the refresh interval. The graph expands to fit the available history during startup. The interval buttons (250 ms, 500 ms, 1 s, 2 s) also update the global refresh setting. Missing sensor readings appear as gaps.

- **Global `Ctrl+K` Command Palette**, **Live CSV Telemetry Recorder (`REC` / `Ctrl+R`)**, and **Floating Mini-HUD (`--hud` / `Ctrl+H`)**.

### Fun modes

In **Settings**, enable **Dopamine Pit**. When the marker enters the green zone (35–55%), press **Ctrl+D** or click the sidebar button. Each accurate hit increases your streak, restores more color and speeds up the next round. Missing the zone breaks the streak. After a hit there is a 650 ms cooldown. The best streak lasts for the session.

**Surprise** randomizes the theme, surface, corners, density, language, temperature unit, refresh interval, chart window, process grouping and both fun modes. It always changes the theme. The result is saved. **Undo surprise** restores the settings from before the first shuffle in the current session. Safety mode, alerts, window size and OS controls are preserved.

### Robux price sources

The GUI checks for new prices every five hours by default, even on other tabs or in HUD mode. It checks at startup if a refresh is overdue or the cache is missing. No service runs after you close the app. Use **Auto** on the Robux page to turn the schedule off or **Refresh now** to check immediately. Downloads require system `curl` on Linux or `curl.exe` on Windows.

The comparison uses [Roblox Den’s web pack table](https://robloxden.com/guides/most-expensive-roblox-items) for USD, CAD, GBP and EUR and the [ECB daily reference rates](https://www.ecb.europa.eu/stats/eurofxref/eurofxref-daily.xml) for conversion to USD. These are third-party estimates by currency. The EUR price is an estimate for Germany. Checking the sources more often does not make them publish new prices or rates more often. Check the [currencies available to your account](https://en.help.roblox.com/hc/en-us/articles/203312600-What-currencies-does-Roblox-accept) and the checkout total including taxes and fees.

Only a complete, validated update replaces the local cache. If either source fails, the comparison keeps the last successful data or uses the built-in estimates from 12 December 2026 with [ECB rates for 11 December 2026](https://www.ecb.europa.eu/stats/exchange/eurofxref/shared/pdf/2026/12/20261211.pdf). The calculator does not contact Roblox, change regions or initiate purchases.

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
- **[`cachyboost-rs.exe`](https://github.com/f99296595-dev/CachyBoost-RS/releases/latest/download/cachyboost-rs.exe)** — portable executable for Windows 10/11 x64
- **`cachyboost-rs-windows-x86_64.zip`** — the same executable with README and license
- **`cachyboost-rs-linux-x86_64.tar.gz`** — native x86_64 Linux binary
- **`SHA256SUMS.txt`** — verification checksums

### Build from Source — Linux (CachyOS / Arch)

```bash
# Required: Rust toolchain + a TrueType Sans font (already present on CachyOS KDE)
sudo pacman -S --needed rust ttf-opensans

git clone https://github.com/f99296595-dev/CachyBoost-RS.git
cd CachyBoost-RS
cargo build --release
./target/release/cachyboost-rs
```

### Build from Source — Windows 10 / 11

Install [Rust (rustup)](https://rustup.rs/) with the MSVC toolchain (Visual Studio Build Tools), then in PowerShell:

```powershell
git clone https://github.com/f99296595-dev/CachyBoost-RS.git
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
| `cachyboost-rs --monitor` | Open the live monitor directly (screenshot index 12) |
| `cachyboost-rs --hud` | Launch compact borderless Floating Mini-HUD |
| `cachyboost-rs --tui` | Launch ultra-light interactive terminal UI |
| `cachyboost-rs --update-robux` | Refresh the Robux price and exchange rate cache once and exit |
| `cachyboost-rs --once` | Print single live telemetry snapshot & exit |
| `cachyboost-rs --install-desktop` | Add KDE/XDG App Menu or Windows Start Menu shortcut |
| `cachyboost-rs --uninstall-desktop` | Remove desktop / Start Menu shortcut |
| `cachyboost-rs --screenshot <file.png>` | Render GUI frame offscreen to PNG |

### Keyboard Shortcuts

| Shortcut | Action |
| :--- | :--- |
| `Ctrl+K` | Open Command Palette |
| `Ctrl+M` | Open Live monitor |
| `Ctrl+H` | Toggle Floating Mini-HUD |
| `Ctrl+R` | Start / Stop CSV Telemetry Recording |
| `Ctrl+T` | Cycle Color Theme |
| `Ctrl+G` | Cycle Surface Style (`Classic` / `Liquid Glass` / `Flat Minimal`) |
| `Ctrl+D` | Time a hit in the green zone while *Dopamine Pit* is enabled |
| `Space` | Pause or resume the live monitor graphs or the Processes list |
| `F5` | Force refresh system integrations, Steam library & processes |
| `1`–`9`, `0` | Jump directly between tabs |

---

## License

MIT — see [LICENSE](LICENSE).
