//! Live system diagnostics engine (thermals, RAM/ZRAM, disk space, sched_ext, battery).

use crate::config::AppConfig;
use crate::sysfs::fmt_temp;
use crate::telemetry::TelemetryFrame;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Severity {
    Ok,
    Warn,
    Crit,
}

#[derive(Clone, Debug)]
pub struct DiagFinding {
    pub severity: Severity,
    pub title: String,
    pub summary: String,
    pub recommendation: String,
}

pub fn run_diagnostics(frame: &TelemetryFrame, cfg: &AppConfig) -> Vec<DiagFinding> {
    let mut out = Vec::with_capacity(8);

    if let Some(f) = check_cpu_thermals(frame, cfg) {
        out.push(f);
    }
    if let Some(f) = check_gpu_thermals(frame, cfg) {
        out.push(f);
    }
    out.push(check_memory(frame, cfg));
    out.push(check_root_storage(frame, cfg));
    out.push(check_scheduler(frame, cfg));
    if let Some(f) = check_battery(frame, cfg) {
        out.push(f);
    }
    out.push(check_footprint(frame, cfg));

    out
}

fn check_cpu_thermals(frame: &TelemetryFrame, cfg: &AppConfig) -> Option<DiagFinding> {
    let temp = frame.cpu.temp_c?;
    let (severity, rec) = if temp >= 92.0 {
        (
            Severity::Crit,
            cfg.tr(
                "High temperature. Check cooling and clocks under comparable load.",
                "Проверьте охлаждение и частоту при сопоставимой нагрузке.",
            ),
        )
    } else if temp >= 82.0 {
        (
            Severity::Warn,
            cfg.tr(
                "Elevated CPU temperature under load. Monitor fan RPM.",
                "Высокая температура CPU под нагрузкой. Следите за вентиляторами.",
            ),
        )
    } else {
        (
            Severity::Ok,
            cfg.tr(
                "CPU temperature is well within safe limits.",
                "Температура процессора в норме.",
            ),
        )
    };

    Some(DiagFinding {
        severity,
        title: cfg.tr("CPU Thermals", "Температура CPU").into(),
        summary: format!(
            "{} · {:.0}%",
            fmt_temp(Some(temp), cfg.temp_unit),
            frame.cpu.total_load
        ),
        recommendation: rec.into(),
    })
}

fn check_gpu_thermals(frame: &TelemetryFrame, cfg: &AppConfig) -> Option<DiagFinding> {
    if !frame.gpu.present {
        return None;
    }
    let temp = frame.gpu.temp_c?;
    let severity = if temp >= 90.0 {
        Severity::Crit
    } else if temp >= 80.0 {
        Severity::Warn
    } else {
        Severity::Ok
    };
    let rec = if severity == Severity::Ok {
        cfg.tr(
            "GPU thermal headroom is healthy.",
            "Видеочип работает в нормальном тепловом режиме.",
        )
    } else {
        cfg.tr(
            "Open LACT to inspect fan curve or power limit.",
            "Откройте LACT для проверки кривой вентиляторов / лимита мощности.",
        )
    };

    Some(DiagFinding {
        severity,
        title: cfg.tr("GPU Thermals", "Температура GPU").into(),
        summary: format!(
            "{} ({})",
            fmt_temp(Some(temp), cfg.temp_unit),
            frame.gpu.driver
        ),
        recommendation: rec.into(),
    })
}

fn check_memory(frame: &TelemetryFrame, cfg: &AppConfig) -> DiagFinding {
    let used_pct = frame.mem.percent_used;
    let severity = if used_pct >= 90.0 {
        Severity::Crit
    } else if used_pct >= 78.0 {
        Severity::Warn
    } else {
        Severity::Ok
    };
    let zram_note = match &frame.mem.zram {
        Some(z) => format!("ZRAM {} ({:.2}x)", z.algo, z.ratio),
        None if cfg!(windows) => format!("Pagefile {:.0}%", frame.mem.swap_pct),
        None => cfg.tr("ZRAM inactive", "ZRAM не активен").into(),
    };
    let rec = if severity == Severity::Ok {
        cfg.tr(
            "Healthy memory headroom with low swap pressure.",
            "Свободной памяти достаточно, свопинг минимален.",
        )
    } else {
        cfg.tr(
            "Inspect top RSS consumers in the Processes tab.",
            "Закройте тяжёлые вкладки/процессы во вкладке «Процессы».",
        )
    };

    DiagFinding {
        severity,
        title: if cfg!(windows) {
            cfg.tr(
                "Memory & Pagefile Pressure",
                "Оперативная память и файл подкачки",
            )
        } else {
            cfg.tr("Memory & ZRAM Pressure", "Оперативная память и ZRAM")
        }
        .into(),
        summary: format!("{:.1}% RAM · {}", used_pct, zram_note),
        recommendation: rec.into(),
    }
}

