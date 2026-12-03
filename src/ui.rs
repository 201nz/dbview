//! Rendering.

use ratatui::Frame;
use ratatui::layout::{Alignment, Constraint, Layout, Position, Rect};
use ratatui::style::{Color, Modifier, Style, Stylize};
use ratatui::text::{Line, Span, Text};
use ratatui::widgets::{
    Block, BorderType, Cell, Clear, List, ListItem, Paragraph, Row, Table, Wrap,
};

use crate::app::{
    App, Browser, ConnectForm, Focus, Grid, InputKind, MYSQL_FIELDS, PASSWORD_FIELD, Screen, Status,
};
use crate::db::Backend;

const MAX_COL_WIDTH: u16 = 40;
const ACCENT: Color = Color::Cyan;

pub fn draw(f: &mut Frame, app: &mut App) {
    match &mut app.screen {
        Screen::Connect(form) => draw_connect(f, form),
        Screen::Browser(b) => draw_browser(f, b),
    }
    if let Some(msg) = &app.loading {
        let area = centered(f.area(), msg.len() as u16 + 6, 3);
        f.render_widget(Clear, area);
        f.render_widget(
            Paragraph::new(msg.as_str())
                .alignment(Alignment::Center)
                .block(
                    Block::bordered()
                        .border_type(BorderType::Rounded)
                        .fg(ACCENT),
                ),
            area,
        );
    }
}

fn centered(area: Rect, w: u16, h: u16) -> Rect {
    let w = w.min(area.width);
    let h = h.min(area.height);
    Rect {
        x: area.x + (area.width - w) / 2,
        y: area.y + (area.height - h) / 2,
        width: w,
        height: h,
    }
}

fn focus_block(title: &str, focused: bool) -> Block<'_> {
    let b = Block::bordered()
        .border_type(BorderType::Rounded)
        .title(format!(" {title} "));
    if focused {
        b.border_style(Style::new().fg(ACCENT))
            .title_style(Style::new().fg(ACCENT).bold())
    } else {
        b.border_style(Style::new().fg(Color::DarkGray))
    }
}

// ------------------------------------------------------------------ connect

