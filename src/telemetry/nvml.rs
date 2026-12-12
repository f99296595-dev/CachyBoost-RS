//! Runtime NVIDIA telemetry. Load the driver once, then poll its supported sensors independently.
use super::models::GpuSnapshot;
use libloading::Library;
use std::ffi::c_void;
use std::ptr::null_mut;

#[cfg(unix)]
fn load_driver() -> Option<Library> {
    // Use the NVIDIA driver's versioned SONAME, not a CUDA toolkit stub.
    unsafe { Library::new("libnvidia-ml.so.1").ok() }
}

#[cfg(windows)]
fn load_driver() -> Option<Library> {
    use libloading::os::windows::{Library as WinLibrary, LOAD_LIBRARY_SEARCH_SYSTEM32};
    use std::path::PathBuf;
    // Do not look for nvml.dll next to a downloaded executable or in the current directory.
    if let Ok(lib) =
        unsafe { WinLibrary::load_with_flags("nvml.dll", LOAD_LIBRARY_SEARCH_SYSTEM32) }
    {
        return Some(lib.into());
    }
    let dir = PathBuf::from(std::env::var_os("ProgramFiles")?);
    if !dir.is_absolute() {
        return None;
    }
    let path = dir.join(r"NVIDIA Corporation\NVSMI\nvml.dll");
    unsafe {
        WinLibrary::load_with_flags(path, LOAD_LIBRARY_SEARCH_SYSTEM32)
            .ok()
            .map(Into::into)
    }
}

#[repr(C)]
#[derive(Default)]
struct TemperatureV1 {
    version: u32,
    sensor_type: u32,
    temperature: i32,
}

#[repr(C)]
#[derive(Default)]
struct PciInfo {
    legacy_id: [u8; 16],
    domain: u32,
    bus: u32,
    device: u32,
    pci_id: u32,
    subsystem: u32,
    bus_id: [u8; 32],
}

type FnPci = unsafe extern "C" fn(*mut c_void, *mut PciInfo) -> i32;
type FnTemperatureV = unsafe extern "C" fn(*mut c_void, *mut TemperatureV1) -> i32;

