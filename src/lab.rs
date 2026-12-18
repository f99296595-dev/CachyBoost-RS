//! Measurements taken by a watcher separate from the benchmark kernel.
use crate::benchmarks::{BenchId, BenchResult};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct Sensors {
    pub cpu_c: Option<f64>,
    pub gpu_c: Option<f64>,
    pub watts: Option<f64>,
}

#[derive(Default)]
struct Watch {
    cpu: Vec<PathBuf>,
    gpu: Vec<PathBuf>,
    ppt: Vec<PathBuf>,
    s: Sensors,
    sum: f64,
    n: usize,
    missing: bool,
}

fn number(p: &std::path::Path) -> Option<f64> {
    std::fs::read_to_string(p)
        .ok()?
        .trim()
        .parse::<f64>()
        .ok()
        .filter(|v| v.is_finite())
}

impl Watch {
    fn new() -> Self {
        let mut w = Self::default();
        for entry in std::fs::read_dir("/sys/class/hwmon")
            .into_iter()
            .flatten()
            .flatten()
        {
            let path = entry.path();
            let name = std::fs::read_to_string(path.join("name")).unwrap_or_default();
            match name.trim() {
                "k10temp" | "coretemp" | "zenpower" => w.cpu.push(path.join("temp1_input")),
                "amdgpu" => {
                    w.gpu.push(path.join("temp1_input"));
                    if std::fs::read_to_string(path.join("power1_label"))
                        .is_ok_and(|s| s.trim() == "PPT")
                    {
                        w.ppt.push(path.join("power1_input"));
                    }
                }
                _ => (),
            }
        }
        w
    }
    fn sample(&mut self) -> bool {
        for (paths, peak) in [
            (&self.cpu, &mut self.s.cpu_c),
            (&self.gpu, &mut self.s.gpu_c),
        ] {
            for p in paths {
                if let Some(t) = number(p)
                    .map(|v| v / 1000.)
                    .filter(|v| (-40.0..=150.).contains(v))
                {
                    *peak = Some(peak.unwrap_or(t).max(t));
                }
            }
        }
        if let [path] = self.ppt.as_slice() {
            if let Some(w) = number(path).map(|v| v / 1e6).filter(|v| *v > 0.) {
                self.sum += w;
                self.n += 1;
            } else {
                self.missing = true
            }
        }
        self.s.cpu_c.is_some_and(|t| t >= 90.) || self.s.gpu_c.is_some_and(|t| t >= 90.)
    }
}

pub fn measure(id: BenchId, stop: &AtomicBool) -> (BenchResult, Sensors) {
    if stop.load(Ordering::Relaxed) {
        return (BenchResult::error(id, "Cancelled"), Sensors::default());
    }
    let mut watch = Watch::new();
    #[cfg(target_os = "linux")]
    let before = crate::sysfs::read_text_once("/etc/tuned/active_profile");
    if watch.sample() {
        stop.store(true, Ordering::Relaxed);
        return (BenchResult::error(id, "Temperature ≥ 90 °C"), watch.s);
    }
    watch.sum = 0.;
    watch.n = 0;
    let start = Instant::now();
    let mut hot = false;
    let mut timed_out = false;
    let result = thread::scope(|scope| {
        let worker = scope.spawn(|| {
            let mut r = id.run(stop);
            let mut total = r.value.unwrap_or_default();
            let mut count = 1;
            // Keep the workload active for multiple hardware sensor refresh periods.
            while matches!(
                id,
                BenchId::CpuSingle | BenchId::CpuMulti | BenchId::MemStream
            ) && start.elapsed() < Duration::from_secs(2)
                && !stop.load(Ordering::Relaxed)
                && r.value.is_some()
            {
                r = id.run(stop);
                total += r.value.unwrap_or_default();
                count += 1;
            }
            if count > 1 && r.value.is_some() {
                let v = total / count as f64;
                r.value = Some(v);
                r.score = format!(
                    "{v:.2} {}",
                    if id == BenchId::MemStream {
                        "GiB/s"
                    } else {
                        "MOps/s"
                    }
                );
                r.detail = format!("Mean · {count} runs");
            }
            r
        });
        while !worker.is_finished() {
            thread::sleep(Duration::from_millis(100));
            if worker.is_finished() {
                break;
            }
            hot |= watch.sample();
            timed_out |= start.elapsed() >= Duration::from_secs(15);
            if hot || timed_out {
                stop.store(true, Ordering::Relaxed);
            }
        }
        worker
            .join()
            .unwrap_or_else(|_| BenchResult::error(id, "Worker error"))
    });
    hot |= watch.sample();
    if hot || timed_out || stop.load(Ordering::Relaxed) {
        stop.store(true, Ordering::Relaxed);
        return (
            BenchResult::error(
                id,
                if hot {
                    "Temperature ≥ 90 °C"
                } else if timed_out {
                    "Timeout"
                } else {
                    "Cancelled"
                },
            ),
            watch.s,
        );
    }
    #[cfg(target_os = "linux")]
    if crate::sysfs::read_text_once("/etc/tuned/active_profile") != before {
        stop.store(true, Ordering::Relaxed);
        return (BenchResult::error(id, "TuneD profile changed"), watch.s);
    }
    if watch.n >= 10 && !watch.missing {
        watch.s.watts = Some(watch.sum / watch.n as f64);
    }
    (result, watch.s)
}

