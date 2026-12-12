//! Native Rust Wayland/X11 GUI (winit 0.30 + softbuffer + tiny-skia + fontdue).
//! Zero Qt/GTK/OpenGL/Python; true native HiDPI Retina rendering & offscreen PNG screenshots.

pub(crate) mod actions;
mod backdrop;
pub(crate) mod canvas;
mod charts;
pub(crate) mod chrome;
mod dispatch;
mod fonts;
mod icons;
pub mod pages;
pub mod palette;
pub mod state;

use std::num::NonZeroU32;
use std::path::Path;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use softbuffer::{Context, Surface};
use tiny_skia::{Pixmap, PixmapMut};
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::{ElementState, Modifiers, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
#[cfg(unix)]
use winit::platform::wayland::WindowAttributesExtWayland;
#[cfg(unix)]
use winit::platform::x11::WindowAttributesExtX11;
use winit::window::{Window, WindowId, WindowLevel};

use crate::config::{AppConfig, SurfaceStyle};
use crate::desktop::build_window_icon;
use crate::fun_modes::{apply_dopamine_postprocess, render_dopamine_overlay, FunModesState};
use crate::gaming::{probe_gaming_ecosystem, GamingEcosystem};
use crate::integrations::{probe_integrations, SystemIntegrations};
use crate::processes::{ProcEntry, ProcessScanner};
use crate::recorder::{inspect_proc_detail, read_hwmon_sensors, AlertMonitor, TelemetryRecorder};
use crate::ring_buffer::HistoryStore;
use crate::robux;
use crate::system_tools::{inspect_startup, SystemTopic};
use crate::telemetry::{TelemetryEngine, TelemetryFrame};
use crate::theme::get_palette;

use self::actions::{Action, WorkerMsg};
use self::backdrop::{swap_rb_in_place, GlassBackdrop};
use self::canvas::{UiCanvas, UiRect};
use self::fonts::FontAtlas;
use self::pages::render_app;
use self::state::{AppUiState, Page, ProcContextMenu, RenderCtx};

pub fn render_screenshot(
    out_path: &Path,
    mut cfg: AppConfig,
    page: Page,
    theme_override: Option<&str>,
    surface_override: Option<&str>,
    scale: f32,
    mini_hud: bool,
) -> Result<(), String> {
    if let Some(t) = theme_override {
        cfg.theme = t.to_string();
    }
    if let Some(s) = surface_override.and_then(SurfaceStyle::parse) {
        cfg.surface_style = s;
    }

    let mut engine = TelemetryEngine::new();
    let mut history = HistoryStore::default();
    let mut proc_scanner = (page == Page::Processes && !mini_hud).then(ProcessScanner::new);

    let mut frame = engine.collect(&mut history);
    if let Some(scanner) = &mut proc_scanner {
        let _ = scanner.scan();
    }
    for _ in 0..8 {
        thread::sleep(Duration::from_millis(55));
        frame = engine.collect(&mut history);
    }
    let procs = proc_scanner
        .map(|mut scanner| scanner.scan())
        .unwrap_or_default();
    let integ = if !mini_hud && matches!(page, Page::Performance | Page::Gpu) {
        probe_integrations()
    } else {
        SystemIntegrations::default()
    };
    let gaming = if !mini_hud && page == Page::Gaming {
        probe_gaming_ecosystem()
    } else {
        GamingEcosystem::default()
    };

    let mut state = AppUiState {
        page,
        mini_hud,
        fun: FunModesState::from_config(&cfg),
        ..AppUiState::default()
    };
    if page == Page::Robux {
        state.robux.feed.load();
    }
    if page == Page::System {
        state.sys_output = inspect_startup(cfg.lang);
    }
    if page == Page::Diagnostics {
        state.hwmon_sensors = read_hwmon_sensors(cfg.temp_unit, &frame);
    }
    if page == Page::Processes {
        if let Some(first) = procs.iter().max_by_key(|p| p.rss_bytes) {
            state.selected_pid = Some(first.pid);
            state.selected_proc_detail = inspect_proc_detail(first.pid);
        }
    }

    let sf = scale.clamp(1.0, 2.5);
    let (lw, lh) = if mini_hud { (456.0, 108.0) } else { (1280.0, 800.0) };
    let w = (lw * sf).round() as u32;
    let h = (lh * sf).round() as u32;
    let mut pixmap = Pixmap::new(w, h).ok_or("Failed to allocate pixmap")?;
    let mut fonts = FontAtlas::load_system();
    let mut backdrop = GlassBackdrop::default();
    let mut hitboxes = Vec::with_capacity(160);
    let mut chart_rects = Vec::with_capacity(9);

    let palette = get_palette(&cfg.theme);
    {
        let mut pm = pixmap.as_mut();
        backdrop.render_into(&mut pm, palette, cfg.surface_style.is_glass());
        let mut canvas = UiCanvas {
            pixmap: pm,
            scale: sf,
            fonts: &mut fonts,
            palette,
            surface_style: cfg.surface_style,
            corner_style: cfg.corner_style,
            mouse_x: -100.0,
            mouse_y: -100.0,
            hitboxes: &mut hitboxes,
            chart_rects: &mut chart_rects,
        };
        let ctx = RenderCtx {
            cfg: &cfg,
            frame: &frame,
            history: &history,
            procs: &procs,
            integ: &integ,
            gaming: &gaming,
        };
        render_app(&mut canvas, &mut state, &ctx);
    }

    if cfg.dopamine_pit && !mini_hud {
        apply_dopamine_postprocess(pixmap.data_mut(), w, h, state.fun.dopamine_level);
        let mut over = UiCanvas {
            pixmap: pixmap.as_mut(),
            scale: sf,
            fonts: &mut fonts,
            palette,
            surface_style: cfg.surface_style,
            corner_style: cfg.corner_style,
            mouse_x: -100.0,
            mouse_y: -100.0,
            hitboxes: &mut hitboxes,
            chart_rects: &mut chart_rects,
        };
        render_dopamine_overlay(&mut over, &state, cfg.lang);
    }

    swap_rb_in_place(pixmap.data_mut());
    pixmap.save_png(out_path).map_err(|e| e.to_string())
}

pub(super) struct GuiApp {
    pub(super) cfg: AppConfig,
    pub(super) state: AppUiState,
    engine: TelemetryEngine,
    history: HistoryStore,
    pub(super) frame: TelemetryFrame,
    pub(super) proc_scanner: ProcessScanner,
    pub(super) procs: Vec<ProcEntry>,
    pub(super) integ: SystemIntegrations,
    pub(super) integ_loaded: bool,
    integ_gen: u64,
    pub(super) gaming: GamingEcosystem,
    pub(super) gaming_loaded: bool,
    gaming_gen: u64,
    pub(super) sys_gen: u64,
    pub(super) recorder: Option<TelemetryRecorder>,
    alerts: AlertMonitor,
    win_size_dirty: bool,

    fonts: FontAtlas,
    backdrop: GlassBackdrop,
    hitboxes: Vec<(UiRect, Action)>,
    chart_rects: Vec<UiRect>,
    pub(super) last_hovered_hit: Option<usize>,
    was_in_chart: bool,
    last_hover_redraw: Instant,
    surface_size: (u32, u32),
    occluded: bool,
    mouse_x: f32,
    mouse_y: f32,
    pub(super) modifiers: Modifiers,
    last_tick: Instant,
    toast_until: Option<Instant>,

    pub(super) tx: Sender<WorkerMsg>,
    rx: Receiver<WorkerMsg>,

    pub(super) window: Option<Arc<Window>>,
    _context: Option<Context<Arc<Window>>>,
    surface: Option<Surface<Arc<Window>, Arc<Window>>>,
}

impl GuiApp {
    fn new(cfg: AppConfig, page: Page, start_hud: bool) -> Self {
        let mut engine = TelemetryEngine::new();
        let mut history = HistoryStore::default();
        let frame = engine.collect(&mut history);
        let (tx, rx) = mpsc::channel();
        let fonts = FontAtlas::load_system();
        let mut state = AppUiState {
            page,
            mini_hud: start_hud,
            fun: FunModesState::from_config(&cfg),
            ..AppUiState::default()
        };
        state.robux.feed.load();
        Self {
            cfg,
            state,
            engine,
            history,
            frame,
            proc_scanner: ProcessScanner::new(),
            procs: Vec::new(),
            integ: SystemIntegrations::default(),
            integ_loaded: false,
            integ_gen: 0,
            gaming: GamingEcosystem::default(),
            gaming_loaded: false,
            gaming_gen: 0,
            sys_gen: 0,
            recorder: None,
            alerts: AlertMonitor::default(),
            win_size_dirty: false,
            fonts,
            backdrop: GlassBackdrop::default(),
            hitboxes: Vec::with_capacity(200),
            chart_rects: Vec::with_capacity(9),
            last_hovered_hit: None,
            was_in_chart: false,
            last_hover_redraw: Instant::now(),
            surface_size: (0, 0),
            occluded: false,
            mouse_x: -100.0,
            mouse_y: -100.0,
            modifiers: Modifiers::default(),
            last_tick: Instant::now(),
            toast_until: None,
            tx,
            rx,
            window: None,
            _context: None,
            surface: None,
        }
    }

    pub(super) fn request_redraw(&self) {
        if let Some(w) = &self.window {
            w.request_redraw();
        }
    }

    #[cfg(windows)]
    pub(super) fn sync_win32_window_theme(&self) {
        use std::ffi::c_void;
        use std::mem::size_of;
        use windows_sys::Win32::Foundation::HWND;
        use windows_sys::Win32::Graphics::Dwm::{
            DwmSetWindowAttribute, DWMWCP_DONOTROUND, DWMWCP_ROUND, DWMWA_BORDER_COLOR,
            DWMWA_CAPTION_COLOR, DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE,
        };
        use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};

        let Some(window) = &self.window else { return };
        let Ok(handle) = window.window_handle() else { return };
        let RawWindowHandle::Win32(win32) = handle.as_raw() else {
            return;
        };
        let hwnd = win32.hwnd.get() as HWND;
        let p = get_palette(&self.cfg.theme);

        // Dark mode titlebar for dark themes, light titlebar for light themes
        let lum = (p.bg_main.0 as u32 * 299 + p.bg_main.1 as u32 * 587 + p.bg_main.2 as u32 * 114)
            / 1000;
        let dark: i32 = if lum < 128 { 1 } else { 0 };
        // Win32 COLORREF is 0x00BBGGRR
        let caption_rgb: u32 =
            ((p.bg_sidebar.2 as u32) << 16) | ((p.bg_sidebar.1 as u32) << 8) | (p.bg_sidebar.0 as u32);
        let border_rgb: u32 =
            ((p.border.2 as u32) << 16) | ((p.border.1 as u32) << 8) | (p.border.0 as u32);
        let corner_pref: i32 = match self.cfg.corner_style {
            crate::config::CornerStyle::Rounded => DWMWCP_ROUND,
            crate::config::CornerStyle::Sharp => DWMWCP_DONOTROUND,
        };

        unsafe {
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_USE_IMMERSIVE_DARK_MODE as u32,
                &dark as *const i32 as *const c_void,
                size_of::<i32>() as u32,
            );
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_CAPTION_COLOR as u32,
                &caption_rgb as *const u32 as *const c_void,
                size_of::<u32>() as u32,
            );
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_BORDER_COLOR as u32,
                &border_rgb as *const u32 as *const c_void,
                size_of::<u32>() as u32,
            );
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_WINDOW_CORNER_PREFERENCE as u32,
                &corner_pref as *const i32 as *const c_void,
                size_of::<i32>() as u32,
            );
        }
    }

    pub(super) fn spawn_probe_integrations(&mut self) {
        self.integ_loaded = true;
        self.integ_gen += 1;
        let gen = self.integ_gen;
        let tx = self.tx.clone();
        thread::spawn(move || {
            let _ = tx.send(WorkerMsg::Integrations(gen, probe_integrations()));
        });
    }

    fn refresh_robux(&mut self) {
        if self.state.robux.feed.busy {
            return;
        }
        self.state.robux.feed.busy = true;
        let tx = self.tx.clone();
        thread::spawn(move || {
            let _ = tx.send(WorkerMsg::Robux(robux::refresh()));
        });
    }

    pub(super) fn spawn_probe_gaming(&mut self) {
        self.gaming_loaded = true;
        self.gaming_gen += 1;
        let gen = self.gaming_gen;
        let tx = self.tx.clone();
        thread::spawn(move || {
            let _ = tx.send(WorkerMsg::Gaming(gen, probe_gaming_ecosystem()));
        });
    }

    /// Run a System-page inspection in the background. When `force` is true (e.g. tab switch),
    /// any still-running inspection is superseded so its late output cannot overwrite the new tab.
    pub(super) fn spawn_sys_topic(&mut self, topic: SystemTopic, force: bool) {
        if self.state.sys_busy && !force {
            return;
        }
        self.state.sys_busy = true;
        self.state.sys_scroll = 0;
        self.sys_gen += 1;
        let gen = self.sys_gen;
        let lang = self.cfg.lang;
        let tx = self.tx.clone();
        thread::spawn(move || {
            let _ = tx.send(WorkerMsg::SysOutput(gen, topic.run(lang)));
        });
    }

    pub(super) fn set_toast(&mut self, msg: String) {
        self.state.status_toast = Some(msg);
        self.toast_until = Some(Instant::now() + Duration::from_secs(4));
    }

    fn poll_workers(&mut self) -> bool {
        let mut changed = false;
        while let Ok(msg) = self.rx.try_recv() {
            changed = true;
            match msg {
                WorkerMsg::Robux(result) => self.state.robux.feed.finish(result, robux::now_secs()),
                WorkerMsg::Integrations(gen, info) if gen == self.integ_gen => self.integ = info,
                WorkerMsg::Gaming(gen, eco) if gen == self.gaming_gen => self.gaming = eco,
                WorkerMsg::SysOutput(gen, txt) if gen == self.sys_gen => {
                    self.state.sys_busy = false;
                    self.state.sys_output = txt;
                }
                WorkerMsg::BenchStep(id) => self.state.bench_running = Some(id),
                WorkerMsg::Bench(res, done) => {
                    if done {
                        self.state.bench_running = None;
                        self.set_toast(format!("{}: {}", res.id.key(), res.score));
                    }
                    self.state.bench_results.insert(res.id, res);
                }
                WorkerMsg::Toast(txt, refresh) => {
                    self.set_toast(txt);
                    if refresh {
                        self.spawn_probe_integrations();
                    }
                }
                _ => {}
            }
        }
        if self.toast_until.is_some_and(|until| Instant::now() >= until) {
            self.toast_until = None;
            self.state.status_toast = None;
            changed = true;
        }
        changed
    }

    fn redraw(&mut self) {
        let Some(window) = self.window.as_ref() else { return };
        let Some(surface) = self.surface.as_mut() else { return };

        let phys = window.inner_size();
        let (pw, ph) = (phys.width, phys.height);
        if pw <= 1 || ph <= 1 {
            return;
        }
        let sf = (window.scale_factor() as f32).clamp(1.0, 3.0);

        if (pw, ph) != self.surface_size {
            let (Some(nw), Some(nh)) = (NonZeroU32::new(pw), NonZeroU32::new(ph)) else {
                return;
            };
            if surface.resize(nw, nh).is_err() {
                return;
            }
            self.surface_size = (pw, ph);
        }

        let Ok(mut buffer) = surface.buffer_mut() else { return };
        if buffer.len() < (pw as usize) * (ph as usize) {
            return;
        }

        // Zero-copy direct BGRA render into softbuffer's XRGB8888 surface.
        let buf_bytes: &mut [u8] = unsafe {
            std::slice::from_raw_parts_mut(
                buffer.as_mut_ptr() as *mut u8,
                (pw as usize) * (ph as usize) * 4,
            )
        };
        let Some(mut pm) = PixmapMut::from_bytes(buf_bytes, pw, ph) else {
            return;
        };

        let palette = get_palette(&self.cfg.theme);
        self.backdrop
            .render_into(&mut pm, palette, self.cfg.surface_style.is_glass());
        self.hitboxes.clear();
        self.chart_rects.clear();

        {
            let mut canvas = UiCanvas {
                pixmap: pm,
                scale: sf,
                fonts: &mut self.fonts,
                palette,
                surface_style: self.cfg.surface_style,
                corner_style: self.cfg.corner_style,
                mouse_x: self.mouse_x,
                mouse_y: self.mouse_y,
                hitboxes: &mut self.hitboxes,
                chart_rects: &mut self.chart_rects,
            };
            let ctx = RenderCtx {
                cfg: &self.cfg,
                frame: &self.frame,
                history: &self.history,
                procs: &self.procs,
                integ: &self.integ,
                gaming: &self.gaming,
            };
            render_app(&mut canvas, &mut self.state, &ctx);
        }

        if self.cfg.dopamine_pit && !self.state.mini_hud {
            apply_dopamine_postprocess(buf_bytes, pw, ph, self.state.fun.dopamine_level);
            if let Some(pm_over) = PixmapMut::from_bytes(buf_bytes, pw, ph) {
                let mut over = UiCanvas {
                    pixmap: pm_over,
                    scale: sf,
                    fonts: &mut self.fonts,
                    palette,
                    surface_style: self.cfg.surface_style,
                    corner_style: self.cfg.corner_style,
                    mouse_x: self.mouse_x,
                    mouse_y: self.mouse_y,
                    hitboxes: &mut self.hitboxes,
                    chart_rects: &mut self.chart_rects,
                };
                render_dopamine_overlay(&mut over, &self.state, self.cfg.lang);
            }
        }

        let _ = buffer.present();
    }

    fn handle_mouse_move(&mut self, phys_x: f64, phys_y: f64) {
        let sf = self.window.as_ref().map(|w| w.scale_factor()).unwrap_or(1.0);
        self.mouse_x = (phys_x / sf) as f32;
        self.mouse_y = (phys_y / sf) as f32;

        // Zero-waste hover gating: only redraw when hovered hitbox changes,
        // or when moving inside a live chart plot (throttled to <= 20 Hz).
        let new_hit = self
            .hitboxes
            .iter()
            .enumerate()
            .rev()
            .find(|(_, (r, _))| r.contains(self.mouse_x, self.mouse_y))
            .map(|(i, _)| i);
        let in_chart = self
            .chart_rects
            .iter()
            .any(|r| r.contains(self.mouse_x, self.mouse_y));

        let mut want_redraw = false;
        if new_hit != self.last_hovered_hit {
            self.last_hovered_hit = new_hit;
            want_redraw = true;
        } else if in_chart {
            if self.last_hover_redraw.elapsed() >= Duration::from_millis(50) {
                self.last_hover_redraw = Instant::now();
                want_redraw = true;
            }
        } else if self.was_in_chart {
            want_redraw = true;
        }
        self.was_in_chart = in_chart;

        if want_redraw {
            self.request_redraw();
        }
    }

    fn handle_scroll(&mut self, delta: MouseScrollDelta) {
        let dy = match delta {
            MouseScrollDelta::LineDelta(_, y) => y,
            MouseScrollDelta::PixelDelta(pos) => (pos.y / 24.0) as f32,
        };
        let (target, step) = match self.state.page {
            Page::Processes => (&mut self.state.proc_scroll, 3usize),
            Page::Gaming => (&mut self.state.gaming_games_scroll, 2usize),
            Page::System => (&mut self.state.sys_scroll, 3usize),
            _ => return,
        };
        if dy < 0.0 {
            *target = target.saturating_add(step);
        } else if dy > 0.0 {
            *target = target.saturating_sub(step);
        }
        self.request_redraw();
    }
}

