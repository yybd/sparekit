//! What is in the Trash: all of it, whoever put it there. Read only; emptying it is the
//! person's to do.

use crate::size::{measure_all, Tree};
use serde::Serialize;
use std::collections::HashMap;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

#[derive(Clone, Debug, Default, Serialize, PartialEq)]
pub struct InTrash {
    /// The least that emptying it gives back. None when macOS doesn't let sparekit look:
    /// that takes full disk access.
    pub bytes: Option<u64>,
    pub items: usize,
    /// Some items aren't measured yet, so `bytes` is still growing.
    pub measuring: bool,
}

/// An item as it was when measured: a name is used again after the Trash is emptied.
type Key = (PathBuf, u64, i64);

/// Sizes already measured. What lies in the Trash doesn't change, so each item is walked once.
#[derive(Default)]
struct Sizes {
    known: HashMap<Key, u64>,
    busy: bool,
}

static SIZES: Mutex<Option<Sizes>> = Mutex::new(None);

fn items(dir: &Path) -> std::io::Result<Vec<Key>> {
    let all = match std::fs::read_dir(dir) {
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(vec![]),
        all => all?,
    };
    Ok(all
        .flatten()
        .filter(|e| e.file_name() != ".DS_Store" && !crate::platform::trash_note(&e.file_name().to_string_lossy()))
        .filter_map(|e| e.metadata().ok().map(|m| crate::platform::meta(&m)).map(|m| (e.path(), m.ino, m.changed)))
        .collect())
}

fn size(keys: &[Key]) -> Vec<u64> {
    let trees: Vec<Tree> = keys.iter().map(|k| Tree { path: k.0.clone(), frees: true }).collect();
    measure_all(&trees).into_iter().map(|m| m.frees.unwrap_or(m.bytes)).collect()
}

/// Answers at once, with what is measured so far; new items are measured behind it.
pub fn look(dir: &Path) -> InTrash {
    let Ok(all) = items(dir) else { return InTrash::default() };
    let mut lock = SIZES.lock().unwrap();
    let sizes = lock.get_or_insert_default();
    sizes.known.retain(|k, _| all.contains(k) || !crate::util::inside(&k.0, dir));
    let new: Vec<Key> = all.iter().filter(|k| !sizes.known.contains_key(*k)).cloned().collect();
    let out = InTrash {
        bytes: Some(all.iter().filter_map(|k| sizes.known.get(k)).sum()),
        items: all.len(),
        measuring: !new.is_empty(),
    };
    if !new.is_empty() && !sizes.busy {
        sizes.busy = true;
        std::thread::spawn(move || {
            let got = size(&new);
            let mut lock = SIZES.lock().unwrap();
            let sizes = lock.get_or_insert_default();
            sizes.known.extend(new.into_iter().zip(got));
            sizes.busy = false;
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    #[test]
    fn everything_in_the_trash_counts_until_it_is_emptied() {
        let base = std::env::temp_dir().join(format!("sparekit-trash-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let dir = base.join("trash");
        assert_eq!(look(&dir), InTrash { bytes: Some(0), items: 0, measuring: false });
        std::fs::create_dir_all(dir.join("folder/deep")).unwrap();
        // On the disk before it is measured: until then APFS can say a new file owns no blocks
        // of its own, and under load the measuring started before that.
        let put = |p: &str, b: u8, n: usize| {
            use std::io::Write;
            let mut f = std::fs::File::create(dir.join(p)).unwrap();
            f.write_all(&vec![b; n]).unwrap();
            f.sync_all().unwrap();
        };
        put("folder/deep/a", 1, 200_000);
        put("file", 2, 100_000);
        std::fs::write(dir.join(".DS_Store"), "x").unwrap();
        let until = Instant::now() + Duration::from_secs(20);
        while look(&dir).measuring && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(20));
        }
        let full = look(&dir);
        assert!(!full.measuring && full.items == 2 && full.bytes.unwrap() >= 300_000, "{full:?}");
        std::fs::remove_dir_all(dir.join("folder")).unwrap();
        let less = look(&dir);
        assert!(less.items == 1 && less.bytes.unwrap() < 200_000, "{less:?}");
        // A Trash that can't be read isn't an empty one.
        std::fs::write(base.join("not-a-folder"), "x").unwrap();
        assert_eq!(look(&base.join("not-a-folder")).bytes, None);
        std::fs::remove_dir_all(&base).unwrap();
    }
}
