//! Cross-platform formatters + Linux cached-FD `pread()` reader for `/proc` and `/sys`.

#[cfg(unix)]
use std::collections::{HashMap, HashSet};
#[cfg(unix)]
use std::fs::{self, File};
#[cfg(unix)]
use std::os::unix::fs::FileExt;
#[cfg(unix)]
use std::path::{Path, PathBuf};
#[cfg(unix)]
use std::time::Instant;

use crate::config::{Lang, TempUnit};

#[cfg(unix)]
pub struct FastSysReader {
    fds: HashMap<String, File>,
    errors: HashSet<String>,
    buf: Vec<u8>,
}

#[cfg(unix)]
impl Default for FastSysReader {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(unix)]
impl FastSysReader {
    pub fn new() -> Self {
        Self {
            fds: HashMap::with_capacity(64),
            errors: HashSet::new(),
            buf: vec![0u8; 8192],
        }
    }

    pub fn read_bytes(&mut self, path: &str) -> Option<&[u8]> {
        if self.errors.contains(path) {
            return None;
        }
        if !self.fds.contains_key(path) {
            match File::open(path) {
                Ok(f) => {
                    self.fds.insert(path.to_string(), f);
                }
                Err(_) => {
                    self.errors.insert(path.to_string());
                    return None;
                }
            }
        }
        loop {
            let file = self.fds.get(path)?;
            match file.read_at(&mut self.buf, 0) {
                Ok(n) if n == self.buf.len() && self.buf.len() < 65536 => {
                    // Grow buffer dynamically for large /proc/stat on 32-128 thread CPUs
                    self.buf.resize(self.buf.len() * 2, 0);
                }
                Ok(n) => return Some(&self.buf[..n]),
                Err(_) => {
                    self.fds.remove(path);
                    return None;
                }
            }
        }
    }

    pub fn read_text(&mut self, path: &str) -> Option<String> {
        let bytes = self.read_bytes(path)?;
        Some(String::from_utf8_lossy(bytes).trim().to_string())
    }

    pub fn read_i64(&mut self, path: &str) -> Option<i64> {
        let bytes = self.read_bytes(path)?;
        std::str::from_utf8(bytes).ok()?.trim().parse::<i64>().ok()
    }
}

/// Deduplicates slow shared kernel hwmon files (e.g. amdgpu SMU power1_input) across collectors.
#[cfg(unix)]
pub struct SharedSensorCache {
    reader: FastSysReader,
    realpaths: HashMap<String, String>,
    values: HashMap<String, (Instant, Option<i64>)>,
}

#[cfg(unix)]
impl Default for SharedSensorCache {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(unix)]
impl SharedSensorCache {
    pub fn new() -> Self {
        Self {
            reader: FastSysReader::new(),
            realpaths: HashMap::new(),
            values: HashMap::new(),
        }
    }

    pub fn read_i64(&mut self, path: &str, ttl_ms: u64) -> Option<i64> {
        let key = if let Some(rp) = self.realpaths.get(path) {
            rp.clone()
        } else {
            let rp = fs::canonicalize(path)
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_else(|_| path.to_string());
            self.realpaths.insert(path.to_string(), rp.clone());
            rp
        };
        let now = Instant::now();
        if let Some((ts, val)) = self.values.get(&key) {
            if now.duration_since(*ts).as_millis() < ttl_ms as u128 {
                return *val;
            }
        }
        let val = self.reader.read_i64(&key);
        self.values.insert(key, (now, val));
        val
    }
}

#[cfg(unix)]
pub fn read_text_once(path: impl AsRef<Path>) -> Option<String> {
    fs::read_to_string(path).ok().map(|s| s.trim().to_string())
}

#[cfg(unix)]
pub fn read_i64_once(path: impl AsRef<Path>) -> Option<i64> {
    read_text_once(path)?.parse::<i64>().ok()
}

#[cfg(unix)]
pub fn discover_hwmon_dirs() -> HashMap<String, Vec<PathBuf>> {
    let mut map: HashMap<String, Vec<PathBuf>> = HashMap::new();
    let Ok(rd) = fs::read_dir("/sys/class/hwmon") else {
        return map;
    };
    let mut entries: Vec<PathBuf> = rd.filter_map(|e| e.ok().map(|e| e.path())).collect();
    entries.sort();
    for entry in entries {
        if let Some(name) = read_text_once(entry.join("name")) {
            map.entry(name.to_lowercase()).or_default().push(entry);
        }
    }
    map
}

pub fn fmt_bytes(bytes: u64) -> String {
    const KIB: f64 = 1024.0;
    const MIB: f64 = KIB * 1024.0;
    const GIB: f64 = MIB * 1024.0;
    const TIB: f64 = GIB * 1024.0;
    let b = bytes as f64;
    if b < KIB {
        format!("{} B", bytes)
    } else if b < MIB {
        format!("{:.1} KiB", b / KIB)
    } else if b < GIB {
        format!("{:.1} MiB", b / MIB)
    } else if b < TIB {
        format!("{:.1} GiB", b / GIB)
    } else {
        format!("{:.2} TiB", b / TIB)
    }
}

pub fn fmt_rate(bps: f64) -> String {
    const KIB: f64 = 1024.0;
    const MIB: f64 = KIB * 1024.0;
    const GIB: f64 = MIB * 1024.0;
    if bps < KIB {
        format!("{:.0} B/s", bps)
    } else if bps < MIB {
        format!("{:.1} KiB/s", bps / KIB)
    } else if bps < GIB {
        format!("{:.2} MiB/s", bps / MIB)
    } else {
        format!("{:.2} GiB/s", bps / GIB)
    }
}

pub fn fmt_temp(temp_c: Option<f32>, unit: TempUnit) -> String {
    unit.format(temp_c)
}

pub fn fmt_freq(mhz: Option<f32>) -> String {
    match mhz {
        Some(m) if m >= 1000.0 => format!("{:.2} GHz", m / 1000.0),
        Some(m) if m > 0.0 => format!("{:.0} MHz", m),
        _ => "N/A".to_string(),
    }
}

pub fn fmt_uptime(secs: u64, lang: Lang) -> String {
    let days = secs / 86400;
    let hours = (secs % 86400) / 3600;
    let mins = (secs % 3600) / 60;
    let s = secs % 60;
    match lang {
        Lang::Ru if days > 0 => format!("{}д {:02}ч {:02}м", days, hours, mins),
        Lang::Ru => format!("{:02}ч {:02}м {:02}с", hours, mins, s),
        Lang::En if days > 0 => format!("{}d {:02}h {:02}m", days, hours, mins),
        Lang::En => format!("{:02}h {:02}m {:02}s", hours, mins, s),
    }
}

pub fn fmt_duration_hm(secs: u64, lang: Lang) -> String {
    let hours = secs / 3600;
    let mins = (secs % 3600) / 60;
    match lang {
        Lang::Ru => format!("~{}ч {:02}м", hours, mins),
        Lang::En => format!("~{}h {:02}m", hours, mins),
    }
}
