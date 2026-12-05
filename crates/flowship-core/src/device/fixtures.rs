//! The devices the rules are checked against: check 10.1 here, the fit of every task in `flowship-llm`
//! (check 10.5), and the app's end-to-end tests. One list, so they all test the same computers.
//!
//! Each is a computer FlowShip supports: an Apple silicon Mac or a Windows PC with 8 GB of memory or
//! more (the site's minimum specs, D13), and the case where the memory could not be read. A device that
//! does not exist, or that FlowShip does not run on (a 6 GB Apple silicon Mac, an Intel Mac), is not here.

use super::{Graphics, Power, Specs, System};

/// An Apple silicon Mac.
pub fn mac(chip: &str, memory_gb: u32, cores: u32, power: Power) -> Specs {
    Specs { system: System::MacOs, chip: chip.into(), memory_gb, cores, graphics: Graphics::Apple, video_memory_gb: 0, power, free_disk_gb: 120 }
}

/// A Windows PC.
pub fn windows(memory_gb: u32, cores: u32, graphics: Graphics, video_memory_gb: u32) -> Specs {
    Specs { system: System::Windows, chip: "x64".into(), memory_gb, cores, graphics, video_memory_gb, power: Power::Plugged, free_disk_gb: 400 }
}

/// The supported devices: the six of check 10.1 first, then the edges (the 12 GB line of D80, memory that
/// could not be read, Windows with no graphics adapter at all, Windows with a 2 GB card).
pub fn devices() -> Vec<(&'static str, Specs)> {
    vec![
        ("MacBook Neo, A18 Pro, 8 GB", mac("Apple A18 Pro", 8, 6, Power::Battery)),
        ("MacBook Air M1, 8 GB", mac("Apple M1", 8, 8, Power::Battery)),
        ("MacBook Pro M3, 16 GB", mac("Apple M3", 16, 8, Power::Plugged)),
        ("MacBook Pro M6, 16 GB", mac("Apple M6", 16, 12, Power::Plugged)),
        ("Windows laptop, 8 GB, integrated graphics", windows(8, 4, Graphics::Integrated, 0)),
        ("Windows desktop, 32 GB, graphics card", windows(32, 16, Graphics::Dedicated, 12)),
        ("Mac, 12 GB (the D80 line)", mac("Apple M4", 12, 10, Power::Plugged)),
        ("Mac, memory not read", mac("Apple M6", 0, 12, Power::Plugged)),
        ("Windows, 16 GB, no graphics adapter at all", windows(16, 8, Graphics::None, 0)),
        ("Windows, 16 GB, 2 GB graphics card", windows(16, 8, Graphics::Dedicated, 2)),
    ]
}

/// A computer below the minimum FlowShip is built for (8 GB). Not a device to support: it is here to check
/// that the rules still give such a computer every function, and say honestly that it does not fit.
pub fn below_minimum() -> Specs {
    windows(4, 2, Graphics::None, 0)
}
