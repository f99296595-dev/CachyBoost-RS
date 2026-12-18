//! Bounded private benchmark log. Only successful numerical measurements are comparable.
use crate::benchmarks::{BenchId, BenchResult};
use crate::security::{
    config_base_dir, create_private_file, ensure_private_dir, home_dir, write_private_file_atomic,
};
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

const LIMIT: usize = 128;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Entry {
    pub timestamp_ms: u64,
    pub id: BenchId,
    pub profile: String,
    pub value: f64,
    pub unit: String,
    pub read_mib_s: Option<f64>,
    #[serde(default)]
    pub sensors: crate::lab::Sensors,
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

impl Entry {
    pub fn from_result(result: &BenchResult, profile: &str) -> Option<Self> {
        let entry = Self {
            timestamp_ms: now_ms(),
            id: result.id,
            profile: profile
                .chars()
                .filter(|c| !c.is_control())
                .take(80)
                .collect(),
            value: result.value?,
            unit: unit(result.id).into(),
            read_mib_s: result.read_mib_s,
            sensors: Default::default(),
        };
        entry.valid().then_some(entry)
    }

    fn valid(&self) -> bool {
        self.value.is_finite()
            && self.value > 0.0
            && self.unit == unit(self.id)
            && self.profile.chars().count() <= 80
            && !self.profile.chars().any(char::is_control)
            && match self.read_mib_s {
                Some(r) => self.id == BenchId::Storage && r.is_finite() && r > 0.0,
                None => self.id != BenchId::Storage,
            }
    }

    pub fn efficiency(&self) -> Option<f64> {
        if matches!(self.id, BenchId::Latency | BenchId::Storage) {
            return None;
        }
        let watts = self.sensors.watts.filter(|w| w.is_finite() && *w > 0.)?;
        Some(self.value / watts)
    }
    pub fn score(&self) -> String {
        match self.read_mib_s {
            Some(r) => format!("W {:.0} / R {:.0} MiB/s", self.value, r),
            None => format!("{:.2} {}", self.value, self.unit),
        }
    }

    pub fn delta(&self, before: &Entry) -> Option<String> {
        if before.id != self.id || !before.valid() || !self.valid() {
            return None;
        }
        let pct = |a: f64, b: f64| (a / b - 1.0) * 100.0;
        let change = pct(self.value, before.value);
        Some(match (self.read_mib_s, before.read_mib_s) {
            (Some(a), Some(b)) => format!("W {change:+.1}%  R {:+.1}%", pct(a, b)),
            _ => format!("{change:+.1}%"),
        })
    }
}

fn unit(id: BenchId) -> &'static str {
    match id {
        BenchId::CpuSingle | BenchId::CpuMulti => "MOps/s",
        BenchId::MemStream => "GiB/s",
        BenchId::Storage => "MiB/s",
        BenchId::Latency => "ns",
        #[cfg(target_os = "linux")]
        BenchId::Gpu => "FPS",
    }
}

fn path() -> Result<PathBuf, String> {
    let dir = config_base_dir().join("cachyboost-rs");
    ensure_private_dir(&dir)?;
    Ok(dir.join("benchmarks-v1.json"))
}

pub fn load() -> Result<Vec<Entry>, String> {
    read(&path()?)
}

fn read(file: &Path) -> Result<Vec<Entry>, String> {
    match fs::symlink_metadata(file) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Ok(meta) if meta.is_file() && meta.len() <= 512 * 1024 => {}
        _ => return Err("Invalid benchmark file".into()),
    }
    let bytes = fs::read(file).map_err(|e| e.to_string())?;
    let entries: Vec<Entry> = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
    if entries.len() > LIMIT || !entries.iter().all(Entry::valid) {
        return Err("Invalid benchmark measurements".into());
    }
    Ok(entries)
}

pub fn append(entry: Entry) -> Result<Vec<Entry>, String> {
    #[cfg(unix)]
    let _guard = crate::boost::linux::lock("benchmarks.lock")?;
    append_to(&path()?, entry)
}

fn append_to(file: &Path, entry: Entry) -> Result<Vec<Entry>, String> {
    let mut entries = read(file)?;
    entries.push(entry);
    if entries.len() > LIMIT {
        entries.remove(0);
    }
    let json = serde_json::to_vec(&entries).map_err(|e| e.to_string())?;
    write_private_file_atomic(file, &json)?;
    Ok(entries)
}

