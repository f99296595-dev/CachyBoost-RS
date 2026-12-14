//! Cross-platform security primitives for CachyBoost-RS (Linux & Windows):
//! - Trusted binary resolution (prevents PATH hijacking via relative / unsafe directories)
//! - Subprocess execution with concurrent pipe draining, hard timeouts, and `CREATE_NO_WINDOW`
//! - Symlink-safe private file creation (`O_NOFOLLOW`, `0o600`/`0o700`, atomic replace)
//! - Strict allowlist / token validators for profiles, schedulers, displays, and XDG Exec.

use std::env;
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
#[cfg(unix)]
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt};
#[cfg(windows)]
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

#[cfg(unix)]
const TRUSTED_BIN_DIRS: &[&str] = &["/usr/bin", "/usr/local/bin", "/bin"];

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Ask the OS allocator to release unused working-set pages back to the system.
pub fn trim_heap() {
    #[cfg(unix)]
    unsafe {
        libc::malloc_trim(0);
    }
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::System::Threading::{GetCurrentProcess, SetProcessWorkingSetSize};
        let _ = SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX);
    }
}

/// Resolve an executable safely: prefer standard system directories first,
/// then fall back to absolute, safe directories in `$PATH`.
pub fn resolve_trusted_bin(name: &str) -> Option<PathBuf> {
    if name.is_empty()
        || name.contains('/')
        || name.contains('\\')
        || name.contains('\0')
        || name.starts_with('-')
    {
        return None;
    }

    #[cfg(unix)]
    {
        for dir in TRUSTED_BIN_DIRS {
            let p = Path::new(dir).join(name);
            if is_safe_executable(&p) {
                return Some(p);
            }
        }
        let path_var = env::var_os("PATH")?;
        for dir in env::split_paths(&path_var) {
            if !dir.is_absolute() {
                continue; // Refuse relative PATH entries such as "."
            }
            let Ok(meta) = fs::metadata(&dir) else { continue };
            if (meta.mode() & 0o002) != 0 {
                continue; // Skip world-writable directories
            }
            let candidate = dir.join(name);
            if is_safe_executable(&candidate) {
                return Some(candidate);
            }
        }
        None
    }

    #[cfg(windows)]
    {
        let sys_root = env::var_os("SystemRoot")
            .or_else(|| env::var_os("WINDIR"))
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .unwrap_or_else(|| PathBuf::from(r"C:\Windows"));

        let has_ext = Path::new(name).extension().is_some();
        let candidates_for = |dir: &Path| -> Option<PathBuf> {
            if has_ext {
                let p = dir.join(name);
                if p.is_file() {
                    return Some(p);
                }
            } else {
                for ext in ["exe", "cmd", "bat"] {
                    let p = dir.join(format!("{}.{}", name, ext));
                    if p.is_file() {
                        return Some(p);
                    }
                }
            }
            None
        };

        for dir in [
            sys_root.join("System32"),
            sys_root.join("SysWOW64"),
            sys_root.clone(),
        ] {
            if let Some(found) = candidates_for(&dir) {
                return Some(found);
            }
        }
        let path_var = env::var_os("PATH")?;
        for dir in env::split_paths(&path_var) {
            if !dir.is_absolute() {
                continue;
            }
            if let Some(found) = candidates_for(&dir) {
                return Some(found);
            }
        }
        None
    }
}

#[cfg(unix)]
fn is_safe_executable(path: &Path) -> bool {
    let Ok(meta) = fs::metadata(path) else {
        return false;
    };
    if !meta.is_file() {
        return false;
    }
    let mode = meta.mode();
    // Must be executable and NOT world-writable
    (mode & 0o111) != 0 && (mode & 0o002) == 0
}

