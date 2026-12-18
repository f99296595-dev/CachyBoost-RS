//! Action dispatch and keyboard/shortcut handling for `GuiApp`.

use std::thread;

use winit::dpi::LogicalSize;
use winit::event::KeyEvent;
use winit::event_loop::ActiveEventLoop;
use winit::keyboard::{Key, NamedKey};
use winit::window::WindowLevel;

use crate::benchmarks::BenchId;
use crate::config::{MIN_WIN_H, MIN_WIN_W};
use crate::desktop::{install_desktop_entry, is_desktop_installed, uninstall_desktop_entry};
use crate::gaming::{build_launch_command, copy_to_clipboard, write_mangohud_preset};
use crate::integrations::{ launch_lact, set_display_mode, switch_scx};
use crate::processes::{aggregate_by_app, group_members, lower_priority_pid, terminate_pid};
use crate::recorder::{inspect_proc_detail, read_hwmon_sensors, TelemetryRecorder};
use crate::system_tools::{build_spec_card, export_diagnostics_report, SystemTopic};
use crate::theme::next_palette;

use super::actions::{Action, WorkerMsg};
use super::palette::{build_palette_items, filter_palette_items};
use super::state::{Page, ProcSortCol, SystemTab};
use super::GuiApp;

impl GuiApp {
    pub(super) fn handle_action(&mut self, action: Action) {
        self.state.search_focused = false;
        if !matches!(
            action,
            Action::ProcCopyPid(_) | Action::ProcTerm | Action::ProcKill | Action::ProcRenice
        ) {
            self.state.proc_ctx_menu = None;
        }

        match action {
            Action::Nav(page) => self.navigate_to(page),
            Action::SelectTheme(id) => {
                self.cfg.theme = id.to_string();
                self.state.fun.note_user_theme(&self.cfg.theme);
                self.save_config();
                #[cfg(windows)]
                self.sync_win32_window_theme();
            }
            Action::SelectSurface(style) => {
                self.cfg.surface_style = style;
                self.state.fun.note_user_surface(style);
                self.save_config();
            }
            Action::SelectCorner(corner) => {
                self.cfg.corner_style = corner;
                self.state.fun.note_user_corner(corner);
                self.save_config();
                #[cfg(windows)]
                self.sync_win32_window_theme();
            }
            Action::ToggleDensity => {
                self.cfg.compact_density = !self.cfg.compact_density;
                self.state.fun.note_user_density(self.cfg.compact_density);
                self.save_config();
            }
            Action::SelectLang(lang) => {
                self.cfg.lang = lang;
                self.state.fun.note_user_lang(lang);
                self.save_config();
            }
            Action::SelectTempUnit(unit) => {
                self.cfg.temp_unit = unit;
                self.state.fun.note_user_temp_unit(unit);
                self.save_config();
                if self.state.page == Page::Diagnostics {
                    self.state.pressure = crate::diagnostics::Pressure::read();
                    self.state.hwmon_sensors = read_hwmon_sensors(unit, &self.frame);
                }
            }
            Action::SelectPollMs(ms) => {
                self.cfg.poll_ms = ms;
                self.state.fun.note_user_poll_ms(ms);
                self.save_config();
            }
            Action::ToggleSafeMode => {
                self.state.preview = None;
                self.cfg.safe_mode = !self.cfg.safe_mode;
                let msg = if self.cfg.safe_mode {
                    self.cfg.tr("Safe Monitoring Mode enabled", "Безопасный режим включён")
                } else {
                    self.cfg.tr("Active controls unlocked for session", "Управление разблокировано на сессию")
                };
                self.set_toast(msg.into());
            }
            Action::ToggleGroupProcs => {
                self.cfg.group_processes = !self.cfg.group_processes;
                self.save_config();
            }
            Action::SortProcs(col) => {
                if self.state.proc_sort_col == col {
                    self.state.proc_sort_desc = !self.state.proc_sort_desc;
                } else {
                    self.state.proc_sort_col = col;
                    self.state.proc_sort_desc = col != ProcSortCol::Name;
                }
            }
            Action::SelectProcPid(pid) => {
                self.state.selected_pid = Some(pid);
                self.state.selected_proc_detail = inspect_proc_detail(pid);
            }
            Action::FocusSearch => self.state.search_focused = true,
            Action::ClearSearch => {
                self.state.search_query.clear();
                self.state.proc_scroll = 0;
            }
            Action::CloseContextMenu => self.state.proc_ctx_menu = None,
            Action::ProcCopyPid(pid) => {
                self.state.proc_ctx_menu = None;
                match copy_to_clipboard(&pid.to_string()) {
                    Ok(()) => self.set_toast(format!("Copied PID {}", pid)),
                    Err(e) => self.set_toast(e),
                }
            }
            Action::ProcTerm | Action::ProcKill | Action::ProcRenice => {
                self.handle_proc_signal(action);
            }
            // Performance & Integrations
            Action::ApplyTuned(prof) => {
                if !self.cfg.safe_mode { self.state.preview = Some(prof); }
            }
            #[cfg(unix)]
            Action::RestoreTuned => {
                if self.cfg.safe_mode { return; }
                self.state.preview = None;
                let tx=self.tx.clone();
                let ok=self.cfg.tr("Profile restored","Профиль восстановлен").to_owned();
                thread::spawn(move || {
                    let msg=crate::boost::linux::Change::begin(None).map(|_|ok).unwrap_or_else(|e|e);
                    let _=tx.send(WorkerMsg::Toast(msg,true));
                });
            }
            Action::ConfirmTuned => {
                if self.cfg.safe_mode { return; }
                let Some(prof)=self.state.preview.take() else { return };
                let tx = self.tx.clone();
                thread::spawn(move || {
                    #[cfg(unix)]
                    let msg=crate::boost::linux::Change::begin(Some(prof)).map(|_|format!("TuneD → {}",prof.tuned_name())).unwrap_or_else(|e|e);
                    #[cfg(windows)]
                    let msg = crate::integrations::apply_tuned_profile(prof).unwrap_or_else(|e| e);
                    let _ = tx.send(WorkerMsg::Toast(msg, true));
                });
            }
            Action::SwitchScx(sched) => {
                let is_readonly_settings = cfg!(windows) && sched.starts_with("win_settings_");
                if self.cfg.safe_mode && !is_readonly_settings {
                    return;
                }
                let tx = self.tx.clone();
                thread::spawn(move || {
                    let msg = switch_scx(&sched).unwrap_or_else(|e| e);
                    let _ = tx.send(WorkerMsg::Toast(msg, !is_readonly_settings));
                });
            }
            Action::SetDisplayMode(output, mode_id) => {
                let tx = self.tx.clone();
                thread::spawn(move || {
                    let msg = set_display_mode(&output, &mode_id).unwrap_or_else(|e| e);
                    let _ = tx.send(WorkerMsg::Toast(msg, true));
                });
            }
            Action::LaunchLact => {
                launch_lact();
                self.set_toast(
                    if cfg!(windows) { "Launched GPU Tool" } else { "Launched LACT" }.into(),
                );
            }
            Action::RefreshIntegrations => {
                self.spawn_probe_integrations();
                self.set_toast(self.cfg.tr("Refreshing status...", "Обновление статуса...").into());
            }
            // Gaming Hub
            Action::RefreshRobux => self.refresh_robux(),
            Action::ToggleRobuxAuto => {
                self.cfg.robux_auto = !self.cfg.robux_auto;
                self.save_config();
            }
            Action::RobuxPack(pack) => self.state.robux.pack = pack,
            Action::AdjustRobuxPrice(delta) => self.state.robux.adjust(delta),
            Action::ToggleGamingGamemode => self.state.gaming_gamemode = !self.state.gaming_gamemode,
            Action::ToggleGamingMangohud => self.state.gaming_mangohud = !self.state.gaming_mangohud,
            Action::ToggleGamingWayland => self.state.gaming_wayland = !self.state.gaming_wayland,
            Action::SelectGamingHudPreset(p) => self.state.gaming_hud_preset = p,
            Action::ApplyGamingMode(mode) => {
                let (gm, mh, hud) = mode.settings();
                self.state.gaming_gamemode = gm;
                self.state.gaming_mangohud = mh;
                self.state.gaming_hud_preset = hud;
                self.set_toast(format!("Preset '{}' loaded", mode.id()));
            }
            Action::CopyLaunchCmd => {
                let cmd = build_launch_command(
                    self.state.gaming_gamemode,
                    self.state.gaming_mangohud,
                    self.state.gaming_hud_preset,
                    self.state.gaming_wayland,
                );
                match copy_to_clipboard(&cmd) {
                    Ok(()) => self.set_toast(
                        self.cfg.tr("Launch options copied!", "Параметры запуска скопированы!").into(),
                    ),
                    Err(e) => self.set_toast(e),
                }
            }
            Action::WriteMangohudConf => match write_mangohud_preset(self.state.gaming_hud_preset) {
                Ok(m) => {
                    self.gaming.mangohud_has_conf = true;
                    self.set_toast(m);
                }
                Err(e) => self.set_toast(e),
            },
            #[cfg(unix)]
            Action::GameRule(a) => {
                if let Err(e)=super::pages::gaming::edit_rule(self,a){self.set_toast(e);}
            }
            Action::RefreshGaming => {
                self.spawn_probe_gaming();
                self.set_toast(
                    self.cfg.tr("Scanning Steam & Gaming tools...", "Сканирование Steam и игр...").into(),
                );
            }
            // System tools
            Action::SystemSubTab(tab) => {
                self.state.sys_tab = tab;
                self.state.sys_scroll = 0;
                self.state.sys_output.clear();
                match tab {
                    SystemTab::Startup => self.spawn_sys_topic(SystemTopic::Startup, true),
                    SystemTab::Snapshots => self.spawn_sys_topic(SystemTopic::Snapshots, true),
                    SystemTab::Updates | SystemTab::Maintenance => {
                        if self.state.sys_busy {
                            // Abandon previous tab's in-flight command so its output can't leak here.
                            self.sys_gen += 1;
                            self.state.sys_busy = false;
                        }
                    }
                }
            }
            Action::SystemRunTopic(topic) => self.spawn_sys_topic(topic, false),
            Action::SystemMaint(act) => {
                self.state.sys_maint_action = act;
                self.spawn_sys_topic(SystemTopic::Maintenance(act), false);
            }
            Action::SystemCleanCachePolkit => {
                if !self.cfg.safe_mode {
                    self.spawn_sys_topic(SystemTopic::CleanCachePolkit, false);
                }
            }
            Action::SystemCopyMaintCmd => {
                let cmd = self.state.sys_maint_action.copy_command();
                match copy_to_clipboard(cmd) {
                    Ok(()) => self.set_toast(format!("Copied: {}", cmd)),
                    Err(e) => self.set_toast(e),
                }
            }
            // Benchmarks & Exports
            Action::RunBench(id) => self.run_benchmarks(vec![id]),
            Action::CancelBench => self.state.cancel.store(true, std::sync::atomic::Ordering::Relaxed),
            Action::Efficiency(id) => self.state.efficiency=id,
            Action::RunBenchAll => self.run_benchmarks(BenchId::ALL.to_vec()),
            Action::ExportBench { csv } => {
                let history = self.state.bench_history.clone();
                let tx = self.tx.clone();
                thread::spawn(move || {
                    let msg = match crate::bench_history::export(&history, csv) {
                        Ok(path) => path.display().to_string(),
                        Err(e) => e,
                    };
                    let _ = tx.send(WorkerMsg::Toast(msg, false));
                });
            }
            Action::CopyBenchResults => self.copy_bench_results(),
            Action::SelectChartWindow(win) => {
                self.cfg.chart_window = win;
                self.state.fun.note_user_chart_window(win);
                self.save_config();
            }
            Action::TogglePauseMonitor => {
                self.state.paused_monitor = self
                    .state
                    .paused_monitor
                    .is_none()
                    .then(|| self.history.clone());
            }
            Action::TogglePauseProcs => self.state.proc_paused = !self.state.proc_paused,
            Action::ToggleMiniHud => self.toggle_mini_hud(),
            Action::MinimizeWindow => {
                self.minimized = true;
                self.surface_size = (0, 0);
                self.last_hovered_hit = None;
                if let Some(w) = &self.window {
                    w.set_minimized(true);
                }
            }
            Action::MiniHudJump(target) => {
                if self.state.mini_hud {
                    self.toggle_mini_hud();
                }
                self.navigate_to(target);
            }
            Action::OverviewChartGroup(g) => self.state.overview_chart_group = g,
            Action::ToggleRecording => self.toggle_recording(),
            Action::ToggleAlerts => {
                self.cfg.alerts_enabled = !self.cfg.alerts_enabled;
                self.save_config();
            }
            Action::CycleTheme => {
                let next = next_palette(&self.cfg.theme);
                self.cfg.theme = next.id.to_string();
                self.state.fun.note_user_theme(&self.cfg.theme);
                self.save_config();
                #[cfg(windows)]
                self.sync_win32_window_theme();
                self.set_toast(format!("Theme: {}", next.label));
            }
            Action::CycleSurface => {
                let next = self.cfg.surface_style.next();
                self.cfg.surface_style = next;
                self.state.fun.note_user_surface(next);
                self.save_config();
                self.set_toast(format!("Surface: {}", next.label()));
            }
            Action::Surprise | Action::UndoSurprise => {
                if action == Action::UndoSurprise && !self.state.fun.can_undo_surprise() {
                    return;
                }
                if action == Action::Surprise {
                    self.state.fun.surprise(&mut self.cfg);
                } else {
                    self.state.fun.undo_surprise(&mut self.cfg);
                }
                self.state.proc_scroll = 0;
                self.state.selected_pid = None;
                self.state.selected_proc_detail = None;
                self.navigate_to(Page::Settings);
                self.save_config();
                #[cfg(windows)]
                self.sync_win32_window_theme();
                self.state.status_toast = None;
                self.toast_until = None;
            }
            Action::ToggleDementiaMode => {
                self.cfg.dementia_mode = !self.cfg.dementia_mode;
                self.state.fun.on_dementia_toggled(&mut self.cfg);
                #[cfg(windows)]
                self.sync_win32_window_theme();
                self.save_config();
                let msg = if self.cfg.dementia_mode {
                    self.cfg.tr(
                        "Dementia Mode ON: wait... what settings did you pick?",
                        "Деменция ВКЛ: подожди... а какие настройки мы ставили?",
                    )
                } else {
                    self.cfg.tr(
                        "Dementia Mode OFF: memory & original settings restored!",
                        "Деменция ВЫКЛ: память и прежние настройки восстановлены!",
                    )
                };
                self.set_toast(msg.into());
            }
            Action::ToggleDopaminePit => {
                self.cfg.dopamine_pit = !self.cfg.dopamine_pit;
                self.state.fun.on_dopamine_toggled(self.cfg.dopamine_pit);
                self.save_config();
                let msg = if self.cfg.dopamine_pit {
                    self.cfg.tr(
                        "Press Ctrl+D when the marker reaches green (35–55%).",
                        "Жми Ctrl+D, когда метка в зелёной зоне (35–55%).",
                    )
                } else {
                    self.cfg.tr(
                        "Dopamine Pit OFF: welcome back to color!",
                        "Дофаминовая яма ВЫКЛ: добро пожаловать обратно в цветной мир!",
                    )
                };
                self.set_toast(msg.into());
            }
            Action::ClaimDopamineHit => {
                if self.cfg.dopamine_pit && !self.state.mini_hud {
                    let center = self.hitboxes.iter().find_map(|(r, a)| {
                        (*a == Action::ClaimDopamineHit)
                            .then_some((r.x + r.w * 0.5, r.y + r.h * 0.5))
                    });
                    let (x, y) = center.unwrap_or((110.0, self.cfg.win_h as f32 - 110.0));
                    self.state.fun.claim_dopamine_hit(x, y);
                }
            }
            Action::ToggleDesktopEntry => {
                if self.desktop_busy {
                    return;
                }
                self.desktop_busy = true;
                let remove = self.state.desktop_installed;
                let tx = self.tx.clone();
                thread::spawn(move || {
                    let res = if remove {
                        uninstall_desktop_entry()
                    } else {
                        install_desktop_entry()
                    };
                    let installed = is_desktop_installed();
                    let _ = tx.send(WorkerMsg::DesktopEntry(
                        installed,
                        res.unwrap_or_else(|e| e),
                    ));
                });
            }
            Action::ExportSpecCard => {
                let txt = build_spec_card(&self.frame, &self.cfg);
                match copy_to_clipboard(&txt) {
                    Ok(()) => self.set_toast(
                        self.cfg
                            .tr("Spec Card copied to clipboard!", "Spec Card скопирована в буфер!")
                            .into(),
                    ),
                    Err(e) => self.set_toast(e),
                }
            }
            Action::ExportDiagReport => match export_diagnostics_report(&self.frame, &self.cfg) {
                Ok(p) => self.set_toast(format!("Saved {}", p.display())),
                Err(e) => self.set_toast(e),
            },
            // Command Palette
            Action::OpenPalette => {
                if !self.integ_loaded {
                    self.spawn_probe_integrations();
                }
                self.state.palette_open = true;
            }
            Action::ClosePalette => self.close_palette(),
            Action::PaletteSelect(idx) => {
                let all = build_palette_items(&self.cfg, &self.integ, self.state.desktop_installed);
                let filtered = filter_palette_items(&all, &self.state.palette_query);
                self.close_palette();
                if let Some(it) = filtered.get(idx) {
                    self.handle_action(it.action.clone());
                }
            }
        }
    }

