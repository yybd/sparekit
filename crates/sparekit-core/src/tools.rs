//! Versions of developer tools that pile up beside the one in use, and Xcode's archives.
//!
//! - Android NDKs, Playwright browsers, Rust toolchains: a version is offered only when
//!   nothing found needs it, and whenever that can't be told it is kept.
//! - Xcode archives: shown, never removed. Their dSYMs are the only way to read crash
//!   reports of a build that was shipped.

use crate::caches::{recent, trash, Ctx};
use crate::model::{Fact, Resource, Source};
use crate::size::is_build_dir;
use crate::util::{each, id_for, newest_mtime, tilde};
use serde_json::Value;
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

pub(crate) fn f(code: &str) -> Fact {
    Fact::new(code, &[])
}

pub(crate) fn item(kind: &str, path: &Path, name: String) -> Resource {
    Resource {
        id: id_for(Path::new(&format!("{kind}:{}", path.display()))),
        kind: kind.into(),
        key: path.to_string_lossy().into_owned(),
        path: Some(path.to_path_buf()),
        name,
        ..Default::default()
    }
}

/// `repos` are the git repos under the scan's roots: what they ask for is kept.
pub fn discover(ctx: &Ctx, repos: &[PathBuf], sources: &mut Vec<Source>) -> Vec<(Resource, Option<PathBuf>)> {
    let cfg = ctx.cfg;
    let mut out = Vec::new();
    let mut look = |name: &str, kind: &str, dir: Option<PathBuf>| {
        let dir = dir?;
        let found = dir.is_dir();
        let shown = crate::provider::kind(kind).is_some_and(|k| k.action == crate::provider::Action::Show);
        let (code, state) = match (found, shown) {
            (false, _) => ("s_toolMissing", "not on this machine"),
            (true, true) => ("s_archives", "measured, never removed"),
            (true, false) => ("s_tool", "versions no project needs"),
        };
        let en = format!("{name} ({}): {state}", tilde(&dir));
        sources.push(Source::new("caches", kind, code, &[("name", name.into()), ("path", tilde(&dir))], en));
        found.then_some(dir)
    };
    if let Some(d) = look("Android NDK", "android-ndk", cfg.android_sdk.as_ref().map(|s| s.join("ndk"))) {
        out.extend(ndks(ctx, &d, repos));
    }
    if let Some(d) = look("Playwright", "playwright-browser", cfg.playwright_dir.clone()) {
        out.extend(browsers(ctx, &d));
    }
    if let Some(d) = look("Rust", "rust-toolchain", cfg.rustup_home.clone()) {
        out.extend(toolchains(ctx, &d, repos));
    }
    if let Some(d) = look("Xcode archives", "xcode-archive", cfg.xcode_dir.as_ref().map(|x| x.join("Archives"))) {
        out.extend(archives(&d));
    }
    out.extend(crate::versions::discover(ctx, repos, look));
    out.into_iter().map(|i| { let p = i.path.clone(); (i, p) }).collect()
}

pub(crate) fn subdirs(dir: &Path) -> Vec<(String, PathBuf)> {
    let mut v: Vec<_> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .map(|e| (e.file_name().to_string_lossy().into_owned(), e.path()))
        .filter(|(n, _)| !n.starts_with('.'))
        .collect();
    v.sort();
    v
}

pub(crate) fn aged(ctx: &Ctx, it: &mut Resource, p: &Path) {
    it.last_used = newest_mtime([p]);
    it.fingerprint = format!("{:?}", it.last_used);
    it.holdings.extend(ctx.in_use(p));
    if let Some(b) = recent(ctx.now, it.last_used, ctx.cfg.tool_days, "installed_recent") {
        it.holdings.push(b);
    }
    it.looked_at(&["proc_inside", "recent"]);
}

// ---------- Android NDK ----------

/// What the Gradle files of one repo say about NDKs.
#[derive(Default)]
struct NdkUse {
    versions: BTreeSet<String>,
    /// It builds native code, or sets a version from a variable we can't follow.
    native: bool,
}

