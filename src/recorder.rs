//! Live CSV Telemetry Recorder, Desktop Alerts, Hardware Sensor Inspector,
//! and single-PID Process Detail reader (cross-platform Linux & Windows).

use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::PathBuf;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::config::{Lang, TempUnit};
use crate::security::{create_private_file, home_dir};
use crate::sysfs::fmt_temp;
use crate::telemetry::TelemetryFrame;

const CSV_HEADER: &str = "\
elapsed_s,cpu_pct,cpu_mhz,cpu_temp_c,cpu_power_w,\
gpu_pct,gpu_mhz,gpu_temp_c,\
ram_pct,ram_used_mib,swap_pct,\
disk_read_mbps,disk_write_mbps,net_rx_mbps,net_tx_mbps";

pub struct TelemetryRecorder {
    writer: BufWriter<File>,
    pub path: PathBuf,
    samples: u64,
    start: Instant,
}

impl TelemetryRecorder {
    pub fn start_new() -> Result<Self, String> {
        let ts_ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0);
        let path = home_dir().join(format!("cachyboost-rs-log-{}.csv", ts_ms));
        let file = create_private_file(&path)?;
        let mut writer = BufWriter::new(file);
        writeln!(writer, "{}", CSV_HEADER).map_err(|e| e.to_string())?;
        Ok(Self {
            writer,
            path,
            samples: 0,
            start: Instant::now(),
        })
    }

    pub fn elapsed_secs(&self) -> u64 {
        self.start.elapsed().as_secs()
    }

    pub fn push(&mut self, f: &TelemetryFrame) {
        const INV_MIB: f64 = 1.0 / (1024.0 * 1024.0);
        let elapsed = self.start.elapsed().as_secs_f32();
        let _ = writeln!(
            self.writer,
            "{:.1},{:.1},{:.0},{:.1},{:.1},{:.1},{:.0},{:.1},{:.1},{:.1},{:.1},{:.2},{:.2},{:.2},{:.2}",
            elapsed,
            f.cpu.total_load,
            f.cpu.avg_freq_mhz.unwrap_or(0.0),
            f.cpu.temp_c.unwrap_or(0.0),
            f.cpu.power_w.unwrap_or(0.0),
            f.gpu.load_pct.unwrap_or(0.0),
            f.gpu.core_mhz.unwrap_or(0.0),
            f.gpu.temp_c.unwrap_or(0.0),
            f.mem.percent_used,
            f.mem.used as f64 * INV_MIB,
            f.mem.swap_pct,
            f.storage.total_read_bps * INV_MIB,
            f.storage.total_write_bps * INV_MIB,
            f.net.rx_bps * INV_MIB,
            f.net.tx_bps * INV_MIB,
        );
        self.samples += 1;
        if self.samples % 5 == 0 {
            let _ = self.writer.flush();
        }
    }

    pub fn stop(mut self) -> (PathBuf, u64) {
        let _ = self.writer.flush();
        (self.path, self.samples)
    }
}

/// Fires native desktop alerts with 60s per-category cooldown (0% overhead when idle).
pub struct AlertMonitor {
    has_notify: bool,
    last_cpu: Option<Instant>,
    last_gpu: Option<Instant>,
    last_ram: Option<Instant>,
    last_bat: Option<Instant>,
}

impl Default for AlertMonitor {
    fn default() -> Self {
        #[cfg(unix)]
        let has_notify = crate::integrations::has_bin("notify-send");
        #[cfg(windows)]
        let has_notify = true;

        Self {
            has_notify,
            last_cpu: None,
            last_gpu: None,
            last_ram: None,
            last_bat: None,
        }
    }
}

impl AlertMonitor {
    const COOLDOWN: Duration = Duration::from_secs(60);

