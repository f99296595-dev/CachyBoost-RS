//! Live per-subsystem telemetry collectors (zero per-tick path String clones).

use std::collections::HashMap;
use std::ffi::CString;
use std::fs;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use crate::sysfs::{FastSysReader, SharedSensorCache};

use super::discovery::{read_primary_ipv4, DiskMeta, GpuDiscovered, ZramMeta};
use super::models::{
    CoreSnapshot, CpuSnapshot, DiskInfo, GpuSnapshot, MemorySnapshot, NetworkSnapshot,
    PartitionInfo, PowerSnapshot, StorageSnapshot, SystemSnapshot, ZramInfo,
};

pub(super) struct CpuState {
    pub model: String,
    pub phys_cores: usize,
    pub logical_threads: usize,
    pub min_mhz: Option<f32>,
    pub max_mhz: Option<f32>,
    pub driver: String,
    pub caches: String,
    pub core_freq_paths: Vec<String>,
    pub temp_path: Option<String>,
    pub ppt_path: Option<String>,
    pub rapl_path: Option<String>,
    pub boost_path: Option<(String, bool)>,
    pub prev_cpu: Vec<(u64, u64)>,
    pub prev_rapl: Option<(i64, Instant)>,
    pub cached_gov: String,
    pub cached_epp: String,
    pub cached_boost: Option<bool>,
    pub cached_scx: String,
    pub cached_profile: String,
}

impl CpuState {
    pub fn refresh_policy(&mut self, reader: &mut FastSysReader) {
        self.cached_gov = reader
            .read_text("/sys/devices/system/cpu/cpu0/cpufreq/scaling_governor")
            .unwrap_or_else(|| "N/A".into());
        self.cached_epp = reader
            .read_text("/sys/devices/system/cpu/cpu0/cpufreq/energy_performance_preference")
            .unwrap_or_else(|| "N/A".into());
        self.cached_boost = self
            .boost_path
            .as_ref()
            .and_then(|(p, inv)| reader.read_i64(p).map(|v| if *inv { v == 0 } else { v == 1 }));
        let scx_state = reader.read_text("/sys/kernel/sched_ext/state");
        self.cached_scx = match scx_state.as_deref() {
            Some("enabled") => reader
                .read_text("/sys/kernel/sched_ext/root/ops")
                .map(|s| s.split("_x86_64").next().unwrap_or(&s).to_string())
                .unwrap_or_else(|| "sched_ext".into()),
            _ => "EEVDF".into(),
        };
        self.cached_profile = reader
            .read_text("/etc/tuned/active_profile")
            .or_else(|| reader.read_text("/sys/firmware/acpi/platform_profile"))
            .unwrap_or_else(|| self.cached_gov.clone());
    }

    pub fn read_proc_stat(&mut self, reader: &mut FastSysReader) -> Vec<f32> {
        let Some(raw) = reader.read_bytes("/proc/stat") else {
            return vec![0.0; self.logical_threads];
        };
        let mut cur: Vec<(u64, u64)> = Vec::with_capacity(self.logical_threads);
        for (idx, line) in raw.split(|&b| b == b'\n').enumerate() {
            if idx == 0 {
                continue; // skip aggregate 'cpu  ...'
            }
            if !line.starts_with(b"cpu") {
                break;
            }
            let Ok(s) = std::str::from_utf8(line) else {
                continue;
            };
            let mut it = s.split_whitespace().skip(1);
            let mut vals = [0u64; 8];
            let mut count = 0;
            for v in &mut vals {
                if let Some(tok) = it.next() {
                    *v = tok.parse::<u64>().unwrap_or(0);
                    count += 1;
                }
            }
            if count >= 4 {
                let idle = vals[3].saturating_add(vals[4]);
                let total: u64 = vals.iter().copied().fold(0u64, u64::saturating_add);
                cur.push((total, idle));
            }
        }
        if cur.is_empty() {
            return vec![0.0; self.logical_threads];
        }

        let mut loads = Vec::with_capacity(cur.len());
        if self.prev_cpu.len() == cur.len() {
            for (&(t1, i1), &(t0, i0)) in cur.iter().zip(self.prev_cpu.iter()) {
                let dt = t1.saturating_sub(t0);
                if dt == 0 {
                    loads.push(0.0);
                } else {
                    let di = i1.saturating_sub(i0);
                    let pct = ((1.0 - (di as f64 / dt as f64)) * 100.0).clamp(0.0, 100.0) as f32;
                    loads.push(pct);
                }
            }
        } else {
            loads.resize(cur.len(), 0.0);
        }
        self.prev_cpu = cur;
        loads
    }

