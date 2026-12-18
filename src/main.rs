//! CachyBoost-RS — Ultra-low-RAM native HiDPI Linux & Windows Performance Control Center.
//!
//! - Default: native Wayland/X11/Win32 GUI (zero Qt/GTK/Electron/OpenGL/Python)
//! - `--monitor`: live charts and synchronized inspection
//! - `--hud`: compact borderless floating Mini-HUD
//! - `--tui`: ultra-light terminal UI (~2.5 MiB PSS)
//! - `--once`: instant telemetry & footprint snapshot to stdout
//! - `--screenshot <out.png>`: headless GUI render to PNG

#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod bench_history;
mod benchmarks;
mod boost;
mod lab;
#[cfg(unix)]
mod sessions;
mod config;
mod desktop;
mod diagnostics;
mod fun_modes;
mod gaming;
mod gui;
mod integrations;
mod processes;
mod recorder;
mod ring_buffer;
mod robux;
mod security;
mod sysfs;
mod system_tools;
mod telemetry;
mod theme;
mod tui;

use std::env;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use config::AppConfig;
use gui::state::Page;
use ring_buffer::HistoryStore;
use sysfs::{fmt_bytes, fmt_freq, fmt_rate, fmt_temp};
use telemetry::TelemetryEngine;

#[derive(Debug, PartialEq)]
enum CliCommand {
    Help,
    InstallDesktop,
    UninstallDesktop,
    Once,
    Benchmark(benchmarks::BenchId),
    RefreshRobux,
    Tui,
    Gui {
        page: Page,
        mini_hud: bool,
    },
    Screenshot {
        out_path: PathBuf,
        page: Page,
        theme: Option<String>,
        surface: Option<String>,
        scale: f32,
        mini_hud: bool,
    },
}

fn parse_cli(args: &[String]) -> Result<(CliCommand, bool), String> {
    let allow_root = args.iter().any(|a| a == "--allow-root");

    if args.iter().any(|a| a == "-h" || a == "--help") {
        return Ok((CliCommand::Help, allow_root));
    }
    if args.iter().any(|a| a == "--install-desktop") {
        return Ok((CliCommand::InstallDesktop, allow_root));
    }
    if args.iter().any(|a| a == "--uninstall-desktop") {
        return Ok((CliCommand::UninstallDesktop, allow_root));
    }
    if args.iter().any(|a| a=="--benchmark") {
        let key=arg_val(args,"--benchmark").ok_or("Missing benchmark key")?;
        let id=benchmarks::BenchId::ALL.iter().find(|id|id.key()==key).ok_or("Unknown benchmark")?;
        return Ok((CliCommand::Benchmark(*id),false));
    }
    if args.iter().any(|a| a == "--once") {
        return Ok((CliCommand::Once, allow_root));
    }
    if args.iter().any(|a| a == "--update-robux") {
        return Ok((CliCommand::RefreshRobux, allow_root));
    }
    if args.iter().any(|a| a == "--tui") {
        return Ok((CliCommand::Tui, allow_root));
    }

    let mini_hud = args.iter().any(|a| a == "--hud");

    let page = if args.iter().any(|a| a == "--monitor") {
        Page::Monitor
    } else {
        Page::Overview
    };
    if let Some(pos) = args.iter().position(|a| a == "--screenshot") {
        let out = args.get(pos + 1).ok_or_else(|| {
            "Usage: cachyboost-rs --screenshot <out.png> [--page 0..13] [--theme <id>] \
             [--surface <id>] [--hud]"
                .to_string()
        })?;
        let out_path = PathBuf::from(out);
        security::validate_screenshot_path(&out_path)?;
        return Ok((
            CliCommand::Screenshot {
                out_path,
                page: arg_val(args, "--page")
                    .and_then(|s| s.parse::<usize>().ok())
                    .map(Page::from_index)
                    .unwrap_or(page),
                theme: arg_val(args, "--theme"),
                surface: arg_val(args, "--surface"),
                scale: arg_val(args, "--scale")
                    .and_then(|s| s.parse::<f32>().ok())
                    .unwrap_or(2.0),
                mini_hud,
            },
            allow_root,
        ));
    }

    Ok((CliCommand::Gui { page, mini_hud }, allow_root))
}