/// Run an external command with fixed argv (no shell) and a hard timeout.
///
/// stdout/stderr are drained concurrently on helper threads so that a child producing
/// more than the OS pipe buffer (~64 KiB) can never deadlock until the timeout.
pub fn run_cmd_timeout(bin: &Path, args: &[&str], timeout: Duration) -> Result<Output, String> {
    let mut cmd = Command::new(bin);
    cmd.args(args)
        .env("LC_ALL", "C")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);

    let mut child = cmd
        .spawn()
        .map_err(|e| format!("Failed to spawn {}: {}", bin.display(), e))?;

    let out_reader = child.stdout.take().map(spawn_pipe_reader);
    let err_reader = child.stderr.take().map(spawn_pipe_reader);
    let collect = |h: Option<std::thread::JoinHandle<Vec<u8>>>| -> Vec<u8> {
        h.and_then(|h| h.join().ok()).unwrap_or_default()
    };

    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                return Ok(Output {
                    status,
                    stdout: collect(out_reader),
                    stderr: collect(err_reader),
                });
            }
            Ok(None) => {
                if start.elapsed() >= timeout {
                    let _ = child.kill();
                    let _ = child.wait();
                    let _ = collect(out_reader);
                    let _ = collect(err_reader);
                    return Err(format!(
                        "{} timed out after {}s",
                        bin.file_name().and_then(|s| s.to_str()).unwrap_or("cmd"),
                        timeout.as_secs()
                    ));
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            Err(e) => {
                let _ = child.kill();
                let _ = child.wait();
                let _ = collect(out_reader);
                let _ = collect(err_reader);
                return Err(e.to_string());
            }
        }
    }
}

/// Drain a child pipe on a helper thread (capped at 8 MiB to bound memory).
fn spawn_pipe_reader<R: Read + Send + 'static>(mut pipe: R) -> std::thread::JoinHandle<Vec<u8>> {
    std::thread::spawn(move || {
        const CAP: usize = 8 * 1024 * 1024;
        let mut buf = Vec::new();
        let mut chunk = [0u8; 8192];
        loop {
            match pipe.read(&mut chunk) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    if buf.len() < CAP {
                        let take = n.min(CAP - buf.len());
                        buf.extend_from_slice(&chunk[..take]);
                    }
                }
            }
        }
        buf
    })
}

/// Resolve the current user's home directory safely.
pub fn home_dir() -> PathBuf {
    #[cfg(unix)]
    {
        if let Some(h) = env::var_os("HOME").map(PathBuf::from).filter(|p| p.is_absolute()) {
            return h;
        }
        unsafe {
            let pw = libc::getpwuid(libc::geteuid());
            if !pw.is_null() && !(*pw).pw_dir.is_null() {
                let s = std::ffi::CStr::from_ptr((*pw).pw_dir).to_string_lossy().into_owned();
                if s.starts_with('/') {
                    return PathBuf::from(s);
                }
            }
        }
        PathBuf::from("/")
    }

    #[cfg(windows)]
    {
        if let Some(h) = env::var_os("USERPROFILE")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
        {
            return h;
        }
        if let (Some(drive), Some(path)) = (env::var_os("HOMEDRIVE"), env::var_os("HOMEPATH")) {
            let mut joined = PathBuf::from(drive);
            joined.push(path);
            if joined.is_absolute() {
                return joined;
            }
        }
        PathBuf::from(r"C:\")
    }
}

/// Resolve per-user configuration directory (`~/.config` on Unix, `%APPDATA%` on Windows).
pub fn config_base_dir() -> PathBuf {
    #[cfg(unix)]
    {
        xdg_base_dir("XDG_CONFIG_HOME", ".config")
    }
    #[cfg(windows)]
    {
        env::var_os("APPDATA")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .unwrap_or_else(|| home_dir().join("AppData").join("Roaming"))
    }
}

/// Resolve per-user cache directory (`~/.cache` on Unix, `%LOCALAPPDATA%` on Windows).
pub fn cache_base_dir() -> PathBuf {
    #[cfg(unix)]
    {
        xdg_base_dir("XDG_CACHE_HOME", ".cache")
    }
    #[cfg(windows)]
    {
        env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .unwrap_or_else(|| home_dir().join("AppData").join("Local"))
    }
}

/// Resolve per-user data directory (`~/.local/share` on Unix, `%LOCALAPPDATA%` on Windows).
#[cfg(unix)]
pub fn xdg_base_dir(var: &str, default_rel: &str) -> PathBuf {
    env::var_os(var)
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| home_dir().join(default_rel))
}