fn ndks(ctx: &Ctx, dir: &Path, repos: &[PathBuf]) -> Vec<Resource> {
    let found = subdirs(dir);
    if found.is_empty() {
        return vec![];
    }
    let uses: Vec<(String, NdkUse)> = each(repos, |r| {
        let mut u = NdkUse::default();
        gradle(r, 5, &mut u);
        (r.file_name().unwrap_or_default().to_string_lossy().into_owned(), u)
    });
    let unclear: Vec<String> =
        uses.iter().filter(|(_, u)| u.native && u.versions.is_empty()).map(|(n, _)| n.clone()).collect();
    let newest = found.iter().max_by_key(|(n, _)| version(n)).map(|(n, _)| n.clone());
    found
        .into_iter()
        .map(|(v, p)| {
            let mut it = item("android-ndk", &p, format!("Android NDK {v}"));
            let by: Vec<String> =
                uses.iter().filter(|(_, u)| u.versions.contains(&v)).map(|(n, _)| n.clone()).collect();
            if !by.is_empty() {
                it.holdings.push(Fact::new("version_used", &[("names", by.join(", "))]));
            } else if Some(&v) == newest.as_ref() {
                it.holdings.push(f("version_newest"));
            } else if !unclear.is_empty() {
                it.holdings.push(Fact::new("ndk_unclear", &[("names", unclear.join(", "))]));
            }
            it.looked_at(&["needed"]);
            aged(ctx, &mut it, &p);
            it.loses.push(f("downloaded_only"));
            it.comes_back = Fact::new("cb_ndk", &[("version", v)]);
            trash(ctx.cfg, &mut it);
            it
        })
        .collect()
}

pub(crate) fn version(s: &str) -> Vec<u64> {
    s.split('.').map(|p| p.parse().unwrap_or(0)).collect()
}

fn gradle(dir: &Path, depth: u32, u: &mut NdkUse) {
    for e in fs::read_dir(dir).into_iter().flatten().flatten() {
        let Ok(t) = e.file_type() else { continue };
        let name = e.file_name().to_string_lossy().into_owned();
        if t.is_dir() {
            if depth > 0 && !name.starts_with('.') && !is_build_dir(&name) {
                gradle(&e.path(), depth - 1, u);
            }
        } else if name.ends_with(".gradle")
            || name.ends_with(".gradle.kts")
            || name == "gradle.properties"
            || name.ends_with(".versions.toml")
        {
            let text = fs::read_to_string(e.path()).unwrap_or_default();
            u.versions.extend(ndk_versions(&text));
            u.native |= ["ndkVersion", "externalNativeBuild", "ndkBuild", "ndkPath"].iter().any(|k| text.contains(k));
        }
    }
}

/// Every `27.1.12297006`-shaped word in a text.
fn ndk_versions(text: &str) -> Vec<String> {
    text.split(|c: char| !(c.is_ascii_digit() || c == '.'))
        .filter(|w| {
            let p: Vec<&str> = w.split('.').collect();
            p.len() == 3 && p.iter().all(|x| !x.is_empty()) && p[2].len() >= 6
        })
        .map(str::to_string)
        .collect()
}

// ---------- Playwright ----------

/// Playwright records which installs use this folder in `.links`, one file with a path
/// each, and every install lists the browser builds it needs in `browsers.json`.
fn browsers(ctx: &Ctx, dir: &Path) -> Vec<Resource> {
    let mut needed: BTreeSet<String> = BTreeSet::new();
    let mut unclear = false;
    let links: Vec<PathBuf> =
        fs::read_dir(dir.join(".links")).into_iter().flatten().flatten().map(|e| e.path()).collect();
    for l in &links {
        let Ok(to) = fs::read_to_string(l) else {
            unclear = true;
            continue;
        };
        let to = PathBuf::from(to.trim());
        if !to.is_dir() {
            continue; // That install is gone.
        }
        match fs::read_to_string(to.join("browsers.json")).ok().and_then(|t| builds(&t)) {
            Some(b) => needed.extend(b),
            None => unclear = true,
        }
    }
    subdirs(dir)
        .into_iter()
        .filter_map(|(n, p)| {
            let (browser, build) = n.rsplit_once('-')?;
            build.parse::<u64>().ok()?;
            let mut it = item("playwright-browser", &p, format!("{} {build}", browser.replace('_', " ")));
            if links.is_empty() || unclear {
                it.holdings.push(f("playwright_unclear"));
            } else if needed.contains(&n) {
                it.holdings.push(f("playwright_used"));
            }
            it.looked_at(&["needed"]);
            aged(ctx, &mut it, &p);
            it.loses.push(f("downloaded_only"));
            it.comes_back = f("cb_playwright");
            trash(ctx.cfg, &mut it);
            Some(it)
        })
        .collect()
}

