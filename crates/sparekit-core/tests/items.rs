//! Simulators, emulators, runtimes, images and VMs. Every test builds a fake Android SDK,
//! a fake AVD folder, a fake Trash and a fake `simctl` (a shell script that reads JSON
//! from the temp dir and records what it was asked to delete). Nothing real is touched.
//!
//! Unix only until stage 9.5 (Android) opens on Windows: its scenes are built with Unix file
//! modes, links or `sh`, and remove what no method removes there yet.

#![cfg(unix)]

use sparekit_core::{remove, scan, Config, Resource, ScanReport};
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use tempfile::TempDir;

struct Fx {
    _tmp: TempDir,
    base: PathBuf,
    cfg: Config,
}

const IMG_USED: &str = "system-images/android-35/google_apis/arm64-v8a";
const IMG_FREE: &str = "system-images/android-36/google_apis/x86_64";

fn fx() -> Fx {
    let tmp = tempfile::tempdir().unwrap();
    let base = fs::canonicalize(tmp.path()).unwrap();
    for d in ["root", "trash", "sdk", "avd", "sim"] {
        fs::create_dir_all(base.join(d)).unwrap();
    }
    for img in [IMG_USED, IMG_FREE] {
        let d = base.join("sdk").join(img);
        fs::create_dir_all(&d).unwrap();
        fs::write(d.join("package.xml"), "<x/>").unwrap();
        fs::write(d.join("system.img"), vec![7u8; 64 * 1024]).unwrap();
    }
    // An empty leftover folder with no package: not an image.
    fs::create_dir_all(base.join("sdk/system-images/android-35/default/arm64-v8a")).unwrap();
    avd(&base, "Pixel_Test", "Pixel Test", IMG_USED);

    // A fake simctl: `list devices -j` and `runtime list -j` print files; deletes are recorded.
    let sim = base.join("sim");
    fs::write(sim.join("devices.json"), r#"{"devices":{}}"#).unwrap();
    fs::write(sim.join("runtimes.json"), "{}").unwrap();
    let script = sim.join("simctl");
    fs::write(
        &script,
        format!(
            "#!/bin/sh\nS='{}'\ncase \"$1 $2\" in\n  'list devices') cat \"$S/devices.json\" ;;\n  'runtime list') cat \"$S/runtimes.json\" ;;\n  *) echo \"$@\" >> \"$S/calls\" ;;\nesac\n",
            sim.display()
        ),
    )
    .unwrap();
    fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();

    let mut cfg = Config::isolated(base.join("state"));
    cfg.devices = true;
    cfg.simctl = Some(vec![script.to_string_lossy().into_owned()]);
    cfg.android_sdk = Some(base.join("sdk"));
    cfg.avd_home = Some(base.join("avd"));
    cfg.trash_dir = Some(base.join("trash"));
    cfg.vm_dirs = vec![("colima".into(), base.join("colima/_lima/_disks"))];
    Fx { _tmp: tmp, base, cfg }
}

fn avd(base: &Path, name: &str, display: &str, image: &str) {
    let dir = base.join("avd").join(format!("{name}.avd"));
    fs::create_dir_all(&dir).unwrap();
    fs::write(
        dir.join("config.ini"),
        format!("AvdId={name}\navd.ini.displayname={display}\nimage.sysdir.1={image}/\n"),
    )
    .unwrap();
    fs::write(dir.join("userdata-qemu.img"), vec![1u8; 32 * 1024]).unwrap();
    fs::write(
        base.join("avd").join(format!("{name}.ini")),
        format!("avd.ini.encoding=UTF-8\npath={}\n", dir.display()),
    )
    .unwrap();
}

/// A simulator in the fake simctl's device list, with its folder.
fn device(fx: &Fx, udid: &str, name: &str, runtime: &str, state: &str, apps: &[&str]) {
    let dir = fx.base.join("sim/Devices").join(udid);
    let data = dir.join("data");
    fs::create_dir_all(&data).unwrap();
    fs::write(dir.join("device.plist"), "<plist/>").unwrap();
    for a in apps {
        fs::create_dir_all(data.join("Containers/Bundle/Application/X").join(format!("{a}.app"))).unwrap();
    }
    let p = fx.base.join("sim/devices.json");
    let mut v: serde_json::Value = serde_json::from_str(&fs::read_to_string(&p).unwrap()).unwrap();
    let list = v["devices"].as_object_mut().unwrap().entry(runtime).or_insert(serde_json::json!([]));
    list.as_array_mut().unwrap().push(serde_json::json!({
        "udid": udid, "name": name, "state": state, "isAvailable": true,
        "dataPath": data, "dataPathSize": 1000
    }));
    fs::write(&p, v.to_string()).unwrap();
}

fn set_state(fx: &Fx, udid: &str, state: &str) {
    let p = fx.base.join("sim/devices.json");
    let mut v: serde_json::Value = serde_json::from_str(&fs::read_to_string(&p).unwrap()).unwrap();
    for list in v["devices"].as_object_mut().unwrap().values_mut() {
        for d in list.as_array_mut().unwrap() {
            if d["udid"] == udid {
                d["state"] = state.into();
            }
        }
    }
    fs::write(&p, v.to_string()).unwrap();
}

fn runtime(fx: &Fx, ident: &str, rid: &str, version: &str, deletable: bool, last_used: Option<&str>) {
    let p = fx.base.join("sim/runtimes.json");
    let mut v: serde_json::Value = serde_json::from_str(&fs::read_to_string(&p).unwrap()).unwrap();
    let mut r = serde_json::json!({
        "identifier": ident, "runtimeIdentifier": rid, "version": version,
        "deletable": deletable, "sizeBytes": 8_000_000_000u64, "state": "Ready", "path": "/nowhere"
    });
    if let Some(t) = last_used {
        r["lastUsedAt"] = t.into();
    }
    v.as_object_mut().unwrap().insert(ident.into(), r);
    fs::write(&p, v.to_string()).unwrap();
}

impl Fx {
    fn scan(&self) -> ScanReport {
        scan(&self.cfg, &[self.base.join("root")]).expect("scan")
    }
    fn item<'a>(&self, r: &'a ScanReport, kind: &str, key: &str) -> &'a Resource {
        r.items
            .iter()
            .find(|i| i.kind == kind && i.key == key)
            .unwrap_or_else(|| panic!("no {kind} {key} in {:?}", r.items.iter().map(|i| &i.key).collect::<Vec<_>>()))
    }
    fn calls(&self) -> String {
        fs::read_to_string(self.base.join("sim/calls")).unwrap_or_default()
    }
    fn log(&self) -> String {
        fs::read_to_string(self.base.join("state/log.jsonl")).unwrap_or_default()
    }
}