/// Return private per-user cache directory (owner-only on Unix, refusing symlinks).
pub fn secure_cache_dir() -> Result<PathBuf, String> {
    let dir = cache_base_dir().join("cachyboost-rs");
    ensure_private_dir(&dir)?;
    Ok(dir)
}

/// Ensure a directory exists, is not a symlink, and on Unix has owner-only `0o700` permissions.
pub fn ensure_private_dir(dir: &Path) -> Result<(), String> {
    #[cfg(unix)]
    {
        match fs::symlink_metadata(dir) {
            Ok(meta) => {
                if meta.file_type().is_symlink() || !meta.is_dir() {
                    return Err(format!("Refusing unsafe non-directory path: {}", dir.display()));
                }
            }
            Err(_) => {
                if let Some(parent) = dir.parent() {
                    fs::create_dir_all(parent).map_err(|e| e.to_string())?;
                }
                match fs::DirBuilder::new().mode(0o700).create(dir) {
                    Ok(()) => {}
                    Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
                    Err(e) => return Err(e.to_string()),
                }
            }
        }
        let meta = fs::symlink_metadata(dir).map_err(|e| e.to_string())?;
        if meta.file_type().is_symlink() || !meta.is_dir() {
            return Err(format!("Refusing unsafe non-directory path: {}", dir.display()));
        }
        if meta.uid() != unsafe { libc::geteuid() } {
            return Err(format!("Refusing directory owned by another user: {}", dir.display()));
        }
        if meta.mode() & 0o077 != 0 {
            fs::set_permissions(dir, fs::Permissions::from_mode(0o700))
                .map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    #[cfg(windows)]
    {
        if let Ok(meta) = fs::symlink_metadata(dir) {
            if meta.file_type().is_symlink() || !meta.is_dir() {
                return Err(format!("Refusing unsafe non-directory path: {}", dir.display()));
            }
        } else {
            fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        Ok(())
    }
}

/// Create a brand-new private file (fails atomically if file or symlink already exists).
pub fn create_private_file(path: &Path) -> Result<File, String> {
    let mut opts = OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        opts.mode(0o600).custom_flags(libc::O_NOFOLLOW);
    }
    opts.open(path)
        .map_err(|e| format!("Failed to create {}: {}", path.display(), e))
}

/// Atomically write a private file without following symlinks at either temp or destination.
pub fn write_private_file_atomic(path: &Path, data: &[u8]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    if let Ok(meta) = fs::symlink_metadata(path) {
        if meta.file_type().is_symlink() {
            return Err(format!("Refusing to overwrite symlink: {}", path.display()));
        }
    }
    static ATOMIC_SEQ: AtomicU64 = AtomicU64::new(0);
    let seq = ATOMIC_SEQ.fetch_add(1, Ordering::Relaxed);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let fname = path.file_name().and_then(|s| s.to_str()).unwrap_or("file");
    let tmp = path.with_file_name(format!(
        ".{}.{}.{}.{}.tmp",
        fname,
        std::process::id(),
        nanos,
        seq
    ));

    let write_res = (|| -> Result<(), String> {
        let mut f = create_private_file(&tmp)?;
        f.write_all(data).map_err(|e| e.to_string())?;
        f.sync_all().map_err(|e| e.to_string())?;
        Ok(())
    })();
    if let Err(e) = write_res {
        let _ = fs::remove_file(&tmp);
        return Err(e);
    }
    let mut last_err = None;
    let attempts = if cfg!(windows) { 5 } else { 1 };
    for attempt in 0..attempts {
        match fs::rename(&tmp, path) {
            Ok(()) => return Ok(()),
            Err(e) => {
                let retryable = cfg!(windows)
                    && matches!(
                        e.kind(),
                        std::io::ErrorKind::PermissionDenied
                            | std::io::ErrorKind::AlreadyExists
                            | std::io::ErrorKind::WouldBlock
                    );
                last_err = Some(e);
                if retryable && attempt + 1 < attempts {
                    std::thread::sleep(Duration::from_millis(12 * (attempt as u64 + 1)));
                    continue;
                }
                break;
            }
        }
    }
    let _ = fs::remove_file(&tmp);
    Err(last_err.map_or_else(|| "atomic rename failed".into(), |e| e.to_string()))
}

/// Strict allowlist for power profile identifiers (prevents flag/argument injection).
#[cfg(any(unix, test))]
pub fn validate_tuned_profile(profile: &str) -> Result<&'static str, String> {
    match profile {
        "power_saver" | "powersave" => Ok("powersave"),
        "balanced" => Ok("balanced"),
        "performance" | "throughput-performance" => Ok("throughput-performance"),
        "gaming" | "latency-performance" => Ok("latency-performance"),
        "desktop" => Ok("desktop"),
        "accelerator-performance" => Ok("accelerator-performance"),
        _ => Err(format!("Rejected unsupported power profile: {}", profile)),
    }
}

/// Strict validator for sched_ext scheduler names (`[A-Za-z0-9_-]{1,32}`, cannot start with `-`).
#[cfg(any(unix, test))]
pub fn validate_scx_name(name: &str) -> Result<&str, String> {
    if name.is_empty() || name.len() > 32 || name.starts_with('-') {
        return Err("Invalid sched_ext scheduler name".into());
    }
    if !name
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    {
        return Err("Invalid characters in sched_ext scheduler name".into());
    }
    Ok(name)
}

/// Strict validator for display output names and mode IDs.
#[cfg(any(unix, test))]
pub fn validate_kscreen_token(tok: &str) -> Result<&str, String> {
    if tok.is_empty() || tok.len() > 40 || tok.starts_with('-') {
        return Err("Invalid display token".into());
    }
    if !tok
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'@' | b'\\'))
    {
        return Err("Invalid characters in display token".into());
    }
    Ok(tok)
}

