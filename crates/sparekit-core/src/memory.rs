//! The machine's memory right now, read from the kernel. Cheap enough to ask for every
//! time the page refreshes, and it changes nothing.

use serde::Serialize;

/// Where the memory is, split the way Activity Monitor splits it.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Memory {
    pub total_bytes: u64,
    /// What programs and the system hold: `total` less cached files and free memory.
    /// Includes `compressed_bytes`.
    pub used_bytes: u64,
    /// The part of `used_bytes` that holds memory macOS has squeezed to make room.
    pub compressed_bytes: u64,
    /// Files kept around in case they are read again: macOS gives this up when asked.
    pub cached_bytes: u64,
    pub free_bytes: u64,
    /// The part of `used_bytes` no program can give up: the system's own, and the memory of
    /// running virtual machines. Stopping programs doesn't make it smaller.
    pub wired_bytes: u64,
    /// The virtual machines running now, which hold memory in `wired_bytes`: `apple` (a VM
    /// on Apple's Virtualization, as Docker, OrbStack and UTM run), `parallels`, `qemu` (the
    /// Android emulator and others). sparekit shows them and doesn't stop them.
    pub vms: Vec<String>,
    /// Memory moved out to the disk; not part of `total_bytes`.
    pub swap_used_bytes: u64,
    /// normal, warning or critical, as macOS itself judges it; empty when it didn't say.
    pub pressure: String,
}

/// Page counts, as the kernel reports them where memory is counted in pages.
#[derive(Default)]
#[allow(dead_code)]
pub(crate) struct Pages {
    pub wired: u64,
    pub compressor: u64,
    /// Programs' own memory, purgeable pages included.
    pub internal: u64,
    /// Pages backed by files.
    pub external: u64,
    pub purgeable: u64,
}

#[allow(dead_code)]
pub(crate) fn split(total: u64, page: u64, p: &Pages) -> Memory {
    let compressed = (p.compressor * page).min(total);
    let used = ((p.wired + p.internal.saturating_sub(p.purgeable)) * page + compressed).min(total);
    let cached = ((p.external + p.purgeable) * page).min(total - used);
    Memory {
        total_bytes: total,
        used_bytes: used,
        compressed_bytes: compressed,
        cached_bytes: cached,
        free_bytes: total - used - cached,
        wired_bytes: (p.wired * page).min(used),
        ..Default::default()
    }
}

/// None when the system couldn't be asked.
pub fn memory_now() -> Option<Memory> {
    crate::platform::memory_now()
}

/// Which kinds of virtual machine run, from the programs' paths, each once.
pub(crate) fn vms(programs: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for l in programs.lines() {
        let name = l.trim().rsplit('/').next().unwrap_or("");
        let vm = if name == "com.apple.Virtualization.VirtualMachine" {
            "apple"
        } else if name == "prl_vm_app" {
            "parallels"
        } else if name.starts_with("qemu-system") {
            "qemu"
        } else {
            continue;
        };
        if !out.iter().any(|v| v == vm) {
            out.push(vm.into());
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_parts_add_up_to_the_whole() {
        let p = Pages { wired: 10, compressor: 20, internal: 35, external: 12, purgeable: 5 };
        let m = split(100, 1, &p);
        assert_eq!((m.used_bytes, m.compressed_bytes, m.cached_bytes, m.free_bytes), (60, 20, 17, 23));
    }

    #[test]
    fn counts_taken_at_different_moments_never_pass_the_total() {
        let p = Pages { wired: 50, compressor: 20, internal: 60, external: 30, purgeable: 0 };
        let m = split(100, 1, &p);
        assert_eq!((m.used_bytes, m.cached_bytes, m.free_bytes), (100, 0, 0));
    }

    #[test]
    fn virtual_machines_are_named_once_by_kind() {
        let ps = "/System/Library/Frameworks/Virtualization.framework/Versions/A/XPCServices/com.apple.Virtualization.VirtualMachine.xpc/Contents/MacOS/com.apple.Virtualization.VirtualMachine\n\
                  /x/emulator/qemu/darwin-aarch64/qemu-system-aarch64\n\
                  /System/Library/Frameworks/Virtualization.framework/Versions/A/XPCServices/com.apple.Virtualization.VirtualMachine.xpc/Contents/MacOS/com.apple.Virtualization.VirtualMachine\n\
                  /usr/bin/qemu-img\n/Applications/Parallels Desktop.app/Contents/MacOS/prl_vm_app\n";
        assert_eq!(vms(ps), ["apple", "qemu", "parallels"]);
    }

    #[test]
    fn wired_is_part_of_used() {
        let p = Pages { wired: 10, compressor: 20, internal: 35, external: 12, purgeable: 5 };
        assert_eq!(split(100, 1, &p).wired_bytes, 10);
    }

    #[test]
    fn this_machine_answers() {
        let m = memory_now().unwrap();
        assert!(m.used_bytes > 0 && m.total_bytes > 1 << 30);
        assert_eq!(m.used_bytes + m.cached_bytes + m.free_bytes, m.total_bytes);
    }
}
