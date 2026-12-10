//! Cross-platform process scanner, Group by App aggregation, and PID-reuse-safe signals.
//! - Linux (`cfg(unix)`): direct `/proc/[pid]/stat` scanner + `pidfd_open`/`pidfd_send_signal`
//! - Windows (`cfg(windows)`): Win32 `CreateToolhelp32Snapshot` + `GetProcessTimes` + `TerminateProcess`

use std::collections::HashMap;
use std::time::Instant;

#[cfg(unix)]
const PROTECTED: &[&str] = &[
    "systemd",
    "init",
    "kthreadd",
    "dbus-daemon",
    "dbus-broker",
    "kwin_wayland",
    "kwin_x11",
    "plasmashell",
    "xorg",
    "xwayland",
    "sddm",
    "gdm",
    "polkitd",
    "systemd-udevd",
    "systemd-journald",
    "systemd-logind",
    "networkmanager",
    "tuned",
];

#[cfg(windows)]
const PROTECTED: &[&str] = &[
    "system",
    "system idle process",
    "registry",
    "memory compression",
    "smss.exe",
    "csrss.exe",
    "wininit.exe",
    "services.exe",
    "lsass.exe",
    "lsm.exe",
    "svchost.exe",
    "winlogon.exe",
    "dwm.exe",
    "fontdrvhost.exe",
    "explorer.exe",
    "audiodg.exe",
    "msmpeng.exe",
];

#[derive(Clone, Debug)]
pub struct ProcEntry {
    pub pid: i32,
    pub uid: u32,
    pub start_ticks: u64,
    pub name: String,
    pub user: String,
    pub status: &'static str,
    pub cpu_pct: f32,
    pub rss_bytes: u64,
    pub mem_pct: f32,
    pub threads: u32,
    pub nice: i32,
    pub is_protected: bool,
    pub group_count: usize,
}

pub fn aggregate_by_app(procs: &[ProcEntry]) -> Vec<ProcEntry> {
    let mut map: HashMap<String, Vec<&ProcEntry>> = HashMap::new();
    for p in procs {
        map.entry(p.name.to_lowercase()).or_default().push(p);
    }
    let mut merged = Vec::with_capacity(map.len());
    for items in map.into_values() {
        if items.len() == 1 {
            merged.push(items[0].clone());
            continue;
        }
        let rep = items
            .iter()
            .copied()
            .max_by(|a, b| {
                a.cpu_pct
                    .total_cmp(&b.cpu_pct)
                    .then_with(|| a.rss_bytes.cmp(&b.rss_bytes))
            })
            .unwrap();
        let cpu = items.iter().map(|x| x.cpu_pct).sum::<f32>().min(100.0);
        let rss: u64 = items.iter().map(|x| x.rss_bytes).sum();
        let mem: f32 = items.iter().map(|x| x.mem_pct).sum();
        let threads: u32 = items.iter().map(|x| x.threads).sum();
        let prot = items.iter().any(|x| x.is_protected);
        let status = if items.iter().any(|x| x.status == "running") {
            "running"
        } else {
            rep.status
        };
        merged.push(ProcEntry {
            pid: rep.pid,
            uid: rep.uid,
            start_ticks: rep.start_ticks,
            name: format!("{} ({})", rep.name, items.len()),
            user: rep.user.clone(),
            status,
            cpu_pct: cpu,
            rss_bytes: rss,
            mem_pct: mem,
            threads,
            nice: rep.nice,
            is_protected: prot,
            group_count: items.len(),
        });
    }
    merged
}

/// Expand a (possibly aggregated "Group by App") entry into the concrete member processes.
pub fn group_members(entry: &ProcEntry, procs: &[ProcEntry]) -> Vec<ProcEntry> {
    if entry.group_count <= 1 {
        return vec![entry.clone()];
    }
    let key = procs
        .iter()
        .find(|p| p.pid == entry.pid)
        .map(|p| p.name.to_lowercase());
    match key {
        Some(k) => procs
            .iter()
            .filter(|p| p.name.to_lowercase() == k)
            .cloned()
            .collect(),
        None => vec![entry.clone()],
    }
}

