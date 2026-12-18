//! Native compiled Rust benchmarks: CPU 1T, CPU MT, RAM Stream, and uncached Storage I/O.

use std::fs::{self, File};
use std::io::{Read, Write};
#[cfg(unix)]
use std::os::unix::io::AsRawFd;
use std::path::PathBuf;
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::config::Lang;
use crate::security::{create_private_file, secure_cache_dir, trim_heap};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BenchId {
    #[serde(rename = "cpu_1t")]
    CpuSingle,
    #[serde(rename = "cpu_mt")]
    CpuMulti,
    MemStream,
    Storage,
    Latency,
    #[cfg(target_os = "linux")]
    Gpu,
}

impl BenchId {
    pub const ALL: &'static [Self] = &[
        Self::CpuSingle,
        Self::CpuMulti,
        Self::MemStream,
        Self::Storage,
        Self::Latency,
        #[cfg(target_os = "linux")]
        Self::Gpu,
    ];

    pub const fn key(self) -> &'static str {
        match self {
            Self::CpuSingle => "cpu_1t",
            Self::CpuMulti => "cpu_mt",
            Self::MemStream => "mem_stream",
            Self::Storage => "storage",
            Self::Latency => "latency",
            #[cfg(target_os = "linux")]
            Self::Gpu => "gpu",
        }
    }

    pub const fn title(self, lang: Lang) -> &'static str {
        match self {
            Self::CpuSingle => lang.tr("CPU Single-Core (1T)", "CPU Однопоток (1T)"),
            Self::CpuMulti => lang.tr("CPU Multi-Core (MT)", "CPU Многопоток (MT)"),
            Self::MemStream => lang.tr("Memory Stream Bandwidth", "Пропускная способность ОЗУ"),
            Self::Latency => lang.tr("RAM latency", "Задержка ОЗУ"),
            #[cfg(target_os = "linux")]
            Self::Gpu => "GPU · GLX",
            Self::Storage => lang.tr("Storage Sequential I/O", "Скорость накопителя (I/O)"),
        }
    }

    pub const fn description(self, lang: Lang) -> &'static str {
        match self {
            Self::CpuSingle => lang.tr(
                "Native compiled Rust integer+FP kernel (1T)",
                "Нативное ядро integer+FP на 1 потоке",
            ),
            Self::CpuMulti => lang.tr(
                "All logical CPU threads scaling test",
                "Масштабирование на все логические потоки",
            ),
            Self::MemStream => lang.tr(
                "Sequential 64 MiB read/write stream",
                "Последовательный поток чтения/записи 64 MiB",
            ),
            Self::Latency => lang.tr(
                "Random dependent reads · 32 MiB",
                "Случайные зависимые чтения · 32 МиБ",
            ),
            #[cfg(target_os = "linux")]
            Self::Gpu => "glxgears · 640 × 480 · 5 s",
            Self::Storage => {
                if cfg!(windows) {
                    lang.tr(
                        "Safe 128 MiB flushed write + read (%LOCALAPPDATA%)",
                        "Безопасный тест 128 MiB записи/чтения (%LOCALAPPDATA%)",
                    )
                } else {
                    lang.tr(
                        "128 MiB · fsync · cache eviction requested",
                        "128 МиБ · fsync · запрос сброса кэша",
                    )
                }
            }
        }
    }

    pub fn run(self, cancel: &std::sync::atomic::AtomicBool) -> BenchResult {
        match self {
            Self::CpuSingle => run_cpu_single(),
            Self::CpuMulti => run_cpu_multi(),
            Self::MemStream => run_mem_stream(),
            Self::Storage => run_storage_bench(cancel),
            Self::Latency => latency(cancel),
            #[cfg(target_os = "linux")]
            Self::Gpu => crate::lab::gpu(cancel),
        }
    }
}

#[derive(Clone, Debug)]
pub struct BenchResult {
    pub id: BenchId,
    pub score: String,
    pub value: Option<f64>,
    pub read_mib_s: Option<f64>,
    pub detail: String,
}

struct TempFileGuard(PathBuf);