/// The folder names `browsers.json` asks for, on any version of the system.
fn builds(text: &str) -> Option<Vec<String>> {
    let v: Value = serde_json::from_str(text).ok()?;
    let mut out = Vec::new();
    for b in v.get("browsers")?.as_array()? {
        let name = b.get("name")?.as_str()?.replace('-', "_");
        let rev = |x: &Value| x.as_str().map(str::to_string).or_else(|| x.as_u64().map(|n| n.to_string()));
        out.push(format!("{name}-{}", rev(b.get("revision")?)?));
        for (platform, r) in b.get("revisionOverrides").and_then(Value::as_object).into_iter().flatten() {
            let r = rev(r)?;
            out.push(format!("{name}-{r}"));
            out.push(format!("{name}_{}_special-{r}", platform.replace('-', "_")));
        }
    }
    Some(out)
}

// ---------- Rust ----------

fn toolchains(ctx: &Ctx, home: &Path, repos: &[PathBuf]) -> Vec<Resource> {
    // Custom toolchains are links to someone's own build: subdirs() skips them.
    let found = subdirs(&home.join("toolchains"));
    let settings = fs::read_to_string(home.join("settings.toml")).unwrap_or_default();
    let (default, overrides) = rust_settings(&settings);
    let asked: Vec<(String, String)> = each(repos, |r| {
        let mut v = Vec::new();
        channels(r, 3, &mut v);
        let n = r.file_name().unwrap_or_default().to_string_lossy().into_owned();
        v.into_iter().map(|c| (c, n.clone())).collect::<Vec<_>>()
    })
    .into_iter()
    .flatten()
    .collect();
    found
        .into_iter()
        .map(|(n, p)| {
            let mut it = item("rust-toolchain", &p, format!("Rust {n}"));
            it.key = n.clone();
            match &default {
                None => it.holdings.push(f("rust_no_default")),
                Some(d) if matches(&n, d) => it.holdings.push(f("rust_default")),
                _ => {}
            }
            let by: BTreeSet<String> = asked
                .iter()
                .filter(|(c, _)| matches(&n, c))
                .map(|(_, r)| r.clone())
                .chain(overrides.iter().filter(|(_, c)| matches(&n, c)).map(|(d, _)| tilde(Path::new(d))))
                .collect();
            if !by.is_empty() {
                let names: Vec<String> = by.into_iter().collect();
                it.holdings.push(Fact::new("version_used", &[("names", names.join(", "))]));
            }
            it.looked_at(&["needed"]);
            aged(ctx, &mut it, &p);
            it.loses.push(f("downloaded_only"));
            it.comes_back = Fact::new("cb_rust", &[("name", n)]);
            it.method = crate::model::Method::RustupUninstall;
            if ctx.cfg.rustup.is_none() {
                it.holdings.push(f("no_rustup"));
            }
            it
        })
        .collect()
}

/// `stable` names `stable-aarch64-apple-darwin`, and `1.79` names `1.79.0-…`.
fn matches(installed: &str, asked: &str) -> bool {
    installed == asked
        || installed.strip_prefix(asked).is_some_and(|r| r.starts_with('-') || r.starts_with('.'))
}

/// The default toolchain and the folder overrides in rustup's `settings.toml`.
fn rust_settings(text: &str) -> (Option<String>, Vec<(String, String)>) {
    let (mut default, mut overrides, mut section) = (None, vec![], String::new());
    for l in text.lines().map(str::trim) {
        if l.starts_with('[') {
            section = l.trim_matches(['[', ']']).to_string();
            continue;
        }
        let Some((k, v)) = l.rsplit_once(" = ") else { continue };
        let v = v.trim().trim_matches(['"', '\'']).to_string();
        if section.is_empty() && k.trim() == "default_toolchain" {
            default = Some(v);
        } else if section == "overrides" {
            overrides.push((k.trim().trim_matches(['"', '\'']).to_string(), v));
        }
    }
    (default, overrides)
}

