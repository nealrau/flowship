//! Reads this PC for the device setup (ideas 10 and 11; W37; not verified on hardware): the memory,
//! the processor and its cores, the graphics adapters with each card's own memory, the power source
//! and the free space where the models are kept. `crate::commands::machine` and `crate::device` call
//! these behind the same functions the Mac uses, so the rules see one `Specs` on both systems.
//!
//! Every answer comes from a Win32 call that returns at once (no PowerShell, no WMI service), so the
//! setup never waits for a cold PowerShell start, and a call that fails gives "not known", never a guess
//! dressed as a reading. The pure parts (names, rounding, the adapter list) are in `specs`.

use ::windows::Win32::Foundation::ERROR_SUCCESS;
use ::windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE, IDXGIFactory1};
use ::windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
use ::windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use ::windows::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_DWORD, RegGetValueW};
use ::windows::Win32::System::SystemInformation::{GetPhysicallyInstalledSystemMemory, GlobalMemoryStatusEx, MEMORYSTATUSEX};
use ::windows::core::PCWSTR;
use flowship_core::device as rules;

use super::specs::{self, Adapter};
use super::util::{reg_string, wide};

const PROCESSOR_KEY: &str = r"HARDWARE\DESCRIPTION\System\CentralProcessor\0";
const VERSION_KEY: &str = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion";

/// The system's version, the processor, the memory and the logical cores (`cores` is read by the caller,
/// the same way on both systems).
pub(crate) fn machine(cores: u32) -> crate::commands::Machine {
    let chip = reg_string(HKEY_LOCAL_MACHINE, PROCESSOR_KEY, "ProcessorNameString")
        .and_then(|raw| specs::chip_name(&raw))
        // The processor's family and model, when the name is missing (a few virtual machines).
        .or_else(|| std::env::var("PROCESSOR_IDENTIFIER").ok().and_then(|raw| specs::chip_name(&raw)))
        .unwrap_or_default();
    let mut os_version = specs::os_version(
        reg_dword(VERSION_KEY, "CurrentMajorVersionNumber"),
        reg_dword(VERSION_KEY, "CurrentMinorVersionNumber"),
        reg_string(HKEY_LOCAL_MACHINE, VERSION_KEY, "CurrentBuildNumber").as_deref(),
        reg_dword(VERSION_KEY, "UBR"),
    );
    if os_version.is_empty() {
        os_version = crate::commands::run("cmd", &["/C", "ver"]).map(|v| crate::commands::windows_version(&v)).unwrap_or_default();
    }
    crate::commands::Machine { os_version, chip, memory_gb: memory_gb(), cores }
}

/// The memory installed, else what Windows can use; 0 when neither answers.
fn memory_gb() -> u32 {
    let mut kb = 0u64;
    // SAFETY: a valid pointer to a u64 for the call.
    let installed = unsafe { GetPhysicallyInstalledSystemMemory(&mut kb) }.ok().map(|()| kb);
    let mut status = MEMORYSTATUSEX { dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    // SAFETY: `status` is a MEMORYSTATUSEX with its length set, as the call requires.
    let usable = unsafe { GlobalMemoryStatusEx(&mut status) }.ok().map(|()| status.ullTotalPhys);
    specs::memory_gb(installed, usable)
}

/// The graphics adapters as "Name|bytes" lines for `device::parse_adapters`, from DXGI (each card's own
/// memory as a 64-bit figure). None when DXGI could not be asked; the caller then assumes integrated graphics.
pub(crate) fn adapters() -> Option<String> {
    // SAFETY: plain COM factory creation; DXGI needs no COM apartment for this.
    let factory: IDXGIFactory1 = unsafe { CreateDXGIFactory1() }.ok()?;
    let mut list = Vec::new();
    // DXGI lists a handful of adapters; the bound only guards against a driver that never says "no more".
    for index in 0..16u32 {
        // SAFETY: `factory` is a live IDXGIFactory1; an index past the last adapter returns an error.
        let Ok(adapter) = (unsafe { factory.EnumAdapters1(index) }) else { break };
        // SAFETY: `adapter` is a live IDXGIAdapter1.
        let Ok(desc) = (unsafe { adapter.GetDesc1() }) else { continue };
        list.push(Adapter {
            name: specs::utf16_name(&desc.Description),
            vendor: desc.VendorId,
            dedicated_bytes: desc.DedicatedVideoMemory as u64,
            software: desc.Flags & (DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32) != 0,
        });
    }
    Some(specs::adapter_lines(&list))
}

/// Plugged in or on battery, from the system's power status.
pub(crate) fn power() -> rules::Power {
    let mut status = SYSTEM_POWER_STATUS::default();
    // SAFETY: a valid pointer to the struct the call fills.
    if unsafe { GetSystemPowerStatus(&mut status) }.is_err() {
        return rules::Power::Unknown;
    }
    match specs::on_battery(status.ACLineStatus) {
        Some(true) => rules::Power::Battery,
        Some(false) => rules::Power::Plugged,
        None => rules::Power::Unknown,
    }
}

/// Free space, in GB, on the disk that holds FlowShip's data and models (%LOCALAPPDATA%, W23). 0 when not read.
pub(crate) fn free_disk_gb() -> u32 {
    let folder = std::env::var("LOCALAPPDATA").ok().filter(|p| !p.is_empty()).unwrap_or_else(|| r"C:\".into());
    let path = wide(&folder);
    let mut free = 0u64;
    // SAFETY: a NUL-terminated path that outlives the call, and a valid pointer for the one figure asked.
    match unsafe { GetDiskFreeSpaceExW(PCWSTR(path.as_ptr()), Some(&mut free), None, None) } {
        Ok(()) => specs::free_gb(free),
        Err(_) => 0,
    }
}

/// A `REG_DWORD` under HKEY_LOCAL_MACHINE.
pub(crate) fn reg_dword(subkey: &str, value: &str) -> Option<u32> {
    let (subkey, value) = (wide(subkey), wide(value));
    let mut data = 0u32;
    let mut size = std::mem::size_of::<u32>() as u32;
    // SAFETY: NUL-terminated strings that outlive the call; `data` holds the `size` bytes the call may write.
    let status = unsafe { RegGetValueW(HKEY_LOCAL_MACHINE, PCWSTR(subkey.as_ptr()), PCWSTR(value.as_ptr()), RRF_RT_REG_DWORD, None, Some((&mut data as *mut u32).cast()), Some(&mut size)) };
    (status == ERROR_SUCCESS).then_some(data)
}
