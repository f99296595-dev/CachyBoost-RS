# Security Policy

## Security Architecture & Threat Model

CachyBoost-RS is designed for local desktop administration on **Linux** and **Windows** with strict defense-in-depth:

1. **Least Privilege & Safe Monitoring Mode**
   - On Linux, refuses to start as `root` (`euid == 0`) unless `--allow-root` is explicitly passed.
   - Launches in **Safe Monitoring Mode** (`safe_mode = true`) on every startup on both OSes — destructive or privileged actions (TuneD / Power Plan switching, `sched_ext` switching, cache/`%TEMP%` cleanup, process termination or priority changes) remain locked until explicitly unlocked for the current session.
   - On Linux, privileged maintenance actions delegate exclusively to `/usr/bin/pkexec` with fixed absolute binary paths (`/usr/bin/paccache`, `/usr/bin/snapper`).

2. **Race-Free Process Signaling & Termination**
   - Protected critical OS processes (`PID <= 2`, own PID, root system PIDs `< 1000`, `systemd`, `kwin_wayland`, `plasmashell`, `dbus-broker`, `polkitd` on Linux; `PID <= 4`, `System`, `csrss.exe`, `wininit.exe`, `lsass.exe`, `services.exe`, `dwm.exe`, `explorer.exe`, etc. on Windows) cannot be terminated or reprioritized.
   - Linux blocks cross-user signaling (`entry.uid == geteuid()`), re-verifies live `/proc/<pid>/stat` start time (`start_ticks`), and uses `pidfd_open` + `pidfd_send_signal` (kernel 5.1+) to prevent PID-reuse TOCTOU races.
   - Windows re-verifies process `creation_time` via `GetProcessTimes` on the opened process handle before calling `TerminateProcess` or `SetPriorityClass`.

3. **No Shell Execution & Strict Input Validation**
   - External tools (`systemctl`, `tuned-adm`, `scxctl`, `kscreen-doctor`, `checkupdates`, `paru`/`yay`, `notify-send`, `wl-copy` on Linux; `powercfg`, `winget`, `systeminfo` on Windows) are invoked with fixed `argv` slices — never through `sh -c` or `cmd /c`.
   - Executables are resolved through `resolve_trusted_bin()` (preferring `/usr/bin`, `/usr/local/bin`, `/bin` on Linux and `System32`/`SysWOW64`/`Windows` on Windows, rejecting relative or world-writable `$PATH` directories).
   - Profiles, scheduler names, display mode IDs, and Start Menu shortcut paths use strict allowlists/validators; all subprocess calls enforce hard timeouts and `CREATE_NO_WINDOW` on Windows.
   - XDG `.desktop` `Exec=` paths are escaped per the freedesktop.org specification and reject control characters; Windows `.lnk` creation passes paths through environment variables rather than interpolated script strings.

4. **Symlink-Safe Private File I/O**
   - Config (`~/.config/cachyboost-rs/settings.json` on Linux, `%APPDATA%\cachyboost-rs\settings.json` on Windows), diagnostic reports, CSV telemetry logs, and storage benchmark files are written in user-private directories with `O_NOFOLLOW` / `create_new(true)` and atomic renames — never predictable paths in shared `/tmp`.

5. **Zero Network Telemetry & Anti-Cheat Safety**
   - The GUI checks public Robux prices and exchange rates every five hours by default. To disable automatic requests, turn off **Auto** on the Robux page or set `"robux_auto": false` in `settings.json` before launch. The manual refresh button and `--update-robux` work independently of this setting.
   - The system curl client makes HTTPS GET requests to fixed URLs on `robloxden.com` and `www.ecb.europa.eu` with redirects disabled. These servers can see normal connection metadata such as the source IP. The app sends no account details, price inputs or system telemetry. It caches only validated amounts, rates and timestamps.
   - Package update checks run on demand via `checkupdates`, `paru`, `yay` or `winget`.
   - The library scanner reads manifests only. A Steam launch rule is explicitly saved per AppID and enabled by installing its launch option. It executes as the user, forwards the original argument vector without a shell and may invoke GameMode, MangoHud or a previously approved TuneD profile. GUI Safe Mode prevents authorizing new TuneD rules. Remove the Steam launch option to revoke automatic use.
   - On Linux a user-private lock serializes TuneD changes. The restore journal is written before application and checked against the current profile before rollback. Recovery after a crash requires an explicit Restore action. If another tool changed the profile, inspect the current configuration before removing a stale journal.
   - Benchmark scores and session summaries are bounded private local JSON files. Exported JSON and CSV files in the home directory are retained until manually removed.

## Reporting a Vulnerability

If you discover a security vulnerability in CachyBoost-RS:

- **Do not** open a public issue with exploit details.
- Report it privately via GitHub Security Advisories (**Security → Advisories → Report a vulnerability**).
- Include steps to reproduce, affected version, OS/kernel/desktop environment, and any suggested fix.