/// Channels asked for by `rust-toolchain` and `rust-toolchain.toml`.
fn channels(dir: &Path, depth: u32, out: &mut Vec<String>) {
    for e in fs::read_dir(dir).into_iter().flatten().flatten() {
        let Ok(t) = e.file_type() else { continue };
        let name = e.file_name().to_string_lossy().into_owned();
        if t.is_dir() {
            if depth > 0 && !name.starts_with('.') && !is_build_dir(&name) {
                channels(&e.path(), depth - 1, out);
            }
        } else if name == "rust-toolchain" || name == "rust-toolchain.toml" {
            let text = fs::read_to_string(e.path()).unwrap_or_default();
            let set = text.lines().find_map(|l| l.trim().strip_prefix("channel").and_then(|r| r.trim().strip_prefix('=')));
            let c = set.map(|c| c.split('#').next().unwrap_or(c)).unwrap_or(text.lines().next().unwrap_or(""));
            let c = c.trim().trim_matches(['"', '\'']);
            if !c.is_empty() && !c.starts_with('[') {
                out.push(c.to_string());
            }
        }
    }
}

pub fn uninstall_toolchain(cmd: &[String], name: &str) -> Result<(), String> {
    let (exe, pre) = cmd.split_first().ok_or("rustup isn't available")?;
    let out = Command::new(exe)
        .args(pre)
        .args(["toolchain", "uninstall", name])
        .output()
        .map_err(|e| format!("rustup: {e}"))?;
    if out.status.success() {
        Ok(())
    } else {
        Err(format!("rustup: {}", String::from_utf8_lossy(&out.stderr).trim()))
    }
}

// ---------- Xcode archives ----------

fn archives(dir: &Path) -> Vec<Resource> {
    let mut out = Vec::new();
    for (_, day) in subdirs(dir) {
        for (n, p) in subdirs(&day) {
            let Some(stem) = n.strip_suffix(".xcarchive") else { continue };
            let plist = p.join("Info.plist");
            let app: Value = plutil(&plist, "ApplicationProperties", "json")
                .and_then(|t| serde_json::from_str(&t).ok())
                .unwrap_or(Value::Null);
            let s = |k: &str| app.get(k).and_then(Value::as_str).unwrap_or("");
            let name = Path::new(s("ApplicationPath")).file_stem().map(|x| x.to_string_lossy().into_owned());
            let name = match (name, s("CFBundleShortVersionString"), s("CFBundleVersion")) {
                (Some(a), v, b) if !v.is_empty() => format!("{a} {v} ({b})"),
                (Some(a), _, _) => a,
                (None, _, _) => stem.to_string(),
            };
            let mut it = item("xcode-archive", &p, name);
            it.last_used = newest_mtime([plist.as_path()]);
            it.method = crate::model::Method::None;
            it.holdings.push(f("archive_report_only"));
            it.loses.push(f("archive_symbols"));
            it.comes_back = f("cb_none");
            if plutil(&plist, "Distributions.0.destination", "raw").is_some_and(|d| d.trim() == "upload") {
                it.facts.push(f("archive_uploaded"));
            }
            it.facts.push(f("archive_hint"));
            out.push(it);
        }
    }
    out
}

use crate::platform::plist as plutil;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_in_gradle_text() {
        let t = "ndkVersion = \"27.1.12297006\"\ncompileSdk = 36\nversion '1.2.3'\nx = 28.2.13676358;";
        assert_eq!(ndk_versions(t), ["27.1.12297006", "28.2.13676358"]);
        assert!(version("28.2.1") > version("9.9.9"));
    }

    #[test]
    fn toolchain_names() {
        assert!(matches("stable-aarch64-apple-darwin", "stable"));
        assert!(matches("1.79.0-aarch64-apple-darwin", "1.79"));
        assert!(!matches("1.79.0-aarch64-apple-darwin", "1.7"));
        let (d, o) = rust_settings("version = \"12\"\ndefault_toolchain = \"stable-x\"\n[overrides]\n\"/a/b\" = \"nightly-x\"\n");
        assert_eq!(d.as_deref(), Some("stable-x"));
        assert_eq!(o, [("/a/b".to_string(), "nightly-x".to_string())]);
    }

    #[test]
    fn playwright_folder_names() {
        let t = r#"{"browsers":[{"name":"chromium-headless-shell","revision":"1223"},{"name":"webkit","revision":"2251","revisionOverrides":{"mac12":"2009"}}]}"#;
        assert_eq!(builds(t).unwrap(), ["chromium_headless_shell-1223", "webkit-2251", "webkit-2009", "webkit_mac12_special-2009"]);
        assert!(builds("{}").is_none());
    }
}