fn draw_connect(f: &mut Frame, form: &ConnectForm) {
    let area = centered(f.area(), 72, 17);
    f.render_widget(Clear, area);
    let block = focus_block("dbview · connect", true);
    let inner = block.inner(area);
    f.render_widget(block, area);

    let rows = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(6),
        Constraint::Length(1),
        Constraint::Min(0),
        Constraint::Length(1),
    ])
    .split(inner.inner(ratatui::layout::Margin::new(1, 0)));

    // (label, shown value, placeholder) for every row after the backend selector.
    let fields: Vec<(&str, String, &str)> = match form.backend {
        Backend::MySql => MYSQL_FIELDS
            .iter()
            .enumerate()
            .map(|(i, label)| {
                let value = if i == PASSWORD_FIELD {
                    "•".repeat(form.fields[i].chars().count())
                } else {
                    form.fields[i].clone()
                };
                let placeholder = if i == 4 {
                    "(optional, overrides host/port)"
                } else {
                    ""
                };
                (*label, value, placeholder)
            })
            .collect(),
        Backend::Sqlite => vec![("File", form.path.clone(), "path to a .db / .sqlite file")],
    };

    let label_w = 10;
    let row_area = |i: usize| Rect {
        x: rows[1].x,
        y: rows[1].y + i as u16,
        width: rows[1].width,
        height: 1,
    };
    let styles = |focused: bool| {
        (
            if focused {
                Style::new().fg(ACCENT).bold()
            } else {
                Style::new()
            },
            if focused {
                Style::new().bg(Color::Rgb(40, 44, 52)).fg(Color::White)
            } else {
                Style::new().fg(Color::Gray)
            },
        )
    };

    // Row 0: backend selector.
    {
        let (label_style, _) = styles(form.focus == 0);
        let [l, v] = Layout::horizontal([Constraint::Length(label_w), Constraint::Min(1)])
            .areas(row_area(0));
        f.render_widget(Span::styled("Type:", label_style), l);
        let option = |name: &'static str, on: bool| {
            if on {
                Span::styled(
                    format!(" {name} "),
                    Style::new().fg(Color::Black).bg(ACCENT).bold(),
                )
            } else {
                Span::styled(format!(" {name} "), Style::new().fg(Color::DarkGray))
            }
        };
        let mut spans = vec![
            option("MySQL / MariaDB", form.backend == Backend::MySql),
            Span::raw(" "),
            option("SQLite", form.backend == Backend::Sqlite),
        ];
        if form.focus == 0 {
            spans.push(Span::styled(
                "  ←→ change",
                Style::new().fg(Color::DarkGray),
            ));
        }
        f.render_widget(Line::from(spans), v);
    }

    for (i, (label, value, placeholder)) in fields.iter().enumerate() {
        let row = i + 1;
        let focused = form.focus == row;
        let (label_style, value_style) = styles(focused);
        let area = row_area(row);
        let [l, v] =
            Layout::horizontal([Constraint::Length(label_w), Constraint::Min(1)]).areas(area);
        f.render_widget(Span::styled(format!("{label}:"), label_style), l);
        let placeholder = if value.is_empty() { *placeholder } else { "" };
        // Keep the end of a long value (where the cursor is) in view.
        let fit = v.width.saturating_sub(1) as usize;
        let len = value.chars().count();
        let value = &if len > fit {
            format!("…{}", value.chars().skip(len - fit + 1).collect::<String>())
        } else {
            value.clone()
        };
        f.render_widget(
            Paragraph::new(Line::from(vec![
                Span::styled(value.clone(), value_style),
                Span::styled(placeholder, Style::new().fg(Color::DarkGray).italic()),
            ]))
            .style(value_style),
            v,
        );
        if focused {
            let x = (v.x + str_width(value)).min(v.right().saturating_sub(1));
            f.set_cursor_position(Position::new(x, area.y));
        }
    }

    if let Some(err) = &form.error {
        f.render_widget(
            Paragraph::new(err.as_str())
                .fg(Color::Red)
                .wrap(Wrap { trim: true }),
            rows[3],
        );
    }
    f.render_widget(
        Line::from("Tab/↑↓ move · Enter connect · Ctrl-U clear field · Esc quit")
            .fg(Color::DarkGray),
        rows[4],
    );
}

// ------------------------------------------------------------------ browser

fn draw_browser(f: &mut Frame, b: &mut Browser) {
    let [header, body, status, hints] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Min(3),
        Constraint::Length(1),
        Constraint::Length(1),
    ])
    .areas(f.area());

    let mut title = vec![
        Span::styled(
            " dbview ",
            Style::new().bg(ACCENT).fg(Color::Black).bold(),
        ),
        Span::raw(" "),
        // A SQLite path can be long; the header shows the file name (the status line has it in full).
        Span::raw(match b.params.backend {
            Backend::Sqlite => std::path::Path::new(&b.params.path)
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| b.params.label()),
            Backend::MySql => b.params.label(),
        }),
        Span::styled(
            format!("  {}", b.db.version()),
            Style::new().fg(Color::DarkGray),
        ),
    ];
    if let Some(db) = &b.current_db {
        title.push(Span::raw("  ›  "));
        title.push(Span::styled(db.clone(), Style::new().bold()));
        if let Some(g) = b.grid.as_ref().filter(|g| &g.db == db) {
            title.push(Span::raw(" › "));
            title.push(Span::styled(g.table.clone(), Style::new().bold()));
        }
    }
    f.render_widget(Line::from(title), header);

    let [side, main] =
        Layout::horizontal([Constraint::Length(34), Constraint::Min(10)]).areas(body);
    let [dbs_area, tables_area] =
        Layout::vertical([Constraint::Percentage(40), Constraint::Percentage(60)]).areas(side);

    draw_databases(f, b, dbs_area);
    draw_tables(f, b, tables_area);
    draw_grid(f, b, main);
    draw_status(f, b, status);
    draw_hints(f, b, hints);

    if b.detail.is_some() {
        draw_detail(f, b);
    }
    if b.show_help {
        draw_help(f);
    }
}