    fn navigate_to(&mut self, page: Page) {
        if page != Page::Monitor {
            self.state.paused_monitor = None;
        }
        self.state.preview=None;
        #[cfg(unix)]
        if page!=Page::Gaming {self.state.editor=None;}
        #[cfg(unix)]
        if page==Page::Performance {self.state.pending_restore=crate::boost::linux::journal().exists();}
        self.state.page = page;
        match page {
            Page::Processes if self.procs.is_empty() => {
                self.procs = self.proc_scanner.scan();
            }
            Page::Gpu | Page::Performance if !self.integ_loaded => {
                self.spawn_probe_integrations();
            }
            Page::Gaming if !self.gaming_loaded => {
                self.spawn_probe_gaming();
            }
            Page::System if self.state.sys_output.is_empty() && !self.state.sys_busy => {
                self.spawn_sys_topic(SystemTopic::Startup, false);
            }
            Page::Benchmarks => self.state.load_bench_history(),
            Page::Diagnostics => {
                self.state.pressure = crate::diagnostics::Pressure::read();
                self.state.hwmon_sensors = read_hwmon_sensors(self.cfg.temp_unit, &self.frame);
            }
            _ => {}
        }
    }

    fn handle_proc_signal(&mut self, action: Action) {
        self.state.proc_ctx_menu = None;
        if self.cfg.safe_mode {
            self.set_toast(
                self.cfg
                    .tr("Unlock Safe Mode first", "Сначала разблокируйте безопасный режим")
                    .into(),
            );
            return;
        }
        let Some(pid) = self.state.selected_pid else { return };
        let pool = if self.cfg.group_processes {
            aggregate_by_app(&self.procs)
        } else {
            self.procs.clone()
        };
        let Some(entry) = pool.into_iter().find(|e| e.pid == pid) else {
            return;
        };
        if entry.is_protected {
            self.set_toast(format!("Protected system process: {} ({})", entry.name, entry.pid));
            return;
        }

        // In "Group by App" mode, apply the action to every member of the group.
        let members = group_members(&entry, &self.procs);
        let total = members.len();
        let mut ok = 0usize;
        let mut last_msg = String::new();
        for m in &members {
            let res = match action {
                Action::ProcTerm => terminate_pid(m, false),
                Action::ProcKill => terminate_pid(m, true),
                _ => lower_priority_pid(m, 5),
            };
            match res {
                Ok(msg) => {
                    ok += 1;
                    last_msg = msg;
                }
                Err(msg) => last_msg = msg,
            }
        }
        if total > 1 {
            self.set_toast(format!("{}: {}/{} processes", entry.name, ok, total));
        } else {
            self.set_toast(last_msg);
        }
        self.procs = self.proc_scanner.scan();
    }