pub fn is_protected(pid: i32, name: &str, user: &str) -> bool {
    if pid <= 4 || pid == std::process::id() as i32 {
        return true;
    }
    #[cfg(unix)]
    if user == "root" && pid < 1000 {
        return true;
    }
    #[cfg(windows)]
    let _ = user;

    let low = name.to_lowercase();
    PROTECTED.iter().any(|&p| p == low)
}

// ── Linux implementation ──────────────────────────────────────────────────────

#[cfg(unix)]
mod imp {
    use super::*;
    use std::fs;

    pub struct ProcessScanner {
        prev_cpu: HashMap<i32, (u64, u64, Instant)>,
        uid_cache: HashMap<(i32, u64), u32>,
        user_names: HashMap<u32, String>,
        clk_tck: f64,
        page_size: u64,
        num_cpus: f64,
        total_ram: u64,
    }

    impl Default for ProcessScanner {
        fn default() -> Self {
            Self::new()
        }
    }

    impl ProcessScanner {
        pub fn new() -> Self {
            let clk_tck = unsafe { libc::sysconf(libc::_SC_CLK_TCK) }.max(100) as f64;
            let page_size = unsafe { libc::sysconf(libc::_SC_PAGESIZE) }.max(4096) as u64;
            let num_cpus = unsafe { libc::sysconf(libc::_SC_NPROCESSORS_ONLN) }.max(1) as f64;
            let total_ram = read_total_ram_bytes().max(1);
            Self {
                prev_cpu: HashMap::with_capacity(512),
                uid_cache: HashMap::with_capacity(512),
                user_names: HashMap::new(),
                clk_tck,
                page_size,
                num_cpus,
                total_ram,
            }
        }

