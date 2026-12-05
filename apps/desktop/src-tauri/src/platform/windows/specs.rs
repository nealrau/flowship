//! The pure parts of reading this PC for the device setup (ideas 10 and 11; W37).
//! `hardware` asks Windows; this module turns its answers into what
//! `crate::device` and `crate::commands::machine` expect. Standard library
//! only, so its tests also run on the Mac in check 9.1.

/// One graphics adapter as DXGI lists it (`DXGI_ADAPTER_DESC1`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Adapter {
    pub name: String,
    pub vendor: u32,
    /// Memory on the card itself (`DedicatedVideoMemory`, 64-bit, unlike WMI's `AdapterRAM` that stops at 4 GB).
    pub dedicated_bytes: u64,
    /// `DXGI_ADAPTER_FLAG_SOFTWARE`: the basic render driver, which draws on the processor.
    pub software: bool,
}

/// Microsoft's PCI vendor id: the basic render driver and remote display adapters, never a GPU for models.
const MICROSOFT: u32 = 0x1414;

/// The adapters as "Name|bytes" lines, the shape `device::parse_adapters` reads (it chooses the best
/// graphics by name and keeps the memory of the biggest discrete card). Software and Microsoft
/// adapters are left out, and a name with a line break or a bar cannot split a line.
pub(crate) fn adapter_lines(adapters: &[Adapter]) -> String {
    let mut text = String::new();
    for a in adapters {
        if a.software || a.vendor == MICROSOFT {
            continue;
        }
        let name: String = a.name.chars().map(|c| if c == '|' || c.is_control() { ' ' } else { c }).collect();
        let name = name.trim();
        if name.is_empty() {
            continue;
        }
        text.push_str(name);
        text.push('|');
        text.push_str(&a.dedicated_bytes.to_string());
        text.push('\n');
    }
    text
}

/// UTF-16 text up to the first NUL (DXGI's fixed 128-unit description).
pub(crate) fn utf16_name(units: &[u16]) -> String {
    let end = units.iter().position(|&u| u == 0).unwrap_or(units.len());
    String::from_utf16_lossy(&units[..end])
}

/// The memory in whole GB, as the user knows it from the box: the memory installed (from the firmware,
/// in KB) when Windows reports it, else what Windows can use, rounded. Zero when neither was read.
pub(crate) fn memory_gb(installed_kb: Option<u64>, usable_bytes: Option<u64>) -> u32 {
    let bytes = match (installed_kb, usable_bytes) {
        (Some(kb), _) if kb > 0 => kb.saturating_mul(1024),
        (_, Some(b)) => b,
        _ => 0,
    };
    ((bytes as f64) / 1_073_741_824.0).round() as u32
}

/// The processor's name as the registry holds it ("Intel(R) Core(TM) i5-1235U   "), with the runs of
/// spaces some firmware pads it with collapsed. None when it is empty.
pub(crate) fn chip_name(raw: &str) -> Option<String> {
    let name = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    (!name.is_empty()).then_some(name)
}

/// Where the power comes from, from `SYSTEM_POWER_STATUS.ACLineStatus`: Some(true) on battery,
/// Some(false) plugged in (a desktop without a battery reports plugged in), None when Windows does not know (255).
pub(crate) fn on_battery(ac_line_status: u8) -> Option<bool> {
    match ac_line_status {
        0 => Some(true),
        1 => Some(false),
        _ => None,
    }
}

/// "10.0.22631.4317" from the registry's `CurrentMajorVersionNumber`, `CurrentMinorVersionNumber`,
/// `CurrentBuildNumber` and `UBR`, the same text `cmd /C ver` shows. Empty when the build is missing.
pub(crate) fn os_version(major: Option<u32>, minor: Option<u32>, build: Option<&str>, ubr: Option<u32>) -> String {
    let Some(build) = build.map(str::trim).filter(|b| !b.is_empty() && b.chars().all(|c| c.is_ascii_digit())) else { return String::new() };
    let mut text = format!("{}.{}.{build}", major.unwrap_or(10), minor.unwrap_or(0));
    if let Some(ubr) = ubr {
        text.push_str(&format!(".{ubr}"));
    }
    text
}