fn list_title(name: &str, filter: &str, shown: usize, total: usize) -> String {
    if filter.is_empty() {
        format!("{name} ({total})")
    } else {
        format!("{name} /{filter} ({shown}/{total})")
    }
}

fn draw_databases(f: &mut Frame, b: &mut Browser, area: Rect) {
    let l = &mut b.databases;
    let items: Vec<ListItem> = l
        .visible
        .iter()
        .map(|&i| {
            let name = &l.items[i];
            let style = if b.current_db.as_deref() == Some(name.as_str()) {
                Style::new().fg(ACCENT)
            } else {
                Style::new()
            };
            ListItem::new(Span::styled(name.clone(), style))
        })
        .collect();
    let title = list_title("Databases", &l.filter, l.visible.len(), l.items.len());
    let list = List::new(items)
        .block(focus_block(&title, b.focus == Focus::Databases))
        .highlight_style(highlight(b.focus == Focus::Databases))
        .highlight_symbol("▌");
    f.render_stateful_widget(list, area, &mut l.state);
}

fn draw_tables(f: &mut Frame, b: &mut Browser, area: Rect) {
    let focused = b.focus == Focus::Tables;
    let l = &mut b.tables;
    let inner_w = area.width.saturating_sub(3) as usize;
    let open = b.grid.as_ref().map(|g| (g.db.as_str(), g.table.as_str()));
    let items: Vec<ListItem> = l
        .visible
        .iter()
        .map(|&i| {
            let t = &l.items[i];
            let suffix = if t.kind.contains("VIEW") {
                "view".to_string()
            } else {
                t.rows.map(human_count).unwrap_or_default()
            };
            let name_w = inner_w.saturating_sub(suffix.len() + 1);
            let name: String = t.name.chars().take(name_w).collect();
            let pad = inner_w.saturating_sub(name.chars().count() + suffix.len());
            let is_open = open == Some((b.current_db.as_deref().unwrap_or(""), t.name.as_str()));
            let name_style = if is_open {
                Style::new().fg(ACCENT)
            } else {
                Style::new()
            };
            ListItem::new(Line::from(vec![
                Span::styled(name, name_style),
                Span::raw(" ".repeat(pad)),
                Span::styled(suffix, Style::new().fg(Color::DarkGray)),
            ]))
        })
        .collect();
    let name = match &b.current_db {
        Some(_) => "Tables".to_string(),
        None => "Tables".to_string(),
    };
    let title = list_title(&name, &l.filter, l.visible.len(), l.items.len());
    let mut block = focus_block(&title, focused);
    if b.current_db.is_none() {
        block = block.title_bottom(Line::from(" select a database ").fg(Color::DarkGray));
    }
    let list = List::new(items)
        .block(block)
        .highlight_style(highlight(focused))
        .highlight_symbol("▌");
    f.render_stateful_widget(list, area, &mut l.state);
}

fn highlight(focused: bool) -> Style {
    if focused {
        Style::new()
            .bg(Color::Rgb(40, 60, 80))
            .add_modifier(Modifier::BOLD)
    } else {
        Style::new().bg(Color::Rgb(40, 40, 40))
    }
}

fn human_count(n: u64) -> String {
    match n {
        0..1_000 => format!("~{n}"),
        1_000..1_000_000 => format!("~{:.1}k", n as f64 / 1e3),
        1_000_000..1_000_000_000 => format!("~{:.1}M", n as f64 / 1e6),
        _ => format!("~{:.1}B", n as f64 / 1e9),
    }
}