    fn run_benchmarks(&mut self, tests: Vec<BenchId>) {
        if self.state.bench_running.is_some() || tests.is_empty() {
            return;
        }
        self.state.bench_running = tests.first().copied();
        let profile = self.frame.system.active_profile.clone();
        let cancel=std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        self.state.cancel=cancel.clone();
        let tx = self.tx.clone();
        thread::spawn(move || {
            let last = tests.len() - 1;
            for (i, id) in tests.into_iter().enumerate() {
                if i > 0 && tx.send(WorkerMsg::BenchStep(id)).is_err() {
                    break;
                }
                #[cfg(target_os="linux")]
                let profile=crate::sysfs::read_text_once("/etc/tuned/active_profile").unwrap_or_else(||profile.clone());
                let (result,sensors)=crate::lab::measure(id,&cancel);
                if let Some(mut entry) = crate::bench_history::Entry::from_result(&result, &profile) {
                    entry.sensors=sensors;
                    let history = crate::bench_history::append(entry);
                    let _ = tx.send(WorkerMsg::BenchHistory(history));
                }
                let done=i==last||cancel.load(std::sync::atomic::Ordering::Relaxed);
                if tx.send(WorkerMsg::Bench(result, done)).is_err() || done {
                    break;
                }
            }
        });
    }

