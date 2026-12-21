//! Simulators, emulators, the images and runtimes they boot from, and VMs.
//!
//! What may be removed, and how —
//! - iOS simulators (`simctl delete`) and Android emulators (to the Trash): only when not
//!   running and not used in the last N days. They hold apps and data, and the cost says so.
//! - Simulator runtimes (`simctl runtime delete`) and Android system images (to the Trash):
//!   downloads. A runtime is kept while a simulator on it is running, has apps, or it was
//!   used recently; an image is kept while an emulator uses it.
//! - VMs (Colima, Lima, Docker Desktop, OrbStack, Podman, Parallels, UTM): shown, never removed. Their disk
//!   holds every image, container and volume, and no outside look can tell what matters.
//!
//! Source: on macOS, `xcrun simctl`'s lists of devices and runtimes, for simulators; the
//!   emulators' folder (ANDROID_AVD_HOME, or ~/.android/avd) and its .ini files; the Android
//!   SDK's system-images; the running processes, for emulators; each VM tool's own disk
//!   folder (Colima, Lima, Podman; on macOS Docker Desktop, OrbStack, Parallels and UTM; on
//!   Linux libvirt's images).
//! Source absent: nothing found. With no simctl (Linux) the scan says iOS simulators aren't
//!   on this machine, and those kinds have no source; a missing emulators', SDK or VM folder
//!   is named as not on this machine.
//! Source unreadable: a simctl that fails gives no simulator and no runtime; the scan says it
//!   couldn't read them, the notes give simctl's error, and the other sources go on. When the
//!   processes can't be listed the scan says so, and an emulator whose lock file names no
//!   live process is kept as unknown. A folder that can't be read gives nothing, unsaid.
//! Doesn't see: emulators outside the emulators' folder, or a folder whose config.ini isn't
//!   an emulator's; system images with no package.xml or source.properties; simulators of
//!   simctl's other sets (Previews, tests), shown as caches; VMs of tools not on its list.
//! Tested by: tests/items.rs a_broken_simctl_is_reported_and_keeps_nothing_else_from_working,
//!   simulators_are_not_acted_on_where_the_system_has_none, devices_off_finds_none,
//!   a_folder_that_is_not_an_emulator_is_never_listed_as_one, vms_are_shown_and_never_removed
//!   tests/providers.rs every_kind_has_a_resource_on_the_made_up_machine, the_linux_layout_answers_the_same

use crate::config::Config;
use crate::model::{Fact, Resource, Source};
use crate::scan::frees_en;
use crate::size::{measure, measure_all, Known, Tree};
use crate::util::{human, id_for, newest_mtime, now_secs, parse_iso, pid_alive, processes, tilde};
use serde_json::Value;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

pub struct Found {
    pub items: Vec<Resource>,
    /// What the processes provider looked at: its items are among `items`.
    pub processes: crate::model::ProcScope,
    /// Worktree records whose folders are gone.
    pub prunable: usize,
    pub sources: Vec<Source>,
    pub notes: Vec<String>,
    /// Each provider that ran, and how long it took in milliseconds.
    pub ran: Vec<(String, u64)>,
}

struct Ctx<'a> {
    cfg: &'a Config,
    now: u64,
    procs: Result<Vec<(i32, String)>, String>,
}

impl Ctx<'_> {
    /// A blocker when it was used inside the recency window.
    fn recent(&self, last: Option<u64>) -> Option<Fact> {
        crate::caches::recent(self.now, last, self.cfg.device_days, "recent")
    }
}

fn f(code: &str) -> Fact {
    Fact::new(code, &[])
}

fn item(kind: &str, key: &str) -> Resource {
    Resource {
        id: id_for(Path::new(&format!("{kind}:{key}"))),
        kind: kind.into(),
        key: key.into(),
        ..Default::default()
    }
}

/// Everything every provider finds, measured when `cfg.measure_size`. `worktrees` are the
/// ones this scan judged: a provider that needs them reads them from there.
pub fn discover(cfg: &Config, known: &Known, ctx: &crate::classify::Ctx) -> Found {
    let mut look = crate::provider::Look::new(cfg);
    look.ctx = Some(ctx);
    look.known = Some(known);
    let found = crate::provider::discover_all(&mut look);
    let procs = look.procs.clone();
    let mut f = finish(cfg, known, found, look.sources, look.notes, &procs);
    f.processes = look.processes;
    f.prunable = look.prunable;
    f.ran = look.ran;
    f
}


/// What this provider's facts say, in English: `{name}` is the fact's value of that name.
pub const DEVICE_WORDS: &[(&str, &str)] = &[
    ("avd_data", "the emulator's data: installed apps, what they stored, its snapshots"),
    ("avd_image", "boots from {image}"),
    ("cb_android_image", "Android Studio's SDK Manager, or `sdkmanager \"{pkg}\"` (a download)"),
    ("cb_avd", "Android Studio can make a new emulator, but not this one's data"),
    ("cb_device", "Xcode can make a new simulator, but not this one's apps and data"),
    ("cb_runtime", "Xcode → Settings → Components, or `xcodebuild -downloadPlatform {platform} -buildVersion {version}` (a download)"),
    ("device_apps", "the simulator's apps and everything they stored: {apps}"),
    ("device_empty", "the simulator's settings (it has no apps installed)"),
    ("device_hint", "to remove it yourself: `xcrun simctl delete {udid}`"),
    ("device_runtime", "runs {runtime}"),
    ("device_unavailable", "its runtime is gone, so it can't start"),
    ("image_x86", "an x86 image: it can't run on this Apple-silicon Mac"),
    ("runtime_async", "simctl can finish deleting a runtime a little later"),
    ("runtime_devices", "the simulators on it stop working until it is back (none has apps): {names}"),
    ("vm_computer", "the whole machine: its system, its apps and every file in it"),
    ("vm_computer_report_only", "sparekit doesn't remove virtual machines: this {tool} one is a whole computer, with its system, apps and files"),
    ("vm_everything", "every image, container and volume inside it"),
    ("vm_report_only", "sparekit doesn't remove virtual machines: the {tool} disk holds every image, container and volume"),
];