    pub fn collect(
        &mut self,
        now: Instant,
        reader: &mut FastSysReader,
        shared: &mut SharedSensorCache,
    ) -> CpuSnapshot {
        let loads = self.read_proc_stat(reader);
        let total_load = if loads.is_empty() {
            0.0
        } else {
            loads.iter().sum::<f32>() / loads.len() as f32
        };

        let mut cores = Vec::with_capacity(loads.len());
        let mut freq_sum = 0.0f64;
        let mut freq_cnt = 0usize;
        for (i, &load) in loads.iter().enumerate() {
            let freq_mhz = self
                .core_freq_paths
                .get(i)
                .and_then(|p| reader.read_i64(p))
                .map(|khz| khz as f32 / 1000.0);
            if let Some(f) = freq_mhz {
                if f > 0.0 {
                    freq_sum += f as f64;
                    freq_cnt += 1;
                }
            }
            cores.push(CoreSnapshot {
                id: i,
                load_pct: load,
                freq_mhz,
            });
        }
        let avg_freq_mhz = (freq_cnt > 0).then(|| (freq_sum / freq_cnt as f64) as f32);

        let temp_c = self
            .temp_path
            .as_deref()
            .and_then(|p| reader.read_i64(p))
            .and_then(parse_millidegrees);

        // Try RAPL first, then APU PPT via shared SMU cache.
        let mut power_w = None;
        let mut power_label = "N/A".to_string();
        if let Some(rapl) = self.rapl_path.as_deref() {
            if let Some(uj) = reader.read_i64(rapl) {
                if let Some((prev_uj, prev_ts)) = self.prev_rapl {
                    let dt = now.duration_since(prev_ts).as_secs_f64();
                    if dt > 0.05 && uj >= prev_uj {
                        power_w = Some(((uj - prev_uj) as f64 / (dt * 1_000_000.0)) as f32);
                        power_label = "RAPL".into();
                    }
                }
                self.prev_rapl = Some((uj, now));
            }
        }
        if power_w.is_none() {
            if let Some(ppt) = self.ppt_path.as_deref() {
                if let Some(uw) = shared.read_i64(ppt, 200) {
                    if uw > 0 {
                        power_w = Some(uw as f32 / 1_000_000.0);
                        power_label = "APU PPT".into();
                    }
                }
            }
        }

        CpuSnapshot {
            model: self.model.clone(),
            physical_cores: self.phys_cores,
            logical_threads: loads.len().max(self.logical_threads),
            total_load,
            avg_freq_mhz,
            min_freq_mhz: self.min_mhz,
            max_freq_mhz: self.max_mhz,
            temp_c,
            power_w,
            power_label,
            driver: self.driver.clone(),
            governor: self.cached_gov.clone(),
            epp: self.cached_epp.clone(),
            boost: self.cached_boost,
            sched_ext: self.cached_scx.clone(),
            caches: self.caches.clone(),
            cores,
        }
    }
}

pub(super) struct GpuState {
    pub info: GpuDiscovered,
    pub nvml: Option<super::nvml::NvmlClient>,
}