    fn copy_bench_results(&mut self) {
        let mut lines = vec![format!("=== CachyBoost-RS Benchmarks ({}) ===", self.frame.cpu.model)];
        for &id in BenchId::ALL {
            if let Some(r) = self.state.bench_results.get(&id) {
                lines.push(format!("{:<12} {:<24} ({})", id.key(), r.score, r.detail));
            } else if let Some(saved) = self.state.bench_history.iter().rev().find(|e| e.id == id) {
                lines.push(format!("{:<12} {:<24} ({})", id.key(), saved.score(), saved.profile));
            }
        }
        match copy_to_clipboard(&lines.join("\n")) {
            Ok(()) => self.set_toast(
                self.cfg
                    .tr("Benchmark results copied!", "Результаты тестов скопированы!")
                    .into(),
            ),
            Err(e) => self.set_toast(e),
        }
    }

    fn toggle_mini_hud(&mut self) {
        self.state.mini_hud = !self.state.mini_hud;
        self.state.palette_open = false;
        self.state.proc_ctx_menu = None;
        self.last_hovered_hit = None;
        self.surface_size = (0, 0);
        let (target_w, target_h) = self.clamped_normal_size();
        if let Some(w) = &self.window {
            if self.minimized || w.is_minimized() == Some(true) {
                w.set_minimized(false);
                self.minimized = false;
                self.occluded = false;
            }
            if self.state.mini_hud {
                self.was_maximized_before_hud = w.is_maximized();
                if self.was_maximized_before_hud {
                    w.set_maximized(false);
                }
                // Lower min size BEFORE removing decorations so Win32 WM_GETMINMAXINFO allows shrinking.
                w.set_min_inner_size(Some(LogicalSize::new(380.0, 96.0)));
                w.set_decorations(false);
                w.set_window_level(WindowLevel::AlwaysOnTop);
                let _ = w.request_inner_size(LogicalSize::new(456.0, 108.0));
            } else {
                w.set_window_level(WindowLevel::Normal);
                w.set_decorations(true);
                w.set_min_inner_size(Some(LogicalSize::new(MIN_WIN_W as f64, MIN_WIN_H as f64)));
                let _ = w.request_inner_size(LogicalSize::new(target_w, target_h));
                if self.was_maximized_before_hud {
                    w.set_maximized(true);
                    self.was_maximized_before_hud = false;
                }
            }
        }
        #[cfg(windows)]
        if !self.state.mini_hud {
            self.sync_win32_window_theme();
        }
        self.request_redraw();
        crate::security::trim_heap();
    }

