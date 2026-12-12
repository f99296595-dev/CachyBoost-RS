//! Native Windows telemetry engine using direct Win32 / NT / PDH / IP Helper / NVML / WLAN / Storage IOCTL APIs.
//! Zero subprocesses in the hot path; <1 ms sweep on Windows 10 & Windows 11.

use std::collections::{BTreeMap, HashMap};
use std::env;
use std::ffi::{c_void, OsStr};
use std::mem::{size_of, zeroed};
use std::os::windows::ffi::OsStrExt;
use std::ptr::{null, null_mut};
use std::time::{Duration, Instant};

use windows_sys::Wdk::System::SystemInformation::{
    NtQuerySystemInformation, SystemProcessorPerformanceInformation,
};
use windows_sys::Win32::Foundation::{
    CloseHandle, FreeLibrary, ERROR_NO_MORE_ITEMS, ERROR_SUCCESS, FILETIME, HANDLE, HMODULE,
    INVALID_HANDLE_VALUE,
};
use windows_sys::Win32::NetworkManagement::IpHelper::{
    FreeMibTable, GetIfTable2, GetIpAddrTable, IF_TYPE_SOFTWARE_LOOPBACK, MIB_IF_TABLE2,
    MIB_IPADDRTABLE,
};
use windows_sys::Win32::NetworkManagement::Ndis::IfOperStatusUp;
use windows_sys::Win32::NetworkManagement::WiFi::{
    wlan_interface_state_connected, wlan_intf_opcode_current_connection,
    WLAN_CONNECTION_ATTRIBUTES, WLAN_INTERFACE_INFO_LIST,
};
use windows_sys::Win32::Storage::FileSystem::{
    BusTypeAta, BusTypeAtapi, BusTypeNvme, BusTypeSas, BusTypeSata, BusTypeScsi, BusTypeUsb,
    CreateFileW, GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDriveStringsW,
    GetVolumeInformationW, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
};
use windows_sys::Win32::System::Ioctl::{
    PropertyStandardQuery, StorageDeviceProperty, StorageDeviceSeekPenaltyProperty,
    DEVICE_SEEK_PENALTY_DESCRIPTOR, IOCTL_STORAGE_GET_DEVICE_NUMBER, IOCTL_STORAGE_QUERY_PROPERTY,
    STORAGE_DEVICE_DESCRIPTOR, STORAGE_DEVICE_NUMBER, STORAGE_PROPERTY_QUERY,
};
use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows_sys::Win32::System::Performance::{
    PdhAddEnglishCounterW, PdhCloseQuery, PdhCollectQueryData, PdhGetFormattedCounterArrayW,
    PdhGetFormattedCounterValue, PdhOpenQueryW, PDH_FMT_COUNTERVALUE, PDH_FMT_COUNTERVALUE_ITEM_W,
    PDH_FMT_DOUBLE, PDH_FMT_LARGE,
};
use windows_sys::Win32::System::Power::{
    CallNtPowerInformation, GetSystemPowerStatus, ProcessorInformation, SystemBatteryState,
    SYSTEM_BATTERY_STATE, SYSTEM_POWER_STATUS,
};
use windows_sys::Win32::System::ProcessStatus::{
    GetPerformanceInfo, GetProcessMemoryInfo, PERFORMANCE_INFORMATION, PROCESS_MEMORY_COUNTERS,
};
use windows_sys::Win32::System::Registry::{
    RegCloseKey, RegEnumKeyExW, RegEnumValueW, RegOpenKeyExW, RegQueryValueExW, HKEY,
    HKEY_LOCAL_MACHINE, KEY_READ, REG_BINARY, REG_DWORD, REG_QWORD, REG_SZ,
};
use windows_sys::Win32::System::SystemInformation::{
    GetLogicalProcessorInformationEx, GetSystemInfo, GetTickCount64, GlobalMemoryStatusEx,
    RelationCache, RelationProcessorCore, MEMORYSTATUSEX, SYSTEM_INFO,
    SYSTEM_LOGICAL_PROCESSOR_INFORMATION_EX,
};
use windows_sys::Win32::System::Threading::{GetCurrentProcess, GetSystemTimes};
use windows_sys::Win32::System::WindowsProgramming::SYSTEM_PROCESSOR_PERFORMANCE_INFORMATION;
use windows_sys::Win32::System::IO::DeviceIoControl;

use crate::ring_buffer::HistoryStore;

use super::models::{
    CoreSnapshot, CpuSnapshot, DiskInfo, GpuSnapshot, MemorySnapshot, NetworkSnapshot,
    PartitionInfo, PowerSnapshot, StorageSnapshot, SystemSnapshot, TelemetryFrame,
};
use super::nvapi::NvApi;
use super::nvml::NvmlClient;
use super::wddm::Adapter;

const DRIVE_REMOVABLE: u32 = 2;
const DRIVE_FIXED: u32 = 3;

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct ProcessorPowerInformation {
    number: u32,
    max_mhz: u32,
    current_mhz: u32,
    mhz_limit: u32,
    max_idle_state: u32,
    current_idle_state: u32,
}

// ── Dynamic WLAN (`wlanapi.dll`) client (zero static DLL dependency) ─────────

type FnWlanOpenHandle = unsafe extern "system" fn(u32, *const c_void, *mut u32, *mut HANDLE) -> u32;
type FnWlanCloseHandle = unsafe extern "system" fn(HANDLE, *const c_void) -> u32;
type FnWlanEnumInterfaces =
    unsafe extern "system" fn(HANDLE, *const c_void, *mut *mut WLAN_INTERFACE_INFO_LIST) -> u32;
type FnWlanQueryInterface = unsafe extern "system" fn(
    HANDLE,
    *const windows_sys::core::GUID,
    i32,
    *const c_void,
    *mut u32,
    *mut *mut c_void,
    *mut i32,
) -> u32;
type FnWlanFreeMemory = unsafe extern "system" fn(*mut c_void);

struct WlanClient {
    lib: HMODULE,
    handle: HANDLE,
    fn_close: FnWlanCloseHandle,
    fn_enum: FnWlanEnumInterfaces,
    fn_query: FnWlanQueryInterface,
    fn_free: FnWlanFreeMemory,
}

unsafe impl Send for WlanClient {}

impl Drop for WlanClient {
    fn drop(&mut self) {
        if !self.handle.is_null() {
            unsafe {
                let _ = (self.fn_close)(self.handle, null());
            }
        }
        if !self.lib.is_null() {
            unsafe {
                FreeLibrary(self.lib);
            }
        }
    }
}

impl WlanClient {
    fn try_load() -> Option<Self> {
        let wide = to_wide("wlanapi.dll");
        let lib = unsafe { LoadLibraryW(wide.as_ptr()) };
        if lib.is_null() {
            return None;
        }
        unsafe {
            let open: Option<FnWlanOpenHandle> = load_sym(lib, b"WlanOpenHandle\0");
            let close: Option<FnWlanCloseHandle> = load_sym(lib, b"WlanCloseHandle\0");
            let enum_if: Option<FnWlanEnumInterfaces> = load_sym(lib, b"WlanEnumInterfaces\0");
            let query_if: Option<FnWlanQueryInterface> = load_sym(lib, b"WlanQueryInterface\0");
            let free_mem: Option<FnWlanFreeMemory> = load_sym(lib, b"WlanFreeMemory\0");
            let (Some(fn_open), Some(fn_close), Some(fn_enum), Some(fn_query), Some(fn_free)) =
                (open, close, enum_if, query_if, free_mem)
            else {
                FreeLibrary(lib);
                return None;
            };
            let mut neg = 0u32;
            let mut handle: HANDLE = null_mut();
            if fn_open(2, null(), &mut neg, &mut handle) != 0 || handle.is_null() {
                FreeLibrary(lib);
                return None;
            }
            Some(Self {
                lib,
                handle,
                fn_close,
                fn_enum,
                fn_query,
                fn_free,
            })
        }
    }