#[cfg(target_os = "linux")]
pub fn gpu(cancel: &AtomicBool) -> BenchResult {
    use crate::security::resolve_trusted_bin;
    use std::{
        io::{BufRead, BufReader},
        process::{Command, Stdio},
    };
    let error = |s| BenchResult::error(BenchId::Gpu, s);
    let (Some(cmd), Some(buf)) = (
        resolve_trusted_bin("glxgears"),
        resolve_trusted_bin("stdbuf"),
    ) else {
        return error("Install mesa-utils and coreutils");
    };
    let mut command = Command::new(buf);
    // End GLX even if the GUI is killed while a test is in progress.
    use std::os::unix::process::CommandExt;
    let parent = std::process::id();
    unsafe {
        command.pre_exec(move || {
            if libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL) != 0 {
                return Err(std::io::Error::last_os_error());
            }
            if libc::getppid() as u32 != parent {
                libc::_exit(1);
            }
            Ok(())
        });
    }
    let Ok(mut child) = command
        .arg("-oL")
        .arg(cmd)
        .args(["-info", "-geometry", "640x480", "-swapinterval", "0"])
        .env("LC_ALL", "C")
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
    else {
        return error("GLX unavailable");
    };
    let reader = BufReader::new(child.stdout.take().unwrap());
    let (tx, rx) = std::sync::mpsc::channel();
    thread::spawn(move || {
        let mut renderer = String::new();
        for line in reader.lines().map_while(Result::ok) {
            if line.starts_with("GL_RENDERER") {
                renderer = line.to_ascii_lowercase();
            }
            if let Some(fps) = parse_fps(&line, &renderer) {
                let _ = tx.send(fps);
                break;
            }
        }
    });
    let start = Instant::now();
    let result = loop {
        if cancel.load(Ordering::Relaxed) || start.elapsed() > Duration::from_secs(9) {
            break error("GLX stopped or timed out");
        }
        match rx.recv_timeout(Duration::from_millis(100)) {
            Ok(v) => {
                break BenchResult {
                    id: BenchId::Gpu,
                    score: format!("{v:.2} FPS"),
                    value: Some(v),
                    read_mib_s: None,
                    detail: "GLX · 640 × 480".into(),
                }
            }
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                break error("Hardware GLX or XWayland unavailable")
            }
            _ => (),
        }
    };
    let _ = child.kill();
    let _ = child.wait();
    result
}

#[cfg(target_os = "linux")]
fn parse_fps(line: &str, renderer: &str) -> Option<f64> {
    if renderer.is_empty()
        || ["llvmpipe", "softpipe", "swrast", "software", "swiftshader"]
            .iter()
            .any(|name| renderer.contains(name))
        || !line.contains(" frames in ")
    {
        return None;
    }
    line.split_once(" = ")?
        .1
        .strip_suffix(" FPS")?
        .parse::<f64>()
        .ok()
        .filter(|v| v.is_finite() && *v > 0.)
}

#[cfg(target_os = "linux")]
#[test]
fn rejects_software_gl_and_incomplete_output() {
    let s = "345 frames in 5.0 seconds = 69.000 FPS";
    assert_eq!(parse_fps(s, "radeonsi"), Some(69.));
    assert_eq!(parse_fps(s, "llvmpipe"), None);
    assert_eq!(parse_fps("no display", "radeonsi"), None);
}

/// Prefer lower peak temperatures only among comparably fast, efficient runs.
pub fn balanced<'a>(
    rows: &[(&'a crate::bench_history::Entry, f64)],
) -> Option<&'a crate::bench_history::Entry> {
    if rows.len() < 2
        || rows
            .iter()
            .any(|(e, _)| e.sensors.cpu_c.is_none() || e.sensors.gpu_c.is_none())
    {
        return None;
    }
    let speed = rows.iter().map(|(e, _)| e.value).reduce(f64::max)?;
    let eff = rows.iter().map(|(_, v)| *v).reduce(f64::max)?;
    let peak = |e: &crate::bench_history::Entry| {
        e.sensors
            .cpu_c
            .unwrap_or_default()
            .max(e.sensors.gpu_c.unwrap_or_default())
    };
    rows.iter()
        .filter(|(e, v)| e.value >= speed * 0.95 && *v >= eff * 0.90)
        .map(|(e, _)| *e)
        .min_by(|a, b| peak(a).total_cmp(&peak(b)))
}

#[test]
fn no_power_no_efficiency_or_ranking() {
    let mut a = crate::bench_history::Entry {
        timestamp_ms: 1,
        id: BenchId::CpuSingle,
        profile: "balanced".into(),
        value: 100.,
        unit: "MOps/s".into(),
        read_mib_s: None,
        sensors: Sensors::default(),
    };
    assert_eq!(a.efficiency(), None);
    a.sensors = Sensors {
        cpu_c: Some(70.),
        gpu_c: Some(50.),
        watts: Some(20.),
    };
    let mut b = a.clone();
    b.value = 96.;
    b.sensors.cpu_c = Some(60.);
    b.profile = "eco".into();
    assert_eq!(a.efficiency(), Some(5.));
    assert_eq!(balanced(&[(&a, 5.), (&b, 4.8)]).unwrap().profile, "eco");
    b.sensors.gpu_c = None;
    assert!(balanced(&[(&a, 5.), (&b, 4.8)]).is_none());
}
#[test]
fn cancellation_prevents_a_new_run() {
    let (result, sensors) = measure(BenchId::CpuMulti, &AtomicBool::new(true));
    assert!(result.value.is_none() && sensors.watts.is_none());
}
