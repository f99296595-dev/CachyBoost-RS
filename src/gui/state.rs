//! Strongly-typed GUI state, page metadata, and read-only render context.

use std::collections::HashMap;

use crate::benchmarks::{BenchId, BenchResult};
use crate::config::{AppConfig, Lang};
use crate::desktop::is_desktop_installed;
use crate::fun_modes::FunModesState;
use crate::gaming::{GamingEcosystem, HudPreset};
use crate::integrations::SystemIntegrations;
use crate::processes::ProcEntry;
use crate::recorder::{ProcDetail, SensorReading};
use crate::ring_buffer::HistoryStore;
use crate::system_tools::MaintAction;
use crate::telemetry::TelemetryFrame;

use super::actions::Action;
use super::canvas::UiRect;

/// Navigation pages. Keep ALL in stable screenshot index order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Overview,
    Cpu,
    Gpu,
    Memory,
    Storage,
    Processes,
    Gaming,
    Performance,
    System,
    Benchmarks,
    Diagnostics,
    Settings,
    Monitor,
    Robux,
}

impl Page {
    pub const ALL: [Self; 14] = [
        Self::Overview,
        Self::Cpu,
        Self::Gpu,
        Self::Memory,
        Self::Storage,
        Self::Processes,
        Self::Gaming,
        Self::Performance,
        Self::System,
        Self::Benchmarks,
        Self::Diagnostics,
        Self::Settings,
        Self::Monitor,
        Self::Robux,
    ];

    pub fn from_index(idx: usize) -> Self {
        Self::ALL.get(idx).copied().unwrap_or(Self::Settings)
    }

    pub fn navigation() -> [Self; 14] {
        let mut pages = Self::ALL;
        // Keep screenshot indices stable while grouping related pages in the UI.
        pages[1..=12].rotate_right(1);
        pages[8..].rotate_right(1);
        pages
    }