impl GpuState {
    pub fn collect(&self, reader: &mut FastSysReader, shared: &mut SharedSensorCache) -> GpuSnapshot {
        if let Some(client) = &self.nvml {
            let mut gpu = client.snapshot();
            if self.info.present {
                let mut sensor = |path: Option<&str>| path.and_then(|p| shared.read_i64(p, 200));
                gpu.temp_c = gpu.temp_c.or_else(|| {
                    sensor(self.info.temp_path.as_deref()).and_then(parse_millidegrees)
                });
                if gpu.temp_source.is_none() && gpu.temp_c.is_some() {
                    gpu.temp_source = Some("hwmon");
                }
                gpu.fan_rpm = sensor(self.info.fan_path.as_deref()).filter(|rpm| *rpm >= 0);
                gpu.power_w = gpu.power_w.or_else(|| {
                    sensor(self.info.power_path.as_deref())
                        .filter(|v| *v >= 0)
                        .map(|v| v as f32 / 1e6)
                });
            }
            return gpu;
        }
        let g = &self.info;
        if !g.present {
            return GpuSnapshot::default();
        }
        let load_pct = reader.read_i64(&g.busy_path).map(|v| v as f32);
        let vram_used = reader
            .read_i64(&g.vram_u_path)
            .and_then(|v| (v >= 0).then_some(v as u64));
        let gtt_used = reader
            .read_i64(&g.gtt_u_path)
            .and_then(|v| (v >= 0).then_some(v as u64));

        let core_mhz = read_gpu_clock(reader, g.sclk_hwmon.as_deref(), &g.sclk_dpm);
        let mem_mhz = read_gpu_clock(reader, g.mclk_hwmon.as_deref(), &g.mclk_dpm);

        let temp_c = g
            .temp_path
            .as_deref()
            .and_then(|p| reader.read_i64(p))
            .and_then(parse_millidegrees);

        let power_w = g
            .power_path
            .as_deref()
            .and_then(|p| shared.read_i64(p, 200))
            .and_then(|uw| (uw >= 0).then_some(uw as f32 / 1_000_000.0));

        let fan_rpm = g
            .fan_path
            .as_deref()
            .and_then(|p| shared.read_i64(p, 2500))
            .and_then(|v| (v >= 0).then_some(v));

        let power_profile = reader
            .read_text(&g.perf_path)
            .unwrap_or_else(|| "auto".into());

        GpuSnapshot {
            present: true,
            card_id: g.card.clone(),
            vendor: g.vendor.clone(),
            model: g.model.clone(),
            driver: g.driver.clone(),
            load_pct,
            core_mhz,
            mem_mhz,
            temp_c,
            vram_used,
            vram_total: g.vram_total,
            gtt_used,
            gtt_total: g.gtt_total,
            power_w,
            fan_rpm,
            fan_pct: None,
            temp_source: temp_c.map(|_| "hwmon"),
            power_profile,
        }
    }
}

fn read_gpu_clock(reader: &mut FastSysReader, hwmon_path: Option<&str>, dpm_path: &str) -> Option<f32> {
    if let Some(hp) = hwmon_path {
        if let Some(hz) = reader.read_i64(hp) {
            if hz > 0 {
                return Some((hz as f64 / 1_000_000.0) as f32);
            }
        }
    }
    let txt = reader.read_text(dpm_path)?;
    for line in txt.lines().filter(|l| l.contains('*')) {
        for tok in line.split_whitespace() {
            let low = tok.to_lowercase();
            if let Some(num) = low.strip_suffix("mhz") {
                if let Ok(v) = num.parse::<f32>() {
                    return Some(v);
                }
            }
        }
    }
    None
}

pub(super) struct MemState {
    pub page_size: u64,
    pub zram: Option<ZramMeta>,
    pub prev_swap_io: Option<(u64, u64, Instant)>,
}

