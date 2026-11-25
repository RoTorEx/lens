mod context;
mod list;
mod reader;
pub mod startup;
mod time;

use std::collections::HashMap;
use std::io;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::Duration;

use anyhow::{Context, Result};
use chrono::Utc;
use crossterm::event::{
    self, DisableMouseCapture, EnableMouseCapture, Event, KeyCode, KeyEvent, KeyEventKind,
    KeyModifiers, MouseEvent, MouseEventKind,
};
use crossterm::execute;
use ratatui::layout::{Constraint, Layout, Position, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Padding, Paragraph, Wrap};
use ratatui::{DefaultTerminal, Frame};

use crate::index::{Index, Overview};
use crate::label;
use crate::startup::{Baseline, baseline_link};
use crate::telemetry;
use crate::{detail, evidence};
use list::Entry;
use reader::Reader;

// AI Session Hub's Sunset palette uses warm labels and magenta selection.
const PROJECT: Color = Color::LightRed;
const READER: Color = Color::LightMagenta;
const LABEL: Style = Style::new().fg(Color::Yellow);
const MUTED: Style = LABEL.add_modifier(Modifier::DIM);
const TEXT: Style = Style::new().fg(Color::White);
const SELECTED: Style = Style::new().fg(Color::Black).bg(READER);
const MIN_WIDTH: u16 = 34;
const MIN_HEIGHT: u16 = 10;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Focus {
    Sessions,
    Details,
}

struct Loaded {
    key: String,
    rows: Vec<reader::Row>,
    context: Option<context::Browser>,
}

enum Job {
    Details(String),
    Time(String),
    Evidence(evidence::Query),
}

enum LoadedView {
    Details(Box<Loaded>),
    Time(String, Result<telemetry::Report>),
    Evidence(evidence::Query, evidence::Report),
}

struct App {
    entries: Vec<Entry>,
    home: PathBuf,
    cursor: Option<usize>,
    list_offset: usize,
    focus: Focus,
    reader: Reader,
    context: Option<context::Browser>,
    loading: bool,
    list_area: Rect,
    detail_area: Rect,
    notice: String,
}

impl App {
    fn new(
        report: Overview,
        unreadable: usize,
        home: PathBuf,
        keys: Vec<String>,
        titles: HashMap<String, String>,
    ) -> Self {
        let mut notices = Vec::new();
        if report.empty > 0 {
            notices.push(format!("{} journals lack usage counters", report.empty));
        }
        if report.bad_records > 0 {
            notices.push(format!("{} unreadable records", report.bad_records));
        }
        if unreadable > 0 {
            notices.push(format!("{unreadable} unreadable journal paths"));
        }

        Self {
            entries: list::entries(report.sessions, &keys, titles),
            home,
            cursor: None,
            list_offset: 0,
            focus: Focus::Sessions,
            reader: Reader::default(),
            context: None,
            loading: false,
            list_area: Rect::default(),
            detail_area: Rect::default(),
            notice: notices.join(" · "),
        }
    }

    fn selected(&self) -> Option<&Entry> {
        self.entries.get(self.cursor?)
    }

    fn select(&mut self, cursor: usize, jobs: &Sender<Job>) {
        let Some(entry) = self.entries.get(cursor) else {
            return;
        };
        if self.cursor == Some(cursor) {
            return;
        }
        self.cursor = Some(cursor);
        self.reader.reset();
        self.context = None;
        self.loading = jobs.send(Job::Details(entry.session.key.clone())).is_ok();
        let loading = if self.loading {
            "Loading request details…"
        } else {
            "Request details are unavailable."
        };
        self.set_details(vec![Line::styled(loading, MUTED).into()]);
    }

    fn move_selection(&mut self, distance: isize, jobs: &Sender<Job>) {
        let last = self.entries.len().saturating_sub(1);
        let cursor = self
            .cursor
            .unwrap_or(0)
            .saturating_add_signed(distance)
            .min(last);
        self.select(cursor, jobs);
    }

    fn set_details(&mut self, timeline: Vec<reader::Row>) {
        if let Some(entry) = self.selected() {
            let mut rows = reader::summary(entry, &self.home);
            rows.extend(timeline);
            self.reader.replace(rows);
        }
    }

    fn receive(&mut self, loaded: Loaded) -> bool {
        if self.loading
            && self
                .selected()
                .is_some_and(|entry| entry.session.key == loaded.key)
        {
            self.set_details(loaded.rows);
            self.context = loaded.context;
            self.loading = false;
            return true;
        }
        false
    }

