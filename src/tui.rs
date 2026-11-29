mod context;
mod list;
pub(crate) mod reader;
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
    KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
};
use crossterm::execute;
use ratatui::layout::{Constraint, Layout, Position, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::Line;
use ratatui::widgets::{Block, Borders, Padding, Paragraph, Wrap};
use ratatui::{DefaultTerminal, Frame};

use crate::ListArgs;
use crate::index::{Index, Overview, Request, Session};
use crate::journal::{Client, Discovery, FileStamp};
use crate::label;
use crate::startup::{Baseline, baseline_link};
use crate::telemetry;
use crate::{detail, evidence};
use list::Entry;
use reader::{Link, Reader, Row};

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

#[derive(Default)]
struct Catalog {
    entries: Vec<Entry>,
    notice: String,
}

impl Catalog {
    fn new(
        report: Overview,
        unreadable: usize,
        keys: Vec<String>,
        titles: HashMap<String, String>,
    ) -> Self {
        let notices = [
            (report.empty, "journals lack usage counters"),
            (
                usize::try_from(report.bad_records).unwrap_or_default(),
                "unreadable records",
            ),
            (unreadable, "unreadable journal paths"),
        ];
        Self {
            entries: list::entries(report.sessions, &keys, titles),
            notice: notices
                .iter()
                .filter(|(count, _)| *count > 0)
                .map(|(count, text)| format!("{count} {text}"))
                .collect::<Vec<_>>()
                .join(" · "),
        }
    }
}

struct Sources {
    home: PathBuf,
    claude: PathBuf,
    codex: PathBuf,
    filters: ListArgs,
}

impl Sources {
    fn discover(&self) -> Discovery {
        Discovery::read(&self.home, &self.claude, &self.codex)
    }

    fn catalog(&self, index: &mut Index) -> Result<Catalog> {
        let refresh = index.refresh(&self.discover())?;
        let report = self.filters.overview(index, true)?;
        let keys = index.session_keys()?;
        let titles = crate::titles::read(&self.codex, &report.sessions);
        Ok(Catalog::new(report, refresh.unreadable, keys, titles))
    }
}

struct Loaded {
    key: String,
    session: Option<Session>,
    rows: Vec<Row>,
    context: Option<context::Browser>,
}

enum Job {
    Details(String),
    Refresh,
    Time {
        target: time::Target,
        stamp: Option<FileStamp>,
        discover_journals: bool,
    },
    Evidence(evidence::Query),
    Baselines(Option<String>, bool),
    Recordings,
    Week,
}

enum LoadedView {
    OpenFailed(anyhow::Error),
    Details(Box<Loaded>),
    Catalog(Result<Catalog>),
    Time(time::Target, Result<telemetry::Report>),
    Evidence(evidence::Query, evidence::Report),
    Baselines(Result<(Vec<Baseline>, usize)>, Option<Result<i64>>),
    Recordings(Result<Vec<telemetry::Recording>>),
    Week(Result<Vec<crate::review::Row>>),
}

enum ContextTarget {
    Request(usize),
    Example(Box<crate::review::ExampleTarget>),
    Restore(context::Selection),
}

struct App {
    entries: Vec<Entry>,
    visible: Vec<usize>,
    home: PathBuf,
    cursor: Option<usize>,
    list_offset: usize,
    limit: Option<usize>,
    peak: bool,
    query: String,
    searching: bool,
    focus: Focus,
    reader: Reader,
    active: Option<String>,
    stamp: Option<FileStamp>,
    context: Option<context::Browser>,
    target: Option<ContextTarget>,
    stale_example: bool,
    loading: bool,
    refreshing: bool,
    list_area: Rect,
    detail_area: Rect,
    notice: String,
}

impl App {
    fn new(catalog: Catalog, home: PathBuf, limit: Option<usize>) -> Self {
        let mut app = Self {
            entries: catalog.entries,
            visible: Vec::new(),
            home,
            cursor: None,
            list_offset: 0,
            limit,
            peak: false,
            query: String::new(),
            searching: false,
            focus: Focus::Sessions,
            reader: Reader::default(),
            active: None,
            stamp: None,
            context: None,
            target: None,
            stale_example: false,
            loading: false,
            refreshing: false,
            list_area: Rect::default(),
            detail_area: Rect::default(),
            notice: catalog.notice,
        };
        app.filter(None);
        app
    }

    fn selected(&self) -> Option<&Entry> {
        self.entries.get(*self.visible.get(self.cursor?)?)
    }

    fn filter(&mut self, keep: Option<&str>) {
        let query = self.query.trim().to_lowercase();
        self.visible = self
            .entries
            .iter()
            .enumerate()
            .filter_map(|(index, entry)| {
                let matches = query.is_empty()
                    || entry.name.to_lowercase().contains(&query)
                    || entry
                        .session
                        .cwd
                        .as_deref()
                        .is_some_and(|path| path.to_lowercase().contains(&query))
                    || entry.session.key.to_lowercase().contains(&query);
                matches.then_some(index)
            })
            .collect();
        self.visible.sort_by(|&left, &right| {
            let a = &self.entries[left].session;
            let b = &self.entries[right].session;
            let ranked = if self.peak {
                b.peak.cmp(&a.peak)
            } else {
                b.last_request.cmp(&a.last_request)
            };
            ranked
                .then_with(|| b.ended.cmp(&a.ended))
                .then_with(|| a.key.cmp(&b.key))
        });
        if let Some(limit) = self.limit {
            self.visible.truncate(limit);
        }
        self.cursor = keep
            .and_then(|key| {
                self.visible
                    .iter()
                    .position(|&entry| self.entries[entry].session.key == key)
            })
            .or_else(|| (!self.visible.is_empty()).then_some(0));
    }

    fn refilter(&mut self, jobs: &Sender<Job>) {
        let keep = self.selected().map(|entry| entry.session.key.clone());
        self.filter(keep.as_deref());
        self.ensure_selected(jobs);
    }

    fn ensure_selected(&mut self, jobs: &Sender<Job>) {
        if let Some(key) = self.selected().map(|entry| entry.session.key.clone()) {
            if self.active.as_ref() != Some(&key) || self.context.is_none() && !self.loading {
                self.request_details(key, jobs);
            }
        } else {
            self.active = None;
            self.context = None;
            self.target = None;
            self.stale_example = false;
            self.loading = false;
            self.stamp = None;
            self.reader.reset();
            self.reader.replace(Vec::new());
        }
    }

    fn request_details(&mut self, key: String, jobs: &Sender<Job>) {
        self.stale_example = false;
        let changed = self.active.as_ref() != Some(&key);
        if changed {
            self.active = Some(key.clone());
            self.reader.reset();
            self.context = None;
            self.target = None;
            self.stamp = None;
        }
        self.loading = jobs.send(Job::Details(key.clone())).is_ok();
        if changed {
            let note = if self.loading {
                "Loading session…"
            } else {
                "Session details are unavailable."
            };
            self.set_details(&key, vec![Line::styled(note, MUTED).into()]);
        }
    }

    fn open_target(&mut self, target: ContextTarget, jobs: &Sender<Job>) {
        let Some(view) = self.context.as_mut() else {
            self.target = Some(target);
            return;
        };
        match target {
            ContextTarget::Request(0) => view.open_startup(),
            ContextTarget::Request(request) => {
                if !view.open_request(request, false) {
                    self.context = None;
                    return;
                }
            }
            ContextTarget::Example(example) => {
                if !view.matches_example(&example) || !view.open_request(example.index, true) {
                    self.stale_example = true;
                    self.context = None;
                    return;
                }
            }
            ContextTarget::Restore(selection) => view.restore_selection(&selection),
        }
        request_evidence(view, jobs);
    }

    fn select(&mut self, cursor: usize, jobs: &Sender<Job>) {
        if cursor < self.visible.len() {
            self.cursor = Some(cursor);
            self.ensure_selected(jobs);
        }
    }

    fn move_selection(&mut self, distance: isize, jobs: &Sender<Job>) {
        let cursor = self
            .cursor
            .unwrap_or(0)
            .saturating_add_signed(distance)
            .min(self.visible.len().saturating_sub(1));
        self.select(cursor, jobs);
    }

    fn set_details(&mut self, key: &str, detail: Vec<Row>) {
        if let Some(entry) = self.selected().filter(|entry| entry.session.key == key) {
            let mut rows = reader::summary(entry, &self.home);
            rows.extend(detail);
            self.reader.replace(rows);
            if self.focus == Focus::Details {
                self.reader.focus_link();
            }
        }
    }

    fn receive(&mut self, mut loaded: Loaded, jobs: &Sender<Job>) -> bool {
        if self.active.as_ref() != Some(&loaded.key) {
            return false;
        }
        if let Some(session) = loaded.session {
            self.stamp = Some(session.stamp);
            let keep = self.selected().map(|entry| entry.session.key.clone());
            if let Some(entry) = self
                .entries
                .iter_mut()
                .find(|entry| entry.session.key == session.key)
            {
                entry.session = session;
                self.filter(keep.as_deref());
            }
        }
        if let Some((new, old)) = loaded.context.as_mut().zip(self.context.as_ref()) {
            new.preserve_selection(old);
        }
        self.set_details(&loaded.key, loaded.rows);
        self.context = loaded.context;
        self.loading = false;
        if let Some(target) = self.target.take() {
            self.open_target(target, jobs);
        } else if let Some(view) = self.context.as_mut() {
            request_evidence(view, jobs);
        }
        true
    }

    fn receive_catalog(&mut self, catalog: Result<Catalog>, jobs: &Sender<Job>, context: bool) {
        self.refreshing = false;
        match catalog {
            Ok(catalog) => {
                let keep = self.selected().map(|entry| entry.session.key.clone());
                self.entries = catalog.entries;
                self.notice = catalog.notice;
                self.filter(keep.as_deref());
                let key = if context {
                    self.active.clone()
                } else {
                    self.selected().map(|entry| entry.session.key.clone())
                };
                if let Some(key) = key {
                    self.request_details(key, jobs);
                } else {
                    self.ensure_selected(jobs);
                }
            }
            Err(_) => self.notice = "Refresh failed. Press r to try again.".into(),
        }
    }

    fn focus(&mut self, focus: Focus) {
        self.focus = focus;
        if focus == Focus::Details {
            self.reader.focus_link();
        } else {
            self.reader.unfocus_link();
        }
    }

    fn mouse(&mut self, mouse: MouseEvent, jobs: &Sender<Job>) -> Option<Link> {
        let pointer = Position::new(mouse.column, mouse.row);
        if mouse.kind == MouseEventKind::Down(MouseButton::Left) {
            if self.list_area.contains(pointer) {
                self.searching = false;
                self.focus(Focus::Sessions);
                self.select(
                    self.list_offset + usize::from(mouse.row - self.list_area.y),
                    jobs,
                );
            } else if self.detail_area.contains(pointer) {
                let link = self
                    .reader
                    .link_at(usize::from(mouse.row - self.detail_area.y))
                    .cloned();
                if link.is_some() {
                    return link;
                }
            }
            return None;
        }
        let distance = match mouse.kind {
            MouseEventKind::ScrollUp => -3,
            MouseEventKind::ScrollDown => 3,
            _ => return None,
        };
        if self.detail_area.contains(pointer) {
            self.reader.move_by(distance);
        } else if self.list_area.contains(pointer) {
            self.move_selection(distance, jobs);
        }
        None
    }

    fn search_key(&mut self, key: KeyEvent, jobs: &Sender<Job>) {
        match key.code {
            KeyCode::Enter => self.searching = false,
            KeyCode::Esc => {
                self.query.clear();
                self.searching = false;
                self.refilter(jobs);
            }
            KeyCode::Up | KeyCode::Down => {
                self.searching = false;
                self.move_selection(if key.code == KeyCode::Up { -1 } else { 1 }, jobs);
            }
            KeyCode::Backspace => {
                self.query.pop();
                self.refilter(jobs);
            }
            KeyCode::Char(ch)
                if !key
                    .modifiers
                    .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) =>
            {
                self.query.push(ch);
                self.refilter(jobs);
            }
            _ => {}
        }
    }

    fn key(&mut self, key: KeyEvent, jobs: &Sender<Job>) {
        match key.code {
            KeyCode::Char('/') => {
                self.focus(Focus::Sessions);
                self.searching = true;
            }
            KeyCode::Esc if !self.query.is_empty() => {
                self.query.clear();
                self.refilter(jobs);
            }
            KeyCode::Char('p' | 'з') => {
                self.peak = !self.peak;
                self.focus(Focus::Sessions);
                self.filter(None);
                self.ensure_selected(jobs);
            }
            KeyCode::Tab | KeyCode::BackTab => self.focus(if self.focus == Focus::Sessions {
                Focus::Details
            } else {
                Focus::Sessions
            }),
            KeyCode::Left => self.focus(Focus::Sessions),
            KeyCode::Right => self.focus(Focus::Details),
            KeyCode::PageUp => self.reader.move_by(-(self.reader.page() as isize)),
            KeyCode::PageDown => self.reader.move_by(self.reader.page() as isize),
            KeyCode::Up | KeyCode::Down if self.focus == Focus::Details => {
                let step = if key.code == KeyCode::Up { -1 } else { 1 };
                if !self.reader.move_link(step) {
                    self.reader.move_by(step);
                }
            }
            KeyCode::Home if self.focus == Focus::Details => self.reader.top = 0,
            KeyCode::End if self.focus == Focus::Details => self.reader.top = self.reader.max_top(),
            KeyCode::Up => self.move_selection(-1, jobs),
            KeyCode::Down => self.move_selection(1, jobs),
            KeyCode::Home => self.select(0, jobs),
            KeyCode::End => self.select(self.visible.len().saturating_sub(1), jobs),
            _ => {}
        }
    }
}

