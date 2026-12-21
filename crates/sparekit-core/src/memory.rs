//! The machine's memory right now, read from the kernel. Cheap enough to ask for every
//! time the page refreshes, and it changes nothing.

use crate::platform::Share;
use serde::Serialize;
use std::collections::HashMap;

/// Where the memory is, split the way Activity Monitor splits it.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Memory {
    pub total_bytes: u64,
    /// What programs and the system hold: `total` less cached files and free memory.
    /// Includes `compressed_bytes`.
    pub used_bytes: u64,
    /// The part of `used_bytes` that holds memory macOS has squeezed to make room.
    pub compressed_bytes: u64,
    /// What `compressed_bytes` holds, at its size before compression: what programs' own
    /// compressed memory adds up to. 0 when the system doesn't say.
    pub compressed_original_bytes: u64,
    /// Files kept around in case they are read again: macOS gives this up when asked.
    pub cached_bytes: u64,
    pub free_bytes: u64,
    /// The part of `used_bytes` no program can give up: the system's own, its drivers and the
    /// graphics. Stopping programs doesn't make it smaller.
    pub wired_bytes: u64,
    /// The virtual machines running now: `apple` (a VM on Apple's Virtualization, as Docker,
    /// OrbStack and UTM run), `parallels`, `qemu` (the Android emulator and others). Their
    /// memory is their process's own, not wired: macOS compresses an Apple VM's like any
    /// program's (seen 2026-12-20: 0 wired, 706 MB compressed). sparekit shows them and
    /// doesn't stop them.
    pub vms: Vec<String>,
    /// Memory moved out to the disk; not part of `total_bytes`.
    pub swap_used_bytes: u64,
    /// The room set aside for it on the disk now. macOS grows it as needed.
    pub swap_total_bytes: u64,
    /// normal, warning or critical, as macOS itself judges it; empty when it didn't say.
    pub pressure: String,
}

/// Page counts, as the kernel reports them where memory is counted in pages.
#[derive(Default)]
#[allow(dead_code)]
pub(crate) struct Pages {
    pub wired: u64,
    pub compressor: u64,
    /// What the compressor holds, in pages before compression.
    pub compressed_original: u64,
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
        compressed_original_bytes: p.compressed_original * page,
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

/// One program's share of the memory, for the lists under the parts of the bar: all its
/// processes added up. A program is the app it runs from, when it runs from one (an app's
/// helpers are the app), else its file's name.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct ProgramShare {
    pub name: String,
    pub processes: u32,
    /// Its processes, so the page can point to one the scan offers to stop.
    pub pids: Vec<i32>,
    /// What it holds in RAM now, its resident size: pages it shares with other programs are
    /// counted in each of them.
    pub ram_bytes: u64,
    /// macOS: what of its memory is compressed, in RAM or gone on to the swap together, at
    /// its size before compression.
    pub compressed_bytes: Option<u64>,
    /// Linux: what of its memory is in swap.
    pub swap_bytes: Option<u64>,
    /// Set when it is a virtual machine: `apple`, `parallels` or `qemu`.
    pub vm: Option<String>,
}

/// The largest holders of each part, from one look at every process. Asked for when the
/// person opens a part, not at every refresh. It changes nothing.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct ProgramShares {
    pub ram: Vec<ProgramShare>,
    /// Empty where the system doesn't say it per process.
    pub compressed: Vec<ProgramShare>,
    /// Empty where the system doesn't say it apart from what is compressed (macOS).
    pub swap: Vec<ProgramShare>,
    /// How many processes were read.
    pub processes: usize,
}

/// How many holders each list keeps.
pub const SHOWN: usize = 10;

/// None when the system couldn't be asked.
pub fn shares() -> Option<ProgramShares> {
    let shares = crate::platform::memory_of_all()?;
    let names: HashMap<i32, String> = crate::platform::processes().ok()?.into_iter().map(|p| (p.pid, p.name)).collect();
    Some(group(&shares, &names, SHOWN))
}

/// Adds up each program's processes, and keeps the `n` largest of each part. A process that
/// `ps` doesn't name (it ended between the two looks) is left out.
pub(crate) fn group(shares: &[Share], names: &HashMap<i32, String>, n: usize) -> ProgramShares {
    let mut by: Vec<ProgramShare> = Vec::new();
    let mut read = 0;
    for s in shares {
        let Some(path) = names.get(&s.pid) else { continue };
        let name = program_name(path);
        if name.is_empty() {
            continue;
        }
        read += 1;
        let i = by.iter().position(|h| h.name == name).unwrap_or_else(|| {
            by.push(ProgramShare { vm: vms(crate::util::program_path(path)).into_iter().next(), name, ..Default::default() });
            by.len() - 1
        });
        let h = &mut by[i];
        h.processes += 1;
        h.pids.push(s.pid);
        h.ram_bytes += s.ram;
        let add = |a: Option<u64>, b: Option<u64>| b.map(|b| a.unwrap_or(0) + b).or(a);
        h.compressed_bytes = add(h.compressed_bytes, s.compressed);
        h.swap_bytes = add(h.swap_bytes, s.swap);
    }
    let largest = |key: fn(&ProgramShare) -> u64| {
        let mut v: Vec<ProgramShare> = by.iter().filter(|h| key(h) > 0).cloned().collect();
        v.sort_by(|a, b| key(b).cmp(&key(a)).then_with(|| a.name.cmp(&b.name)));
        v.truncate(n);
        v
    };
    ProgramShares {
        ram: largest(|h| h.ram_bytes),
        compressed: largest(|h| h.compressed_bytes.unwrap_or(0)),
        swap: largest(|h| h.swap_bytes.unwrap_or(0)),
        processes: read,
    }
}

