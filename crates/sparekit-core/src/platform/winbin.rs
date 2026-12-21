//! The Recycle Bin, by its text: how a thing is named in it and the note Windows keeps beside
//! it. `windows` moves and writes; this works on paths' text and bytes, so its tests run on
//! every system.
//!
//! Each user's bin is a folder, `<drive>\$Recycle.Bin\<SID>`. A thing in it is renamed
//! `$R` and six letters or digits, with its extension; beside it a note named `$I` with the
//! same six says where it was and when it went (version 2, the one Windows 10 and 11 write):
//! with it, Explorer lists the thing and can put it back. sparekit moves by renaming within
//! the drive, as on the other systems: nothing is ever deleted for good on the way, whether
//! the bin is full or turned off.

use super::winpath::{one_form, parts};

/// The folder is a user's Recycle Bin: its parent is `$Recycle.Bin`.
pub fn is_bin(dir: &str) -> bool {
    let p = parts(dir);
    p.len() >= 2 && p[p.len() - 2] == "$RECYCLE.BIN"
}

/// The name a thing called `name` takes in the bin; `seed` makes the six (another seed,
/// another name, when one is taken).
pub fn name_in_bin(name: &str, seed: u64) -> String {
    const ABC: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789";
    let mut x = seed;
    let six: String = (0..6)
        .map(|_| {
            let c = ABC[(x % 36) as usize] as char;
            x /= 36;
            c
        })
        .collect();
    let ext = match name.rfind('.') {
        Some(i) if i > 0 => &name[i..],
        _ => "",
    };
    format!("$R{six}{ext}")
}

/// The note beside a thing in the bin: `$I…` for `$R…`, in the same folder. None for a thing
/// that isn't in a bin, or not under a bin's name.
pub fn note_of(to: &str) -> Option<String> {
    let to = one_form(to);
    let cut = to.rfind('\\')?;
    let (dir, name) = (&to[..cut], &to[cut + 1..]);
    (is_bin(dir) && name.starts_with("$R") && name.len() > 2).then(|| format!(r"{dir}\$I{}", &name[2..]))
}

/// A note of Windows's own beside the things in a bin, not a thing put there: `$I…`, and the
/// folder's `desktop.ini`.
pub fn is_note(name: &str) -> bool {
    name.starts_with("$I") || name.eq_ignore_ascii_case("desktop.ini")
}

/// The note's bytes: version 2, the size, when it went (Windows's time: 100 ns since 1601),
/// and where it was, its length in characters with the closing zero.
pub fn note(from: &str, size: u64, unix_secs: u64) -> Vec<u8> {
    let path: Vec<u16> = one_form(from).encode_utf16().chain(std::iter::once(0)).collect();
    let when = (unix_secs + 11_644_473_600) * 10_000_000;
    let mut b = Vec::with_capacity(28 + path.len() * 2);
    b.extend(2u64.to_le_bytes());
    b.extend(size.to_le_bytes());
    b.extend(when.to_le_bytes());
    b.extend((path.len() as u32).to_le_bytes());
    b.extend(path.iter().flat_map(|c| c.to_le_bytes()));
    b
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_thing_in_the_bin_is_named_as_windows_names_it() {
        let bin = r"C:\$Recycle.Bin\S-1-5-21-1-2-3-1001";
        assert!(is_bin(bin) && is_bin(r"\\?\c:\$RECYCLE.BIN\S-1-5-21-1-2-3-1001\"));
        assert!(!is_bin(r"C:\Users\me\held") && !is_bin(r"C:\$Recycle.Bin") && !is_bin("/tmp/trash"));
        let n = name_in_bin("node_modules", 123_456_789);
        assert!(n.starts_with("$R") && n.len() == 8 && n[2..].bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit()), "{n}");
        assert!(name_in_bin("report.final.pdf", 1).ends_with(".pdf") && !name_in_bin(".cache", 1).contains('.'));
        assert_ne!(name_in_bin("x", 1), name_in_bin("x", 2));
        assert_eq!(note_of(&format!(r"{bin}\$RAB12CD.pdf")).as_deref(), Some(&*format!(r"{bin}\$IAB12CD.pdf")));
        assert_eq!(note_of(r"C:\Users\me\held\1-2\node_modules"), None, "sparekit's own folder has no notes");
        assert!(is_note("$IAB12CD") && is_note("Desktop.ini") && !is_note("$RAB12CD") && !is_note("node_modules"));
    }

    /// The note, byte by byte, as Windows 10 and 11 write it.
    #[test]
    fn the_note_says_where_a_thing_was_and_when_it_went() {
        let b = note(r"\\?\C:\Users\me\repo\node_modules", 4096, 0);
        let path: Vec<u16> = r"C:\Users\me\repo\node_modules".encode_utf16().chain([0]).collect();
        assert_eq!(b.len(), 28 + path.len() * 2);
        assert_eq!(u64::from_le_bytes(b[0..8].try_into().unwrap()), 2, "version 2");
        assert_eq!(u64::from_le_bytes(b[8..16].try_into().unwrap()), 4096);
        assert_eq!(u64::from_le_bytes(b[16..24].try_into().unwrap()), 116_444_736_000_000_000, "1970 in Windows's time");
        assert_eq!(u32::from_le_bytes(b[24..28].try_into().unwrap()) as usize, path.len());
        assert_eq!(b[28..].chunks(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<_>>(), path, "in its one form");
    }
}