/// Single-line rendering of a cell value.
fn cell_text(v: &Option<String>, max: usize) -> String {
    match v {
        None => "NULL".to_string(),
        Some(s) => s
            .chars()
            .take(max)
            .map(|c| if c.is_control() { ' ' } else { c })
            .collect(),
    }
}

fn str_width(s: &str) -> u16 {
    Span::raw(s).width().min(u16::MAX as usize) as u16
}

fn draw_grid(f: &mut Frame, b: &mut Browser, area: Rect) {
    let focused = b.focus == Focus::Grid;
    let Some(g) = &mut b.grid else {
        let block = focus_block("Rows", focused);
        f.render_widget(
            Paragraph::new("\n  Pick a database, then a table, to browse its rows.")
                .fg(Color::DarkGray)
                .block(block),
            area,
        );
        return;
    };

    let mut title = format!("{}.{}", g.db, g.table);
    if !g.filter.is_empty() {
        title.push_str(&format!("  WHERE {}", g.filter));
    }
    let mut block = focus_block(&title, focused);
    let n = g.page.rows.len();
    let pos = match g.state.selected() {
        Some(r) if n > 0 => format!(
            " row {} · col {}/{} · rows {}–{}{} ",
            g.offset + r + 1,
            g.col + 1,
            g.page.columns.len(),
            g.offset + 1,
            g.offset + n,
            if g.page.has_more { "+" } else { "" }
        ),
        _ => format!(" {} columns · no rows ", g.page.columns.len()),
    };
    block = block.title_bottom(Line::from(pos).right_aligned());
    let inner = block.inner(area);
    f.render_widget(block, area);

    g.view_rows = inner.height.saturating_sub(1) as usize;
    let widths = column_widths(g);
    let num_w = str_width(&(g.offset + n.max(1)).to_string()).max(1);

    // Horizontal scroll: keep the selected column on screen.
    let avail = inner.width.saturating_sub(num_w + 1);
    g.col = g.col.min(widths.len().saturating_sub(1));
    if g.col < g.col_offset {
        g.col_offset = g.col;
    }
    while g.col_offset < g.col && !fits(&widths[g.col_offset..=g.col], avail) {
        g.col_offset += 1;
    }
    let mut visible = Vec::new();
    let mut used = 0u16;
    for (i, &w) in widths.iter().enumerate().skip(g.col_offset) {
        let need = if visible.is_empty() { w } else { w + 1 };
        if used + need > avail && !visible.is_empty() {
            break;
        }
        used += need;
        visible.push(i);
    }

    let header_cells = std::iter::once(Cell::from("#")).chain(visible.iter().map(|&c| {
        let mut name = g.page.columns[c].clone();
        if let Some((sc, desc)) = g.sort {
            if sc == c {
                name.push_str(if desc { " ▼" } else { " ▲" });
            }
        }
        let style = if c == g.col && focused {
            Style::new().fg(Color::Black).bg(ACCENT).bold()
        } else {
            Style::new().fg(ACCENT).bold()
        };
        Cell::from(name).style(style)
    }));
    let header = Row::new(header_cells).style(Style::new().underlined());

    let rows = g.page.rows.iter().enumerate().map(|(r, row)| {
        let num = Cell::from(
            Line::from((g.offset + r + 1).to_string())
                .right_aligned()
                .fg(Color::DarkGray),
        );
        let cells = visible.iter().map(|&c| {
            let v = &row[c];
            let text = cell_text(v, widths[c] as usize + 1);
            let mut line = Line::from(text);
            if v.is_none() {
                line = line.style(Style::new().fg(Color::DarkGray).italic());
            }
            if g.page.numeric[c] {
                line = line.right_aligned();
            }
            Cell::from(line)
        });
        Row::new(std::iter::once(num).chain(cells))
    });

    let constraints = std::iter::once(Constraint::Length(num_w))
        .chain(visible.iter().map(|&c| Constraint::Length(widths[c])))
        .chain(std::iter::once(Constraint::Fill(1)));

    let selected_col = visible.iter().position(|&c| c == g.col).map(|p| p + 1);
    g.state
        .select_column(if focused { selected_col } else { None });

    let table = Table::new(rows, constraints)
        .header(header)
        .column_spacing(1)
        .row_highlight_style(if focused {
            Style::new().bg(Color::Rgb(35, 45, 60))
        } else {
            Style::new().bg(Color::Rgb(35, 35, 35))
        })
        .cell_highlight_style(Style::new().bg(Color::Rgb(40, 80, 110)).fg(Color::White));
    f.render_stateful_widget(table, inner, &mut g.state);

    if g.page.columns.len() > visible.len() {
        let hidden_left = g.col_offset;
        let hidden_right = g.page.columns.len() - g.col_offset - visible.len();
        let hint = format!(
            "{}{}",
            if hidden_left > 0 {
                format!("◀ {hidden_left} ")
            } else {
                String::new()
            },
            if hidden_right > 0 {
                format!("{hidden_right} ▶")
            } else {
                String::new()
            }
        );
        let w = str_width(&hint);
        if w > 0 && area.width > w + 4 {
            let r = Rect {
                x: area.right() - w - 2,
                y: area.y,
                width: w,
                height: 1,
            };
            f.render_widget(Span::styled(hint, Style::new().fg(Color::Yellow)), r);
        }
    }
}

