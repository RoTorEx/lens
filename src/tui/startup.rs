use std::cmp::Reverse;
use std::io;

use anyhow::Result;
use crossterm::event::{
    self, EnableMouseCapture, Event, KeyCode, KeyEventKind, KeyModifiers, MouseEventKind,
};
use crossterm::execute;
use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Position, Rect};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Paragraph, Wrap};

use super::list::fit;
use super::reader::{Reader, Row};
use super::{
    Focus, LABEL, MIN_HEIGHT, MIN_WIDTH, MUTED, Mouse, SELECTED, TEXT, pane, session_width,
};
use crate::journal::Client;
use crate::startup::{Baseline, BaselineLink, SessionSample, Snapshot, comparison_values};
use crate::{grouped, local, number, signed};

pub(super) fn input_label(sample: Option<&SessionSample>) -> &'static str {
    if sample.is_some_and(|sample| sample.cold_start) {
        "Cold-start input "
    } else {
        "First recorded input "
    }
}

fn field(name: &str, value: String) -> Row {
    Line::from(vec![Span::styled(name.to_owned(), LABEL), Span::raw(value)]).into()
}

pub(super) fn category_rows(sample: Option<&SessionSample>, link: &BaselineLink) -> Vec<Row> {
    let (intro, baseline) = match link {
        BaselineLink::Matched(baseline) => (
            format!(
                "Baseline #{} · matched recorded setup · hi input {} [b]",
                baseline.id,
                grouped(baseline.snapshot.reported),
            ),
            Some(&baseline.snapshot),
        ),
        BaselineLink::Missing => ("No matching verified baseline [b]".into(), None),
        BaselineLink::UnknownSetup => (
            "Baseline match unavailable · setup unverified [b]".into(),
            None,
        ),
        BaselineLink::UnknownStart => {
            ("Cold start unverified · no baseline match [b]".into(), None)
        }
    };
    let mut rows = vec![Line::styled(intro, LABEL).into()];
    if let Some(baseline) = baseline {
        rows.extend(breakdown(
            baseline,
            "Baseline categories at startup",
            baseline.method.name(),
        ));
    } else if let Some(sample) = sample {
        let (heading, estimate) = if sample.cold_start {
            ("Present at startup", sample.snapshot.method.name())
        } else {
            (
                "Earlier journal categories",
                "Earlier blocks · o200k estimate",
            )
        };
        rows.extend(breakdown(&sample.snapshot, heading, estimate));
    } else {
        rows.push(Line::styled("Category data unavailable for this journal.", MUTED).into());
    }
    rows
}

fn breakdown(snapshot: &Snapshot, heading: &'static str, estimate: &str) -> Vec<Row> {
    let mut rows = vec![
        field(estimate, format!("  {}", snapshot.estimate_summary())),
        field(
            "Reported input minus estimate ",
            signed(snapshot.remainder()),
        ),
    ];
    let mut categories: Vec<_> = snapshot.categories.iter().collect();
    categories.sort_by_key(|row| (row.deferred, Reverse(row.tokens)));
    rows.push(Line::default().into());
    rows.push(Row::Section(heading));
    let mut deferred_section = false;
    for category in &categories {
        if category.deferred && !deferred_section {
            rows.push(Line::default().into());
            rows.push(Row::Section("Available on demand"));
            deferred_section = true;
        }
        rows.push(field(
            &format!("{:<25}", category.name),
            format!("~{}", grouped(category.tokens)),
        ));
    }
    if categories
        .iter()
        .all(|category| category.sources.is_empty())
    {
        return rows;
    }
    rows.push(Line::default().into());
    rows.push(Row::Section("Sources"));
    for category in categories
        .into_iter()
        .filter(|category| !category.sources.is_empty())
    {
        let phase = if category.deferred {
            " · on demand"
        } else {
            ""
        };
        rows.push(Line::styled(format!("{}{phase}", category.name), LABEL).into());
        for source in &category.sources {
            let reason = source
                .reason
                .as_deref()
                .map_or_else(String::new, |r| format!("  ·  {r}"));
            rows.push(
                Line::raw(format!(
                    "  {:>8}  {}{reason}",
                    number(source.tokens),
                    source.name
                ))
                .into(),
            );
        }
    }
    rows
}