fn check_root_storage(frame: &TelemetryFrame, cfg: &AppConfig) -> DiagFinding {
    let pct = frame.storage.root_pct;
    let severity = if pct >= 92.0 {
        Severity::Crit
    } else if pct >= 82.0 {
        Severity::Warn
    } else {
        Severity::Ok
    };
    let rec = if severity == Severity::Ok {
        cfg.tr(
            "Plenty of free space on system partition.",
            "Достаточно места на системном разделе.",
        )
    } else if cfg!(windows) {
        cfg.tr(
            "Clean %TEMP% in the System tab or run Windows Disk Cleanup (cleanmgr).",
            "Очистите %TEMP% во вкладке «Система» или запустите очистку диска (cleanmgr).",
        )
    } else {
        cfg.tr(
            "Clean pacman cache (`paccache -r`) or prune old Btrfs snapshots.",
            "Очистите кэш pacman (`paccache -r`) или старые Btrfs-снимки.",
        )
    };

    DiagFinding {
        severity,
        title: if cfg!(windows) {
            cfg.tr("System Drive (C:)", "Системный диск (C:)")
        } else {
            cfg.tr("Root Storage (/)", "Дисковое пространство (/)")
        }
        .into(),
        summary: format!("{:.1}% {}", pct, cfg.tr("used", "занято")),
        recommendation: rec.into(),
    }
}

fn check_scheduler(frame: &TelemetryFrame, cfg: &AppConfig) -> DiagFinding {
    if cfg!(windows) {
        return DiagFinding {
            severity: Severity::Ok,
            title: cfg.tr("Windows Power & Scheduler", "План питания и планировщик Windows").into(),
            summary: format!("{} · {}", frame.cpu.sched_ext, frame.system.active_profile),
            recommendation: cfg
                .tr(
                    "Switch between Power Saver, Balanced, High or Ultimate Performance in Performance.",
                    "Переключайте схемы питания во вкладке «Производительность».",
                )
                .into(),
        };
    }

    let scx_ok = !frame.cpu.sched_ext.is_empty() && frame.cpu.sched_ext != "EEVDF";
    let rec = if scx_ok {
        cfg.tr(
            "sched_ext BPF scheduler active for low latency.",
            "sched_ext активен — отличная отзывчивость системы.",
        )
    } else {
        cfg.tr(
            "Using stock EEVDF. You can switch to scx_bpfland or scx_lavd in Performance.",
            "Используется штатный EEVDF. В «Производительности» можно включить scx_bpfland/scx_lavd.",
        )
    };

    DiagFinding {
        severity: Severity::Ok,
        title: cfg
            .tr("CachyOS Kernel Scheduler", "Планировщик ядра CachyOS")
            .into(),
        summary: format!(
            "{} · {} / {}",
            frame.cpu.sched_ext, frame.cpu.governor, frame.cpu.epp
        ),
        recommendation: rec.into(),
    }
}

fn check_battery(frame: &TelemetryFrame, cfg: &AppConfig) -> Option<DiagFinding> {
    if !frame.power.has_battery {
        return None;
    }
    let health = frame.power.health_pct?;
    let severity = if health < 65.0 {
        Severity::Crit
    } else if health < 80.0 {
        Severity::Warn
    } else {
        Severity::Ok
    };
    let rec = if severity == Severity::Ok {
        cfg.tr(
            "Battery wear level is healthy.",
            "Износ аккумулятора в пределах нормы.",
        )
    } else {
        cfg.tr(
            "Consider setting an 80% charge threshold to slow degradation.",
            "Рекомендуется ограничить порог заряда 80% для продления ресурса.",
        )
    };

    Some(DiagFinding {
        severity,
        title: cfg.tr("Battery Health", "Здоровье аккумулятора").into(),
        summary: format!("{:.1}% · {}", health, frame.power.status),
        recommendation: rec.into(),
    })
}

fn check_footprint(frame: &TelemetryFrame, cfg: &AppConfig) -> DiagFinding {
    DiagFinding {
        severity: Severity::Ok,
        title: cfg
            .tr("CachyBoost-RS Footprint", "Потребление CachyBoost-RS")
            .into(),
        summary: format!("{:.1} MiB RSS", frame.self_rss_mib),
        recommendation: cfg
            .tr(
                "Native Rust binary without Python/Qt6/OpenGL — ultra-low RAM footprint.",
                "Нативный бинарник на Rust без Python/Qt6/OpenGL — минимальная нагрузка на ОЗУ.",
            )
            .into(),
    }
}

/// Linux PSI "some": share of time at least one task was stalled, averaged over 10s.
#[derive(Clone, Copy, Default)]
pub struct Pressure([Option<f32>; 3]);

impl Pressure {
    pub fn read() -> Self {
        #[cfg(target_os = "linux")]
        {
            Self(["cpu", "memory", "io"].map(|resource| {
                let text = std::fs::read_to_string(format!("/proc/pressure/{resource}")).ok()?;
                parse_pressure(&text)
            }))
        }
        #[cfg(not(target_os = "linux"))]
        Self::default()
    }