    fn read_signal_dbm(&self) -> Option<f32> {
        let mut list_ptr: *mut WLAN_INTERFACE_INFO_LIST = null_mut();
        if unsafe { (self.fn_enum)(self.handle, null(), &mut list_ptr) } != 0 || list_ptr.is_null()
        {
            return None;
        }
        let mut best_dbm: Option<f32> = None;
        unsafe {
            let count = (*list_ptr).dwNumberOfItems as usize;
            let ifaces = std::slice::from_raw_parts((*list_ptr).InterfaceInfo.as_ptr(), count);
            for iface in ifaces {
                if iface.isState != wlan_interface_state_connected {
                    continue;
                }
                let mut data_size = 0u32;
                let mut data_ptr: *mut c_void = null_mut();
                let rc = (self.fn_query)(
                    self.handle,
                    &iface.InterfaceGuid,
                    wlan_intf_opcode_current_connection,
                    null(),
                    &mut data_size,
                    &mut data_ptr,
                    null_mut(),
                );
                if rc == 0
                    && !data_ptr.is_null()
                    && data_size as usize >= size_of::<WLAN_CONNECTION_ATTRIBUTES>()
                {
                    let attrs = &*(data_ptr as *const WLAN_CONNECTION_ATTRIBUTES);
                    let quality = attrs.wlanAssociationAttributes.wlanSignalQuality.min(100);
                    best_dbm = Some((quality as f32 * 0.5) - 100.0);
                    (self.fn_free)(data_ptr);
                    break;
                }
                if !data_ptr.is_null() {
                    (self.fn_free)(data_ptr);
                }
            }
            (self.fn_free)(list_ptr as *mut c_void);
        }
        best_dbm
    }
}

unsafe fn load_sym<T: Copy>(lib: HMODULE, name: &[u8]) -> Option<T> {
    GetProcAddress(lib, name.as_ptr()).map(|p| std::mem::transmute_copy::<_, T>(&p))
}

// ── PDH Performance Counters (Locale-Independent English Paths) ──────────────

struct PdhCounters {
    query: isize,
    cpu_perf: Option<isize>,
    thermal_zones: Option<isize>,
    gpu_util: Option<isize>,
    gpu_vram: Option<isize>,
    gpu_shared: Option<isize>,
    disk_read_arr: Option<isize>,
    disk_write_arr: Option<isize>,
    swap_in: Option<isize>,
    swap_out: Option<isize>,
}

impl Drop for PdhCounters {
    fn drop(&mut self) {
        if self.query != 0 {
            unsafe {
                PdhCloseQuery(self.query);
            }
        }
    }
}

impl PdhCounters {
    fn new() -> Self {
        let mut query: isize = 0;
        let ok = unsafe { PdhOpenQueryW(null(), 0, &mut query) } == 0 && query != 0;
        if !ok {
            return Self {
                query: 0,
                cpu_perf: None,
                thermal_zones: None,
                gpu_util: None,
                gpu_vram: None,
                gpu_shared: None,
                disk_read_arr: None,
                disk_write_arr: None,
                swap_in: None,
                swap_out: None,
            };
        }
        let add = |path: &str| -> Option<isize> {
            let wide = to_wide(path);
            let mut h: isize = 0;
            if unsafe { PdhAddEnglishCounterW(query, wide.as_ptr(), 0, &mut h) } == 0 && h != 0 {
                Some(h)
            } else {
                None
            }
        };
        let s = Self {
            query,
            cpu_perf: add(r"\Processor Information(*)\% Processor Performance"),
            thermal_zones: add(r"\Thermal Zone Information(*)\Temperature"),
            gpu_util: add(r"\GPU Engine(*)\Utilization Percentage"),
            gpu_vram: add(r"\GPU Adapter Memory(*)\Dedicated Usage"),
            gpu_shared: add(r"\GPU Adapter Memory(*)\Shared Usage"),
            disk_read_arr: add(r"\LogicalDisk(*)\Disk Read Bytes/sec"),
            disk_write_arr: add(r"\LogicalDisk(*)\Disk Write Bytes/sec"),
            swap_in: add(r"\Memory\Pages Input/sec"),
            swap_out: add(r"\Memory\Pages Output/sec"),
        };
        unsafe {
            let _ = PdhCollectQueryData(s.query);
        }
        s
    }

    fn collect(&self) {
        if self.query != 0 {
            unsafe {
                let _ = PdhCollectQueryData(self.query);
            }
        }
    }

    fn read_double(counter: Option<isize>) -> Option<f64> {
        let h = counter?;
        let mut val: PDH_FMT_COUNTERVALUE = unsafe { zeroed() };
        if unsafe { PdhGetFormattedCounterValue(h, PDH_FMT_DOUBLE, null_mut(), &mut val) } == 0 {
            let v = unsafe { val.Anonymous.doubleValue };
            if v.is_finite() && v >= 0.0 {
                return Some(v);
            }
        }
        None
    }

    fn read_named_doubles(counter: Option<isize>) -> Vec<(String, f64)> {
        let Some(h) = counter else {
            return Vec::new();
        };
        let mut buf_size = 0u32;
        let mut item_count = 0u32;
        unsafe {
            let _ = PdhGetFormattedCounterArrayW(
                h,
                PDH_FMT_DOUBLE,
                &mut buf_size,
                &mut item_count,
                null_mut(),
            );
        }
        if buf_size == 0 || item_count == 0 {
            return Vec::new();
        }
        let mut raw = vec![0u8; buf_size as usize];
        let items_ptr = raw.as_mut_ptr() as *mut PDH_FMT_COUNTERVALUE_ITEM_W;
        let rc = unsafe {
            PdhGetFormattedCounterArrayW(
                h,
                PDH_FMT_DOUBLE,
                &mut buf_size,
                &mut item_count,
                items_ptr,
            )
        };
        if rc != 0 {
            return Vec::new();
        }
        let slice = unsafe { std::slice::from_raw_parts(items_ptr, item_count as usize) };
        let mut out = Vec::with_capacity(slice.len());
        for item in slice {
            if item.FmtValue.CStatus <= 1 {
                let v = unsafe { item.FmtValue.Anonymous.doubleValue };
                if v.is_finite() && v >= 0.0 {
                    let name = unsafe { wide_ptr_to_string(item.szName) };
                    out.push((name, v));
                }
            }
        }
        out
    }

    fn read_named_u64s(counter: Option<isize>) -> Vec<(String, u64)> {
        let Some(h) = counter else {
            return Vec::new();
        };
        let mut buf_size = 0u32;
        let mut item_count = 0u32;
        unsafe {
            let _ = PdhGetFormattedCounterArrayW(
                h,
                PDH_FMT_LARGE,
                &mut buf_size,
                &mut item_count,
                null_mut(),
            );
        }
        if buf_size == 0 || item_count == 0 {
            return Vec::new();
        }
        let mut raw = vec![0u8; buf_size as usize];
        let items_ptr = raw.as_mut_ptr() as *mut PDH_FMT_COUNTERVALUE_ITEM_W;
        let rc = unsafe {
            PdhGetFormattedCounterArrayW(
                h,
                PDH_FMT_LARGE,
                &mut buf_size,
                &mut item_count,
                items_ptr,
            )
        };
        if rc != 0 {
            return Vec::new();
        }
        let slice = unsafe { std::slice::from_raw_parts(items_ptr, item_count as usize) };
        let mut out = Vec::with_capacity(slice.len());
        for item in slice {
            if item.FmtValue.CStatus <= 1 {
                let v = unsafe { item.FmtValue.Anonymous.largeValue };
                if v >= 0 {
                    let name = unsafe { wide_ptr_to_string(item.szName) };
                    out.push((name, v as u64));
                }
            }
        }
        out
    }

    /// Task-Manager-accurate GPU utilization: sum active processes per `(luid, engtype)`
    /// and take the highest engine load so 3D + Copy + VideoDecode never over-count.
    fn gpu_engine_max_pct(&self, adapter: Option<&Adapter>) -> Option<f32> {
        let mut items = Self::read_named_doubles(self.gpu_util);
        if let Some(a) = adapter {
            items.retain(|(name, _)| name.to_ascii_lowercase().contains(&a.luid));
        }
        if items.is_empty() {
            return None;
        }
        let mut by_engine: HashMap<(&str, &str), f64> = HashMap::new();
        for (name, val) in &items {
            if *val <= 0.0 {
                continue;
            }
            let luid = name
                .find("luid_")
                .and_then(|i| name[i..].split("_phys_").next())
                .unwrap_or("gpu0");
            let eng = name
                .rfind("engtype_")
                .map(|i| &name[i..])
                .unwrap_or("3D");
            *by_engine.entry((luid, eng)).or_insert(0.0) += *val;
        }
        let max_val = by_engine.values().copied().fold(0.0f64, f64::max);
        Some((max_val as f32).clamp(0.0, 100.0))
    }

