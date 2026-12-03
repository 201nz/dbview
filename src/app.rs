//! Application state and key handling.

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::widgets::{ListState, TableState};

use crate::db::{Backend, ConnParams, Db, Page, PageQuery, TableInfo};

pub const MYSQL_FIELDS: [&str; 5] = ["Host", "Port", "User", "Password", "Socket"];
pub const PASSWORD_FIELD: usize = 3;

/// Connection form. Row 0 picks the backend; the rows below it are that backend's fields.
pub struct ConnectForm {
    pub backend: Backend,
    pub fields: [String; 5],
    pub path: String,
    pub focus: usize,
    pub error: Option<String>,
}

impl ConnectForm {
    pub fn new(p: &ConnParams) -> Self {
        Self {
            backend: p.backend,
            fields: [
                p.host.clone(),
                p.port.to_string(),
                p.user.clone(),
                p.password.clone(),
                p.socket.clone(),
            ],
            path: p.path.clone(),
            focus: 0,
            error: None,
        }
    }

    /// Number of rows, including the backend selector.
    pub fn row_count(&self) -> usize {
        match self.backend {
            Backend::MySql => 1 + self.fields.len(),
            Backend::Sqlite => 2,
        }
    }

    /// Text of the focused field, or `None` when the backend selector is focused.
    fn focused_field(&mut self) -> Option<&mut String> {
        match (self.backend, self.focus) {
            (_, 0) => None,
            (Backend::MySql, i) => self.fields.get_mut(i - 1),
            (Backend::Sqlite, _) => Some(&mut self.path),
        }
    }

    fn toggle_backend(&mut self) {
        self.backend = match self.backend {
            Backend::MySql => Backend::Sqlite,
            Backend::Sqlite => Backend::MySql,
        };
        self.error = None;
    }

    fn params(&self) -> Result<ConnParams, String> {
        let path = expand_tilde(self.path.trim());
        if self.backend == Backend::Sqlite && path.is_empty() {
            return Err("enter the path of a SQLite database file".into());
        }
        let port = match self.backend {
            Backend::MySql => self.fields[1]
                .trim()
                .parse::<u16>()
                .map_err(|_| format!("invalid port: {:?}", self.fields[1]))?,
            Backend::Sqlite => self.fields[1].trim().parse().unwrap_or(3306),
        };
        Ok(ConnParams {
            backend: self.backend,
            path,
            host: self.fields[0].trim().to_string(),
            port,
            user: self.fields[2].trim().to_string(),
            password: self.fields[3].clone(),
            socket: self.fields[4].trim().to_string(),
        })
    }
}

fn expand_tilde(p: &str) -> String {
    match (p.strip_prefix("~/"), std::env::var("HOME")) {
        (Some(rest), Ok(home)) => format!("{home}/{rest}"),
        _ => p.to_string(),
    }
}

/// Anything shown in a filterable list.
pub trait Label {
    fn label(&self) -> &str;
}
impl Label for String {
    fn label(&self) -> &str {
        self
    }
}
impl Label for TableInfo {
    fn label(&self) -> &str {
        &self.name
    }
}

/// A list with a type-to-filter query and a selection over the visible items.
pub struct FilterList<T> {
    pub items: Vec<T>,
    pub filter: String,
    pub visible: Vec<usize>,
    pub state: ListState,
}

impl<T: Label> FilterList<T> {
    pub fn new(items: Vec<T>) -> Self {
        let mut l = Self {
            items,
            filter: String::new(),
            visible: Vec::new(),
            state: ListState::default(),
        };
        l.refilter();
        l
    }

    pub fn refilter(&mut self) {
        let needle = self.filter.to_lowercase();
        self.visible = (0..self.items.len())
            .filter(|&i| self.items[i].label().to_lowercase().contains(&needle))
            .collect();
        self.state.select((!self.visible.is_empty()).then_some(0));
    }

    pub fn selected(&self) -> Option<&T> {
        self.state
            .selected()
            .and_then(|i| self.visible.get(i))
            .map(|&i| &self.items[i])
    }

