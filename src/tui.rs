//! Ultra-light (~2-3 MiB RSS) interactive terminal TUI using raw POSIX termios or Win32 Console VT100.
//! Zero extra crates! Supports tabs (1-5 / Tab), Process grouping (g), and instant exit (q).

use std::io::{self, Write};
use std::time::{Duration, Instant};

use crate::config::AppConfig;
use crate::processes::{aggregate_by_app, ProcEntry, ProcessScanner};
use crate::ring_buffer::{HistoryStore, RingChannel};
use crate::sysfs::{fmt_bytes, fmt_freq, fmt_rate, fmt_temp, fmt_uptime};
use crate::telemetry::{TelemetryEngine, TelemetryFrame};

#[cfg(unix)]
mod term {
    use std::io::{self, Read, Write};

    pub struct RawTermGuard {
        orig: libc::termios,
        active: bool,
    }

    impl RawTermGuard {
        pub fn enter() -> Self {
            unsafe {
                let mut orig: libc::termios = std::mem::zeroed();
                if libc::tcgetattr(libc::STDIN_FILENO, &mut orig) != 0 {
                    return Self { orig, active: false };
                }
                let mut raw = orig;
                raw.c_lflag &= !(libc::ICANON | libc::ECHO);
                raw.c_cc[libc::VMIN] = 0;
                raw.c_cc[libc::VTIME] = 0;
                libc::tcsetattr(libc::STDIN_FILENO, libc::TCSANOW, &raw);
                Self { orig, active: true }
            }
        }

        pub fn poll_key(&mut self) -> Option<u8> {
            let mut key_buf = [0u8; 8];
            if let Ok(n) = io::stdin().read(&mut key_buf) {
                if n > 0 {
                    return Some(key_buf[0]);
                }
            }
            None
        }
    }

    impl Drop for RawTermGuard {
        fn drop(&mut self) {
            if self.active {
                unsafe {
                    libc::tcsetattr(libc::STDIN_FILENO, libc::TCSANOW, &self.orig);
                }
                let _ = write!(io::stdout(), "\x1b[?25h\x1b[?1049l\x1b[0m");
                let _ = io::stdout().flush();
            }
        }
    }

    pub fn term_size() -> (usize, usize) {
        unsafe {
            let mut ws: libc::winsize = std::mem::zeroed();
            if libc::ioctl(libc::STDOUT_FILENO, libc::TIOCGWINSZ, &mut ws) == 0
                && ws.ws_col > 20
                && ws.ws_row > 10
            {
                return (ws.ws_col as usize, ws.ws_row as usize);
            }
        }
        (100, 30)
    }
}

#[cfg(windows)]
mod term {
    use std::io::{self, Write};
    use std::mem::zeroed;