        pub fn scan(&mut self) -> Vec<ProcEntry> {
            let Ok(rd) = fs::read_dir("/proc") else {
                return Vec::new();
            };
            let mut out = Vec::with_capacity(420);
            let mut new_cpu = HashMap::with_capacity(420);
            let mut new_uid = HashMap::with_capacity(420);
            let now = Instant::now();
            let inv_ram_pct = 100.0 / self.total_ram as f64;

            let mut path_buf = String::with_capacity(32);
            let mut stat_buf = [0u8; 1024];

            for entry in rd.flatten() {
                let fname = entry.file_name();
                let Some(s) = fname.to_str() else { continue };
                let Ok(pid) = s.parse::<i32>() else { continue };

                path_buf.clear();
                path_buf.push_str("/proc/");
                path_buf.push_str(s);
                path_buf.push_str("/stat");
                let Ok(mut f) = fs::File::open(&path_buf) else {
                    continue;
                };
                let Ok(n) = std::io::Read::read(&mut f, &mut stat_buf) else {
                    continue;
                };
                let stat_bytes = &stat_buf[..n];
                let Some(lpar) = stat_bytes.iter().position(|&b| b == b'(') else {
                    continue;
                };
                let Some(rpar) = stat_bytes.iter().rposition(|&b| b == b')') else {
                    continue;
                };
                if rpar <= lpar || rpar + 2 >= stat_bytes.len() {
                    continue;
                }
                let comm = String::from_utf8_lossy(&stat_bytes[lpar + 1..rpar]).into_owned();
                let rest = std::str::from_utf8(&stat_bytes[rpar + 2..]).unwrap_or("");
                let mut it = rest.split_whitespace();
                let Some(state_str) = it.next() else { continue };
                let Some(utime_s) = it.nth(10) else { continue };
                let Some(stime_s) = it.next() else { continue };
                let Some(nice_s) = it.nth(3) else { continue };
                let Some(thr_s) = it.next() else { continue };
                let Some(start_s) = it.nth(1) else { continue };
                let Some(rss_s) = it.nth(1) else { continue };

                let utime = utime_s.parse::<u64>().unwrap_or(0);
                let stime = stime_s.parse::<u64>().unwrap_or(0);
                let total_ticks = utime.saturating_add(stime);
                let nice = nice_s.parse::<i32>().unwrap_or(0);
                let threads = thr_s.parse::<u32>().unwrap_or(1).max(1);
                let start_ticks = start_s.parse::<u64>().unwrap_or(0);
                let rss_pages = rss_s.parse::<u64>().unwrap_or(0);
                let rss_bytes = rss_pages.saturating_mul(self.page_size);

                let cpu_pct = if let Some(&(pst, pticks, pts)) = self.prev_cpu.get(&pid) {
                    if pst == start_ticks {
                        let dt = now.duration_since(pts).as_secs_f64();
                        if dt > 0.05 {
                            let dproc = total_ticks.saturating_sub(pticks) as f64 / self.clk_tck;
                            ((dproc / dt * 100.0) / self.num_cpus).clamp(0.0, 100.0) as f32
                        } else {
                            0.0
                        }
                    } else {
                        0.0
                    }
                } else {
                    0.0
                };
                new_cpu.insert(pid, (start_ticks, total_ticks, now));

                let uid = self
                    .uid_cache
                    .get(&(pid, start_ticks))
                    .copied()
                    .unwrap_or_else(|| read_uid(pid).unwrap_or(0));
                new_uid.insert((pid, start_ticks), uid);

                let user = self.username_of(uid);
                let status = match state_str.as_bytes().first().copied().unwrap_or(b'S') {
                    b'R' => "running",
                    b'S' => "sleeping",
                    b'D' => "disk",
                    b'Z' => "zombie",
                    b'T' => "stopped",
                    b'I' => "idle",
                    _ => "other",
                };
                let is_prot = is_protected(pid, &comm, &user);

                out.push(ProcEntry {
                    pid,
                    uid,
                    start_ticks,
                    name: comm,
                    user,
                    status,
                    cpu_pct,
                    rss_bytes,
                    mem_pct: (rss_bytes as f64 * inv_ram_pct) as f32,
                    threads,
                    nice,
                    is_protected: is_prot,
                    group_count: 1,
                });
            }
            self.prev_cpu = new_cpu;
            self.uid_cache = new_uid;
            out
        }

        fn username_of(&mut self, uid: u32) -> String {
            if let Some(n) = self.user_names.get(&uid) {
                return n.clone();
            }
            let name = unsafe {
                let pw = libc::getpwuid(uid);
                if !pw.is_null() && !(*pw).pw_name.is_null() {
                    std::ffi::CStr::from_ptr((*pw).pw_name)
                        .to_string_lossy()
                        .into_owned()
                } else {
                    uid.to_string()
                }
            };
            self.user_names.insert(uid, name.clone());
            name
        }
    }

    fn verify_pid_identity(entry: &ProcEntry) -> Result<(), String> {
        if entry.pid <= 2 || entry.pid == std::process::id() as i32 || entry.is_protected {
            return Err(format!("Protected system process: {} ({})", entry.name, entry.pid));
        }
        let my_uid = unsafe { libc::geteuid() };
        if entry.uid != my_uid {
            return Err(format!(
                "Cannot control process owned by another user (PID {})",
                entry.pid
            ));
        }
        let live_uid =
            read_uid(entry.pid).ok_or_else(|| format!("Process exited (PID {})", entry.pid))?;
        if live_uid != my_uid {
            return Err(format!("Process ownership mismatch (PID {})", entry.pid));
        }
        let (live_comm, live_start) = read_pid_identity(entry.pid)
            .ok_or_else(|| format!("Process exited (PID {})", entry.pid))?;
        if entry.start_ticks != 0 && live_start != entry.start_ticks {
            return Err(format!("Refused: PID {} was reused by another process", entry.pid));
        }
        if is_protected(entry.pid, &live_comm, &entry.user) {
            return Err(format!("Protected system process: {} ({})", live_comm, entry.pid));
        }
        Ok(())
    }