fn arg_val(args: &[String], flag: &str) -> Option<String> {
    args.iter()
        .position(|a| a == flag)
        .and_then(|i| args.get(i + 1))
        .cloned()
}

#[cfg(windows)]
fn attach_parent_console() {
    use windows_sys::Win32::System::Console::{AttachConsole, ATTACH_PARENT_PROCESS};
    unsafe {
        let _ = AttachConsole(ATTACH_PARENT_PROCESS);
    }
}

fn main() {
    #[cfg(unix)]
    if env::args_os().nth(1).as_deref()==Some(std::ffi::OsStr::new("--steam-session")){
        let code=sessions::launch(env::args_os().skip(2).collect()).unwrap_or_else(|e|{eprintln!("{e}"); 1});
        std::process::exit(code);
    }
    let args: Vec<String> = env::args().skip(1).collect();
    let (cmd, allow_root) = match parse_cli(&args) {
        Ok(parsed) => parsed,
        Err(msg) => {
            #[cfg(windows)]
            attach_parent_console();
            eprintln!("{}", msg);
            std::process::exit(2);
        }
    };

    #[cfg(windows)]
    if !matches!(cmd, CliCommand::Gui { .. }) {
        attach_parent_console();
    }

    if matches!(cmd, CliCommand::Help) {
        print_help();
        return;
    }

    #[cfg(unix)]
    if !allow_root && unsafe { libc::geteuid() } == 0 {
        eprintln!(
            "Refusing to run GUI/monitor as root. \
             Use standard user privileges (or pass --allow-root)."
        );
        std::process::exit(1);
    }
    #[cfg(windows)]
    let _ = allow_root;

    let cfg = AppConfig::load();
    match cmd {
        CliCommand::Help => unreachable!(),
        CliCommand::InstallDesktop => run_or_exit(desktop::install_desktop_entry()),
        CliCommand::UninstallDesktop => run_or_exit(desktop::uninstall_desktop_entry()),
        CliCommand::Once => run_once(&cfg),
        CliCommand::Benchmark(id) => {
            let frame=TelemetryEngine::new().collect(&mut HistoryStore::default());
            let (r,sensors)=lab::measure(id,&std::sync::atomic::AtomicBool::new(false));
            let Some(mut entry)=bench_history::Entry::from_result(&r,&frame.system.active_profile) else {
                eprintln!("{}",r.detail); std::process::exit(1)
            };
            entry.sensors=sensors;
            println!("{} · {} · {:?}",id.key(),r.score,entry.sensors);
            if let Err(e)=bench_history::append(entry) {eprintln!("{e}"); std::process::exit(1)}
        }
        CliCommand::RefreshRobux => run_or_exit(
            robux::refresh()
                .map(|data| format!("Robux prices updated · ECB {}", data.fx_date))
                .map_err(|e| e.message(cfg.lang).to_owned()),
        ),
        CliCommand::Tui => tui::run_tui(cfg),
        CliCommand::Gui { page, mini_hud } => gui::run_gui(cfg, page, mini_hud),
        CliCommand::Screenshot {
            out_path,
            page,
            theme,
            surface,
            scale,
            mini_hud,
        } => {
            if let Err(e) = gui::render_screenshot(
                &out_path,
                cfg,
                page,
                theme.as_deref(),
                surface.as_deref(),
                scale,
                mini_hud,
            ) {
                eprintln!("Screenshot failed: {}", e);
                std::process::exit(1);
            }
            println!("Saved screenshot to {}", out_path.display());
        }
    }
}

fn run_or_exit(res: Result<String, String>) {
    match res {
        Ok(msg) => println!("{}", msg),
        Err(e) => {
            eprintln!("Failed: {}", e);
            std::process::exit(1);
        }
    }
}