impl ApplicationHandler for GuiApp {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let mut attrs = Window::default_attributes()
            .with_title("CachyBoost-RS")
            .with_decorations(!self.state.mini_hud)
            .with_window_level(if self.state.mini_hud {
                WindowLevel::AlwaysOnTop
            } else {
                WindowLevel::Normal
            })
            .with_inner_size(if self.state.mini_hud {
                LogicalSize::new(456.0, 108.0)
            } else {
                LogicalSize::new(self.cfg.win_w as f64, self.cfg.win_h as f64)
            })
            .with_min_inner_size(if self.state.mini_hud {
                LogicalSize::new(380.0, 96.0)
            } else {
                LogicalSize::new(1020.0, 660.0)
            });
        #[cfg(unix)]
        {
            attrs = WindowAttributesExtWayland::with_name(attrs, "cachyboost-rs", "cachyboost-rs");
            attrs = WindowAttributesExtX11::with_name(attrs, "cachyboost-rs", "cachyboost-rs");
        }
        if let Some(icon) = build_window_icon() {
            attrs = attrs.with_window_icon(Some(icon));
        }

        let window = Arc::new(
            event_loop
                .create_window(attrs)
                .expect("Failed to create native window"),
        );
        let context = Context::new(window.clone()).expect("Failed to create softbuffer context");
        let surface = Surface::new(&context, window.clone()).expect("Failed to create surface");
        window.request_redraw();

