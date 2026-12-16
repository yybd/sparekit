//! Files inside a build folder that no build makes: a `.env`, a signing key, a local
//! settings file. A folder's name (`build`, `dist`, `out`) says what a tool would put
//! there, not what a person did. These are listed with the worktree's other git-ignored
//! files, so they are copied out before it is removed and `restore` puts them back.

use std::fs;
use std::path::Path;

/// Folders a package manager fills with other people's files, test keys included.
const DOWNLOADED: &[&str] =
    &["node_modules", ".venv", "venv", "Pods", ".gradle", "__pycache__", "checkouts", "SourcePackages", "site-packages"];

const EXTENSIONS: &[&str] = &["pem", "key", "p8", "p12", "pfx", "jks", "keystore", "mobileprovision"];

const NAMES: &[&str] = &[
    "id_rsa", "id_ed25519", "id_ecdsa", "local.properties", "local.settings.json",
    "credentials.json", "secrets.json", "secrets.yaml", "secrets.yml",
];

/// `.env.example` and the like hold no values.
const TEMPLATES: &[&str] = &["example", "sample", "template", "dist", "defaults"];

fn local(name: &str, more: &[String]) -> bool {
    if more.iter().any(|p| crate::settings::matches(p, name)) {
        return true;
    }
    let n = name.to_lowercase();
    if n == ".env" {
        return true;
    }
    if let Some(rest) = n.strip_prefix(".env.") {
        return !TEMPLATES.contains(&rest);
    }
    NAMES.contains(&n.as_str()) || Path::new(&n).extension().is_some_and(|x| EXTENSIONS.contains(&x.to_string_lossy().as_ref()))
}

/// Such files under `root/rel`, as paths relative to `root`. None when part of the folder
/// can't be read: what can't be checked may hold one.
pub fn find(root: &Path, rel: &str, more: &[String]) -> Option<Vec<String>> {
    let mut out = Vec::new();
    let name = rel.rsplit('/').next().unwrap_or(rel);
    if !DOWNLOADED.contains(&name) {
        walk(&root.join(rel), rel, more, &mut out)?;
    }
    out.sort();
    Some(out)
}

fn walk(dir: &Path, rel: &str, more: &[String], out: &mut Vec<String>) -> Option<()> {
    for e in fs::read_dir(dir).ok()? {
        let e = e.ok()?;
        let ft = e.file_type().ok()?;
        let name = e.file_name().to_string_lossy().into_owned();
        // A link is kept as a link and never followed.
        if ft.is_dir() {
            if !DOWNLOADED.contains(&name.as_str()) {
                walk(&e.path(), &format!("{rel}/{name}"), more, out)?;
            }
        } else if local(&name, more) {
            out.push(format!("{rel}/{name}"));
        }
    }
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        for n in [".env", ".env.local", ".ENV.production", "release.keystore", "AuthKey_X.p8", "server.pem", "id_ed25519", "local.properties"] {
            assert!(local(n, &[]), "{n}");
        }
        for n in [".env.example", "index.js", "env", "app.o", "keys.txt", ".environment"] {
            assert!(!local(n, &[]), "{n}");
        }
        assert!(local("app.sqlite", &["*.sqlite".to_string()]));
        {
        }
    }

    #[test]
    fn finds_them_below_and_skips_downloaded_folders() {
        let t = tempfile::tempdir().unwrap();
        let r = t.path();
        fs::create_dir_all(r.join("build/a/b")).unwrap();
        fs::create_dir_all(r.join("build/node_modules/x")).unwrap();
        fs::write(r.join("build/.env"), "A=1").unwrap();
        fs::write(r.join("build/a/b/up.keystore"), "k").unwrap();
        fs::write(r.join("build/a/main.o"), "o").unwrap();
        fs::write(r.join("build/node_modules/x/test.pem"), "p").unwrap();
        assert_eq!(find(r, "build", &[]).unwrap(), vec!["build/.env".to_string(), "build/a/b/up.keystore".to_string()]);
        fs::create_dir_all(r.join("node_modules")).unwrap();
        fs::write(r.join("node_modules/.env"), "A=1").unwrap();
        assert!(find(r, "node_modules", &[]).unwrap().is_empty());
        assert!(find(r, "missing", &[]).is_none());
    }
}
