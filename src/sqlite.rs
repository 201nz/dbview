//! SQLite backend. Files are opened read-only.

use anyhow::{Context, Result};
use rusqlite::types::ValueRef;
use rusqlite::{Connection, OpenFlags};

use crate::db::{Page, PageQuery, TableInfo, bytes_display};

pub struct SqliteDb {
    conn: Connection,
    pub version: String,
}

pub fn quote_ident(s: &str) -> String {
    format!("\"{}\"", s.replace('"', "\"\""))
}

impl SqliteDb {
    pub fn open(path: &str) -> Result<Self> {
        let flags = OpenFlags::SQLITE_OPEN_READ_ONLY
            | OpenFlags::SQLITE_OPEN_URI
            | OpenFlags::SQLITE_OPEN_NO_MUTEX;
        let conn = Connection::open_with_flags(path, flags)
            .with_context(|| format!("could not open {path}"))?;
        // Opening is lazy: read the schema now so a non-database file fails here, not later.
        conn.query_row("SELECT count(*) FROM sqlite_master", [], |_| Ok(()))
            .with_context(|| format!("could not read {path}"))?;
        let version: String = conn.query_row("SELECT sqlite_version()", [], |r| r.get(0))?;
        Ok(Self {
            conn,
            version: format!("SQLite {version}"),
        })
    }

    /// `main` plus any attached databases.
    pub fn databases(&mut self) -> Result<Vec<String>> {
        let mut st = self.conn.prepare("PRAGMA database_list")?;
        let names = st
            .query_map([], |r| r.get::<_, String>(1))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(names.into_iter().filter(|n| n != "temp").collect())
    }

    pub fn tables(&mut self, db: &str) -> Result<Vec<TableInfo>> {
        let sql = format!(
            "SELECT name, type FROM {}.sqlite_master \
             WHERE type IN ('table', 'view') AND name NOT LIKE 'sqlite\\_%' ESCAPE '\\' \
             ORDER BY name",
            quote_ident(db)
        );
        let mut st = self.conn.prepare(&sql)?;
        let tables = st
            .query_map([], |r| {
                Ok(TableInfo {
                    name: r.get(0)?,
                    kind: r.get::<_, String>(1)?.to_uppercase(),
                    rows: None,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(tables)
    }

    pub fn page(&mut self, q: &PageQuery) -> Result<Page> {
        let mut st = self.conn.prepare(&q.sql(quote_ident))?;
        let columns: Vec<String> = st.column_names().into_iter().map(String::from).collect();
        let n = columns.len();
        // SQLite columns are loosely typed, so a column counts as numeric when every
        // non-NULL value on this page is an INTEGER or REAL.
        let mut all_numbers = vec![true; n];
        let mut any_number = vec![false; n];
        let mut rows = Vec::new();
        let mut result = st.query([])?;
        while let Some(row) = result.next()? {
            let mut out = Vec::with_capacity(n);
            for i in 0..n {
                let v = row.get_ref(i)?;
                match v {
                    ValueRef::Integer(_) | ValueRef::Real(_) => any_number[i] = true,
                    ValueRef::Text(_) | ValueRef::Blob(_) => all_numbers[i] = false,
                    ValueRef::Null => {}
                }
                out.push(format_value(v));
            }
            rows.push(out);
        }
        let has_more = rows.len() > q.limit;
        rows.truncate(q.limit);
        let numeric = (0..n).map(|i| all_numbers[i] && any_number[i]).collect();
        Ok(Page {
            columns,
            numeric,
            rows,
            has_more,
        })
    }
}

fn format_value(v: ValueRef) -> Option<String> {
    Some(match v {
        ValueRef::Null => return None,
        ValueRef::Integer(i) => i.to_string(),
        ValueRef::Real(f) => format!("{f:?}"),
        ValueRef::Text(t) => String::from_utf8_lossy(t).into_owned(),
        ValueRef::Blob(b) => match std::str::from_utf8(b) {
            Ok(s) => s.to_string(),
            Err(_) => bytes_display(b),
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_tables_and_pages() {
        let dir = std::env::temp_dir().join(format!("dg-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("t.db");
        let _ = std::fs::remove_file(&path);
        {
            let c = Connection::open(&path).unwrap();
            c.execute_batch(
                "CREATE TABLE people (id INTEGER PRIMARY KEY, name TEXT, score REAL, pic BLOB);
                 INSERT INTO people VALUES (1, 'ann', 1.5, x'00ff'), (2, 'bob', NULL, NULL),
                                           (3, 'cy', 3.0, NULL);
                 CREATE VIEW v AS SELECT name FROM people;",
            )
            .unwrap();
        }
        let mut db = SqliteDb::open(path.to_str().unwrap()).unwrap();
        assert_eq!(db.databases().unwrap(), vec!["main"]);
        let tables = db.tables("main").unwrap();
        let names: Vec<_> = tables
            .iter()
            .map(|t| (t.name.as_str(), t.kind.as_str()))
            .collect();
        assert_eq!(names, vec![("people", "TABLE"), ("v", "VIEW")]);

        let q = PageQuery {
            db: "main",
            table: "people",
            filter: "id > 1",
            order: Some(("id", true)),
            limit: 1,
            offset: 0,
        };
        let page = db.page(&q).unwrap();
        assert_eq!(page.columns, vec!["id", "name", "score", "pic"]);
        assert_eq!(
            page.rows,
            vec![vec![
                Some("3".into()),
                Some("cy".into()),
                Some("3.0".into()),
                None
            ]]
        );
        assert!(page.has_more);
        assert_eq!(page.numeric, vec![true, false, true, false]);

        let all = db
            .page(&PageQuery {
                filter: "",
                order: None,
                limit: 10,
                ..q
            })
            .unwrap();
        assert_eq!(all.rows[0][3].as_deref(), Some("0x00ff"));
        assert!(!all.has_more);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn rejects_non_database_files() {
        let dir = std::env::temp_dir().join(format!("dg-test-bad-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("not.db");
        std::fs::write(&path, "hello, this is not a database file at all........").unwrap();
        assert!(SqliteDb::open(path.to_str().unwrap()).is_err());
        assert!(SqliteDb::open(dir.join("missing.db").to_str().unwrap()).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
