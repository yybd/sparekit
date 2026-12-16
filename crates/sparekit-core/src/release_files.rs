//! Finished packages inside build folders: an installer, a store upload, an Xcode archive.
//! A rebuild makes another one, not that one: the signature, the version and the debug
//! symbols that match a shipped copy are gone. A build folder that holds one is kept.

use crate::model::Fact;
use std::fs;
use std::path::Path;

/// `xcarchive` is a folder, the others are files.
const PACKAGES: &[&str] = &["dmg", "pkg", "ipa", "aab", "apk", "xcarchive", "msi", "msix", "deb", "rpm", "appimage"];

/// Folders that hold what others made and a tool downloaded; a package there is theirs.
const DOWNLOADED: &[&str] =
    &["node_modules", ".venv", "venv", "Pods", ".gradle", ".cache", "__pycache__", "checkouts", "SourcePackages"];

/// The packages under `dir`, by file name. None when part of it can't be read: what can't
/// be checked may hold one.
pub fn find(dir: &Path) -> Option<Vec<String>> {
    let mut out = Vec::new();
    if !dir.file_name().is_some_and(|n| downloaded(&n.to_string_lossy())) {
        walk(dir, Path::new(""), &mut out)?;
    }
    out.sort();
    Some(out)
}

/// The one entry at `root/rel`, when it is a package itself: its name.
pub fn single(root: &Path, rel: &str) -> Option<String> {
    let rel = Path::new(rel);
    let name = rel.file_name()?.to_string_lossy().into_owned();
    let ext = rel.extension()?.to_string_lossy().to_lowercase();
    let m = fs::symlink_metadata(root.join(rel)).ok()?;
    let package = PACKAGES.contains(&ext.as_str()) && m.is_dir() == (ext == "xcarchive") && !m.file_type().is_symlink();
    (package && !scrap(rel.parent().unwrap_or(Path::new("")), &name, &ext)).then_some(name)
}

fn downloaded(name: &str) -> bool {
    DOWNLOADED.contains(&name)
}

fn walk(dir: &Path, rel: &Path, out: &mut Vec<String>) -> Option<()> {
    for e in fs::read_dir(dir).ok()? {
        let e = e.ok()?;
        // A link isn't followed: removing the folder removes the link, not what it points at.
        let ft = e.file_type().ok()?;
        let name = e.file_name().to_string_lossy().into_owned();
        let ext = Path::new(&name).extension().map(|x| x.to_string_lossy().to_lowercase()).unwrap_or_default();
        let package = PACKAGES.contains(&ext.as_str()) && ft.is_dir() == (ext == "xcarchive") && !ft.is_symlink();
        if package {
            if !scrap(rel, &name, &ext) {
                out.push(name);
            }
        } else if ft.is_dir() && !downloaded(&name) {
            walk(&e.path(), &rel.join(&name), out)?;
        }
    }
    Some(())
}

/// A debug build, or a step on the way to a package: the next build makes it again, and
/// nobody ships it. Android's tools write both for every build.
fn scrap(rel: &Path, name: &str, ext: &str) -> bool {
    let android = ext == "apk" || ext == "aab";
    rel.components().any(|c| {
        let c = c.as_os_str().to_string_lossy().to_lowercase();
        // `freeDebug`, `androidTest` and `intermediates` are Gradle's own folder names.
        c == "debug" || (android && (c.ends_with("debug") || c == "androidtest" || c == "intermediates"))
    }) || (android && name.to_lowercase().split(|c: char| !c.is_alphanumeric()).any(|w| w == "debug"))
}

/// Up to three names, and how many more there are.
pub fn shown(names: &[String]) -> String {
    let more = names.len().saturating_sub(3);
    let list = names.iter().take(3).cloned().collect::<Vec<_>>().join(", ");
    if more > 0 { format!("{list} +{more}") } else { list }
}

/// What keeps a build folder, if anything.
pub fn blocker(dir: &Path) -> Option<Fact> {
    match find(dir) {
        None => Some(Fact::new("release_files_unknown", &[])),
        Some(n) if n.is_empty() => None,
        Some(n) => Some(Fact::new("release_files", &[("n", n.len().to_string()), ("names", shown(&n))])),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(files: &[&str]) -> Vec<String> {
        let t = tempfile::tempdir().unwrap();
        let dir = t.path().join("target");
        fs::create_dir_all(&dir).unwrap();
        for f in files {
            let p = dir.join(f);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(p, "x").unwrap();
        }
        find(&dir).unwrap()
    }

    #[test]
    fn finds_packages_at_any_depth() {
        assert_eq!(
            found(&["release/bundle/dmg/App_1.0.dmg", "a/b/c/d/e/Store.PKG", "outputs/bundle/release/app-release.aab"]),
            ["App_1.0.dmg", "Store.PKG", "app-release.aab"]
        );
        assert_eq!(found(&["App.xcarchive/Info.plist", "App.xcarchive/Products/in.pkg"]), ["App.xcarchive"]);
        assert_eq!(found(&["release/Debugger-1.0.dmg"]), ["Debugger-1.0.dmg"], "only the whole word");
    }

    #[test]
    fn debug_builds_steps_and_downloads_are_not_releases() {
        let none: Vec<String> = vec![];
        assert_eq!(
            found(&[
                "debug/bundle/dmg/App.dmg",
                "outputs/apk/freeDebug/app.apk",
                "outputs/flutter-apk/app-debug.apk",
                "outputs/apk/androidTest/t.apk",
                "intermediates/intermediary_bundle/release/x.aab",
                "checkouts/Sparkle/Tests/test.pkg",
                "web/node_modules/x/installer.dmg",
                "release/app.rlib",
                "a.xcarchive",
                "dir.pkg/readme",
            ]),
            none
        );
    }

    #[test]
    fn a_link_is_not_followed_and_an_unreadable_folder_is_unknown() {
        use std::os::unix::fs::{symlink, PermissionsExt};
        let t = tempfile::tempdir().unwrap();
        let (dir, away) = (t.path().join("dist"), t.path().join("away"));
        fs::create_dir_all(dir.join("shut")).unwrap();
        fs::create_dir_all(&away).unwrap();
        fs::write(away.join("App.dmg"), "x").unwrap();
        symlink(&away, dir.join("link")).unwrap();
        symlink(away.join("App.dmg"), dir.join("App.dmg")).unwrap();
        assert_eq!(find(&dir), Some(vec![]));
        fs::set_permissions(dir.join("shut"), fs::Permissions::from_mode(0o000)).unwrap();
        let shut = find(&dir);
        fs::set_permissions(dir.join("shut"), fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!(shut, None);
    }
}
