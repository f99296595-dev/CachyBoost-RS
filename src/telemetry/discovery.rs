//! One-time hardware & sysfs path discovery run when `TelemetryEngine` starts.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::PathBuf;

use crate::sysfs::{read_i64_once, read_text_once};

pub(super) struct DiskMeta {
    pub name: String,
    pub model: String,
    pub dtype: String,
    pub size_bytes: u64,
    pub temp_path: Option<String>,
}

#[derive(Default)]
pub(super) struct GpuDiscovered {
    pub present: bool,
    pub card: String,
    pub vendor: String,
    pub model: String,
    pub driver: String,
    pub busy_path: String,
    pub vram_u_path: String,
    pub gtt_u_path: String,
    pub sclk_hwmon: Option<String>,
    pub sclk_dpm: String,
    pub mclk_hwmon: Option<String>,
    pub mclk_dpm: String,
    pub temp_path: Option<String>,
    pub power_path: Option<String>,
    pub fan_path: Option<String>,
    pub perf_path: String,
    pub vram_total: Option<u64>,
    pub gtt_total: Option<u64>,
}

pub(super) struct ZramMeta {
    pub name: String,
    pub algo: String,
    pub mm_stat_path: String,
}

pub(super) struct PowerPaths {
    pub bat_dir: Option<PathBuf>,
    pub bat_design_uwh: Option<i64>,
}

pub(super) fn parse_cpuinfo() -> (String, usize, usize) {
    let txt = fs::read_to_string("/proc/cpuinfo").unwrap_or_default();
    let mut model = String::new();
    let mut threads = 0usize;
    let mut cores_field = 0usize;

    for line in txt.lines() {
        let Some((k, v)) = line.split_once(':') else {
            continue;
        };
        let (key, val) = (k.trim(), v.trim());
        match key {
            "processor" => threads += 1,
            "model name" if model.is_empty() => model = val.to_string(),
            "cpu cores" if cores_field == 0 => cores_field = val.parse().unwrap_or(0),
            _ => {}
        }
    }

    let threads = threads.max(1);
    let phys = if cores_field > 0 {
        cores_field
    } else {
        (threads / 2).max(1)
    };
    let model = if model.is_empty() {
        "Linux CPU".into()
    } else {
        model
    };
    (model, phys, threads)
}

pub(super) fn discover_caches() -> String {
    let mut seen: HashMap<&str, HashSet<String>> = HashMap::new();
    let mut totals: HashMap<&str, u64> = HashMap::new();

    if let Ok(rd) = fs::read_dir("/sys/devices/system/cpu") {
        for entry in rd.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if !name.starts_with("cpu") || !name[3..].chars().all(|c| c.is_ascii_digit()) {
                continue;
            }
            let Ok(idx_rd) = fs::read_dir(entry.path().join("cache")) else {
                continue;
            };
            for idx in idx_rd.flatten() {
                let p = idx.path();
                let level = read_text_once(p.join("level")).unwrap_or_default();
                let ctype = read_text_once(p.join("type")).unwrap_or_default().to_lowercase();
                let size_s = read_text_once(p.join("size")).unwrap_or_default().to_uppercase();
                let shared =
                    read_text_once(p.join("shared_cpu_list")).unwrap_or_else(|| name.clone());
                let bucket = match (level.as_str(), ctype.as_str()) {
                    ("1", t) if t.starts_with("data") => "L1d",
                    ("2", _) => "L2",
                    ("3", _) => "L3",
                    _ => continue,
                };
                if seen.entry(bucket).or_default().insert(shared) {
                    let kib = if let Some(k) = size_s.strip_suffix('K') {
                        k.parse::<u64>().unwrap_or(0)
                    } else if let Some(m) = size_s.strip_suffix('M') {
                        m.parse::<u64>().unwrap_or(0).saturating_mul(1024)
                    } else {
                        0
                    };
                    *totals.entry(bucket).or_insert(0) += kib;
                }
            }
        }
    }

    let fmt = |k: &str| {
        let kib = totals.get(k).copied().unwrap_or(0);
        if kib >= 1024 {
            format!("{} {} MiB", k, kib / 1024)
        } else if kib > 0 {
            format!("{} {} KiB", k, kib)
        } else {
            format!("{} N/A", k)
        }
    };
    format!("{} • {} • {}", fmt("L1d"), fmt("L2"), fmt("L3"))
}