fn run_once(cfg: &AppConfig) {
    let mut engine = TelemetryEngine::new();
    let mut history = HistoryStore::default();
    let _ = engine.collect(&mut history);
    std::thread::sleep(Duration::from_millis(120));
    let t0 = Instant::now();
    let f = engine.collect(&mut history);
    let sweep_us = t0.elapsed().as_micros();

    println!(
        "=== CachyBoost-RS Snapshot (sweep: {} us, RSS: {:.2} MiB) ===",
        sweep_us, f.self_rss_mib
    );
    println!(
        "OS:      {} | Kernel: {} | Session: {}",
        f.system.distro, f.system.kernel, f.system.session
    );
    println!(
        "CPU:     {} ({}C/{}T) — {:.1}% @ {} | {} | {} | Sched: {}",
        f.cpu.model,
        f.cpu.physical_cores,
        f.cpu.logical_threads,
        f.cpu.total_load,
        fmt_freq(f.cpu.avg_freq_mhz),
        fmt_temp(f.cpu.temp_c, cfg.temp_unit),
        f.cpu
            .power_w
            .map(|w| format!("{:.1} W", w))
            .unwrap_or_else(|| "N/A".into()),
        f.cpu.sched_ext
    );
    if f.gpu.present {
        println!(
            "GPU:     {} ({}) — {} @ {} | {} | VRAM {} / {} | Mem {} | Power {} | Fan {}",
            f.gpu.model,
            f.gpu.driver,
            f.gpu.load_text(),
            fmt_freq(f.gpu.core_mhz),
            fmt_temp(f.gpu.temp_c, cfg.temp_unit),
            f.gpu
                .vram_used
                .map(fmt_bytes)
                .unwrap_or_else(|| "N/A".into()),
            f.gpu
                .vram_total
                .map(fmt_bytes)
                .unwrap_or_else(|| "N/A".into()),
            fmt_freq(f.gpu.mem_mhz),
            f.gpu
                .power_w
                .map_or_else(|| "N/A".into(), |w| format!("{w:.1} W")),
            f.gpu.fan_text(),
        );
    }
    let swap_lbl = if cfg!(windows) { "Pagefile" } else { "Swap" };
    println!(
        "Memory:  {} / {} ({:.1}%) | {} {} / {} ({:.1}%)",
        fmt_bytes(f.mem.used),
        fmt_bytes(f.mem.total),
        f.mem.percent_used,
        swap_lbl,
        fmt_bytes(f.mem.swap_used),
        fmt_bytes(f.mem.swap_total),
        f.mem.swap_pct,
    );
    let root_lbl = if cfg!(windows) { "System" } else { "/" };
    println!(
        "Storage: {} {:.1}% ({} / {}) | R {} | W {}",
        root_lbl,
        f.storage.root_pct,
        fmt_bytes(f.storage.root_used),
        fmt_bytes(f.storage.root_total),
        fmt_rate(f.storage.total_read_bps),
        fmt_rate(f.storage.total_write_bps),
    );
    println!(
        "Network: {} ({}) | ↓ {} | ↑ {}",
        f.net.primary_iface,
        f.net.ipv4,
        fmt_rate(f.net.rx_bps),
        fmt_rate(f.net.tx_bps),
    );
}