struct Mouse;

impl Drop for Mouse {
    fn drop(&mut self) {
        let _ = execute!(io::stdout(), DisableMouseCapture);
    }
}

pub fn run(
    path: PathBuf,
    home: PathBuf,
    claude: PathBuf,
    codex: PathBuf,
    filters: ListArgs,
) -> Result<()> {
    let sources = Sources {
        home: home.clone(),
        claude,
        codex,
        filters,
    };
    let (jobs, work) = mpsc::channel();
    jobs.send(Job::Refresh).context("read the local journals")?;
    let (ready, results) = mpsc::channel();
    thread::Builder::new()
        .name("lens-details".into())
        .spawn(move || match Index::open(&path) {
            Ok(index) => load_details(index, sources, work, ready),
            Err(error) => {
                let _ = ready.send(LoadedView::OpenFailed(error));
            }
        })
        .context("start the details worker")?;
    let mut app = App::new(
        Catalog::default(),
        home,
        filters.limit.map(|limit| limit as usize),
    );

    let mut terminal = match ratatui::try_init() {
        Ok(terminal) => terminal,
        Err(error) => {
            let _ = ratatui::try_restore();
            return Err(error.into());
        }
    };
    let mouse = Mouse;
    app.refreshing = true;
    let result = execute!(terminal.backend_mut(), EnableMouseCapture)
        .map_err(anyhow::Error::from)
        .and_then(|()| event_loop(&mut terminal, &mut app, &jobs, &results));
    drop(mouse);
    let restored = ratatui::try_restore();
    result?;
    Ok(restored?)
}