    pub fn check(&mut self, f: &TelemetryFrame, enabled: bool, lang: Lang, unit: TempUnit) {
        if !enabled || !self.has_notify {
            return;
        }
        let now = Instant::now();

        if let Some(t) = f.cpu.temp_c {
            if t >= 92.0 && cooldown_ready(self.last_cpu, now) {
                self.last_cpu = Some(now);
                send_notification(
                    lang.tr("CPU Thermal Warning", "Перегрев CPU"),
                    &format!("CPU: {} ({:.0}%)", fmt_temp(Some(t), unit), f.cpu.total_load),
                    "critical",
                );
            }
        }
        if let Some(t) = f.gpu.temp_c {
            if t >= 90.0 && cooldown_ready(self.last_gpu, now) {
                self.last_gpu = Some(now);
                send_notification(
                    lang.tr("GPU Thermal Warning", "Перегрев GPU"),
                    &format!("GPU: {}", fmt_temp(Some(t), unit)),
                    "critical",
                );
            }
        }
        if f.mem.percent_used >= 92.0 && cooldown_ready(self.last_ram, now) {
            self.last_ram = Some(now);
            send_notification(
                lang.tr("High RAM Usage", "Высокая загрузка ОЗУ"),
                &format!("RAM: {:.1}%", f.mem.percent_used),
                "normal",
            );
        }
        if f.power.has_battery && f.power.status.eq_ignore_ascii_case("discharging") {
            if let Some(cap) = f.power.capacity_pct {
                if cap <= 15.0 && cooldown_ready(self.last_bat, now) {
                    self.last_bat = Some(now);
                    send_notification(
                        lang.tr("Low Battery", "Низкий заряд батареи"),
                        &format!("{:.0}%", cap),
                        "critical",
                    );
                }
            }
        }
    }
}

fn cooldown_ready(last: Option<Instant>, now: Instant) -> bool {
    last.map(|prev| now.duration_since(prev) >= AlertMonitor::COOLDOWN)
        .unwrap_or(true)
}

#[cfg(unix)]
fn send_notification(title: &str, body: &str, urgency: &str) {
    let Some(bin) = crate::security::resolve_trusted_bin("notify-send") else {
        return;
    };
    let args = [
        "-a",
        "CachyBoost-RS",
        "-i",
        "cachyboost-rs",
        "-u",
        urgency,
        "--",
        title,
        body,
    ];
    if let Ok(mut child) = std::process::Command::new(bin).args(args).spawn() {
        std::thread::spawn(move || {
            let _ = child.wait();
        });
    }
}

#[cfg(windows)]
fn send_notification(title: &str, body: &str, urgency: &str) {
    // Non-blocking native Win32 Action Center balloon notification + gentle system chime.
    let title = format!("CachyBoost-RS — {}", title);
    let body = body.to_string();
    let is_crit = urgency == "critical";

    std::thread::spawn(move || {
        use std::ffi::OsStr;
        use std::mem::{size_of, zeroed};
        use std::os::windows::ffi::OsStrExt;
        use std::ptr::null_mut;

        use windows_sys::Win32::System::Diagnostics::Debug::MessageBeep;
        use windows_sys::Win32::UI::Shell::{
            Shell_NotifyIconW, NIF_INFO, NIF_TIP, NIIF_ERROR, NIIF_WARNING, NIM_ADD, NIM_DELETE,
            NOTIFYICONDATAW,
        };

        let copy_wide = |src: &str, dst: &mut [u16]| {
            let max = dst.len().saturating_sub(1);
            for (i, ch) in OsStr::new(src).encode_wide().take(max).enumerate() {
                dst[i] = ch;
            }
        };

        unsafe {
            let mut nid: NOTIFYICONDATAW = zeroed();
            nid.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
            nid.hWnd = null_mut();
            nid.uID = 0xCB01;
            nid.uFlags = NIF_INFO | NIF_TIP;
            nid.dwInfoFlags = if is_crit { NIIF_ERROR } else { NIIF_WARNING };
            copy_wide("CachyBoost-RS", &mut nid.szTip);
            copy_wide(&title, &mut nid.szInfoTitle);
            copy_wide(&body, &mut nid.szInfo);

            let shown = Shell_NotifyIconW(NIM_ADD, &nid) != 0;
            let _ = MessageBeep(if is_crit { 0x0000_0010 } else { 0x0000_0030 });
            if shown {
                std::thread::sleep(Duration::from_secs(6));
                let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
            }
        }
    });
}

