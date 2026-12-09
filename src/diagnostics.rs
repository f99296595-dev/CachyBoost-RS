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
                "Near thermal throttling: check cooling or switch to Balanced/Power Saver.",
                "Троттлинг рядом: проверьте кулер/термопасту или снизьте профиль TuneD.",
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
        summary: format!("{} ({})", fmt_temp(Some(temp), cfg.temp_unit), frame.gpu.driver),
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
            cfg.tr("Memory & Pagefile Pressure", "Оперативная память и файл подкачки")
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
        title: cfg.tr("CachyOS Kernel Scheduler", "Планировщик ядра CachyOS").into(),
        summary: format!("{} · {} / {}", frame.cpu.sched_ext, frame.cpu.governor, frame.cpu.epp),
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
        title: cfg.tr("CachyBoost-RS Footprint", "Потребление CachyBoost-RS").into(),
        summary: format!("{:.1} MiB RSS", frame.self_rss_mib),
        recommendation: cfg
            .tr(
                "Native Rust binary without Python/Qt6/OpenGL — ultra-low RAM footprint.",
                "Нативный бинарник на Rust без Python/Qt6/OpenGL — минимальная нагрузка на ОЗУ.",
            )
            .into(),
    }
}