pub(super) fn resolve_cpu_temp(hwmons: &HashMap<String, Vec<PathBuf>>) -> Option<String> {
    for drv in ["k10temp", "zenpower", "coretemp", "cpu_thermal", "acpitz"] {
        let Some(dirs) = hwmons.get(drv) else { continue };
        for hdir in dirs {
            let mut fallback = None;
            if let Ok(rd) = fs::read_dir(hdir) {
                let mut paths: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
                paths.sort();
                for p in paths {
                    let fname = p.file_name().unwrap_or_default().to_string_lossy();
                    if !fname.starts_with("temp") || !fname.ends_with("_input") {
                        continue;
                    }
                    let Some(raw) = read_i64_once(&p) else { continue };
                    if !(501..=150_000).contains(&raw) {
                        continue;
                    }
                    let lbl = read_text_once(hdir.join(fname.replace("_input", "_label")))
                        .unwrap_or_default()
                        .to_lowercase();
                    if lbl.contains("tdie") || lbl.contains("tctl") || lbl.contains("package") {
                        return Some(p.to_string_lossy().into_owned());
                    }
                    if fallback.is_none() {
                        fallback = Some(p.to_string_lossy().into_owned());
                    }
                }
            }
            if fallback.is_some() {
                return fallback;
            }
        }
    }
    None
}

pub(super) fn resolve_apu_ppt(hwmons: &HashMap<String, Vec<PathBuf>>) -> Option<String> {
    for hdir in hwmons.get("amdgpu")? {
        for f in ["power1_average", "power1_input"] {
            let p = hdir.join(f);
            if read_i64_once(&p).is_some_and(|uw| uw > 0) {
                return Some(p.to_string_lossy().into_owned());
            }
        }
    }
    None
}