/// The name a person knows a program by: the outermost app it runs from, else its file's
/// name. Only the program is taken of what a process calls itself (`program_path`), never
/// its arguments.
pub(crate) fn program_name(comm: &str) -> String {
    let path = crate::util::program_path(comm);
    let name = match path.find(".app/") {
        Some(i) => path[..i].rsplit('/').next().unwrap_or(""),
        None => path.trim_end_matches(".app").rsplit('/').next().unwrap_or(""),
    };
    name.to_string()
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
        let p = Pages { wired: 10, compressor: 20, internal: 35, external: 12, purgeable: 5, compressed_original: 45 };
        let m = split(100, 1, &p);
        assert_eq!((m.used_bytes, m.compressed_bytes, m.cached_bytes, m.free_bytes), (60, 20, 17, 23));
        assert_eq!(m.compressed_original_bytes, 45, "what is compressed takes less room than it holds");
    }

    #[test]
    fn counts_taken_at_different_moments_never_pass_the_total() {
        let p = Pages { wired: 50, compressor: 20, internal: 60, external: 30, purgeable: 0, compressed_original: 0 };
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
    fn an_apps_helpers_count_as_the_app() {
        assert_eq!(program_name("/Applications/Claude.app/Contents/Frameworks/Claude Helper (Renderer).app/Contents/MacOS/Claude Helper (Renderer)"), "Claude");
        assert_eq!(program_name("/usr/local/bin/node"), "node");
        assert_eq!(program_name("node --secret=x"), "node", "never its arguments");
        assert_eq!(program_name("/System/Library/CoreServices/Finder.app"), "Finder");
    }

    #[test]
    fn each_part_lists_its_largest_programs() {
        let names: HashMap<i32, String> = [
            (1, "/Applications/Claude.app/Contents/MacOS/Claude"),
            (2, "/Applications/Claude.app/Contents/Frameworks/Claude Helper.app/Contents/MacOS/Claude Helper"),
            (3, "/x/Virtualization.framework/XPCServices/com.apple.Virtualization.VirtualMachine.xpc/Contents/MacOS/com.apple.Virtualization.VirtualMachine"),
            (4, "/usr/bin/tiny"),
        ]
        .into_iter()
        .map(|(p, n)| (p, n.to_string()))
        .collect();
        let s = |pid, ram, c| Share { pid, ram, compressed: Some(c), swap: None };
        let h = group(&[s(1, 300, 10), s(2, 200, 50), s(3, 400, 500), s(4, 1, 0), s(9, 999, 999)], &names, 2);
        assert_eq!(h.processes, 4, "pid 9 has no name: it ended");
        let names = |v: &[ProgramShare]| v.iter().map(|h| (h.name.clone(), h.ram_bytes, h.compressed_bytes, h.processes)).collect::<Vec<_>>();
        assert_eq!(names(&h.ram), [("Claude".into(), 500, Some(60), 2), ("com.apple.Virtualization.VirtualMachine".into(), 400, Some(500), 1)]);
        assert_eq!(h.compressed[0].vm.as_deref(), Some("apple"));
        assert_eq!(h.ram[0].pids, [1, 2]);
        assert_eq!(h.compressed.len(), 2, "tiny has nothing compressed");
        assert!(h.swap.is_empty(), "macOS doesn't tell swap apart");
    }

    #[test]
    fn this_machine_names_its_holders() {
        let h = shares().unwrap();
        // A container, or the process namespace CI runs the Linux tests in, has only a
        // handful: at least this test is there.
        assert!(h.processes >= 1 && !h.ram.is_empty(), "{} processes", h.processes);
    }

    #[test]
    fn wired_is_part_of_used() {
        let p = Pages { wired: 10, compressor: 20, internal: 35, external: 12, purgeable: 5, compressed_original: 45 };
        assert_eq!(split(100, 1, &p).wired_bytes, 10);
    }

    #[test]
    fn this_machine_answers() {
        let m = memory_now().unwrap();
        assert!(m.used_bytes > 0 && m.total_bytes > 1 << 30);
        assert_eq!(m.used_bytes + m.cached_bytes + m.free_bytes, m.total_bytes);
    }
}