    pub fn terminate_pid(entry: &ProcEntry, force: bool) -> Result<String, String> {
        verify_pid_identity(entry)?;
        let sig = if force { libc::SIGKILL } else { libc::SIGTERM };

        let rc = unsafe {
            let pfd =
                libc::syscall(libc::SYS_pidfd_open, entry.pid as libc::c_int, 0u32) as libc::c_int;
            if pfd >= 0 {
                let still_same = read_pid_identity(entry.pid)
                    .map(|(_, st)| entry.start_ticks == 0 || st == entry.start_ticks)
                    .unwrap_or(false);
                let res = if still_same {
                    libc::syscall(
                        libc::SYS_pidfd_send_signal,
                        pfd,
                        sig as libc::c_int,
                        std::ptr::null::<libc::siginfo_t>(),
                        0u32,
                    ) as i32
                } else {
                    -1
                };
                libc::close(pfd);
                res
            } else if std::io::Error::last_os_error().raw_os_error() == Some(libc::ENOSYS) {
                libc::kill(entry.pid, sig)
            } else {
                -1
            }
        };

        if rc == 0 {
            Ok(format!(
                "Sent {} to {} (PID {})",
                if force { "SIGKILL" } else { "SIGTERM" },
                entry.name,
                entry.pid
            ))
        } else {
            Err(format!("Permission denied or process exited (PID {})", entry.pid))
        }
    }

    pub fn lower_priority_pid(entry: &ProcEntry, delta: i32) -> Result<String, String> {
        verify_pid_identity(entry)?;
        let target = (entry.nice + delta.max(1)).clamp(-20, 19);
        let rc = unsafe { libc::setpriority(libc::PRIO_PROCESS, entry.pid as libc::id_t, target) };
        if rc == 0 {
            Ok(format!("{} (PID {}) -> nice {}", entry.name, entry.pid, target))
        } else {
            Err(format!("Failed to renice PID {}", entry.pid))
        }
    }

    fn read_pid_identity(pid: i32) -> Option<(String, u64)> {
        let bytes = fs::read(format!("/proc/{}/stat", pid)).ok()?;
        let lpar = bytes.iter().position(|&b| b == b'(')?;
        let rpar = bytes.iter().rposition(|&b| b == b')')?;
        if rpar <= lpar || rpar + 2 >= bytes.len() {
            return None;
        }
        let comm = String::from_utf8_lossy(&bytes[lpar + 1..rpar]).into_owned();
        let rest = std::str::from_utf8(&bytes[rpar + 2..]).ok()?;
        let start_ticks = rest.split_whitespace().nth(19)?.parse::<u64>().ok()?;
        Some((comm, start_ticks))
    }

    fn read_uid(pid: i32) -> Option<u32> {
        let txt = fs::read_to_string(format!("/proc/{}/status", pid)).ok()?;
        for line in txt.lines() {
            if let Some(rest) = line.strip_prefix("Uid:") {
                return rest.split_whitespace().next()?.parse().ok();
            }
        }
        None
    }

    fn read_total_ram_bytes() -> u64 {
        if let Ok(txt) = fs::read_to_string("/proc/meminfo") {
            for line in txt.lines() {
                if let Some(rest) = line.strip_prefix("MemTotal:") {
                    if let Some(kib) = rest
                        .split_whitespace()
                        .next()
                        .and_then(|v| v.parse::<u64>().ok())
                    {
                        return kib.saturating_mul(1024);
                    }
                }
            }
        }
        1
    }
}

// ── Windows implementation ────────────────────────────────────────────────────

#[cfg(windows)]
mod imp {
    use super::*;
    use std::mem::{size_of, zeroed};
    use std::ptr::{null, null_mut};