    fn mouse(&mut self, mouse: MouseEvent, jobs: &Sender<Job>) -> bool {
        let distance = match mouse.kind {
            MouseEventKind::ScrollUp => -3,
            MouseEventKind::ScrollDown => 3,
            _ => return false,
        };
        let pointer = Position::new(mouse.column, mouse.row);
        if self.detail_area.contains(pointer) {
            self.reader.move_by(distance);
            return true;
        }
        if self.list_area.contains(pointer) {
            self.move_selection(distance, jobs);
            return true;
        }
        false
    }

    fn key(&mut self, key: KeyEvent, jobs: &Sender<Job>) -> bool {
        if key.kind == KeyEventKind::Release {
            return false;
        }
        match key.code {
            KeyCode::Tab | KeyCode::BackTab => {
                self.focus = match self.focus {
                    Focus::Sessions => Focus::Details,
                    Focus::Details => Focus::Sessions,
                };
            }
            KeyCode::Left => self.focus = Focus::Sessions,
            KeyCode::Right => self.focus = Focus::Details,
            KeyCode::PageUp => self.reader.move_by(-(self.reader.page() as isize)),
            KeyCode::PageDown => self.reader.move_by(self.reader.page() as isize),
            KeyCode::Char('s' | 'ы') => {
                self.reader.jump_to("Startup");
                self.focus = Focus::Details;
            }
            KeyCode::Up if self.focus == Focus::Details => self.reader.move_by(-1),
            KeyCode::Down if self.focus == Focus::Details => self.reader.move_by(1),
            KeyCode::Home if self.focus == Focus::Details => self.reader.top = 0,
            KeyCode::End if self.focus == Focus::Details => self.reader.top = self.reader.max_top(),
            KeyCode::Up => self.move_selection(-1, jobs),
            KeyCode::Down => self.move_selection(1, jobs),
            KeyCode::Home => self.select(0, jobs),
            KeyCode::End => self.select(self.entries.len().saturating_sub(1), jobs),
            KeyCode::Esc | KeyCode::Char('q' | 'й') => return true,
            KeyCode::Char('c' | 'с') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                return true;
            }
            _ => {}
        }
        false
    }
}

struct Mouse;

impl Drop for Mouse {
    fn drop(&mut self) {
        let _ = execute!(io::stdout(), DisableMouseCapture);
    }
}

pub fn run(
    index: Index,
    report: Overview,
    unreadable: usize,
    home: PathBuf,
    keys: Vec<String>,
    titles: HashMap<String, String>,
    codex_instructions: Option<String>,
) -> Result<()> {
    let measurements = index.baselines()?;
    let mut baselines = startup::Browser::new(measurements.clone());
    let (jobs, work) = mpsc::channel();
    let (ready, results) = mpsc::channel();
    thread::Builder::new()
        .name("lens-details".into())
        .spawn(move || {
            load_details(
                index,
                work,
                ready,
                codex_instructions.as_deref(),
                &measurements,
            )
        })
        .context("start the details worker")?;
    let mut app = App::new(report, unreadable, home, keys, titles);
    app.select(0, &jobs);

    let mut terminal = match ratatui::try_init() {
        Ok(terminal) => terminal,
        Err(error) => {
            let _ = ratatui::try_restore();
            return Err(error.into());
        }
    };
    let mouse = Mouse;
    let result = execute!(terminal.backend_mut(), EnableMouseCapture)
        .map_err(anyhow::Error::from)
        .and_then(|()| event_loop(&mut terminal, &mut app, &jobs, &results, &mut baselines));
    drop(mouse);
    let restored = ratatui::try_restore();
    result?;
    Ok(restored?)
}