const NVML_SUCCESS: i32 = 0;
const NVML_TEMPERATURE_GPU: u32 = 0;
const NVML_CLOCK_GRAPHICS: u32 = 0;
const NVML_CLOCK_MEM: u32 = 2;

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct NvmlUtilization {
    gpu: u32,
    memory: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct NvmlMemory {
    total: u64,
    free: u64,
    used: u64,
}

type FnInit = unsafe extern "C" fn() -> i32;
type FnShutdown = unsafe extern "C" fn() -> i32;
type FnDriverVer = unsafe extern "C" fn(*mut u8, u32) -> i32;
type FnDeviceCount = unsafe extern "C" fn(*mut u32) -> i32;
type FnDeviceByIdx = unsafe extern "C" fn(u32, *mut *mut c_void) -> i32;
type FnDeviceName = unsafe extern "C" fn(*mut c_void, *mut u8, u32) -> i32;
type FnUtilRates = unsafe extern "C" fn(*mut c_void, *mut NvmlUtilization) -> i32;
type FnTemperature = unsafe extern "C" fn(*mut c_void, u32, *mut u32) -> i32;
type FnClockInfo = unsafe extern "C" fn(*mut c_void, u32, *mut u32) -> i32;
type FnPowerUsage = unsafe extern "C" fn(*mut c_void, *mut u32) -> i32;
type FnFanSpeed = unsafe extern "C" fn(*mut c_void, *mut u32) -> i32;
type FnMemoryInfo = unsafe extern "C" fn(*mut c_void, *mut NvmlMemory) -> i32;
type FnPState = unsafe extern "C" fn(*mut c_void, *mut u32) -> i32;

#[derive(Clone, Debug, Default)]
struct NvmlSample {
    pub name: String,
    pub driver: String,
    pub load_pct: Option<f32>,
    pub temp_c: Option<f32>,
    pub core_mhz: Option<f32>,
    pub mem_mhz: Option<f32>,
    pub power_w: Option<f32>,
    pub fan_pct: Option<u32>,
    pub vram_used: Option<u64>,
    pub vram_total: Option<u64>,
    pub pstate: Option<u32>,
}

pub(crate) struct NvmlClient {
    _lib: Library,
    pub(super) index: u32,
    pub(super) pci: Option<(u32, u32, u32)>,
    device: *mut c_void,
    name: String,
    driver: String,
    fn_shutdown: Option<FnShutdown>,
    fn_util: Option<FnUtilRates>,
    fn_temp: Option<FnTemperature>,
    fn_temp_v: Option<FnTemperatureV>,
    fn_clock: Option<FnClockInfo>,
    fn_power: Option<FnPowerUsage>,
    fn_fan: Option<FnFanSpeed>,
    fn_mem: Option<FnMemoryInfo>,
    fn_pstate: Option<FnPState>,
}

// Handle is owned exclusively by a single TelemetryEngine on one thread.
unsafe impl Send for NvmlClient {}

impl Drop for NvmlClient {
    fn drop(&mut self) {
        if let Some(shutdown) = self.fn_shutdown {
            unsafe {
                let _ = shutdown();
            }
        }
    }
}

// The caller supplies the signature declared for this symbol by nvml.h.
// All copied pointers stay inside the client owning the library.
unsafe fn sym<T: Copy>(lib: &Library, name: &[u8]) -> Option<T> {
    lib.get::<T>(name).ok().map(|symbol| *symbol)
}

impl NvmlClient {
    pub(crate) fn try_load() -> Option<Self> {
        Self::from_driver(load_driver()?)
    }

    fn from_driver(lib: Library) -> Option<Self> {
        let init: FnInit =
            unsafe { sym(&lib, b"nvmlInit_v2\0").or_else(|| sym(&lib, b"nvmlInit\0")) }?;
        let fn_shutdown: Option<FnShutdown> = unsafe { sym(&lib, b"nvmlShutdown\0") };
        let count_fn: FnDeviceCount = unsafe {
            sym(&lib, b"nvmlDeviceGetCount_v2\0").or_else(|| sym(&lib, b"nvmlDeviceGetCount\0"))
        }?;
        let by_index: FnDeviceByIdx = unsafe {
            sym(&lib, b"nvmlDeviceGetHandleByIndex_v2\0")
                .or_else(|| sym(&lib, b"nvmlDeviceGetHandleByIndex\0"))
        }?;
        if unsafe { init() } != NVML_SUCCESS {
            return None;
        }
        let mut count = 0;
        let mut device = null_mut();
        let found = if unsafe { count_fn(&mut count) } == NVML_SUCCESS {
            (0..count).find(|&index| {
                (unsafe { by_index(index, &mut device) }) == NVML_SUCCESS && !device.is_null()
            })
        } else {
            None
        };
        let Some(index) = found else {
            if let Some(shutdown) = fn_shutdown {
                unsafe {
                    shutdown();
                }
            }
            return None;
        };
        let get_pci: Option<FnPci> = unsafe { sym(&lib, b"nvmlDeviceGetPciInfo_v3\0") };
        let pci = get_pci.and_then(|query| {
            let mut p = PciInfo::default();
            (unsafe { query(device, &mut p) } == NVML_SUCCESS)
                .then_some((p.domain, p.bus, p.device))
        });

        let mut name_buf = [0u8; 96];
        let fn_name: Option<FnDeviceName> = unsafe { sym(&lib, b"nvmlDeviceGetName\0") };
        let name = fn_name
            .and_then(|f| {
                (unsafe { f(device, name_buf.as_mut_ptr(), name_buf.len() as u32) } == NVML_SUCCESS)
                    .then(|| cstr_bytes_to_string(&name_buf))
            })
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "NVIDIA GeForce GPU".into());

        let mut drv_buf = [0u8; 80];
        let fn_drv: Option<FnDriverVer> = unsafe { sym(&lib, b"nvmlSystemGetDriverVersion\0") };
        let driver = fn_drv
            .and_then(|f| {
                (unsafe { f(drv_buf.as_mut_ptr(), drv_buf.len() as u32) } == NVML_SUCCESS)
                    .then(|| format!("NVML {}", cstr_bytes_to_string(&drv_buf)))
            })
            .unwrap_or_else(|| "NVML".into());

        Some(Self {
            index,
            pci,
            device,
            name,
            driver,
            fn_shutdown,
            fn_util: unsafe { sym(&lib, b"nvmlDeviceGetUtilizationRates\0") },
            fn_temp_v: unsafe { sym(&lib, b"nvmlDeviceGetTemperatureV\0") },
            fn_temp: unsafe { sym(&lib, b"nvmlDeviceGetTemperature\0") },
            fn_clock: unsafe { sym(&lib, b"nvmlDeviceGetClockInfo\0") },
            fn_power: unsafe { sym(&lib, b"nvmlDeviceGetPowerUsage\0") },
            fn_fan: unsafe { sym(&lib, b"nvmlDeviceGetFanSpeed\0") },
            fn_mem: unsafe { sym(&lib, b"nvmlDeviceGetMemoryInfo\0") },
            fn_pstate: unsafe { sym(&lib, b"nvmlDeviceGetPerformanceState\0") },
            _lib: lib,
        })
    }

    #[cfg(windows)]
    pub(super) fn model(&self) -> &str {
        &self.name
    }

    pub(super) fn snapshot(&self) -> GpuSnapshot {
        let s = self.sample();
        GpuSnapshot {
            present: true,
            card_id: format!("NVML {}", self.index),
            vendor: "NVIDIA".into(),
            model: s.name,
            driver: s.driver,
            load_pct: s.load_pct,
            temp_c: s.temp_c,
            temp_source: s.temp_c.map(|_| "NVML"),
            core_mhz: s.core_mhz,
            mem_mhz: s.mem_mhz,
            power_w: s.power_w,
            fan_pct: s.fan_pct,
            vram_used: s.vram_used,
            vram_total: s.vram_total,
            power_profile: s
                .pstate
                .map(|p| format!("P{p}"))
                .unwrap_or_else(|| "N/A".into()),
            ..Default::default()
        }
    }

    fn sample(&self) -> NvmlSample {
        let mut s = NvmlSample {
            name: self.name.clone(),
            driver: self.driver.clone(),
            ..Default::default()
        };

        if let Some(f) = self.fn_util {
            let mut u = NvmlUtilization::default();
            if unsafe { f(self.device, &mut u) } == NVML_SUCCESS {
                s.load_pct = (u.gpu <= 100).then_some(u.gpu as f32);
            }
        }
        if let Some(f) = self.fn_temp_v {
            let mut t = TemperatureV1 {
                version: (1 << 24) | std::mem::size_of::<TemperatureV1>() as u32,
                sensor_type: NVML_TEMPERATURE_GPU,
                temperature: 0,
            };
            if unsafe { f(self.device, &mut t) } == NVML_SUCCESS
                && (1..=130).contains(&t.temperature)
            {
                s.temp_c = Some(t.temperature as f32);
            }
        }
        if let Some(f) = self.fn_temp.filter(|_| s.temp_c.is_none()) {
            let mut t = 0u32;
            if unsafe { f(self.device, NVML_TEMPERATURE_GPU, &mut t) } == NVML_SUCCESS
                && (1..=130).contains(&t)
            {
                s.temp_c = Some(t as f32);
            }
        }
        if let Some(f) = self.fn_clock {
            let mut c = 0u32;
            if unsafe { f(self.device, NVML_CLOCK_GRAPHICS, &mut c) } == NVML_SUCCESS && c > 0 {
                s.core_mhz = Some(c as f32);
            }
            let mut m = 0u32;
            if unsafe { f(self.device, NVML_CLOCK_MEM, &mut m) } == NVML_SUCCESS && m > 0 {
                s.mem_mhz = Some(m as f32);
            }
        }
        if let Some(f) = self.fn_power {
            let mut mw = 0u32;
            if unsafe { f(self.device, &mut mw) } == NVML_SUCCESS && mw > 0 {
                s.power_w = Some(mw as f32 / 1000.0);
            }
        }
        if let Some(f) = self.fn_fan {
            let mut pct = 0u32;
            if unsafe { f(self.device, &mut pct) } == NVML_SUCCESS && pct <= 100 {
                s.fan_pct = Some(pct);
            }
        }
        if let Some(f) = self.fn_mem {
            let mut mem = NvmlMemory::default();
            if unsafe { f(self.device, &mut mem) } == NVML_SUCCESS
                && mem.total > 0
                && mem.used <= mem.total
            {
                s.vram_used = Some(mem.used);
                s.vram_total = Some(mem.total);
            }
        }
        if let Some(f) = self.fn_pstate {
            let mut ps = 0u32;
            if unsafe { f(self.device, &mut ps) } == NVML_SUCCESS && ps <= 15 {
                s.pstate = Some(ps);
            }
        }

        s
    }
}

fn cstr_bytes_to_string(buf: &[u8]) -> String {
    let end = buf.iter().position(|&b| b == 0).unwrap_or(buf.len());
    String::from_utf8_lossy(&buf[..end]).trim().to_string()
}