fn codes(facts: &[sparekit_core::Fact]) -> Vec<&str> {
    facts.iter().map(|f| f.code.as_str()).collect()
}

struct Kill(Child);
impl Drop for Kill {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[test]
fn unused_android_image_goes_to_the_trash_used_one_is_kept() {
    let fx = fx();
    let r = fx.scan();
    let used = fx.item(&r, "android-image", "system-images;android-35;google_apis;arm64-v8a");
    assert!(!used.removable);
    assert_eq!(codes(&used.holdings), ["used_by_avds"]);
    assert_eq!(used.holdings[0].args["names"], "Pixel Test");
    let free = fx.item(&r, "android-image", "system-images;android-36;google_apis;x86_64");
    assert!(free.removable, "{:?}", free.holdings);
    assert_eq!(codes(&free.loses), ["downloaded_only"]);
    assert!(free.size_bytes.unwrap() >= 64 * 1024);
    // A folder with no package isn't listed.
    assert!(!r.items.iter().any(|i| i.key.contains(";default;")));

    let rep = remove(&fx.cfg, std::slice::from_ref(&free.id), false, "test").unwrap();
    assert_eq!(rep.results[0].outcome, "removed", "{:?}", rep.results[0].reason);
    assert!(!fx.base.join("sdk").join(IMG_FREE).exists());
    assert!(fx.base.join("trash/x86_64/system.img").exists());
    assert_eq!(rep.results[0].trashed, vec![fx.base.join("trash/x86_64")]);
    assert!(fx.log().contains("\"kind\":\"android-image\""));

    let rep = remove(&fx.cfg, std::slice::from_ref(&used.id), false, "test").unwrap();
    assert_eq!(rep.results[0].outcome, "refused");
    assert!(fx.base.join("sdk").join(IMG_USED).exists());
}

#[test]
fn emulator_used_recently_is_kept_and_an_old_one_goes_with_its_ini() {
    let mut fx = fx();
    fx.cfg.device_days = 7;
    let r = fx.scan();
    let a = fx.item(&r, "android-avd", "Pixel_Test");
    assert_eq!(a.name, "Pixel Test");
    assert_eq!(codes(&a.holdings), ["recent"]);
    assert!(remove(&fx.cfg, std::slice::from_ref(&a.id), false, "test").unwrap().results[0].outcome == "refused");

    fx.cfg.device_days = 0;
    let r = fx.scan();
    let a = fx.item(&r, "android-avd", "Pixel_Test");
    assert!(a.removable, "{:?}", a.holdings);
    assert_eq!(codes(&a.loses), ["avd_data"]);
    let rep = remove(&fx.cfg, std::slice::from_ref(&a.id), false, "test").unwrap();
    assert_eq!(rep.results[0].outcome, "removed", "{:?}", rep.results[0].reason);
    assert!(!fx.base.join("avd/Pixel_Test.avd").exists());
    assert!(!fx.base.join("avd/Pixel_Test.ini").exists());
    assert!(fx.base.join("trash/Pixel_Test.avd/userdata-qemu.img").exists());
    assert!(fx.base.join("trash/Pixel_Test.ini").exists());

    // Both come back from the Trash, to where they were.
    let list = sparekit_core::removed(&fx.cfg).unwrap();
    assert!(list[0].restorable, "{:?}", list[0].why_not);
    let back = sparekit_core::restore(&fx.cfg, std::slice::from_ref(&a.id), "test").unwrap();
    assert_eq!(back[0].outcome, "restored", "{:?}", back[0].reason);
    assert!(fx.base.join("avd/Pixel_Test.avd/userdata-qemu.img").exists());
    assert!(fx.base.join("avd/Pixel_Test.ini").exists());
    assert!(!fx.base.join("trash/Pixel_Test.ini").exists());
}

#[test]
fn running_emulator_is_kept_by_command_line_and_by_lock_file() {
    let fx = fx();
    // Names of their own: ps is machine-wide, and tests run side by side.
    avd(&fx.base, "Run_A", "Run A", IMG_USED);
    let child = Kill(
        Command::new("/bin/sh")
            .args(["-c", "sleep 30; true", "sh", "-avd", "Run_A"])
            .spawn()
            .unwrap(),
    );
    std::thread::sleep(std::time::Duration::from_millis(200));
    let r = fx.scan();
    let a = fx.item(&r, "android-avd", "Run_A");
    assert_eq!(codes(&a.holdings), ["emulator_running"]);
    assert_eq!(a.holdings[0].args["pid"], child.0.id().to_string());
    drop(child);

    // The lock file the emulator writes holds its pid.
    let holder = Kill(Command::new("sleep").arg("30").spawn().unwrap());
    fs::write(
        fx.base.join("avd/Run_A.avd/hardware-qemu.ini.lock"),
        format!("{}\0", holder.0.id()),
    )
    .unwrap();
    let a = fx.item(&fx.scan(), "android-avd", "Run_A").clone();
    assert_eq!(codes(&a.holdings), ["emulator_running"]);
    drop(holder);
    // A stale lock (its process gone) doesn't keep it.
    std::thread::sleep(std::time::Duration::from_millis(100));
    let a = fx.item(&fx.scan(), "android-avd", "Run_A").clone();
    assert!(a.removable, "{:?}", a.holdings);
}

#[test]
fn emulator_started_or_used_after_the_scan_is_refused() {
    let fx = fx();
    avd(&fx.base, "Run_B", "Run B", IMG_USED);
    let r = fx.scan();
    let a = fx.item(&r, "android-avd", "Run_B").clone();
    assert!(a.removable);

    let _child = Kill(
        Command::new("/bin/sh")
            .args(["-c", "sleep 30; true", "sh", "-avd", "Run_B"])
            .spawn()
            .unwrap(),
    );
    std::thread::sleep(std::time::Duration::from_millis(200));
    let rep = remove(&fx.cfg, std::slice::from_ref(&a.id), false, "test").unwrap();
    assert_eq!(rep.results[0].outcome, "refused");
    assert!(rep.results[0].reason.as_deref().unwrap().contains("emulator is running"));
    drop(_child);

    // Used after the scan: a file in it is newer than what the scan saw.
    std::thread::sleep(std::time::Duration::from_millis(1100));
    fs::write(fx.base.join("avd/Run_B.avd/userdata-qemu.img"), b"new").unwrap();
    let rep = remove(&fx.cfg, std::slice::from_ref(&a.id), false, "test").unwrap();
    assert_eq!(rep.results[0].outcome, "refused");
    assert!(rep.results[0].reason.as_deref().unwrap().contains("changed since the scan"));
    assert!(fx.base.join("avd/Run_B.avd").exists());
}

#[test]
fn without_a_trash_folder_android_items_are_kept() {
    let mut fx = fx();
    fx.cfg.trash_dir = Some(fx.base.join("no-such-trash"));
    let r = fx.scan();
    let free = fx.item(&r, "android-image", "system-images;android-36;google_apis;x86_64");
    assert_eq!(codes(&free.holdings), ["no_trash"]);
}

#[test]
#[cfg_attr(not(target_os = "macos"), ignore = "simulators are macOS's: see simulators_are_not_acted_on_where_the_system_has_none")]
fn simulator_shut_down_goes_with_simctl_delete_and_one_with_apps_is_the_users_to_decide() {
    let fx = fx();
    device(&fx, "UDID-1", "iPhone Test", "com.apple.CoreSimulator.SimRuntime.iOS-27-0", "Shutdown", &[]);
    device(&fx, "UDID-2", "iPhone Mine", "com.apple.CoreSimulator.SimRuntime.iOS-27-0", "Shutdown", &["MyApp", "Other"]);
    let r = fx.scan();
    assert!(r.scope.sources.iter().any(|s| s.by == "devices" && s.code == "s_simctl_read"), "{:?}", r.scope.sources);
    let mine = fx.item(&r, "sim-device", "UDID-2");
    assert_eq!(codes(&mine.holdings), ["device_yours"]);
    assert_eq!(mine.outcome, "review");
    assert_eq!(codes(&mine.loses), ["device_apps"]);
    assert_eq!(mine.loses[0].args["apps"], "MyApp, Other");
    let d = fx.item(&r, "sim-device", "UDID-1");
    assert!(d.removable, "{:?}", d.holdings);
    assert_eq!(d.size_bytes, Some(1000));
    assert_eq!(d.facts[0].args["runtime"], "iOS 27.0");
    let rep = remove(&fx.cfg, std::slice::from_ref(&d.id), false, "test").unwrap();
    assert_eq!(rep.results[0].outcome, "removed", "{:?}", rep.results[0].reason);
    assert_eq!(fx.calls().trim(), "delete UDID-1");

    // simctl delete can't be undone, and restore says so.
    let list = sparekit_core::removed(&fx.cfg).unwrap();
    assert!(!list[0].restorable);
    let back = sparekit_core::restore(&fx.cfg, std::slice::from_ref(&d.id), "test").unwrap();
    assert_eq!(back[0].outcome, "refused");
    assert!(back[0].reason.as_deref().unwrap().contains("Xcode"));
}

#[test]
#[cfg_attr(not(target_os = "macos"), ignore = "simulators are macOS's: see simulators_are_not_acted_on_where_the_system_has_none")]
fn simulator_running_or_booted_after_the_scan_is_kept() {
    let fx = fx();
    device(&fx, "UDID-B", "Booted One", "com.apple.CoreSimulator.SimRuntime.iOS-27-0", "Booted", &[]);
    device(&fx, "UDID-S", "Quiet One", "com.apple.CoreSimulator.SimRuntime.iOS-27-0", "Shutdown", &[]);
    let r = fx.scan();
    assert_eq!(codes(&fx.item(&r, "sim-device", "UDID-B").holdings), ["booted"]);
    let quiet = fx.item(&r, "sim-device", "UDID-S").clone();
    assert!(quiet.removable);

    set_state(&fx, "UDID-S", "Booted");
    let rep = remove(&fx.cfg, &[quiet.id], false, "test").unwrap();
    assert_eq!(rep.results[0].outcome, "refused");
    assert_eq!(fx.calls(), "");
}

#[test]
#[cfg_attr(not(target_os = "macos"), ignore = "simulators are macOS's: see simulators_are_not_acted_on_where_the_system_has_none")]
fn runtime_is_kept_while_its_simulators_have_apps_or_run_and_removed_when_not() {
    let fx = fx();
    let rid = |v: &str| format!("com.apple.CoreSimulator.SimRuntime.iOS-{v}");
    runtime(&fx, "RT-APPS", &rid("26-0"), "26.0", true, None);
    runtime(&fx, "RT-RUN", &rid("26-1"), "26.1", true, None);
    runtime(&fx, "RT-EMPTY", &rid("26-2"), "26.2", true, None);
    runtime(&fx, "RT-XCODE", &rid("26-3"), "26.3", false, None);
    device(&fx, "D1", "With Apps", &rid("26-0"), "Shutdown", &["MyApp"]);
    device(&fx, "D2", "Running", &rid("26-1"), "Booted", &[]);
    device(&fx, "D3", "Empty", &rid("26-2"), "Shutdown", &[]);
    let r = fx.scan();
    assert_eq!(codes(&fx.item(&r, "sim-runtime", "RT-APPS").holdings), ["devices_with_apps"]);
    assert_eq!(codes(&fx.item(&r, "sim-runtime", "RT-RUN").holdings), ["devices_booted"]);
    assert_eq!(codes(&fx.item(&r, "sim-runtime", "RT-XCODE").holdings), ["not_deletable"]);
    let empty = fx.item(&r, "sim-runtime", "RT-EMPTY");
    assert!(empty.removable, "{:?}", empty.holdings);
    assert_eq!(empty.name, "iOS 26.2 runtime");
    assert_eq!(codes(&empty.loses), ["runtime_devices"]);
    assert_eq!(empty.loses[0].args["names"], "Empty");
    assert_eq!(empty.comes_back.args["version"], "26.2");

    let rep = remove(&fx.cfg, std::slice::from_ref(&empty.id), false, "test").unwrap();
    assert_eq!(rep.results[0].outcome, "removed", "{:?}", rep.results[0].reason);
    assert_eq!(fx.calls().trim(), "runtime delete RT-EMPTY");
}

#[test]
#[cfg_attr(not(target_os = "macos"), ignore = "simulators are macOS's: see simulators_are_not_acted_on_where_the_system_has_none")]
fn runtime_used_recently_is_kept() {
    let mut fx = fx();
    fx.cfg.device_days = 7;
    let now = sparekit_core::util::iso(sparekit_core::util::now_secs() - 86_400);
    runtime(&fx, "RT", "com.apple.CoreSimulator.SimRuntime.iOS-26-0", "26.0", true, Some(&now));
    let r = fx.scan();
    let rt = fx.item(&r, "sim-runtime", "RT");
    assert_eq!(codes(&rt.holdings), ["recent"]);
    assert_eq!(rt.holdings[0].args["days"], "1");
}

/// Where the system carries out no `simctl` method, a simulator someone's `simctl` lists
/// anyway is shown, under review, and `simctl` is never run to remove it.
#[test]
#[cfg(not(target_os = "macos"))]
fn simulators_are_not_acted_on_where_the_system_has_none() {
    let fx = fx();
    device(&fx, "UDID-1", "iPhone Test", "com.apple.CoreSimulator.SimRuntime.iOS-27-0", "Shutdown", &[]);
    runtime(&fx, "RT", "com.apple.CoreSimulator.SimRuntime.iOS-26-0", "26.0", true, None);
    let r = fx.scan();
    for (kind, id) in [("sim-device", "UDID-1"), ("sim-runtime", "RT")] {
        let it = fx.item(&r, kind, id);
        assert_eq!((it.removable, it.outcome.as_str()), (false, "review"), "{:?}", it.holdings);
        assert_eq!(codes(&it.holdings), ["not_here"]);
        let rep = remove(&fx.cfg, std::slice::from_ref(&it.id), false, "test").unwrap();
        assert_eq!(rep.results[0].outcome, "refused");
    }
    assert!(!fx.calls().contains("delete"), "{}", fx.calls());
}

#[test]
fn vms_are_shown_and_never_removed() {
    let fx = fx();
    let disk = fx.base.join("colima/_lima/_disks/default");
    fs::create_dir_all(&disk).unwrap();
    fs::write(disk.join("datadisk"), vec![3u8; 16 * 1024]).unwrap();
    let r = fx.scan();
    let vm = fx.item(&r, "vm", "colima:default");
    assert!(!vm.removable);
    assert_eq!(vm.method, "none");
    assert_eq!(codes(&vm.holdings), ["vm_report_only"]);
    assert!(vm.size_bytes.unwrap() >= 16 * 1024);
    let rep = remove(&fx.cfg, std::slice::from_ref(&vm.id), false, "test").unwrap();
    assert_eq!(rep.results[0].outcome, "refused");
    assert!(disk.join("datadisk").exists());
}

#[test]
fn parallels_and_utm_machines_are_listed_one_by_one_and_never_removed() {
    let mut fx = fx();
    let (par, utm) = (fx.base.join("Parallels"), fx.base.join("UTM"));
    for d in [par.join("Windows 11.pvm"), par.join("Sonoma.macvm"), par.join("notes"), utm.join("Linux.utm")] {
        fs::create_dir_all(&d).unwrap();
        fs::write(d.join("disk"), vec![3u8; 16 * 1024]).unwrap();
    }
    fs::write(utm.join("stray.utm"), "a file, not a machine").unwrap();
    fx.cfg.vm_dirs = vec![("parallels".into(), par.clone()), ("utm".into(), utm)];
    let r = fx.scan();
    let mut names: Vec<_> = r.items.iter().filter(|i| i.kind == "vm").map(|i| i.name.as_str()).collect();
    names.sort();
    assert_eq!(names, ["Parallels (Sonoma)", "Parallels (Windows 11)", "UTM (Linux)"]);
    let vm = fx.item(&r, "vm", "parallels:Windows 11");
    assert!(!vm.removable);
    assert_eq!(vm.method, "none");
    assert_eq!(codes(&vm.holdings), ["vm_computer_report_only"]);
    assert!(vm.size_bytes.unwrap() >= 16 * 1024);
    let rep = remove(&fx.cfg, std::slice::from_ref(&vm.id), false, "test").unwrap();
    assert_eq!(rep.results[0].outcome, "refused");
    assert!(par.join("Windows 11.pvm/disk").exists());
}

#[test]
fn dry_run_moves_nothing_and_logs_nothing() {
    let fx = fx();
    let r = fx.scan();
    let free = fx.item(&r, "android-image", "system-images;android-36;google_apis;x86_64");
    let rep = remove(&fx.cfg, std::slice::from_ref(&free.id), true, "test").unwrap();
    assert_eq!(rep.results[0].outcome, "would-remove");
    assert!(fx.base.join("sdk").join(IMG_FREE).exists());
    assert_eq!(fx.log(), "");
}

#[test]
fn a_broken_simctl_is_reported_and_keeps_nothing_else_from_working() {
    let mut fx = fx();
    fx.cfg.simctl = Some(vec![fx.base.join("no-such-simctl").to_string_lossy().into_owned()]);
    let r = fx.scan();
    assert!(r.scope.sources.iter().any(|s| s.by == "devices" && s.code == "s_simctl_unavailable"), "{:?}", r.scope.sources);
    assert!(r.notes.iter().any(|n| n.contains("iOS simulators")));
    assert!(r.items.iter().any(|i| i.kind == "android-avd"));
}

#[test]
fn devices_off_finds_none() {
    let mut fx = fx();
    fx.cfg.devices = false;
    let r = fx.scan();
    assert!(r.items.is_empty());
    // A provider that is off looked at nothing, and says nothing.
    assert!(!r.scope.sources.iter().any(|s| s.by == "devices"), "{:?}", r.scope.sources);
}

/// An `.ini` is a text file that can name any folder.
#[test]
fn a_folder_that_is_not_an_emulator_is_never_listed_as_one() {
    let fx = fx();
    let home = fx.base.join("precious");
    fs::create_dir_all(&home).unwrap();
    fs::write(home.join("thesis.txt"), "years of work").unwrap();
    fs::write(fx.base.join("avd/Wrong.ini"), format!("path={}\n", home.display())).unwrap();
    let r = fx.scan();
    assert!(!r.items.iter().any(|i| i.path.as_deref() == Some(home.as_path())), "{:#?}", r.items);
}

/// A simulator whose apps folder is there but can't be read isn't taken for an empty one,
/// nor is a runtime one of its simulators is on.
#[test]
#[cfg_attr(not(target_os = "macos"), ignore = "simulators are macOS's: see simulators_are_not_acted_on_where_the_system_has_none")]
fn a_simulator_whose_apps_cant_be_read_is_kept_as_unknown() {
    use std::os::unix::fs::PermissionsExt;
    let fx = fx();
    device(&fx, "UDID-U", "Unread One", "com.apple.CoreSimulator.SimRuntime.iOS-27-0", "Shutdown", &["Hidden"]);
    let apps = fx.base.join("sim/Devices/UDID-U/data/Containers/Bundle/Application");
    fs::set_permissions(&apps, fs::Permissions::from_mode(0o000)).unwrap();
    let r = fx.scan();
    fs::set_permissions(&apps, fs::Permissions::from_mode(0o755)).unwrap();
    let d = fx.item(&r, "sim-device", "UDID-U");
    assert_eq!(codes(&d.holdings), ["device_unread"]);
    assert_eq!(d.outcome, "missing");
    assert!(!d.removable);
}