fn csv(entries: &[Entry]) -> String {
    use std::fmt::Write;
    let mut out = String::from(
        "timestamp_ms,test,profile,value,unit,read_mib_s,cpu_peak_c,gpu_peak_c,ppt_w,per_watt\r\n",
    );
    for e in entries {
        let mut profile = e.profile.replace('"', "\"\"");
        if profile.trim_start().starts_with(['=', '+', '-', '@']) {
            profile.insert(0, '\'');
        }
        let _ = write!(
            out,
            "{},{},\"{}\",{},{},{},{},{},{},{}\r\n",
            e.timestamp_ms,
            e.id.key(),
            profile,
            e.value,
            e.unit,
            e.read_mib_s.map(|v| v.to_string()).unwrap_or_default(),
            e.sensors.cpu_c.map(|v| v.to_string()).unwrap_or_default(),
            e.sensors.gpu_c.map(|v| v.to_string()).unwrap_or_default(),
            e.sensors.watts.map(|v| v.to_string()).unwrap_or_default(),
            e.efficiency().map(|v| v.to_string()).unwrap_or_default()
        );
    }
    out
}

pub fn export(entries: &[Entry], as_csv: bool) -> Result<PathBuf, String> {
    let (ext, bytes) = if as_csv {
        ("csv", csv(entries).into_bytes())
    } else {
        (
            "json",
            serde_json::to_vec_pretty(entries).map_err(|e| e.to_string())?,
        )
    };
    let file = home_dir().join(format!("cachyboost-bench-{}.{ext}", now_ms()));
    let mut out = create_private_file(&file)?;
    if let Err(e) = out.write_all(&bytes).and_then(|_| out.sync_all()) {
        drop(out);
        let _ = fs::remove_file(&file);
        return Err(e.to_string());
    }
    Ok(file)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn disk(write: f64, read: f64) -> Entry {
        Entry {
            timestamp_ms: 10,
            id: BenchId::Storage,
            profile: "test".into(),
            value: write,
            unit: "MiB/s".into(),
            read_mib_s: Some(read),
            sensors: Default::default(),
        }
    }

    #[test]
    fn rejects_incomplete_and_incompatible_measurements() {
        let baseline = disk(100.0, 40.0);
        let mut new = disk(120.0, 30.0);
        assert_eq!(new.delta(&baseline).as_deref(), Some("W +20.0%  R -25.0%"));
        assert!(!disk(0.0, 1.0).valid());
        assert!(!disk(1.0, f64::NAN).valid());
        new.read_mib_s = None;
        assert!(!new.valid());
        new.id = BenchId::CpuSingle;
        new.unit = "MOps/s".into();
        assert!(new.valid());
        assert!(new.delta(&baseline).is_none());
    }

    #[test]
    fn exports_escape_profile_and_preserve_units() {
        let mut row = disk(2.0, 3.0);
        row.profile = "=test,\"profile\"".into();
        let data = [row];
        assert!(csv(&data).contains("\"'=test,\"\"profile\"\"\",2,MiB/s,3"));
        let saved = serde_json::to_string(&data).unwrap();
        let loaded: Vec<Entry> = serde_json::from_str(&saved).unwrap();
        assert_eq!(loaded[0].profile, data[0].profile);
        assert_eq!(loaded[0].read_mib_s, Some(3.0));
    }

    #[test]
    fn bounded_history_and_corruption_handling() {
        let file =
            std::env::temp_dir().join(format!("cbrs-{}-{}.json", std::process::id(), now_ms()));
        let mut f = create_private_file(&file).unwrap();
        f.write_all(b"broken").unwrap();
        drop(f);
        assert!(append_to(&file, disk(10.0, 1.0)).is_err());
        assert_eq!(fs::read(&file).unwrap(), b"broken");
        let mut data = vec![disk(1.0, 2.0); LIMIT];
        data[0].value = 100.0;
        write_private_file_atomic(&file, &serde_json::to_vec(&data).unwrap()).unwrap();
        append_to(&file, disk(8.0, 5.0)).unwrap();
        let items = read(&file).unwrap();
        fs::remove_file(file).unwrap();
        assert_eq!(items.len(), LIMIT);
        assert_eq!(items[0].value, 1.0);
        assert_eq!(items[LIMIT - 1].value, 8.0);
    }
}
