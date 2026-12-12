//! Optional Windows GeForce driver fallback. Function IDs and layouts are from
//! NVIDIA's public nvapi_interface.h and nvapi.h. No driver settings are written.
use super::models::GpuSnapshot;
use libloading::os::windows::{Library, LOAD_LIBRARY_SEARCH_SYSTEM32};
use std::ffi::c_void;
use std::ptr::null_mut;

type Device = *mut c_void;
type Query = unsafe extern "C" fn(u32) -> *mut c_void;
type Init = unsafe extern "C" fn() -> i32;
type Enumerate = unsafe extern "C" fn(*mut Device, *mut u32) -> i32;
type Name = unsafe extern "C" fn(Device, *mut u8) -> i32;
type ReadU32 = unsafe extern "C" fn(Device, *mut u32) -> i32;
type Thermal = unsafe extern "C" fn(Device, u32, *mut ThermalSettings) -> i32;
type Clocks = unsafe extern "C" fn(Device, *mut Domains<32>) -> i32;
type Usage = unsafe extern "C" fn(Device, *mut Domains<8>) -> i32;

#[repr(C)]
#[derive(Default, Clone, Copy)]
struct Sensor {
    controller: i32,
    min: i32,
    max: i32,
    current: i32,
    target: i32,
}

#[repr(C)]
#[derive(Default)]
struct ThermalSettings {
    version: u32,
    count: u32,
    sensors: [Sensor; 3],
}

#[repr(C)]
struct Domains<const N: usize> {
    version: u32,
    flags: u32,
    values: [[u32; 2]; N],
}

impl<const N: usize> Domains<N> {
    fn new(revision: u32) -> Self {
        Self {
            version: version::<Self>(revision),
            flags: 0,
            values: [[0; 2]; N],
        }
    }

    fn value(&self, index: usize) -> Option<u32> {
        let [flags, value] = self.values[index];
        (flags & 1 != 0).then_some(value)
    }
}

fn version<T>(revision: u32) -> u32 {
    (revision << 16) | std::mem::size_of::<T>() as u32
}

struct Session {
    _lib: Library,
    unload: Init,
}

impl Drop for Session {
    fn drop(&mut self) {
        unsafe {
            (self.unload)();
        }
    }
}

pub(super) struct NvApi {
    _session: Session,
    device: Device,
    thermal: Option<Thermal>,
    clocks: Option<Clocks>,
    usage: Option<Usage>,
    fan: Option<ReadU32>,
}

// Each ID below is paired with its C calling convention and parameter layout.
unsafe fn entry<T: Copy>(query: Query, id: u32) -> Option<T> {
    let ptr = query(id);
    (!ptr.is_null()).then(|| std::mem::transmute_copy(&ptr))
}

impl NvApi {
    pub fn open(model: &str, pci: Option<(u32, u32, u32)>) -> Option<Self> {
        let dll = if cfg!(target_pointer_width = "64") {
            "nvapi64.dll"
        } else {
            "nvapi.dll"
        };
        let lib = unsafe { Library::load_with_flags(dll, LOAD_LIBRARY_SEARCH_SYSTEM32).ok()? };
        let query = unsafe { *lib.get::<Query>(b"nvapi_QueryInterface\0").ok()? };
        let init: Init = unsafe { entry(query, 0x0150e828)? };
        let unload = unsafe { entry(query, 0xd22bdd7e)? };
        let enumerate: Enumerate = unsafe { entry(query, 0xe5ac921f)? };
        let get_name: Name = unsafe { entry(query, 0xceee8e9f)? };
        let get_bus: Option<ReadU32> = unsafe { entry(query, 0x1be0b8e5) };
        if unsafe { init() } != 0 {
            return None;
        }
        let session = Session { _lib: lib, unload };
        let mut handles = [null_mut(); 64];
        let mut count = 0;
        if unsafe { enumerate(handles.as_mut_ptr(), &mut count) } != 0 {
            return None;
        }
        let mut selected = None;
        for handle in handles
            .into_iter()
            .take(count as usize)
            .filter(|p| !p.is_null())
        {
            let mut name = [0u8; 64];
            let mut bus = 0;
            let bus_match = match (pci, get_bus) {
                (Some((_, expected, _)), Some(f)) if unsafe { f(handle, &mut bus) } == 0 => {
                    Some(bus == expected)
                }
                _ => None,
            };
            if bus_match == Some(false) {
                continue;
            }
            if bus_match.is_none() {
                if unsafe { get_name(handle, name.as_mut_ptr()) } != 0 {
                    continue;
                }
                let name = String::from_utf8_lossy(&name);
                let name = name.trim_end_matches('\0').trim();
                if !name
                    .trim_start_matches("NVIDIA ")
                    .eq_ignore_ascii_case(model.trim_start_matches("NVIDIA "))
                {
                    continue;
                }
            }
            if selected.replace(handle).is_some() {
                return None;
            }
        }
        Some(Self {
            _session: session,
            device: selected?,
            thermal: unsafe { entry(query, 0xe3640a56) },
            clocks: unsafe { entry(query, 0xdcb616c3) },
            usage: unsafe { entry(query, 0x60ded2ed) },
            fan: unsafe { entry(query, 0x5f608315) },
        })
    }

    pub fn fill_missing(&self, gpu: &mut GpuSnapshot) {
        if let Some(read) = self.thermal.filter(|_| gpu.temp_c.is_none()) {
            let mut data = ThermalSettings {
                version: version::<ThermalSettings>(2),
                ..Default::default()
            };
            // 15 requests all sensors. Target 1 is the GPU core, not the board or memory.
            if unsafe { read(self.device, 15, &mut data) } == 0 {
                gpu.temp_c = data
                    .sensors
                    .iter()
                    .take(data.count as usize)
                    .find(|s| s.target == 1 && (1..=130).contains(&s.current))
                    .map(|s| s.current as f32);
                gpu.temp_source = gpu.temp_c.map(|_| "NVAPI");
            }
        }
        if let Some(read) = self
            .clocks
            .filter(|_| gpu.core_mhz.is_none() || gpu.mem_mhz.is_none())
        {
            let mut data = Domains::new(3);
            if unsafe { read(self.device, &mut data) } == 0 {
                let mhz = |khz: u32| super::models::clock_mhz(u64::from(khz) * 1000);
                gpu.core_mhz = gpu.core_mhz.or_else(|| data.value(0).and_then(mhz));
                gpu.mem_mhz = gpu.mem_mhz.or_else(|| data.value(4).and_then(mhz));
            }
        }
        if let Some(read) = self.usage.filter(|_| gpu.load_pct.is_none()) {
            let mut data = Domains::new(1);
            if unsafe { read(self.device, &mut data) } == 0 {
                gpu.load_pct = data.value(0).filter(|p| *p <= 100).map(|p| p as f32);
            }
        }
        if let Some(read) = self
            .fan
            .filter(|_| gpu.fan_pct.is_none() && gpu.fan_rpm.is_none())
        {
            let mut rpm = 0;
            if unsafe { read(self.device, &mut rpm) } == 0 && rpm <= 50_000 {
                gpu.fan_rpm = Some(rpm.into())
            }
        }
    }
}