fn load_details(
    mut index: Index,
    work: Receiver<Job>,
    ready: Sender<LoadedView>,
    codex_instructions: Option<&str>,
    baselines: &[Baseline],
) {
    let mut pending = None;
    while let Some(mut next) = pending.take().or_else(|| work.recv().ok()) {
        // Collapse consecutive moves, but keep a timing request separate from
        // a selection that is still loading behind the timing overlay.
        while let Ok(job) = work.try_recv() {
            if std::mem::discriminant(&job) != std::mem::discriminant(&next) {
                pending = Some(job);
                break;
            }
            next = job;
        }
        let key = match next {
            Job::Details(key) => key,
            Job::Time(key) => {
                let report = index
                    .refresh_session(&key)
                    .and_then(|()| telemetry::session_report(&index, &key));
                if ready.send(LoadedView::Time(key, report)).is_err() {
                    return;
                }
                continue;
            }
            Job::Evidence(query) => {
                let report = query.inspect();
                if ready.send(LoadedView::Evidence(query, report)).is_err() {
                    return;
                }
                continue;
            }
        };
        let (rows, context) = match index.timeline(&key) {
            Ok((session, requests, compactions)) => {
                let tools = detail::collect(&session, &requests, &compactions).ok();
                let mut rows = reader::tool_activity(tools.as_ref());
                rows.extend(reader::usage(&session));
                let sample = requests.first().and_then(|first| {
                    crate::startup::from_session(&session, first, codex_instructions)
                        .ok()
                        .flatten()
                });
                let link = baseline_link(sample.as_ref(), baselines);
                if let Some(first) = requests.first() {
                    rows.extend(startup::session_rows(first, sample.as_ref(), &link));
                }
                rows.extend(reader::timeline(&requests, &compactions, tools.as_ref()));
                (
                    rows,
                    Some(context::Browser::new(
                        session,
                        requests,
                        compactions,
                        tools,
                        sample,
                        link,
                    )),
                )
            }
            Err(_) => (
                vec![Line::styled("Request details are unavailable.", MUTED).into()],
                None,
            ),
        };
        if ready
            .send(LoadedView::Details(Box::new(Loaded { key, rows, context })))
            .is_err()
        {
            break;
        }
    }
}

fn event_loop(
    terminal: &mut DefaultTerminal,
    app: &mut App,
    jobs: &Sender<Job>,
    results: &Receiver<LoadedView>,
    baselines: &mut startup::Browser,
) -> Result<()> {
    let mut draw = true;
    let mut last_second = None;
    let mut show_startup = false;
    let mut show_context = false;
    let mut timing: Option<time::View> = None;
    let mut open_startup_on_load = false;
    loop {
        let now = Utc::now().timestamp_millis();
        let second = now / 1000;
        if last_second != Some(second) {
            last_second = Some(second);
            draw = true;
            if let Some(view) = timing.as_mut().filter(|view| view.refresh_due()) {
                request_time(view, jobs);
            }
        }
        for loaded in results.try_iter() {
            let loaded = match loaded {
                LoadedView::Details(loaded) => *loaded,
                LoadedView::Time(key, report) => {
                    if let Some(view) = timing.as_mut().filter(|view| view.key == key) {
                        view.update(report);
                        draw = true;
                    }
                    continue;
                }
                LoadedView::Evidence(query, report) => {
                    if let Some(context) = app.context.as_mut() {
                        draw |= context.receive_evidence(query, report);
                    }
                    continue;
                }
            };
            if !app.receive(loaded) {
                continue;
            }
            if std::mem::take(&mut open_startup_on_load)
                && let Some(context) = app.context.as_mut()
            {
                context.open_startup();
            }
            if show_startup {
                baselines.setup_loaded(app.context.as_ref().map(context::Browser::baseline_link));
            }
            draw = true;
        }
        if draw {
            terminal.draw(|frame| {
                if let Some(view) = timing.as_mut() {
                    view.render(frame);
                } else if show_startup {
                    baselines.render(
                        frame,
                        Some(if show_context { "Context" } else { "Sessions" }),
                    );
                } else if show_context {
                    render_context(frame, app);
                } else {
                    render(frame, app, now);
                }
            })?;
            draw = false;
        }
        if event::poll(Duration::from_millis(50))? {
            let event = event::read()?;
            if let Some(view) = timing.as_mut() {
                match view.event(event) {
                    time::Action::Stay => {}
                    time::Action::Back => timing = None,
                    time::Action::Quit => return Ok(()),
                    time::Action::Refresh => request_time(view, jobs),
                }
                draw = true;
                continue;
            }
            match event {
                Event::Key(key)
                    if !show_startup
                        && key.kind != KeyEventKind::Release
                        && matches!(key.code, KeyCode::Char('t' | 'е')) =>
                {
                    if let Some(entry) = app.selected() {
                        let mut view = time::View::new(entry.session.key.clone());
                        request_time(&mut view, jobs);
                        timing = Some(view);
                        draw = true;
                    }
                }
                Event::Key(key)
                    if key.kind != KeyEventKind::Release
                        && matches!(key.code, KeyCode::Char('b' | 'и')) =>
                {
                    if !show_startup && let Some(entry) = app.selected() {
                        baselines.open_for(
                            entry.session.client,
                            app.context.as_ref().map(context::Browser::baseline_link),
                            app.loading,
                        );
                    }
                    show_startup = !show_startup;
                    draw = true;
                }
                Event::Key(key)
                    if show_startup
                        && key.kind != KeyEventKind::Release
                        && key.code == KeyCode::Esc =>
                {
                    show_startup = false;
                    draw = true;
                }
                event if show_startup => {
                    if baselines.event(event) {
                        return Ok(());
                    }
                    draw = true;
                }
                Event::Key(key)
                    if !show_context
                        && key.kind != KeyEventKind::Release
                        && key.code == KeyCode::Enter
                        && app.selected().is_some() =>
                {
                    show_context = true;
                    draw = true;
                }
                Event::Key(key)
                    if show_context
                        && key.kind != KeyEventKind::Release
                        && key.code == KeyCode::Esc =>
                {
                    show_context = false;
                    open_startup_on_load = false;
                    draw = true;
                }
                Event::Key(key)
                    if show_context
                        && key.kind != KeyEventKind::Release
                        && (matches!(key.code, KeyCode::Char('q' | 'й'))
                            || (matches!(key.code, KeyCode::Char('c' | 'с'))
                                && key.modifiers.contains(KeyModifiers::CONTROL))) =>
                {
                    return Ok(());
                }
                event if show_context => {
                    if let Some(context) = app.context.as_mut() {
                        context.event(event);
                        if let Some(query) = context.pending_evidence()
                            && jobs.send(Job::Evidence(query.clone())).is_err()
                        {
                            context.receive_evidence(
                                query,
                                evidence::Report::unavailable("The journal reader stopped."),
                            );
                        }
                    } else if app.loading
                        && matches!(event, Event::Key(key) if key.kind != KeyEventKind::Release
                            && matches!(key.code, KeyCode::Char('s' | 'ы')))
                    {
                        open_startup_on_load = true;
                    }
                    draw = true;
                }
                Event::Key(key) => {
                    if app.key(key, jobs) {
                        return Ok(());
                    }
                    draw = true;
                }
                Event::Mouse(mouse) => draw |= app.mouse(mouse, jobs),
                Event::Resize(_, _) => draw = true,
                _ => {}
            }
        }
    }
}

