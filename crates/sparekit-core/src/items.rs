//! Simulators, emulators, the images and runtimes they boot from, and VMs.
//!
//! What may be removed, and how:
//! - iOS simulators (`simctl delete`) and Android emulators (to the Trash): only when not
//!   running and not used in the last N days. They hold apps and data, and the cost says so.
//! - Simulator runtimes (`simctl runtime delete`) and Android system images (to the Trash):
//!   downloads. A runtime is kept while a simulator on it is running, has apps, or it was
//!   used recently; an image is kept while an emulator uses it.
//! - VMs (Colima, Lima, Docker Desktop, OrbStack, Podman, Parallels, UTM): shown, never removed. Their disk
//!   holds every image, container and volume, and no outside look can tell what matters.

use crate::config::Config;
use crate::model::{Fact, Item, Source};
use crate::scan::frees_en;
use crate::size::{measure, measure_all, Known, Tree};
use crate::util::{human, id_for, newest_mtime, now_secs, parse_iso, pid_alive, processes, tilde};
use serde_json::Value;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

pub struct Found {
    pub items: Vec<Item>,
    pub sources: Vec<Source>,
    pub notes: Vec<String>,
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

fn item(kind: &str, key: &str) -> Item {
    Item {
        id: id_for(Path::new(&format!("{kind}:{key}"))),
        kind: kind.into(),
        key: key.into(),
        ..Default::default()
    }
}

/// Everything every provider finds, measured when `cfg.measure_size`. `worktrees` are the
/// ones this scan judged: a provider that needs them reads them from there.
pub fn discover(cfg: &Config, known: &Known, worktrees: &[crate::model::Worktree]) -> Found {
    let mut look = crate::provider::Look::new(cfg, worktrees);
    let found = crate::provider::discover_all(&mut look);
    let procs = look.procs.clone();
    finish(cfg, known, found, look.sources, look.notes, &procs)
}

/// Simulators, emulators, the images and runtimes they boot from, and VMs.
pub const DEVICES: crate::provider::Provider = crate::provider::Provider {
    id: "devices",
    kinds: &[
        crate::provider::vendor("sim-device", &["use", "recent", "needed"]),
        crate::provider::vendor("sim-runtime", &["use", "recent", "needed"]),
        crate::provider::trash("android-avd", &["use", "recent"]),
        crate::provider::trash("android-image", &["recent", "needed"]),
        crate::provider::show("vm"),
    ],
    needs: &[],
    on: |cfg| cfg.devices,
    discover: devices,
    find: |cfg, old| {
        let mut look = crate::provider::Look::new(cfg, &[]);
        devices(&mut look).into_iter().map(|(i, _)| i).find(|i| i.id == old.id)
    },
};

fn devices(look: &mut crate::provider::Look) -> crate::provider::Found {
    let cfg = look.cfg;
    let (sources, notes) = (&mut look.sources, &mut look.notes);
    let mut say = |kind: &str, code: &str, args: &[(&str, String)], en: String| sources.push(Source::new("devices", kind, code, args, en));
    let mut found: Vec<(Item, Option<PathBuf>)> = Vec::new();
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
        say("android-image", code, &[("path", tilde(d))], format!("Android system images ({}/system-images)", place(d)));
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

fn can_go(it: &Item) -> bool {
    it.blockers.is_empty() && it.method != "none"
}

fn finish(
    cfg: &Config,
    known: &Known,
    mut found: Vec<(Item, Option<PathBuf>)>,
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
                if it.sized_at.is_some() {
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
    let mut items: Vec<Item> = found
        .into_iter()
        .map(|(i, _)| i)
        .filter(|i| !(cfg.measure_size && matches!(i.kind.as_str(), "build-dir" | "worktree-build" | "ai-model" | "ai-data" | "agent-temp" | "cache") && i.size_bytes.unwrap_or(0) < cfg.min_build_bytes))
        .collect();
    for it in &mut items {
        it.removable = it.blockers.is_empty() && it.method != "none";
    }
    items.sort_by(|a, b| b.size_bytes.cmp(&a.size_bytes).then(a.name.cmp(&b.name)));
    if let Err(e) = procs {
        notes.push(format!(
            "Couldn't list running processes ({e}), so no Android emulator is marked removable."
        ));
    }
    Found { items, sources, notes }
}

/// The item with this id as it is now, without measuring sizes. For the recheck.
pub fn find(cfg: &Config, old: &Item) -> Option<Item> {
    find_by_id(cfg, old).filter(|now| now.same(old))
}

fn find_by_id(cfg: &Config, old: &Item) -> Option<Item> {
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
    /// Pictures and videos beyond the samples every simulator comes with.
    photos: usize,
    last_used: Option<u64>,
    /// As simctl counts it; walking 100 GB of simulators on every scan is too slow.
    size: Option<u64>,
}

fn simulators(ctx: &Ctx, cmd: &[String]) -> Result<Vec<(Item, Option<PathBuf>)>, String> {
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
                devices.push(Device {
                    udid: s("udid"),
                    name: s("name"),
                    state: s("state"),
                    runtime: rt.clone(),
                    available: d.get("isAvailable").and_then(Value::as_bool).unwrap_or(false),
                    apps: sim_apps(&data),
                    photos: sim_photos(&data),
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
            it.blockers.push(Fact::new("booted", &[("state", d.state.clone())]));
        }
        it.blockers.extend(ctx.recent(d.last_used));
        // `simctl delete` is final, and only the user knows what an app in it holds.
        if !d.apps.is_empty() || d.photos > 0 {
            it.blockers.push(f("device_yours"));
            it.facts.push(Fact::new("device_hint", &[("udid", d.udid.clone())]));
        }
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
                it.blockers.push(f("not_deletable"));
            }
            let on: Vec<&Device> = devices.iter().filter(|d| d.runtime == rid).collect();
            let booted: Vec<String> =
                on.iter().filter(|d| d.state != "Shutdown").map(|d| d.name.clone()).collect();
            let with_apps: Vec<String> =
                on.iter().filter(|d| !d.apps.is_empty()).map(|d| d.name.clone()).collect();
            if !booted.is_empty() {
                it.blockers.push(Fact::new("devices_booted", &[("names", booted.join(", "))]));
            }
            if !with_apps.is_empty() {
                it.blockers.push(Fact::new(
                    "devices_with_apps",
                    &[("names", with_apps.join(", ")), ("n", with_apps.len().to_string())],
                ));
            }
            // simctl gives no date for a runtime nothing has booted on.
            it.blockers.extend(it.last_used.and_then(|t| ctx.recent(Some(t))));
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

/// The apps installed in a simulator, by bundle name.
fn sim_apps(data: &Path) -> Vec<String> {
    let mut apps = Vec::new();
    let Ok(rd) = fs::read_dir(data.join("Containers/Bundle/Application")) else { return apps };
    for e in rd.flatten() {
        for a in fs::read_dir(e.path()).into_iter().flatten().flatten() {
            let n = a.file_name().to_string_lossy().into_owned();
            if let Some(name) = n.strip_suffix(".app") {
                apps.push(name.to_string());
            }
        }
    }
    apps.sort();
    apps.dedup();
    apps
}

/// How many samples Apple puts in a new simulator's photo library.
const SAMPLE_PHOTOS: usize = 6;

fn sim_photos(data: &Path) -> usize {
    let dirs = fs::read_dir(data.join("Media/DCIM")).into_iter().flatten().flatten();
    let n: usize = dirs.map(|d| fs::read_dir(d.path()).into_iter().flatten().flatten().count()).sum();
    n.saturating_sub(SAMPLE_PHOTOS)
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

fn avd_item(ctx: &Ctx, a: &Avd) -> Item {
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
        Ok(Some(pid)) => it.blockers.push(Fact::new("emulator_running", &[("pid", pid.to_string())])),
        Ok(None) => {}
        Err(_) => it.blockers.push(f("procs_unknown")),
    }
    it.blockers.extend(ctx.recent(it.last_used));
    it.loses.push(f("avd_data"));
    it.comes_back = f("cb_avd");
    if let Some(img) = &a.image {
        it.facts.push(Fact::new("avd_image", &[("image", img.clone())]));
    }
    crate::caches::trash(ctx.cfg, &mut it);
    it.fingerprint = format!("{:?}", it.last_used);
    it
}

fn images(ctx: &Ctx, sdk: &Path, avds: &[Avd]) -> Vec<(Item, Option<PathBuf>)> {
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
                    it.blockers.push(Fact::new("used_by_avds", &[("names", users.join(", "))]));
                }
                // Installed lately is wanted lately, as for every other downloaded tool.
                it.last_used = crate::util::newest_mtime([abi.as_path()]);
                it.blockers.extend(crate::caches::recent(ctx.now, it.last_used, ctx.cfg.tool_days, "installed_recent"));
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

fn vms(tool: &str, dir: &Path) -> Vec<(Item, Option<PathBuf>)> {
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
            it.blockers.push(Fact::new(why, &[("tool", label.to_string())]));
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
    let a = |k: &str| x.args.get(k).cloned().unwrap_or_default();
    match x.code.as_str() {
        "booted" => format!("the simulator is running ({})", a("state")),
        "emulator_running" => format!("the emulator is running (pid {})", a("pid")),
        "procs_unknown" => "couldn't check whether the emulator is running".into(),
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
        "device_hint" => format!("to remove it yourself: `xcrun simctl delete {}`", a("udid")),
        "used_by_avds" => format!("emulators boot from it: {}", a("names")),
        "devices_booted" => format!("simulators on it are running: {}", a("names")),
        "devices_with_apps" => format!("simulators on it have apps installed: {}", a("names")),
        "not_deletable" => "simctl says it can't be deleted (it comes with Xcode)".into(),
        "no_trash" => "there is no Trash folder to move it to".into(),
        "vm_computer_report_only" => format!("sparekit doesn't remove virtual machines: this {} one is a whole computer, with its system, apps and files", a("tool")),
        "vm_report_only" => format!(
            "sparekit doesn't remove virtual machines: the {} disk holds every image, container and volume",
            a("tool")
        ),
        "downloaded_only" => "nothing of yours: only downloaded files".into(),
        "model_setup" => "a tool set up to use this model downloads it again, or fails until you do".into(),
        "frees_nothing" => "removing it frees nothing: all of it is shared with files that stay (hard links or clones)".into(),
        "frees_little" => format!("removing it frees only {}: the rest is shared with files that stay", a("bytes")),
        "device_apps" => format!("the simulator's apps and everything they stored: {}", a("apps")),
        "device_empty" => "the simulator's settings (it has no apps installed)".into(),
        "avd_data" => "the emulator's data: installed apps, what they stored, its snapshots".into(),
        "runtime_devices" => format!(
            "the simulators on it stop working until it is back (none has apps): {}",
            a("names")
        ),
        "vm_computer" => "the whole machine: its system, its apps and every file in it".into(),
        "vm_everything" => "every image, container and volume inside it".into(),
        "cb_device" => "Xcode can make a new simulator, but not this one's apps and data".into(),
        "cb_avd" => "Android Studio can make a new emulator, but not this one's data".into(),
        "cb_runtime" => format!(
            "Xcode → Settings → Components, or `xcodebuild -downloadPlatform {} -buildVersion {}` (a download)",
            a("platform"),
            a("version")
        ),
        "cb_android_image" => format!(
            "Android Studio's SDK Manager, or `sdkmanager \"{}\"` (a download)",
            a("pkg")
        ),
        "cb_none" => "nothing brings it back".into(),
        "cb_temp" => "nothing makes it again; sparekit restore moves it back until the Trash is emptied".into(),
        "temp_files" => format!("what {} sessions put in their scratch folder: downloads, drafts, test output", a("agent")),
        "temp_session_open" => format!("its {} session is running", a("agent")),
        "temp_session_ended" => format!("its {} session isn't running", a("agent")),
        "temp_no_session" => format!("sparekit can't tell which {} session it belongs to, so it goes by the last change inside", a("agent")),
        "temp_in_use" => format!("{} (pid {}) is working in it", a("command"), a("pid")),
        "temp_unknown" => "couldn't read all of it, so its last change isn't known".into(),
        "device_runtime" => format!("runs {}", a("runtime")),
        "device_unavailable" => "its runtime is gone, so it can't start".into(),
        "runtime_async" => "simctl can finish deleting a runtime a little later".into(),
        "avd_image" => format!("boots from {}", a("image")),
        "image_x86" => "an x86 image: it can't run on this Apple-silicon Mac".into(),
        "trash_note" => "goes to the Trash: the space comes back when you empty it".into(),
        "repo_recent" => format!(
            "its repo was worked on {} day(s) ago; build folders of repos worked on in the last {} days are kept",
            a("days"),
            a("limit")
        ),
        "procs_in_repo" => format!("{} (pid {}) is working in its repo", a("command"), a("pid")),
        "procs_unknown_repo" => "couldn't check which processes work in its repo".into(),
        "wt_in_use" => format!("{} (pid {}) is using its worktree", a("command"), a("pid")),
        "wt_in_use_unknown" => "couldn't check which processes use its worktree".into(),
        "wt_locked" => "its worktree is locked in git".into(),
        "wt_activity_unknown" => "couldn't tell when its worktree was last worked on".into(),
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
        "package_copies" => format!("holds {} downloaded package copy(ies), checked: no changes or commits of yours", a("n")),
        "build_worktree" => format!("in the worktree {}, which stays", a("path")),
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
        "unread_desktop" => "the Claude desktop app's worktree registry couldn't be read, so sparekit can't tell whether a session there uses this worktree".into(),
        "unread_chat" if a("how") == "version" => format!(
            "{} keeps its conversations in a format sparekit doesn't read, so it can't tell whether one of them uses this worktree",
            a("agent")
        ),
        "unread_chat" => format!(
            "{}'s conversation list couldn't be read, so sparekit can't tell whether a conversation there uses this worktree",
            a("agent")
        ),
        "unread_sessions" => "the list of running Claude Code sessions couldn't be read, so sparekit can't tell whether one of them uses this worktree".into(),
        "wt_ignored_unlisted" => "couldn't list its git-ignored files, which removing it deletes".into(),
        "wt_build_unreadable" => format!("couldn't read all of {}, which may hold files no build brings back", a("dir")),
        "kept_by_you" => format!("your settings always keep {}", a("path")),
        "evidence_unread" => format!("a check that has to be done before removing it wasn't: {}", a("q")),
        "claimed" => format!("{} says it is using {}", a("by"), a("path")),
        "unread_claim" => format!("the claim file {} couldn't be read, and it may name this", a("file")),
        "tree_dirty_unknown" => "couldn't check for uncommitted changes".into(),
        "tree_dirty" => format!("{} uncommitted or untracked change(s)", a("n")),
        "tree_proc_claude" if !a("s").is_empty() => format!("Claude Code session \"{}\" is running in it (pid {})", a("s"), a("pid")),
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
                "desktop" => format!("leased by the open Claude desktop session \"{}\"{ago}", a("s")),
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
        "derived_data" => "Xcode's build products, logs and index for this project".into(),
        "cache_downloads" => "downloads and build results, made again when needed".into(),
        "cb_build" => a("how"),
        "cb_derived" => "the next Xcode build (a full build and re-index)".into(),
        "cb_device_support" => "Xcode copies it again from the device when you connect it (a few minutes)".into(),
        "cb_cache" => "the next install or build brings what it needs".into(),
        "derived_workspace" => format!("for {}", a("path")),
        "derived_orphan" => format!("for {}, which is no longer there", a("path")),
        "derived_shared" => "shared by every project".into(),
        "build_repo" => format!("in {}", a("repo")),
        "cache_cmd" => format!("to clean it yourself: `{}`", a("cmd")),
        "cache_nocmd" => "its tool has no safe clean command; it refills when deleted".into(),
        "proc_self" => "sparekit itself is running under it".into(),
        "proc_agent_inside" => format!("{} (pid {}) is running under it", a("command"), a("pid")),
        "proc_young" => format!("running for {} hour(s); anything under {} hours is kept", a("hours"), a("limit")),
        "proc_window" => "its window is open".into(),
        "proc_tests" => "Xcode is building or running tests".into(),
        "proc_age_unknown" => "couldn't tell how long it has been running".into(),
        "proc_launchd_unknown" => "couldn't check whether the system runs it as a service".into(),
        "proc_tty" => "it belongs to an open terminal".into(),
        "proc_net_unknown" => "couldn't check whether anything is connected to it".into(),
        "proc_connected" => format!("{} open network connection(s)", a("n")),
        "proc_busy" => format!("it is working now ({}% CPU)", a("cpu")),
        "proc_parent" => "what started it is still running".into(),
        "proc_server_yours" => "a server people also start for themselves and leave on; only you know if it is still needed".into(),
        "session_no_record" => format!("{} keeps no record of when it last worked, so it is shown only", a("agent")),
        "session_busy" => "it is working now, or waiting for an answer".into(),
        "session_recent" => format!("quiet for {} hour(s); it can be stopped after {} hours", a("hours"), a("limit")),
        "session_running" => format!("something it was asked to run is still running: {}", a("names")),
        "session_elsewhere" => "it isn't an open session of the Claude app: close it where it was opened".into(),
        "session_unsaved" => "its conversation wasn't found on disk, so it might not come back".into(),
        "session_quiet" => format!("quiet for {} hours", a("hours")),
        "session_quiet_days" => format!("quiet for {} days", a("days")),
        "session_loses" => "timers and watches it set, and remote control until it is opened again; the conversation and the files stay".into(),
        "cb_session" => "a message to the same session in the Claude app".into(),
        "proc_orphan" => "what started it has ended".into(),
        "proc_running" => format!("running in it: {}", a("names")),
        "proc_ports" => format!("listens on port {}", a("ports")),
        "proc_count" => format!("pid {}, {} process(es) in all", a("pid"), a("n")),
        "proc_cwd" => format!("started in {}", tilde(Path::new(&a("path")))),
        "proc_state" => "what it holds in memory; files on disk stay".into(),
        "proc_device_state" => "what its open apps haven't saved; the device and its data stay".into(),
        "cb_proc" => "the command that started it".into(),
        "cb_proc_device" => "starting it again from Android Studio or Xcode".into(),
        "model_open" => format!("{} (pid {}) has it open", a("command"), a("pid")),
        "open_unknown" => "couldn't check whether a process has it open".into(),
        "files_open" => format!("{} (pid {}) is using files in it", a("command"), a("pid")),
        "age_unknown" => "couldn't tell when it was last used".into(),
        "other_disk" => "it is on another disk than the Trash, so it can't be moved there".into(),
        "build_local_files" => format!("holds {} file(s) no build makes ({}); move them out to free it", a("n"), a("names")),
        "build_unread_unknown" => "couldn't read all of it, and it may hold files no build makes".into(),
        "wt_nested_repo" => format!("there's a git repo inside {}, which may hold commits", a("dir")),
        "wt_session_unread" => "the file of the Claude desktop session that holds it couldn't be read, so sparekit can't tell whether the session is open".into(),
        "temp_session_idle" => format!("its {} session is open in the desktop app; archive it to free this", a("agent")),
        "temp_sessions_unknown" => format!("a record of {} sessions couldn't be read, so sparekit can't tell whether this one is open", a("agent")),
        "hf_layout" => "Hugging Face's shared files are in a layout sparekit doesn't know".into(),
        "model_from" => format!("downloaded by {}", a("tool")),
        "model_shared" => format!("{} of its files are used by other models too, and stay", a("n")),
        "model_imported" => "sparekit can't tell a model you downloaded from one you converted or trained yourself, and LM Studio keeps both in the same place".into(),
        "cb_hf" => format!("the next program that asks for it downloads it, or `hf download {}`", a("repo")),
        "cb_lms" => format!("a download in LM Studio: {}", a("repo")),
        "cb_model_file" => format!("{} downloads it the next time it's used", a("tool")),
        "cb_ollama" => "`ollama pull <model>` (a download)".into(),
        "ai_report_only" => format!("sparekit doesn't remove {}'s data", a("tool")),
        "ai_chats" => "your conversations, which nothing brings back".into(),
        "ai_app_data" => "the app's own data: it can hold conversations, settings and sign-ins".into(),
        "ai_hint_claude" => "Claude Code deletes old conversations by itself, after the days set by `cleanupPeriodDays` in its settings".into(),
        "ai_hint_ollama" => "to remove one yourself: `ollama list`, then `ollama rm <model>`".into(),
        "installed_recent" => format!("installed {} day(s) ago; anything from the last {} days is kept", a("days"), a("limit")),
        "version_used" => format!("needed by {}", a("names")),
        "version_default" => format!("the version {} uses", a("tool")),
        "version_unclear" => format!("couldn't tell which version {} uses when nothing asks for one", a("tool")),
        "version_globals" => format!("npm packages were installed globally in it, and go with it: {}", a("names")),
        "sdk_unclear" => format!("couldn't tell which version of it these projects build with: {}", a("names")),
        "python_report_only" => "sparekit doesn't remove Python versions: virtual environments anywhere on the disk may be built on one".into(),
        "backup_report_only" => "sparekit doesn't remove backups: it may be the only copy of what was on the device".into(),
        "backup_data" => "everything the device had when it was backed up".into(),
        "cb_gradle_dist" => "the Gradle wrapper of a project that asks for it (a download)".into(),
        "cb_sdk_part" => format!("the next Android build that needs it, or `sdkmanager \"{}\"` (a download)", a("part")),
        "cb_node" => format!("`{} install {}` (a download)", a("tool"), a("version")),
        "cb_claude" => format!("`claude install {}` (a download)", a("version")),
        "version_newest" => "the newest version you have".into(),
        "ndk_unclear" => format!("these projects build native code without naming a version, so it may be theirs: {}", a("names")),
        "playwright_used" => "a Playwright install on this machine needs it".into(),
        "playwright_unclear" => "couldn't tell which browsers the Playwright installs here need".into(),
        "rust_default" => "your default toolchain".into(),
        "rust_no_default" => "rustup has no default toolchain set, so it may be the one in use".into(),
        "no_rustup" => "rustup isn't there to remove it".into(),
        "cb_ndk" => format!("Android Studio's SDK Manager, or `sdkmanager \"ndk;{}\"` (a download)", a("version")),
        "cb_playwright" => "`npx playwright install` in the project that needs it (a download)".into(),
        "cb_rust" => format!("`rustup toolchain install {}` (a download)", a("name")),
        "archive_report_only" => "sparekit doesn't remove archives: a shipped build's crash reports can't be read without its archive".into(),
        "archive_symbols" => "the built app and its debug symbols (dSYM)".into(),
        "archive_uploaded" => "it was uploaded to App Store Connect".into(),
        "archive_hint" => "to remove it yourself: Xcode → Window → Organizer".into(),
        "vm_shrink" => match a("tool").as_str() {
            "colima" => "to shrink it yourself: `docker system prune` frees space inside it; `colima delete` removes the VM and all in it".into(),
            "docker-desktop" => "to shrink it yourself: `docker system prune`, or Docker Desktop → Troubleshoot".into(),
            "parallels" => "to shrink it yourself: Parallels Desktop → File → Free Up Disk Space; deleting old snapshots helps too".into(),
            "utm" => "to shrink it yourself: shut it down, then UTM → the machine's settings → its drive → Reclaim Space".into(),
            _ => "to shrink it yourself: prune images and containers inside it with its own tool".into(),
        },
        other => other.to_string(),
    }
}

/// What kind of thing it is, in English.
/// Every kind of thing sparekit lists, and its name. The page explains each one.
pub const KINDS: &[(&str, &str)] = &[
    ("sim-device", "iOS simulator"),
    ("sim-runtime", "simulator runtime"),
    ("android-avd", "Android emulator"),
    ("android-image", "Android system image"),
    ("vm", "virtual machine"),
    ("worktree", "worktree"),
    ("xcode-derived", "Xcode DerivedData"),
    ("xcode-device-support", "Xcode device support"),
    ("build-dir", "build folder"),
    ("worktree-build", "build folder of a worktree"),
    ("cache", "tool's cache"),
    ("proc-emulator", "Android emulator"),
    ("proc-simulator", "iOS simulator"),
    ("proc-dev", "dev server"),
    ("proc-mcp", "MCP server"),
    ("proc-shell", "agent's shell"),
    ("proc-session", "agent session"),
    ("ai-model", "AI model"),
    ("ai-data", "agent data"),
    ("agent-temp", "agent scratch folder"),
    ("android-ndk", "Android NDK"),
    ("playwright-browser", "Playwright browser"),
    ("rust-toolchain", "Rust toolchain"),
    ("xcode-archive", "Xcode archive"),
    ("gradle-dist", "Gradle distribution"),
    ("android-sdk-part", "part of the Android SDK"),
    ("node-version", "Node version"),
    ("python-version", "Python version"),
    ("claude-version", "Claude Code version"),
    ("ios-backup", "iPhone or iPad backup"),
];

pub fn kind_en(kind: &str) -> &'static str {
    KINDS.iter().find(|k| k.0 == kind).map(|k| k.1).unwrap_or("item")
}

/// How removal is done, in English.
pub fn method_en(it: &Item) -> String {
    match it.method.as_str() {
        "simctl-delete" => format!("xcrun simctl delete {}", it.key),
        "simctl-runtime-delete" => format!("xcrun simctl runtime delete {}", it.key),
        "trash" => "moved to the Trash".into(),
        "rustup-uninstall" => format!("rustup toolchain uninstall {}", it.key),
        _ => "sparekit doesn't remove it".into(),
    }
}

/// Plain-language account of one item from the last scan.
pub fn explain_item(it: &Item) -> String {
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
    if !it.holders.is_empty() {
        line("  depends on its checkout:".into());
        if let Some(m) = crate::holders::mixed_en(&it.holders) {
            line(format!("    {m}"));
        }
        for h in &it.holders {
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
        for b in &it.blockers {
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
        line("  checked:".into());
        for c in &it.evidence {
            line(format!("    - {}", crate::evidence::en(c)));
        }
    }
    s
}

/// What removing `it` deletes, how, and what it costs. Every confirmation shows this.
pub fn item_summary(it: &Item) -> String {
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
    if it.method == "trash" {
        out.push("The space comes back when you empty the Trash.".into());
    }
    out.join("\n")
}

/// Where each part of an item would go in the Trash, under names that aren't taken. It is
/// logged before anything moves, so a removal cut off in the middle can be put back.
pub fn trash_plan(cfg: &Config, it: &Item) -> Result<Vec<(PathBuf, PathBuf)>, String> {
    if it.method != "trash" {
        return Ok(vec![]);
    }
    let trash = cfg.trash_dir.as_ref().filter(|d| d.is_dir()).ok_or("no Trash folder")?;
    let mut plan: Vec<(PathBuf, PathBuf)> = Vec::new();
    let path = it.path.as_ref().ok_or("no path")?;
    for p in std::iter::once(path).chain(it.extra_paths.iter().filter(|x| x.exists())) {
        let name = p.file_name().ok_or("nothing to move")?.to_string_lossy().into_owned();
        let mut dst = trash.join(&name);
        let mut n = 1;
        while fs::symlink_metadata(&dst).is_ok() || plan.iter().any(|(_, to)| *to == dst) {
            n += 1;
            dst = trash.join(format!("{name} {n}"));
        }
        plan.push((p.clone(), dst));
    }
    Ok(plan)
}

fn to_trash(from: &Path, to: &Path) -> Result<(), String> {
    if fs::symlink_metadata(to).is_ok() {
        return Err(format!("{} appeared in the Trash just now", tilde(to)));
    }
    fs::rename(from, to).map_err(|e| format!("couldn't move {} to the Trash: {e}", tilde(from)))
}

/// Run the removal for an item that passed the recheck. `plan` is from `trash_plan`.
/// Returns (from, to) for each thing moved to the Trash.
pub fn remove_one(cfg: &Config, it: &Item, plan: &[(PathBuf, PathBuf)]) -> Result<Vec<(PathBuf, PathBuf)>, String> {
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
                        let _ = fs::rename(to, from);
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
