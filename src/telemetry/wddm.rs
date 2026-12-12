//! Native driver readings for Windows GPUs. Keep the handle and PDH LUID together.
use super::{models::GpuSnapshot, nvml::NvmlClient, windows::wide_to_string};
use std::mem::{size_of, zeroed};
use windows_sys::Wdk::Graphics::Direct3D::*;

pub(super) struct Adapter {
    handle: u32,
    pub luid: String,
}

impl Drop for Adapter {
    fn drop(&mut self) {
        unsafe {
            D3DKMTCloseAdapter(&D3DKMT_CLOSEADAPTER {
                hAdapter: self.handle,
            });
        }
    }
}

impl Adapter {
    // All the call sites below pass the matching WDK POD structure. PhysicalAdapterIndex
    // and NodeOrdinal are input fields, both zero for the first physical adapter/engine.
    unsafe fn query<T>(&self, kind: KMTQUERYADAPTERINFOTYPE) -> Option<T> {
        let mut data: T = zeroed();
        let mut info = D3DKMT_QUERYADAPTERINFO {
            hAdapter: self.handle,
            Type: kind,
            pPrivateDriverData: std::ptr::addr_of_mut!(data).cast(),
            PrivateDriverDataSize: size_of::<T>() as u32,
        };
        (D3DKMTQueryAdapterInfo(&mut info) == 0).then_some(data)
    }

    pub fn find(nvml: Option<&NvmlClient>, model: &str) -> Option<Self> {
        let mut entries: [D3DKMT_ADAPTERINFO; 32] = unsafe { zeroed() };
        let mut list = D3DKMT_ENUMADAPTERS2 {
            NumAdapters: entries.len() as u32,
            pAdapters: entries.as_mut_ptr(),
        };
        if unsafe { D3DKMTEnumAdapters2(&mut list) } != 0 {
            return None;
        }
        // Wrap every returned handle before selecting one, including adapters we skip.
        let mut matches = Vec::new();
        for entry in entries.iter().take(list.NumAdapters as usize) {
            let id = entry.AdapterLuid;
            let adapter = Self {
                handle: entry.hAdapter,
                luid: format!("luid_0x{:08x}_0x{:08x}_", id.HighPart, id.LowPart),
            };
            let address: Option<D3DKMT_ADAPTERADDRESS> =
                unsafe { adapter.query(KMTQAITYPE_ADAPTERADDRESS) };
            let name: Option<D3DKMT_ADAPTERREGISTRYINFO> = unsafe {
                adapter
                    .query(KMTQAITYPE_ADAPTERREGISTRYINFO)
                    .or_else(|| adapter.query(KMTQAITYPE_ADAPTERREGISTRYINFO_RENDER))
            };
            let same_name = name.is_some_and(|n| {
                wide_to_string(&n.AdapterString)
                    .trim()
                    .eq_ignore_ascii_case(nvml.map_or(model, NvmlClient::model))
            });
            let score = match (nvml.and_then(|client| client.pci), address) {
                (Some((_, bus, device)), Some(a)) => {
                    if a.BusNumber != bus || a.DeviceNumber != device || a.FunctionNumber != 0 {
                        continue;
                    }
                    let ids: Option<D3DKMT_QUERY_DEVICE_IDS> =
                        unsafe { adapter.query(KMTQAITYPE_PHYSICALADAPTERDEVICEIDS) };
                    if ids.is_some_and(|i| i.DeviceIds.VendorID != 0x10de) {
                        continue;
                    }
                    2
                }
                _ if same_name => 1,
                _ => continue,
            };
            matches.push((score, adapter));
        }
        matches.sort_by_key(|(score, _)| *score);
        let (score, adapter) = matches.pop()?;
        // A duplicated name without an unambiguous PCI match cannot identify a device.
        if matches.last().is_some_and(|(other, _)| *other == score) {
            return None;
        }
        Some(adapter)
    }

    pub fn fill_missing(&self, gpu: &mut GpuSnapshot) {
        if gpu.temp_c.is_none() || gpu.mem_mhz.is_none() || gpu.fan_rpm.is_none() {
            if let Some(data) =
                unsafe { self.query::<D3DKMT_ADAPTER_PERFDATA>(KMTQAITYPE_ADAPTERPERFDATA) }
            {
                gpu.apply_driver_metrics(data.Temperature, data.MemoryFrequency, data.FanRPM);
                // Power here is a fraction of the board's budget, not watts.
            }
        }
        if gpu.core_mhz.is_none() {
            if let Some(data) =
                unsafe { self.query::<D3DKMT_NODE_PERFDATA>(KMTQAITYPE_NODEPERFDATA) }
            {
                gpu.core_mhz = super::models::clock_mhz(data.Frequency);
            }
        }
    }
}