fn request_time(view: &mut time::View, jobs: &Sender<Job>) {
    view.pending = jobs.send(Job::Time(view.key.clone())).is_ok();
    if !view.pending {
        view.update(Err(anyhow::anyhow!("details worker stopped")));
    }
}

fn render_context(frame: &mut Frame<'_>, app: &mut App) {
    let entry = app.cursor.and_then(|cursor| app.entries.get(cursor));
    if let (Some(context), Some(entry)) = (app.context.as_mut(), entry) {
        context.render(frame, entry);
        return;
    }
    let status = if app.loading {
        "Loading context history…"
    } else {
        "Context history is unavailable."
    };
    frame.render_widget(
        Paragraph::new(format!("Lens › Context\n{status}\n\nEsc sessions"))
            .wrap(Wrap { trim: true }),
        frame.area(),
    );
}

fn render(frame: &mut Frame<'_>, app: &mut App, now: i64) {
    let area = frame.area();
    if area.width < MIN_WIDTH || area.height < MIN_HEIGHT {
        app.list_area = Rect::default();
        app.detail_area = Rect::default();
        frame.render_widget(
            Paragraph::new(format!("Resize to {MIN_WIDTH} × {MIN_HEIGHT} · q quit"))
                .wrap(Wrap { trim: true }),
            area,
        );
        return;
    }

    let footer_height = if !app.notice.is_empty() || area.width < 85 {
        2
    } else {
        1
    };
    let [heading, body, footer] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Min(1),
        Constraint::Length(footer_height),
    ])
    .areas(area);

    let count = format!("{} sessions", app.entries.len());
    frame.render_widget(
        Paragraph::new(Line::from(vec![
            Span::styled("Lens", TEXT.add_modifier(Modifier::BOLD)),
            Span::styled(format!(" · {count}"), LABEL),
        ])),
        heading,
    );

    let [left, right] = if body.width >= 74 {
        Layout::horizontal([
            Constraint::Length(session_width(body.width)),
            Constraint::Min(1),
        ])
        .areas(body)
    } else {
        Layout::vertical([
            Constraint::Length((body.height / 3).clamp(4, 10)),
            Constraint::Min(1),
        ])
        .areas(body)
    };
    app.list_area = left;
    app.detail_area = right;
    let block = pane("Sessions".into(), Focus::Sessions, app.focus);
    let list_area = block.inner(left);
    frame.render_widget(block, left);
    list::draw(
        frame,
        list_area,
        &app.entries,
        app.cursor,
        &mut app.list_offset,
        now,
    );
    draw_details(frame, app, right);

    let focused = if app.focus == Focus::Details {
        "Details"
    } else {
        "Sessions"
    };
    let keys = if area.width >= 85 {
        format!("{focused} · ↑↓ · Enter context · t time · Tab focus · s startup · b baselines · q")
    } else {
        "↑↓ move · Enter context · t time".into()
    };
    let mut lines = vec![Line::styled(keys, TEXT)];
    if !app.notice.is_empty() {
        lines.push(Line::styled(app.notice.as_str(), MUTED));
    } else if area.width < 85 {
        lines.push(Line::styled("Tab focus · s startup · b baselines", MUTED));
    }
    frame.render_widget(Paragraph::new(lines), footer);
}