impl Drop for TempFileGuard {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

fn cpu_kernel(iters: u64) -> u64 {
    // Pure integer + FP mix prevented from dead-code elimination via black_box.
    let mut acc: u64 = 0x9E37_79B9_7F4A_7C15;
    let mut f: f64 = 1.000_000_1;
    for i in 0..iters {
        acc = acc
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(i ^ 0x517c_c1b7_2722_0a95);
        acc = acc.rotate_left(13) ^ (acc >> 7);
        f = f * 1.000_000_03 + ((acc & 255) as f64) * 1e-6;
        if f > 1e6 {
            f *= 1e-6;
        }
    }
    std::hint::black_box(acc ^ f.to_bits())
}

pub fn run_cpu_single() -> BenchResult {
    const ITERS: u64 = 35_000_000;
    let t0 = Instant::now();
    let _ = cpu_kernel(ITERS);
    let secs = t0.elapsed().as_secs_f64().max(1e-6);
    let mops = (ITERS as f64 / secs) / 1e6;
    BenchResult {
        id: BenchId::CpuSingle,
        value: Some(mops),
        read_mib_s: None,
        score: format!("{:.2} MOps/s", mops),
        detail: format!("1 thread · {}M ops in {:.2}s", ITERS / 1_000_000, secs),
    }
}

pub fn run_cpu_multi() -> BenchResult {
    const ITERS_PER_THREAD: u64 = 25_000_000;
    let threads = thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4);
    let t0 = Instant::now();
    let handles: Vec<_> = (0..threads)
        .map(|_| thread::spawn(|| cpu_kernel(ITERS_PER_THREAD)))
        .collect();
    let sink = handles
        .into_iter()
        .fold(0u64, |acc, h| acc ^ h.join().unwrap_or(0));
    std::hint::black_box(sink);

    let secs = t0.elapsed().as_secs_f64().max(1e-6);
    let mops = ((ITERS_PER_THREAD as f64 * threads as f64) / secs) / 1e6;
    BenchResult {
        id: BenchId::CpuMulti,
        value: Some(mops),
        read_mib_s: None,
        score: format!("{:.2} MOps/s", mops),
        detail: format!("{} threads · {:.2}s", threads, secs),
    }
}

pub fn run_mem_stream() -> BenchResult {
    // 64 MiB sequential read+write stream (immediately freed and trimmed on return).
    const LEN_U64: usize = 4 * 1024 * 1024; // 32 MiB per buffer
    const PASSES: usize = 12;

    let src = vec![0xA5A5_5A5A_1234_5678u64; LEN_U64];
    let mut dst = vec![0u64; LEN_U64];

    let t0 = Instant::now();
    for pass in 0..PASSES {
        let mask = pass as u64;
        for (out, &inp) in dst.iter_mut().zip(src.iter()) {
            *out = inp ^ mask;
        }
        std::hint::black_box(&dst);
    }
    let secs = t0.elapsed().as_secs_f64().max(1e-6);
    let total_gib = ((LEN_U64 * 8 * 2 * PASSES) as f64) / (1024.0 * 1024.0 * 1024.0);

    drop(src);
    drop(dst);
    trim_heap();

    BenchResult {
        id: BenchId::MemStream,
        value: Some(total_gib / secs),
        read_mib_s: None,
        score: format!("{:.2} GiB/s", total_gib / secs),
        detail: format!("{}×64 MiB R/W stream in {:.2}s", PASSES, secs),
    }
}