/// Simulators, emulators, the images and runtimes they boot from, and VMs.
pub const DEVICES: crate::provider::Provider = crate::provider::Provider {
    id: "devices",
    kinds: &[
        // Found from: on macOS, `simctl list devices`, one entry per device with its data folder; its
        //   last use is the newest of simctl's boot and use dates and of its device.plist.
        // The owner's word: none.
        // Tested by: tests/items.rs
        //   simulator_shut_down_goes_with_simctl_delete_and_one_with_apps_is_the_users_to_decide,
        //   simulator_running_or_booted_after_the_scan_is_kept
        crate::provider::Kind { id: "sim-device", name: "iOS simulator", action: crate::provider::Action::Vendor, checks: &["device_running", "recent", "device_needed"], loses: &["device_apps", "device_empty"], comes_back: &["cb_device"], gone: &["gone_device", "gone_settings"] },
        // Found from: on macOS, `simctl runtime list`, with its size and last use; the devices simctl
        //   lists tell which simulators run on each.
        // The owner's word: none.
        // Tested by: tests/items.rs runtime_is_kept_while_its_simulators_have_apps_or_run_and_removed_when_not,
        //   runtime_used_recently_is_kept src/items.rs runtime_names
        crate::provider::Kind { id: "sim-runtime", name: "simulator runtime", action: crate::provider::Action::Vendor, checks: &["device_running", "recent", "device_needed"], loses: &["downloaded_only", "runtime_devices"], comes_back: &["cb_runtime"], gone: &["gone_nothing"] },
        // Found from: the emulators' folder (ANDROID_AVD_HOME, or ~/.android/avd): each .ini and the
        //   folder it points to, and .avd folders no .ini names; only a folder whose config.ini is an
        //   emulator's counts. It runs when its lock file or a command line names it.
        // The owner's word: none.
        // Tested by: tests/items.rs emulator_used_recently_is_kept_and_an_old_one_goes_with_its_ini,
        //   running_emulator_is_kept_by_command_line_and_by_lock_file,
        //   a_folder_that_is_not_an_emulator_is_never_listed_as_one
        crate::provider::Kind { id: "android-avd", name: "Android emulator", action: crate::provider::Action::Trash, checks: &["device_running", "recent"], loses: &["avd_data"], comes_back: &["cb_avd"], gone: &["gone_avd"] },
        // Found from: the Android SDK's system-images, a folder per API level, tag and ABI holding a
        //   package.xml or source.properties; each emulator's config.ini names the image it boots.
        // The owner's word: none.
        // Tested by: tests/items.rs unused_android_image_goes_to_the_trash_used_one_is_kept
        crate::provider::Kind { id: "android-image", name: "Android system image", action: crate::provider::Action::Trash, checks: &["recent", "device_needed"], loses: &["downloaded_only"], comes_back: &["cb_android_image"], gone: &["gone_nothing"] },
        // Found from: each tool's disk folder; one VM per instance folder (Colima, Lima, Podman), per
        //   bundle (on macOS Parallels' .pvm and .macvm, UTM's .utm), else the whole folder as one.
        // The owner's word: none.
        // Tested by: tests/items.rs vms_are_shown_and_never_removed,
        //   parallels_and_utm_machines_are_listed_one_by_one_and_never_removed
        crate::provider::Kind { id: "vm", name: "virtual machine", action: crate::provider::Action::Show, checks: &[], loses: &["vm_everything", "vm_computer"], comes_back: &["cb_none"], gone: &["gone_vm"] },
    ],
    words: DEVICE_WORDS,
    needs: &[],
    on: |cfg| cfg.devices,
    discover: devices,
    find: |cfg, old| {
        let mut look = crate::provider::Look::new(cfg);
        devices(&mut look).into_iter().map(|(i, _)| i).find(|i| i.id == old.id)
    },
};

fn devices(look: &mut crate::provider::Look) -> crate::provider::Found {
    let cfg = look.cfg;
    let (sources, notes) = (&mut look.sources, &mut look.notes);
    let mut say = |kind: &str, code: &str, args: &[(&str, String)], en: String| sources.push(Source::new("devices", kind, code, args, en));
    let mut found: Vec<(Resource, Option<PathBuf>)> = Vec::new();
    let ctx = Ctx {
        cfg,
        now: now_secs(),
        procs: if cfg.check_processes { processes() } else { Ok(vec![]) },
    };
    match &cfg.simctl {
        None => say("sim-device", "s_simctl_off", &[], "iOS simulators: not on this machine".into()),
        Some(cmd) => match simulators(&ctx, cmd) {
            Ok(v) => {
                say("sim-device", "s_simctl_read", &[], "iOS simulators and runtimes (xcrun simctl)".into());
                found.extend(v);
            }
            Err(e) => {
                say("sim-device", "s_simctl_unavailable", &[], "iOS simulators and runtimes (xcrun simctl): couldn't read".into());
                notes.push(format!("Couldn't read the iOS simulators ({e})."));
            }
        },
    }
    let place = |p: &Path| if p.is_dir() { tilde(p) } else { format!("{}, not on this machine", tilde(p)) };
    if let Some(d) = &cfg.avd_home {
        let code = if d.is_dir() { "s_avd" } else { "s_avdMissing" };
        say("android-avd", code, &[("path", tilde(d))], format!("Android emulators ({})", place(d)));
    }
    if let Some(d) = &cfg.android_sdk {
        let code = if d.is_dir() { "s_sdk" } else { "s_sdkMissing" };
        say("android-image", code, &[("path", tilde(d))], format!("Android system images ({})", place(&d.join("system-images"))));
    }
    match &ctx.procs {
        Ok(p) => say("android-avd", "s_ps", &[("n", p.len().to_string())], format!("Running processes, for emulators: {} checked", p.len())),
        Err(_) => say("android-avd", "s_psFail", &[], "Running processes, for emulators: couldn't list".into()),
    }
    if cfg.device_days > 0 {
        let d = cfg.device_days;
        say("sim-device", "s_devRecent", &[("d", d.to_string())], format!("Simulators, emulators and runtimes used in the last {d} days are kept"));
    }
    let avds = match &cfg.avd_home {
        Some(d) if d.is_dir() => read_avds(d),
        _ => vec![],
    };
    for a in &avds {
        found.push((avd_item(&ctx, a), Some(a.dir.clone())));
    }
    if let Some(sdk) = cfg.android_sdk.as_ref().filter(|d| d.is_dir()) {
        found.extend(images(&ctx, sdk, &avds));
    }

    for (tool, dir) in &cfg.vm_dirs {
        let (code, state) = if dir.is_dir() { ("s_vm", "measured, never removed") } else { ("s_vmMissing", "not on this machine") };
        say("vm", code, &[("name", tool.clone()), ("path", tilde(dir))], format!("{tool} VM disks ({}): {state}", tilde(dir)));
        if dir.is_dir() {
            found.extend(vms(tool, dir));
        }
    }
    look.procs = ctx.procs;
    found
}

fn can_go(it: &Resource) -> bool {
    it.holdings.is_empty() && it.method != "none"
}