    /// Highest active GPU adapter memory counter (avoids double-counting iGPU + dGPU).
    fn max_adapter_u64(counter: Option<isize>, adapter: Option<&Adapter>) -> Option<u64> {
        let mut items = Self::read_named_u64s(counter);
        if let Some(a) = adapter {
            items.retain(|(name, _)| name.to_ascii_lowercase().contains(&a.luid));
        }
        items.into_iter().map(|(_, v)| v).max()
    }

    /// Parse `\Processor Information(*)\% Processor Performance` into per-core multipliers.
    fn cpu_perf_ratios(&self) -> (Option<f64>, HashMap<usize, f64>) {
        let mut total = None;
        let mut per_core = HashMap::new();
        for (name, pct) in Self::read_named_doubles(self.cpu_perf) {
            if pct <= 1.0 || pct > 400.0 {
                continue;
            }
            if name == "_Total" {
                total = Some(pct / 100.0);
            } else if let Some((_, core_s)) = name.split_once(',') {
                if let Ok(idx) = core_s.parse::<usize>() {
                    per_core.insert(idx, pct / 100.0);
                }
            }
        }
        (total, per_core)
    }

    /// Read ACPI thermal zones from PDH (`Kelvin` -> `°C`) and return the hottest plausible zone.
    fn max_thermal_zone_c(&self) -> Option<f32> {
        let mut hottest: Option<f32> = None;
        for (_, raw) in Self::read_named_doubles(self.thermal_zones) {
            if let Some(c) = kelvin_to_celsius(raw) {
                hottest = Some(hottest.map_or(c, |prev| prev.max(c)));
            }
        }
        hottest
    }

    /// Per-volume LogicalDisk bytes/sec map (`"C:"` -> rate) plus `"_Total"`.
    fn logical_disk_rates(counter: Option<isize>) -> HashMap<String, f64> {
        let mut map = HashMap::new();
        for (name, val) in Self::read_named_doubles(counter) {
            map.insert(name.to_uppercase(), val);
        }
        map
    }
}

fn kelvin_to_celsius(raw: f64) -> Option<f32> {
    // PDH reports Kelvin (e.g. 318 K) or tenths of Kelvin (e.g. 3182 dK) depending on driver.
    let c = if raw > 1500.0 {
        raw / 10.0 - 273.15
    } else if raw > 200.0 {
        raw - 273.15
    } else {
        raw
    };
    ((10.0..=125.0).contains(&c)).then_some(c as f32)
}

/// On-demand ACPI thermal zone reader for the Diagnostics Sensors table.
pub(crate) fn read_acpi_thermal_zones_once() -> Vec<(String, f32)> {
    let mut query: isize = 0;
    if unsafe { PdhOpenQueryW(null(), 0, &mut query) } != 0 || query == 0 {
        return Vec::new();
    }
    let wide = to_wide(r"\Thermal Zone Information(*)\Temperature");
    let mut counter: isize = 0;
    let mut out = Vec::new();
    if unsafe { PdhAddEnglishCounterW(query, wide.as_ptr(), 0, &mut counter) } == 0 && counter != 0
    {
        unsafe {
            let _ = PdhCollectQueryData(query);
        }
        for (name, raw) in PdhCounters::read_named_doubles(Some(counter)) {
            if let Some(c) = kelvin_to_celsius(raw) {
                out.push((name, c));
            }
        }
    }
    unsafe {
        let _ = PdhCloseQuery(query);
    }
    out
}

// ── Physical Storage Metadata (`IOCTL_STORAGE_QUERY_PROPERTY`, zero Admin) ──

#[derive(Clone, Debug)]
struct VolumeEntry {
    drive_key: String, // "C:"
    part: PartitionInfo,
    phys_disk_num: Option<u32>,
    model: String,
    dtype: String,
}

fn query_volume_storage_meta(drive_key: &str) -> (Option<u32>, String, String) {
    let dev_path = to_wide(&format!(r"\\.\{}", drive_key));
    let h = unsafe {
        CreateFileW(
            dev_path.as_ptr(),
            0, // Metadata-only query: succeeds as standard non-admin user!
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            null(),
            OPEN_EXISTING,
            0,
            null_mut(),
        )
    };
    if h.is_null() || h == INVALID_HANDLE_VALUE {
        return (None, "Windows Storage Drive".into(), "Disk".into());
    }

    // 1. Physical drive number
    let mut sdn: STORAGE_DEVICE_NUMBER = unsafe { zeroed() };
    let mut ret = 0u32;
    let disk_num = if unsafe {
        DeviceIoControl(
            h,
            IOCTL_STORAGE_GET_DEVICE_NUMBER,
            null(),
            0,
            &mut sdn as *mut _ as *mut c_void,
            size_of::<STORAGE_DEVICE_NUMBER>() as u32,
            &mut ret,
            null_mut(),
        )
    } != 0
    {
        Some(sdn.DeviceNumber)
    } else {
        None
    };

    // 2. Vendor, Product model & Bus type
    let mut model = String::new();
    let mut bus_type = 0i32;
    let mut query: STORAGE_PROPERTY_QUERY = unsafe { zeroed() };
    query.PropertyId = StorageDeviceProperty;
    query.QueryType = PropertyStandardQuery;
    let mut buf = vec![0u8; 1024];
    let mut out_bytes = 0u32;
    if unsafe {
        DeviceIoControl(
            h,
            IOCTL_STORAGE_QUERY_PROPERTY,
            &query as *const _ as *const c_void,
            size_of::<STORAGE_PROPERTY_QUERY>() as u32,
            buf.as_mut_ptr() as *mut c_void,
            buf.len() as u32,
            &mut out_bytes,
            null_mut(),
        )
    } != 0
        && out_bytes as usize >= size_of::<STORAGE_DEVICE_DESCRIPTOR>()
    {
        let desc = unsafe { &*(buf.as_ptr() as *const STORAGE_DEVICE_DESCRIPTOR) };
        bus_type = desc.BusType;
        let vendor = read_cstr_at(&buf, desc.VendorIdOffset as usize);
        let product = read_cstr_at(&buf, desc.ProductIdOffset as usize);
        model = match (vendor.is_empty(), product.is_empty()) {
            (false, false) => {
                if product.to_lowercase().starts_with(&vendor.to_lowercase()) {
                    product
                } else {
                    format!("{} {}", vendor, product)
                }
            }
            (true, false) => product,
            (false, true) => vendor,
            (true, true) => String::new(),
        };
    }

    // 3. NVMe / USB / SSD / HDD classification
    let dtype = if bus_type == BusTypeNvme {
        "NVMe"
    } else if bus_type == BusTypeUsb {
        "USB"
    } else if [BusTypeSata, BusTypeAta, BusTypeAtapi, BusTypeScsi, BusTypeSas].contains(&bus_type) {
        let mut sq: STORAGE_PROPERTY_QUERY = unsafe { zeroed() };
        sq.PropertyId = StorageDeviceSeekPenaltyProperty;
        sq.QueryType = PropertyStandardQuery;
        let mut sp: DEVICE_SEEK_PENALTY_DESCRIPTOR = unsafe { zeroed() };
        let mut sp_bytes = 0u32;
        if unsafe {
            DeviceIoControl(
                h,
                IOCTL_STORAGE_QUERY_PROPERTY,
                &sq as *const _ as *const c_void,
                size_of::<STORAGE_PROPERTY_QUERY>() as u32,
                &mut sp as *mut _ as *mut c_void,
                size_of::<DEVICE_SEEK_PENALTY_DESCRIPTOR>() as u32,
                &mut sp_bytes,
                null_mut(),
            )
        } != 0
        {
            if sp.IncursSeekPenalty == 0 {
                "SSD"
            } else {
                "HDD"
            }
        } else {
            "SSD"
        }
    } else {
        "Disk"
    };

    unsafe {
        CloseHandle(h);
    }

    if model.is_empty() {
        model = format!("Windows {} Drive", dtype);
    }
    (disk_num, model, dtype.into())
}

