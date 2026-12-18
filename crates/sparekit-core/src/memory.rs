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

/// Page counts, as the kernel reports them.
#[derive(Default)]
struct Pages {
    wired: u64,
    compressor: u64,
    /// Programs' own memory, purgeable pages included.
    internal: u64,
    /// Pages backed by files.
    external: u64,
    purgeable: u64,
}

fn split(total: u64, page: u64, p: &Pages) -> Memory {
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

/// None when the kernel couldn't be asked.
#[cfg(target_os = "macos")]
pub fn memory_now() -> Option<Memory> {
    let total: u64 = sysctl(c"hw.memsize")?;
    let mut m = split(total, page_size()?, &pages()?);
    m.swap_used_bytes = sysctl::<libc::xsw_usage>(c"vm.swapusage").map_or(0, |s| s.xsu_used);
    m.vms = crate::platform::ps("comm=").map(|l| vms(&l)).unwrap_or_default();
    m.pressure = match sysctl::<i32>(c"kern.memorystatus_vm_pressure_level") {
        Some(1) => "normal",
        Some(2) => "warning",
        Some(4) => "critical",
        _ => "",
    }
    .into();
    Some(m)
}

#[cfg(not(target_os = "macos"))]
pub fn memory_now() -> Option<Memory> {
    None
}

/// Which kinds of virtual machine run, from the programs' paths, each once.
fn vms(programs: &str) -> Vec<String> {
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

/// One fixed-size value. `T` must be plain numbers: the kernel fills its bytes.
#[cfg(target_os = "macos")]
fn sysctl<T: Copy>(name: &std::ffi::CStr) -> Option<T> {
    let mut len = std::mem::size_of::<T>();
    // SAFETY: the buffer is `len` bytes long, and is read only when all of it was filled.
    unsafe {
        let mut v = std::mem::MaybeUninit::<T>::zeroed();
        let r = libc::sysctlbyname(name.as_ptr(), v.as_mut_ptr().cast(), &mut len, std::ptr::null_mut(), 0);
        (r == 0 && len == std::mem::size_of::<T>()).then(|| v.assume_init())
    }
}

#[cfg(target_os = "macos")]
fn page_size() -> Option<u64> {
    // SAFETY: sysconf only reads a setting.
    u64::try_from(unsafe { libc::sysconf(libc::_SC_PAGESIZE) }).ok().filter(|n| *n > 0)
}

#[cfg(target_os = "macos")]
fn pages() -> Option<Pages> {
    use std::sync::OnceLock;
    // Each mach_host_self call adds a reference to the port, so it is asked for once.
    static HOST: OnceLock<libc::mach_port_t> = OnceLock::new();
    #[allow(deprecated)] // libc points to the mach2 crate; one call isn't worth a dependency.
    // SAFETY: the struct is plain numbers, and `count` says how long it is.
    unsafe {
        let host = *HOST.get_or_init(|| libc::mach_host_self());
        let mut s: libc::vm_statistics64 = std::mem::zeroed();
        let mut count = libc::HOST_VM_INFO64_COUNT;
        let r = libc::host_statistics64(host, libc::HOST_VM_INFO64, (&raw mut s).cast(), &mut count);
        (r == libc::KERN_SUCCESS).then(|| Pages {
            wired: s.wire_count.into(),
            compressor: s.compressor_page_count.into(),
            internal: s.internal_page_count.into(),
            external: s.external_page_count.into(),
            purgeable: s.purgeable_count.into(),
        })
    }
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

    #[cfg(target_os = "macos")]
    #[test]
    fn this_machine_answers() {
        let m = memory_now().unwrap();
        assert!(m.used_bytes > 0 && m.total_bytes > 1 << 30);
        assert_eq!(m.used_bytes + m.cached_bytes + m.free_bytes, m.total_bytes);
    }
}
