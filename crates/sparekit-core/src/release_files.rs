//! Finished packages inside build folders: an installer, a store upload, an Xcode archive.
//! A rebuild makes another one, not that one: the signature, the version and the debug
//! symbols that match a shipped copy are gone. A build folder that holds one is kept.

use crate::model::Fact;
use std::fs;
use std::path::Path;

const PACKAGES: &[&str] = &["dmg", "pkg", "ipa", "aab", "apk", "xcarchive", "msi", "msix", "deb", "rpm", "appimage", "exe", "app", "dsym", "zip"];

/// These are folders, the others are files.
const FOLDERS: &[&str] = &["xcarchive", "app", "dsym"];

/// Whether the entry at `p` is a finished package by its name and shape. An app counts when
/// it is signed, and a zip when its name carries a version: most others are parts of a build.
fn is_package(p: &Path, name: &str, ext: &str, ft: fs::FileType) -> bool {
    PACKAGES.contains(&ext)
        && ft.is_dir() == FOLDERS.contains(&ext)
        && !ft.is_symlink()
        && match ext {
            "app" => p.join("Contents/_CodeSignature").is_dir() || p.join("_CodeSignature").is_dir(),
            "zip" => name.as_bytes().windows(3).any(|w| w[0].is_ascii_digit() && w[1] == b'.' && w[2].is_ascii_digit()),
            _ => true,
        }
}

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
    (is_package(&root.join(rel), &name, &ext, m.file_type()) && !scrap(rel.parent().unwrap_or(Path::new("")), &name, &ext)).then_some(name)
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
        if is_package(&e.path(), &name, &ext, ft) {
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
        // Xcode puts every build in `<configuration>-<platform>`, and its steps in
        // `Intermediates.noindex`; Cargo puts its own in `deps`. A simulator's build ships nowhere.
        c == "debug" || c.starts_with("debug-") || c.ends_with("simulator") || c == "intermediates.noindex" || c == "deps"
            || (android && (c.ends_with("debug") || c == "androidtest" || c == "intermediates"))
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
    #[cfg(unix)]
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