    pub fn summary(self) -> String {
        ["CPU", "RAM", "I/O"]
            .into_iter()
            .zip(self.0)
            .map(|(key, value)| match value {
                Some(x) => format!("{key} {x:.2}%"),
                None => format!("{key} N/A"),
            })
            .collect::<Vec<_>>()
            .join("   ·   ")
    }

    pub fn advice(self, cfg: &AppConfig) -> (bool, String) {
        let strongest = self
            .0
            .into_iter()
            .enumerate()
            .filter_map(|(i, v)| Some((i, v.filter(|x| *x >= 5.0)?)))
            .max_by(|a, b| a.1.total_cmp(&b.1));
        let Some((index, value)) = strongest else {
            return (
                false,
                if self.0.contains(&None) {
                    cfg.tr("Incomplete PSI data", "Часть данных PSI недоступна")
                } else {
                    cfg.tr("No significant stalls", "Существенных задержек нет")
                }
                .into(),
            );
        };
        let tip = match index {
            0 => cfg.tr(
                "CPU: check competing processes",
                "CPU: проверьте фоновые процессы",
            ),
            1 => cfg.tr("RAM: inspect swap activity", "RAM: проверьте подкачку"),
            _ => cfg.tr(
                "I/O: check disk transfers",
                "I/O: проверьте операции с диском",
            ),
        };
        let confidence = if value >= 15.0 {
            cfg.tr("high signal", "сильный сигнал")
        } else {
            cfg.tr("moderate signal", "умеренный сигнал")
        };
        (true, format!("{tip} · {confidence}"))
    }
}

#[cfg(any(test, target_os = "linux"))]
fn parse_pressure(raw: &str) -> Option<f32> {
    let line = raw.lines().find(|line| line.starts_with("some "))?;
    let value = line
        .split_whitespace()
        .find_map(|field| field.strip_prefix("avg10="))?;
    value.parse().ok().filter(|v| (0.0..=100.0).contains(v))
}

#[test]
fn pressure_uses_some_avg10_and_validates_missing_measurements() {
    assert_eq!(
        parse_pressure("full avg10=9\nsome avg60=2 avg10=0.25"),
        Some(0.25)
    );
    for raw in [
        "",
        "full avg10=7",
        "some avg10=nan",
        "some avg10=101",
        "some avg10=-1",
    ] {
        assert_eq!(parse_pressure(raw), None);
    }
    let cfg = AppConfig::default();
    assert!(!Pressure::default().advice(&cfg).0);
    assert!(Pressure([Some(6.0), None, Some(15.0)])
        .advice(&cfg)
        .1
        .contains("I/O"));
}

/// A correlation, never a firmware-limit assertion. Require continuous high
/// utilization and at least 3s of baseline followed by 3s of hotter samples.
pub fn possible_throttling(h: &crate::ring_buffer::HistoryStore) -> bool {
    let w = h.window(crate::config::ChartWindow::ALL[0]);
    let mut baseline = Vec::new();
    let mut hot = Vec::new();
    let mut prev = 0.;
    for i in w.indices().rev() {
        let age = w.age(i).as_secs_f32();
        if age > 12. {
            break;
        }
        if age - prev > 2.6 || h.cpu_load.get(i) < 80. {
            return false;
        }
        prev = age;
        let t = h.cpu_temp.get(i);
        let clock = h.cpu_clock.get(i);
        if !clock.is_finite() || clock <= 0. || !t.is_finite() {
            return false;
        }
        if age <= 5. {
            if t < 85. {
                return false;
            }
            hot.push((age, clock, t));
        } else {
            baseline.push((age, clock, t));
        }
    }
    let mean = |v: &[(f32, f32, f32)]| {
        let n = v.len() as f32;
        (
            v.iter().map(|p| p.1).sum::<f32>() / n,
            v.iter().map(|p| p.2).sum::<f32>() / n,
        )
    };
    if [hot.as_slice(), baseline.as_slice()]
        .iter()
        .any(|v| v.len() < 3 || v[v.len() - 1].0 - v[0].0 < 3.)
    {
        return false;
    }
    let (a, t) = mean(&baseline);
    let (b, u) = mean(&hot);
    b <= a * 0.85 && u >= t + 3.
}

#[test]
fn heat_signal_needs_load_temperature_and_clock_evidence() {
    use std::time::{Duration, Instant};
    let mut history = crate::ring_buffer::HistoryStore::default();
    let mut f = TelemetryFrame::default();
    let start = Instant::now();
    for i in 0..=12 {
        f.cpu.total_load = 90.;
        f.cpu.temp_c = Some(if i < 7 { 80. } else { 89. });
        f.cpu.avg_freq_mhz = Some(if i < 7 { 3500. } else { 2700. });
        history.push(start + Duration::from_secs(i), &f);
    }
    assert!(possible_throttling(&history));
    f.cpu.temp_c = None;
    history.push(start + Duration::from_secs(13), &f);
    assert!(!possible_throttling(&history));
}
