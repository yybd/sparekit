//! A Windows path's one form, and whether one path is inside another, worked on the text
//! of the path, so its tests run on every system; `windows` calls it with real paths.
//!
//! The same folder is written many ways: `canonicalize` gives `\\?\C:\…`, git prints
//! `C:/…`, a person types `c:\…\`, and case doesn't count. A missed match means a folder in
//! use looks free, so every comparison goes through here.

/// The one form: no `\\?\` (a `\\?\UNC\server\share` is `\\server\share`), `\` between
/// folders and never two, the drive letter in capitals, no `\` at the end but a drive's
/// own. Case is kept: it is compared apart, in `inside`.
pub fn one_form(s: &str) -> String {
    let s = if let Some(rest) = s.strip_prefix(r"\\?\UNC\").or_else(|| s.strip_prefix("//?/UNC/")) {
        format!(r"\\{rest}")
    } else {
        s.strip_prefix(r"\\?\").or_else(|| s.strip_prefix(r"\??\")).or_else(|| s.strip_prefix("//?/")).unwrap_or(s).to_string()
    };
    let s = s.replace('/', "\\");
    let unc = s.starts_with(r"\\");
    let mut out = String::with_capacity(s.len());
    if unc {
        out.push_str(r"\\");
    }
    let mut last_sep = unc;
    for c in s.chars().skip(if unc { 2 } else { 0 }) {
        if c == '\\' {
            if !last_sep {
                out.push(c);
            }
            last_sep = true;
        } else {
            out.push(c);
            last_sep = false;
        }
    }
    let b = out.as_bytes();
    if b.len() >= 2 && b[1] == b':' && b[0].is_ascii_alphabetic() {
        out.replace_range(0..1, &out[0..1].to_ascii_uppercase());
    }
    // `C:\` keeps its `\`: `C:` alone is the drive's current folder, another place.
    while out.ends_with('\\') && !(out.len() == 3 && out.as_bytes()[1] == b':') && out != r"\\" {
        out.pop();
    }
    out
}

/// The folders of a path, the server of `\\server\share` marked apart from a folder of the
/// same name.
pub fn parts(s: &str) -> Vec<String> {
    let f = one_form(s);
    let mut v: Vec<String> = Vec::new();
    if f.starts_with(r"\\") {
        v.push(r"\\".into());
    }
    v.extend(f.split('\\').filter(|c| !c.is_empty()).map(|c| c.chars().flat_map(char::to_uppercase).collect()));
    v
}

/// `p` is `dir` or inside it, folder by folder, whatever the spelling and the case.
pub fn inside(p: &str, dir: &str) -> bool {
    let (p, d) = (parts(p), parts(dir));
    !d.is_empty() && p.len() >= d.len() && p[..d.len()] == d[..]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_spelling_of_a_path_comes_to_one_form() {
        for (given, form) in [
            (r"\\?\C:\Users\me\repo", r"C:\Users\me\repo"),
            ("C:/Users/me/repo", r"C:\Users\me\repo"),
            (r"c:\Users\me\repo\", r"C:\Users\me\repo"),
            (r"C:\Users\\me\repo\\", r"C:\Users\me\repo"),
            (r"\\?\UNC\server\share\repo", r"\\server\share\repo"),
            (r"\\server\share\repo\", r"\\server\share\repo"),
            (r"\??\C:\x", r"C:\x"),
            (r"C:\", r"C:\"),
            (r"\\?\C:\", r"C:\"),
            (r"C:\Users\Me\Repo", r"C:\Users\Me\Repo"),
        ] {
            assert_eq!(one_form(given), form, "{given}");
        }
    }

    #[test]
    fn inside_is_by_folder_whatever_the_case_and_spelling() {
        assert!(inside(r"\\?\C:\Users\me\repo\target", "c:/users/ME/repo"));
        assert!(inside(r"C:\Users\me\repo", r"C:\Users\me\repo\"));
        assert!(inside(r"C:\Users\me\repo", r"C:\"));
        assert!(inside(r"\\server\share\repo\x", r"\\?\UNC\server\share"));
        assert!(inside(r"C:\Users\me\ÄRGER\x", r"C:\Users\me\ärger"), "case counts in no alphabet");
        // A folder whose name starts the same is another folder.
        assert!(!inside(r"C:\Users\me\repo-2", r"C:\Users\me\repo"));
        assert!(!inside(r"D:\Users\me\repo", r"C:\Users\me\repo"));
        assert!(!inside(r"C:\Users\me", r"C:\Users\me\repo"));
        // A server is not a folder of the same name.
        assert!(!inside(r"C:\server\share", r"\\server\share"));
        assert!(!inside(r"C:\x", ""));
    }
}