/// Escape an executable path for XDG Desktop Entry `Exec="..."` per freedesktop.org spec.
#[cfg(any(unix, test))]
pub fn escape_desktop_exec(path: &str) -> Result<String, String> {
    if path.is_empty() || path.chars().any(|c| c.is_control()) {
        return Err("Executable path contains invalid control characters".into());
    }
    let mut out = String::with_capacity(path.len() + 8);
    for ch in path.chars() {
        match ch {
            '"' | '`' | '$' => {
                out.push_str("\\\\");
                out.push(ch);
            }
            '\\' => out.push_str("\\\\\\\\"),
            '%' => out.push_str("%%"),
            _ => out.push(ch),
        }
    }
    Ok(out)
}

/// Validate config string identifiers (theme IDs, surface styles, corner styles).
pub fn is_safe_ident(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 32
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

/// Validate `--screenshot` output path (must end with `.png` and not target a symlink).
pub fn validate_screenshot_path(path: &Path) -> Result<(), String> {
    let ext_ok = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.eq_ignore_ascii_case("png"))
        .unwrap_or(false);
    if !ext_ok {
        return Err("Screenshot output path must end with .png".into());
    }
    if let Ok(meta) = fs::symlink_metadata(path) {
        if meta.file_type().is_symlink() {
            return Err(format!("Refusing to overwrite symlink: {}", path.display()));
        }
    }
    Ok(())
}
