mod app;
mod db;
mod sqlite;
mod ui;

use anyhow::Result;
use clap::Parser;
use ratatui::crossterm::event::{self, Event, KeyEventKind};

use app::App;
use db::{Backend, ConnParams};

/// Terminal browser for MySQL / MariaDB and SQLite: connect, pick a database, view table rows.
///
/// Pass a SQLite file to open it straight away: `dbview shop.db`.
#[derive(Parser, Debug)]
#[command(version)]
struct Args {
    /// SQLite database file to open (read-only). Without it, the MySQL options below apply.
    file: Option<String>,

    /// Server host name or IP.
    #[arg(short = 'H', long, default_value = "127.0.0.1", env = "MYSQL_HOST")]
    host: String,

    /// Server TCP port.
    #[arg(short = 'P', long, default_value_t = 3306, env = "MYSQL_TCP_PORT")]
    port: u16,

    /// User name (defaults to $USER).
    #[arg(short, long, env = "MYSQL_USER")]
    user: Option<String>,

    /// Password. Prefer the MYSQL_PWD environment variable to keep it out of shell history.
    #[arg(short, long, env = "MYSQL_PWD", hide_env_values = true)]
    password: Option<String>,

    /// Unix socket path (used instead of host/port when given).
    #[arg(short = 'S', long, env = "MYSQL_UNIX_PORT")]
    socket: Option<String>,

    /// Connect right away instead of showing the connection form first.
    #[arg(short, long)]
    connect: bool,

    /// Rows fetched per page.
    #[arg(long, default_value_t = 200)]
    page_size: usize,
}

fn main() -> Result<()> {
    let args = Args::parse();
    let connect = args.connect || args.file.is_some();
    let params = ConnParams {
        backend: if args.file.is_some() {
            Backend::Sqlite
        } else {
            Backend::MySql
        },
        path: args.file.unwrap_or_default(),
        host: args.host,
        port: args.port,
        user: args
            .user
            .or_else(|| std::env::var("USER").ok())
            .unwrap_or_else(|| "root".into()),
        password: args.password.unwrap_or_default(),
        socket: args.socket.unwrap_or_default(),
    };
    let mut app = App::new(params, args.page_size.max(1), connect);

    let mut terminal = ratatui::init();
    let result = (|| -> Result<()> {
        while !app.quit {
            terminal.draw(|f| ui::draw(f, &mut app))?;
            if app.pending.is_some() {
                app.run_pending();
                continue;
            }
            if let Event::Key(key) = event::read()? {
                if key.kind == KeyEventKind::Press {
                    app.on_key(key);
                }
            }
        }
        Ok(())
    })();
    ratatui::restore();
    result
}