pub(super) fn discover_primary_gpu(
    hwmons: &HashMap<String, Vec<PathBuf>>,
    nvml: Option<&super::nvml::NvmlClient>,
) -> GpuDiscovered {
    let mut res = GpuDiscovered::default();
    let Ok(rd) = fs::read_dir("/sys/class/drm") else {
        return res;
    };

    let mut cards: Vec<PathBuf> = rd
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            let n = p.file_name().unwrap_or_default().to_string_lossy();
            n.starts_with("card")
                && !n[4..].is_empty()
                && n[4..].chars().all(|c| c.is_ascii_digit())
        })
        .collect();
    cards.sort();

    for card in cards {
        let dev = card.join("device");
        let vendor_hex = read_text_once(dev.join("vendor")).unwrap_or_default().to_lowercase();
        let (vendor, default_model) = match vendor_hex.as_str() {
            "0x1002" => ("AMD", "AMD Radeon Graphics"),
            "0x8086" => ("Intel", "Intel Graphics"),
            "0x10de" => ("NVIDIA", "NVIDIA Graphics"),
            _ => continue,
        };

        // Never attach an integrated GPU's sysfs readings to an NVIDIA snapshot.
        if let Some(client) = nvml {
            let Some((domain, bus, slot)) = client.pci else {
                continue;
            };
            let bdf = format!("{domain:04x}:{bus:02x}:{slot:02x}.0");
            if vendor != "NVIDIA" || !fs::canonicalize(&dev).is_ok_and(|p| p.ends_with(bdf)) {
                continue;
            }
        }

        res.present = true;
        res.card = card.file_name().unwrap_or_default().to_string_lossy().into_owned();
        res.vendor = vendor.into();
        res.model = default_model.into();
        res.driver = fs::canonicalize(dev.join("driver"))
            .ok()
            .and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
            .unwrap_or_else(|| "drm".into());
        res.busy_path = dev.join("gpu_busy_percent").to_string_lossy().into_owned();
        res.vram_u_path = dev.join("mem_info_vram_used").to_string_lossy().into_owned();
        res.gtt_u_path = dev.join("mem_info_gtt_used").to_string_lossy().into_owned();
        res.sclk_dpm = dev.join("pp_dpm_sclk").to_string_lossy().into_owned();
        res.mclk_dpm = dev.join("pp_dpm_mclk").to_string_lossy().into_owned();
        res.perf_path = dev
            .join("power_dpm_force_performance_level")
            .to_string_lossy()
            .into_owned();
        res.vram_total =
            read_i64_once(dev.join("mem_info_vram_total")).and_then(|v| (v > 0).then_some(v as u64));
        res.gtt_total =
            read_i64_once(dev.join("mem_info_gtt_total")).and_then(|v| (v > 0).then_some(v as u64));

        if let Ok(hw_rd) = fs::read_dir(dev.join("hwmon")) {
            if let Some(hdir) = hw_rd.flatten().map(|e| e.path()).next() {
                if hdir.join("freq1_input").exists() {
                    res.sclk_hwmon = Some(hdir.join("freq1_input").to_string_lossy().into_owned());
                }
                if hdir.join("freq2_input").exists() {
                    res.mclk_hwmon = Some(hdir.join("freq2_input").to_string_lossy().into_owned());
                }
                if hdir.join("temp1_input").exists() {
                    res.temp_path = Some(hdir.join("temp1_input").to_string_lossy().into_owned());
                }
                for pf in ["power1_average", "power1_input"] {
                    let p = hdir.join(pf);
                    if read_i64_once(&p).is_some() {
                        res.power_path = Some(p.to_string_lossy().into_owned());
                        break;
                    }
                }
                if hdir.join("fan1_input").exists() {
                    res.fan_path = Some(hdir.join("fan1_input").to_string_lossy().into_owned());
                }
            }
        }

        // EC GPU fan fallback on laptops
        if res.fan_path.is_none() {
            res.fan_path = find_ec_gpu_fan(hwmons);
        }
        break;
    }
    res
}

fn find_ec_gpu_fan(hwmons: &HashMap<String, Vec<PathBuf>>) -> Option<String> {
    for dirs in hwmons.values() {
        for hdir in dirs {
            let Ok(rd) = fs::read_dir(hdir) else { continue };
            for e in rd.flatten() {
                let n = e.file_name().to_string_lossy().into_owned();
                if n.starts_with("fan") && n.ends_with("_input") {
                    let lbl = read_text_once(hdir.join(n.replace("_input", "_label")))
                        .unwrap_or_default()
                        .to_lowercase();
                    if lbl.contains("gpu") {
                        return Some(e.path().to_string_lossy().into_owned());
                    }
                }
            }
        }
    }
    None
}

pub(super) fn discover_zram() -> Option<ZramMeta> {
    let rd = fs::read_dir("/sys/block").ok()?;
    for entry in rd.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if !name.starts_with("zram") {
            continue;
        }
        let p = entry.path();
        if read_i64_once(p.join("disksize")).unwrap_or(0) <= 0 {
            continue;
        }
        let algo_raw = read_text_once(p.join("comp_algorithm")).unwrap_or_default();
        let algo = algo_raw
            .split('[')
            .nth(1)
            .and_then(|s| s.split(']').next())
            .unwrap_or("lz4")
            .to_string();
        return Some(ZramMeta {
            name,
            algo,
            mm_stat_path: p.join("mm_stat").to_string_lossy().into_owned(),
        });
    }
    None
}