fn fits(widths: &[u16], avail: u16) -> bool {
    let total: u32 = widths.iter().map(|&w| w as u32).sum::<u32>() + widths.len() as u32 - 1;
    total <= avail as u32
}

fn column_widths(g: &Grid) -> Vec<u16> {
    g.page
        .columns
        .iter()
        .enumerate()
        .map(|(c, name)| {
            let header = str_width(name) + 2; // room for a sort arrow
            let data = g
                .page
                .rows
                .iter()
                .map(|r| str_width(&cell_text(&r[c], MAX_COL_WIDTH as usize + 1)))
                .max()
                .unwrap_or(0);
            header.max(data).clamp(3, MAX_COL_WIDTH)
        })
        .collect()
}

fn draw_status(f: &mut Frame, b: &Browser, area: Rect) {
    if let Some(input) = &b.input {
        let prompt = match input.kind {
            InputKind::ListFilter => " filter: ",
            InputKind::WhereClause => " WHERE ",
        };
        let line = Line::from(vec![
            Span::styled(
                prompt,
                Style::new().fg(Color::Black).bg(Color::Yellow).bold(),
            ),
            Span::raw(" "),
            Span::raw(input.text.clone()),
        ]);
        let x = area.x + str_width(prompt) + 1 + str_width(&input.text);
        f.render_widget(line, area);
        f.set_cursor_position(Position::new(x.min(area.right().saturating_sub(1)), area.y));
        return;
    }
    let line = match &b.status {
        Status::Info(s) => Line::from(format!(" {s}")).fg(Color::Gray),
        Status::Error(s) => Line::from(format!(" ✖ {s}")).fg(Color::Red),
    };
    f.render_widget(line, area);
}

fn draw_hints(f: &mut Frame, b: &Browser, area: Rect) {
    let hints: &[(&str, &str)] = if let Some(input) = &b.input {
        match input.kind {
            InputKind::ListFilter => &[("type", "filter"), ("Enter", "keep"), ("Esc", "clear")],
            InputKind::WhereClause => &[
                ("Enter", "apply (empty = none)"),
                ("Esc", "cancel"),
                ("e.g.", "id > 10 AND name LIKE '%x%'"),
            ],
        }
    } else if b.detail.is_some() {
        &[("↑↓", "scroll"), ("←→", "prev/next row"), ("Esc", "close")]
    } else {
        match b.focus {
            Focus::Databases | Focus::Tables => &[
                ("↑↓", "move"),
                ("Enter", "open"),
                ("/", "filter"),
                ("r", "refresh"),
                ("Tab", "pane"),
                ("D", "disconnect"),
                ("?", "help"),
                ("q", "quit"),
            ],
            Focus::Grid => &[
                ("↑↓←→", "move"),
                ("n/p", "page"),
                ("Enter", "row detail"),
                ("s", "sort"),
                ("f", "WHERE"),
                ("F", "clear"),
                ("r", "reload"),
                ("Esc", "tables"),
                ("?", "help"),
            ],
        }
    };
    let mut spans = vec![Span::raw(" ")];
    for (k, d) in hints {
        spans.push(Span::styled(*k, Style::new().fg(ACCENT).bold()));
        spans.push(Span::styled(
            format!(" {d}  "),
            Style::new().fg(Color::DarkGray),
        ));
    }
    f.render_widget(Line::from(spans), area);
}