#[derive(Clone, Debug)]
pub struct SensorReading {
    pub chip: String,
    pub label: String,
    pub value: String,
    pub hot: bool,
}

/// Read live hardware sensors on demand (`hwmon` on Linux, Win32 system/power sensors on Windows).
#[cfg(unix)]
pub fn read_hwmon_sensors(unit: TempUnit) -> Vec<SensorReading> {
    use std::fs;
    use crate::sysfs::read_text_once;

    let mut out = Vec::new();
    let Ok(rd) = fs::read_dir("/sys/class/hwmon") else {
        return out;
    };
    let mut dirs: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
    dirs.sort();

    for dir in dirs {
        let chip = read_text_once(dir.join("name")).unwrap_or_else(|| "hwmon".into());
        for idx in 1..=8 {
            let input = dir.join(format!("temp{}_input", idx));
            let Some(raw) = read_text_once(&input).and_then(|s| s.parse::<i64>().ok()) else {
                continue;
            };
            let c = raw as f32 / 1000.0;
            if !(1.0..=140.0).contains(&c) {
                continue;
            }
            let label = read_text_once(dir.join(format!("temp{}_label", idx)))
                .unwrap_or_else(|| format!("temp{}", idx));
            out.push(SensorReading {
                chip: chip.clone(),
                label,
                value: fmt_temp(Some(c), unit),
                hot: c >= 80.0,
            });
        }
        for idx in 1..=4 {
            let input = dir.join(format!("fan{}_input", idx));
            let Some(rpm) = read_text_once(&input).and_then(|s| s.parse::<i64>().ok()) else {
                continue;
            };
            let label = read_text_once(dir.join(format!("fan{}_label", idx)))
                .unwrap_or_else(|| format!("fan{}", idx));
            out.push(SensorReading {
                chip: chip.clone(),
                label,
                value: format!("{} RPM", rpm),
                hot: false,
            });
        }
    }
    out
}