impl MemState {
    pub fn collect(&mut self, now: Instant, reader: &mut FastSysReader) -> MemorySnapshot {
        let mut total = 0u64;
        let mut free = 0u64;
        let mut avail = 0u64;
        let mut buffers = 0u64;
        let mut cached = 0u64;
        let mut sreclaim = 0u64;
        let mut sw_tot = 0u64;
        let mut sw_free = 0u64;

        if let Some(raw) = reader.read_bytes("/proc/meminfo") {
            if let Ok(s) = std::str::from_utf8(raw) {
                for line in s.lines() {
                    let mut parts = line.split_whitespace();
                    let Some(key) = parts.next() else { continue };
                    let val_bytes = parts
                        .next()
                        .and_then(|v| v.parse::<u64>().ok())
                        .unwrap_or(0)
                        .saturating_mul(1024);
                    match key {
                        "MemTotal:" => total = val_bytes,
                        "MemFree:" => free = val_bytes,
                        "MemAvailable:" => avail = val_bytes,
                        "Buffers:" => buffers = val_bytes,
                        "Cached:" => cached = val_bytes,
                        "SReclaimable:" => sreclaim = val_bytes,
                        "SwapTotal:" => sw_tot = val_bytes,
                        "SwapFree:" => sw_free = val_bytes,
                        _ => {}
                    }
                }
            }
        }
        if avail == 0 {
            avail = free.saturating_add(buffers).saturating_add(cached);
        }
        let used = total.saturating_sub(avail);
        let pct = if total > 0 {
            (used as f64 / total as f64 * 100.0) as f32
        } else {
            0.0
        };
        let sw_used = sw_tot.saturating_sub(sw_free);
        let sw_pct = if sw_tot > 0 {
            (sw_used as f64 / sw_tot as f64 * 100.0) as f32
        } else {
            0.0
        };

        let (swap_in_bps, swap_out_bps) = self.read_swap_io(now, reader);

        let zram = self.zram.as_ref().and_then(|zm| {
            let txt = reader.read_text(&zm.mm_stat_path)?;
            let mut it = txt.split_whitespace();
            let orig = it.next()?.parse::<u64>().ok()?;
            let compr = it.next()?.parse::<u64>().ok()?;
            let ratio = if compr > 0 { orig as f32 / compr as f32 } else { 0.0 };
            Some(ZramInfo {
                name: zm.name.clone(),
                algo: zm.algo.clone(),
                orig_bytes: orig,
                compr_bytes: compr,
                ratio,
            })
        });

        MemorySnapshot {
            total,
            used,
            available: avail,
            cached: cached.saturating_add(sreclaim),
            buffers,
            percent_used: pct,
            swap_total: sw_tot,
            swap_used: sw_used,
            swap_pct: sw_pct,
            swap_in_bps,
            swap_out_bps,
            zram,
        }
    }

    fn read_swap_io(&mut self, now: Instant, reader: &mut FastSysReader) -> (f64, f64) {
        let Some(raw) = reader.read_bytes("/proc/vmstat") else {
            return (0.0, 0.0);
        };
        let Ok(s) = std::str::from_utf8(raw) else {
            return (0.0, 0.0);
        };
        let parse_pages = |needle: &str| -> u64 {
            s.find(needle)
                .and_then(|idx| s[idx + needle.len()..].split_whitespace().next())
                .and_then(|v| v.parse::<u64>().ok())
                .unwrap_or(0)
                .saturating_mul(self.page_size)
        };
        let sin = parse_pages("\npswpin ");
        let sout = parse_pages("\npswpout ");
        let mut rates = (0.0, 0.0);
        if let Some((psin, psout, pts)) = self.prev_swap_io {
            let dt = now.duration_since(pts).as_secs_f64();
            if dt > 0.05 {
                rates = (
                    sin.saturating_sub(psin) as f64 / dt,
                    sout.saturating_sub(psout) as f64 / dt,
                );
            }
        }
        self.prev_swap_io = Some((sin, sout, now));
        rates
    }
}

// Keep the last valid counters across malformed or truncated /proc reads.
fn disk_counters(line: &str) -> Option<(&str, (u64, u64))> {
    let mut fields = line.split_ascii_whitespace();
    let name = fields.nth(2)?;
    // Fields 6 and 10 count sectors in units of 512 bytes.
    let read = fields.nth(2)?.parse::<u64>().ok()?.checked_mul(512)?;
    let written = fields.nth(3)?.parse::<u64>().ok()?.checked_mul(512)?;
    Some((name, (read, written)))
}

fn net_counters(line: &str) -> Option<(u64, u64)> {
    let mut fields = line.split_ascii_whitespace();
    let rx = fields.next()?.parse().ok()?;
    let tx = fields.nth(7)?.parse().ok()?;
    Some((rx, tx))
}

fn byte_rates(
    previous: &mut HashMap<String, (u64, u64, Instant)>,
    name: &str,
    (read, write): (u64, u64),
    now: Instant,
) -> (f64, f64) {
    let Some(last) = previous.get_mut(name) else {
        previous.insert(name.to_owned(), (read, write, now));
        return (0.0, 0.0);
    };
    let (old_read, old_write, timestamp) = std::mem::replace(last, (read, write, now));
    let dt = now.duration_since(timestamp).as_secs_f64();
    if dt <= 0.05 {
        return (0.0, 0.0);
    }
    (
        read.saturating_sub(old_read) as f64 / dt,
        write.saturating_sub(old_write) as f64 / dt,
    )
}

