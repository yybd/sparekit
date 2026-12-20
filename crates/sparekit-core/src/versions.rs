//! Versions that build tools download beside each other and never clear: Gradle
//! distributions, parts of the Android SDK, Node, and Claude Code itself.
//!
//! The rule is the one of `tools.rs`: a version is offered only when no project that was
//! found asks for it, it isn't the default or the newest, nothing has it open, and it wasn't
//! installed lately. Whatever can't be told keeps it. Python versions and iOS backups are
//! shown, never removed: nothing on the machine tells who still needs them.

use crate::caches::{trash, Ctx};
use crate::model::{Fact, Resource};
use crate::size::is_build_dir;
use crate::tools::{aged, f, item, subdirs, version};
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

/// What the projects under the scan's roots name.
#[derive(Default)]
struct Asks {
    /// `gradle-8.14.3-all`, as the wrapper names it.
    gradle: Vec<(String, String)>,
    /// Android API levels and build tools.
    api: Vec<(u64, String)>,
    build_tools: Vec<(String, String)>,
    /// Android projects whose API level comes from somewhere this can't follow.
    api_unclear: BTreeSet<String>,
    /// Android projects that name no build tools: their Gradle plugin picks a version.
    tools_unclear: BTreeSet<String>,
    node: Vec<(String, String)>,
}

pub fn discover(ctx: &Ctx, repos: &[PathBuf], mut look: impl FnMut(&str, &str, Option<PathBuf>) -> Option<PathBuf>) -> Vec<Resource> {
    let cfg = ctx.cfg;
    let gradle = look("Gradle distributions", "gradle-dist", cfg.gradle_dists.clone());
    let platforms = look("Android platforms", "android-sdk-part", cfg.android_sdk.as_ref().map(|s| s.join("platforms")));
    let tools = look("Android build tools", "android-sdk-part", cfg.android_sdk.as_ref().map(|s| s.join("build-tools")));
    let node: Vec<_> = cfg.node_dirs.iter().filter_map(|(t, d)| Some((t.clone(), look(t, "node-version", Some(d.clone()))?))).collect();
    let mut asks = Asks::default();
    if gradle.is_some() || platforms.is_some() || tools.is_some() || !node.is_empty() {
        let each_repo = crate::util::each(repos, |r| {
            let name = r.file_name().unwrap_or_default().to_string_lossy().into_owned();
            let (mut one, mut android) = (Asks::default(), false);
            read(r, 5, &name, &mut one, &mut android);
            if android && one.build_tools.is_empty() {
                one.tools_unclear.insert(name.clone());
            }
            if android && one.api.is_empty() {
                one.api_unclear.insert(name);
            }
            one
        });
        for a in each_repo {
            asks.gradle.extend(a.gradle);
            asks.api.extend(a.api);
            asks.build_tools.extend(a.build_tools);
            asks.api_unclear.extend(a.api_unclear);
            asks.tools_unclear.extend(a.tools_unclear);
            asks.node.extend(a.node);
        }
    }
    let mut out = Vec::new();
    if let Some(d) = gradle {
        out.extend(gradles(ctx, &d, &asks));
    }
    if let Some(d) = platforms {
        out.extend(sdk(ctx, &d, "platforms", &asks));
    }
    if let Some(d) = tools {
        out.extend(sdk(ctx, &d, "build-tools", &asks));
    }
    for (tool, d) in node {
        out.extend(nodes(ctx, &tool, &d, &asks));
    }
    if let Some(d) = look("Claude Code", "claude-version", cfg.claude_versions.clone()) {
        out.extend(claudes(ctx, &d));
    }
    if let Some(d) = look("pyenv", "python-version", cfg.pyenv_versions.clone()) {
        out.extend(subdirs(&d).into_iter().map(|(v, p)| shown("python-version", &p, format!("Python {v}"), "python_report_only")));
    }
    if let Some(d) = look("iOS backups", "ios-backup", cfg.ios_backups.clone()) {
        out.extend(subdirs(&d).into_iter().map(|(n, p)| {
            let device = fs::read(p.join("Info.plist")).ok().and_then(|_| device_name(&p.join("Info.plist")));
            let mut it = shown("ios-backup", &p, device.unwrap_or(n), "backup_report_only");
            it.loses = vec![f("backup_data")];
            it
        }));
    }
    out
}

