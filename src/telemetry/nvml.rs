//! Zero-dependency dynamic NVIDIA NVML (`nvml.dll`) loader for Windows.
//! Provides real-time NVIDIA GPU temperature, core/memory clocks, board power (W),
//! fan speed (RPM/%), P-State, utilization, and exact 64-bit VRAM without hard DLL links.

use std::ffi::c_void;
use std::ptr::{null, null_mut};

use windows_sys::Win32::Foundation::{FreeLibrary, HMODULE};
use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};

use super::windows::to_wide;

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
pub(crate) struct NvmlSample {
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
    lib: HMODULE,
    device: *mut c_void,
    name: String,
    driver: String,
    fn_shutdown: Option<FnShutdown>,
    fn_util: Option<FnUtilRates>,
    fn_temp: Option<FnTemperature>,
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
        if !self.lib.is_null() {
            unsafe {
                FreeLibrary(self.lib);
            }
        }
    }
}

unsafe fn sym<T: Copy>(lib: HMODULE, name: &[u8]) -> Option<T> {
    let ptr = GetProcAddress(lib, name.as_ptr());
    ptr.map(|p| std::mem::transmute_copy::<_, T>(&p))
}

impl NvmlClient {
    pub(crate) fn try_load() -> Option<Self> {
        let mut candidates = vec![
            r"C:\Windows\System32\nvml.dll".to_string(),
            "nvml.dll".to_string(),
        ];
        if let Ok(pf) = std::env::var("ProgramFiles") {
            candidates.push(format!(r"{}\NVIDIA Corporation\NVSMI\nvml.dll", pf));
        }

        let mut lib: HMODULE = null_mut();
        for cand in candidates {
            let wide = to_wide(&cand);
            let h = unsafe { LoadLibraryW(wide.as_ptr()) };
            if !h.is_null() {
                lib = h;
                break;
            }
        }
        if lib.is_null() {
            return None;
        }

        let init: FnInit = unsafe {
            sym(lib, b"nvmlInit_v2\0").or_else(|| sym(lib, b"nvmlInit\0"))
        }?;
        if unsafe { init() } != NVML_SUCCESS {
            unsafe {
                FreeLibrary(lib);
            }
            return None;
        }

        let fn_shutdown: Option<FnShutdown> = unsafe { sym(lib, b"nvmlShutdown\0") };
        let fn_count: Option<FnDeviceCount> =
            unsafe { sym(lib, b"nvmlDeviceGetCount_v2\0").or_else(|| sym(lib, b"nvmlDeviceGetCount\0")) };
        let fn_by_idx: Option<FnDeviceByIdx> = unsafe {
            sym(lib, b"nvmlDeviceGetHandleByIndex_v2\0")
                .or_else(|| sym(lib, b"nvmlDeviceGetHandleByIndex\0"))
        };

        let mut count = 0u32;
        let mut device: *mut c_void = null_mut();
        let dev_ok = match (fn_count, fn_by_idx) {
            (Some(fc), Some(fb)) => {
                unsafe { fc(&mut count) == NVML_SUCCESS && count > 0 && fb(0, &mut device) == NVML_SUCCESS && !device.is_null() }
            }
            _ => false,
        };
        if !dev_ok {
            if let Some(sd) = fn_shutdown {
                unsafe {
                    let _ = sd();
                }
            }
            unsafe {
                FreeLibrary(lib);
            }
            return None;
        }

        let mut name_buf = [0u8; 96];
        let fn_name: Option<FnDeviceName> = unsafe { sym(lib, b"nvmlDeviceGetName\0") };
        let name = fn_name
            .and_then(|f| {
                (unsafe { f(device, name_buf.as_mut_ptr(), name_buf.len() as u32) } == NVML_SUCCESS)
                    .then(|| cstr_bytes_to_string(&name_buf))
            })
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "NVIDIA GeForce GPU".into());

        let mut drv_buf = [0u8; 80];
        let fn_drv: Option<FnDriverVer> = unsafe { sym(lib, b"nvmlSystemGetDriverVersion\0") };
        let driver = fn_drv
            .and_then(|f| {
                (unsafe { f(drv_buf.as_mut_ptr(), drv_buf.len() as u32) } == NVML_SUCCESS)
                    .then(|| format!("NVML {}", cstr_bytes_to_string(&drv_buf)))
            })
            .unwrap_or_else(|| "NVIDIA WDDM".into());

        Some(Self {
            lib,
            device,
            name,
            driver,
            fn_shutdown,
            fn_util: unsafe { sym(lib, b"nvmlDeviceGetUtilizationRates\0") },
            fn_temp: unsafe { sym(lib, b"nvmlDeviceGetTemperature\0") },
            fn_clock: unsafe { sym(lib, b"nvmlDeviceGetClockInfo\0") },
            fn_power: unsafe { sym(lib, b"nvmlDeviceGetPowerUsage\0") },
            fn_fan: unsafe { sym(lib, b"nvmlDeviceGetFanSpeed\0") },
            fn_mem: unsafe { sym(lib, b"nvmlDeviceGetMemoryInfo\0") },
            fn_pstate: unsafe { sym(lib, b"nvmlDeviceGetPerformanceState\0") },
        })
    }

    pub(crate) fn sample(&self) -> NvmlSample {
        let mut s = NvmlSample {
            name: self.name.clone(),
            driver: self.driver.clone(),
            ..Default::default()
        };

        if let Some(f) = self.fn_util {
            let mut u = NvmlUtilization::default();
            if unsafe { f(self.device, &mut u) } == NVML_SUCCESS {
                s.load_pct = Some((u.gpu as f32).clamp(0.0, 100.0));
            }
        }
        if let Some(f) = self.fn_temp {
            let mut t = 0u32;
            if unsafe { f(self.device, NVML_TEMPERATURE_GPU, &mut t) } == NVML_SUCCESS
                && (5..=130).contains(&t)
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
            if unsafe { f(self.device, &mut mem) } == NVML_SUCCESS && mem.total > 0 {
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

        let _ = null::<u8>();
        s
    }
}

pub(crate) fn read_nvml_once() -> Option<NvmlSample> {
    NvmlClient::try_load().map(|c| c.sample())
}

fn cstr_bytes_to_string(buf: &[u8]) -> String {
    let end = buf.iter().position(|&b| b == 0).unwrap_or(buf.len());
    String::from_utf8_lossy(&buf[..end]).trim().to_string()
}