fn finish(
    cfg: &Config,
    known: &Known,
    mut found: Vec<(Resource, Option<PathBuf>)>,
    sources: Vec<Source>,
    mut notes: Vec<String>,
    procs: &Result<Vec<(i32, String)>, String>,
) -> Found {
    if cfg.measure_size {
        // Simulators and their runtimes come with a size, so they are walked only to tell
        // what removing them frees, and only when they can be removed.
        for (it, _) in found.iter_mut().filter(|(it, p)| p.is_some() && !can_go(it)) {
            if let Some(s) = known.of(&it.id, it.last_used) {
                (it.size_bytes, it.sized_at) = (Some(s.bytes), Some(s.at));
            }
        }
        let paths: Vec<Option<Tree>> = found
            .iter()
            .map(|(it, p)| {
                // A worktree is measured by its provider, with what its size is made of.
                if it.sized_at.is_some() || it.kind == "worktree" {
                    return None;
                }
                let frees = can_go(it);
                let path = p.clone().or_else(|| it.path.clone().filter(|_| frees))?;
                Some(Tree { path, frees })
            })
            .collect();
        let has: Vec<bool> = paths.iter().map(Option::is_some).collect();
        let mut sizes = measure_all(&paths.into_iter().flatten().collect::<Vec<_>>()).into_iter();
        for ((it, p), has) in found.iter_mut().zip(has) {
            let Some(m) = has.then(|| sizes.next()).flatten() else { continue };
            let extra: Vec<_> = it.extra_paths.iter().map(|x| measure(x, can_go(it))).collect();
            if p.is_some() {
                it.size_bytes = Some(m.bytes + extra.iter().map(|x| x.bytes).sum::<u64>());
                it.sized_at = Some(now_secs());
            }
            it.frees_bytes = m.frees.map(|n| n + extra.iter().filter_map(|x| x.frees).sum::<u64>());
        }
    }
    let mut items: Vec<Resource> = found
        .into_iter()
        .map(|(i, _)| i)
        .filter(|i| !(cfg.measure_size && matches!(i.kind.as_str(), "build-dir" | "worktree-build" | "ai-model" | "ai-data" | "agent-temp" | "cache") && i.size_bytes.unwrap_or(0) < cfg.min_build_bytes))
        .collect();
    for it in &mut items {
        let may = it.holdings.is_empty() && it.method != "none";
        it.removable = if it.kind == "worktree" { it.removable && may } else { may };
    }
    items.sort_by(|a, b| b.size_bytes.cmp(&a.size_bytes).then(a.name.cmp(&b.name)));
    if let Err(e) = procs {
        notes.push(format!(
            "Couldn't list running processes ({e}), so no Android emulator is marked removable."
        ));
    }
    Found { items, sources, notes, processes: Default::default(), prunable: 0, ran: vec![] }
}

/// The item with this id as it is now, without measuring sizes. For the recheck.
pub fn find(cfg: &Config, old: &Resource) -> Option<Resource> {
    find_by_id(cfg, old).filter(|now| now.same(old))
}

fn find_by_id(cfg: &Config, old: &Resource) -> Option<Resource> {
    let _look = crate::hosts::one_look();
    let cfg = Config {
        measure_size: false,
        ..cfg.clone()
    };
    crate::provider::find(&cfg, old)
}

// ---------- iOS simulators ----------

