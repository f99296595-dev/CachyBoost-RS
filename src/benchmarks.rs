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

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BenchId {
    CpuSingle,
    CpuMulti,
    MemStream,
    Storage,
}

impl BenchId {
    pub const ALL: [Self; 4] = [
        Self::CpuSingle,
        Self::CpuMulti,
        Self::MemStream,
        Self::Storage,
    ];

    pub const fn key(self) -> &'static str {
        match self {
            Self::CpuSingle => "cpu_1t",
            Self::CpuMulti => "cpu_mt",
            Self::MemStream => "mem_stream",
            Self::Storage => "storage",
        }
    }

    pub const fn title(self, lang: Lang) -> &'static str {
        match self {
            Self::CpuSingle => lang.tr("CPU Single-Core (1T)", "CPU Однопоток (1T)"),
            Self::CpuMulti => lang.tr("CPU Multi-Core (MT)", "CPU Многопоток (MT)"),
            Self::MemStream => lang.tr("Memory Stream Bandwidth", "Пропускная способность ОЗУ"),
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
            Self::Storage => {
                if cfg!(windows) {
                    lang.tr(
                        "Safe 128 MiB flushed write + read (%LOCALAPPDATA%)",
                        "Безопасный тест 128 MiB записи/чтения (%LOCALAPPDATA%)",
                    )
                } else {
                    lang.tr(
                        "Safe 128 MiB fsync write + uncached read (~/.cache, 0600)",
                        "Безопасный тест 128 MiB fsync write + read без кэша (~/.cache, 0600)",
                    )
                }
            }
        }
    }

    pub fn run(self) -> BenchResult {
        match self {
            Self::CpuSingle => run_cpu_single(),
            Self::CpuMulti => run_cpu_multi(),
            Self::MemStream => run_mem_stream(),
            Self::Storage => run_storage_bench(),
        }
    }
}

#[derive(Clone, Debug)]
pub struct BenchResult {
    pub id: BenchId,
    pub score: String,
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
        score: format!("{:.1} MOps/s", mops),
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
        score: format!("{:.1} MOps/s", mops),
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
        std::hint::black_box(dst[pass]);
    }
    let secs = t0.elapsed().as_secs_f64().max(1e-6);
    let total_gib = ((LEN_U64 * 8 * 2 * PASSES) as f64) / (1024.0 * 1024.0 * 1024.0);

    drop(src);
    drop(dst);
    trim_heap();

    BenchResult {
        id: BenchId::MemStream,
        score: format!("{:.2} GiB/s", total_gib / secs),
        detail: format!("{}×64 MiB R/W stream in {:.2}s", PASSES, secs),
    }
}

pub fn run_storage_bench() -> BenchResult {
    const BLOCKS: usize = 128; // 128 MiB total

    let dir = match secure_cache_dir() {
        Ok(d) => d,
        Err(e) => {
            return BenchResult {
                id: BenchId::Storage,
                score: "Error".into(),
                detail: e,
            };
        }
    };
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let path = dir.join(format!("bench_{}_{}.tmp", std::process::id(), nanos));
    let guard = TempFileGuard(path.clone());
    let chunk = vec![0x5Au8; 1024 * 1024];

    let tw0 = Instant::now();
    let write_res = (|| -> Result<(), String> {
        let mut f = create_private_file(&path)?;
        for _ in 0..BLOCKS {
            f.write_all(&chunk).map_err(|e| e.to_string())?;
        }
        f.sync_all().map_err(|e| e.to_string())?;
        // Evict clean written pages on Unix so the read pass hits real storage, not RAM page cache.
        #[cfg(unix)]
        unsafe {
            libc::posix_fadvise(f.as_raw_fd(), 0, 0, libc::POSIX_FADV_DONTNEED);
        }
        Ok(())
    })();
    let tw = tw0.elapsed().max(Duration::from_micros(1));

    let tr0 = Instant::now();
    let mut read_buf = vec![0u8; 1024 * 1024];
    let read_res = (|| -> std::io::Result<usize> {
        let mut f = File::open(&path)?;
        #[cfg(unix)]
        unsafe {
            libc::posix_fadvise(f.as_raw_fd(), 0, 0, libc::POSIX_FADV_DONTNEED);
            libc::posix_fadvise(f.as_raw_fd(), 0, 0, libc::POSIX_FADV_SEQUENTIAL);
        }
        let mut total = 0usize;
        loop {
            let n = f.read(&mut read_buf)?;
            if n == 0 {
                break;
            }
            total += n;
        }
        Ok(total)
    })();
    let tr = tr0.elapsed().max(Duration::from_micros(1));

    drop(guard);
    drop(chunk);
    drop(read_buf);
    trim_heap();

    if write_res.is_err() || read_res.is_err() {
        return BenchResult {
            id: BenchId::Storage,
            score: "Error".into(),
            detail: "Failed to write/read private cache benchmark file".into(),
        };
    }

    let w_mbps = (BLOCKS as f64) / tw.as_secs_f64();
    let r_mbps = (BLOCKS as f64) / tr.as_secs_f64();
    BenchResult {
        id: BenchId::Storage,
        score: format!("W {:.0} / R {:.0} MiB/s", w_mbps, r_mbps),
        detail: "128 MiB fsync write + uncached seq read (~/.cache, 0600)".into(),
    }
}