fn session_width(available: u16) -> u16 {
    (available / 5 * 2).clamp(36, 46)
}

fn pane(title: String, focus: Focus, active: Focus) -> Block<'static> {
    let color = match focus {
        _ if active != focus => Color::Yellow,
        Focus::Sessions => PROJECT,
        Focus::Details => READER,
    };
    let borders = if focus == Focus::Sessions {
        Borders::TOP
    } else {
        Borders::LEFT
    };
    Block::new()
        .title(format!(" {title} "))
        .borders(borders)
        .border_style(Style::new().fg(color))
        .title_style(TEXT)
        .padding(Padding::horizontal(1))
}

fn draw_details(frame: &mut Frame<'_>, app: &mut App, area: Rect) {
    let title = app.selected().map_or_else(
        || "Details".to_owned(),
        |entry| format!("Details · {}", label(&entry.id, 46)),
    );
    let block = pane(title, Focus::Details, app.focus);
    let inner = block.inner(area);
    frame.render_widget(block, area);
    app.reader.render(frame, inner);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::index::Session;
    use crate::journal::{Client, FileStamp};

    #[test]
    fn extra_width_goes_to_details_after_the_list_reaches_its_cap() {
        assert_eq!(session_width(80), 36);
        assert_eq!(session_width(110), 44);
        assert_eq!(session_width(160), 46);
        assert_eq!(session_width(220), 46);
    }

    #[test]
    fn moving_the_cursor_ignores_an_earlier_sessions_details() {
        let mut app = App::new(
            Overview {
                sessions: vec![
                    session("codex:00123456", "first"),
                    session("codex:00987654", "second"),
                ],
                empty: 0,
                bad_records: 0,
            },
            0,
            "/fixtures".into(),
            vec!["codex:00123456".into(), "codex:00987654".into()],
            HashMap::from([("codex:00987654".into(), "Selected session name".into())]),
        );
        let (jobs, work) = mpsc::channel();
        app.select(0, &jobs);
        app.key(KeyEvent::new(KeyCode::Down, KeyModifiers::NONE), &jobs);
        assert!(matches!(work.try_recv().unwrap(), Job::Details(key) if key == "codex:00123456"));
        assert!(matches!(work.try_recv().unwrap(), Job::Details(key) if key == "codex:00987654"));
        assert!(!app.receive(Loaded {
            key: "codex:00123456".into(),
            rows: vec![Line::raw("stale timeline").into()],
            context: None,
        }));
        assert!(
            app.receive(Loaded {
                key: "codex:00987654".into(),
                rows: reader::usage(&app.selected().unwrap().session)
                    .into_iter()
                    .chain([Line::raw("selected timeline").into()])
                    .collect(),
                context: None,
            })
        );

        let mut terminal =
            ratatui::Terminal::new(ratatui::backend::TestBackend::new(105, 24)).unwrap();
        terminal
            .draw(|frame| render(frame, &mut app, 1_770_000_050_000))
            .unwrap();
        let view: String = terminal
            .backend()
            .buffer()
            .content
            .iter()
            .map(|cell| cell.symbol())
            .collect();
        assert!(view.contains("Details · 987654"));
        assert!(view.contains("Selected session name"));
        assert!(view.contains("Client       Codex"));
        assert!(view.contains("Latest model second"));
        assert!(view.contains("540.91K (540,905)"));
        assert!(view.contains("selected timeline"));
        assert!(!view.contains("stale timeline"));
    }

    fn session(key: &str, model: &str) -> Session {
        Session {
            key: key.into(),
            client: Client::Codex,
            path: "/fixtures/journal.jsonl".into(),
            stamp: FileStamp {
                dev: 0,
                ino: 0,
                size: 0,
                mtime: 0,
                mtime_ns: 0,
            },
            offset: 0,
            started: Some(1_770_000_000_000),
            ended: Some(1_770_000_001_000),
            last_request: Some(1_770_000_001_000),
            cwd: Some("/fixtures/project".into()),
            model: Some(model.into()),
            bad_records: 0,
            requests: 1,
            peak: Some(540_905),
            cached: 0,
            input_with_cache_counts: 0,
            compactions: 0,
        }
    }
}