fn simctl(cmd: &[String], args: &[&str]) -> Result<String, String> {
    let (prog, pre) = cmd.split_first().ok_or("no simctl command")?;
    let out = Command::new(prog)
        .args(pre)
        .args(args)
        .output()
        .map_err(|e| format!("{prog}: {e}"))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
        return Err(if err.is_empty() { format!("simctl {} failed", args.join(" ")) } else { err });
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

struct Device {
    udid: String,
    name: String,
    state: String,
    runtime: String,
    available: bool,
    data: PathBuf,
    apps: Vec<String>,
    /// Its apps or photos folder is there but couldn't be read: what it holds isn't known.
    unread: bool,
    /// Pictures and videos beyond the samples every simulator comes with.
    photos: usize,
    last_used: Option<u64>,
    /// As simctl counts it; walking 100 GB of simulators on every scan is too slow.
    size: Option<u64>,
}

fn simulators(ctx: &Ctx, cmd: &[String]) -> Result<Vec<(Resource, Option<PathBuf>)>, String> {
    let devs: Value = serde_json::from_str(&simctl(cmd, &["list", "devices", "-j"])?)
        .map_err(|e| format!("simctl list devices: {e}"))?;
    let runtimes: Value = serde_json::from_str(&simctl(cmd, &["runtime", "list", "-j"])?)
        .map_err(|e| format!("simctl runtime list: {e}"))?;

    let mut devices = Vec::new();
    if let Some(map) = devs.get("devices").and_then(Value::as_object) {
        for (rt, list) in map {
            for d in list.as_array().into_iter().flatten() {
                let s = |k: &str| d.get(k).and_then(Value::as_str).unwrap_or("").to_string();
                let data = PathBuf::from(s("dataPath"));
                let dir = data.parent().map(Path::to_path_buf).unwrap_or_default();
                // Not the data folder's own date: the system touches it on every device, used
                // or not. `device.plist` changes when the device is booted or changed.
                let at = |k: &str| d.get(k).and_then(Value::as_str).and_then(parse_iso);
                let booted = at("lastBootedAt").max(at("lastUsedAt"));
                let touched = newest_mtime([dir.join("device.plist").as_path()]);
                let (apps, photos) = (sim_apps(&data), sim_photos(&data));
                devices.push(Device {
                    udid: s("udid"),
                    name: s("name"),
                    state: s("state"),
                    runtime: rt.clone(),
                    available: d.get("isAvailable").and_then(Value::as_bool).unwrap_or(false),
                    unread: apps.is_none() || photos.is_none(),
                    apps: apps.unwrap_or_default(),
                    photos: photos.unwrap_or_default(),
                    size: d.get("dataPathSize").and_then(Value::as_u64),
                    last_used: booted.max(touched),
                    data,
                });
            }
        }
    }

    let mut out = Vec::new();
    for d in &devices {
        if d.udid.is_empty() {
            continue;
        }
        let mut it = item("sim-device", &d.udid);
        it.name = d.name.clone();
        it.path = d.data.parent().map(Path::to_path_buf);
        it.last_used = d.last_used;
        it.method = crate::model::Method::SimctlDelete;
        if d.state != "Shutdown" {
            it.holdings.push(Fact::new("booted", &[("state", d.state.clone())]));
        }
        it.holdings.extend(ctx.recent(d.last_used));
        // `simctl delete` is final, and only the user knows what an app in it holds.
        if d.unread {
            // What wasn't looked at holds: a folder that couldn't be read isn't an empty one.
            it.holdings.push(f("device_unread"));
        } else if !d.apps.is_empty() || d.photos > 0 {
            it.holdings.push(f("device_yours"));
            it.facts.push(Fact::new("device_hint", &[("udid", d.udid.clone())]));
        }
        it.looked_at(&["device_running", "recent", "device_needed"]);
        it.loses.push(if d.apps.is_empty() {
            f("device_empty")
        } else {
            Fact::new(
                "device_apps",
                &[("apps", d.apps.join(", ")), ("n", d.apps.len().to_string())],
            )
        });
        it.comes_back = f("cb_device");
        it.facts.push(Fact::new("device_runtime", &[("runtime", runtime_name(&d.runtime))]));
        if !d.available {
            it.facts.push(f("device_unavailable"));
        }
        it.fingerprint = format!("{}|{:?}", d.state, d.last_used);
        it.size_bytes = d.size;
        let dir = if d.size.is_some() { None } else { it.path.clone() };
        out.push((it, dir));
    }

    if let Some(map) = runtimes.as_object() {
        for r in map.values() {
            let s = |k: &str| r.get(k).and_then(Value::as_str).unwrap_or("").to_string();
            let ident = s("identifier");
            let rid = s("runtimeIdentifier");
            if ident.is_empty() {
                continue;
            }
            let mut it = item("sim-runtime", &ident);
            let platform = platform_of(&rid);
            it.name = format!("{} runtime", runtime_name(&rid));
            it.path = Some(PathBuf::from(s("path"))).filter(|p| !p.as_os_str().is_empty());
            it.size_bytes = r.get("sizeBytes").and_then(Value::as_u64);
            it.last_used = r.get("lastUsedAt").and_then(Value::as_str).and_then(parse_iso);
            it.method = crate::model::Method::SimctlRuntimeDelete;
            if r.get("deletable").and_then(Value::as_bool) != Some(true) {
                it.holdings.push(f("not_deletable"));
            }
            let on: Vec<&Device> = devices.iter().filter(|d| d.runtime == rid).collect();
            let booted: Vec<String> =
                on.iter().filter(|d| d.state != "Shutdown").map(|d| d.name.clone()).collect();
            let with_apps: Vec<String> =
                on.iter().filter(|d| !d.apps.is_empty()).map(|d| d.name.clone()).collect();
            if !booted.is_empty() {
                it.holdings.push(Fact::new("devices_booted", &[("names", booted.join(", "))]));
            }
            let unread: Vec<String> = on.iter().filter(|d| d.unread).map(|d| d.name.clone()).collect();
            if !unread.is_empty() {
                it.holdings.push(Fact::new("devices_unread", &[("names", unread.join(", "))]));
            }
            if !with_apps.is_empty() {
                it.holdings.push(Fact::new(
                    "devices_with_apps",
                    &[("names", with_apps.join(", ")), ("n", with_apps.len().to_string())],
                ));
            }
            // simctl gives no date for a runtime nothing has booted on: then nothing has.
            it.holdings.extend(it.last_used.and_then(|t| ctx.recent(Some(t))));
            it.looked_at(&["device_running", "recent", "device_needed"]);
            if on.is_empty() {
                it.loses.push(f("downloaded_only"));
            } else {
                let names: Vec<String> = on.iter().map(|d| d.name.clone()).collect();
                it.loses.push(Fact::new(
                    "runtime_devices",
                    &[("names", names.join(", ")), ("n", names.len().to_string())],
                ));
            }
            it.comes_back = Fact::new(
                "cb_runtime",
                &[("platform", platform.clone()), ("version", s("version"))],
            );
            it.facts.push(f("runtime_async"));
            it.fingerprint = format!("{:?}|{}", it.last_used, on.len());
            out.push((it, None));
        }
    }
    Ok(out)
}

/// A folder's entries: none when it isn't there, `None` when it is and can't be read.
fn entries(p: &Path) -> Option<Vec<fs::DirEntry>> {
    match fs::read_dir(p) {
        Ok(rd) => rd.collect::<Result<Vec<_>, _>>().ok(),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Some(Vec::new()),
        Err(_) => None,
    }
}

/// The apps installed in a simulator, by bundle name; `None` when they couldn't be read.
fn sim_apps(data: &Path) -> Option<Vec<String>> {
    let mut apps = Vec::new();
    for e in entries(&data.join("Containers/Bundle/Application"))? {
        for a in entries(&e.path())? {
            let n = a.file_name().to_string_lossy().into_owned();
            if let Some(name) = n.strip_suffix(".app") {
                apps.push(name.to_string());
            }
        }
    }
    apps.sort();
    apps.dedup();
    Some(apps)
}

/// How many samples Apple puts in a new simulator's photo library.
const SAMPLE_PHOTOS: usize = 6;

/// The photos someone put in a simulator, past Apple's samples; `None` when they couldn't be read.
fn sim_photos(data: &Path) -> Option<usize> {
    let mut n = 0;
    for d in entries(&data.join("Media/DCIM"))? {
        n += entries(&d.path())?.len();
    }
    Some(n.saturating_sub(SAMPLE_PHOTOS))
}

/// `com.apple.CoreSimulator.SimRuntime.iOS-27-2` → iOS
fn platform_of(rid: &str) -> String {
    let last = rid.rsplit('.').next().unwrap_or(rid);
    last.split('-').next().unwrap_or(last).to_string()
}

/// `com.apple.CoreSimulator.SimRuntime.iOS-27-2` → iOS 27.2, and
/// `…iOS-27-2-iPhone19-4` → iOS 27.2 (iPhone19-4)
fn runtime_name(rid: &str) -> String {
    let last = rid.rsplit('.').next().unwrap_or(rid);
    let parts: Vec<&str> = last.split('-').collect();
    let n = parts.iter().skip(1).take_while(|p| p.chars().all(|c| c.is_ascii_digit())).count();
    let version = parts[1..1 + n].join(".");
    let rest = parts[1 + n..].join("-");
    match (version.is_empty(), rest.is_empty()) {
        (true, _) => last.to_string(),
        (false, true) => format!("{} {version}", parts[0]),
        (false, false) => format!("{} {version} ({rest})", parts[0]),
    }
}

// ---------- Android ----------

struct Avd {
    name: String,
    display: String,
    dir: PathBuf,
    ini: Option<PathBuf>,
    image: Option<String>,
}

fn kv(text: &str) -> BTreeMap<String, String> {
    text.lines()
        .filter_map(|l| l.split_once('='))
        .map(|(k, v)| (k.trim().to_string(), v.trim().to_string()))
        .collect()
}

fn read_avds(home: &Path) -> Vec<Avd> {
    let mut out: Vec<Avd> = Vec::new();
    let mut entries: Vec<PathBuf> = fs::read_dir(home)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .collect();
    entries.sort();
    for p in entries.iter().filter(|p| p.extension().is_some_and(|x| x == "ini")) {
        let Some(name) = p.file_stem().map(|s| s.to_string_lossy().into_owned()) else { continue };
        let ini = kv(&fs::read_to_string(p).unwrap_or_default());
        let dir = ini
            .get("path")
            .map(PathBuf::from)
            .filter(|d| d.is_dir())
            .or_else(|| ini.get("path.rel").map(|r| home.parent().unwrap_or(home).join(r)))
            .filter(|d| d.is_dir())
            .unwrap_or_else(|| home.join(format!("{name}.avd")));
        // The `.ini` can point anywhere. Only a folder that is an emulator is listed as one.
        if !is_avd(&dir) {
            continue;
        }
        out.push(avd_from(name, dir, Some(p.clone())));
    }
    // Folders no .ini points at still take space.
    for p in entries.iter().filter(|p| p.extension().is_some_and(|x| x == "avd") && p.is_dir()) {
        if out.iter().any(|a| a.dir == *p) || !is_avd(p) {
            continue;
        }
        let conf = kv(&fs::read_to_string(p.join("config.ini")).unwrap_or_default());
        let name = conf.get("AvdId").cloned().unwrap_or_else(|| {
            p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()
        });
        out.push(avd_from(name, p.clone(), None));
    }
    out
}

/// Every emulator has a `config.ini` that names its hardware or its image.
fn is_avd(dir: &Path) -> bool {
    let conf = kv(&fs::read_to_string(dir.join("config.ini")).unwrap_or_default());
    conf.keys().any(|k| k.starts_with("hw.") || k.starts_with("image.sysdir") || k == "AvdId" || k == "abi.type")
}

fn avd_from(name: String, dir: PathBuf, ini: Option<PathBuf>) -> Avd {
    let conf = kv(&fs::read_to_string(dir.join("config.ini")).unwrap_or_default());
    Avd {
        display: conf.get("avd.ini.displayname").cloned().unwrap_or_else(|| name.clone()),
        image: conf
            .get("image.sysdir.1")
            .map(|s| s.trim_end_matches('/').to_string()),
        name,
        dir,
        ini,
    }
}

/// The pid of an emulator running this AVD, from its command line or its lock file.
fn avd_running(ctx: &Ctx, a: &Avd) -> Result<Option<i32>, String> {
    let lock = fs::read_to_string(a.dir.join("hardware-qemu.ini.lock")).unwrap_or_default();
    if let Ok(pid) = lock.trim_matches(|c: char| c == '\0' || c.is_whitespace()).parse::<i32>() {
        if pid > 0 && pid_alive(pid) {
            return Ok(Some(pid));
        }
    }
    let procs = ctx.procs.as_ref().map_err(Clone::clone)?;
    let at = format!("@{}", a.name);
    for (pid, cmd) in procs {
        let toks: Vec<&str> = cmd.split_whitespace().collect();
        let hit = toks.windows(2).any(|w| w[0] == "-avd" && w[1] == a.name)
            || toks.iter().skip(1).any(|t| *t == at);
        if hit {
            return Ok(Some(*pid));
        }
    }
    Ok(None)
}

fn avd_item(ctx: &Ctx, a: &Avd) -> Resource {
    let mut it = item("android-avd", &a.name);
    it.name = a.display.clone();
    it.path = Some(a.dir.clone());
    it.extra_paths = a.ini.clone().into_iter().collect();
    let mut probe: Vec<PathBuf> = fs::read_dir(&a.dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| !p.to_string_lossy().ends_with(".lock"))
        .collect();
    probe.push(a.dir.join("snapshots"));
    it.last_used = newest_mtime(probe.iter().map(PathBuf::as_path));
    match avd_running(ctx, a) {
        Ok(Some(pid)) => it.holdings.push(Fact::new("emulator_running", &[("pid", pid.to_string())])),
        Ok(None) => {}
        Err(_) => it.holdings.push(f("procs_unknown")),
    }
    it.holdings.extend(ctx.recent(it.last_used));
    it.looked_at(&["device_running", "recent"]);
    it.loses.push(f("avd_data"));
    it.comes_back = f("cb_avd");
    if let Some(img) = &a.image {
        it.facts.push(Fact::new("avd_image", &[("image", img.clone())]));
    }
    crate::caches::trash(ctx.cfg, &mut it);
    it.fingerprint = format!("{:?}", it.last_used);
    it
}

fn images(ctx: &Ctx, sdk: &Path, avds: &[Avd]) -> Vec<(Resource, Option<PathBuf>)> {
    let mut out = Vec::new();
    let root = sdk.join("system-images");
    let dirs = |p: &Path| -> Vec<PathBuf> {
        let mut v: Vec<PathBuf> = fs::read_dir(p)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.is_dir())
            .collect();
        v.sort();
        v
    };
    for api in dirs(&root) {
        for tag in dirs(&api) {
            for abi in dirs(&tag) {
                if !abi.join("package.xml").is_file() && !abi.join("source.properties").is_file() {
                    continue;
                }
                let name = |p: &Path| p.file_name().unwrap_or_default().to_string_lossy().into_owned();
                let (a, t, b) = (name(&api), name(&tag), name(&abi));
                let pkg = format!("system-images;{a};{t};{b}");
                let rel = format!("system-images/{a}/{t}/{b}");
                let mut it = item("android-image", &pkg);
                it.name = format!("{a} {t} {b}");
                it.path = Some(abi.clone());
                let users: Vec<String> = avds
                    .iter()
                    .filter(|v| v.image.as_deref() == Some(rel.as_str()))
                    .map(|v| v.display.clone())
                    .collect();
                if !users.is_empty() {
                    it.holdings.push(Fact::new("used_by_avds", &[("names", users.join(", "))]));
                }
                // Installed lately is wanted lately, as for every other downloaded tool.
                it.last_used = crate::util::newest_mtime([abi.as_path()]);
                it.holdings.extend(crate::caches::recent(ctx.now, it.last_used, ctx.cfg.tool_days, "installed_recent"));
                it.looked_at(&["recent", "device_needed"]);
                it.loses.push(f("downloaded_only"));
                it.comes_back = Fact::new("cb_android_image", &[("pkg", pkg.clone())]);
                if cfg!(target_arch = "aarch64") && b.starts_with("x86") {
                    it.facts.push(f("image_x86"));
                }
                crate::caches::trash(ctx.cfg, &mut it);
                it.fingerprint = users.join(",");
                out.push((it, Some(abi)));
            }
        }
    }
    out
}

