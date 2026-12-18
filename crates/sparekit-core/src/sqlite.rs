//! Reading a program's SQLite file: an agent's list of chats. SQLite is linked in, so the
//! answer doesn't depend on a `sqlite3` program being installed, and is the same on every
//! system.

use rusqlite::types::ValueRef;
use rusqlite::{Connection, OpenFlags};
use serde_json::{Map, Value};
use std::path::Path;

/// A query's rows, each a map from column to value. Opened read-only, and if that fails
/// (the folder can't take a lock file) as the file stands, without its write-ahead log:
/// only when that log holds nothing. What is in it and not yet in the file may be the one
/// open conversation, so a file read without it is not a list that was read. None when the
/// file can't be read as a whole: never part of a list.
pub fn rows(db: &Path, sql: &str) -> Option<Vec<Value>> {
    let p = db.to_string_lossy();
    run(&format!("file:{p}?mode=ro"), sql).or_else(|| {
        let waiting = match std::fs::metadata(format!("{p}-wal")) {
            Ok(m) => m.len() > 0,
            Err(e) => e.kind() != std::io::ErrorKind::NotFound,
        };
        if waiting { None } else { run(&format!("file:{p}?immutable=1"), sql) }
    })
}

fn run(uri: &str, sql: &str) -> Option<Vec<Value>> {
    let c = Connection::open_with_flags(uri, OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_URI | OpenFlags::SQLITE_OPEN_NO_MUTEX).ok()?;
    // A file its owner is writing right now isn't waited for: it wasn't read.
    c.busy_timeout(std::time::Duration::ZERO).ok()?;
    let mut st = c.prepare(sql).ok()?;
    let names: Vec<String> = st.column_names().map(str::to_string).collect();
    let mut found = st.query([]).ok()?;
    let mut out = vec![];
    loop {
        let Some(row) = found.next().ok()? else { return Some(out) };
        let mut m = Map::new();
        for (i, name) in names.iter().enumerate() {
            let v = match row.get_ref(i).ok()? {
                ValueRef::Null => Value::Null,
                ValueRef::Integer(n) => n.into(),
                ValueRef::Real(f) => serde_json::Number::from_f64(f).map_or(Value::Null, Value::Number),
                ValueRef::Text(t) | ValueRef::Blob(t) => String::from_utf8_lossy(t).into_owned().into(),
            };
            m.insert(name.clone(), v);
        }
        out.push(Value::Object(m));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_come_back_by_column_and_a_file_that_is_not_a_database_is_not_read() {
        let t = tempfile::tempdir().unwrap();
        let db = t.path().join("a file.db");
        let c = Connection::open(&db).unwrap();
        c.execute_batch("create table t (a text, n integer, x real, b blob, z); insert into t values ('שלום', 7, 1.5, cast('raw' as blob), null);").unwrap();
        drop(c);
        let r = rows(&db, "select a, n, x, b, z, n * 2 twice from t").unwrap();
        assert_eq!(r, [serde_json::json!({"a": "שלום", "n": 7, "x": 1.5, "b": "raw", "z": null, "twice": 14})]);
        assert_eq!(rows(&db, "select a from t where n = 0").unwrap(), Vec::<Value>::new());
        assert_eq!(rows(&db, "select a from nothing"), None);
        // It is opened to read: nothing can be written through it.
        assert_eq!(rows(&db, "delete from t"), None);
        assert_eq!(rows(&db, "select count(*) n from t").unwrap()[0]["n"], 1);
        std::fs::write(t.path().join("bad.db"), "not a database").unwrap();
        assert_eq!(rows(&t.path().join("bad.db"), "select 1"), None);
        assert_eq!(rows(&t.path().join("none.db"), "select 1"), None);
    }
}
