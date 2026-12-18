//! Strongly-typed UI actions and background worker messages.

use crate::benchmarks::{BenchId, BenchResult};
use crate::config::{ChartWindow, CornerStyle, Lang, SurfaceStyle, TempUnit};
use crate::gaming::{GamingEcosystem, GamingMode, HudPreset};
use crate::integrations::{SystemIntegrations, TunedProfile};
use crate::system_tools::{MaintAction, SystemTopic};

use super::state::{OverviewChartGroup, Page, ProcSortCol, SystemTab};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    Nav(Page),
    SelectTheme(&'static str),
    SelectSurface(SurfaceStyle),
    SelectCorner(CornerStyle),
    ToggleDensity,
    SelectLang(Lang),
    SelectTempUnit(TempUnit),
    SelectPollMs(u64),
    ToggleSafeMode,
    ToggleGroupProcs,
    SortProcs(ProcSortCol),
    SelectProcPid(i32),
    FocusSearch,
    ClearSearch,
    ProcTerm,
    ProcKill,
    ProcRenice,
    ProcCopyPid(i32),
    CloseContextMenu,
    // Performance & Integrations
    ApplyTuned(TunedProfile),
    ConfirmTuned,
    #[cfg(unix)]
    RestoreTuned,
    SwitchScx(String),
    SetDisplayMode(String, String),
    LaunchLact,
    RefreshIntegrations,
    // Gaming Hub
    RobuxPack(super::pages::robux::Pack),
    AdjustRobuxPrice(i32),
    RefreshRobux,
    ToggleRobuxAuto,
    ToggleGamingGamemode,
    ToggleGamingMangohud,
    ToggleGamingWayland,
    SelectGamingHudPreset(HudPreset),
    ApplyGamingMode(GamingMode),
    CopyLaunchCmd,
    WriteMangohudConf,
    RefreshGaming,
    #[cfg(unix)]
    GameRule(super::pages::gaming::RuleAction),
    // System (CachyOS / Arch)
    SystemSubTab(SystemTab),
    SystemRunTopic(SystemTopic),
    SystemMaint(MaintAction),
    SystemCleanCachePolkit,
    SystemCopyMaintCmd,
    // Benchmarks, Diagnostics & Export
    RunBench(BenchId),
    RunBenchAll,
    CancelBench,
    Efficiency(Option<BenchId>),
    CopyBenchResults,
    ExportBench { csv: bool },
    ExportSpecCard,
    ExportDiagReport,
    // HUD, Chart Window, Process Freeze, Desktop Integration, Recording & Alerts
    ToggleMiniHud,
    MinimizeWindow,
    MiniHudJump(Page),
    SelectChartWindow(ChartWindow),
    OverviewChartGroup(OverviewChartGroup),
    TogglePauseProcs,
    TogglePauseMonitor,
    ToggleDesktopEntry,
    ToggleRecording,
    ToggleAlerts,
    CycleTheme,
    CycleSurface,
    // Chaos / Fun Modes
    Surprise,
    UndoSurprise,
    ToggleDementiaMode,
    ToggleDopaminePit,
    ClaimDopamineHit,
    // Command Palette (Ctrl+K)
    OpenPalette,
    ClosePalette,
    PaletteSelect(usize),
}

pub enum WorkerMsg {
    Robux(Result<crate::robux::Snapshot, crate::robux::Failure>),
    Integrations(u64, SystemIntegrations),
    Gaming(u64, GamingEcosystem),
    SysOutput(u64, String),
    BenchStep(BenchId),
    BenchHistory(Result<Vec<crate::bench_history::Entry>, String>),
    Bench(BenchResult, bool), // (result, finished)
    Toast(String, bool),      // (message, refresh_integrations)
    DesktopEntry(bool, String),
}