    /// Select the item with the given label, if visible.
    pub fn select_label(&mut self, label: &str) {
        if let Some(pos) = self
            .visible
            .iter()
            .position(|&i| self.items[i].label() == label)
        {
            self.state.select(Some(pos));
        }
    }

    fn move_by(&mut self, delta: isize) {
        if self.visible.is_empty() {
            return;
        }
        let cur = self.state.selected().unwrap_or(0) as isize;
        let max = self.visible.len() as isize - 1;
        self.state
            .select(Some((cur + delta).clamp(0, max) as usize));
    }
}

pub struct Grid {
    pub db: String,
    pub table: String,
    pub page: Page,
    pub offset: usize,
    pub state: TableState,
    pub col: usize,
    /// First column drawn (horizontal scroll); adjusted by the UI to keep `col` visible.
    pub col_offset: usize,
    pub filter: String,
    /// Column index and `true` for descending.
    pub sort: Option<(usize, bool)>,
    /// Number of data rows that fit on screen; set by the UI, used for PageUp/PageDown.
    pub view_rows: usize,
}

impl Grid {
    pub fn sort_column(&self) -> Option<(&str, bool)> {
        self.sort
            .and_then(|(i, desc)| self.page.columns.get(i).map(|c| (c.as_str(), desc)))
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Focus {
    Databases,
    Tables,
    Grid,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum InputKind {
    ListFilter,
    WhereClause,
}

pub struct Input {
    pub kind: InputKind,
    pub text: String,
}

pub enum Status {
    Info(String),
    Error(String),
}

pub struct Browser {
    pub db: Db,
    pub params: ConnParams,
    pub focus: Focus,
    pub databases: FilterList<String>,
    pub tables: FilterList<TableInfo>,
    pub current_db: Option<String>,
    pub grid: Option<Grid>,
    pub input: Option<Input>,
    /// Row-detail popup scroll position, when open.
    pub detail: Option<u16>,
    pub status: Status,
    pub show_help: bool,
}

pub enum Screen {
    Connect(ConnectForm),
    Browser(Box<Browser>),
}

/// Work that blocks on the server; run by the main loop after a "Loading…" frame is drawn.
pub enum Action {
    Connect(ConnParams),
    LoadDatabases,
    LoadTables(String),
    /// Open a table fresh (db, table).
    OpenTable(String, String),
    /// Re-query the current grid with its current offset/filter/sort.
    ReloadGrid,
}

pub struct App {
    pub screen: Screen,
    pub pending: Option<Action>,
    pub loading: Option<String>,
    pub quit: bool,
    pub page_size: usize,
}

impl App {
    pub fn new(params: ConnParams, page_size: usize, auto_connect: bool) -> Self {
        let mut app = Self {
            screen: Screen::Connect(ConnectForm::new(&params)),
            pending: None,
            loading: None,
            quit: false,
            page_size,
        };
        if auto_connect {
            app.queue(Action::Connect(params), "Connecting…");
        }
        app
    }

    fn queue(&mut self, action: Action, msg: &str) {
        self.pending = Some(action);
        self.loading = Some(msg.to_string());
    }

    // ---------------------------------------------------------------- actions

    pub fn run_pending(&mut self) {
        let Some(action) = self.pending.take() else {
            return;
        };
        self.loading = None;
        match action {
            Action::Connect(params) => self.connect(params),
            Action::LoadDatabases => {
                if let Screen::Browser(b) = &mut self.screen {
                    b.load_databases();
                }
            }
            Action::LoadTables(db) => {
                if let Screen::Browser(b) = &mut self.screen {
                    b.load_tables(db);
                }
            }
            Action::OpenTable(db, table) => {
                let page_size = self.page_size;
                if let Screen::Browser(b) = &mut self.screen {
                    b.open_table(db, table, page_size);
                }
            }
            Action::ReloadGrid => {
                let page_size = self.page_size;
                if let Screen::Browser(b) = &mut self.screen {
                    b.reload_grid(page_size);
                }
            }
        }
    }

    fn connect(&mut self, params: ConnParams) {
        match Db::connect(&params) {
            Ok(db) => {
                let mut b = Browser {
                    status: Status::Info(format!(
                        "Connected to {} ({})",
                        params.label(),
                        db.version()
                    )),
                    db,
                    params,
                    focus: Focus::Databases,
                    databases: FilterList::new(Vec::new()),
                    tables: FilterList::new(Vec::new()),
                    current_db: None,
                    grid: None,
                    input: None,
                    detail: None,
                    show_help: false,
                };
                b.load_databases();
                // A plain SQLite file has just `main`: go straight to its tables.
                if let [only] = b.databases.items.as_slice() {
                    let only = only.clone();
                    b.load_tables(only);
                }
                self.screen = Screen::Browser(Box::new(b));
            }
            Err(e) => {
                let mut form = match std::mem::replace(
                    &mut self.screen,
                    Screen::Connect(ConnectForm::new(&params)),
                ) {
                    Screen::Connect(f) => f,
                    Screen::Browser(_) => ConnectForm::new(&params),
                };
                form.error = Some(format!("{e:#}"));
                self.screen = Screen::Connect(form);
            }
        }
    }

    // ------------------------------------------------------------------- keys

    pub fn on_key(&mut self, key: KeyEvent) {
        if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
            self.quit = true;
            return;
        }
        if self.pending.is_some() {
            return;
        }
        match &mut self.screen {
            Screen::Connect(form) => {
                if let Some(action) = on_connect_key(form, key, &mut self.quit) {
                    self.queue(action, "Connecting…");
                }
            }
            Screen::Browser(b) => match b.on_key(key, self.page_size) {
                KeyResult::None => {}
                KeyResult::Quit => self.quit = true,
                KeyResult::Disconnect => {
                    let params = b.params.clone();
                    self.screen = Screen::Connect(ConnectForm::new(&params));
                }
                KeyResult::Action(action, msg) => self.queue(action, msg),
            },
        }
    }
}

fn on_connect_key(form: &mut ConnectForm, key: KeyEvent, quit: &mut bool) -> Option<Action> {
    let n = form.row_count();
    let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
    match key.code {
        KeyCode::Esc => *quit = true,
        KeyCode::Tab | KeyCode::Down => form.focus = (form.focus + 1) % n,
        KeyCode::BackTab | KeyCode::Up => form.focus = (form.focus + n - 1) % n,
        KeyCode::Left | KeyCode::Right | KeyCode::Char(' ') if form.focus == 0 => {
            form.toggle_backend()
        }
        KeyCode::Enter => match form.params() {
            Ok(p) => {
                form.error = None;
                return Some(Action::Connect(p));
            }
            Err(e) => form.error = Some(e),
        },
        KeyCode::Backspace => {
            if let Some(f) = form.focused_field() {
                f.pop();
            }
        }
        KeyCode::Char('u') if ctrl => {
            if let Some(f) = form.focused_field() {
                f.clear();
            }
        }
        KeyCode::Char(c) if !ctrl => {
            if let Some(f) = form.focused_field() {
                f.push(c);
            }
        }
        _ => {}
    }
    None
}

pub enum KeyResult {
    None,
    Quit,
    Disconnect,
    Action(Action, &'static str),
}

impl Browser {
    fn set_error(&mut self, e: anyhow::Error) {
        self.status = Status::Error(format!("{e:#}"));
    }

    fn load_databases(&mut self) {
        match self.db.databases() {
            Ok(dbs) => {
                let prev = self.current_db.clone();
                self.databases = FilterList::new(dbs);
                if let Some(p) = prev {
                    self.databases.select_label(&p);
                }
            }
            Err(e) => self.set_error(e),
        }
    }

    fn load_tables(&mut self, db: String) {
        match self.db.tables(&db) {
            Ok(tables) => {
                let prev = self
                    .grid
                    .as_ref()
                    .filter(|g| g.db == db)
                    .map(|g| g.table.clone());
                self.status = Status::Info(format!("{}: {} tables", db, tables.len()));
                self.tables = FilterList::new(tables);
                if let Some(p) = prev {
                    self.tables.select_label(&p);
                }
                self.current_db = Some(db);
                self.focus = Focus::Tables;
            }
            Err(e) => self.set_error(e),
        }
    }

    fn open_table(&mut self, db: String, table: String, page_size: usize) {
        let q = PageQuery {
            db: &db,
            table: &table,
            filter: "",
            order: None,
            limit: page_size,
            offset: 0,
        };
        match self.db.page(&q) {
            Ok(page) => {
                let mut state = TableState::default();
                state.select((!page.rows.is_empty()).then_some(0));
                self.grid = Some(Grid {
                    db,
                    table,
                    page,
                    offset: 0,
                    state,
                    col: 0,
                    col_offset: 0,
                    filter: String::new(),
                    sort: None,
                    view_rows: 10,
                });
                self.focus = Focus::Grid;
                self.update_grid_status();
            }
            Err(e) => self.set_error(e),
        }
    }

    fn reload_grid(&mut self, page_size: usize) {
        let Some(g) = &self.grid else { return };
        let q = PageQuery {
            db: &g.db,
            table: &g.table,
            filter: &g.filter,
            order: g.sort_column(),
            limit: page_size,
            offset: g.offset,
        };
        match self.db.page(&q) {
            Ok(page) => {
                let g = self.grid.as_mut().unwrap();
                let row = g.state.selected().unwrap_or(0);
                g.page = page;
                g.state
                    .select((!g.page.rows.is_empty()).then(|| row.min(g.page.rows.len() - 1)));
                g.col = g.col.min(g.page.columns.len().saturating_sub(1));
                self.update_grid_status();
            }
            Err(e) => self.set_error(e),
        }
    }

    fn update_grid_status(&mut self) {
        let Some(g) = &self.grid else { return };
        let n = g.page.rows.len();
        let range = if n == 0 {
            "no rows".to_string()
        } else {
            format!("rows {}–{}", g.offset + 1, g.offset + n)
        };
        let more = if g.page.has_more {
            ", more available (n: next page)"
        } else {
            ""
        };
        self.status = Status::Info(format!("{}.{}: {}{}", g.db, g.table, range, more));
    }

    pub fn on_key(&mut self, key: KeyEvent, page_size: usize) -> KeyResult {
        if let Some(kind) = self.input.as_ref().map(|i| i.kind) {
            return self.on_input_key(key, kind);
        }
        if self.detail.is_some() {
            self.on_detail_key(key);
            return KeyResult::None;
        }
        if self.show_help {
            self.show_help = false;
            return KeyResult::None;
        }

        match key.code {
            KeyCode::Char('q') => return KeyResult::Quit,
            KeyCode::Char('D') => return KeyResult::Disconnect,
            KeyCode::Char('?') => {
                self.show_help = true;
                return KeyResult::None;
            }
            KeyCode::Tab => {
                self.focus = match self.focus {
                    Focus::Databases => Focus::Tables,
                    Focus::Tables if self.grid.is_some() => Focus::Grid,
                    Focus::Tables | Focus::Grid => Focus::Databases,
                };
                return KeyResult::None;
            }
            KeyCode::BackTab => {
                self.focus = match self.focus {
                    Focus::Databases if self.grid.is_some() => Focus::Grid,
                    Focus::Databases | Focus::Grid => Focus::Tables,
                    Focus::Tables => Focus::Databases,
                };
                return KeyResult::None;
            }
            _ => {}
        }

        match self.focus {
            Focus::Databases => self.on_db_key(key),
            Focus::Tables => self.on_tables_key(key),
            Focus::Grid => self.on_grid_key(key, page_size),
        }
    }

    fn on_input_key(&mut self, key: KeyEvent, kind: InputKind) -> KeyResult {
        let input = self.input.as_mut().unwrap();
        match key.code {
            KeyCode::Esc => {
                if kind == InputKind::ListFilter {
                    // Cancel: clear the filter on the list being filtered.
                    self.set_list_filter(String::new());
                }
                self.input = None;
            }
            KeyCode::Enter => {
                let text = self.input.take().unwrap().text;
                if kind == InputKind::WhereClause {
                    if let Some(g) = &mut self.grid {
                        g.filter = text.trim().to_string();
                        g.offset = 0;
                        return KeyResult::Action(Action::ReloadGrid, "Querying…");
                    }
                }
            }
            KeyCode::Backspace => {
                input.text.pop();
                if kind == InputKind::ListFilter {
                    let t = input.text.clone();
                    self.set_list_filter(t);
                }
            }
            KeyCode::Char(c) if !key.modifiers.contains(KeyModifiers::CONTROL) => {
                input.text.push(c);
                if kind == InputKind::ListFilter {
                    let t = input.text.clone();
                    self.set_list_filter(t);
                }
            }
            KeyCode::Char('u') => {
                input.text.clear();
                if kind == InputKind::ListFilter {
                    self.set_list_filter(String::new());
                }
            }
            KeyCode::Up | KeyCode::Down if kind == InputKind::ListFilter => {
                let d = if key.code == KeyCode::Up { -1 } else { 1 };
                match self.focus {
                    Focus::Databases => self.databases.move_by(d),
                    Focus::Tables => self.tables.move_by(d),
                    Focus::Grid => {}
                }
            }
            _ => {}
        }
        KeyResult::None
    }

    fn set_list_filter(&mut self, text: String) {
        match self.focus {
            Focus::Databases => {
                self.databases.filter = text;
                self.databases.refilter();
            }
            Focus::Tables => {
                self.tables.filter = text;
                self.tables.refilter();
            }
            Focus::Grid => {}
        }
    }

    fn on_detail_key(&mut self, key: KeyEvent) {
        let scroll = self.detail.as_mut().unwrap();
        match key.code {
            KeyCode::Up | KeyCode::Char('k') => *scroll = scroll.saturating_sub(1),
            KeyCode::Down | KeyCode::Char('j') => *scroll = scroll.saturating_add(1),
            KeyCode::PageUp => *scroll = scroll.saturating_sub(10),
            KeyCode::PageDown => *scroll = scroll.saturating_add(10),
            KeyCode::Home => *scroll = 0,
            KeyCode::Esc | KeyCode::Enter | KeyCode::Char('q') => self.detail = None,
            // Move to the neighbouring row without closing the popup.
            KeyCode::Left | KeyCode::Right | KeyCode::Char('h') | KeyCode::Char('l') => {
                if let Some(g) = &mut self.grid {
                    let n = g.page.rows.len();
                    if let Some(r) = g.state.selected() {
                        let next = if matches!(key.code, KeyCode::Left | KeyCode::Char('h')) {
                            r.saturating_sub(1)
                        } else {
                            (r + 1).min(n.saturating_sub(1))
                        };
                        g.state.select(Some(next));
                        *scroll = 0;
                    }
                }
            }
            _ => {}
        }
    }

    fn list_nav<T: Label>(list: &mut FilterList<T>, key: KeyEvent) -> bool {
        match key.code {
            KeyCode::Up | KeyCode::Char('k') => list.move_by(-1),
            KeyCode::Down | KeyCode::Char('j') => list.move_by(1),
            KeyCode::PageUp => list.move_by(-10),
            KeyCode::PageDown => list.move_by(10),
            KeyCode::Home | KeyCode::Char('g') => list.move_by(isize::MIN / 2),
            KeyCode::End | KeyCode::Char('G') => list.move_by(isize::MAX / 2),
            _ => return false,
        }
        true
    }

    fn start_list_filter(&mut self) {
        let text = match self.focus {
            Focus::Databases => self.databases.filter.clone(),
            Focus::Tables => self.tables.filter.clone(),
            Focus::Grid => return,
        };
        self.input = Some(Input {
            kind: InputKind::ListFilter,
            text,
        });
    }

    fn on_db_key(&mut self, key: KeyEvent) -> KeyResult {
        if Self::list_nav(&mut self.databases, key) {
            return KeyResult::None;
        }
        match key.code {
            KeyCode::Enter | KeyCode::Right | KeyCode::Char('l') => {
                if let Some(db) = self.databases.selected().cloned() {
                    return KeyResult::Action(Action::LoadTables(db), "Loading tables…");
                }
            }
            KeyCode::Char('/') => self.start_list_filter(),
            KeyCode::Char('r') => {
                return KeyResult::Action(Action::LoadDatabases, "Loading databases…");
            }
            _ => {}
        }
        KeyResult::None
    }

    fn on_tables_key(&mut self, key: KeyEvent) -> KeyResult {
        if Self::list_nav(&mut self.tables, key) {
            return KeyResult::None;
        }
        match key.code {
            KeyCode::Enter | KeyCode::Right | KeyCode::Char('l') => {
                if let (Some(db), Some(t)) = (self.current_db.clone(), self.tables.selected()) {
                    return KeyResult::Action(
                        Action::OpenTable(db, t.name.clone()),
                        "Loading rows…",
                    );
                }
            }
            KeyCode::Esc | KeyCode::Left | KeyCode::Char('h') => self.focus = Focus::Databases,
            KeyCode::Char('/') => self.start_list_filter(),
            KeyCode::Char('r') => {
                if let Some(db) = self.current_db.clone() {
                    return KeyResult::Action(Action::LoadTables(db), "Loading tables…");
                }
            }
            _ => {}
        }
        KeyResult::None
    }

    fn on_grid_key(&mut self, key: KeyEvent, page_size: usize) -> KeyResult {
        let Some(g) = &mut self.grid else {
            return KeyResult::None;
        };
        let nrows = g.page.rows.len();
        let ncols = g.page.columns.len();
        let row = g.state.selected().unwrap_or(0);
        let jump = g.view_rows.max(1);
        let mut select = |r: usize| {
            if nrows > 0 {
                g.state.select(Some(r.min(nrows - 1)));
            }
        };
        match key.code {
            KeyCode::Up | KeyCode::Char('k') => select(row.saturating_sub(1)),
            KeyCode::Down | KeyCode::Char('j') => select(row + 1),
            KeyCode::PageUp => select(row.saturating_sub(jump)),
            KeyCode::PageDown => select(row + jump),
            KeyCode::Home | KeyCode::Char('g') => select(0),
            KeyCode::End | KeyCode::Char('G') => select(usize::MAX),
            KeyCode::Left | KeyCode::Char('h') => g.col = g.col.saturating_sub(1),
            KeyCode::Right | KeyCode::Char('l') => g.col = (g.col + 1).min(ncols.saturating_sub(1)),
            KeyCode::Char('0') | KeyCode::Char('^') => g.col = 0,
            KeyCode::Char('$') => g.col = ncols.saturating_sub(1),
            KeyCode::Char('n') | KeyCode::Char(']') => {
                if g.page.has_more {
                    g.offset += page_size;
                    g.state.select(Some(0));
                    return KeyResult::Action(Action::ReloadGrid, "Loading next page…");
                }
            }
            KeyCode::Char('p') | KeyCode::Char('[') => {
                if g.offset > 0 {
                    g.offset = g.offset.saturating_sub(page_size);
                    g.state.select(Some(0));
                    return KeyResult::Action(Action::ReloadGrid, "Loading previous page…");
                }
            }
            KeyCode::Enter => {
                if nrows > 0 {
                    self.detail = Some(0);
                }
            }
            KeyCode::Char('s') => {
                if ncols > 0 {
                    g.sort = match g.sort {
                        Some((c, false)) if c == g.col => Some((c, true)),
                        Some((c, true)) if c == g.col => None,
                        _ => Some((g.col, false)),
                    };
                    g.offset = 0;
                    return KeyResult::Action(Action::ReloadGrid, "Sorting…");
                }
            }
            KeyCode::Char('f') | KeyCode::Char('/') => {
                self.input = Some(Input {
                    kind: InputKind::WhereClause,
                    text: g.filter.clone(),
                });
            }
            KeyCode::Char('F') => {
                if !g.filter.is_empty() {
                    g.filter.clear();
                    g.offset = 0;
                    return KeyResult::Action(Action::ReloadGrid, "Clearing filter…");
                }
            }
            KeyCode::Char('r') => return KeyResult::Action(Action::ReloadGrid, "Reloading…"),
            KeyCode::Esc => self.focus = Focus::Tables,
            _ => {}
        }
        KeyResult::None
    }
}