// ---------- VMs ----------

fn vms(tool: &str, dir: &Path) -> Vec<(Resource, Option<PathBuf>)> {
    let label = match tool {
        "colima" => "Colima",
        "lima" => "Lima",
        "docker-desktop" => "Docker Desktop",
        "orbstack" => "OrbStack",
        "podman" => "Podman",
        "parallels" => "Parallels",
        "utm" => "UTM",
        other => other,
    };
    // A whole computer, one bundle each, rather than a disk for containers.
    let bundles: &[&str] = match tool {
        "parallels" => &["pvm", "macvm"],
        "utm" => &["utm"],
        _ => &[],
    };
    let mut targets: Vec<(String, PathBuf)> = Vec::new();
    if !bundles.is_empty() {
        for e in fs::read_dir(dir).into_iter().flatten().flatten() {
            let p = e.path();
            let ours = p.extension().and_then(|x| x.to_str()).is_some_and(|x| bundles.contains(&x));
            if ours && p.is_dir() {
                targets.push((p.file_stem().unwrap_or_default().to_string_lossy().into_owned(), p));
            }
        }
        targets.sort();
    } else if matches!(tool, "colima" | "lima" | "podman") {
        for e in fs::read_dir(dir).into_iter().flatten().flatten() {
            let n = e.file_name().to_string_lossy().into_owned();
            if e.path().is_dir() && !n.starts_with('_') && !n.starts_with('.') {
                targets.push((n, e.path()));
            }
        }
        targets.sort();
    } else {
        targets.push((String::new(), dir.to_path_buf()));
    }
    targets
        .into_iter()
        .map(|(inst, p)| {
            let mut it = item("vm", &format!("{tool}:{inst}"));
            it.name = if inst.is_empty() { label.to_string() } else { format!("{label} ({inst})") };
            it.path = Some(p.clone());
            it.method = crate::model::Method::None;
            let (why, loses) = if bundles.is_empty() {
                ("vm_report_only", "vm_everything")
            } else {
                ("vm_computer_report_only", "vm_computer")
            };
            it.holdings.push(Fact::new(why, &[("tool", label.to_string())]));
            it.loses.push(f(loses));
            it.comes_back = f("cb_none");
            it.facts.push(Fact::new("vm_shrink", &[("tool", tool.to_string())]));
            (it, Some(p))
        })
        .collect()
}