/// Free bytes to whole GB, rounded down (what is really there to fill).
pub(crate) fn free_gb(bytes: u64) -> u32 {
    u32::try_from(bytes / 1_073_741_824).unwrap_or(u32::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn adapter(name: &str, vendor: u32, gb: u64, software: bool) -> Adapter {
        Adapter { name: name.into(), vendor, dedicated_bytes: gb * 1_073_741_824, software }
    }

    #[test]
    fn adapters_become_the_lines_the_device_parser_reads() {
        // A laptop with a chip in the processor and a card beside it, and the basic render driver DXGI always lists last.
        let list = [adapter("Intel(R) UHD Graphics", 0x8086, 0, false), adapter("NVIDIA GeForce RTX 4060 Laptop GPU", 0x10de, 8, false), adapter("Microsoft Basic Render Driver", MICROSOFT, 0, true)];
        assert_eq!(adapter_lines(&list), "Intel(R) UHD Graphics|0\nNVIDIA GeForce RTX 4060 Laptop GPU|8589934592\n");
        // A Microsoft adapter that does not say it is software (a remote session's display) is left out too.
        assert_eq!(adapter_lines(&[adapter("Microsoft Remote Display Adapter", MICROSOFT, 0, false)]), "");
        // A bar or a line break in a name cannot make a second line or a wrong figure.
        assert_eq!(adapter_lines(&[adapter("Odd|Name\nGPU", 0x1002, 2, false)]), "Odd Name GPU|2147483648\n");
        assert_eq!(adapter_lines(&[adapter("   ", 0x1002, 2, false)]), "");
        assert_eq!(adapter_lines(&[]), "");
    }

    #[test]
    fn dxgi_names_end_at_the_first_nul() {
        let mut units = [0u16; 128];
        for (i, u) in "AMD Radeon(TM) 780M".encode_utf16().enumerate() {
            units[i] = u;
        }
        assert_eq!(utf16_name(&units), "AMD Radeon(TM) 780M");
        assert_eq!(utf16_name(&[]), "");
        assert_eq!(utf16_name(&[0x41, 0x42]), "AB");
    }

    #[test]
    fn memory_is_what_is_installed_else_what_windows_can_use() {
        // 8 GB installed; Windows keeps some for the graphics built into the processor and reports 7.7 GB usable.
        assert_eq!(memory_gb(Some(8 * 1024 * 1024), Some(8_270_000_000)), 8);
        assert_eq!(memory_gb(None, Some(8_270_000_000)), 8);
        assert_eq!(memory_gb(Some(0), Some(16 * 1_073_741_824 - 300_000_000)), 16);
        assert_eq!(memory_gb(Some(32 * 1024 * 1024), None), 32);
        assert_eq!(memory_gb(None, None), 0, "unknown stays unknown, and the rules assume 16 GB for it");
    }

    #[test]
    fn processor_names_lose_their_padding() {
        assert_eq!(chip_name("Intel(R) Core(TM) i5-1235U   ").as_deref(), Some("Intel(R) Core(TM) i5-1235U"));
        assert_eq!(chip_name("        AMD Ryzen 7 7840U w/ Radeon  780M Graphics").as_deref(), Some("AMD Ryzen 7 7840U w/ Radeon 780M Graphics"));
        assert_eq!(chip_name(" \t "), None);
    }

    #[test]
    fn power_follows_the_ac_line() {
        assert_eq!(on_battery(0), Some(true));
        assert_eq!(on_battery(1), Some(false));
        assert_eq!(on_battery(255), None);
        assert_eq!(on_battery(7), None);
    }

    #[test]
    fn the_version_reads_like_ver() {
        assert_eq!(os_version(Some(10), Some(0), Some("22631"), Some(4317)), "10.0.22631.4317");
        assert_eq!(os_version(None, None, Some("19045"), None), "10.0.19045");
        assert_eq!(os_version(Some(10), Some(0), None, Some(1)), "");
        assert_eq!(os_version(Some(10), Some(0), Some("x1"), Some(1)), "");
    }

    #[test]
    fn free_space_rounds_down() {
        assert_eq!(free_gb(0), 0);
        assert_eq!(free_gb(1_073_741_823), 0);
        assert_eq!(free_gb(250 * 1_073_741_824 + 5), 250);
    }
}