pub(super) fn discover_disks(hwmons: &HashMap<String, Vec<PathBuf>>) -> Vec<DiskMeta> {
    let mut out = Vec::new();
    let Ok(rd) = fs::read_dir("/sys/block") else {
        return out;
    };
    let mut entries: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
    entries.sort();

    let nvme_temp = hwmons
        .get("nvme")
        .and_then(|v| v.first())
        .map(|d| d.join("temp1_input").to_string_lossy().into_owned())
        .filter(|p| PathBuf::from(p).exists());

    for entry in entries {
        let name = entry.file_name().unwrap_or_default().to_string_lossy().into_owned();
        if name.starts_with("loop")
            || name.starts_with("ram")
            || name.starts_with("zram")
            || name.starts_with("dm-")
        {
            continue;
        }
        let sectors = read_i64_once(entry.join("size")).unwrap_or(0);
        if sectors <= 0 {
            continue;
        }
        let model = read_text_once(entry.join("device/model")).unwrap_or_else(|| name.clone());
        let rot = read_i64_once(entry.join("queue/rotational")).unwrap_or(0);
        let dtype = if name.starts_with("nvme") {
            "NVMe SSD"
        } else if rot == 0 {
            "SSD"
        } else {
            "HDD"
        };
        out.push(DiskMeta {
            temp_path: if name.starts_with("nvme") {
                nvme_temp.clone()
            } else {
                None
            },
            name,
            model,
            dtype: dtype.into(),
            size_bytes: (sectors as u64).saturating_mul(512),
        });
    }
    out
}

pub(super) fn discover_power_supply() -> PowerPaths {
    let mut bat_dir = None;
    let mut bat_design_uwh = None;

    if let Ok(rd) = fs::read_dir("/sys/class/power_supply") {
        let mut entries: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
        entries.sort();
        for e in entries {
            let ptype = read_text_once(e.join("type")).unwrap_or_default().to_lowercase();
            if ptype == "battery" && bat_dir.is_none() {
                bat_design_uwh = read_i64_once(e.join("energy_full_design"));
                bat_dir = Some(e);
            }
        }
    }
    PowerPaths {
        bat_dir,
        bat_design_uwh,
    }
}

pub(super) fn detect_distro() -> String {
    if let Ok(txt) = fs::read_to_string("/etc/os-release") {
        for line in txt.lines() {
            if let Some(val) = line.strip_prefix("PRETTY_NAME=") {
                return val.trim().trim_matches('"').to_string();
            }
        }
    }
    "Linux".into()
}

pub(super) fn discover_fans(hwmons: &HashMap<String, Vec<PathBuf>>) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for (chip, dirs) in hwmons {
        for hdir in dirs {
            let Ok(rd) = fs::read_dir(hdir) else { continue };
            let mut paths: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
            paths.sort();
            for p in paths {
                let n = p.file_name().unwrap_or_default().to_string_lossy().into_owned();
                if n.starts_with("fan") && n.ends_with("_input") {
                    let lbl = read_text_once(hdir.join(n.replace("_input", "_label")))
                        .unwrap_or_else(|| format!("{}:{}", chip, n.replace("_input", "")));
                    out.push((lbl, p.to_string_lossy().into_owned()));
                }
            }
        }
    }
    out
}

pub(super) fn read_primary_ipv4() -> String {
    // Zero-subprocess IPv4 lookup via POSIX getifaddrs.
    unsafe {
        let mut addrs: *mut libc::ifaddrs = std::ptr::null_mut();
        if libc::getifaddrs(&mut addrs) != 0 || addrs.is_null() {
            return "—".into();
        }
        let mut cur = addrs;
        let mut chosen = String::new();
        while !cur.is_null() {
            let ifa = &*cur;
            if !ifa.ifa_addr.is_null() && (*ifa.ifa_addr).sa_family as i32 == libc::AF_INET {
                let name = std::ffi::CStr::from_ptr(ifa.ifa_name).to_string_lossy();
                let skip = name == "lo"
                    || ["tun", "tap", "wg", "throne", "tailscale", "docker"]
                        .iter()
                        .any(|p| name.to_lowercase().starts_with(p));
                if !skip {
                    let sa = &*(ifa.ifa_addr as *const libc::sockaddr_in);
                    let ip = std::net::Ipv4Addr::from(u32::from_be(sa.sin_addr.s_addr));
                    chosen = ip.to_string();
                    break;
                }
            }
            cur = ifa.ifa_next;
        }
        libc::freeifaddrs(addrs);
        if chosen.is_empty() {
            "—".into()
        } else {
            chosen
        }
    }
}