fn details(
    index: &Index,
    sources: &Sources,
    session: Session,
    requests: Vec<Request>,
    compactions: Vec<i64>,
) -> Loaded {
    let tools = detail::collect(&session, &requests, &compactions).ok();
    let mut rows = reader::usage(&session).into_iter().collect::<Vec<_>>();
    rows.extend(reader::tool_activity(tools.as_ref()));
    let instructions = (session.client == Client::Codex)
        .then(|| crate::startup::core_instructions(&sources.codex, Client::Codex))
        .flatten();
    let sample = requests.first().and_then(|first| {
        crate::startup::from_session(&session, first, instructions.as_deref())
            .ok()
            .flatten()
    });
    let baselines = if sample.as_ref().is_some_and(|sample| sample.cold_start) {
        index
            .read_baselines()
            .map(|(baselines, _)| baselines)
            .unwrap_or_default()
    } else {
        Vec::new()
    };
    let link = baseline_link(sample.as_ref(), &baselines);
    if let Some(first) = requests.first() {
        rows.push(Row::Section("Startup"));
        rows.push(
            Line::styled(
                format!(
                    "{}{} · s details",
                    startup::input_label(sample.as_ref()),
                    crate::grouped(first.usage.input)
                ),
                LABEL,
            )
            .into(),
        );
    }
    Loaded {
        key: session.key.clone(),
        context: Some(context::Browser::new(
            session.clone(),
            requests,
            compactions,
            tools,
            sample,
            link,
        )),
        session: Some(session),
        rows,
    }
}

