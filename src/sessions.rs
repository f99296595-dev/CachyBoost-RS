//! Steam launch integration. No Steam configuration writes, shell evaluation or PID polling.
use crate::{
    boost::linux::{lock, Change},
    gaming::HudPreset,
    integrations::TunedProfile,
    ring_buffer::HistoryStore,
    security::{
        config_base_dir, ensure_private_dir, resolve_trusted_bin, write_private_file_atomic,
    },
    telemetry::TelemetryEngine,
};
use serde::{Deserialize, Serialize};
use std::{
    ffi::OsString,
    fs,
    path::PathBuf,
    process::Command,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Rule {
    pub profile: Option<TunedProfile>,
    pub gamemode: bool,
    pub hud: Option<HudPreset>,
    pub wayland: bool,
}

#[derive(Clone, Debug)]
pub struct Editor {
    pub id: u32,
    pub name: String,
    pub rule: Rule,
    pub history: Vec<Session>,
}

fn path(name: &str) -> Result<PathBuf, String> {
    let dir = config_base_dir().join("cachyboost-rs");
    ensure_private_dir(&dir)?;
    Ok(dir.join(name))
}
fn read<T: serde::de::DeserializeOwned + Default>(name: &str) -> Result<T, String> {
    let p = path(name)?;
    match fs::symlink_metadata(&p) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(T::default()),
        Ok(meta) if meta.is_file() && meta.len() <= 1024 * 1024 => {
            serde_json::from_slice(&fs::read(p).map_err(|e| e.to_string())?)
                .map_err(|e| e.to_string())
        }
        _ => Err("Invalid session file".into()),
    }
}
fn save<T: Serialize>(name: &str, data: &T) -> Result<(), String> {
    let bytes = serde_json::to_vec(data).map_err(|e| e.to_string())?;
    write_private_file_atomic(&path(name)?, &bytes)
}
fn rule_name(id: u32) -> String {
    format!("steam-{id}.json")
}
const HISTORY: &str = "game-sessions.json";
impl Editor {
    pub fn open(id: u32, name: String) -> Result<Self, String> {
        let history: Vec<Session> = read(HISTORY)?;
        Ok(Self {
            id,
            name,
            rule: read(&rule_name(id))?,
            history: history.into_iter().rev().filter(|s| s.id == id).collect(),
        })
    }
    pub fn save_command(&self, safe: bool) -> Result<String, String> {
        if self.rule.profile.is_some() && (safe || self.rule.gamemode) {
            return Err("TuneD: unlock controls and disable GameMode".into());
        }
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let exe = exe
            .to_str()
            .filter(|s| !s.contains(['\n', '\r', '%']))
            .ok_or("Unsupported path")?;
        let quoted = exe.replace('\'', "'\\''");
        save(&rule_name(self.id), &self.rule)?;
        Ok(format!(
            "'{quoted}' --steam-session {} -- %command%",
            self.id
        ))
    }
}