// ---------- Words ----------

/// A fact in English, for the CLI and the MCP server. The page has its own dictionary.
pub fn fact_en(x: &Fact) -> String {
    if let Some(s) = crate::provider::words(x) {
        return s;
    }
    let a = |k: &str| x.args.get(k).cloned().unwrap_or_default();
    match x.code.as_str() {
        "booted" => format!("the simulator is running ({})", a("state")),
        "emulator_running" => format!("the emulator is running (pid {})", a("pid")),
        "recent" => format!(
            "used {} day(s) ago; anything used in the last {} days is kept",
            a("days"),
            a("limit")
        ),
        "model_recent" => format!(
            "downloaded, or last known to be read, {} day(s) ago; a model is kept for {} days",
            a("days"),
            a("limit")
        ),
        "device_yours" => "it holds apps or pictures someone put in it, and deleting a simulator can't be undone".into(),
        "device_unread" => "couldn't read which apps or pictures it holds".into(),
        "devices_unread" => format!("couldn't read which apps or pictures simulators on it hold: {}", a("names")),
        "used_by_avds" => format!("emulators boot from it: {}", a("names")),
        "devices_booted" => format!("simulators on it are running: {}", a("names")),
        "devices_with_apps" => format!("simulators on it have apps installed: {}", a("names")),
        "not_deletable" => "simctl says it can't be deleted (it comes with Xcode)".into(),
        "no_trash" => "there is no Trash folder to move it to".into(),
        "not_here" => "sparekit doesn't remove or stop this kind on this system yet: it only shows it".into(),
        "downloaded_only" => "nothing of yours: only downloaded files".into(),
        "frees_nothing" => "removing it frees nothing: all of it is shared with files that stay (hard links or clones)".into(),
        "frees_little" => format!("removing it frees only {}: the rest is shared with files that stay", a("bytes")),
        "reach_kept" => format!("{} inside it is kept, and removing this would remove it", a("path")),
        "reach_off" => format!("{} inside it is of {}, which you turned off, and removing this would remove it", a("path"), a("kind")),
        "kind_off" => format!("you turned off {} in your settings", a("kind")),
        "reach_unknown" => format!("{} inside it couldn't be checked, and removing this would remove it", a("path")),
        "cb_none" => "nothing brings it back".into(),
        "temp_session_open" => format!("its {} session is running", a("agent")),
        "temp_in_use" => format!("{} (pid {}) is working in it", a("command"), a("pid")),
        "temp_unknown" => "couldn't read all of it, so its last change isn't known".into(),
        "repo_recent" => format!(
            "its repo was worked on {} day(s) ago; build folders of repos worked on in the last {} days are kept",
            a("days"),
            a("limit")
        ),
        "wt_in_use" => format!("{} (pid {}) is using its worktree", a("command"), a("pid")),
        "wt_session_recent" => format!(
            "the open session \"{}\" of its worktree was active {} day(s) ago; it has to be quiet for {} days",
            a("session"),
            a("days"),
            a("limit")
        ),
        "wt_recent" => format!(
            "it or its worktree was worked on {} day(s) ago; it has to be quiet for {} days",
            a("days"),
            a("limit")
        ),
        "nested_repo" => "there's a git repo inside it, which may hold commits".into(),
        "wt_changes_stay" => format!("the worktree's {} uncommitted or untracked change(s) stay", a("n")),
        "wt_session_stays" => format!("the open session \"{}\" stays, and has to build or install again", a("session")),
        "not_ignored" => "git doesn't ignore it, so it may not be build output".into(),
        "release_files" => format!(
            "holds {} finished package(s), which a rebuild doesn't bring back the same ({}); move them out to free it",
            a("n"),
            a("names")
        ),
        "unread_desktop" if a("how") == "version" => format!(
            "the Claude desktop app's worktree registry is in a format sparekit doesn't read (version {}), so it can't tell whether a session there uses this worktree",
            a("v")
        ),
        "unread_desktop" => format!("{}'s worktree registry couldn't be read, so sparekit can't tell whether a session there uses this worktree", a("agent")),
        "unread_chat" if a("how") == "version" => format!(
            "{} keeps its conversations in a format sparekit doesn't read, so it can't tell whether one of them uses this worktree",
            a("agent")
        ),
        "unread_chat" => format!(
            "{}'s conversation list couldn't be read, so sparekit can't tell whether a conversation there uses this worktree",
            a("agent")
        ),
        "unread_sessions" => format!("the list of running {} sessions couldn't be read, so sparekit can't tell whether one of them uses this worktree", a("agent")),
        "wt_ignored_unlisted" => "couldn't list its git-ignored files, which removing it deletes".into(),
        "wt_build_unreadable" => format!("couldn't read all of {}, which may hold files no build brings back", a("dir")),
        "kept_by_you" => format!("your settings always keep {}", a("path")),
        "evidence_unread" => format!("a check that has to be done before removing it wasn't: {}", a("q")),
        "claimed" => format!("{} says it is using {}", a("by"), a("path")),
        "unread_claim" => format!("the claim file {} couldn't be read, and it may name this", a("file")),
        "tree_dirty_unknown" => "couldn't check for uncommitted changes".into(),
        "tree_dirty" => format!("{} uncommitted or untracked change(s)", a("n")),
        "tree_proc_claude" if !a("s").is_empty() => format!("{} session \"{}\" is running in it (pid {})", a("agent"), a("s"), a("pid")),
        "tree_proc_open" => format!("{} (pid {}) has files in it open", a("cmd"), a("pid")),
        "tree_proc" | "tree_proc_claude" | "tree_proc_desktop" => format!("{} (pid {}) is working inside it", a("cmd"), a("pid")),
        "tree_procs_unknown" => "couldn't check which processes are working inside it".into(),
        "tree_held_recent" => format!(
            "touched {} day(s) ago; no host record says whether a session still uses it, so anything under {} days counts as held",
            a("d"),
            a("limit")
        ),
        c if c.starts_with("tree_held_") || c.starts_with("tree_quiet_") => {
            let who = c.trim_start_matches("tree_held_").trim_start_matches("tree_quiet_").trim_end_matches("_nodays");
            let ago = if x.args.contains_key("d") { format!(", last active {} day(s) ago", a("d")) } else { String::new() };
            match who {
                "desktop" => format!("leased by the open {} session \"{}\"{ago}", a("agent"), a("s")),
                _ => format!("the open {} conversation \"{}\" works in it{ago}", a("agent"), a("s")),
            }
        }
        "tree_locked" => "locked in git".into(),
        "tree_locked_reason" => format!("locked in git: {}", a("r")),
        "tree_detached" => "detached HEAD with commits that may be on no branch".into(),
        "tree_no_head" => "no HEAD commit".into(),
        "tree_ignored" => format!(
            "git-ignored files that aren't build output, over {}, too large to keep a copy of, and no build brings them back: {}",
            a("limit"),
            a("names")
        ),
        "tree_release" => format!(
            "{} finished package(s) in its build folders, which a rebuild doesn't bring back the same ({}); move them out first",
            a("n"),
            a("names")
        ),
        "tree_release_unknown" => "couldn't read all of its build folders, which may hold finished packages".into(),
        "release_files_unknown" => "couldn't read all of it, and it may hold finished packages".into(),
        "tracked_files" => "git tracks files in it, so it isn't only build output".into(),
        "newest_support" => format!("the newest {} device support: the device you use needs it", a("platform")),
        "cache_report_only" => format!("sparekit doesn't remove caches: only {} itself knows what it is using", a("tool")),
        "build_output" => format!("build output only ({}); your files stay", a("name")),
        "cb_build" => a("how"),
        "procs_unknown" => "couldn't check whether the emulator is running".into(),
        "procs_in_repo" => format!("{} (pid {}) is working in its repo", a("command"), a("pid")),
        "procs_unknown_repo" => "couldn't check which processes work in its repo".into(),
        "proc_cwd" => format!("started in {}", tilde(Path::new(&a("path")))),
        "model_open" => format!("{} (pid {}) has it open", a("command"), a("pid")),
        "open_unknown" => "couldn't check whether a process has it open".into(),
        "files_open" => format!("{} (pid {}) is using files in it", a("command"), a("pid")),
        "age_unknown" => "couldn't tell when it was last used".into(),
        "other_disk" => "it is on another disk than the Trash, so it can't be moved there".into(),
        "build_local_files" => format!("holds {} file(s) no build makes ({}); move them out to free it", a("n"), a("names")),
        "build_unread_unknown" => "couldn't read all of it, and it may hold files no build makes".into(),
        "wt_nested_repo" => format!("there's a git repo inside {}, which may hold commits", a("dir")),
        "wt_session_unread" => format!("the file of the {} session that holds it couldn't be read, so sparekit can't tell whether the session is open", a("agent")),
        "temp_session_idle" => format!("its {} session is open in the desktop app; archive it to free this", a("agent")),
        "temp_sessions_unknown" => format!("a record of {} sessions couldn't be read, so sparekit can't tell whether this one is open", a("agent")),
        "hf_layout" => "Hugging Face's shared files are in a layout sparekit doesn't know".into(),
        "model_imported" => "sparekit can't tell a model you downloaded from one you converted or trained yourself, and LM Studio keeps both in the same place".into(),
        "installed_recent" => format!("installed {} day(s) ago; anything from the last {} days is kept", a("days"), a("limit")),
        "version_used" => format!("needed by {}", a("names")),
        "version_default" => format!("the version {} uses", a("tool")),
        "version_unclear" => format!("couldn't tell which version {} uses when nothing asks for one", a("tool")),
        "version_globals" => format!("npm packages were installed globally in it, and go with it: {}", a("names")),
        "sdk_unclear" => format!("couldn't tell which version of it these projects build with: {}", a("names")),
        "version_newest" => "the newest version you have".into(),
        "ndk_unclear" => format!("these projects build native code without naming a version, so it may be theirs: {}", a("names")),
        "playwright_used" => "a Playwright install on this machine needs it".into(),
        "playwright_unclear" => "couldn't tell which browsers the Playwright installs here need".into(),
        "rust_default" => "your default toolchain".into(),
        "rust_no_default" => "rustup has no default toolchain set, so it may be the one in use".into(),
        "no_rustup" => "rustup isn't there to remove it".into(),
        "vm_shrink" => match a("tool").as_str() {
            "colima" => "to shrink it yourself: `docker system prune` frees space inside it; `colima delete` removes the VM and all in it".into(),
            "docker-desktop" => "to shrink it yourself: `docker system prune`, or Docker Desktop → Troubleshoot".into(),
            "parallels" => "to shrink it yourself: Parallels Desktop → File → Free Up Disk Space; deleting old snapshots helps too".into(),
            "utm" => "to shrink it yourself: shut it down, then UTM → the machine's settings → its drive → Reclaim Space".into(),
            _ => "to shrink it yourself: prune images and containers inside it with its own tool".into(),
        },
        _ => page_en(x).unwrap_or_else(|| x.code.clone()),
    }
}

