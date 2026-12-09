//! Immutable telemetry snapshot models emitted on each collection sweep.

#[derive(Clone, Debug, Default)]
pub struct CoreSnapshot {
    pub id: usize,
    pub load_pct: f32,
    pub freq_mhz: Option<f32>,
}

#[derive(Clone, Debug, Default)]
pub struct CpuSnapshot {
    pub model: String,
    pub physical_cores: usize,
    pub logical_threads: usize,
    pub total_load: f32,
    pub avg_freq_mhz: Option<f32>,
    pub min_freq_mhz: Option<f32>,
    pub max_freq_mhz: Option<f32>,
    pub temp_c: Option<f32>,
    pub power_w: Option<f32>,
    pub power_label: String,
    pub driver: String,
    pub governor: String,
    pub epp: String,
    pub boost: Option<bool>,
    pub sched_ext: String,
    pub caches: String,
    pub cores: Vec<CoreSnapshot>,
}

#[derive(Clone, Debug, Default)]
pub struct GpuSnapshot {
    pub present: bool,
    pub card_id: String,
    pub vendor: String,
    pub model: String,
    pub driver: String,
    pub load_pct: Option<f32>,
    pub core_mhz: Option<f32>,
    pub mem_mhz: Option<f32>,
    pub temp_c: Option<f32>,
    pub vram_used: Option<u64>,
    pub vram_total: Option<u64>,
    pub gtt_used: Option<u64>,
    pub gtt_total: Option<u64>,
    pub power_w: Option<f32>,
    pub fan_rpm: Option<i64>,
    pub power_profile: String,
}

#[derive(Clone, Debug, Default)]
pub struct ZramInfo {
    pub name: String,
    pub algo: String,
    pub orig_bytes: u64,
    pub compr_bytes: u64,
    pub ratio: f32,
}

#[derive(Clone, Debug, Default)]
pub struct MemorySnapshot {
    pub total: u64,
    pub used: u64,
    pub available: u64,
    pub cached: u64,
    pub buffers: u64,
    pub percent_used: f32,
    pub swap_total: u64,
    pub swap_used: u64,
    pub swap_pct: f32,
    pub swap_in_bps: f64,
    pub swap_out_bps: f64,
    pub zram: Option<ZramInfo>,
}

#[derive(Clone, Debug, Default)]
pub struct DiskInfo {
    pub name: String,
    pub model: String,
    pub dtype: String,
    pub size_bytes: u64,
    pub read_bps: f64,
    pub write_bps: f64,
    pub temp_c: Option<f32>,
}

#[derive(Clone, Debug, Default)]
pub struct PartitionInfo {
    pub mount: String,
    pub fstype: String,
    pub total: u64,
    pub used: u64,
    pub pct: f32,
}

#[derive(Clone, Debug, Default)]
pub struct StorageSnapshot {
    pub disks: Vec<DiskInfo>,
    pub partitions: Vec<PartitionInfo>,
    pub total_read_bps: f64,
    pub total_write_bps: f64,
    pub root_used: u64,
    pub root_total: u64,
    pub root_pct: f32,
}

#[derive(Clone, Debug, Default)]
pub struct NetworkSnapshot {
    pub rx_bps: f64,
    pub tx_bps: f64,
    pub primary_iface: String,
    pub wifi_dbm: Option<f32>,
    pub ipv4: String,
    pub vpn_iface: String,
}

#[derive(Clone, Debug, Default)]
pub struct PowerSnapshot {
    pub has_battery: bool,
    pub status: String,
    pub capacity_pct: Option<f32>,
    pub power_w: Option<f32>,
    pub health_pct: Option<f32>,
    pub energy_now_wh: Option<f32>,
    pub energy_full_wh: Option<f32>,
    pub time_rem_sec: Option<u64>,
}

#[derive(Clone, Debug, Default)]
pub struct SystemSnapshot {
    pub distro: String,
    pub kernel: String,
    pub session: String,
    pub uptime_sec: u64,
    pub active_profile: String,
    pub fans: Vec<(String, i64)>,
}

#[derive(Clone, Debug, Default)]
pub struct TelemetryFrame {
    pub cpu: CpuSnapshot,
    pub gpu: GpuSnapshot,
    pub mem: MemorySnapshot,
    pub storage: StorageSnapshot,
    pub net: NetworkSnapshot,
    pub power: PowerSnapshot,
    pub system: SystemSnapshot,
    pub self_rss_mib: f32,
}