fn device_name(plist: &Path) -> Option<String> {
    crate::platform::plist(plist, "Device Name", "raw").map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
}

fn shown(kind: &str, p: &Path, name: String, why: &str) -> Resource {
    let mut it = item(kind, p, name);
    it.method = crate::model::Method::None;
    it.last_used = crate::util::newest_mtime([p]);
    it.holdings.push(f(why));
    it.loses.push(f("downloaded_only"));
    it.comes_back = f("cb_none");
    it
}

// ---------- what the projects ask for ----------

fn read(dir: &Path, depth: u32, repo: &str, a: &mut Asks, android: &mut bool) {
    for e in fs::read_dir(dir).into_iter().flatten().flatten() {
        let Ok(t) = e.file_type() else { continue };
        let name = e.file_name().to_string_lossy().into_owned();
        if t.is_dir() {
            if depth > 0 && !name.starts_with('.') && !is_build_dir(&name) {
                read(&e.path(), depth - 1, repo, a, android);
            }
            continue;
        }
        let who = || repo.to_string();
        let text = || fs::read_to_string(e.path()).unwrap_or_default();
        if name == "gradle-wrapper.properties" {
            a.gradle.extend(wrapper(&text()).map(|v| (v, who())));
        } else if name.ends_with(".gradle") || name.ends_with(".gradle.kts") || name == "gradle.properties" || name.ends_with(".versions.toml") {
            let text = text();
            *android |= text.contains("com.android.") || text.lines().any(|l| l.trim_start().starts_with("android {"));
            for l in text.lines() {
                let low = l.to_lowercase();
                if low.contains("compilesdk") || low.contains("targetsdk") || low.contains("release(") {
                    a.api.extend(numbers(l).into_iter().filter_map(|n| Some((*version(&n).first()?, who()))));
                }
                if low.contains("buildtools") {
                    a.build_tools.extend(numbers(l).into_iter().map(|n| (n, who())));
                }
            }
        } else if matches!(name.as_str(), ".nvmrc" | ".node-version" | ".tool-versions" | "mise.toml" | ".mise.toml" | "package.json") {
            a.node.extend(node_asked(&name, &text()).into_iter().map(|v| (v, who())));
        }
    }
}

/// The distribution a Gradle wrapper downloads, as the folder is named.
fn wrapper(text: &str) -> Option<String> {
    let url = text.lines().find_map(|l| l.trim().strip_prefix("distributionUrl="))?;
    Some(url.rsplit('/').next()?.trim().trim_end_matches(".zip").to_string())
}

fn numbers(line: &str) -> Vec<String> {
    line.split(|c: char| !(c.is_ascii_digit() || c == '.'))
        .map(|w| w.trim_matches('.'))
        .filter(|w| !w.is_empty())
        .map(str::to_string)
        .collect()
}

/// The Node versions a file pins. What isn't a number (`lts/*`) comes back as it is written.
fn node_asked(file: &str, text: &str) -> Vec<String> {
    let clean = |v: &str| v.trim().trim_matches(['"', '\'']).trim_start_matches('v').to_string();
    match file {
        ".nvmrc" | ".node-version" => {
            let line = text.lines().map(|l| l.split('#').next().unwrap_or("").trim()).find(|l| !l.is_empty());
            line.map(clean).into_iter().collect()
        }
        ".tool-versions" => text
            .lines()
            .filter_map(|l| l.trim().strip_prefix("nodejs ").or_else(|| l.trim().strip_prefix("node ")))
            .flat_map(|v| v.split_whitespace().map(clean).collect::<Vec<_>>())
            .collect(),
        "package.json" => serde_json::from_str::<serde_json::Value>(text)
            .ok()
            .and_then(|v| Some(clean(v.get("volta")?.get("node")?.as_str()?)))
            .into_iter()
            .collect(),
        _ => text
            .lines()
            .filter_map(|l| l.split_once('='))
            .filter(|(k, _)| matches!(k.trim().trim_matches('"'), "node" | "nodejs"))
            .map(|(_, v)| numbers(v).into_iter().next().unwrap_or_else(|| clean(v)))
            .collect(),
    }
}

/// `20` names every 20.x, and `20.11` every 20.11.x.
fn names(asked: &str, installed: &str) -> bool {
    let i = installed.trim_start_matches('v');
    i == asked || i.strip_prefix(asked).is_some_and(|r| r.starts_with('.'))
}