fn snapshot_rows(snapshot: &Snapshot) -> Vec<Row> {
    let mut rows = vec![
        Row::Section("Startup"),
        field("Measurement ", snapshot.status().into()),
        field(
            "Client   ",
            format!("{} · {}", snapshot.client.name(), snapshot.model),
        ),
        field(
            "Harness  ",
            snapshot
                .harness_version
                .as_deref()
                .unwrap_or("Unknown")
                .into(),
        ),
        field(
            "Measured ",
            local(snapshot.measured_at, "%Y-%m-%d %H:%M:%S"),
        ),
        field(
            "Profile  ",
            format!("{} · {}", snapshot.workspace, snapshot.launch),
        ),
    ];
    if let Some(kernel) = &snapshot.kernel_version {
        rows.push(field("Kernel   ", kernel.clone()));
    }
    if let Some(client) = &snapshot.client_version {
        rows.push(field("Build    ", client.clone()));
    }
    if let Some(effort) = &snapshot.effort {
        rows.push(field("Effort   ", effort.clone()));
    }
    rows.push(Line::default().into());
    rows.push(field("First input (reported) ", grouped(snapshot.reported)));
    if let Some(capacity) = snapshot.capacity {
        rows.push(field("Context window         ", grouped(capacity)));
    }
    let heading = if snapshot.control {
        "Present at startup"
    } else {
        "Recorded categories"
    };
    rows.extend(breakdown(snapshot, heading, snapshot.method.name()));
    rows
}

fn compare_rows(before: &Baseline, after: &Baseline) -> Vec<Row> {
    let mut rows = vec![
        Row::Section("Compare"),
        field("Baseline ", format!("#{} → #{}", before.id, after.id)),
    ];
    let before = &before.snapshot;
    let after = &after.snapshot;
    match before.compare(after) {
        Ok(deltas) => {
            rows.push(delta_row(
                "First input (reported)",
                Some(before.reported),
                Some(after.reported),
            ));
            rows.push(delta_row(
                "Unattributed difference",
                Some(before.remainder()),
                Some(after.remainder()),
            ));
            rows.push(Line::default().into());
            for delta in deltas {
                rows.push(delta_row(delta.name, delta.before, delta.after));
            }
        }
        Err(error) => rows.push(Line::styled(error.to_string(), MUTED).into()),
    }
    rows.push(Line::default().into());
    rows
}

fn delta_row(name: &str, before: Option<i64>, after: Option<i64>) -> Row {
    field(&format!("{name:<25}"), comparison_values(before, after))
}

pub struct Browser {
    baselines: Vec<Baseline>,
    visible: Vec<usize>,
    scope: Option<SessionScope>,
    selection: usize,
    reference: Option<usize>,
    focus: Focus,
    offset: usize,
    list_area: Rect,
    detail_area: Rect,
    reader: Reader,
    pub status: String,
    pub can_save: bool,
}

struct SessionScope {
    client: Client,
    notice: String,
    all_clients: bool,
    checking: bool,
}

fn match_notice(link: Option<&BaselineLink>) -> (String, Option<i64>) {
    match link {
        Some(BaselineLink::Matched(baseline)) => (
            format!("Matched baseline #{}", baseline.id),
            Some(baseline.id),
        ),
        Some(BaselineLink::Missing) => ("No matching verified baseline".into(), None),
        Some(BaselineLink::UnknownStart) => ("Session cold start unverified".into(), None),
        _ => ("Session setup unverified".into(), None),
    }
}

impl Browser {
    pub fn new(baselines: Vec<Baseline>) -> Self {
        let mut browser = Self {
            baselines,
            visible: Vec::new(),
            scope: None,
            selection: 0,
            reference: None,
            focus: Focus::Sessions,
            offset: 0,
            list_area: Rect::default(),
            detail_area: Rect::default(),
            reader: Reader::default(),
            status: String::new(),
            can_save: false,
        };
        browser.filter(None);
        browser
    }

    pub(super) fn open_for(&mut self, client: Client, link: Option<&BaselineLink>, checking: bool) {
        let (notice, id) = if checking {
            ("Checking session setup…".into(), None)
        } else {
            match_notice(link)
        };
        self.scope = Some(SessionScope {
            client,
            notice,
            all_clients: false,
            checking,
        });
        self.focus = Focus::Sessions;
        self.filter(id);
    }

