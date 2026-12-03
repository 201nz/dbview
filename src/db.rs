//! Database access: shared types, a `Db` that dispatches to a backend, and the MySQL backend.

use std::time::Duration;

use anyhow::{Context, Result};
use mysql::consts::ColumnType;
use mysql::prelude::*;
use mysql::{Conn, OptsBuilder, Value};

use crate::sqlite::SqliteDb;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Backend {
    #[default]
    MySql,
    Sqlite,
}

#[derive(Clone, Debug, Default)]
pub struct ConnParams {
    pub backend: Backend,
    /// SQLite database file.
    pub path: String,
    pub host: String,
    pub port: u16,
    pub user: String,
    pub password: String,
    /// Unix socket path; when set it is used instead of host/port.
    pub socket: String,
}

impl ConnParams {
    pub fn label(&self) -> String {
        if self.backend == Backend::Sqlite {
            self.path.clone()
        } else if self.socket.is_empty() {
            format!("{}@{}:{}", self.user, self.host, self.port)
        } else {
            format!("{}@{}", self.user, self.socket)
        }
    }
}

#[derive(Clone, Debug)]
pub struct TableInfo {
    pub name: String,
    pub kind: String,
    /// Estimated row count from information_schema (exact for MyISAM, approximate for InnoDB).
    pub rows: Option<u64>,
}

#[derive(Clone, Debug, Default)]
pub struct Page {
    pub columns: Vec<String>,
    pub numeric: Vec<bool>,
    /// `None` is SQL NULL.
    pub rows: Vec<Vec<Option<String>>>,
    pub has_more: bool,
}

pub struct PageQuery<'a> {
    pub db: &'a str,
    pub table: &'a str,
    /// Raw SQL WHERE clause (without the WHERE keyword); empty for none.
    pub filter: &'a str,
    /// Column name and `true` for descending.
    pub order: Option<(&'a str, bool)>,
    pub limit: usize,
    pub offset: usize,
}

pub enum Db {
    MySql(MySqlDb),
    Sqlite(SqliteDb),
}

impl Db {
    pub fn connect(p: &ConnParams) -> Result<Self> {
        Ok(match p.backend {
            Backend::MySql => Db::MySql(MySqlDb::connect(p)?),
            Backend::Sqlite => Db::Sqlite(SqliteDb::open(&p.path)?),
        })
    }

    pub fn version(&self) -> &str {
        match self {
            Db::MySql(d) => &d.version,
            Db::Sqlite(d) => &d.version,
        }
    }

    pub fn databases(&mut self) -> Result<Vec<String>> {
        match self {
            Db::MySql(d) => d.databases(),
            Db::Sqlite(d) => d.databases(),
        }
    }

    pub fn tables(&mut self, db: &str) -> Result<Vec<TableInfo>> {
        match self {
            Db::MySql(d) => d.tables(db),
            Db::Sqlite(d) => d.tables(db),
        }
    }

    pub fn page(&mut self, q: &PageQuery) -> Result<Page> {
        match self {
            Db::MySql(d) => d.page(q),
            Db::Sqlite(d) => d.page(q),
        }
    }
}

pub struct MySqlDb {
    conn: Conn,
    pub version: String,
}

pub fn quote_ident(s: &str) -> String {
    format!("`{}`", s.replace('`', "``"))
}

impl PageQuery<'_> {
    /// Build the SELECT, quoting identifiers with the backend's `quote` function.
    pub fn sql(&self, quote: fn(&str) -> String) -> String {
        let mut sql = format!("SELECT * FROM {}.{}", quote(self.db), quote(self.table));
        if !self.filter.trim().is_empty() {
            sql.push_str(" WHERE ");
            sql.push_str(self.filter.trim());
        }
        if let Some((col, desc)) = self.order {
            sql.push_str(" ORDER BY ");
            sql.push_str(&quote(col));
            sql.push_str(if desc { " DESC" } else { " ASC" });
        }
        // Fetch one extra row to learn whether another page exists without a COUNT(*).
        sql.push_str(&format!(" LIMIT {} OFFSET {}", self.limit + 1, self.offset));
        sql
    }
}

impl MySqlDb {
    fn connect(p: &ConnParams) -> Result<Self> {
        let mut opts = OptsBuilder::new()
            .user(Some(p.user.clone()))
            .pass((!p.password.is_empty()).then(|| p.password.clone()))
            .tcp_connect_timeout(Some(Duration::from_secs(10)));
        if p.socket.is_empty() {
            opts = opts.ip_or_hostname(Some(p.host.clone())).tcp_port(p.port);
        } else {
            opts = opts.socket(Some(p.socket.clone()));
        }
        let mut conn = Conn::new(opts)
            .map_err(clean_err)
            .with_context(|| format!("could not connect to {}", p.label()))?;
        let version: String = conn.query_first("SELECT VERSION()")?.unwrap_or_default();
        Ok(Self { conn, version })
    }

