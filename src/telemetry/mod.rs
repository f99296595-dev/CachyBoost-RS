//! Cross-platform telemetry engine:
//! - Linux (`cfg(unix)`): direct `/proc` & `/sys` cached-FD `pread` (<1 ms sweep)
//! - Windows (`cfg(windows)`): native Win32 / NT / PDH / IP Helper APIs (<1 ms sweep)

#[cfg(unix)]
mod collectors;
#[cfg(unix)]
mod discovery;
mod models;
#[cfg(windows)]
pub(crate) mod nvml;
#[cfg(windows)]
pub(crate) mod windows;

#[cfg(unix)]
use std::collections::HashMap;
#[cfg(unix)]
use std::path::PathBuf;
#[cfg(unix)]
use std::time::{Duration, Instant};

use crate::ring_buffer::HistoryStore;
#[cfg(unix)]
use crate::sysfs::{
    discover_hwmon_dirs, read_i64_once, read_text_once, FastSysReader, SharedSensorCache,
};

#[cfg(unix)]
use self::collectors::{
    CpuState, GpuState, MemState, NetState, PowerState, StorageState, SystemState,
};
#[cfg(unix)]
use self::discovery::{
    detect_distro, discover_caches, discover_disks, discover_fans, discover_power_supply,
    discover_primary_gpu, discover_zram, parse_cpuinfo, resolve_apu_ppt, resolve_cpu_temp,
};
use self::models::{
    CpuSnapshot, GpuSnapshot, MemorySnapshot, NetworkSnapshot, StorageSnapshot,
};
#[cfg(unix)]
use self::models::PowerSnapshot;

#[cfg(all(unix, test))]
pub(crate) use self::collectors::unescape_mount_path;
pub use self::models::TelemetryFrame;

#[cfg(windows)]
pub use self::windows::TelemetryEngine;

#[cfg(unix)]
pub struct TelemetryEngine {
    reader: FastSysReader,
    shared: SharedSensorCache,
    last_policy_ts: Instant,
    cpu: CpuState,
    gpu: GpuState,
    mem: MemState,
    storage: StorageState,
    net: NetState,
    power: PowerState,
    system: SystemState,
}

#[cfg(unix)]
impl Default for TelemetryEngine {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(unix)]
impl TelemetryEngine {
    pub fn new() -> Self {
        let hwmons = discover_hwmon_dirs();
        let (cpu_model, phys_cores, logical_threads) = parse_cpuinfo();
        let cpu_caches = discover_caches();

        let core_freq_paths: Vec<String> = (0..logical_threads)
            .map(|i| format!("/sys/devices/system/cpu/cpu{}/cpufreq/scaling_cur_freq", i))
            .collect();
        let min_mhz = read_i64_once("/sys/devices/system/cpu/cpu0/cpufreq/cpuinfo_min_freq")
            .map(|k| k as f32 / 1000.0);
        let max_mhz = read_i64_once("/sys/devices/system/cpu/cpu0/cpufreq/cpuinfo_max_freq")
            .map(|k| k as f32 / 1000.0);
        let cpu_driver = read_text_once("/sys/devices/system/cpu/cpu0/cpufreq/scaling_driver")
            .unwrap_or_else(|| "N/A".into());

        let rapl_path = [
            "/sys/class/powercap/intel-rapl:0/energy_uj",
            "/sys/class/powercap/intel-rapl/intel-rapl:0/energy_uj",
        ]
        .iter()
        .find(|p| PathBuf::from(p).exists())
        .map(|s| s.to_string());

        let boost_path = if PathBuf::from("/sys/devices/system/cpu/cpufreq/boost").exists() {
            Some(("/sys/devices/system/cpu/cpufreq/boost".into(), false))
        } else if PathBuf::from("/sys/devices/system/cpu/intel_pstate/no_turbo").exists() {
            Some(("/sys/devices/system/cpu/intel_pstate/no_turbo".into(), true))
        } else {
            None
        };

        let power_paths = discover_power_supply();
        let session = std::env::var("XDG_SESSION_TYPE").unwrap_or_else(|_| {
            if std::env::var_os("WAYLAND_DISPLAY").is_some() {
                "wayland".into()
            } else {
                "x11".into()
            }
        });
        let page_size = unsafe { libc::sysconf(libc::_SC_PAGESIZE) }.max(4096) as u64;
        let past = Instant::now() - Duration::from_secs(60);

        let mut engine = Self {
            reader: FastSysReader::new(),
            shared: SharedSensorCache::new(),
            last_policy_ts: past,
            cpu: CpuState {
                model: cpu_model,
                phys_cores,
                logical_threads,
                min_mhz,
                max_mhz,
                driver: cpu_driver,
                caches: cpu_caches,
                core_freq_paths,
                temp_path: resolve_cpu_temp(&hwmons),
                ppt_path: resolve_apu_ppt(&hwmons),
                rapl_path,
                boost_path,
                prev_cpu: Vec::new(),
                prev_rapl: None,
                cached_gov: "N/A".into(),
                cached_epp: "N/A".into(),
                cached_boost: None,
                cached_scx: "EEVDF".into(),
                cached_profile: "N/A".into(),
            },
            gpu: GpuState {
                info: discover_primary_gpu(&hwmons),
            },
            mem: MemState {
                page_size,
                zram: discover_zram(),
                prev_swap_io: None,
            },
            storage: StorageState {
                disks_meta: discover_disks(&hwmons),
                prev_disk_io: HashMap::new(),
                cached_parts: Vec::new(),
                last_parts_ts: past,
            },
            net: NetState {
                prev_net: HashMap::new(),
                last_meta_ts: past,
                cached_wifi: None,
                cached_ip: "—".into(),
            },
            power: PowerState {
                bat_dir: power_paths.bat_dir,
                bat_design_uwh: power_paths.bat_design_uwh,
                last_ts: past,
                cached: PowerSnapshot::default(),
            },
            system: SystemState {
                distro: detect_distro(),
                kernel: read_text_once("/proc/sys/kernel/osrelease")
                    .unwrap_or_else(|| "Linux".into()),
                session,
                fan_sensors: discover_fans(&hwmons),
                last_fans_ts: past,
                cached_fans: Vec::new(),
            },
        };

        // Prime initial CPU delta counters so the first visible frame is accurate.
        let _ = engine.cpu.read_proc_stat(&mut engine.reader);
        engine
    }