    pub(super) fn setup_loaded(&mut self, link: Option<&BaselineLink>) {
        let Some(scope) = self.scope.as_mut().filter(|scope| scope.checking) else {
            return;
        };
        let (notice, id) = match_notice(link);
        scope.notice = notice;
        scope.checking = false;
        // Preserve an active inspection if the user moved while the session loaded.
        if !scope.all_clients
            && self.reference.is_none()
            && self.focus == Focus::Sessions
            && self.selection == 0
            && self.reader.top == 0
            && let Some(index) = id.and_then(|id| self.position(id))
        {
            self.select(index);
        }
    }

    fn filtered_client(&self) -> Option<Client> {
        self.scope
            .as_ref()
            .filter(|scope| !scope.all_clients)
            .map(|scope| scope.client)
    }

    fn filter(&mut self, id: Option<i64>) {
        let client = self.filtered_client();
        self.visible = self
            .baselines
            .iter()
            .enumerate()
            .filter(|(_, baseline)| client.is_none_or(|client| baseline.snapshot.client == client))
            .map(|(index, _)| index)
            .collect();
        self.selection = id.and_then(|id| self.position(id)).unwrap_or(0);
        self.reference = None;
        self.offset = 0;
        self.update_details();
    }

    fn selected_index(&self) -> Option<usize> {
        self.visible.get(self.selection).copied()
    }

    fn position(&self, id: i64) -> Option<usize> {
        self.visible
            .iter()
            .position(|&index| self.baselines[index].id == id)
    }

    fn update_details(&mut self) {
        let rows = self.selected_index().map_or_else(
            || {
                let empty = self.filtered_client().map_or_else(
                    || "No baselines saved".into(),
                    |client| format!("No {} baselines saved", client.name()),
                );
                vec![
                    Line::raw(empty).into(),
                    Line::styled("lens startup capture --help", MUTED).into(),
                ]
            },
            |selected| {
                let baseline = &self.baselines[selected];
                let mut rows = self
                    .reference
                    .filter(|index| *index != selected)
                    .map_or_else(Vec::new, |index| {
                        compare_rows(&self.baselines[index], baseline)
                    });
                rows.extend(snapshot_rows(&baseline.snapshot));
                rows
            },
        );
        self.reader.top = 0;
        self.reader.replace(rows);
    }

    fn select(&mut self, index: usize) {
        let selection = index.min(self.visible.len().saturating_sub(1));
        if selection != self.selection {
            self.selection = selection;
            self.update_details();
        }
    }