        self.window = Some(window);
        self._context = Some(context);
        self.surface = Some(surface);
        #[cfg(windows)]
        self.sync_win32_window_theme();
        crate::security::trim_heap();
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        _window_id: WindowId,
        event: WindowEvent,
    ) {
        match event {
            WindowEvent::CloseRequested => {
                if let Some(rec) = self.recorder.take() {
                    let _ = rec.stop();
                }
                if self.win_size_dirty {
                    self.cfg.save();
                }
                event_loop.exit();
            }
            WindowEvent::Resized(new_size) => {
                if !self.state.mini_hud && new_size.width > 100 && new_size.height > 100 {
                    let sf = self.window.as_ref().map(|w| w.scale_factor()).unwrap_or(1.0).max(1.0);
                    let lw = (new_size.width as f64 / sf).round() as u32;
                    let lh = (new_size.height as f64 / sf).round() as u32;
                    if lw >= 1020 && lh >= 660 {
                        self.cfg.win_w = lw.clamp(1020, 2400);
                        self.cfg.win_h = lh.clamp(660, 1600);
                        self.win_size_dirty = true;
                    }
                }
                if !self.occluded {
                    self.request_redraw();
                }
            }
            WindowEvent::ScaleFactorChanged { .. } => {
                if !self.occluded {
                    self.request_redraw();
                }
            }
            WindowEvent::Occluded(occ) => {
                self.occluded = occ;
                if !occ {
                    self.request_redraw();
                }
            }
            WindowEvent::ModifiersChanged(m) => self.modifiers = m,
            WindowEvent::CursorMoved { position, .. } => {
                self.handle_mouse_move(position.x, position.y);
            }
            WindowEvent::CursorLeft { .. } => {
                self.mouse_x = -100.0;
                self.mouse_y = -100.0;
                if self.last_hovered_hit.is_some() || self.was_in_chart {
                    self.last_hovered_hit = None;
                    self.was_in_chart = false;
                    self.request_redraw();
                }
            }
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                button: MouseButton::Left,
                ..
            } => {
                let hit = self
                    .hitboxes
                    .iter()
                    .rev()
                    .find(|(r, _)| r.contains(self.mouse_x, self.mouse_y))
                    .map(|(_, a)| a.clone());
                if let Some(act) = hit {
                    self.handle_action(act);
                } else if self.state.mini_hud {
                    if let Some(w) = &self.window {
                        let _ = w.drag_window();
                    }
                    return;
                } else {
                    self.state.search_focused = false;
                    self.state.proc_ctx_menu = None;
                }
                self.request_redraw();
            }
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                button: MouseButton::Right,
                ..
            } => {
                if self.state.mini_hud {
                    self.handle_action(Action::ToggleMiniHud);
                    return;
                }
                if self.state.page == Page::Processes && !self.state.palette_open {
                    let (mx, my) = (self.mouse_x, self.mouse_y);
                    if let Some((_, pid, name, is_protected)) = self
                        .state
                        .proc_row_rects
                        .iter()
                        .find(|(r, _, _, _)| r.contains(mx, my))
                        .cloned()
                    {
                        self.state.selected_pid = Some(pid);
                        self.state.selected_proc_detail = inspect_proc_detail(pid);
                        self.state.proc_ctx_menu = Some(ProcContextMenu {
                            x: mx,
                            y: my,
                            pid,
                            name,
                            is_protected,
                        });
                    } else {
                        self.state.proc_ctx_menu = None;
                    }
                    self.request_redraw();
                }
            }
            WindowEvent::MouseWheel { delta, .. } => self.handle_scroll(delta),
            WindowEvent::KeyboardInput { event, .. } if event.state == ElementState::Pressed => {
                self.handle_keyboard(&event, event_loop);
            }
            WindowEvent::RedrawRequested => self.redraw(),
            _ => {}
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        let mut need_redraw = self.poll_workers();
        if self.cfg.robux_auto && self.state.robux.feed.due(robux::now_secs()) {
            self.refresh_robux();
            need_redraw |= self.state.page == Page::Robux;
        }
        if let Some((msg, chrome_changed)) = self.state.fun.tick_dementia(
            &mut self.cfg,
            &mut self.state.page,
            &mut self.state.search_query,
        ) {
            self.set_toast(msg);
            #[cfg(windows)]
            if chrome_changed {
                self.sync_win32_window_theme();
            }
            #[cfg(unix)]
            let _ = chrome_changed;
            need_redraw = true;
        }
        if self.state.fun.tick_dopamine(self.cfg.dopamine_pit) && !self.state.mini_hud {
            need_redraw = true;
        }
        let poll = self.cfg.poll_interval();
        if self.last_tick.elapsed() >= poll {
            self.last_tick = Instant::now();
            self.frame = self.engine.collect(&mut self.history);
            if let Some(ref mut rec) = self.recorder {
                rec.push(&self.frame);
                self.state.recording_secs = Some(rec.elapsed_secs());
            }
            self.alerts.check(
                &self.frame,
                self.cfg.alerts_enabled,
                self.cfg.lang,
                self.cfg.temp_unit,
            );
            if self.state.page == Page::Processes && !self.state.mini_hud && !self.state.proc_paused
            {
                self.procs = self.proc_scanner.scan();
            }
            if self.state.page == Page::Diagnostics && !self.state.mini_hud {
                self.state.hwmon_sensors = read_hwmon_sensors(self.cfg.temp_unit, &self.frame);
            }
            need_redraw = true;
        }
        if need_redraw && !self.occluded {
            self.request_redraw();
        }
        let next = self.last_tick + poll;
        let wake = if self.state.fun.is_dopamine_animating(self.cfg.dopamine_pit)
            && !self.occluded
            && !self.state.mini_hud
        {
            Instant::now() + Duration::from_millis(33)
        } else if self.state.bench_running.is_some() || self.state.sys_busy {
            Instant::now() + Duration::from_millis(120)
        } else {
            next
        };
        event_loop.set_control_flow(ControlFlow::WaitUntil(wake.min(next)));
    }
}

pub fn run_gui(cfg: AppConfig, page: Page, start_hud: bool) {
    let event_loop = EventLoop::new().expect("Failed to create Wayland/X11 event loop");
    let mut app = GuiApp::new(cfg, page, start_hud);
    event_loop.run_app(&mut app).expect("Event loop error");
}