    fn toggle_recording(&mut self) {
        if let Some(rec) = self.recorder.take() {
            let (path, samples) = rec.stop();
            self.state.recording_secs = None;
            self.set_toast(format!(
                "CSV · {} {} · {}",
                self.cfg.tr("Samples", "Замеров"),
                samples,
                path.display(),
            ));
            return;
        }
        match TelemetryRecorder::start_new() {
            Ok(mut rec) => {
                rec.push(&self.frame);
                self.state.recording_secs = Some(rec.elapsed_secs());
                self.recorder = Some(rec);
                self.set_toast(
                    self.cfg
                        .tr("CSV telemetry recording started", "Запись телеметрии в CSV запущена")
                        .into(),
                );
            }
            Err(e) => self.set_toast(e),
        }
    }

    fn close_palette(&mut self) {
        self.state.palette_open = false;
        self.state.palette_query.clear();
        self.state.palette_selected = 0;
    }

    pub(super) fn handle_keyboard(&mut self, event: &KeyEvent, event_loop: &ActiveEventLoop) {
        if self.modifiers.state().control_key() {
            if let Key::Character(s) = &event.logical_key {
                if !event.repeat && (s.eq_ignore_ascii_case("q") || s == "й") {
                    self.shutdown(event_loop);
                    return;
                }
            }
            if event.repeat || self.handle_ctrl_shortcut(&event.logical_key) {
                return;
            }
        }

        if self.state.palette_open {
            self.handle_palette_key(&event.logical_key);
            self.request_redraw();
            return;
        }

        if self.state.page == Page::Processes && self.state.search_focused {
            self.handle_search_key(&event.logical_key);
            self.request_redraw();
            return;
        }

        match &event.logical_key {
            Key::Named(NamedKey::Escape) => {
                if self.state.proc_ctx_menu.is_some() {
                    self.state.proc_ctx_menu = None;
                } else if self.state.mini_hud {
                    self.toggle_mini_hud();
                    return;
                } else if self.state.status_toast.is_some() {
                    self.state.status_toast = None;
                    self.toast_until = None;
                } else {
                    return;
                }
            }
            Key::Named(NamedKey::Space)
                if self.state.page == Page::Monitor && !self.state.mini_hud && !event.repeat =>
            {
                self.handle_action(Action::TogglePauseMonitor);
            }
            Key::Named(NamedKey::Space) if self.state.page == Page::Processes => {
                self.handle_action(Action::TogglePauseProcs);
            }
            Key::Named(NamedKey::F5) => {
                self.spawn_probe_integrations();
                self.spawn_probe_gaming();
                if self.state.page == Page::Processes {
                    self.procs = self.proc_scanner.scan();
                }
                self.set_toast(self.cfg.tr("Refreshed!", "Обновлено!").into());
            }
            Key::Character(s) => {
                let page = match s.as_str() {
                    "1" => Page::Overview,
                    "2" => Page::Cpu,
                    "3" => Page::Gpu,
                    "4" => Page::Memory,
                    "5" => Page::Storage,
                    "6" => Page::Processes,
                    "7" => Page::Gaming,
                    "8" => Page::Performance,
                    "9" => Page::System,
                    "0" => Page::Settings,
                    _ => return,
                };
                self.handle_action(Action::Nav(page));
            }
            _ => return,
        }
        self.request_redraw();
    }