    use windows_sys::Win32::Foundation::{HANDLE, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Console::{
        GetConsoleMode, GetConsoleScreenBufferInfo, GetNumberOfConsoleInputEvents, GetStdHandle,
        ReadConsoleInputW, SetConsoleMode, CONSOLE_SCREEN_BUFFER_INFO, ENABLE_ECHO_INPUT,
        ENABLE_LINE_INPUT, ENABLE_VIRTUAL_TERMINAL_PROCESSING, INPUT_RECORD, KEY_EVENT,
        STD_INPUT_HANDLE, STD_OUTPUT_HANDLE,
    };

    pub struct RawTermGuard {
        h_in: HANDLE,
        h_out: HANDLE,
        orig_in: u32,
        orig_out: u32,
        active: bool,
    }

    impl RawTermGuard {
        pub fn enter() -> Self {
            unsafe {
                let h_in = GetStdHandle(STD_INPUT_HANDLE);
                let h_out = GetStdHandle(STD_OUTPUT_HANDLE);
                let mut orig_in = 0u32;
                let mut orig_out = 0u32;
                let in_ok = !h_in.is_null()
                    && h_in != INVALID_HANDLE_VALUE
                    && GetConsoleMode(h_in, &mut orig_in) != 0;
                let out_ok = !h_out.is_null()
                    && h_out != INVALID_HANDLE_VALUE
                    && GetConsoleMode(h_out, &mut orig_out) != 0;
                if in_ok {
                    let raw_in = orig_in & !(ENABLE_LINE_INPUT | ENABLE_ECHO_INPUT);
                    SetConsoleMode(h_in, raw_in);
                }
                if out_ok {
                    SetConsoleMode(h_out, orig_out | ENABLE_VIRTUAL_TERMINAL_PROCESSING);
                }
                Self {
                    h_in,
                    h_out,
                    orig_in,
                    orig_out,
                    active: in_ok || out_ok,
                }
            }
        }

        pub fn poll_key(&mut self) -> Option<u8> {
            if self.h_in.is_null() || self.h_in == INVALID_HANDLE_VALUE {
                return None;
            }
            unsafe {
                let mut pending = 0u32;
                if GetNumberOfConsoleInputEvents(self.h_in, &mut pending) == 0 || pending == 0 {
                    return None;
                }
                let mut rec: INPUT_RECORD = zeroed();
                let mut read = 0u32;
                for _ in 0..pending.min(16) {
                    if ReadConsoleInputW(self.h_in, &mut rec, 1, &mut read) == 0 || read == 0 {
                        break;
                    }
                    if rec.EventType as u32 == KEY_EVENT {
                        let ke = rec.Event.KeyEvent;
                        if ke.bKeyDown != 0 {
                            let ch = ke.uChar.UnicodeChar;
                            if ch > 0 && ch < 128 {
                                return Some(ch as u8);
                            }
                        }
                    }
                }
            }
            None
        }
    }

    impl Drop for RawTermGuard {
        fn drop(&mut self) {
            if self.active {
                unsafe {
                    if !self.h_in.is_null() && self.h_in != INVALID_HANDLE_VALUE {
                        SetConsoleMode(self.h_in, self.orig_in);
                    }
                    if !self.h_out.is_null() && self.h_out != INVALID_HANDLE_VALUE {
                        SetConsoleMode(self.h_out, self.orig_out);
                    }
                }
                let _ = write!(io::stdout(), "\x1b[?25h\x1b[?1049l\x1b[0m");
                let _ = io::stdout().flush();
            }
        }
    }

    pub fn term_size() -> (usize, usize) {
        unsafe {
            let h_out = GetStdHandle(STD_OUTPUT_HANDLE);
            if !h_out.is_null() && h_out != INVALID_HANDLE_VALUE {
                let mut info: CONSOLE_SCREEN_BUFFER_INFO = zeroed();
                if GetConsoleScreenBufferInfo(h_out, &mut info) != 0 {
                    let cols = (info.srWindow.Right - info.srWindow.Left + 1).max(0) as usize;
                    let rows = (info.srWindow.Bottom - info.srWindow.Top + 1).max(0) as usize;
                    if cols > 20 && rows > 10 {
                        return (cols, rows);
                    }
                }
            }
        }
        (100, 30)
    }
}

use term::{term_size, RawTermGuard};

fn bar(pct: f32, width: usize) -> String {
    let clamped = pct.clamp(0.0, 100.0);
    let filled = ((clamped / 100.0) * width as f32).round() as usize;
    let mut s = String::with_capacity(width * 3 + 2);
    for i in 0..width {
        s.push(if i < filled { '█' } else { '░' });
    }
    s
}

fn sparkline(ch: &RingChannel, width: usize, max_val: f32) -> String {
    const BLOCKS: [char; 8] = ['▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'];
    let n = ch.len();
    if n == 0 {
        return "·".repeat(width);
    }
    let take = n.min(width);
    let start = n - take;
    let mut s = String::with_capacity(width * 3);
    for _ in 0..(width - take) {
        s.push(' ');
    }
    let scale = max_val.max(1e-3);
    for i in start..n {
        let v = ch.get(i);
        if v.is_nan() {
            s.push('·');
        } else {
            let idx = ((v / scale).clamp(0.0, 1.0) * 7.0).round() as usize;
            s.push(BLOCKS[idx.min(7)]);
        }
    }
    s
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TuiTab {
    Overview,
    Cpu,
    GpuRam,
    Storage,
    Processes,
}

impl TuiTab {
    const ALL: [Self; 5] = [
        Self::Overview,
        Self::Cpu,
        Self::GpuRam,
        Self::Storage,
        Self::Processes,
    ];

    const fn next(self) -> Self {
        match self {
            Self::Overview => Self::Cpu,
            Self::Cpu => Self::GpuRam,
            Self::GpuRam => Self::Storage,
            Self::Storage => Self::Processes,
            Self::Processes => Self::Overview,
        }
    }

    const fn label(self, lang: crate::config::Lang) -> &'static str {
        match self {
            Self::Overview => lang.tr("1:Overview", "1:Обзор"),
            Self::Cpu => "2:CPU",
            Self::GpuRam => lang.tr("3:GPU/RAM", "3:GPU/ОЗУ"),
            Self::Storage => lang.tr("4:Storage", "4:Диски"),
            Self::Processes => lang.tr("5:Processes", "5:Процессы"),
        }
    }
}

pub fn run_tui(mut cfg: AppConfig) {
    let mut guard = RawTermGuard::enter();
    let mut stdout = io::stdout();
    let _ = write!(stdout, "\x1b[?1049h\x1b[?25l");
    let _ = stdout.flush();

    let mut engine = TelemetryEngine::new();
    let mut history = HistoryStore::default();
    let mut proc_scanner = ProcessScanner::new();

    // Prime initial delta counters
    let mut frame = engine.collect(&mut history);
    let mut procs = proc_scanner.scan();
    let mut tab = TuiTab::Overview;
    let mut last_tick = Instant::now();
    let poll = Duration::from_millis(cfg.poll_ms.clamp(250, 5000));

    let mut out_buf = String::with_capacity(8192);

    render_tui(&mut out_buf, tab, &frame, &history, &procs, &cfg);
    let _ = stdout.write_all(out_buf.as_bytes());
    let _ = stdout.flush();

    loop {
        let mut dirty = false;
        if let Some(key) = guard.poll_key() {
            match key {
                b'q' | b'Q' | 3 => break,
                b'1' => {
                    tab = TuiTab::Overview;
                    dirty = true;
                }
                b'2' => {
                    tab = TuiTab::Cpu;
                    dirty = true;
                }
                b'3' => {
                    tab = TuiTab::GpuRam;
                    dirty = true;
                }
                b'4' => {
                    tab = TuiTab::Storage;
                    dirty = true;
                }
                b'5' => {
                    tab = TuiTab::Processes;
                    dirty = true;
                }
                b'\t' => {
                    tab = tab.next();
                    dirty = true;
                }
                b'g' | b'G' => {
                    cfg.group_processes = !cfg.group_processes;
                    dirty = true;
                }
                b'l' | b'L' => {
                    cfg.lang = cfg.lang.toggle();
                    dirty = true;
                }
                _ => {}
            }
        }

        if last_tick.elapsed() >= poll {
            last_tick = Instant::now();
            frame = engine.collect(&mut history);
            if tab == TuiTab::Processes {
                procs = proc_scanner.scan();
            }
            dirty = true;
        }

        if dirty {
            render_tui(&mut out_buf, tab, &frame, &history, &procs, &cfg);
            let _ = stdout.write_all(out_buf.as_bytes());
            let _ = stdout.flush();
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn render_tui(
    buf: &mut String,
    tab: TuiTab,
    f: &TelemetryFrame,
    h: &HistoryStore,
    procs: &[ProcEntry],
    cfg: &AppConfig,
) {
    use std::fmt::Write as _;
    buf.clear();
    let (cols, rows) = term_size();
    let _ = write!(buf, "\x1b[H\x1b[2J");

    // Header bar
    let _ = writeln!(
        buf,
        "\x1b[1;36m⚡ CachyBoost-RS TUI\x1b[0m  |  \x1b[32mRAM: {:.1} MiB\x1b[0m  |  {}  |  {}  |  \
         \x1b[90m[1-5/Tab] [g:Group] [l:Lang] [q:Quit]\x1b[0m",
        f.self_rss_mib,
        f.system.distro,
        fmt_uptime(f.system.uptime_sec, cfg.lang)
    );

    for t in TuiTab::ALL {
        let label = t.label(cfg.lang);
        if t == tab {
            let _ = write!(buf, "\x1b[7;1;36m {} \x1b[0m ", label);
        } else {
            let _ = write!(buf, "\x1b[90m {} \x1b[0m ", label);
        }
    }
    let _ = writeln!(buf, "\n{}", "─".repeat(cols.min(120)));

    let bar_w = (cols.saturating_sub(42)).clamp(16, 36);
    let spark_w = (cols.saturating_sub(24)).clamp(20, 60);

    match tab {
        TuiTab::Overview => {
            let _ = writeln!(
                buf,
                "\x1b[1mCPU\x1b[0m  {:5.1}%  \x1b[36m{}\x1b[0m  {}  {}  {}",
                f.cpu.total_load,
                bar(f.cpu.total_load, bar_w),
                fmt_freq(f.cpu.avg_freq_mhz),
                fmt_temp(f.cpu.temp_c, cfg.temp_unit),
                f.cpu.power_w.map(|w| format!("{:.1} W", w)).unwrap_or_default()
            );
            let _ = writeln!(
                buf,
                "     \x1b[36m{}\x1b[0m",
                sparkline(&h.cpu_load, spark_w, 100.0)
            );
            if f.gpu.present {
                let gl = f.gpu.load_pct.unwrap_or(0.0);
                let _ = writeln!(
                    buf,
                    "\x1b[1mGPU\x1b[0m  {:5.1}%  \x1b[35m{}\x1b[0m  {}  {}  {}",
                    gl,
                    bar(gl, bar_w),
                    fmt_freq(f.gpu.core_mhz),
                    fmt_temp(f.gpu.temp_c, cfg.temp_unit),
                    f.gpu.model
                );
                let _ = writeln!(
                    buf,
                    "     \x1b[35m{}\x1b[0m",
                    sparkline(&h.gpu_load, spark_w, 100.0)
                );
            }
            let _ = writeln!(
                buf,
                "\x1b[1mRAM\x1b[0m  {:5.1}%  \x1b[32m{}\x1b[0m  {} / {}  (Swap {:.0}%)",
                f.mem.percent_used,
                bar(f.mem.percent_used, bar_w),
                fmt_bytes(f.mem.used),
                fmt_bytes(f.mem.total),
                f.mem.swap_pct
            );
            let _ = writeln!(
                buf,
                "     \x1b[32m{}\x1b[0m",
                sparkline(&h.ram_pct, spark_w, 100.0)
            );
            let _ = writeln!(
                buf,
                "\x1b[1mDSK\x1b[0m  {:5.1}%  \x1b[33m{}\x1b[0m  R: {}  W: {}",
                f.storage.root_pct,
                bar(f.storage.root_pct, bar_w),
                fmt_rate(f.storage.total_read_bps),
                fmt_rate(f.storage.total_write_bps)
            );
            let _ = writeln!(
                buf,
                "\x1b[1mNET\x1b[0m  {} ({})   ↓ {}   ↑ {}",
                f.net.primary_iface,
                f.net.ipv4,
                fmt_rate(f.net.rx_bps),
                fmt_rate(f.net.tx_bps)
            );
            if f.power.has_battery {
                let _ = writeln!(
                    buf,
                    "\x1b[1mBAT\x1b[0m  {:.0}% ({})  {}  Health: {:.0}%",
                    f.power.capacity_pct.unwrap_or(0.0),
                    f.power.status,
                    f.power.power_w.map(|w| format!("{:.1} W", w)).unwrap_or_default(),
                    f.power.health_pct.unwrap_or(100.0)
                );
            }
            let prof_lbl = if cfg!(windows) { "Power Plan" } else { "TuneD" };
            let _ = writeln!(
                buf,
                "\n\x1b[90mKernel: {}  |  Sched: {}  |  Gov: {} / {}  |  {}: {}\x1b[0m",
                f.system.kernel, f.cpu.sched_ext, f.cpu.governor, f.cpu.epp, prof_lbl, f.system.active_profile
            );
        }
        TuiTab::Cpu => {
            let _ = writeln!(
                buf,
                "\x1b[1m{}\x1b[0m  ({}C/{}T)  {}  {}",
                f.cpu.model,
                f.cpu.physical_cores,
                f.cpu.logical_threads,
                fmt_temp(f.cpu.temp_c, cfg.temp_unit),
                f.cpu.caches
            );
            let _ = writeln!(buf);
            let cols_grid = if cols >= 96 { 4 } else { 2 };
            for row in f.cpu.cores.chunks(cols_grid) {
                for c in row {
                    let _ = write!(
                        buf,
                        "C{:02} {:4.0}% \x1b[36m{}\x1b[0m {:4.0}MHz   ",
                        c.id,
                        c.load_pct,
                        bar(c.load_pct, 8),
                        c.freq_mhz.unwrap_or(0.0)
                    );
                }
                let _ = writeln!(buf);
            }
        }
        TuiTab::GpuRam => {
            let _ = writeln!(
                buf,
                "\x1b[1mGPU:\x1b[0m {} ({})  Load: {:.0}%  Core: {}  Temp: {}  Power: {}",
                f.gpu.model,
                f.gpu.driver,
                f.gpu.load_pct.unwrap_or(0.0),
                fmt_freq(f.gpu.core_mhz),
                fmt_temp(f.gpu.temp_c, cfg.temp_unit),
                f.gpu.power_w.map(|w| format!("{:.1} W", w)).unwrap_or_else(|| "N/A".into())
            );
            if let (Some(vu), Some(vt)) = (f.gpu.vram_used, f.gpu.vram_total) {
                let vp = if vt > 0 { vu as f32 * 100.0 / vt as f32 } else { 0.0 };
                let _ = writeln!(
                    buf,
                    "VRAM {:5.1}%  \x1b[35m{}\x1b[0m  {} / {}",
                    vp,
                    bar(vp, bar_w),
                    fmt_bytes(vu),
                    fmt_bytes(vt)
                );
            }
            let _ = writeln!(buf);
            let _ = writeln!(
                buf,
                "\x1b[1mRAM:\x1b[0m {} / {} ({:.1}%)  Cached: {}  Avail: {}",
                fmt_bytes(f.mem.used),
                fmt_bytes(f.mem.total),
                f.mem.percent_used,
                fmt_bytes(f.mem.cached),
                fmt_bytes(f.mem.available)
            );
            if let Some(ref z) = f.mem.zram {
                let _ = writeln!(
                    buf,
                    "\x1b[1mZRAM:\x1b[0m {} ({})  Orig: {} → Compr: {} ({:.2}x)",
                    z.name, z.algo, fmt_bytes(z.orig_bytes), fmt_bytes(z.compr_bytes), z.ratio
                );
            }
        }
        TuiTab::Storage => {
            let _ = writeln!(buf, "\x1b[1mDisks:\x1b[0m");
            for d in &f.storage.disks {
                let model_trunc: String = d.model.chars().take(26).collect();
                let _ = writeln!(
                    buf,
                    "  {:<10} {:<26} {:<5} {:>10}  R:{:>11}  W:{:>11}  {}",
                    d.name,
                    model_trunc,
                    d.dtype,
                    fmt_bytes(d.size_bytes),
                    fmt_rate(d.read_bps),
                    fmt_rate(d.write_bps),
                    fmt_temp(d.temp_c, cfg.temp_unit)
                );
            }
            let _ = writeln!(buf, "\n\x1b[1mPartitions:\x1b[0m");
            for p in &f.storage.partitions {
                let mount_trunc: String = p.mount.chars().take(18).collect();
                let _ = writeln!(
                    buf,
                    "  {:<18} {:<8} {:5.1}% \x1b[33m{}\x1b[0m {} / {}",
                    mount_trunc,
                    p.fstype,
                    p.pct,
                    bar(p.pct, 16),
                    fmt_bytes(p.used),
                    fmt_bytes(p.total)
                );
            }
        }
        TuiTab::Processes => {
            let mut list = if cfg.group_processes {
                aggregate_by_app(procs)
            } else {
                procs.to_vec()
            };
            list.sort_by(|a, b| {
                b.cpu_pct
                    .total_cmp(&a.cpu_pct)
                    .then_with(|| b.rss_bytes.cmp(&a.rss_bytes))
            });
            let mode = if cfg.group_processes { "Grouped" } else { "Flat" };
            let _ = writeln!(
                buf,
                "\x1b[1m{:>7}  {:<28} {:<10} {:>6}  {:>10}  {:>5}\x1b[0m   [{}]",
                "PID", "NAME", "USER", "CPU%", "RSS", "THR", mode
            );
            let max_rows = rows.saturating_sub(7).min(24);
            for p in list.iter().take(max_rows) {
                let name: String = p.name.chars().take(28).collect();
                let user: String = p.user.chars().take(10).collect();
                let _ = writeln!(
                    buf,
                    "{:>7}  {:<28} {:<10} {:>5.1}%  {:>10}  {:>5}",
                    p.pid,
                    name,
                    user,
                    p.cpu_pct,
                    fmt_bytes(p.rss_bytes),
                    p.threads
                );
            }
        }
    }
}