// ---------- each kind ----------

fn used(by: impl Iterator<Item = String>) -> Option<Fact> {
    let by: BTreeSet<String> = by.collect();
    (!by.is_empty()).then(|| Fact::new("version_used", &[("names", by.into_iter().collect::<Vec<_>>().join(", "))]))
}

fn newest(list: &[(String, PathBuf)], v: impl Fn(&str) -> Vec<u64>) -> Option<String> {
    list.iter().max_by_key(|(n, _)| v(n)).map(|(n, _)| n.clone())
}

fn gradles(ctx: &Ctx, dir: &Path, asks: &Asks) -> Vec<Resource> {
    let v = |n: &str| version(n.trim_start_matches("gradle-").split('-').next().unwrap_or(""));
    let found: Vec<_> = subdirs(dir).into_iter().filter(|(n, _)| n.starts_with("gradle-")).collect();
    let top = newest(&found, v).map(|n| v(&n));
    found
        .iter()
        .map(|(n, p)| {
            let mut it = item("gradle-dist", p, n.replacen("gradle-", "Gradle ", 1));
            if let Some(b) = used(asks.gradle.iter().filter(|(g, _)| g == n).map(|x| x.1.clone())) {
                it.holdings.push(b);
            } else if Some(v(n)) == top {
                it.holdings.push(f("version_newest"));
            }
            done(ctx, it, p, f("cb_gradle_dist"))
        })
        .collect()
}

fn sdk(ctx: &Ctx, dir: &Path, part: &str, asks: &Asks) -> Vec<Resource> {
    let v = |n: &str| version(n.trim_start_matches("android-"));
    let found = subdirs(dir);
    let top = newest(&found, v);
    let unclear = if part == "platforms" { &asks.api_unclear } else { &asks.tools_unclear };
    found
        .iter()
        .map(|(n, p)| {
            let name = if part == "platforms" { format!("Android platform {}", n.trim_start_matches("android-")) } else { format!("Android build tools {n}") };
            let mut it = item("android-sdk-part", p, name);
            let api = v(n).first().copied();
            let by = asks.api.iter().filter(|(a, _)| Some(*a) == api).map(|x| x.1.clone());
            let named = asks.build_tools.iter().filter(|(b, _)| part == "build-tools" && b == n).map(|x| x.1.clone());
            if let Some(b) = used(by.chain(named)) {
                it.holdings.push(b);
            } else if Some(n) == top.as_ref() {
                it.holdings.push(f("version_newest"));
            } else if api.is_none_or(|a| a == 0) || !unclear.is_empty() {
                let names: Vec<_> = unclear.iter().cloned().collect();
                it.holdings.push(Fact::new("sdk_unclear", &[("names", names.join(", "))]));
            }
            done(ctx, it, p, Fact::new("cb_sdk_part", &[("part", format!("{part};{n}"))]))
        })
        .collect()
}

/// The version a Node manager uses when nothing asks for one. None: it couldn't be told.
fn node_default(tool: &str, dir: &Path) -> Option<String> {
    let up = |n: usize| dir.ancestors().nth(n).map(Path::to_path_buf);
    match tool {
        // ~/.nvm/versions/node → ~/.nvm/alias/default
        "nvm" => fs::read_to_string(up(2)?.join("alias/default")).ok().map(|t| t.trim().trim_start_matches('v').to_string()),
        // …/fnm/node-versions → …/fnm/aliases/default, a link to a version's installation
        "fnm" => {
            let to = fs::read_link(up(1)?.join("aliases/default")).ok()?;
            let v = to.components().map(|c| c.as_os_str().to_string_lossy().into_owned()).find(|c| c.starts_with('v'))?;
            Some(v.trim_start_matches('v').to_string())
        }
        _ => None,
    }
}