    fn handle_ctrl_shortcut(&mut self, key: &Key) -> bool {
        let Key::Character(s) = key else {
            return false;
        };
        if s.eq_ignore_ascii_case("k") || s == "л" {
            if !self.state.mini_hud {
                let act = if self.state.palette_open {
                    Action::ClosePalette
                } else {
                    Action::OpenPalette
                };
                self.handle_action(act);
                self.request_redraw();
            }
            return true;
        }
        if s.eq_ignore_ascii_case("m") || s == "ь" {
            self.close_palette();
            self.handle_action(Action::MiniHudJump(Page::Monitor));
            self.request_redraw();
            return true;
        }
        if s.eq_ignore_ascii_case("h") || s == "р" {
            self.handle_action(Action::ToggleMiniHud);
            return true;
        }
        if s.eq_ignore_ascii_case("r") || s == "к" {
            self.handle_action(Action::ToggleRecording);
            self.request_redraw();
            return true;
        }
        if s.eq_ignore_ascii_case("t") || s == "е" {
            self.handle_action(Action::CycleTheme);
            self.request_redraw();
            return true;
        }
        if s.eq_ignore_ascii_case("g") || s == "п" {
            self.handle_action(Action::CycleSurface);
            self.request_redraw();
            return true;
        }
        if (s.eq_ignore_ascii_case("d") || s == "в") && self.cfg.dopamine_pit {
            self.handle_action(Action::ClaimDopamineHit);
            self.request_redraw();
            return true;
        }
        false
    }