pub(super) struct StorageState {
    pub disks_meta: Vec<DiskMeta>,
    pub prev_disk_io: HashMap<String, (u64, u64, Instant)>,
    pub cached_parts: Vec<PartitionInfo>,
    pub last_parts_ts: Instant,
}

impl StorageState {
    pub fn collect(
        &mut self,
        now: Instant,
        reader: &mut FastSysReader,
        shared: &mut SharedSensorCache,
    ) -> StorageSnapshot {
        if now.duration_since(self.last_parts_ts) >= Duration::from_secs(5)
            || self.cached_parts.is_empty()
        {
            self.cached_parts = collect_partitions();
            self.last_parts_ts = now;
        }

        let io_map: HashMap<_, _> = reader
            .read_bytes("/proc/diskstats")
            .and_then(|raw| std::str::from_utf8(raw).ok())
            .unwrap_or_default()
            .lines()
            .filter_map(disk_counters)
            .collect();

        let mut total_r = 0.0;
        let mut total_w = 0.0;
        let mut disks = Vec::with_capacity(self.disks_meta.len());
        for dm in &self.disks_meta {
            let (r_bps, w_bps) = io_map
                .get(dm.name.as_str())
                .map(|&counts| byte_rates(&mut self.prev_disk_io, &dm.name, counts, now))
                .unwrap_or_default();
            total_r += r_bps;
            total_w += w_bps;

            let temp_c = dm
                .temp_path
                .as_deref()
                .and_then(|p| shared.read_i64(p, 2000))
                .and_then(parse_millidegrees);

            disks.push(DiskInfo {
                name: dm.name.clone(),
                model: dm.model.clone(),
                dtype: dm.dtype.clone(),
                size_bytes: dm.size_bytes,
                read_bps: r_bps,
                write_bps: w_bps,
                temp_c,
            });
        }

        let root = self
            .cached_parts
            .iter()
            .find(|p| p.mount == "/")
            .or_else(|| self.cached_parts.first());
        let (root_used, root_total, root_pct) = root
            .map(|r| (r.used, r.total, r.pct))
            .unwrap_or((0, 0, 0.0));

        StorageSnapshot {
            disks,
            partitions: self.cached_parts.clone(),
            total_read_bps: total_r,
            total_write_bps: total_w,
            root_used,
            root_total,
            root_pct,
        }
    }
}

pub(super) struct NetState {
    pub prev_net: HashMap<String, (u64, u64, Instant)>,
    pub last_meta_ts: Instant,
    pub cached_wifi: Option<(String, f32)>, // (iface, dbm)
    pub cached_ip: String,
}

impl NetState {
    pub fn collect(&mut self, now: Instant, reader: &mut FastSysReader) -> NetworkSnapshot {
        if now.duration_since(self.last_meta_ts) >= Duration::from_secs(3) {
            self.cached_wifi = read_wifi_signal(reader);
            self.cached_ip = read_primary_ipv4();
            self.last_meta_ts = now;
        }

        let mut rx_bps = 0.0;
        let mut tx_bps = 0.0;
        let mut primary = String::new();
        let mut vpn = String::new();

        if let Some(raw) = reader.read_bytes("/proc/net/dev") {
            if let Ok(s) = std::str::from_utf8(raw) {
                for line in s.lines().skip(2) {
                    let Some((nic_raw, rest)) = line.split_once(':') else {
                        continue;
                    };
                    let nic = nic_raw.trim();
                    if nic.is_empty() || nic == "lo" {
                        continue;
                    }
                    let Some((rb, tb)) = net_counters(rest) else {
                        continue;
                    };
                    let is_vpn = ["tun", "tap", "wg", "throne", "tailscale", "proton", "ppp"]
                        .iter()
                        .any(|p| {
                            nic.get(..p.len())
                                .is_some_and(|s| s.eq_ignore_ascii_case(p))
                        });
                    if is_vpn {
                        if vpn.is_empty() {
                            vpn = nic.to_string();
                        }
                        continue;
                    }
                    if primary.is_empty() || (rb > 0 && nic.starts_with("wl")) {
                        primary = nic.to_string();
                    }
                    let (rx, tx) = byte_rates(&mut self.prev_net, nic, (rb, tb), now);
                    rx_bps += rx;
                    tx_bps += tx;
                }
            }
        }

        let wifi_dbm = match &self.cached_wifi {
            Some((iface, dbm)) => {
                if primary.is_empty() {
                    primary = iface.clone();
                }
                Some(*dbm)
            }
            None => None,
        };

        NetworkSnapshot {
            rx_bps,
            tx_bps,
            primary_iface: if primary.is_empty() { "Offline".into() } else { primary },
            wifi_dbm,
            ipv4: self.cached_ip.clone(),
            vpn_iface: vpn,
        }
    }
}

