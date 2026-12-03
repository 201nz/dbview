# dbview

A terminal UI for browsing MySQL / MariaDB servers and SQLite files: connect, pick a database, pick a table, page through its rows.

## Install

```bash
cargo install dbview
```

## Build & run from source

```bash
cargo build --release
./target/release/dbview  # opens the connection form
./target/release/dbview -u root -S /run/mysqld/mysqld.sock -c  # connect straight away over a socket
MYSQL_PWD=secret ./target/release/dbview -H db.example.com -u app -c
./target/release/dbview path/to/shop.db  # open a SQLite file
```

In the connection form, use `←→` on the **Type** row to switch between MySQL / MariaDB and SQLite.
SQLite files are opened read-only; the Databases pane lists `main` plus any attached databases.

Options: `-H/--host`, `-P/--port`, `-u/--user`, `-p/--password` (or `MYSQL_PWD`), `-S/--socket`,
`-c/--connect`, `--page-size` (default 200). `MYSQL_HOST`, `MYSQL_USER`, `MYSQL_TCP_PORT` and `MYSQL_UNIX_PORT` are read too.

## Keys

| Where | Keys |
|---|---|
| Everywhere | `Tab`/`Shift-Tab` switch pane · `?` help · `D` disconnect · `q`/`Ctrl-C` quit |
| Database / table lists | `↑↓` `j k` move · `Enter` open · `/` filter by name · `r` refresh |
| Row grid | `↑↓←→` / `hjkl` move · `0` `$` first/last column · `n`/`p` next/previous page · `Enter` full row view · `s` sort by column · `f` WHERE filter · `F` clear filter · `r` reload · `Esc` back |

Rows are fetched a page at a time with `LIMIT/OFFSET`, so big tables open instantly; the row counts in the table list are
`information_schema` estimates. The WHERE filter is passed to the server as-is.

## License

[0BSD](LICENSE) — do whatever you want with it, no attribution required, no
warranty provided.