/// A fact in the page's English words, `{name}` filled from its values: for codes only
/// the page words, such as what a kind can't bring back.
fn page_en(x: &Fact) -> Option<String> {
    let en = crate::words::all().iter().find(|w| w.lang == "en")?;
    let mut s = en.page.get(&format!("f_{}", x.code))?.as_str()?.to_string();
    for (k, v) in &x.args {
        s = s.replace(&format!("{{{k}}}"), v);
    }
    Some(s)
}

pub fn kind_en(kind: &str) -> &'static str {
    crate::provider::kind(kind).map(|k| k.name).unwrap_or("item")
}

/// How removal is done, in English.
pub fn method_en(it: &Resource) -> String {
    match it.method.as_str() {
        "simctl-delete" => format!("xcrun simctl delete {}", it.key),
        "simctl-runtime-delete" => format!("xcrun simctl runtime delete {}", it.key),
        "trash" if it.facts.iter().any(|f| f.code == "held_note") => "held by sparekit".into(),
        "trash" => "moved to the Trash".into(),
        "rustup-uninstall" => format!("rustup toolchain uninstall {}", it.key),
        _ => "sparekit doesn't remove it".into(),
    }
}

/// Plain-language account of one item from the last scan.
pub fn explain_item(it: &Resource) -> String {
    let mut s = String::new();
    let mut line = |x: String| {
        s.push_str(&x);
        s.push('\n');
    };
    line(format!("{}  {} ({})", it.id, it.name, kind_en(&it.kind)));
    if let Some(p) = &it.path {
        line(format!("  path:    {}", tilde(p)));
    }
    if let Some(n) = it.size_bytes {
        line(format!("  size:    {}{}", human(n), frees_en(it.size_bytes, it.frees_bytes)));
    }
    if let Some(t) = it.last_used {
        line(format!("  used:    {}", crate::util::iso(t)));
    }
    for x in &it.facts {
        line(format!("  note:    {}", fact_en(x)));
    }
    if !it.users.is_empty() {
        line("  depends on its checkout:".into());
        if let Some(m) = crate::holders::mixed_en(&it.users) {
            line(format!("    {m}"));
        }
        for h in &it.users {
            line(format!("    - {}", crate::holders::en(h)));
        }
    }
    if it.removable {
        line("  verdict: removable.".into());
        for l in item_summary(it).lines() {
            line(format!("  {l}"));
        }
    } else {
        line("  verdict: kept, because:".into());
        for b in &it.holdings {
            line(format!("    - {}", fact_en(b)));
        }
        for l in &it.loses {
            line(format!("  removing it would lose: {}", fact_en(l)));
        }
    }
    if let Some(k) = crate::provider::kind(&it.kind) {
        line(format!("  action:  {}", k.action.as_str()));
    }
    if !it.evidence.is_empty() {
        line("  every check, and its answer:".into());
        for c in crate::said::checks(it) {
            line(format!("    - {c}"));
        }
    }
    s
}