fn read_wifi_signal(reader: &mut FastSysReader) -> Option<(String, f32)> {
    let txt = reader.read_text("/proc/net/wireless")?;
    for line in txt.lines().skip(2) {
        let Some((iface, rest)) = line.split_once(':') else {
            continue;
        };
        let cols: Vec<&str> = rest.split_whitespace().collect();
        if cols.len() >= 3 {
            let level = cols[2].trim_end_matches('.').parse::<f32>().ok()?;
            return Some((iface.trim().to_string(), level));
        }
    }
    None
}

pub(super) struct PowerState {
    pub bat_dir: Option<PathBuf>,
    pub bat_design_uwh: Option<i64>,
    pub last_ts: Instant,
    pub cached: PowerSnapshot,
}

impl PowerState {
    pub fn collect(&mut self, now: Instant, reader: &mut FastSysReader) -> PowerSnapshot {
        if now.duration_since(self.last_ts) < Duration::from_secs(3) {
            return self.cached.clone();
        }
        self.last_ts = now;

        let Some(bat) = self.bat_dir.as_ref() else {
            self.cached = PowerSnapshot {
                has_battery: false,
                status: "AC".into(),
                ..Default::default()
            };
            return self.cached.clone();
        };

        let status = reader
            .read_text(&bat.join("status").to_string_lossy())
            .unwrap_or_else(|| "Unknown".into());
        let capacity_pct = reader
            .read_i64(&bat.join("capacity").to_string_lossy())
            .map(|v| v as f32);
        let power_w = reader
            .read_i64(&bat.join("power_now").to_string_lossy())
            .map(|uw| uw.abs() as f32 / 1_000_000.0);
        let energy_now_wh = reader
            .read_i64(&bat.join("energy_now").to_string_lossy())
            .map(|v| v as f32 / 1_000_000.0);
        let energy_full_wh = reader
            .read_i64(&bat.join("energy_full").to_string_lossy())
            .map(|v| v as f32 / 1_000_000.0);
        let design_wh = self.bat_design_uwh.map(|v| v as f32 / 1_000_000.0);
        let health_pct = match (energy_full_wh, design_wh) {
            (Some(f), Some(d)) if d > 0.0 => Some(((f / d) * 100.0).min(100.0)),
            _ => None,
        };

        let st_low = status.to_lowercase();
        let time_rem_sec = match (power_w, energy_now_wh, energy_full_wh) {
            (Some(w), Some(now_wh), _) if w > 0.5 && st_low == "discharging" => {
                Some(((now_wh / w) * 3600.0) as u64)
            }
            (Some(w), Some(now_wh), Some(full_wh)) if w > 0.5 && st_low == "charging" => {
                Some((((full_wh - now_wh).max(0.0) / w) * 3600.0) as u64)
            }
            _ => None,
        };

        self.cached = PowerSnapshot {
            has_battery: true,
            status,
            capacity_pct,
            power_w,
            health_pct,
            energy_now_wh,
            energy_full_wh,
            time_rem_sec,
        };
        self.cached.clone()
    }
}

pub(super) struct SystemState {
    pub distro: String,
    pub kernel: String,
    pub session: String,
    pub fan_sensors: Vec<(String, String)>,
    pub last_fans_ts: Instant,
    pub cached_fans: Vec<(String, i64)>,
}