fn run_storage_bench(cancel: &std::sync::atomic::AtomicBool) -> BenchResult {
    const BLOCKS: usize = 128; // 128 MiB total

    let dir = match secure_cache_dir() {
        Ok(d) => d,
        Err(e) => {
            return BenchResult {
                id: BenchId::Storage,
                value: None,
                read_mib_s: None,
                score: "Error".into(),
                detail: e,
            };
        }
    };
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::ffi::OsStrExt;
        // Leave at least one test file of free space for other activity.
        let mut info = std::mem::MaybeUninit::<libc::statvfs>::uninit();
        let Ok(path) = std::ffi::CString::new(dir.as_os_str().as_bytes()) else {
            return BenchResult::error(BenchId::Storage, "Invalid cache path");
        };
        if unsafe { libc::statvfs(path.as_ptr(), info.as_mut_ptr()) } != 0 {
            return BenchResult::error(BenchId::Storage, "Free space unavailable");
        }
        let info = unsafe { info.assume_init() };
        if info.f_bavail.saturating_mul(info.f_frsize) < 256 * 1024 * 1024 {
            return BenchResult::error(BenchId::Storage, "Need 256 MiB free");
        }
    }
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let path = dir.join(format!("bench_{}_{}.tmp", std::process::id(), nanos));
    let mut file = match create_private_file(&path) {
        Ok(f) => f,
        Err(e) => return BenchResult::error(BenchId::Storage, e),
    };
    let guard = TempFileGuard(path.clone());
    // Keep an independent read descriptor. Unlink before writing any benchmark
    // payload on Unix so process termination cannot leave 128 MiB behind.
    let mut reader = match File::open(&path) {
        Ok(f) => f,
        Err(e) => return BenchResult::error(BenchId::Storage, e.to_string()),
    };
    #[cfg(unix)]
    drop(guard);
    let chunk = vec![0x5Au8; 1024 * 1024];

    let tw0 = Instant::now();
    let write_res = (|| -> Result<(), String> {
        let f = &mut file;
        for _ in 0..BLOCKS {
            if cancel.load(std::sync::atomic::Ordering::Relaxed) {
                return Err("Stopped".into());
            }
            f.write_all(&chunk).map_err(|e| e.to_string())?;
        }
        f.sync_all().map_err(|e| e.to_string())?;
        // Request cache eviction. The kernel may decline this hint.
        #[cfg(unix)]
        unsafe {
            libc::posix_fadvise(f.as_raw_fd(), 0, 0, libc::POSIX_FADV_DONTNEED);
        }
        Ok(())
    })();
    drop(file);
    if let Err(e) = write_res {
        return BenchResult::error(BenchId::Storage, e);
    }
    let tw = tw0.elapsed().max(Duration::from_micros(1));

    let tr0 = Instant::now();
    let mut read_buf = vec![0u8; 1024 * 1024];
    let read_res = (|| -> std::io::Result<usize> {
        let f = &mut reader;
        #[cfg(unix)]
        unsafe {
            libc::posix_fadvise(f.as_raw_fd(), 0, 0, libc::POSIX_FADV_DONTNEED);
            libc::posix_fadvise(f.as_raw_fd(), 0, 0, libc::POSIX_FADV_SEQUENTIAL);
        }
        let mut total = 0usize;
        while total < BLOCKS * 1024 * 1024 {
            if cancel.load(std::sync::atomic::Ordering::Relaxed) {
                break;
            }
            let n = f.read(&mut read_buf)?;
            if n == 0 {
                break;
            }
            total += n;
        }
        Ok(total)
    })();
    let tr = tr0.elapsed().max(Duration::from_micros(1));

    drop(reader);
    #[cfg(not(unix))]
    drop(guard);
    drop(chunk);
    drop(read_buf);
    trim_heap();

    if read_res.ok() != Some(BLOCKS * 1024 * 1024) {
        return BenchResult {
            id: BenchId::Storage,
            value: None,
            read_mib_s: None,
            score: "Error".into(),
            detail: "Failed to write/read private cache benchmark file".into(),
        };
    }

    let w_mbps = (BLOCKS as f64) / tw.as_secs_f64();
    let r_mbps = (BLOCKS as f64) / tr.as_secs_f64();
    BenchResult {
        id: BenchId::Storage,
        value: Some(w_mbps),
        read_mib_s: Some(r_mbps),
        score: format!("W {:.0} / R {:.0} MiB/s", w_mbps, r_mbps),
        detail: "128 MiB fsync write + uncached seq read (~/.cache, 0600)".into(),
    }
}

impl BenchResult {
    pub fn error(id: BenchId, msg: impl Into<String>) -> Self {
        Self {
            id,
            score: "N/A".into(),
            value: None,
            read_mib_s: None,
            detail: msg.into(),
        }
    }
}

// Sattolo shuffle makes one cycle. Each load depends on the preceding address.
fn latency(cancel: &std::sync::atomic::AtomicBool) -> BenchResult {
    const N: usize = 8 * 1024 * 1024;
    let mut links: Vec<u32> = (0..N as u32).collect();
    let mut seed = 0x9e3779b9u32;
    for i in (1..N).rev() {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        links.swap(i, seed as usize % i);
    }
    let mut index = 0;
    let start = Instant::now();
    for _ in 0..128 {
        if cancel.load(std::sync::atomic::Ordering::Relaxed) {
            return BenchResult::error(BenchId::Latency, "Stopped");
        }
        for _ in 0..N / 128 {
            index = links[index as usize];
        }
    }
    std::hint::black_box(index);
    let ns = start.elapsed().as_secs_f64() * 1e9 / N as f64;
    BenchResult {
        id: BenchId::Latency,
        score: format!("{ns:.2} ns"),
        value: Some(ns),
        read_mib_s: None,
        detail: "32 MiB · lower is better".into(),
    }
}