#[cfg(windows)]
pub fn read_hwmon_sensors(unit: TempUnit) -> Vec<SensorReading> {
    use std::mem::{size_of, zeroed};
    use windows_sys::Win32::System::ProcessStatus::{GetPerformanceInfo, PERFORMANCE_INFORMATION};
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};

    let mut out = Vec::new();

    // 1. Live NVIDIA NVML hardware sensors (Temp, Clocks, Power W, Fan %, P-State)
    if let Some(nv) = crate::telemetry::nvml::read_nvml_once() {
        if let Some(t) = nv.temp_c {
            out.push(SensorReading {
                chip: "NVIDIA NVML".into(),
                label: "GPU Temp".into(),
                value: fmt_temp(Some(t), unit),
                hot: t >= 80.0,
            });
        }
        if let Some(c) = nv.core_mhz {
            out.push(SensorReading {
                chip: "NVIDIA NVML".into(),
                label: "Core Clock".into(),
                value: format!("{:.0} MHz", c),
                hot: false,
            });
        }
        if let Some(m) = nv.mem_mhz {
            out.push(SensorReading {
                chip: "NVIDIA NVML".into(),
                label: "Mem Clock".into(),
                value: format!("{:.0} MHz", m),
                hot: false,
            });
        }
        if let Some(w) = nv.power_w {
            out.push(SensorReading {
                chip: "NVIDIA NVML".into(),
                label: "Board Power".into(),
                value: format!("{:.1} W", w),
                hot: false,
            });
        }
        if let Some(f) = nv.fan_pct {
            out.push(SensorReading {
                chip: "NVIDIA NVML".into(),
                label: "GPU Fan".into(),
                value: format!("{}%", f),
                hot: false,
            });
        }
        if let Some(ps) = nv.pstate {
            out.push(SensorReading {
                chip: "NVIDIA NVML".into(),
                label: "Perf State".into(),
                value: format!("P{}", ps),
                hot: false,
            });
        }
    }

    // 2. ACPI Thermal Zones via PDH
    for (zone, temp_c) in crate::telemetry::windows::read_acpi_thermal_zones_once()
        .into_iter()
        .take(6)
    {
        let short_zone = zone.rsplit('\\').next().unwrap_or(&zone).to_string();
        out.push(SensorReading {
            chip: "ACPI Thermal".into(),
            label: short_zone,
            value: fmt_temp(Some(temp_c), unit),
            hot: temp_c >= 80.0,
        });
    }

    // 3. Battery & Power Telemetry
    let pwr = crate::telemetry::windows::collect_power();
    if pwr.has_battery {
        if let Some(cap) = pwr.capacity_pct {
            out.push(SensorReading {
                chip: "ACPI Battery".into(),
                label: pwr.status.clone(),
                value: format!("{:.0}%", cap),
                hot: cap <= 15.0,
            });
        }
        if let Some(w) = pwr.power_w {
            out.push(SensorReading {
                chip: "ACPI Battery".into(),
                label: "Power Draw".into(),
                value: format!("{:.1} W", w),
                hot: false,
            });
        }
        if let (Some(now_wh), Some(full_wh)) = (pwr.energy_now_wh, pwr.energy_full_wh) {
            out.push(SensorReading {
                chip: "ACPI Battery".into(),
                label: "Charge".into(),
                value: format!("{:.1} / {:.1} Wh", now_wh, full_wh),
                hot: false,
            });
        }
    }

    // 4. Win32 Memory & NT Kernel counters
    let mut ms: MEMORYSTATUSEX = unsafe { zeroed() };
    ms.dwLength = size_of::<MEMORYSTATUSEX>() as u32;
    if unsafe { GlobalMemoryStatusEx(&mut ms) } != 0 {
        out.push(SensorReading {
            chip: "Win32 Memory".into(),
            label: "Memory Load".into(),
            value: format!("{}%", ms.dwMemoryLoad),
            hot: ms.dwMemoryLoad >= 85,
        });
    }

    let mut pi: PERFORMANCE_INFORMATION = unsafe { zeroed() };
    pi.cb = size_of::<PERFORMANCE_INFORMATION>() as u32;
    if unsafe { GetPerformanceInfo(&mut pi, pi.cb) } != 0 {
        out.push(SensorReading {
            chip: "NT Kernel".into(),
            label: "Handles".into(),
            value: pi.HandleCount.to_string(),
            hot: false,
        });
        out.push(SensorReading {
            chip: "NT Kernel".into(),
            label: "Threads".into(),
            value: pi.ThreadCount.to_string(),
            hot: false,
        });
        out.push(SensorReading {
            chip: "NT Kernel".into(),
            label: "Processes".into(),
            value: pi.ProcessCount.to_string(),
            hot: false,
        });
    }

    out.push(SensorReading {
        chip: "Power Plan".into(),
        label: "Active Scheme".into(),
        value: crate::integrations::active_windows_power_plan_name(),
        hot: false,
    });

    out
}

#[derive(Clone, Debug)]
pub struct ProcDetail {
    pub pid: i32,
    pub ppid: i32,
    pub cmdline: String,
    pub cwd: String,
    pub io_read_bytes: Option<u64>,
    pub io_write_bytes: Option<u64>,
}