impl SystemState {
    pub fn collect(
        &mut self,
        now: Instant,
        active_profile: &str,
        reader: &mut FastSysReader,
        shared: &mut SharedSensorCache,
    ) -> SystemSnapshot {
        let uptime_sec = reader
            .read_text("/proc/uptime")
            .and_then(|s| s.split_whitespace().next()?.parse::<f64>().ok())
            .unwrap_or(0.0) as u64;

        if now.duration_since(self.last_fans_ts) >= Duration::from_secs(3) {
            self.cached_fans.clear();
            for (lbl, path) in &self.fan_sensors {
                if let Some(rpm) = shared.read_i64(path, 2500) {
                    if rpm >= 0 {
                        self.cached_fans.push((lbl.clone(), rpm));
                    }
                }
            }
            self.last_fans_ts = now;
        }

        SystemSnapshot {
            distro: self.distro.clone(),
            kernel: self.kernel.clone(),
            session: self.session.clone(),
            uptime_sec,
            active_profile: active_profile.to_string(),
            fans: self.cached_fans.clone(),
        }
    }
}

fn parse_millidegrees(raw: i64) -> Option<f32> {
    let c = raw as f32 / 1000.0;
    (c > 0.5 && c <= 150.0).then_some(c)
}

pub(super) fn collect_partitions() -> Vec<PartitionInfo> {
    let mut by_dev: HashMap<String, PartitionInfo> = HashMap::new();
    let Ok(txt) = fs::read_to_string("/proc/mounts") else {
        return Vec::new();
    };
    for line in txt.lines() {
        let cols: Vec<&str> = line.split_whitespace().collect();
        if cols.len() < 3 {
            continue;
        }
        let (dev, mp_raw, fstype) = (cols[0], cols[1], cols[2]);
        if !dev.starts_with("/dev/") || dev.contains("/loop") {
            continue;
        }
        let mp = unescape_mount_path(mp_raw);
        // Prefer "/" when deduplicating Btrfs subvolumes on the same block device.
        if let Some(existing) = by_dev.get(dev) {
            if existing.mount == "/" || mp != "/" {
                continue;
            }
        }
        let Ok(cpath) = CString::new(mp.as_str()) else {
            continue;
        };
        let mut st: libc::statvfs = unsafe { std::mem::zeroed() };
        if unsafe { libc::statvfs(cpath.as_ptr(), &mut st) } != 0 {
            continue;
        }
        let bsize = if st.f_frsize > 0 {
            st.f_frsize as u64
        } else {
            st.f_bsize as u64
        };
        let total = (st.f_blocks as u64).saturating_mul(bsize);
        let used = total.saturating_sub((st.f_bfree as u64).saturating_mul(bsize));
        let pct = if total > 0 {
            (used as f64 / total as f64 * 100.0) as f32
        } else {
            0.0
        };
        by_dev.insert(
            dev.to_string(),
            PartitionInfo {
                mount: mp,
                fstype: fstype.to_string(),
                total,
                used,
                pct,
            },
        );
    }
    let mut out: Vec<PartitionInfo> = by_dev.into_values().collect();
    out.sort_by(|a, b| a.mount.cmp(&b.mount));
    out
}

/// Single-pass octal unescaper for `/proc/mounts` paths (`\040`, `\011`, `\012`, `\134`).
pub(crate) fn unescape_mount_path(raw: &str) -> String {
    if !raw.contains('\\') {
        return raw.to_string();
    }
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'\\' && i + 3 < bytes.len() {
            let decoded = match &bytes[i + 1..i + 4] {
                b"040" => Some(b' '),
                b"011" => Some(b'\t'),
                b"012" => Some(b'\n'),
                b"134" => Some(b'\\'),
                _ => None,
            };
            if let Some(ch) = decoded {
                out.push(ch);
                i += 4;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn proc_io_counters_and_resets() {
        let disk = "259 0 nvme0n1 12 4 100 8 3 2 50 7 0 0 0";
        assert_eq!(disk_counters(disk), Some(("nvme0n1", (51200, 25600))));
        assert_eq!(disk_counters("8 0 sda 1 2 bad 3 4 5 6"), None);
        assert_eq!(net_counters("900 1 2 3 4 5 6 7 800 9"), Some((900, 800)));
        assert_eq!(net_counters("900 1 2"), None);

        let now = Instant::now();
        let mut prev = HashMap::new();
        let mut rates =
            |ms, counts| byte_rates(&mut prev, "eth0", counts, now + Duration::from_millis(ms));
        assert_eq!(rates(0, (900, 800)), (0.0, 0.0));
        assert_eq!(rates(250, (1000, 900)), (400.0, 400.0));
        assert_eq!(rates(2250, (5, 1500)), (0.0, 300.0));
    }
}