    pub fn event(&mut self, event: Event) -> bool {
        match event {
            Event::Key(key) if key.kind != KeyEventKind::Release => match key.code {
                KeyCode::Esc | KeyCode::Char('q' | 'й') => return true,
                KeyCode::Char('c' | 'с') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                    return true;
                }
                KeyCode::Char('c' | 'с') => {
                    if let Some(selected) = self.selected_index() {
                        self.reference = (self.reference != Some(selected)).then_some(selected);
                        self.update_details();
                    }
                }
                KeyCode::Char('a' | 'ф') => {
                    let id = self.selected_index().map(|index| self.baselines[index].id);
                    if let Some(scope) = &mut self.scope {
                        scope.all_clients = !scope.all_clients;
                        self.filter(id);
                    }
                }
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
                KeyCode::Up if self.focus == Focus::Details => self.reader.move_by(-1),
                KeyCode::Down if self.focus == Focus::Details => self.reader.move_by(1),
                KeyCode::Home if self.focus == Focus::Details => self.reader.top = 0,
                KeyCode::End if self.focus == Focus::Details => {
                    self.reader.top = self.reader.max_top()
                }
                KeyCode::Up => self.select(self.selection.saturating_sub(1)),
                KeyCode::Down => self.select(self.selection.saturating_add(1)),
                KeyCode::Home => self.select(0),
                KeyCode::End => self.select(self.visible.len().saturating_sub(1)),
                _ => {}
            },
            Event::Mouse(mouse) => {
                let pointer = Position::new(mouse.column, mouse.row);
                if mouse.kind == MouseEventKind::Down(crossterm::event::MouseButton::Left)
                    && self.list_area.contains(pointer)
                {
                    let index = self.offset + usize::from(mouse.row - self.list_area.y);
                    if index < self.visible.len() {
                        self.focus = Focus::Sessions;
                        self.select(index);
                    }
                    return false;
                }
                let distance = match mouse.kind {
                    MouseEventKind::ScrollUp => -3,
                    MouseEventKind::ScrollDown => 3,
                    _ => return false,
                };
                if self.detail_area.contains(pointer) {
                    self.reader.move_by(distance);
                } else if self.list_area.contains(pointer) {
                    self.select(self.selection.saturating_add_signed(distance));
                }
            }
            _ => {}
        }
        false
    }

    pub fn render(&mut self, frame: &mut Frame<'_>, return_to: Option<&str>) {
        let area = frame.area();
        if area.width < MIN_WIDTH || area.height < MIN_HEIGHT {
            self.detail_area = Rect::default();
            self.list_area = Rect::default();
            frame.render_widget(
                Paragraph::new("Enlarge terminal · q quit").wrap(Wrap { trim: true }),
                area,
            );
            return;
        }
        let actions = if self.can_save {
            "v save control · "
        } else {
            ""
        };
        let scope = if self.scope.is_some() {
            "a clients · "
        } else {
            ""
        };
        let back = return_to.map_or_else(String::new, |name| format!("Esc {name} · "));
        let keys = Paragraph::new(format!(
            "↑↓ move · Tab focus · c reference · {actions}{scope}{back}q quit"
        ))
        .style(TEXT)
        .wrap(Wrap { trim: true });
        let footer_rows = keys.line_count(area.width) as u16;
        let notice_rows = u16::from(self.scope.is_some()) + u16::from(!self.status.is_empty());
        let [notice, body, footer] = Layout::vertical([
            Constraint::Length(notice_rows),
            Constraint::Min(1),
            Constraint::Length(footer_rows),
        ])
        .areas(area);
        let mut notices = Vec::new();
        if let Some(scope) = &self.scope {
            notices.push(Line::styled(scope.notice.as_str(), MUTED));
        }
        if !self.status.is_empty() {
            notices.push(Line::styled(self.status.as_str(), LABEL));
        }
        frame.render_widget(Paragraph::new(notices), notice);
        let [left, right] = if area.width >= 74 {
            Layout::horizontal([
                Constraint::Length(session_width(area.width)),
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
        self.detail_area = right;
        let title = match (self.filtered_client(), self.scope.is_some()) {
            (Some(client), _) => format!("{} baselines", client.name()),
            (None, true) => "Baselines · all clients".into(),
            _ => "Baselines".into(),
        };
        let block = pane(title, Focus::Sessions, self.focus);
        let inner = block.inner(left);
        self.list_area = inner;
        frame.render_widget(block, left);
        let height = usize::from(inner.height).max(1);
        self.offset = self
            .offset
            .min(self.selection)
            .max((self.selection + 1).saturating_sub(height));
        let rows: Vec<_> = self
            .visible
            .iter()
            .enumerate()
            .skip(self.offset)
            .take(height)
            .map(|(index, &slot)| {
                let baseline = &self.baselines[slot];
                let snapshot = &baseline.snapshot;
                let reference = if self.reference == Some(slot) {
                    "*"
                } else {
                    " "
                };
                let harness = snapshot.harness_version.as_deref().unwrap_or("?");
                let line = format!(
                    "{reference}#{}  {}  {}  {harness}",
                    baseline.id,
                    snapshot.client.id(),
                    snapshot.model
                );
                let style = if index == self.selection {
                    SELECTED
                } else {
                    TEXT
                };
                Line::styled(fit(&line, usize::from(inner.width)), style)
            })
            .collect();
        frame.render_widget(Paragraph::new(rows), inner);
        let title = self.selected_index().map_or_else(
            || "Startup".into(),
            |index| format!("Startup · #{}", self.baselines[index].id),
        );
        let block = pane(title, Focus::Details, self.focus);
        let inner = block.inner(right);
        frame.render_widget(block, right);
        self.reader.render(frame, inner);
        frame.render_widget(keys, footer);
    }
}

pub fn run(baselines: Vec<Baseline>, unreadable: usize) -> Result<()> {
    let mut terminal = match ratatui::try_init() {
        Ok(terminal) => terminal,
        Err(error) => {
            let _ = ratatui::try_restore();
            return Err(error.into());
        }
    };
    let mut browser = Browser::new(baselines);
    if unreadable > 0 {
        browser.status = format!("{unreadable} unreadable saved baselines");
    }
    let mouse = Mouse;
    let result = (|| -> Result<()> {
        execute!(io::stdout(), EnableMouseCapture)?;
        loop {
            terminal.draw(|frame| browser.render(frame, None))?;
            if browser.event(event::read()?) {
                return Ok(());
            }
        }
    })();
    drop(mouse);
    let restored = ratatui::try_restore();
    result?;
    Ok(restored?)
}