    pub fn collect(&mut self, history: &mut HistoryStore) -> TelemetryFrame {
        let now = Instant::now();
        if now.duration_since(self.last_policy_ts) >= Duration::from_secs(2) {
            self.cpu.refresh_policy(&mut self.reader);
            self.last_policy_ts = now;
        }

        let cpu = self.cpu.collect(now, &mut self.reader, &mut self.shared);
        let gpu = self.gpu.collect(&mut self.reader, &mut self.shared);
        let mem = self.mem.collect(now, &mut self.reader);
        let storage = self.storage.collect(now, &mut self.reader, &mut self.shared);
        let net = self.net.collect(now, &mut self.reader);
        let power = self.power.collect(now, &mut self.reader);
        let system = self.system.collect(
            now,
            &self.cpu.cached_profile,
            &mut self.reader,
            &mut self.shared,
        );
        let self_rss_mib = self.read_self_rss_mib();

        push_history(history, &cpu, &gpu, &mem, &storage, &net);

        TelemetryFrame {
            cpu,
            gpu,
            mem,
            storage,
            net,
            power,
            system,
            self_rss_mib,
        }
    }

    fn read_self_rss_mib(&mut self) -> f32 {
        let Some(raw) = self.reader.read_bytes("/proc/self/statm") else {
            return 0.0;
        };
        let Ok(s) = std::str::from_utf8(raw) else {
            return 0.0;
        };
        s.split_whitespace()
            .nth(1)
            .and_then(|v| v.parse::<u64>().ok())
            .map(|pages| pages.saturating_mul(self.mem.page_size) as f32 / (1024.0 * 1024.0))
            .unwrap_or(0.0)
    }
}

pub(super) fn push_history(
    history: &mut HistoryStore,
    cpu: &CpuSnapshot,
    gpu: &GpuSnapshot,
    mem: &MemorySnapshot,
    storage: &StorageSnapshot,
    net: &NetworkSnapshot,
) {
    const INV_MIB: f64 = 1.0 / (1024.0 * 1024.0);
    history.cpu_load.push(cpu.total_load);
    history.cpu_temp.push(cpu.temp_c.unwrap_or(f32::NAN));
    history.gpu_load.push(gpu.load_pct.unwrap_or(f32::NAN));
    history.gpu_temp.push(gpu.temp_c.unwrap_or(f32::NAN));
    let vram_pct = match (gpu.vram_used, gpu.vram_total) {
        (Some(u), Some(t)) if t > 0 => (u as f64 / t as f64 * 100.0) as f32,
        _ => f32::NAN,
    };
    history.gpu_vram.push(vram_pct);
    history.ram_pct.push(mem.percent_used);
    history.swap_pct.push(mem.swap_pct);
    history.disk_read_mbps.push((storage.total_read_bps * INV_MIB) as f32);
    history.disk_write_mbps.push((storage.total_write_bps * INV_MIB) as f32);
    history.net_rx_mbps.push((net.rx_bps * INV_MIB) as f32);
    history.net_tx_mbps.push((net.tx_bps * INV_MIB) as f32);
}