fn nodes(ctx: &Ctx, tool: &str, dir: &Path, asks: &Asks) -> Vec<Resource> {
    let v = |n: &str| version(n.trim_start_matches('v'));
    let found: Vec<_> = subdirs(dir).into_iter().filter(|(n, _)| v(n).first().is_some_and(|m| *m > 0)).collect();
    let top = newest(&found, v);
    let default = node_default(tool, dir);
    let number = |a: &str| a.starts_with(|c: char| c.is_ascii_digit());
    // `lts/*` and the like name a version only the tool can work out.
    let unclear = !default.as_deref().is_some_and(number) || asks.node.iter().any(|(a, _)| !number(a));
    found
        .iter()
        .map(|(n, p)| {
            let mut it = item("node-version", p, format!("Node {} ({tool})", n.trim_start_matches('v')));
            if default.as_deref().is_some_and(|d| number(d) && names(d, n)) {
                it.holdings.push(Fact::new("version_default", &[("tool", tool.to_string())]));
            } else if let Some(b) = used(asks.node.iter().filter(|(a, _)| names(a, n)).map(|x| x.1.clone())) {
                it.holdings.push(b);
            } else if Some(n) == top.as_ref() {
                it.holdings.push(f("version_newest"));
            } else if unclear {
                it.holdings.push(Fact::new("version_unclear", &[("tool", tool.to_string())]));
            }
            let globals: Vec<String> = ["lib/node_modules", "installation/lib/node_modules"]
                .iter()
                .flat_map(|l| fs::read_dir(p.join(l)).into_iter().flatten().flatten())
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .filter(|x| !x.starts_with('.') && !["npm", "corepack"].contains(&x.as_str()))
                .collect();
            if !globals.is_empty() {
                it.holdings.push(Fact::new("version_globals", &[("names", globals.join(", "))]));
            }
            done(ctx, it, p, Fact::new("cb_node", &[("tool", tool.to_string()), ("version", n.trim_start_matches('v').to_string())]))
        })
        .collect()
}

/// Each version is one program file; `claude` in the user's bin folder links to the one used.
fn claudes(ctx: &Ctx, dir: &Path) -> Vec<Resource> {
    let mut found: Vec<(String, PathBuf)> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| !t.is_symlink()))
        .map(|e| (e.file_name().to_string_lossy().into_owned(), e.path()))
        .filter(|(n, _)| version(n).len() == 3 && version(n)[0] > 0)
        .collect();
    found.sort();
    let top = newest(&found, version);
    let current = ctx.cfg.claude_bin.as_ref().and_then(|b| fs::canonicalize(b).ok());
    found
        .iter()
        .map(|(n, p)| {
            let mut it = item("claude-version", p, format!("Claude Code {n}"));
            match &current {
                None => it.holdings.push(Fact::new("version_unclear", &[("tool", "Claude Code".into())])),
                Some(c) if crate::util::inside(c, &crate::util::canon(p)) => {
                    it.holdings.push(Fact::new("version_default", &[("tool", "Claude Code".into())]))
                }
                _ if Some(n) == top.as_ref() => it.holdings.push(f("version_newest")),
                _ => {}
            }
            done(ctx, it, p, Fact::new("cb_claude", &[("version", n.clone())]))
        })
        .collect()
}

/// Each kind here asks what needs it before it comes here.
fn done(ctx: &Ctx, mut it: Resource, p: &Path, back: Fact) -> Resource {
    it.looked_at(&["needed"]);
    aged(ctx, &mut it, p);
    it.loses.push(f("downloaded_only"));
    it.comes_back = back;
    trash(ctx.cfg, &mut it);
    it
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_projects_write() {
        let w = "distributionBase=GRADLE_USER_HOME\ndistributionUrl=https\\://services.gradle.org/distributions/gradle-8.14.3-all.zip\n";
        assert_eq!(wrapper(w).as_deref(), Some("gradle-8.14.3-all"));
        assert_eq!(node_asked(".nvmrc", "# ours\nv20.11\n"), ["20.11"]);
        assert_eq!(node_asked(".nvmrc", "lts/*"), ["lts/*"]);
        assert_eq!(node_asked(".tool-versions", "ruby 3\nnodejs 18.1.0 20\n"), ["18.1.0", "20"]);
        assert_eq!(node_asked("mise.toml", "[tools]\nnode = \"22\"\npython = \"3\""), ["22"]);
        assert_eq!(node_asked("package.json", r#"{"volta":{"node":"16.2.0"}}"#), ["16.2.0"]);
        assert!(node_asked("package.json", r#"{"engines":{"node":">=18"}}"#).is_empty());
        assert!(names("20", "v20.11.1") && !names("2", "v20.11.1") && names("20.11.1", "v20.11.1"));
    }
}