/// What removing `it` deletes, how, and what it costs. Every confirmation shows this.
pub fn item_summary(it: &Resource) -> String {
    let mut out = Vec::new();
    out.push(format!(
        "Deletes {} {}{} ({}).",
        kind_en(&it.kind),
        it.name,
        it.size_bytes.map(|n| format!(", {}{}", human(n), frees_en(it.size_bytes, it.frees_bytes))).unwrap_or_default(),
        method_en(it)
    ));
    if let (Some(p), "trash") = (&it.path, it.method.as_str()) {
        out.push(format!("From {}.", tilde(p)));
    }
    for l in &it.loses {
        out.push(format!("Loses: {}.", fact_en(l)));
    }
    out.push(format!("Comes back: {}.", fact_en(&it.comes_back)));
    if !it.gone.is_empty() {
        out.push(format!("Can't come back: {}.", it.gone.iter().map(fact_en).collect::<Vec<_>>().join("; ")));
    }
    if let Some(held) = it.facts.iter().find(|f| f.code == "held_note") {
        out.push(format!("Not in a trash: {}.", fact_en(held)));
    } else if it.method == "trash" {
        out.push("The space comes back when you empty the Trash.".into());
    }
    out.join("\n")
}

/// Where each part of an item would go in the Trash, under names that aren't taken. It is
/// logged before anything moves, so a removal cut off in the middle can be put back.
pub fn trash_plan(cfg: &Config, it: &Resource) -> Result<Vec<(PathBuf, PathBuf)>, String> {
    if it.method != "trash" {
        return Ok(vec![]);
    }
    let trash = match crate::own_trash::bin(cfg).ok_or("no Trash folder")? {
        (dir, false) => dir.to_path_buf(),
        // A folder of its own for each removal, named by its time: that is what says when
        // it may be deleted.
        (dir, true) => crate::own_trash::slot(dir),
    };
    let mut plan: Vec<(PathBuf, PathBuf)> = Vec::new();
    let path = it.path.as_ref().ok_or("no path")?;
    for p in std::iter::once(path).chain(it.extra_paths.iter().filter(|x| x.exists())) {
        let name = p.file_name().ok_or("nothing to move")?.to_string_lossy().into_owned();
        let mut n = 1;
        let mut dst = trash.join(crate::platform::in_trash(&trash, &name, n));
        while fs::symlink_metadata(&dst).is_ok() || plan.iter().any(|(_, to)| *to == dst) {
            n += 1;
            dst = trash.join(crate::platform::in_trash(&trash, &name, n));
        }
        plan.push((p.clone(), dst));
    }
    Ok(plan)
}

fn to_trash(from: &Path, to: &Path) -> Result<(), String> {
    if fs::symlink_metadata(to).is_ok() {
        return Err(format!("{} appeared in the Trash just now", tilde(to)));
    }
    if let Some(slot) = to.parent().filter(|p| !p.exists()) {
        crate::own_trash::make(slot)?;
    }
    fs::rename(from, to).map_err(|e| format!("couldn't move {} to the Trash: {e}", tilde(from)))?;
    crate::platform::trashed(from, to);
    Ok(())
}

/// Run the removal for an item that passed the recheck. `plan` is from `trash_plan`.
/// Returns (from, to) for each thing moved to the Trash.
pub fn remove_one(cfg: &Config, it: &Resource, plan: &[(PathBuf, PathBuf)]) -> Result<Vec<(PathBuf, PathBuf)>, String> {
    match it.method.as_str() {
        "simctl-delete" | "simctl-runtime-delete" => {
            let cmd = cfg.simctl.as_ref().ok_or("simctl isn't available")?;
            let args: Vec<&str> = if it.method == "simctl-delete" {
                vec!["delete", &it.key]
            } else {
                vec!["runtime", "delete", &it.key]
            };
            simctl(cmd, &args).map(|_| vec![])
        }
        "rustup-uninstall" => {
            let cmd = cfg.rustup.as_ref().ok_or("rustup isn't available")?;
            crate::tools::uninstall_toolchain(cmd, &it.key).map(|_| vec![])
        }
        "trash" => {
            let path = it.path.as_ref().ok_or("no path")?;
            // Moving a build folder out of a worktree isn't work on the worktree: leave its
            // folder's date alone, or the next one in it would be kept as just touched.
            let parent = path.parent().filter(|_| it.in_worktree.is_some());
            let dated = parent.and_then(|p| Some((p, fs::metadata(p).ok()?.modified().ok()?)));
            let mut moved: Vec<(PathBuf, PathBuf)> = Vec::new();
            for (from, to) in plan {
                if let Err(e) = to_trash(from, to) {
                    // All of it or none of it.
                    for (from, to) in moved.iter().rev() {
                        if fs::rename(to, from).is_ok() {
                            crate::platform::untrashed(to);
                        }
                    }
                    return Err(e);
                }
                moved.push((from.clone(), to.clone()));
            }
            if let Some((p, t)) = dated {
                let _ = fs::File::open(p).and_then(|d| d.set_modified(t));
            }
            Ok(moved)
        }
        _ => Err("sparekit doesn't remove this kind".into()),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn runtime_names() {
        let r = "com.apple.CoreSimulator.SimRuntime.";
        assert_eq!(super::runtime_name(&format!("{r}iOS-27-2")), "iOS 27.2");
        assert_eq!(super::runtime_name(&format!("{r}iOS-27-2-iPhone19-4")), "iOS 27.2 (iPhone19-4)");
        assert_eq!(super::runtime_name(&format!("{r}watchOS-11-0")), "watchOS 11.0");
        assert_eq!(super::platform_of(&format!("{r}xrOS-2-0")), "xrOS");
    }
}