    use windows_sys::Win32::Foundation::{
        CloseHandle, BOOL, FILETIME, HANDLE, HWND, INVALID_HANDLE_VALUE, LPARAM,
    };
    use windows_sys::Win32::Security::{
        GetTokenInformation, LookupAccountSidW, TokenUser, SID_NAME_USE, TOKEN_QUERY, TOKEN_USER,
    };
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
        TH32CS_SNAPPROCESS,
    };
    use windows_sys::Win32::System::ProcessStatus::{
        EmptyWorkingSet, GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS,
    };
    use windows_sys::Win32::System::SystemInformation::{
        GetSystemInfo, GlobalMemoryStatusEx, MEMORYSTATUSEX, SYSTEM_INFO,
    };
    use windows_sys::Win32::System::Threading::{
        GetPriorityClass, GetProcessTimes, OpenProcess, OpenProcessToken, SetPriorityClass,
        TerminateProcess, ABOVE_NORMAL_PRIORITY_CLASS, BELOW_NORMAL_PRIORITY_CLASS,
        HIGH_PRIORITY_CLASS, IDLE_PRIORITY_CLASS, NORMAL_PRIORITY_CLASS,
        PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SET_INFORMATION, PROCESS_SET_QUOTA,
        PROCESS_TERMINATE, REALTIME_PRIORITY_CLASS,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetWindowThreadProcessId, IsWindowVisible, PostMessageW, WM_CLOSE,
    };

    use crate::telemetry::windows::{filetime_u64, wide_to_string};

    pub struct ProcessScanner {
        prev_cpu: HashMap<i32, (u64, u64, Instant)>, // pid -> (creation_ft, proc_100ns, ts)
        user_cache: HashMap<(i32, u64), String>,     // (pid, creation_ft) -> resolved owner name
        num_cpus: f64,
        total_ram: u64,
        current_user: String,
    }

    impl Default for ProcessScanner {
        fn default() -> Self {
            Self::new()
        }
    }

    impl ProcessScanner {
        pub fn new() -> Self {
            let mut si: SYSTEM_INFO = unsafe { zeroed() };
            unsafe {
                GetSystemInfo(&mut si);
            }
            let mut ms: MEMORYSTATUSEX = unsafe { zeroed() };
            ms.dwLength = size_of::<MEMORYSTATUSEX>() as u32;
            let total_ram = if unsafe { GlobalMemoryStatusEx(&mut ms) } != 0 {
                ms.ullTotalPhys.max(1)
            } else {
                1
            };
            let current_user = std::env::var("USERNAME").unwrap_or_else(|_| "user".into());
            Self {
                prev_cpu: HashMap::with_capacity(384),
                user_cache: HashMap::with_capacity(384),
                num_cpus: (si.dwNumberOfProcessors as f64).max(1.0),
                total_ram,
                current_user,
            }
        }

        pub fn scan(&mut self) -> Vec<ProcEntry> {
            let snap = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
            if snap == INVALID_HANDLE_VALUE || snap.is_null() {
                return Vec::new();
            }

            let mut out = Vec::with_capacity(320);
            let mut new_cpu = HashMap::with_capacity(320);
            let mut new_users = HashMap::with_capacity(320);
            let now = Instant::now();
            let inv_ram_pct = 100.0 / self.total_ram as f64;

            let mut pe: PROCESSENTRY32W = unsafe { zeroed() };
            pe.dwSize = size_of::<PROCESSENTRY32W>() as u32;

            let mut ok = unsafe { Process32FirstW(snap, &mut pe) } != 0;
            while ok {
                let pid = pe.th32ProcessID as i32;
                let name = wide_to_string(&pe.szExeFile);
                let threads = pe.cntThreads.max(1);

                let mut start_ticks = 0u64;
                let mut rss_bytes = 0u64;
                let mut cpu_pct = 0.0f32;
                let mut nice = 0i32;
                let mut user = "SYSTEM".to_string();
                let mut owned = false;

                if pid > 4 {
                    let h = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid as u32) };
                    if !h.is_null() {
                        owned = true;
                        let mut c_ft: FILETIME = unsafe { zeroed() };
                        let mut e_ft: FILETIME = unsafe { zeroed() };
                        let mut k_ft: FILETIME = unsafe { zeroed() };
                        let mut u_ft: FILETIME = unsafe { zeroed() };
                        if unsafe { GetProcessTimes(h, &mut c_ft, &mut e_ft, &mut k_ft, &mut u_ft) }
                            != 0
                        {
                            start_ticks = filetime_u64(c_ft);
                            let total_100ns = filetime_u64(k_ft).saturating_add(filetime_u64(u_ft));
                            if let Some(&(pst, pt, pts)) = self.prev_cpu.get(&pid) {
                                if pst == start_ticks {
                                    let dt = now.duration_since(pts).as_secs_f64();
                                    if dt > 0.05 {
                                        let dsec = total_100ns.saturating_sub(pt) as f64 * 1e-7;
                                        cpu_pct =
                                            ((dsec / dt * 100.0) / self.num_cpus).clamp(0.0, 100.0)
                                                as f32;
                                    }
                                }
                            }
                            new_cpu.insert(pid, (start_ticks, total_100ns, now));
                        }

                        let mut pmc: PROCESS_MEMORY_COUNTERS = unsafe { zeroed() };
                        pmc.cb = size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
                        if unsafe { GetProcessMemoryInfo(h, &mut pmc, pmc.cb) } != 0 {
                            rss_bytes = pmc.WorkingSetSize as u64;
                        }

                        nice = priority_class_to_nice(unsafe { GetPriorityClass(h) });

                        let resolved = self
                            .user_cache
                            .get(&(pid, start_ticks))
                            .cloned()
                            .or_else(|| read_process_owner(h))
                            .unwrap_or_else(|| self.current_user.clone());
                        new_users.insert((pid, start_ticks), resolved.clone());
                        user = resolved;

                        unsafe {
                            CloseHandle(h);
                        }
                    }
                }

                let is_prot = is_protected(pid, &name, &user);

                out.push(ProcEntry {
                    pid,
                    uid: if owned { 1 } else { 0 },
                    start_ticks,
                    name,
                    user,
                    status: if cpu_pct >= 0.5 { "running" } else { "idle" },
                    cpu_pct,
                    rss_bytes,
                    mem_pct: (rss_bytes as f64 * inv_ram_pct) as f32,
                    threads,
                    nice,
                    is_protected: is_prot,
                    group_count: 1,
                });

                ok = unsafe { Process32NextW(snap, &mut pe) } != 0;
            }

            unsafe {
                CloseHandle(snap);
            }
            self.prev_cpu = new_cpu;
            self.user_cache = new_users;
            out
        }
    }

    fn priority_class_to_nice(cls: u32) -> i32 {
        match cls {
            REALTIME_PRIORITY_CLASS => -20,
            HIGH_PRIORITY_CLASS => -10,
            ABOVE_NORMAL_PRIORITY_CLASS => -5,
            BELOW_NORMAL_PRIORITY_CLASS => 5,
            IDLE_PRIORITY_CLASS => 15,
            _ => 0,
        }
    }

    fn read_process_owner(hproc: HANDLE) -> Option<String> {
        let mut token: HANDLE = null_mut();
        if unsafe { OpenProcessToken(hproc, TOKEN_QUERY, &mut token) } == 0 || token.is_null() {
            return None;
        }
        let mut needed = 0u32;
        unsafe {
            let _ = GetTokenInformation(token, TokenUser, null_mut(), 0, &mut needed);
        }
        if needed == 0 || needed > 4096 {
            unsafe { CloseHandle(token) };
            return None;
        }
        let mut buf = vec![0u8; needed as usize];
        let ok = unsafe {
            GetTokenInformation(
                token,
                TokenUser,
                buf.as_mut_ptr() as *mut _,
                needed,
                &mut needed,
            )
        } != 0;
        unsafe { CloseHandle(token) };
        if !ok {
            return None;
        }
        let tu = unsafe { &*(buf.as_ptr() as *const TOKEN_USER) };
        let mut name = [0u16; 128];
        let mut name_len = name.len() as u32;
        let mut dom = [0u16; 128];
        let mut dom_len = dom.len() as u32;
        let mut use_kind: SID_NAME_USE = 0;
        if unsafe {
            LookupAccountSidW(
                null(),
                tu.User.Sid,
                name.as_mut_ptr(),
                &mut name_len,
                dom.as_mut_ptr(),
                &mut dom_len,
                &mut use_kind,
            )
        } != 0
            && name_len > 0
        {
            Some(String::from_utf16_lossy(&name[..name_len as usize]))
        } else {
            None
        }
    }

    fn verify_creation_time(handle: HANDLE, expected: u64) -> bool {
        if expected == 0 {
            return true;
        }
        let mut c_ft: FILETIME = unsafe { zeroed() };
        let mut e_ft: FILETIME = unsafe { zeroed() };
        let mut k_ft: FILETIME = unsafe { zeroed() };
        let mut u_ft: FILETIME = unsafe { zeroed() };
        if unsafe { GetProcessTimes(handle, &mut c_ft, &mut e_ft, &mut k_ft, &mut u_ft) } == 0 {
            return false;
        }
        filetime_u64(c_ft) == expected
    }

    struct CloseCtx {
        target_pid: u32,
        sent: usize,
    }

    unsafe extern "system" fn enum_close_cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let ctx = &mut *(lparam as *mut CloseCtx);
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, &mut pid);
        if pid == ctx.target_pid
            && IsWindowVisible(hwnd) != 0
            && PostMessageW(hwnd, WM_CLOSE, 0, 0) != 0
        {
            ctx.sent += 1;
        }
        1
    }

    pub fn terminate_pid(entry: &ProcEntry, force: bool) -> Result<String, String> {
        if entry.pid <= 4 || entry.pid == std::process::id() as i32 || entry.is_protected {
            return Err(format!("Protected system process: {} ({})", entry.name, entry.pid));
        }

        // Graceful close first when user clicked "End Task" (`force == false`)
        if !force {
            let h_check =
                unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, entry.pid as u32) };
            if h_check.is_null() {
                return Err(format!("Access denied or process exited (PID {})", entry.pid));
            }
            let same = verify_creation_time(h_check, entry.start_ticks);
            unsafe { CloseHandle(h_check) };
            if !same {
                return Err(format!("Refused: PID {} was reused by another process", entry.pid));
            }
            let mut ctx = CloseCtx {
                target_pid: entry.pid as u32,
                sent: 0,
            };
            unsafe {
                EnumWindows(Some(enum_close_cb), &mut ctx as *mut CloseCtx as LPARAM);
            }
            if ctx.sent > 0 {
                return Ok(format!("Sent WM_CLOSE to {} (PID {})", entry.name, entry.pid));
            }
        }

        let access = PROCESS_TERMINATE | PROCESS_QUERY_LIMITED_INFORMATION;
        let h = unsafe { OpenProcess(access, 0, entry.pid as u32) };
        if h.is_null() {
            return Err(format!("Access denied or process exited (PID {})", entry.pid));
        }
        if !verify_creation_time(h, entry.start_ticks) {
            unsafe { CloseHandle(h) };
            return Err(format!("Refused: PID {} was reused by another process", entry.pid));
        }
        let ok = unsafe { TerminateProcess(h, if force { 1 } else { 0 }) } != 0;
        unsafe { CloseHandle(h) };
        if ok {
            Ok(format!("Terminated {} (PID {})", entry.name, entry.pid))
        } else {
            Err(format!("Failed to terminate PID {}", entry.pid))
        }
    }

    pub fn lower_priority_pid(entry: &ProcEntry, _delta: i32) -> Result<String, String> {
        if entry.pid <= 4 || entry.pid == std::process::id() as i32 || entry.is_protected {
            return Err(format!("Protected system process: {} ({})", entry.name, entry.pid));
        }
        let access = PROCESS_SET_INFORMATION | PROCESS_QUERY_LIMITED_INFORMATION;
        let h = unsafe { OpenProcess(access, 0, entry.pid as u32) };
        if h.is_null() {
            return Err(format!("Access denied or process exited (PID {})", entry.pid));
        }
        if !verify_creation_time(h, entry.start_ticks) {
            unsafe { CloseHandle(h) };
            return Err(format!("Refused: PID {} was reused by another process", entry.pid));
        }
        let cur = unsafe { GetPriorityClass(h) };
        let (next_cls, label) = match cur {
            HIGH_PRIORITY_CLASS => (ABOVE_NORMAL_PRIORITY_CLASS, "Above Normal"),
            ABOVE_NORMAL_PRIORITY_CLASS => (NORMAL_PRIORITY_CLASS, "Normal"),
            NORMAL_PRIORITY_CLASS => (BELOW_NORMAL_PRIORITY_CLASS, "Below Normal"),
            _ => (IDLE_PRIORITY_CLASS, "Idle"),
        };
        let ok = unsafe { SetPriorityClass(h, next_cls) } != 0;
        unsafe { CloseHandle(h) };
        if ok {
            Ok(format!("{} (PID {}) -> {} priority", entry.name, entry.pid, label))
        } else {
            Err(format!("Failed to change priority for PID {}", entry.pid))
        }
    }

    /// Safely trims working sets of accessible non-protected user processes via Win32 `EmptyWorkingSet`.
    pub fn trim_user_working_sets() -> (usize, u64) {
        let snap = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
        if snap == INVALID_HANDLE_VALUE || snap.is_null() {
            return (0, 0);
        }
        let mut trimmed = 0usize;
        let mut reclaimed = 0u64;
        let mut pe: PROCESSENTRY32W = unsafe { zeroed() };
        pe.dwSize = size_of::<PROCESSENTRY32W>() as u32;
        let mut ok = unsafe { Process32FirstW(snap, &mut pe) } != 0;
        while ok {
            let pid = pe.th32ProcessID as i32;
            let name = wide_to_string(&pe.szExeFile);
            if pid > 4 && !is_protected(pid, &name, "user") {
                let access = PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SET_QUOTA;
                let h = unsafe { OpenProcess(access, 0, pid as u32) };
                if !h.is_null() {
                    let mut before: PROCESS_MEMORY_COUNTERS = unsafe { zeroed() };
                    before.cb = size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
                    let has_b = unsafe { GetProcessMemoryInfo(h, &mut before, before.cb) } != 0;
                    if unsafe { EmptyWorkingSet(h) } != 0 {
                        trimmed += 1;
                        if has_b {
                            let mut after: PROCESS_MEMORY_COUNTERS = unsafe { zeroed() };
                            after.cb = size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
                            if unsafe { GetProcessMemoryInfo(h, &mut after, after.cb) } != 0 {
                                reclaimed = reclaimed.saturating_add(
                                    (before.WorkingSetSize as u64)
                                        .saturating_sub(after.WorkingSetSize as u64),
                                );
                            }
                        }
                    }
                    unsafe { CloseHandle(h) };
                }
            }
            ok = unsafe { Process32NextW(snap, &mut pe) } != 0;
        }
        unsafe { CloseHandle(snap) };
        (trimmed, reclaimed)
    }
}

#[cfg(windows)]
pub use imp::trim_user_working_sets;
pub use imp::{lower_priority_pid, terminate_pid, ProcessScanner};