    pub const fn nav_label(self, lang: Lang) -> &'static str {
        match self {
            Self::Overview => lang.tr("Overview", "Обзор"),
            Self::Monitor => lang.tr("Live monitor", "Живой монитор"),
            Self::Cpu => lang.tr("CPU", "Процессор"),
            Self::Gpu => lang.tr("GPU", "Видеокарта"),
            Self::Memory => lang.tr("Memory", "Память"),
            Self::Storage => lang.tr("Storage", "Накопители"),
            Self::Processes => lang.tr("Processes", "Процессы"),
            Self::Robux => lang.tr("Robux prices", "Цены Robux"),
            Self::Gaming => lang.tr("Gaming Hub", "Игры"),
            Self::Performance => lang.tr("Performance", "Производительность"),
            Self::System => lang.tr("System", "Система"),
            Self::Benchmarks => lang.tr("Benchmarks", "Бенчмарки"),
            Self::Diagnostics => lang.tr("Diagnostics", "Диагностика"),
            Self::Settings => lang.tr("Settings", "Настройки"),
        }
    }

    pub const fn title_and_subtitle(self, lang: Lang) -> (&'static str, &'static str) {
        match self {
            Self::Overview => (
                lang.tr("Overview", "Обзор"),
                lang.tr(
                    "Live system telemetry & quick navigation",
                    "Сводная телеметрия и быстрая навигация",
                ),
            ),
            Self::Monitor => (
                self.nav_label(lang),
                lang.tr(
                    "Hover to compare readings · Space to pause",
                    "Наведите курсор для сравнения · Пробел для паузы",
                ),
            ),
            Self::Cpu => (
                lang.tr("CPU", "Процессор (CPU)"),
                if cfg!(windows) {
                    lang.tr(
                        "Per-thread load, live MHz, caches & NT scheduler",
                        "Загрузка по потокам, частоты МГц, кэш и планировщик NT",
                    )
                } else {
                    lang.tr(
                        "Per-thread load, frequencies, power & sched_ext",
                        "Загрузка по потокам, частоты, питание и sched_ext",
                    )
                },
            ),
            Self::Gpu => (
                lang.tr("GPU", "Видеокарта (GPU)"),
                if cfg!(windows) {
                    lang.tr(
                        "WDDM GPU load, Dedicated VRAM & Shared memory",
                        "Загрузка GPU (WDDM), видеопамять VRAM и Shared",
                    )
                } else {
                    lang.tr(
                        "DRM load, VRAM/GTT, clocks & LACT",
                        "Загрузка DRM, VRAM/GTT, частоты и LACT",
                    )
                },
            ),
            Self::Memory => (
                lang.tr("Memory", "Память (ОЗУ)"),
                if cfg!(windows) {
                    lang.tr(
                        "Live RAM, System Cache & Windows Pagefile",
                        "RAM, системный кэш и файл подкачки Windows",
                    )
                } else {
                    lang.tr(
                        "Live RAM, Swap & ZRAM compression",
                        "RAM, Swap и сжатие ZRAM в реальном времени",
                    )
                },
            ),
            Self::Storage => (
                lang.tr("Storage", "Накопители"),
                if cfg!(windows) {
                    lang.tr(
                        "Windows drives, NTFS/FAT volumes & I/O throughput",
                        "Диски Windows, тома NTFS и скорость чтения/записи",
                    )
                } else {
                    lang.tr(
                        "Physical drives, Btrfs partitions & I/O throughput",
                        "Физические диски, разделы Btrfs и I/O потоки",
                    )
                },
            ),
            Self::Processes => (
                lang.tr("Processes", "Процессы"),
                if cfg!(windows) {
                    lang.tr(
                        "Win32 ToolHelp32 scanner, grouping, context menu & PID guard",
                        "Сканер Win32 ToolHelp32, группировка, ПКМ-меню и защита PID",
                    )
                } else {
                    lang.tr(
                        "Direct /proc scanner, grouping, right-click menu & PID guard",
                        "Сканер /proc, группировка, ПКМ-меню и защита PID",
                    )
                },
            ),
            Self::Robux => (
                self.nav_label(lang),
                lang.tr(
                    "Web packs · Regional estimates",
                    "Пакеты на сайте Roblox · Сравнение регионов",
                ),
            ),
            Self::Gaming => (
                lang.tr("Gaming Hub", "Игры (Gaming Hub)"),
                if cfg!(windows) {
                    lang.tr(
                        "Steam library, Windows Game Mode, HAGS/RTSS & launch builder",
                        "Steam, Windows Game Mode, HAGS/RTSS и параметры запуска",
                    )
                } else {
                    lang.tr(
                        "Steam library, GameMode, MangoHud & launch builder",
                        "Steam, GameMode, MangoHud и генератор параметров запуска",
                    )
                },
            ),
            Self::Performance => (
                lang.tr("Performance", "Производительность"),
                if cfg!(windows) {
                    lang.tr(
                        "Windows Power Plans, Win32 Display Hz & GPU tools",
                        "Схемы питания Windows, герцовка Win32 и утилиты GPU",
                    )
                } else {
                    lang.tr(
                        "TuneD, sched_ext, KDE display & integrations",
                        "TuneD, sched_ext, KDE дисплей и системные сервисы",
                    )
                },
            ),
            Self::System => (
                lang.tr("System", "Система"),
                if cfg!(windows) {
                    lang.tr(
                        "Startup, winget updates, Temp/shader cleanup & OS info",
                        "Автозагрузка, обновления winget, очистка Temp/шейдеров и ОС",
                    )
                } else {
                    lang.tr(
                        "Startup, pacman/AUR updates, maintenance & Btrfs snapshots",
                        "Автозагрузка, обновления pacman/AUR, кэш и снимки Btrfs",
                    )
                },
            ),
            Self::Benchmarks => (
                lang.tr("Benchmarks", "Бенчмарки"),
                lang.tr(
                    "Benchmark Lab · CPU, GPU, RAM, I/O",
                    "Benchmark Lab · CPU, GPU, RAM, I/O",
                ),
            ),
            Self::Diagnostics => (
                lang.tr("Diagnostics", "Диагностика"),
                lang.tr(
                    "Thermal, memory, storage & scheduler health",
                    "Анализ температур, памяти, диска и планировщика",
                ),
            ),
            Self::Settings => (
                lang.tr("Settings", "Настройки"),
                lang.tr(
                    "Appearance & Design, language, density & export",
                    "Оформление, язык, игровые режимы и экспорт",
                ),
            ),
        }
    }

    pub const fn palette_label(self, lang: Lang) -> &'static str {
        match self {
            Self::Overview => lang.tr("Go to: Overview", "Перейти: Обзор"),
            Self::Monitor => lang.tr("Live monitor (Ctrl+M)", "Живой монитор (Ctrl+M)"),
            Self::Cpu => lang.tr("Go to: CPU", "Перейти: Процессор (CPU)"),
            Self::Gpu => lang.tr("Go to: GPU", "Перейти: Видеокарта (GPU)"),
            Self::Memory => lang.tr("Go to: Memory", "Перейти: Память (RAM/ZRAM)"),
            Self::Storage => lang.tr("Go to: Storage", "Перейти: Накопители"),
            Self::Processes => lang.tr("Go to: Processes", "Перейти: Процессы"),
            Self::Robux => lang.tr("Compare Robux prices", "Сравнить цены Robux"),
            Self::Gaming => lang.tr("Go to: Gaming Hub", "Перейти: Игры (Gaming Hub)"),
            Self::Performance => lang.tr("Go to: Performance", "Перейти: Производительность"),
            Self::System => {
                if cfg!(windows) {
                    lang.tr("Go to: System (Windows)", "Перейти: Система (Windows)")
                } else {
                    lang.tr("Go to: System", "Перейти: Система (Arch/CachyOS)")
                }
            }
            Self::Benchmarks => lang.tr("Go to: Benchmarks", "Перейти: Бенчмарки"),
            Self::Diagnostics => lang.tr("Go to: Diagnostics", "Перейти: Диагностика"),
            Self::Settings => lang.tr(
                "Go to: Settings",
                "Перейти: Настройки (Appearance & Design)",
            ),
        }
    }

    pub const fn palette_keywords(self) -> &'static str {
        match self {
            Self::Overview => "overview home dashboard обзор",
            Self::Monitor => "live monitor charts network telemetry монитор графики сеть",
            Self::Cpu => "cpu processor cores процессор",
            Self::Gpu => "gpu amd intel vram lact видеокарта",
            Self::Memory => "memory ram swap zram память озу",
            Self::Storage => "storage disk nvme btrfs диски накопители",
            Self::Processes => "processes kill pid group процессы",
            Self::Robux => "robux roblox prices region роблокс робуксы цена регион",
            Self::Gaming => "gaming steam gamemode mangohud игры",
            Self::Performance => "performance tuned scx sched_ext hz display производительность",
            Self::System => "system updates aur pacman snapper btrfs система",
            Self::Benchmarks => "benchmark cpu ram storage тест бенчмарк",
            Self::Diagnostics => "diagnostics health report диагностика",
            Self::Settings => "settings theme appearance design liquid glass настройки",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OverviewChartGroup {
    Core,
    IoAndThermals,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProcSortCol {
    Cpu,
    Memory,
    Pid,
    Name,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SystemTab {
    Startup,
    Updates,
    Maintenance,
    Snapshots,
}

impl SystemTab {
    pub const ALL: [Self; 4] = [
        Self::Startup,
        Self::Updates,
        Self::Maintenance,
        Self::Snapshots,
    ];

    pub const fn label(self, lang: Lang) -> &'static str {
        match self {
            Self::Startup => {
                if cfg!(windows) {
                    lang.tr("Startup Apps", "Автозагрузка")
                } else {
                    lang.tr("Startup & Services", "Автозагрузка и службы")
                }
            }
            Self::Updates => {
                if cfg!(windows) {
                    lang.tr("Updates (winget)", "Обновления (winget)")
                } else {
                    lang.tr("Updates (Repo + AUR)", "Обновления (Repo + AUR)")
                }
            }
            Self::Maintenance => lang.tr("Maintenance", "Обслуживание"),
            Self::Snapshots => {
                if cfg!(windows) {
                    lang.tr("Windows OS Info", "Сведения о Windows")
                } else {
                    lang.tr("Btrfs Snapshots", "Снимки Btrfs")
                }
            }
        }
    }
}

#[derive(Clone, Debug)]
pub struct PaletteItem {
    pub label: String,
    pub keywords: String,
    pub action: Action,
}

#[derive(Clone, Debug)]
pub struct ProcContextMenu {
    pub x: f32,
    pub y: f32,
    pub pid: i32,
    pub name: String,
    pub is_protected: bool,
}

pub struct AppUiState {
    pub page: Page,
    pub mini_hud: bool,
    pub paused_monitor: Option<HistoryStore>,
    pub overview_chart_group: OverviewChartGroup,
    pub recording_secs: Option<u64>,
    pub desktop_installed: bool,
    // Processes
    pub search_query: String,
    pub search_focused: bool,
    pub proc_paused: bool,
    pub proc_sort_col: ProcSortCol,
    pub proc_sort_desc: bool,
    pub proc_scroll: usize,
    pub selected_pid: Option<i32>,
    pub selected_proc_detail: Option<ProcDetail>,
    pub proc_ctx_menu: Option<ProcContextMenu>,
    pub proc_row_rects: Vec<(UiRect, i32, String, bool)>,
    // Diagnostics live hwmon sensors
    pub pressure: crate::diagnostics::Pressure,
    pub hwmon_sensors: Vec<SensorReading>,
    pub robux: super::pages::robux::Comparison,
    // Gaming Hub
    pub gaming_gamemode: bool,
    pub gaming_mangohud: bool,
    pub gaming_wayland: bool,
    pub gaming_hud_preset: HudPreset,
    #[cfg(unix)]
    pub editor: Option<crate::sessions::Editor>,
    pub gaming_games_scroll: usize,
    // System page (CachyOS / Arch)
    pub sys_tab: SystemTab,
    pub sys_maint_action: MaintAction,
    pub sys_output: String,
    pub sys_busy: bool,
    pub sys_scroll: usize,
    // Benchmarks
    pub bench_history: Vec<crate::bench_history::Entry>,
    pub bench_history_error: bool,
    pub preview: Option<crate::integrations::TunedProfile>,
    pub pending_restore: bool,
    pub cancel: std::sync::Arc<std::sync::atomic::AtomicBool>,
    pub efficiency: Option<BenchId>,
    pub bench_running: Option<BenchId>,
    pub bench_results: HashMap<BenchId, BenchResult>,
    // Command Palette (Ctrl+K)
    pub palette_open: bool,
    pub palette_query: String,
    pub palette_selected: usize,
    // Chaos / Fun Modes
    pub fun: FunModesState,
    // Settings vertical scroll (for compact / high-DPI laptop screens)
    pub settings_scroll: f32,
    pub settings_max_scroll: f32,
    // Toast
    pub status_toast: Option<String>,
}

impl Default for AppUiState {
    fn default() -> Self {
        Self {
            page: Page::Overview,
            mini_hud: false,
            paused_monitor: None,
            overview_chart_group: OverviewChartGroup::Core,
            recording_secs: None,
            desktop_installed: is_desktop_installed(),
            search_query: String::new(),
            search_focused: false,
            proc_paused: false,
            proc_sort_col: ProcSortCol::Cpu,
            proc_sort_desc: true,
            proc_scroll: 0,
            selected_pid: None,
            selected_proc_detail: None,
            proc_ctx_menu: None,
            proc_row_rects: Vec::new(),
            pressure: Default::default(),
            hwmon_sensors: Vec::new(),
            robux: Default::default(),
            gaming_gamemode: true,
            gaming_mangohud: true,
            gaming_wayland: false,
            gaming_hud_preset: HudPreset::Compact,
            #[cfg(unix)]
            editor: None,
            gaming_games_scroll: 0,
            sys_tab: SystemTab::Startup,
            sys_maint_action: MaintAction::Cache,
            sys_output: String::new(),
            sys_busy: false,
            sys_scroll: 0,
            bench_history: Vec::new(),
            bench_history_error: false,
            preview: None,
            pending_restore: false,
            cancel: Default::default(),
            efficiency: None,
            bench_running: None,
            bench_results: HashMap::new(),
            palette_open: false,
            palette_query: String::new(),
            palette_selected: 0,
            fun: FunModesState::default(),
            settings_scroll: 0.0,
            settings_max_scroll: 0.0,
            status_toast: None,
        }
    }
}

/// Borrowed read-only data passed down to every page & widget renderer.
pub struct RenderCtx<'a> {
    pub cfg: &'a AppConfig,
    pub frame: &'a TelemetryFrame,
    pub history: &'a HistoryStore,
    pub procs: &'a [ProcEntry],
    pub integ: &'a SystemIntegrations,
    pub gaming: &'a GamingEcosystem,
}

impl<'a> RenderCtx<'a> {
    pub const fn lang(&self) -> Lang {
        self.cfg.lang
    }

    pub const fn tr(&self, en: &'static str, ru: &'static str) -> &'static str {
        self.cfg.tr(en, ru)
    }
}

impl AppUiState {
    pub fn load_bench_history(&mut self) {
        match crate::bench_history::load() {
            Ok(entries) => {
                self.bench_history = entries;
                self.bench_history_error = false;
            }
            Err(_) => self.bench_history_error = true,
        }
    }
}