fn read_cstr_at(buf: &[u8], offset: usize) -> String {
    if offset == 0 || offset >= buf.len() {
        return String::new();
    }
    let slice = &buf[offset..];
    let end = slice.iter().position(|&b| b == 0).unwrap_or(slice.len());
    String::from_utf8_lossy(&slice[..end])
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

// ── Static GPU Info ──────────────────────────────────────────────────────────

struct GpuStatic {
    present: bool,
    vendor: String,
    model: String,
    driver: String,
    vram_total: Option<u64>,
}

// ── TelemetryEngine ──────────────────────────────────────────────────────────

pub struct TelemetryEngine {
    pdh: PdhCounters,
    nvml: Option<NvmlClient>,
    adapter: Option<Adapter>,
    nvapi: Option<NvApi>,
    wlan: Option<WlanClient>,
    // CPU
    cpu_model: String,
    phys_cores: usize,
    logical_threads: usize,
    base_mhz: Option<f32>,
    cpu_caches: String,
    prev_sys_times: Option<(u64, u64)>,
    prev_per_core: Vec<(u64, u64)>,
    // GPU
    gpu: GpuStatic,
    // Memory
    page_size: u64,
    // Storage
    cached_vols: Vec<VolumeEntry>,
    last_vols_ts: Instant,
    // Network
    prev_net: HashMap<u64, (u64, u64, Instant)>,
    cached_ips: HashMap<u32, String>,
    cached_wifi_dbm: Option<f32>,
    last_net_meta_ts: Instant,
    // System
    distro: String,
    kernel: String,
    cached_plan: String,
    last_plan_ts: Instant,
}

impl Default for TelemetryEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl TelemetryEngine {
    pub fn new() -> Self {
        let mut sys_info: SYSTEM_INFO = unsafe { zeroed() };
        unsafe {
            GetSystemInfo(&mut sys_info);
        }
        let logical_threads = (sys_info.dwNumberOfProcessors as usize).max(1);
        let page_size = (sys_info.dwPageSize as u64).max(4096);

        let (phys_cores, cpu_caches) = discover_cpu_topology(logical_threads);
        let cpu_model = reg_read_string(
            HKEY_LOCAL_MACHINE,
            r"HARDWARE\DESCRIPTION\System\CentralProcessor\0",
            "ProcessorNameString",
        )
        .map(|s| s.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "Windows x64 CPU".into());

        let base_mhz = reg_read_u64(
            HKEY_LOCAL_MACHINE,
            r"HARDWARE\DESCRIPTION\System\CentralProcessor\0",
            "~MHz",
        )
        .map(|v| v as f32);

        let nvml = NvmlClient::try_load();
        let wlan = WlanClient::try_load();
        let gpu = discover_primary_gpu();
        let nvapi = if nvml.is_some() || gpu.vendor == "NVIDIA" {
            NvApi::open(
                nvml.as_ref().map_or(&gpu.model, NvmlClient::model),
                nvml.as_ref().and_then(|client| client.pci),
            )
        } else {
            None
        };
        let adapter = Adapter::find(nvml.as_ref(), &gpu.model);
        let (distro, kernel) = detect_windows_version();
        let past = Instant::now() - Duration::from_secs(60);

        let mut engine = Self {
            pdh: PdhCounters::new(),
            nvml,
            nvapi,
            adapter,
            wlan,
            cpu_model,
            phys_cores,
            logical_threads,
            base_mhz,
            cpu_caches,
            prev_sys_times: None,
            prev_per_core: Vec::new(),
            gpu,
            page_size,
            cached_vols: Vec::new(),
            last_vols_ts: past,
            prev_net: HashMap::new(),
            cached_ips: HashMap::new(),
            cached_wifi_dbm: None,
            last_net_meta_ts: past,
            distro,
            kernel,
            cached_plan: "Balanced".into(),
            last_plan_ts: past,
        };

        let _ = engine.sample_cpu_loads();
        engine
    }

    pub fn collect(&mut self, history: &mut HistoryStore) -> TelemetryFrame {
        let now = Instant::now();
        self.pdh.collect();

        if now.duration_since(self.last_plan_ts) >= Duration::from_secs(3) {
            self.cached_plan = crate::integrations::active_windows_power_plan_name();
            self.last_plan_ts = now;
        }

        let cpu = self.collect_cpu();
        let gpu = self.collect_gpu();
        let mem = self.collect_mem();
        let storage = self.collect_storage(now);
        let net = self.collect_net(now);
        let power = collect_power();
        let system = SystemSnapshot {
            distro: self.distro.clone(),
            kernel: self.kernel.clone(),
            session: "Win32".into(),
            uptime_sec: unsafe { GetTickCount64() } / 1000,
            active_profile: self.cached_plan.clone(),
            fans: Vec::new(),
        };
        let self_rss_mib = read_self_rss_mib();

        let frame = TelemetryFrame {
            cpu,
            gpu,
            mem,
            storage,
            net,
            power,
            system,
            self_rss_mib,
        };
        history.push(now, &frame);
        frame
    }

    fn sample_cpu_loads(&mut self) -> (f32, Vec<f32>) {
        let mut buf = vec![
            unsafe { zeroed::<SYSTEM_PROCESSOR_PERFORMANCE_INFORMATION>() };
            self.logical_threads
        ];
        let mut ret_len = 0u32;
        let status = unsafe {
            NtQuerySystemInformation(
                SystemProcessorPerformanceInformation,
                buf.as_mut_ptr() as *mut _,
                (buf.len() * size_of::<SYSTEM_PROCESSOR_PERFORMANCE_INFORMATION>()) as u32,
                &mut ret_len,
            )
        };

        let mut per_core = Vec::with_capacity(self.logical_threads);
        if status >= 0 && ret_len > 0 {
            let count = (ret_len as usize
                / size_of::<SYSTEM_PROCESSOR_PERFORMANCE_INFORMATION>())
            .min(buf.len());
            let mut cur = Vec::with_capacity(count);
            for item in &buf[..count] {
                let idle = item.IdleTime.max(0) as u64;
                let total =
                    (item.KernelTime.max(0) as u64).saturating_add(item.UserTime.max(0) as u64);
                cur.push((total, idle));
            }
            if self.prev_per_core.len() == cur.len() {
                for (&(t1, i1), &(t0, i0)) in cur.iter().zip(self.prev_per_core.iter()) {
                    let dt = t1.saturating_sub(t0);
                    let pct = if dt == 0 {
                        0.0
                    } else {
                        let di = i1.saturating_sub(i0);
                        ((1.0 - (di as f64 / dt as f64)) * 100.0).clamp(0.0, 100.0) as f32
                    };
                    per_core.push(pct);
                }
            } else {
                per_core.resize(cur.len(), 0.0);
            }
            self.prev_per_core = cur;
        }

        let mut ft_idle: FILETIME = unsafe { zeroed() };
        let mut ft_kernel: FILETIME = unsafe { zeroed() };
        let mut ft_user: FILETIME = unsafe { zeroed() };
        let mut total_load = if !per_core.is_empty() {
            per_core.iter().sum::<f32>() / per_core.len() as f32
        } else {
            0.0
        };
        if unsafe { GetSystemTimes(&mut ft_idle, &mut ft_kernel, &mut ft_user) } != 0 {
            let idle = filetime_u64(ft_idle);
            let total = filetime_u64(ft_kernel).saturating_add(filetime_u64(ft_user));
            if per_core.is_empty() {
                if let Some((pt, pi)) = self.prev_sys_times {
                    let dt = total.saturating_sub(pt);
                    if dt > 0 {
                        let di = idle.saturating_sub(pi);
                        total_load =
                            ((1.0 - (di as f64 / dt as f64)) * 100.0).clamp(0.0, 100.0) as f32;
                    }
                }
                per_core.resize(self.logical_threads, total_load);
            }
            self.prev_sys_times = Some((total, idle));
        }

        (total_load, per_core)
    }

    fn collect_cpu(&mut self) -> CpuSnapshot {
        let (total_load, loads) = self.sample_cpu_loads();
        let (total_perf_ratio, per_core_perf) = self.pdh.cpu_perf_ratios();

        let mut ppi = vec![ProcessorPowerInformation::default(); self.logical_threads];
        let ppi_ok = unsafe {
            CallNtPowerInformation(
                ProcessorInformation,
                null(),
                0,
                ppi.as_mut_ptr() as *mut _,
                (ppi.len() * size_of::<ProcessorPowerInformation>()) as u32,
            ) == 0
        };

        let mut freq_sum = 0.0f64;
        let mut freq_cnt = 0usize;
        let mut max_seen_mhz: Option<f32> = self.base_mhz;
        let mut min_seen_mhz: Option<f32> = None;
        let mut cores = Vec::with_capacity(loads.len());

        for (i, &load) in loads.iter().enumerate() {
            let ppi_base = if ppi_ok && i < ppi.len() && ppi[i].max_mhz > 0 {
                Some(ppi[i].max_mhz as f32)
            } else {
                self.base_mhz
            };
            // Prefer real Turbo Boost clock from PDH `% Processor Performance` * base MHz
            let freq_mhz = if let (Some(base), Some(&ratio)) = (ppi_base, per_core_perf.get(&i)) {
                Some((base as f64 * ratio).clamp(400.0, 7500.0) as f32)
            } else if let (Some(base), Some(ratio)) = (ppi_base, total_perf_ratio) {
                Some((base as f64 * ratio).clamp(400.0, 7500.0) as f32)
            } else if ppi_ok && i < ppi.len() && ppi[i].current_mhz > 0 {
                Some(ppi[i].current_mhz as f32)
            } else {
                ppi_base
            };

            if let Some(f) = freq_mhz {
                freq_sum += f as f64;
                freq_cnt += 1;
                max_seen_mhz = Some(max_seen_mhz.map_or(f, |m| m.max(f)));
                min_seen_mhz = Some(min_seen_mhz.map_or(f, |m| m.min(f)));
            }
            cores.push(CoreSnapshot {
                id: i,
                load_pct: load,
                freq_mhz,
            });
        }
        let avg_freq_mhz = (freq_cnt > 0).then(|| (freq_sum / freq_cnt as f64) as f32);
        let boost = match (avg_freq_mhz, self.base_mhz) {
            (Some(avg), Some(base)) if base > 500.0 => Some(avg > base * 1.03),
            _ => None,
        };
        let temp_c = self.pdh.max_thermal_zone_c();

        CpuSnapshot {
            model: self.cpu_model.clone(),
            physical_cores: self.phys_cores,
            logical_threads: loads.len().max(self.logical_threads),
            total_load,
            avg_freq_mhz,
            min_freq_mhz: min_seen_mhz.or(self.base_mhz),
            max_freq_mhz: max_seen_mhz,
            temp_c,
            power_w: None,
            power_label: "ACPI".into(),
            driver: "Windows ACPI".into(),
            governor: self.cached_plan.clone(),
            epp: "NT".into(),
            boost,
            sched_ext: "NT Kernel".into(),
            caches: self.cpu_caches.clone(),
            cores,
        }
    }

    fn collect_gpu(&self) -> GpuSnapshot {
        let mut gpu = if let Some(client) = &self.nvml {
            let mut gpu = client.snapshot();
            if gpu.model.eq_ignore_ascii_case(&self.gpu.model) {
                gpu.vram_total = gpu.vram_total.or(self.gpu.vram_total);
            }
            gpu
        } else if self.gpu.present {
            GpuSnapshot {
                present: true,
                card_id: "WDDM".into(),
                vendor: self.gpu.vendor.clone(),
                model: self.gpu.model.clone(),
                driver: self.gpu.driver.clone(),
                vram_total: self.gpu.vram_total,
                power_profile: "WDDM".into(),
                ..Default::default()
            }
        } else {
            return GpuSnapshot::default();
        };
        if let Some(api) = &self.nvapi {
            api.fill_missing(&mut gpu);
        }
        let adapter = self.adapter.as_ref();
        if let Some(a) = adapter {
            a.fill_missing(&mut gpu);
        }
        if adapter.is_some() || self.nvml.is_none() {
            gpu.load_pct = gpu
                .load_pct
                .or_else(|| self.pdh.gpu_engine_max_pct(adapter));
            gpu.vram_used = gpu
                .vram_used
                .or_else(|| PdhCounters::max_adapter_u64(self.pdh.gpu_vram, adapter));
            gpu.gtt_used = PdhCounters::max_adapter_u64(self.pdh.gpu_shared, adapter);
        }
        gpu
    }

    fn collect_mem(&self) -> MemorySnapshot {
        let mut ms: MEMORYSTATUSEX = unsafe { zeroed() };
        ms.dwLength = size_of::<MEMORYSTATUSEX>() as u32;
        let ok = unsafe { GlobalMemoryStatusEx(&mut ms) } != 0;

        let total = if ok { ms.ullTotalPhys } else { 0 };
        let available = if ok { ms.ullAvailPhys } else { 0 };
        let used = total.saturating_sub(available);
        let percent_used = if total > 0 {
            (used as f64 / total as f64 * 100.0) as f32
        } else {
            0.0
        };

        let mut pi: PERFORMANCE_INFORMATION = unsafe { zeroed() };
        pi.cb = size_of::<PERFORMANCE_INFORMATION>() as u32;
        let pi_ok = unsafe { GetPerformanceInfo(&mut pi, pi.cb) } != 0;
        let ps = if pi_ok && pi.PageSize > 0 {
            pi.PageSize as u64
        } else {
            self.page_size
        };
        let cached = if pi_ok {
            (pi.SystemCache as u64).saturating_mul(ps)
        } else {
            0
        };

        let swap_total = if ok {
            ms.ullTotalPageFile.saturating_sub(ms.ullTotalPhys)
        } else {
            0
        };
        let commit_used = if ok {
            ms.ullTotalPageFile.saturating_sub(ms.ullAvailPageFile)
        } else {
            0
        };
        let swap_used = commit_used.saturating_sub(used).min(swap_total);
        let swap_pct = if swap_total > 0 {
            (swap_used as f64 / swap_total as f64 * 100.0) as f32
        } else {
            0.0
        };

        let swap_in_bps = PdhCounters::read_double(self.pdh.swap_in).unwrap_or(0.0) * ps as f64;
        let swap_out_bps = PdhCounters::read_double(self.pdh.swap_out).unwrap_or(0.0) * ps as f64;

        MemorySnapshot {
            total,
            used,
            available,
            cached,
            buffers: 0,
            percent_used,
            swap_total,
            swap_used,
            swap_pct,
            swap_in_bps,
            swap_out_bps,
            zram: None,
        }
    }

    fn collect_storage(&mut self, now: Instant) -> StorageSnapshot {
        if now.duration_since(self.last_vols_ts) >= Duration::from_secs(6)
            || self.cached_vols.is_empty()
        {
            self.cached_vols = collect_windows_volumes();
            self.last_vols_ts = now;
        }

        let read_rates = PdhCounters::logical_disk_rates(self.pdh.disk_read_arr);
        let write_rates = PdhCounters::logical_disk_rates(self.pdh.disk_write_arr);
        let total_read_bps = read_rates.get("_TOTAL").copied().unwrap_or(0.0);
        let total_write_bps = write_rates.get("_TOTAL").copied().unwrap_or(0.0);

        let sys_drive = env::var("SystemDrive")
            .unwrap_or_else(|_| "C:".into())
            .to_uppercase();
        let root = self
            .cached_vols
            .iter()
            .find(|v| v.drive_key == sys_drive)
            .or_else(|| self.cached_vols.first());
        let (root_used, root_total, root_pct) = root
            .map(|r| (r.part.used, r.part.total, r.part.pct))
            .unwrap_or((0, 0, 0.0));

        // Deduplicate volumes onto their real PhysicalDriveN while summing per-volume R/W throughput
        let mut by_phys: BTreeMap<u32, DiskInfo> = BTreeMap::new();
        let mut ungrouped: Vec<DiskInfo> = Vec::new();
        for vol in &self.cached_vols {
            let r_bps = read_rates.get(&vol.drive_key).copied().unwrap_or(0.0);
            let w_bps = write_rates.get(&vol.drive_key).copied().unwrap_or(0.0);
            if let Some(num) = vol.phys_disk_num {
                by_phys
                    .entry(num)
                    .and_modify(|d| {
                        d.size_bytes = d.size_bytes.saturating_add(vol.part.total);
                        d.read_bps += r_bps;
                        d.write_bps += w_bps;
                    })
                    .or_insert_with(|| DiskInfo {
                        name: format!("Disk {}", num),
                        model: vol.model.clone(),
                        dtype: vol.dtype.clone(),
                        size_bytes: vol.part.total,
                        read_bps: r_bps,
                        write_bps: w_bps,
                        temp_c: None,
                    });
            } else {
                ungrouped.push(DiskInfo {
                    name: vol.drive_key.clone(),
                    model: vol.model.clone(),
                    dtype: vol.dtype.clone(),
                    size_bytes: vol.part.total,
                    read_bps: r_bps,
                    write_bps: w_bps,
                    temp_c: None,
                });
            }
        }
        let mut disks: Vec<DiskInfo> = by_phys.into_values().collect();
        disks.extend(ungrouped);

        let partitions = self.cached_vols.iter().map(|v| v.part.clone()).collect();

        StorageSnapshot {
            disks,
            partitions,
            total_read_bps,
            total_write_bps,
            root_used,
            root_total,
            root_pct,
        }
    }

    fn collect_net(&mut self, now: Instant) -> NetworkSnapshot {
        if now.duration_since(self.last_net_meta_ts) >= Duration::from_secs(4) {
            self.cached_ips = read_ipv4_by_if_index();
            self.cached_wifi_dbm = self.wlan.as_ref().and_then(WlanClient::read_signal_dbm);
            self.last_net_meta_ts = now;
        }

        let mut rx_bps = 0.0;
        let mut tx_bps = 0.0;
        let mut primary = String::new();
        let mut primary_if_idx = 0u32;
        let mut primary_score = 0u8;
        let mut vpn = String::new();

        unsafe {
            let mut table: *mut MIB_IF_TABLE2 = null_mut();
            if GetIfTable2(&mut table) == 0 && !table.is_null() {
                let count = (*table).NumEntries as usize;
                let rows = std::slice::from_raw_parts((*table).Table.as_ptr(), count);
                for row in rows {
                    if row.OperStatus != IfOperStatusUp || row.Type == IF_TYPE_SOFTWARE_LOOPBACK {
                        continue;
                    }
                    let alias = wide_to_string(&row.Alias);
                    let desc = wide_to_string(&row.Description);
                    let low = format!("{} {}", alias, desc).to_lowercase();
                    if is_virtual_noise_adapter(&low) {
                        continue;
                    }
                    if is_vpn_adapter(&low) {
                        if vpn.is_empty() {
                            vpn = alias;
                        }
                        continue;
                    }

                    let rb = row.InOctets;
                    let tb = row.OutOctets;
                    let has_ip = self.cached_ips.contains_key(&row.InterfaceIndex);
                    let is_main = low.contains("wi-fi")
                        || low.contains("wireless")
                        || low.contains("ethernet")
                        || low.contains("realtek")
                        || low.contains("intel")
                        || low.contains("mediatek")
                        || low.contains("qualcomm");
                    let score = u8::from(has_ip) * 4 + u8::from(is_main) * 2 + u8::from(rb > 0);
                    if score > primary_score || primary.is_empty() {
                        primary = alias;
                        primary_if_idx = row.InterfaceIndex;
                        primary_score = score;
                    }

                    let key = row.InterfaceLuid.Value;
                    if let Some(&(prb, ptb, pts)) = self.prev_net.get(&key) {
                        let dt = now.duration_since(pts).as_secs_f64();
                        if dt > 0.05 {
                            rx_bps += rb.saturating_sub(prb) as f64 / dt;
                            tx_bps += tb.saturating_sub(ptb) as f64 / dt;
                        }
                    }
                    self.prev_net.insert(key, (rb, tb, now));
                }
                FreeMibTable(table as *const _);
            }
        }

        let ipv4 = self
            .cached_ips
            .get(&primary_if_idx)
            .or_else(|| self.cached_ips.values().next())
            .cloned()
            .unwrap_or_else(|| "—".into());

        NetworkSnapshot {
            rx_bps,
            tx_bps,
            primary_iface: if primary.is_empty() { "Offline".into() } else { primary },
            wifi_dbm: self.cached_wifi_dbm,
            ipv4,
            vpn_iface: vpn,
        }
    }
}

fn is_virtual_noise_adapter(low: &str) -> bool {
    [
        "filter",
        "qos",
        "miniport",
        "vethernet",
        "hyper-v",
        "virtualbox",
        "vmware",
        "teredo",
        "isatap",
        "bluetooth",
        "npcap",
        "kernel debug",
        "wfp ",
        "pseudo",
    ]
    .iter()
    .any(|k| low.contains(k))
}

fn is_vpn_adapter(low: &str) -> bool {
    [
        "wireguard",
        "wintun",
        "amnezia",
        "openvpn",
        "nordlynx",
        "mullvad",
        "cloudflare",
        "tailscale",
        "zerotier",
        "tap-",
        "vpn",
        "cisco",
        "fortinet",
    ]
    .iter()
    .any(|k| low.contains(k))
}

// ── Power & Battery (`SystemBatteryState` + `GetSystemPowerStatus`) ──────────

pub(crate) fn collect_power() -> PowerSnapshot {
    let mut bs: SYSTEM_BATTERY_STATE = unsafe { zeroed() };
    let bs_ok = unsafe {
        CallNtPowerInformation(
            SystemBatteryState,
            null(),
            0,
            &mut bs as *mut _ as *mut c_void,
            size_of::<SYSTEM_BATTERY_STATE>() as u32,
        ) == 0
    };

    if bs_ok && bs.BatteryPresent != 0 {
        let status = if bs.Charging != 0 {
            "Charging"
        } else if bs.Discharging != 0 {
            "Discharging"
        } else if bs.AcOnLine != 0 {
            "Full"
        } else {
            "Idle"
        }
        .to_string();

        let cap_pct = if bs.MaxCapacity > 0 {
            Some(((bs.RemainingCapacity as f64 / bs.MaxCapacity as f64) * 100.0).clamp(0.0, 100.0) as f32)
        } else {
            None
        };
        let energy_full_wh = (bs.MaxCapacity > 0).then(|| bs.MaxCapacity as f32 / 1000.0);
        let energy_now_wh = (bs.MaxCapacity > 0).then(|| bs.RemainingCapacity as f32 / 1000.0);
        let rate_mw = bs.Rate as i32;
        let power_w = (rate_mw != 0 && rate_mw != i32::MIN)
            .then(|| (rate_mw.unsigned_abs() as f32 / 1000.0).clamp(0.1, 300.0));
        let time_rem_sec =
            (bs.EstimatedTime > 0 && bs.EstimatedTime < u32::MAX - 10).then_some(bs.EstimatedTime as u64);

        return PowerSnapshot {
            has_battery: true,
            status,
            capacity_pct: cap_pct,
            power_w,
            health_pct: None,
            energy_now_wh,
            energy_full_wh,
            time_rem_sec,
        };
    }

    let mut sps: SYSTEM_POWER_STATUS = unsafe { zeroed() };
    if unsafe { GetSystemPowerStatus(&mut sps) } == 0 {
        return PowerSnapshot {
            has_battery: false,
            status: "AC".into(),
            ..Default::default()
        };
    }
    let no_battery = (sps.BatteryFlag & 128) != 0 || sps.BatteryLifePercent == 255;
    if no_battery {
        return PowerSnapshot {
            has_battery: false,
            status: "AC".into(),
            ..Default::default()
        };
    }
    let status = if (sps.BatteryFlag & 8) != 0 {
        "Charging"
    } else if sps.ACLineStatus == 1 {
        "Full"
    } else {
        "Discharging"
    }
    .to_string();
    let time_rem_sec = (sps.BatteryLifeTime != u32::MAX && sps.BatteryLifeTime > 0)
        .then_some(sps.BatteryLifeTime as u64);

    PowerSnapshot {
        has_battery: true,
        status,
        capacity_pct: Some(sps.BatteryLifePercent as f32),
        power_w: None,
        health_pct: None,
        energy_now_wh: None,
        energy_full_wh: None,
        time_rem_sec,
    }
}

fn collect_windows_volumes() -> Vec<VolumeEntry> {
    let mut buf = [0u16; 260];
    let len = unsafe { GetLogicalDriveStringsW(buf.len() as u32, buf.as_mut_ptr()) } as usize;
    if len == 0 || len > buf.len() {
        return Vec::new();
    }

    let mut out = Vec::new();
    for chunk in buf[..len].split(|&c| c == 0) {
        if chunk.is_empty() {
            continue;
        }
        let mut root_w = chunk.to_vec();
        root_w.push(0);
        let dtype = unsafe { GetDriveTypeW(root_w.as_ptr()) };
        if dtype != DRIVE_FIXED && dtype != DRIVE_REMOVABLE {
            continue;
        }
        let mut free_avail = 0u64;
        let mut total = 0u64;
        let mut total_free = 0u64;
        if unsafe {
            GetDiskFreeSpaceExW(
                root_w.as_ptr(),
                &mut free_avail,
                &mut total,
                &mut total_free,
            )
        } == 0
            || total == 0
        {
            continue;
        }
        let mut vol_buf = [0u16; 64];
        let mut fs_buf = [0u16; 64];
        let (label, fstype) = if unsafe {
            GetVolumeInformationW(
                root_w.as_ptr(),
                vol_buf.as_mut_ptr(),
                vol_buf.len() as u32,
                null_mut(),
                null_mut(),
                null_mut(),
                fs_buf.as_mut_ptr(),
                fs_buf.len() as u32,
            )
        } != 0
        {
            (wide_to_string(&vol_buf), wide_to_string(&fs_buf))
        } else {
            (String::new(), "NTFS".into())
        };
        let used = total.saturating_sub(total_free);
        let pct = (used as f64 / total as f64 * 100.0) as f32;
        let root_str = String::from_utf16_lossy(chunk);
        let drive_key = root_str.trim_end_matches('\\').to_uppercase();
        let mount = if label.is_empty() {
            root_str
        } else {
            format!("{} ({})", root_str, label)
        };
        let (phys_disk_num, model, media_type) = query_volume_storage_meta(&drive_key);
        out.push(VolumeEntry {
            drive_key,
            part: PartitionInfo {
                mount,
                fstype,
                total,
                used,
                pct,
            },
            phys_disk_num,
            model,
            dtype: media_type,
        });
    }
    out.sort_by(|a, b| a.drive_key.cmp(&b.drive_key));
    out
}

fn read_self_rss_mib() -> f32 {
    let mut pmc: PROCESS_MEMORY_COUNTERS = unsafe { zeroed() };
    pmc.cb = size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
    if unsafe { GetProcessMemoryInfo(GetCurrentProcess(), &mut pmc, pmc.cb) } != 0 {
        pmc.WorkingSetSize as f32 / (1024.0 * 1024.0)
    } else {
        0.0
    }
}

fn read_ipv4_by_if_index() -> HashMap<u32, String> {
    let mut out = HashMap::new();
    let mut size = 0u32;
    unsafe {
        let _ = GetIpAddrTable(null_mut(), &mut size, 0);
    }
    if size == 0 {
        return out;
    }
    let mut buf = vec![0u8; size as usize];
    let table_ptr = buf.as_mut_ptr() as *mut MIB_IPADDRTABLE;
    if unsafe { GetIpAddrTable(table_ptr, &mut size, 0) } != 0 {
        return out;
    }
    let count = unsafe { (*table_ptr).dwNumEntries as usize };
    let rows = unsafe { std::slice::from_raw_parts((*table_ptr).table.as_ptr(), count) };
    for row in rows {
        let octets = row.dwAddr.to_ne_bytes();
        if octets[0] == 0 || octets[0] == 127 || (octets[0] == 169 && octets[1] == 254) {
            continue;
        }
        out.entry(row.dwIndex)
            .or_insert_with(|| format!("{}.{}.{}.{}", octets[0], octets[1], octets[2], octets[3]));
    }
    out
}

fn discover_cpu_topology(logical_threads: usize) -> (usize, String) {
    let mut cores = 0usize;
    let mut len = 0u32;
    unsafe {
        let _ = GetLogicalProcessorInformationEx(RelationProcessorCore, null_mut(), &mut len);
    }
    if len > 0 {
        let mut buf = vec![0u8; len as usize];
        if unsafe {
            GetLogicalProcessorInformationEx(
                RelationProcessorCore,
                buf.as_mut_ptr() as *mut _,
                &mut len,
            )
        } != 0
        {
            let mut off = 0usize;
            while off + size_of::<SYSTEM_LOGICAL_PROCESSOR_INFORMATION_EX>() <= len as usize {
                let info = unsafe {
                    &*(buf.as_ptr().add(off) as *const SYSTEM_LOGICAL_PROCESSOR_INFORMATION_EX)
                };
                if info.Size == 0 {
                    break;
                }
                cores += 1;
                off += info.Size as usize;
            }
        }
    }

    let (mut l1d, mut l2, mut l3) = (0u64, 0u64, 0u64);
    let mut clen = 0u32;
    unsafe {
        let _ = GetLogicalProcessorInformationEx(RelationCache, null_mut(), &mut clen);
    }
    if clen > 0 {
        let mut buf = vec![0u8; clen as usize];
        if unsafe {
            GetLogicalProcessorInformationEx(
                RelationCache,
                buf.as_mut_ptr() as *mut _,
                &mut clen,
            )
        } != 0
        {
            let mut off = 0usize;
            while off + 8 <= clen as usize {
                let info = unsafe {
                    &*(buf.as_ptr().add(off) as *const SYSTEM_LOGICAL_PROCESSOR_INFORMATION_EX)
                };
                if info.Size == 0 {
                    break;
                }
                let cache = unsafe { info.Anonymous.Cache };
                let kib = (cache.CacheSize as u64) / 1024;
                match cache.Level {
                    1 if cache.Type == 2 || cache.Type == 0 => l1d += kib,
                    2 => l2 += kib,
                    3 => l3 += kib,
                    _ => {}
                }
                off += info.Size as usize;
            }
        }
    }

    let fmt_c = |name: &str, kib: u64| {
        if kib >= 1024 {
            format!("{} {} MiB", name, kib / 1024)
        } else if kib > 0 {
            format!("{} {} KiB", name, kib)
        } else {
            format!("{} N/A", name)
        }
    };
    let phys = if cores > 0 {
        cores
    } else {
        (logical_threads / 2).max(1)
    };
    (
        phys,
        format!("{} • {} • {}", fmt_c("L1d", l1d), fmt_c("L2", l2), fmt_c("L3", l3)),
    )
}

fn discover_primary_gpu() -> GpuStatic {
    let base = r"SYSTEM\CurrentControlSet\Control\Class\{4d36e968-e325-11ce-bfc1-08002be10318}";
    let mut fallback: Option<GpuStatic> = None;

    for idx in 0..8 {
        let sub = format!(r"{}\{:04}", base, idx);
        let Some(model) = reg_read_string(HKEY_LOCAL_MACHINE, &sub, "DriverDesc") else {
            continue;
        };
        if model.is_empty() || model.to_lowercase().contains("basic display") {
            continue;
        }
        let provider = reg_read_string(HKEY_LOCAL_MACHINE, &sub, "ProviderName").unwrap_or_default();
        let driver = reg_read_string(HKEY_LOCAL_MACHINE, &sub, "DriverVersion")
            .unwrap_or_else(|| "WDDM".into());
        let vram_total = reg_read_u64(HKEY_LOCAL_MACHINE, &sub, "HardwareInformation.qwMemorySize")
            .or_else(|| reg_read_u64(HKEY_LOCAL_MACHINE, &sub, "HardwareInformation.MemorySize"));
        let low = format!("{} {}", model, provider).to_lowercase();
        let vendor = if low.contains("nvidia") {
            "NVIDIA"
        } else if low.contains("amd") || low.contains("radeon") || low.contains("advanced micro") {
            "AMD"
        } else if low.contains("intel") {
            "Intel"
        } else {
            "GPU"
        };
        let cand = GpuStatic {
            present: true,
            vendor: vendor.into(),
            model,
            driver,
            vram_total,
        };
        if vendor == "NVIDIA" {
            return cand;
        }
        if fallback.is_none()
            || (vendor == "AMD" && fallback.as_ref().is_some_and(|g| g.vendor != "AMD"))
        {
            fallback = Some(cand);
        }
    }

    fallback.unwrap_or(GpuStatic {
        present: false,
        vendor: String::new(),
        model: "No GPU".into(),
        driver: "WDDM".into(),
        vram_total: None,
    })
}

fn detect_windows_version() -> (String, String) {
    let key = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion";
    let mut name = reg_read_string(HKEY_LOCAL_MACHINE, key, "ProductName")
        .unwrap_or_else(|| "Windows".into());
    let disp = reg_read_string(HKEY_LOCAL_MACHINE, key, "DisplayVersion").unwrap_or_default();
    let build_str =
        reg_read_string(HKEY_LOCAL_MACHINE, key, "CurrentBuildNumber").unwrap_or_default();
    let ubr = reg_read_u64(HKEY_LOCAL_MACHINE, key, "UBR");
    let build_num: u32 = build_str.parse().unwrap_or(0);
    if build_num >= 22000 && name.contains("Windows 10") {
        name = name.replace("Windows 10", "Windows 11");
    }
    let distro = if disp.is_empty() {
        name
    } else {
        format!("{} {}", name, disp)
    };
    let kernel = match (build_str.is_empty(), ubr) {
        (true, _) => "NT 10.0".into(),
        (false, Some(u)) => format!("Build {}.{}", build_str, u),
        (false, None) => format!("Build {}", build_str),
    };
    (distro, kernel)
}

// ── Shared Win32 Registry & String Helpers ───────────────────────────────────

pub(crate) fn reg_read_string(root: HKEY, subkey: &str, value_name: &str) -> Option<String> {
    let sub_w = to_wide(subkey);
    let val_w = to_wide(value_name);
    let mut hkey: HKEY = null_mut();
    if unsafe { RegOpenKeyExW(root, sub_w.as_ptr(), 0, KEY_READ, &mut hkey) } != ERROR_SUCCESS {
        return None;
    }
    let mut reg_type = 0u32;
    let mut bytes = 0u32;
    let ok = unsafe {
        RegQueryValueExW(
            hkey,
            val_w.as_ptr(),
            null_mut(),
            &mut reg_type,
            null_mut(),
            &mut bytes,
        )
    } == ERROR_SUCCESS;
    if !ok || bytes == 0 || (reg_type != REG_SZ && reg_type != 2) {
        unsafe {
            RegCloseKey(hkey);
        }
        return None;
    }
    let mut buf = vec![0u16; (bytes as usize / 2) + 1];
    let ok2 = unsafe {
        RegQueryValueExW(
            hkey,
            val_w.as_ptr(),
            null_mut(),
            &mut reg_type,
            buf.as_mut_ptr() as *mut u8,
            &mut bytes,
        )
    } == ERROR_SUCCESS;
    unsafe {
        RegCloseKey(hkey);
    }
    ok2.then(|| wide_to_string(&buf))
}

pub(crate) fn reg_read_u64(root: HKEY, subkey: &str, value_name: &str) -> Option<u64> {
    let sub_w = to_wide(subkey);
    let val_w = to_wide(value_name);
    let mut hkey: HKEY = null_mut();
    if unsafe { RegOpenKeyExW(root, sub_w.as_ptr(), 0, KEY_READ, &mut hkey) } != ERROR_SUCCESS {
        return None;
    }
    let mut reg_type = 0u32;
    let mut buf = [0u8; 8];
    let mut bytes = buf.len() as u32;
    let ok = unsafe {
        RegQueryValueExW(
            hkey,
            val_w.as_ptr(),
            null_mut(),
            &mut reg_type,
            buf.as_mut_ptr(),
            &mut bytes,
        )
    } == ERROR_SUCCESS;
    unsafe {
        RegCloseKey(hkey);
    }
    if !ok {
        return None;
    }
    match reg_type {
        REG_DWORD if bytes >= 4 => Some(u32::from_le_bytes([buf[0], buf[1], buf[2], buf[3]]) as u64),
        REG_QWORD if bytes >= 8 => Some(u64::from_le_bytes(buf)),
        REG_BINARY if bytes >= 8 => Some(u64::from_le_bytes(buf)),
        REG_BINARY if bytes >= 4 => Some(u32::from_le_bytes([buf[0], buf[1], buf[2], buf[3]]) as u64),
        _ => None,
    }
}

/// Enumerate all `REG_SZ`/`REG_EXPAND_SZ` values under a key (pure UTF-16 -> UTF-8, zero subprocesses).
pub(crate) fn reg_enum_string_values(root: HKEY, subkey: &str) -> Vec<(String, String)> {
    let sub_w = to_wide(subkey);
    let mut hkey: HKEY = null_mut();
    if unsafe { RegOpenKeyExW(root, sub_w.as_ptr(), 0, KEY_READ, &mut hkey) } != ERROR_SUCCESS {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut idx = 0u32;
    let mut name_buf = [0u16; 256];
    let mut data_buf = vec![0u8; 2048];
    loop {
        let mut name_len = name_buf.len() as u32;
        let mut data_len = data_buf.len() as u32;
        let mut reg_type = 0u32;
        let rc = unsafe {
            RegEnumValueW(
                hkey,
                idx,
                name_buf.as_mut_ptr(),
                &mut name_len,
                null(),
                &mut reg_type,
                data_buf.as_mut_ptr(),
                &mut data_len,
            )
        };
        if rc == ERROR_NO_MORE_ITEMS {
            break;
        }
        idx += 1;
        if rc == ERROR_SUCCESS && (reg_type == REG_SZ || reg_type == 2) && data_len >= 2 {
            let name = String::from_utf16_lossy(&name_buf[..name_len as usize]);
            let u16_cnt = (data_len as usize) / 2;
            let mut wval = Vec::with_capacity(u16_cnt);
            for chunk in data_buf[..u16_cnt * 2].chunks_exact(2) {
                wval.push(u16::from_le_bytes([chunk[0], chunk[1]]));
            }
            let val = wide_to_string(&wval);
            if !name.is_empty() {
                out.push((name, val));
            }
        }
    }
    unsafe {
        RegCloseKey(hkey);
    }
    out
}

/// Enumerate immediate child subkey names under a Registry key.
pub(crate) fn reg_enum_subkeys(root: HKEY, subkey: &str) -> Vec<String> {
    let sub_w = to_wide(subkey);
    let mut hkey: HKEY = null_mut();
    if unsafe { RegOpenKeyExW(root, sub_w.as_ptr(), 0, KEY_READ, &mut hkey) } != ERROR_SUCCESS {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut idx = 0u32;
    let mut name_buf = [0u16; 256];
    loop {
        let mut name_len = name_buf.len() as u32;
        let rc = unsafe {
            RegEnumKeyExW(
                hkey,
                idx,
                name_buf.as_mut_ptr(),
                &mut name_len,
                null(),
                null_mut(),
                null_mut(),
                null_mut(),
            )
        };
        if rc == ERROR_NO_MORE_ITEMS {
            break;
        }
        idx += 1;
        if rc == ERROR_SUCCESS && name_len > 0 {
            out.push(String::from_utf16_lossy(&name_buf[..name_len as usize]));
        }
    }
    unsafe {
        RegCloseKey(hkey);
    }
    out
}

pub(crate) fn to_wide(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(std::iter::once(0)).collect()
}

pub(crate) fn wide_to_string(slice: &[u16]) -> String {
    let end = slice.iter().position(|&c| c == 0).unwrap_or(slice.len());
    String::from_utf16_lossy(&slice[..end])
}

unsafe fn wide_ptr_to_string(ptr: *const u16) -> String {
    if ptr.is_null() {
        return String::new();
    }
    let mut len = 0usize;
    while len < 512 && *ptr.add(len) != 0 {
        len += 1;
    }
    String::from_utf16_lossy(std::slice::from_raw_parts(ptr, len))
}

#[inline]
pub(crate) fn filetime_u64(ft: FILETIME) -> u64 {
    ((ft.dwHighDateTime as u64) << 32) | (ft.dwLowDateTime as u64)
}