    fn databases(&mut self) -> Result<Vec<String>> {
        self.conn.query("SHOW DATABASES").map_err(clean_err)
    }

    fn tables(&mut self, db: &str) -> Result<Vec<TableInfo>> {
        let rows: Vec<(String, String, Option<u64>)> = self
            .conn
            .exec(
                "SELECT TABLE_NAME, TABLE_TYPE, TABLE_ROWS FROM information_schema.TABLES \
             WHERE TABLE_SCHEMA = ? ORDER BY TABLE_NAME",
                (db,),
            )
            .map_err(clean_err)?;
        Ok(rows
            .into_iter()
            .map(|(name, kind, rows)| TableInfo { name, kind, rows })
            .collect())
    }

    fn page(&mut self, q: &PageQuery) -> Result<Page> {
        let sql = q.sql(quote_ident);
        let mut result = self.conn.query_iter(&sql).map_err(clean_err)?;
        let (columns, numeric) = {
            let cols = result.columns();
            let cols = cols.as_ref();
            (
                cols.iter().map(|c| c.name_str().into_owned()).collect(),
                cols.iter().map(|c| is_numeric(c.column_type())).collect(),
            )
        };
        let mut rows = Vec::new();
        for row in result.by_ref() {
            rows.push(
                row.map_err(clean_err)?
                    .unwrap()
                    .into_iter()
                    .map(format_value)
                    .collect(),
            );
        }
        let has_more = rows.len() > q.limit;
        rows.truncate(q.limit);
        Ok(Page {
            columns,
            numeric,
            rows,
            has_more,
        })
    }
}

/// Server errors print as `MySqlError { ERROR 1064 (42000): ... }`; show just the message.
fn clean_err(e: mysql::Error) -> anyhow::Error {
    match e {
        mysql::Error::MySqlError(e) => {
            anyhow::anyhow!("ERROR {} ({}): {}", e.code, e.state, e.message)
        }
        e => e.into(),
    }
}

fn is_numeric(t: ColumnType) -> bool {
    use ColumnType::*;
    matches!(
        t,
        MYSQL_TYPE_TINY
            | MYSQL_TYPE_SHORT
            | MYSQL_TYPE_LONG
            | MYSQL_TYPE_LONGLONG
            | MYSQL_TYPE_INT24
            | MYSQL_TYPE_FLOAT
            | MYSQL_TYPE_DOUBLE
            | MYSQL_TYPE_DECIMAL
            | MYSQL_TYPE_NEWDECIMAL
            | MYSQL_TYPE_YEAR
    )
}

/// Hex rendering for binary values, capped at 256 bytes.
pub fn bytes_display(b: &[u8]) -> String {
    const MAX: usize = 256;
    let hex: String = b.iter().take(MAX).map(|x| format!("{x:02x}")).collect();
    if b.len() > MAX {
        format!("0x{hex}… ({} bytes)", b.len())
    } else {
        format!("0x{hex}")
    }
}

fn format_value(v: Value) -> Option<String> {
    Some(match v {
        Value::NULL => return None,
        Value::Bytes(b) => match String::from_utf8(b) {
            Ok(s) => s,
            Err(e) => bytes_display(e.as_bytes()),
        },
        Value::Int(i) => i.to_string(),
        Value::UInt(u) => u.to_string(),
        Value::Float(f) => f.to_string(),
        Value::Double(d) => d.to_string(),
        Value::Date(y, mo, d, h, mi, s, us) => {
            if us > 0 {
                format!("{y:04}-{mo:02}-{d:02} {h:02}:{mi:02}:{s:02}.{us:06}")
            } else {
                format!("{y:04}-{mo:02}-{d:02} {h:02}:{mi:02}:{s:02}")
            }
        }
        Value::Time(neg, d, h, mi, s, us) => {
            let sign = if neg { "-" } else { "" };
            let h = u32::from(h) + d * 24;
            if us > 0 {
                format!("{sign}{h:02}:{mi:02}:{s:02}.{us:06}")
            } else {
                format!("{sign}{h:02}:{mi:02}:{s:02}")
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quotes_identifiers() {
        assert_eq!(quote_ident("a`b"), "`a``b`");
    }

    #[test]
    fn builds_page_sql() {
        let q = PageQuery {
            db: "shop",
            table: "orders",
            filter: " id > 5 ",
            order: Some(("created", true)),
            limit: 100,
            offset: 200,
        };
        assert_eq!(
            q.sql(quote_ident),
            "SELECT * FROM `shop`.`orders` WHERE id > 5 ORDER BY `created` DESC LIMIT 101 OFFSET 200"
        );
        assert_eq!(
            q.sql(crate::sqlite::quote_ident),
            r#"SELECT * FROM "shop"."orders" WHERE id > 5 ORDER BY "created" DESC LIMIT 101 OFFSET 200"#
        );
    }
}