fn draw_detail(f: &mut Frame, b: &Browser) {
    let Some(g) = &b.grid else { return };
    let Some(r) = g.state.selected() else { return };
    let Some(row) = g.page.rows.get(r) else {
        return;
    };
    let area = f.area();
    let area = centered(area, area.width * 4 / 5, area.height * 4 / 5);

    let name_w = g
        .page
        .columns
        .iter()
        .map(|c| c.chars().count())
        .max()
        .unwrap_or(0);
    let mut lines: Vec<Line> = Vec::new();
    for (c, name) in g.page.columns.iter().enumerate() {
        let name_span = Span::styled(
            format!("{name:>name_w$} │ "),
            Style::new().fg(ACCENT).bold(),
        );
        match &row[c] {
            None => lines.push(Line::from(vec![
                name_span,
                Span::styled("NULL", Style::new().fg(Color::DarkGray).italic()),
            ])),
            Some(v) => {
                let mut first = true;
                for part in v.split('\n') {
                    let lead = if first {
                        name_span.clone()
                    } else {
                        Span::styled(format!("{:>name_w$} │ ", ""), Style::new().fg(ACCENT))
                    };
                    first = false;
                    lines.push(Line::from(vec![lead, Span::raw(part.replace('\r', ""))]));
                }
            }
        }
    }
    let title = format!("{}.{} · row {}", g.db, g.table, g.offset + r + 1);
    f.render_widget(Clear, area);
    f.render_widget(
        Paragraph::new(Text::from(lines))
            .wrap(Wrap { trim: false })
            .scroll((b.detail.unwrap_or(0), 0))
            .block(focus_block(&title, true)),
        area,
    );
}

fn draw_help(f: &mut Frame) {
    let keys = [
        ("General", ""),
        ("Tab / Shift-Tab", "switch pane"),
        ("q / Ctrl-C", "quit"),
        ("D", "disconnect (back to connect screen)"),
        ("", ""),
        ("Database & table lists", ""),
        ("↑↓ j k  PgUp PgDn  g G", "move"),
        ("Enter / →", "open"),
        ("/", "filter by name"),
        ("r", "refresh"),
        ("", ""),
        ("Row grid", ""),
        ("↑↓ ←→ / h j k l", "move row / column"),
        ("0  $", "first / last column"),
        ("n ]  /  p [", "next / previous page"),
        ("Enter", "show all fields of the row"),
        ("s", "sort by column (asc → desc → off)"),
        ("f  /", "WHERE filter"),
        ("F", "clear filter"),
        ("r", "reload"),
        ("Esc", "back to tables"),
    ];
    let lines: Vec<Line> = keys
        .iter()
        .map(|(k, d)| {
            if d.is_empty() {
                Line::from(Span::styled(*k, Style::new().bold().underlined()))
            } else {
                Line::from(vec![
                    Span::styled(format!("  {k:<24}"), Style::new().fg(ACCENT)),
                    Span::raw(*d),
                ])
            }
        })
        .collect();
    let area = centered(f.area(), 66, lines.len() as u16 + 2);
    f.render_widget(Clear, area);
    f.render_widget(
        Paragraph::new(lines).block(focus_block("Keys · press any key to close", true)),
        area,
    );
}