fn print_help() {
    let desk_desc = if cfg!(windows) {
        "Install/remove Windows Start Menu shortcut"
    } else {
        "Install/remove KDE/XDG app menu icon & launcher"
    };
    println!(
        "CachyBoost-RS — Native HiDPI Rust Performance Control Center (Linux & Windows)\n\
         \n\
         USAGE:\n\
           cachyboost-rs                       Launch native HiDPI Retina GUI\n\
           cachyboost-rs --monitor             Open Live monitor (Ctrl+M, Space to pause)\n\
           cachyboost-rs --hud                 Launch compact borderless Floating Mini-HUD\n\
           cachyboost-rs --tui                 Launch ultra-light terminal UI (~2.5 MiB PSS)\n\
           cachyboost-rs --update-robux        Refresh the Robux price cache and exit\n\
           cachyboost-rs --benchmark <key>     cpu_1t, cpu_mt, mem_stream, latency, storage, gpu (Linux)\n\
           cachyboost-rs --once                Print single live telemetry snapshot & exit\n\
           cachyboost-rs --install-desktop     {desk_desc}\n\
           cachyboost-rs --uninstall-desktop   Remove desktop/Start Menu shortcut\n\
           cachyboost-rs --screenshot <file>   Render GUI frame offscreen to PNG\n\
             [--page 0..13] [--theme <id>] [--surface classic|liquid_glass|flat_minimal] [--hud]\n"
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gaming::HudPreset;
    use crate::gui::palette::{build_palette_items, filter_palette_items};
    use crate::processes::{aggregate_by_app, group_members, is_protected, terminate_pid, ProcEntry};
    use crate::ring_buffer::RingChannel;
    #[cfg(unix)]
    use crate::security::{resolve_trusted_bin, run_cmd_timeout};
    use crate::security::{
        escape_desktop_exec, is_safe_ident, validate_kscreen_token, validate_scx_name,
        validate_screenshot_path, validate_tuned_profile,
    };
    use std::path::Path;

    #[test]
    fn ring_channel_wraparound_and_stats() {
        let mut ch = RingChannel::new();
        let cap = ring_buffer::HISTORY_CAP;
        for i in 0..cap + 50 {
            ch.push(i as f32);
        }
        assert_eq!(ch.len(), cap);
        assert_eq!(ch.get(0), 50.0);
        assert_eq!(ch.get(cap - 1), cap as f32 + 49.0);
        let (mn, avg, mx) = ch.stats(10).unwrap();
        assert_eq!(mn, cap as f32 + 40.0);
        assert_eq!(mx, cap as f32 + 49.0);
        assert!((avg - (cap as f32 + 44.5)).abs() < 0.01);
    }

    #[test]
    fn process_grouping_and_protection() {
        #[cfg(unix)]
        {
            assert!(is_protected(1, "systemd", "root"));
            assert!(is_protected(500, "kwin_wayland", "user"));
            assert!(!is_protected(99999, "firefox", "user"));
        }
        #[cfg(windows)]
        {
            assert!(is_protected(4, "System", "SYSTEM"));
            assert!(is_protected(500, "csrss.exe", "SYSTEM"));
            assert!(!is_protected(99999, "notepad.exe", "user"));
        }

        let sample = vec![
            ProcEntry {
                pid: 1001,
                uid: 1000,
                start_ticks: 100,
                name: "firefox".into(),
                user: "u".into(),
                status: "running",
                cpu_pct: 5.0,
                rss_bytes: 100_000,
                mem_pct: 1.0,
                threads: 4,
                nice: 0,
                is_protected: false,
                group_count: 1,
            },
            ProcEntry {
                pid: 1002,
                uid: 1000,
                start_ticks: 105,
                name: "firefox".into(),
                user: "u".into(),
                status: "sleeping",
                cpu_pct: 2.5,
                rss_bytes: 200_000,
                mem_pct: 2.0,
                threads: 6,
                nice: 0,
                is_protected: false,
                group_count: 1,
            },
        ];
        let g = aggregate_by_app(&sample);
        assert_eq!(g.len(), 1);
        assert_eq!(g[0].name, "firefox (2)");
        assert_eq!(g[0].rss_bytes, 300_000);
        assert_eq!(g[0].threads, 10);
        assert_eq!(g[0].status, "running");
    }

    #[test]
    fn kscreen_parser_picks_output_name_not_mode_name() {
        let json = r#"{
            "outputs": [{
                "connected": true,
                "currentModeId": "1",
                "enabled": true,
                "modes": [
                    {"id": "1", "name": "3200x2000@90", "refreshRate": 90, "size": {"height": 2000, "width": 3200}},
                    {"id": "2", "name": "3200x2000@60", "refreshRate": 60, "size": {"height": 2000, "width": 3200}}
                ],
                "name": "eDP-1"
            }]
        }"#;
        let info = crate::integrations::parse_kscreen_primary_pub(json).unwrap();
        assert_eq!(info.name, "eDP-1");
        assert_eq!(info.width, 3200);
        assert_eq!(info.height, 2000);
        assert_eq!(info.modes.len(), 2);
    }

    #[test]
    fn gaming_launch_builder_and_palette_filter() {
        let cmd = crate::gaming::build_launch_command(true, true, HudPreset::FpsOnly, true);
        #[cfg(unix)]
        assert_eq!(
            cmd,
            "PROTON_ENABLE_WAYLAND=1 MANGOHUD_CONFIG=fps_only,no_display=0 gamemoderun mangohud %command%"
        );
        #[cfg(windows)]
        assert_eq!(cmd, "-novid -high -dx12 +cl_showfps 1");
        let cfg = AppConfig::default();
        let integ = crate::integrations::SystemIntegrations::default();
        let all = build_palette_items(&cfg, &integ, false);
        let hits = filter_palette_items(&all, "liquid glass");
        assert!(hits.iter().any(|h| h.label == "Surface: Liquid Glass"));
        assert!(desktop::build_window_icon().is_some());

        let me = recorder::inspect_proc_detail(std::process::id() as i32).unwrap();
        assert_eq!(me.pid, std::process::id() as i32);
        assert!(!me.cmdline.is_empty());
    }

    #[test]
    fn security_validators_block_injections_and_unsafe_pids() {
        assert_eq!(validate_tuned_profile("gaming").unwrap(), "latency-performance");
        assert!(validate_tuned_profile("--help").is_err());
        assert!(validate_tuned_profile("balanced; rm -rf /").is_err());

        assert_eq!(validate_scx_name("lavd").unwrap(), "lavd");
        assert!(validate_scx_name("-bad").is_err());
        assert!(validate_scx_name("bpfland;id").is_err());

        assert_eq!(validate_kscreen_token("eDP-1").unwrap(), "eDP-1");
        assert!(validate_kscreen_token("--output").is_err());
        assert!(validate_kscreen_token("eDP-1 output.HDMI.disable").is_err());

        assert_eq!(
            escape_desktop_exec("/opt/app$1%2/bin").unwrap(),
            r#"/opt/app\\$1%%2/bin"#
        );
        assert_eq!(escape_desktop_exec(r"/opt/a\b").unwrap(), r"/opt/a\\\\b");
        assert!(escape_desktop_exec("/tmp/bad\nExec=evil").is_err());

        assert!(is_safe_ident("cachyos_cyan"));
        assert!(!is_safe_ident("cyan\",\"evil\":true"));

        assert!(validate_screenshot_path(Path::new("/tmp/out.png")).is_ok());
        assert!(validate_screenshot_path(Path::new("/tmp/out.sh")).is_err());

        let neg = ProcEntry {
            pid: -1,
            uid: 1000,
            start_ticks: 1,
            name: "bad".into(),
            user: "u".into(),
            status: "running",
            cpu_pct: 0.0,
            rss_bytes: 0,
            mem_pct: 0.0,
            threads: 1,
            nice: 0,
            is_protected: false,
            group_count: 1,
        };
        assert!(terminate_pid(&neg, true).is_err());
    }

    #[test]
    fn audit_regressions_multimonitor_utf8_mounts_and_bounds() {
        let mut ch = RingChannel::new();
        assert!(ch.get(0).is_nan());
        ch.push(42.0);
        assert_eq!(ch.get(0), 42.0);
        assert!(ch.get(1).is_nan());
        assert!(ch.get(999).is_nan());

        let multi_json = r#"{
            "outputs": [
                {
                    "connected": false,
                    "currentModeId": "",
                    "enabled": false,
                    "modes": [],
                    "name": "HDMI-A-1"
                },
                {
                    "connected": true,
                    "currentModeId": "10",
                    "description": "Встроенный экран ноутбука — Кириллица {тест} [ok]",
                    "enabled": true,
                    "modes": [
                        {"id": "10", "name": "2560x1600@90Гц — Основной режим", "refreshRate": 90.02, "size": {"height": 1600, "width": 2560}},
                        {"id": "11", "name": "2560x1600@60Гц — Экономия заряда", "refreshRate": 60.00, "size": {"height": 1600, "width": 2560}}
                    ],
                    "name": "eDP-1"
                }
            ]
        }"#;
        let info = crate::integrations::parse_kscreen_primary_pub(multi_json)
            .expect("should skip disconnected HDMI-A-1 and parse active eDP-1");
        assert_eq!(info.name, "eDP-1");
        assert_eq!(info.current_mode_id, "10");
        assert_eq!(info.width, 2560);
        assert_eq!(info.height, 1600);
        assert_eq!(info.modes.len(), 2);

        #[cfg(unix)]
        {
            assert_eq!(
                telemetry::unescape_mount_path(r"/run/media/user/My\040USB\134Drive\011Tab"),
                "/run/media/user/My USB\\Drive\tTab"
            );
            assert_eq!(
                telemetry::unescape_mount_path(r"/mnt/literal\134040folder"),
                r"/mnt/literal\040folder"
            );
        }

        let procs = vec![
            ProcEntry {
                pid: 4000,
                uid: 1000,
                start_ticks: 10,
                name: "helper".into(),
                user: "u".into(),
                status: "running",
                cpu_pct: 1.0,
                rss_bytes: 1024,
                mem_pct: 0.1,
                threads: 1,
                nice: 0,
                is_protected: false,
                group_count: 1,
            },
            ProcEntry {
                pid: 4001,
                uid: 0,
                start_ticks: 12,
                name: "helper".into(),
                user: "root".into(),
                status: "sleeping",
                cpu_pct: 0.0,
                rss_bytes: 1024,
                mem_pct: 0.1,
                threads: 1,
                nice: 0,
                is_protected: true,
                group_count: 1,
            },
        ];
        let grouped = aggregate_by_app(&procs);
        assert_eq!(grouped.len(), 1);
        assert!(grouped[0].is_protected);

        let members = group_members(&grouped[0], &procs);
        assert_eq!(members.len(), 2);
    }

    #[cfg(unix)]
    #[test]
    fn run_cmd_timeout_drains_large_output_without_deadlock() {
        let Some(head) = resolve_trusted_bin("head") else {
            return;
        };
        let t0 = Instant::now();
        let out = run_cmd_timeout(&head, &["-c", "1048576", "/dev/zero"], Duration::from_secs(5))
            .expect("must not time out");
        assert!(out.status.success());
        assert_eq!(out.stdout.len(), 1_048_576);
        assert!(t0.elapsed() < Duration::from_secs(3));
    }

    #[test]
    fn kscreen_prefers_primary_output_by_priority() {
        let json = r#"{"outputs": [
            {"connected": true, "currentModeId": "1", "enabled": true,
             "modes": [{"id": "1", "name": "1920x1080@60", "refreshRate": 60, "size": {"height": 1080, "width": 1920}}],
             "name": "HDMI-A-1", "priority": 2, "size": {"height": 1080, "width": 1920}},
            {"connected": true, "currentModeId": "7", "enabled": true,
             "modes": [{"id": "7", "name": "2560x1600@165", "refreshRate": 165, "size": {"height": 1600, "width": 2560}}],
             "name": "eDP-1", "priority": 1, "size": {"height": 1600, "width": 2560}}
        ]}"#;
        let info = crate::integrations::parse_kscreen_primary_pub(json).unwrap();
        assert_eq!(info.name, "eDP-1");
        assert_eq!(info.current_mode_id, "7");
    }

    #[test]
    fn monitor_shortcuts_and_stable_screenshot_indices() {
        let (cmd, _) = parse_cli(&["--monitor".into()]).unwrap();
        assert_eq!(
            cmd,
            CliCommand::Gui {
                page: Page::Monitor,
                mini_hud: false,
            }
        );
        assert_eq!(Page::navigation()[1], Page::Monitor);
        assert_eq!(Page::from_index(11), Page::Settings);
        assert_eq!(Page::from_index(12), Page::Monitor);
        let all = build_palette_items(&AppConfig::default(), &Default::default(), false);
        for query in ["live monitor", "монитор"] {
            assert!(filter_palette_items(&all, query)
                .iter()
                .any(|item| item.action == gui::actions::Action::Nav(Page::Monitor)));
        }
    }

    #[test]
    fn cli_parser_and_page_indices() {
        for (i, page) in Page::ALL.iter().enumerate() {
            assert_eq!(Page::from_index(i), *page);
        }

        let (cmd, root) = parse_cli(&["--hud".into()]).unwrap();
        assert_eq!(
            cmd,
            CliCommand::Gui {
                page: Page::Overview,
                mini_hud: true,
            }
        );
        assert!(!root);

        let (cmd, root) = parse_cli(&["--once".into(), "--allow-root".into()]).unwrap();
        assert_eq!(cmd, CliCommand::Once);
        assert!(root);

        assert!(parse_cli(&["--screenshot".into()]).is_err());
        assert!(parse_cli(&["--screenshot".into(), "/tmp/bad.sh".into()]).is_err());
    }

    #[test]
    fn rapid_atomic_writes_overwrite_cleanly() {
        let dir = env::temp_dir().join(format!("cachyboost_atomic_test_{}", std::process::id()));
        let target = dir.join("settings.json");
        for i in 0..20 {
            let body = format!("{{\"iter\": {i}}}\n");
            security::write_private_file_atomic(&target, body.as_bytes())
                .expect("atomic overwrite should never collide");
        }
        let final_txt = std::fs::read_to_string(&target).expect("read final file");
        assert_eq!(final_txt, "{\"iter\": 19}\n");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