fn load_details(
    mut index: Index,
    sources: Sources,
    work: Receiver<Job>,
    ready: Sender<LoadedView>,
) {
    let mut pending = None;
    while let Some(mut next) = pending.take().or_else(|| work.recv().ok()) {
        while let Ok(job) = work.try_recv() {
            if matches!(
                (&next, &job),
                (Job::Details(_), Job::Details(_)) | (Job::Evidence(_), Job::Evidence(_))
            ) {
                next = job;
            } else {
                pending = Some(job);
                break;
            }
        }
        let view = match next {
            Job::Details(key) => {
                let loaded = match index
                    .refresh_session(&key)
                    .and_then(|()| index.timeline(&key))
                {
                    Ok((session, requests, compactions)) => {
                        details(&index, &sources, session, requests, compactions)
                    }
                    Err(_) => Loaded {
                        key,
                        session: None,
                        rows: vec![
                            Line::styled(
                                "Request details are unavailable. Press r to refresh.",
                                MUTED,
                            )
                            .into(),
                        ],
                        context: None,
                    },
                };
                LoadedView::Details(Box::new(loaded))
            }
            Job::Refresh => LoadedView::Catalog(sources.catalog(&mut index)),
            Job::Evidence(query) => {
                let report = query.inspect();
                LoadedView::Evidence(query, report)
            }
            Job::Time {
                target,
                stamp,
                discover_journals,
            } => {
                let report = match &target {
                    time::Target::Session(key) => (|| {
                        index.refresh_session(key)?;
                        let (session, requests, compactions) = index.timeline(key)?;
                        let report = telemetry::session_report_for(
                            index.path()?,
                            &sources.home,
                            &session,
                            &requests,
                            &compactions,
                        );
                        if stamp != Some(session.stamp) {
                            let loaded = details(&index, &sources, session, requests, compactions);
                            let _ = ready.send(LoadedView::Details(Box::new(loaded)));
                        }
                        report
                    })(),
                    time::Target::Recording(id) => (|| {
                        let mut report = telemetry::recording_report(index.path()?, *id)?;
                        let available = |index: &Index, row: &telemetry::Row| match row {
                            telemetry::Row::Session(key, _) => index
                                .session(key)
                                .is_ok_and(|session| session.key == *key && session.requests > 0),
                            _ => true,
                        };
                        if discover_journals
                            && report.rows.iter().any(|row| !available(&index, row))
                            && index.refresh(&sources.discover()).is_err()
                        {
                            report.rows.insert(
                                1,
                                telemetry::Row::Note(
                                    "Linked journals could not be refreshed.".into(),
                                ),
                            );
                        }
                        report.rows.retain(|row| available(&index, row));
                        Ok(report)
                    })(),
                };
                LoadedView::Time(target, report)
            }
            Job::Recordings => {
                LoadedView::Recordings(index.path().and_then(telemetry::recent_recordings))
            }
            Job::Week => {
                let discovery = sources.discover();
                let week = index
                    .refresh(&discovery)
                    .and_then(|refresh| crate::review::week(&index, &discovery, &refresh));
                LoadedView::Week(week)
            }
            Job::Baselines(key, save) => {
                let saved = key.filter(|_| save).map(|key| {
                    index.refresh_session(&key)?;
                    let snapshot = crate::startup::codex_control(&index, &key, &sources.codex)?;
                    index.save_baseline_once(&snapshot)
                });
                LoadedView::Baselines(index.read_baselines(), saved)
            }
        };
        if ready.send(view).is_err() {
            break;
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ReportKind {
    Recordings,
    Week,
}

struct LinkReport {
    kind: ReportKind,
    reader: Reader,
    area: Rect,
    pending: bool,
}

impl LinkReport {
    fn new(kind: ReportKind, jobs: &Sender<Job>) -> Self {
        let mut view = Self {
            kind,
            reader: Reader::default(),
            area: Rect::default(),
            pending: false,
        };
        view.reader
            .replace(vec![Line::styled("Loading…", MUTED).into()]);
        view.refresh(jobs);
        view
    }

    fn refresh(&mut self, jobs: &Sender<Job>) {
        if !self.pending {
            let job = match self.kind {
                ReportKind::Recordings => Job::Recordings,
                ReportKind::Week => Job::Week,
            };
            self.pending = jobs.send(job).is_ok();
        }
    }

    fn update(&mut self, rows: Result<Vec<Row>>) {
        self.pending = false;
        self.reader.replace(rows.unwrap_or_else(|_| {
            vec![Line::styled("This view is unavailable. Press r to try again.", MUTED).into()]
        }));
        if self.kind == ReportKind::Recordings && self.reader.selected_link().is_none() {
            self.reader.focus_link();
        }
    }

    fn event(&mut self, event: Event, jobs: &Sender<Job>) -> Option<Link> {
        match event {
            Event::Key(key) => match key.code {
                KeyCode::Char('r' | 'к') => self.refresh(jobs),
                KeyCode::Tab | KeyCode::BackTab => {
                    if self.reader.selected_link().is_some() && self.kind == ReportKind::Week {
                        self.reader.unfocus_link();
                    } else {
                        self.reader.focus_link();
                    }
                }
                KeyCode::Enter => {
                    if let Some(link) = self.reader.visible_link() {
                        return Some(link.clone());
                    }
                    self.reader.focus_link();
                }
                KeyCode::Up | KeyCode::Down => {
                    let step = if key.code == KeyCode::Up { -1 } else { 1 };
                    if self.kind != ReportKind::Recordings && self.reader.selected_link().is_none()
                        || !self.reader.move_link(step)
                    {
                        self.reader.move_by(step);
                    }
                }
                KeyCode::PageUp => self.reader.move_by(-(self.reader.page() as isize)),
                KeyCode::PageDown => self.reader.move_by(self.reader.page() as isize),
                KeyCode::Home => {
                    self.reader.unfocus_link();
                    self.reader.top = 0;
                }
                KeyCode::End => {
                    self.reader.unfocus_link();
                    self.reader.top = self.reader.max_top();
                }
                _ => {}
            },
            Event::Mouse(mouse) => match mouse.kind {
                MouseEventKind::Down(MouseButton::Left)
                    if self.area.contains(Position::new(mouse.column, mouse.row)) =>
                {
                    return self
                        .reader
                        .link_at(usize::from(mouse.row - self.area.y))
                        .cloned();
                }
                MouseEventKind::ScrollUp => self.reader.move_by(-3),
                MouseEventKind::ScrollDown => self.reader.move_by(3),
                _ => {}
            },
            _ => {}
        }
        None
    }

    fn render(&mut self, frame: &mut Frame<'_>) {
        let title = match self.kind {
            ReportKind::Recordings => "Recent recordings",
            ReportKind::Week => "Weekly review · 7 days",
        };
        let keys = if self.kind == ReportKind::Week {
            "Tab examples · Enter open · PgUp/PgDn scroll · r refresh · Esc back"
        } else {
            "↑↓ recordings · Enter open · r refresh · Esc back"
        };
        let footer = Paragraph::new(keys).wrap(Wrap { trim: true });
        let bounds = frame.area();
        let [head, body, bottom] = Layout::vertical([
            Constraint::Length(1),
            Constraint::Min(0),
            Constraint::Length(footer.line_count(bounds.width.max(1)) as u16),
        ])
        .areas(bounds);
        frame.render_widget(
            Paragraph::new(Line::styled(
                format!(
                    "Lens › {title}{}",
                    if self.pending {
                        " · Refreshing…"
                    } else {
                        ""
                    }
                ),
                TEXT.add_modifier(Modifier::BOLD),
            )),
            head,
        );
        self.area = body;
        self.reader.render(frame, body);
        frame.render_widget(footer, bottom);
    }
}

fn recording_rows(recordings: Vec<telemetry::Recording>) -> Vec<Row> {
    if recordings.is_empty() {
        return vec![
            Line::raw("No recordings yet. Start with lens -- codex or lens -- claude.").into(),
        ];
    }
    recordings
        .into_iter()
        .map(|run| {
            let text = format!(
                "#{:<4} {} · {} · {} · {} · {} linked IDs{}",
                run.id,
                run.client.name(),
                crate::local(Some(run.started), "%m-%d %H:%M"),
                run.status,
                run.source,
                run.sessions,
                if run.approval_stream {
                    " · approvals"
                } else {
                    ""
                },
            );
            Row::Link(Line::styled(text, LABEL), Link::Recording(run.id))
        })
        .collect()
}

fn week_rows(rows: Vec<crate::review::Row>, app: &App) -> Vec<Row> {
    rows.into_iter()
        .map(|row| match row {
            crate::review::Row::Text(text) => Line::raw(text).into(),
            crate::review::Row::Example {
                session,
                target,
                numbers,
            } => {
                let name = app
                    .entries
                    .iter()
                    .find(|entry| entry.session.key == session)
                    .map_or_else(|| label(&session, 68), |entry| label(&entry.name, 68));
                Row::Link(
                    Line::styled(
                        format!("  {name} · #{} · {numbers}", target.index + 1),
                        LABEL,
                    ),
                    Link::Session(session, Some(target)),
                )
            }
        })
        .collect()
}

enum Page {
    Sessions,
    Context {
        key: String,
        selection: Option<context::Selection>,
    },
    Time(Box<time::View>),
    Baselines(Box<startup::Browser>),
    Report(Box<LinkReport>),
}

fn remember_context(pages: &mut [Page], app: &App) {
    if let Some(Page::Context { selection, .. }) = pages.last_mut()
        && let Some(view) = &app.context
    {
        *selection = view.selection();
    }
}

fn back(pages: &mut Vec<Page>, app: &mut App, jobs: &Sender<Job>) {
    pages.pop();
    match pages.last().unwrap() {
        Page::Sessions => app.ensure_selected(jobs),
        Page::Context { key, selection } => {
            if app.active.as_ref() != Some(key) || app.context.is_none() {
                app.request_details(key.clone(), jobs);
                app.target = selection.clone().map(ContextTarget::Restore);
            } else if let Some(selection) = selection {
                app.open_target(ContextTarget::Restore(selection.clone()), jobs);
            }
        }
        _ => {}
    }
}

fn open_link(link: Link, pages: &mut Vec<Page>, app: &mut App, jobs: &Sender<Job>) {
    remember_context(pages, app);
    match link {
        Link::Request(request) => {
            if let Some(key) = app.active.clone() {
                app.open_target(ContextTarget::Request(request), jobs);
                pages.push(Page::Context {
                    key,
                    selection: None,
                });
            }
        }
        Link::Session(key, request) => {
            app.request_details(key.clone(), jobs);
            app.target = request.map(ContextTarget::Example);
            pages.push(Page::Context {
                key,
                selection: None,
            });
        }
        Link::Recording(id) => open_time(time::Target::Recording(id), pages, app, jobs),
    }
}

fn open_time(target: time::Target, pages: &mut Vec<Page>, app: &App, jobs: &Sender<Job>) {
    remember_context(pages, app);
    let mut view = time::View::new(target);
    request_time(&mut view, app, jobs, true);
    pages.push(Page::Time(Box::new(view)));
}

fn request_time(view: &mut time::View, app: &App, jobs: &Sender<Job>, discover_journals: bool) {
    view.pending = jobs
        .send(Job::Time {
            target: view.target.clone(),
            stamp: app.stamp,
            discover_journals,
        })
        .is_ok();
    if !view.pending {
        view.update(Err(anyhow::anyhow!("details worker stopped")));
    }
}

fn request_evidence(view: &mut context::Browser, jobs: &Sender<Job>) {
    if let Some(query) = view.pending_evidence()
        && jobs.send(Job::Evidence(query.clone())).is_err()
    {
        view.receive_evidence(
            query,
            evidence::Report::unavailable("The journal reader stopped."),
        );
    }
}

fn show_baselines(
    browser: &mut startup::Browser,
    result: Result<(Vec<Baseline>, usize)>,
    saved: Option<Result<i64>>,
    app: &mut App,
) {
    let warning = match result {
        Ok((baselines, unreadable)) => {
            if let Some(view) = app.context.as_mut() {
                view.update_baselines(&baselines);
            }
            *browser = startup::Browser::new(baselines);
            if let Some((client, _)) = app.active.as_deref().and_then(|key| key.split_once(':')) {
                browser.open_for(
                    Client::from_id(client),
                    app.context.as_ref().map(context::Browser::baseline_link),
                    app.loading,
                );
            }
            if unreadable == 0 {
                String::new()
            } else {
                format!("{unreadable} unreadable saved baselines")
            }
        }
        Err(_) => "Saved baselines are unavailable.".into(),
    };
    browser.can_save = app
        .context
        .as_ref()
        .is_some_and(context::Browser::can_save_baseline);
    let saved = match saved {
        Some(Ok(id)) => format!("Saved baseline #{id}"),
        Some(Err(_)) => "Could not save this control. Check its cold-start evidence.".into(),
        None => String::new(),
    };
    browser.status = [saved, warning]
        .into_iter()
        .filter(|text| !text.is_empty())
        .collect::<Vec<_>>()
        .join(" · ");
}

fn event_loop(
    terminal: &mut DefaultTerminal,
    app: &mut App,
    jobs: &Sender<Job>,
    results: &Receiver<LoadedView>,
) -> Result<()> {
    let mut pages = vec![Page::Sessions];
    let mut draw = true;
    let mut last_second = None;
    loop {
        let now = Utc::now().timestamp_millis();
        if last_second != Some(now / 1_000) {
            last_second = Some(now / 1_000);
            draw = true;
            if let Some(Page::Time(view)) = pages.last_mut()
                && view.refresh_due()
            {
                request_time(view, app, jobs, false);
            }
        }
        for loaded in results.try_iter() {
            draw = true;
            match loaded {
                LoadedView::OpenFailed(error) => {
                    return Err(error.context("open the journal index"));
                }
                LoadedView::Details(loaded) => {
                    if app.receive(*loaded, jobs)
                        && let Some(Page::Baselines(browser)) = pages.last_mut()
                    {
                        browser.setup_loaded(
                            app.context.as_ref().map(context::Browser::baseline_link),
                        );
                        browser.can_save = app
                            .context
                            .as_ref()
                            .is_some_and(context::Browser::can_save_baseline);
                    }
                }
                LoadedView::Catalog(catalog) => {
                    let is_context = pages
                        .iter()
                        .any(|page| matches!(page, Page::Context { .. }));
                    app.receive_catalog(catalog, jobs, is_context);
                }
                LoadedView::Time(target, report) => {
                    if let Some(view) = pages.iter_mut().rev().find_map(|page| match page {
                        Page::Time(view) if view.target == target => Some(view),
                        _ => None,
                    }) {
                        view.update(report);
                    }
                }
                LoadedView::Evidence(query, report) => {
                    if let Some(context) = app.context.as_mut() {
                        context.receive_evidence(query, report);
                    }
                }
                LoadedView::Baselines(baselines, saved) => {
                    if let Some(Page::Baselines(browser)) = pages.last_mut() {
                        show_baselines(browser, baselines, saved, app);
                    }
                }
                LoadedView::Recordings(recordings) => {
                    if let Some(Page::Report(view)) = pages.last_mut()
                        && view.kind == ReportKind::Recordings
                    {
                        view.update(recordings.map(recording_rows));
                        view.reader.focus_link();
                    }
                }
                LoadedView::Week(rows) => {
                    if let Some(Page::Report(view)) = pages.last_mut()
                        && view.kind == ReportKind::Week
                    {
                        view.update(rows.map(|rows| week_rows(rows, app)));
                    }
                }
            }
        }
        if draw {
            let return_to =
                if pages.len() > 1 && matches!(pages[pages.len() - 2], Page::Context { .. }) {
                    "Context"
                } else {
                    "Sessions"
                };
            terminal.draw(|frame| match pages.last_mut().unwrap() {
                Page::Sessions => render(frame, app, now),
                Page::Context { .. } => render_context(frame, app),
                Page::Time(view) => view.render(frame),
                Page::Baselines(view) => view.render(frame, Some(return_to)),
                Page::Report(view) => view.render(frame),
            })?;
            draw = false;
        }
        if !event::poll(Duration::from_millis(50))? {
            continue;
        }
        let event = event::read()?;
        draw = true;
        if let Event::Key(key) = event {
            if key.kind == KeyEventKind::Release {
                continue;
            }
            if key.modifiers.contains(KeyModifiers::CONTROL)
                && matches!(key.code, KeyCode::Char('c' | 'с'))
            {
                return Ok(());
            }
            if matches!(pages.last(), Some(Page::Sessions)) && app.searching {
                app.search_key(key, jobs);
                continue;
            }
            if matches!(key.code, KeyCode::Char('q' | 'й')) {
                return Ok(());
            }
            if key.code == KeyCode::Esc && pages.len() > 1 {
                back(&mut pages, app, jobs);
                continue;
            }
            if matches!(pages.last(), Some(Page::Sessions))
                && key.code == KeyCode::Esc
                && app.query.is_empty()
            {
                return Ok(());
            }
            if matches!(pages.last(), Some(Page::Sessions))
                && app.refreshing
                && app.entries.is_empty()
            {
                continue;
            }
            if matches!(pages.last(), Some(Page::Sessions | Page::Context { .. })) {
                match key.code {
                    KeyCode::Char('r' | 'к') => {
                        if !app.refreshing {
                            app.refreshing = jobs.send(Job::Refresh).is_ok();
                        }
                        continue;
                    }
                    KeyCode::Char('t' | 'е') => {
                        if let Some(key) = app.active.clone() {
                            open_time(time::Target::Session(key), &mut pages, app, jobs);
                        } else {
                            pages.push(Page::Report(Box::new(LinkReport::new(
                                ReportKind::Recordings,
                                jobs,
                            ))));
                        }
                        continue;
                    }
                    KeyCode::Char('b' | 'и') => {
                        remember_context(&mut pages, app);
                        let mut view = startup::Browser::new(Vec::new());
                        view.status = "Loading saved baselines…".into();
                        if jobs.send(Job::Baselines(app.active.clone(), false)).is_ok() {
                            pages.push(Page::Baselines(Box::new(view)));
                        }
                        continue;
                    }
                    KeyCode::Char('l' | 'д') if matches!(pages.last(), Some(Page::Sessions)) => {
                        pages.push(Page::Report(Box::new(LinkReport::new(
                            ReportKind::Recordings,
                            jobs,
                        ))));
                        continue;
                    }
                    KeyCode::Char('w' | 'ц') if matches!(pages.last(), Some(Page::Sessions)) => {
                        pages.push(Page::Report(Box::new(LinkReport::new(
                            ReportKind::Week,
                            jobs,
                        ))));
                        continue;
                    }
                    _ => {}
                }
            }
        }
        match pages.last_mut().unwrap() {
            Page::Sessions => match event {
                Event::Key(key)
                    if app.active.is_some()
                        && matches!(key.code, KeyCode::Enter | KeyCode::Char('s' | 'ы')) =>
                {
                    let target = if key.code == KeyCode::Enter && app.focus == Focus::Details {
                        app.reader.visible_link().cloned()
                    } else {
                        None
                    };
                    if let Some(link) = target {
                        open_link(link, &mut pages, app, jobs);
                    } else {
                        if key.code != KeyCode::Enter {
                            app.open_target(ContextTarget::Request(0), jobs);
                        }
                        pages.push(Page::Context {
                            key: app.active.clone().unwrap(),
                            selection: None,
                        });
                    }
                }
                Event::Key(key) => app.key(key, jobs),
                Event::Mouse(mouse) => {
                    if let Some(link) = app.mouse(mouse, jobs) {
                        open_link(link, &mut pages, app, jobs);
                    }
                }
                _ => {}
            },
            Page::Context { .. } => {
                if let Some(view) = app.context.as_mut() {
                    view.event(event);
                    request_evidence(view, jobs);
                } else if matches!(event, Event::Key(key) if matches!(key.code, KeyCode::Char('s' | 'ы')))
                {
                    app.target = Some(ContextTarget::Request(0));
                }
            }
            Page::Time(view) => match view.event(event) {
                time::Action::Stay => {}
                time::Action::Back => back(&mut pages, app, jobs),
                time::Action::Quit => return Ok(()),
                time::Action::Refresh => request_time(view, app, jobs, true),
                time::Action::Recordings => {
                    if matches!(pages.get(pages.len().saturating_sub(2)), Some(Page::Report(view)) if view.kind == ReportKind::Recordings)
                    {
                        back(&mut pages, app, jobs);
                    } else {
                        pages.push(Page::Report(Box::new(LinkReport::new(
                            ReportKind::Recordings,
                            jobs,
                        ))));
                    }
                }
                time::Action::Open(link) => open_link(link, &mut pages, app, jobs),
            },
            Page::Baselines(view) => {
                if matches!(event, Event::Key(key) if matches!(key.code, KeyCode::Char('b' | 'и')))
                {
                    back(&mut pages, app, jobs);
                } else if matches!(event, Event::Key(key) if matches!(key.code, KeyCode::Char('v' | 'м')))
                    && view.can_save
                {
                    if jobs.send(Job::Baselines(app.active.clone(), true)).is_ok() {
                        view.can_save = false;
                        view.status = "Saving control…".into();
                    }
                } else if view.event(event) {
                    return Ok(());
                }
            }
            Page::Report(view) => {
                if let Some(link) = view.event(event, jobs) {
                    open_link(link, &mut pages, app, jobs);
                }
            }
        }
    }
}

fn render_context(frame: &mut Frame<'_>, app: &mut App) {
    let entry = app
        .active
        .as_ref()
        .and_then(|key| app.entries.iter().find(|entry| entry.session.key == *key));
    if app.target.is_none()
        && let Some(context) = app.context.as_mut()
    {
        context.render(frame, entry);
        return;
    }
    let (status, help) = if app.loading {
        ("Loading context history…", "Esc back")
    } else if app.stale_example {
        (
            "This weekly example changed in the journal.",
            "Esc back · r refresh in Weekly review",
        )
    } else {
        (
            "This session or request is unavailable.",
            "r refresh · Esc back",
        )
    };
    frame.render_widget(
        Paragraph::new(format!("Lens › Context\n{status}\n\n{help}")).wrap(Wrap { trim: true }),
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

    if app.refreshing && app.entries.is_empty() {
        app.list_area = Rect::default();
        app.detail_area = Rect::default();
        frame.render_widget(
            Paragraph::new("Lens · Reading local journals…\n\nq quit")
                .style(TEXT)
                .wrap(Wrap { trim: true }),
            area,
        );
        return;
    }

    let controls = if app.searching {
        "Type a session name or project · Enter keep · Esc clear".to_owned()
    } else if app.focus == Focus::Details && app.reader.selected_link().is_some() {
        "↑↓ results · Enter open result · PgUp/PgDn scroll · Tab sessions".to_owned()
    } else {
        format!(
            "↑↓ select · Enter inspect · / find · p {} · r refresh · Tab details",
            if app.peak { "recent" } else { "peak" },
        )
    };
    let extra = "s startup · t time · l recordings · b baselines · w week · q quit";
    let display = [controls.as_str(), extra, &app.notice]
        .into_iter()
        .filter(|line| !line.is_empty())
        .map(|line| Line::styled(line.to_owned(), TEXT))
        .collect::<Vec<_>>();
    let footer = Paragraph::new(display).wrap(Wrap { trim: true });
    let footer_height = footer
        .line_count(area.width)
        .min(usize::from(area.height.saturating_sub(4))) as u16;
    let [heading, body, bottom] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Min(1),
        Constraint::Length(footer_height),
    ])
    .areas(area);

    let count = if app.query.trim().is_empty() {
        format!("{} sessions", app.visible.len())
    } else {
        format!("{} of {} sessions", app.visible.len(), app.entries.len())
    };
    let status = if app.refreshing {
        " · Refreshing…"
    } else {
        ""
    };
    let title = if app.searching || !app.query.is_empty() {
        format!(
            "Lens · {count} · Find {}{}{}",
            app.query,
            if app.searching { "▌" } else { "" },
            status
        )
    } else {
        format!("Lens · {count}{status}")
    };
    frame.render_widget(
        Paragraph::new(Line::styled(
            list::fit(&title, usize::from(area.width)),
            TEXT.add_modifier(Modifier::BOLD),
        )),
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
    let block = pane("Sessions".into(), Focus::Sessions, app.focus);
    let list_area = block.inner(left);
    frame.render_widget(block, left);
    let entries = app
        .visible
        .iter()
        .map(|&index| &app.entries[index])
        .collect::<Vec<_>>();
    app.list_area = list::draw(
        frame,
        list_area,
        &entries,
        app.cursor,
        &mut app.list_offset,
        now,
        app.peak,
    );
    draw_details(frame, app, right);
    frame.render_widget(footer, bottom);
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
    app.detail_area = inner;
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
        let catalog = Catalog::new(
            Overview {
                sessions: vec![
                    session("codex:00123456", "first"),
                    session("codex:00987654", "second"),
                ],
                empty: 0,
                bad_records: 0,
            },
            0,
            vec!["codex:00123456".into(), "codex:00987654".into()],
            HashMap::from([("codex:00987654".into(), "Selected session name".into())]),
        );
        let mut app = App::new(catalog, "/fixtures".into(), None);
        let (jobs, work) = mpsc::channel();
        app.select(0, &jobs);
        app.key(KeyEvent::new(KeyCode::Down, KeyModifiers::NONE), &jobs);
        assert!(matches!(work.try_recv().unwrap(), Job::Details(key) if key == "codex:00123456"));
        assert!(matches!(work.try_recv().unwrap(), Job::Details(key) if key == "codex:00987654"));
        assert!(!app.receive(
            Loaded {
                key: "codex:00123456".into(),
                session: None,
                rows: vec![Line::raw("stale timeline").into()],
                context: None,
            },
            &jobs
        ));
        assert!(
            app.receive(
                Loaded {
                    key: "codex:00987654".into(),
                    session: None,
                    rows: reader::usage(&app.selected().unwrap().session)
                        .into_iter()
                        .chain([Line::raw("selected timeline").into()])
                        .collect(),
                    context: None,
                },
                &jobs
            )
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

    #[test]
    fn a_linked_session_renders_even_when_the_search_has_no_matches() {
        let catalog = Catalog {
            entries: vec![Entry {
                session: session("codex:unrelated", "other"),
                id: "other".into(),
                name: "Unrelated work".into(),
            }],
            notice: String::new(),
        };
        let mut app = App::new(catalog, "/fixtures".into(), None);
        app.query = "no matches".into();
        app.filter(None);
        let linked = session("codex:linked-123456", "linked-model");
        let expected_id = linked.short_id().to_owned();
        app.active = Some(linked.key.clone());
        app.context = Some(context::Browser::new(
            linked,
            vec![Request {
                sample: "linked".into(),
                offset: 1,
                at: Some(1_770_000_001_000),
                model: Some("linked-model".into()),
                usage: crate::journal::Usage {
                    input: 4500,
                    cached: Some(4000),
                    output: 100,
                },
            }],
            Vec::new(),
            None,
            None,
            crate::startup::BaselineLink::UnknownSetup,
        ));
        let mut terminal =
            ratatui::Terminal::new(ratatui::backend::TestBackend::new(105, 24)).unwrap();
        terminal
            .draw(|frame| render_context(frame, &mut app))
            .unwrap();
        let view: String = terminal
            .backend()
            .buffer()
            .content
            .iter()
            .map(|cell| cell.symbol())
            .collect();
        assert!(view.contains(&expected_id));
        assert!(view.contains("Snapshot #1"));
        assert!(!view.contains("Unrelated work"));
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
                changed_at_ns: 0,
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