#[derive(Clone, Default, Debug, Serialize, Deserialize)]
pub struct Stats {
    n: u64,
    pub min: f32,
    pub max: f32,
    pub mean: f32,
    m2: f64,
}
impl Stats {
    pub fn add(&mut self, value: Option<f32>) {
        let Some(v) = value.filter(|v| v.is_finite()) else {
            return;
        };
        if self.n == 0 {
            self.min = v;
            self.max = v
        }
        self.n += 1;
        self.min = self.min.min(v);
        self.max = self.max.max(v);
        let d = v - self.mean;
        self.mean += d / self.n as f32;
        self.m2 += d as f64 * (v - self.mean) as f64;
    }
    pub fn summary(&self) -> String {
        if self.n == 0 {
            return "N/A".into();
        }
        format!("{:.0} / {:.0} / {:.0}", self.min, self.mean, self.max)
    }
    pub fn deviation(&self) -> Option<f64> {
        (self.n > 1).then(|| (self.m2 / self.n as f64).max(0.).sqrt())
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Session {
    pub id: u32,
    pub started: u64,
    pub secs: u64,
    pub profile: String,
    pub cpu: Stats,
    pub gpu: Stats,
    pub temp: Stats,
    pub mhz: Stats,
}

fn monitor(id: u32, child: &mut std::process::Child) -> Result<(i32, Session), String> {
    let start = Instant::now();
    let mut engine = TelemetryEngine::new();
    let mut ring = HistoryStore::default();
    let mut s = Session {
        id,
        started: SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs(),
        ..Default::default()
    };
    let mut first = true;
    loop {
        let f = engine.collect(&mut ring);
        if first {
            s.profile = f.system.active_profile.chars().take(80).collect();
        } else {
            s.cpu.add(Some(f.cpu.total_load));
            s.gpu.add(f.gpu.load_pct);
            s.temp.add(f.cpu.temp_c);
            s.mhz.add(f.cpu.avg_freq_mhz);
        }
        first = false;
        for _ in 0..8 {
            if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
                s.secs = start.elapsed().as_secs();
                return Ok((status.code().unwrap_or(1), s));
            }
            std::thread::sleep(Duration::from_millis(250));
        }
    }
}

fn store(s: Session) -> Result<(), String> {
    let _guard = lock("sessions.lock")?;
    let mut history: Vec<Session> = read(HISTORY)?;
    history.push(s);
    history.drain(..history.len().saturating_sub(100));
    save(HISTORY, &history)
}

pub fn launch(args: Vec<OsString>) -> Result<i32, String> {
    if unsafe { libc::geteuid() } == 0 || args.len() < 3 || args[1] != "--" {
        return Err("Invalid Steam invocation".into());
    }
    let id = args[0]
        .to_str()
        .and_then(|v| v.parse::<u32>().ok())
        .filter(|v| *v != 0)
        .ok_or("Invalid AppID")?;
    let matches = std::env::var("SteamAppId")
        .ok()
        .and_then(|s| s.parse::<u32>().ok())
        == Some(id);
    let rule: Rule = if matches {
        read(&rule_name(id)).unwrap_or_default()
    } else {
        Rule::default()
    };
    let mut parts = Vec::<OsString>::new();
    if rule.gamemode {
        if let Some(p) = resolve_trusted_bin("gamemoderun") {
            parts.push(p.into())
        }
    }
    if rule.hud.is_some() {
        if let Some(p) = resolve_trusted_bin("mangohud") {
            parts.push(p.into())
        }
    }
    parts.extend(args.into_iter().skip(2));
    let mut command = Command::new(&parts[0]);
    command.args(&parts[1..]);
    if rule.wayland {
        command.env("PROTON_ENABLE_WAYLAND", "1");
    }
    if let Some(cfg) = rule
        .hud
        .and_then(HudPreset::env_config)
        .and_then(|s| s.strip_prefix("MANGOHUD_CONFIG="))
    {
        command.env("MANGOHUD_CONFIG", cfg);
    }
    let change = rule
        .profile
        .filter(|_| !rule.gamemode)
        .and_then(|p| Change::begin(Some(p)).map_err(|e| eprintln!("{e}")).ok());
    let result = command
        .spawn()
        .map_err(|e| e.to_string())
        .and_then(|mut child| monitor(id, &mut child));
    if let Some(c) = change {
        if let Err(e) = c.restore() {
            eprintln!("TuneD restore: {e}")
        }
    }
    let (code, s) = result?;
    if matches {
        if let Err(e) = store(s) {
            eprintln!("CachyBoost: {e}")
        }
    }
    Ok(code)
}

#[test]
fn session_stats_skip_missing() {
    let mut s = Stats::default();
    s.add(None);
    assert_eq!(s.summary(), "N/A");
    for v in [2., 4., f32::NAN] {
        s.add(Some(v))
    }
    assert_eq!(s.deviation(), Some(1.));
    assert_eq!(s.summary(), "2 / 3 / 4");
}