/// On-demand detail inspector for a single selected PID (0% background polling cost).
#[cfg(unix)]
pub fn inspect_proc_detail(pid: i32) -> Option<ProcDetail> {
    use std::fs;

    let base = format!("/proc/{}", pid);
    let stat = fs::read_to_string(format!("{}/stat", base)).ok()?;
    let rpar = stat.rfind(')')?;
    let ppid = stat
        .get(rpar + 1..)?
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse::<i32>().ok())
        .unwrap_or(0);

    let cmdline = fs::read(format!("{}/cmdline", base))
        .ok()
        .map(|bytes| {
            bytes
                .split(|&b| b == 0)
                .filter(|part| !part.is_empty())
                .map(|part| String::from_utf8_lossy(part).into_owned())
                .collect::<Vec<_>>()
                .join(" ")
        })
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "[kernel thread]".into());

    let cwd = fs::read_link(format!("{}/cwd", base))
        .ok()
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_default();

    let (mut io_read_bytes, mut io_write_bytes) = (None, None);
    if let Ok(io_txt) = fs::read_to_string(format!("{}/io", base)) {
        for line in io_txt.lines() {
            if let Some(v) = line.strip_prefix("read_bytes:") {
                io_read_bytes = v.trim().parse::<u64>().ok();
            } else if let Some(v) = line.strip_prefix("write_bytes:") {
                io_write_bytes = v.trim().parse::<u64>().ok();
            }
        }
    }

    Some(ProcDetail {
        pid,
        ppid,
        cmdline,
        cwd,
        io_read_bytes,
        io_write_bytes,
    })
}

#[cfg(windows)]
pub fn inspect_proc_detail(pid: i32) -> Option<ProcDetail> {
    use std::mem::{size_of, zeroed};
    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
        TH32CS_SNAPPROCESS,
    };
    use windows_sys::Win32::System::Threading::{
        GetProcessIoCounters, OpenProcess, QueryFullProcessImageNameW, IO_COUNTERS,
        PROCESS_QUERY_LIMITED_INFORMATION,
    };

    if pid <= 0 {
        return None;
    }

    let mut ppid = 0i32;
    let mut exe_name = String::new();
    let snap = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    if !snap.is_null() && snap != INVALID_HANDLE_VALUE {
        let mut pe: PROCESSENTRY32W = unsafe { zeroed() };
        pe.dwSize = size_of::<PROCESSENTRY32W>() as u32;
        let mut ok = unsafe { Process32FirstW(snap, &mut pe) } != 0;
        while ok {
            if pe.th32ProcessID as i32 == pid {
                ppid = pe.th32ParentProcessID as i32;
                exe_name = crate::telemetry::windows::wide_to_string(&pe.szExeFile);
                break;
            }
            ok = unsafe { Process32NextW(snap, &mut pe) } != 0;
        }
        unsafe { CloseHandle(snap) };
    }

    let mut cmdline = exe_name;
    let mut io_read_bytes = None;
    let mut io_write_bytes = None;

    let h = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid as u32) };
    if !h.is_null() {
        let mut path_buf = [0u16; 1024];
        let mut len = path_buf.len() as u32;
        if unsafe { QueryFullProcessImageNameW(h, 0, path_buf.as_mut_ptr(), &mut len) } != 0
            && len > 0
        {
            cmdline = String::from_utf16_lossy(&path_buf[..len as usize]);
        }
        let mut ioc: IO_COUNTERS = unsafe { zeroed() };
        if unsafe { GetProcessIoCounters(h, &mut ioc) } != 0 {
            io_read_bytes = Some(ioc.ReadTransferCount);
            io_write_bytes = Some(ioc.WriteTransferCount);
        }
        unsafe { CloseHandle(h) };
    }

    if cmdline.is_empty() {
        cmdline = "[system process]".into();
    }

    Some(ProcDetail {
        pid,
        ppid,
        cmdline,
        cwd: String::new(),
        io_read_bytes,
        io_write_bytes,
    })
}