    fn handle_palette_key(&mut self, key: &Key) {
        let all = build_palette_items(&self.cfg, &self.integ, self.state.desktop_installed);
        let filtered_len = filter_palette_items(&all, &self.state.palette_query).len();
        match key {
            Key::Named(NamedKey::Escape) => self.close_palette(),
            Key::Named(NamedKey::ArrowDown) => {
                if filtered_len > 0 {
                    self.state.palette_selected =
                        (self.state.palette_selected + 1).min(filtered_len - 1);
                }
            }
            Key::Named(NamedKey::ArrowUp) => {
                self.state.palette_selected = self.state.palette_selected.saturating_sub(1);
            }
            Key::Named(NamedKey::Enter) => {
                let idx = self.state.palette_selected;
                self.handle_action(Action::PaletteSelect(idx));
            }
            Key::Named(NamedKey::Backspace) => {
                self.state.palette_query.pop();
                self.state.palette_selected = 0;
            }
            Key::Character(s) => {
                for ch in s.chars() {
                    if !ch.is_control() && self.state.palette_query.chars().count() < 42 {
                        self.state.palette_query.push(ch);
                    }
                }
                self.state.palette_selected = 0;
            }
            _ => {}
        }
    }

    fn handle_search_key(&mut self, key: &Key) {
        match key {
            Key::Named(NamedKey::Backspace) => {
                self.state.search_query.pop();
                self.state.proc_scroll = 0;
            }
            Key::Named(NamedKey::Escape) => self.state.search_focused = false,
            Key::Character(s) => {
                for ch in s.chars() {
                    if !ch.is_control() && self.state.search_query.chars().count() < 40 {
                        self.state.search_query.push(ch);
                    }
                }
                self.state.proc_scroll = 0;
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::AppConfig;

    #[test]
    fn monitor_pause_leaves_collection_running() {
        let mut app = GuiApp::new(AppConfig::default(), Page::Overview, false);
        assert!(app.handle_ctrl_shortcut(&Key::Character("ь".into())));
        assert_eq!(app.state.page, Page::Monitor);
        app.handle_action(Action::TogglePauseMonitor);
        let before = app.history.cpu_load.len();
        app.frame = app.engine.collect(&mut app.history);
        assert_eq!(app.history.cpu_load.len(), before + 1);
        assert_eq!(
            app.state.paused_monitor.as_ref().unwrap().cpu_load.len(),
            before
        );
        app.handle_action(Action::TogglePauseMonitor);
        assert!(app.state.paused_monitor.is_none());
        app.handle_action(Action::TogglePauseMonitor);
        app.handle_action(Action::Nav(Page::Overview));
        assert!(app.state.paused_monitor.is_none());
    }
}
