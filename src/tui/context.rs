use std::collections::HashSet;
use std::ops::Range;

use crossterm::event::{Event, KeyCode, KeyEventKind, MouseEventKind};
use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Position, Rect};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Paragraph, Wrap};

use super::list::{Entry, fit};
use super::reader::{Reader, Row, compact, field, fields};
use super::{Focus, LABEL, MIN_HEIGHT, MIN_WIDTH, MUTED, READER, SELECTED, TEXT, pane, startup};
use crate::detail::{self, Attribution, Prompt, ResultState};
use crate::evidence;
use crate::index::{Request, Session};
use crate::startup::{BaselineLink, SessionSample};
use crate::{grouped, label, local, number, signed};

const WIDE: u16 = 86;
const EMPTY: &str = "No requests recorded for this prompt.";
const EVIDENCE_SECTION: &str = "▾ Request evidence [e]";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Item {
    Turn(usize),
    Request(usize),
    Compaction(usize),
}

#[derive(Clone)]
enum SelectedItem {
    Request(Request),
    Compaction(i64),
    Turn(usize, Option<String>),
}

#[derive(Clone)]
pub(super) struct Selection {
    item: SelectedItem,
    stamp: crate::journal::FileStamp,
    focus: Focus,
    evidence_open: bool,
    actions_open: bool,
    startup_open: bool,
}

struct Turn {
    prompt: Option<String>,
    requests: Range<usize>,
    markers: Range<usize>,
}

struct History {
    requests: Vec<Request>,
    markers: Vec<i64>,
    tools: Option<Attribution>,
    startup: Option<SessionSample>,
    baseline: BaselineLink,
    turns: Vec<Turn>,
    peak: Option<usize>,
    rise: Option<(usize, i64)>,
}

impl History {
    fn new(
        session: &Session,
        requests: Vec<Request>,
        markers: Vec<i64>,
        mut tools: Option<Attribution>,
        startup: Option<SessionSample>,
        baseline: BaselineLink,
    ) -> Self {
        let prompts = tools.as_mut().map(|data| std::mem::take(&mut data.prompts));
        let turns = turns(&requests, &markers, prompts.unwrap_or_default());
        let peak = requests
            .iter()
            .enumerate()
            .max_by_key(|(_, request)| request.usage.input)
            .map(|(index, _)| index);
        let mut candidates: Vec<_> = requests
            .windows(2)
            .enumerate()
            .filter_map(|(index, pair)| {
                detail::comparable_rise(&pair[0], &pair[1], &markers)
                    .map(|delta| (index + 1, delta))
            })
            .collect();
        candidates.sort_unstable_by_key(|&(index, delta)| (std::cmp::Reverse(delta), index));
        let rise = candidates.into_iter().find(|&(index, _)| {
            evidence::Query::new(session, &requests, &markers, index)
                .and_then(|query| query.comparison_boundary())
                .is_none()
        });
        Self {
            requests,
            markers,
            tools,
            startup,
            baseline,
            turns,
            peak,
            rise,
        }
    }

    fn turn_of(&self, index: usize) -> usize {
        self.turns
            .partition_point(|turn| turn.requests.end <= index)
    }

    fn requests_around(&self, marker: usize) -> (Option<usize>, Option<usize>) {
        let split = self
            .requests
            .partition_point(|request| request.offset < self.markers[marker]);
        // A request across a second compact cannot measure the input next to this one.
        let before = split.checked_sub(1).filter(|&index| {
            marker == 0 || self.requests[index].offset >= self.markers[marker - 1]
        });
        let after = self.requests.get(split).and_then(|request| {
            self.markers
                .get(marker + 1)
                .is_none_or(|next| request.offset < *next)
                .then_some(split)
        });
        (before, after)
    }

    fn item_label(&self, item: Item, expanded: bool) -> (String, String) {
        match item {
            Item::Turn(index) => {
                let turn = &self.turns[index];
                let title = turn.prompt.as_deref().unwrap_or("Recorded requests");
                let arrow = if expanded { "▾" } else { "▸" };
                let counts = &self.requests[turn.requests.clone()];
                let values = match (counts.first(), counts.last()) {
                    (Some(first), Some(last)) if counts.len() > 1 => {
                        format!("{}→{}", short(first.usage.input), short(last.usage.input))
                    }
                    (Some(first), _) => short(first.usage.input),
                    _ => "—".into(),
                };
                (format!("{arrow} {title}"), values)
            }
            Item::Request(index) => {
                let request = &self.requests[index];
                let at = local(request.at, "%H:%M:%S");
                (
                    format!("  #{}  {at}", index + 1),
                    short(request.usage.input),
                )
            }
            Item::Compaction(index) => {
                let (before, after) = self.requests_around(index);
                let count = |slot: Option<usize>| {
                    slot.map(|index| short(self.requests[index].usage.input))
                        .unwrap_or_else(|| "—".into())
                };
                (
                    "  │ Compaction".into(),
                    format!("{}→{}", count(before), count(after)),
                )
            }
        }
    }

    fn turn_rows(&self, index: usize) -> Vec<Row> {
        let turn = &self.turns[index];
        let requests = &self.requests[turn.requests.clone()];
        let mut rows = vec![Row::Section("User prompt")];
        if let Some(prompt) = &turn.prompt {
            rows.push(Line::raw(prompt.clone()).into());
        }
        if let (Some(first), Some(last)) = (requests.first(), requests.last()) {
            rows.extend([
                Line::default().into(),
                Row::Section("Recorded input"),
                field(
                    "Requests    ",
                    format!("#{}–#{}", turn.requests.start + 1, turn.requests.end),
                ),
                field("First input ", grouped(first.usage.input)),
                field("Last input  ", grouped(last.usage.input)),
                field(
                    "Peak input  ",
                    number(requests.iter().map(|r| r.usage.input).max()),
                ),
                field("Compactions ", turn.markers.len().to_string()),
            ]);
        } else {
            rows.push(Line::styled(EMPTY, MUTED).into());
        }
        rows
    }

    fn compact_rows(&self, marker: usize) -> Vec<Row> {
        let (before, after) = self.requests_around(marker);
        let measure = |index: Option<usize>| {
            index.map_or_else(
                || "—".into(),
                |i| {
                    format!(
                        "{}  (#{} · {})",
                        grouped(self.requests[i].usage.input),
                        i + 1,
                        local(self.requests[i].at, "%H:%M:%S")
                    )
                },
            )
        };
        let delta = before.zip(after).map(|(before, after)| {
            self.requests[after].usage.input - self.requests[before].usage.input
        });
        let mut rows = vec![
            Row::Section("Compaction"),
            field("Last input before ", measure(before)),
            field("First input after ", measure(after)),
            field(
                "Observed change   ",
                delta.map_or_else(|| "—".into(), signed),
            ),
            Line::default().into(),
            Line::styled("Counts come from adjacent requests.", MUTED).into(),
            Line::styled("Retained categories are unavailable.", MUTED).into(),
        ];
        if before.zip(after).is_some_and(|(before, after)| {
            self.requests[before].model != self.requests[after].model
        }) {
            rows.push(Line::styled("Model also changed across this boundary.", LABEL).into());
        }
        rows
    }

    fn request_rows(
        &self,
        index: usize,
        actions_open: bool,
        startup_open: bool,
        evidence_open: bool,
        evidence: Option<&evidence::Report>,
    ) -> Vec<Row> {
        let request = &self.requests[index];
        let previous = index.checked_sub(1).map(|index| &self.requests[index]);
        let outputs = self
            .tools
            .as_ref()
            .map(|tools| tools.by_request[index].as_slice());
        let change = detail::request_change(previous, request, outputs, &self.markers);
        let input_label = if index == 0 {
            startup::input_label(self.startup.as_ref())
        } else {
            "Input "
        };
        let mut rows = vec![fields([
            (input_label, grouped(request.usage.input)),
            ("Δ Input ", change.delta.map_or_else(|| "—".into(), signed)),
        ])];
        if change.compacted {
            rows.push(Line::styled("Compaction between these requests.", LABEL).into());
        }
        if change.model_changed {
            rows.push(Line::styled("Model changed between these requests.", LABEL).into());
        }
        if evidence.is_none_or(|report| report.show_linked_balance) {
            if let Some(attachments) = outputs.and_then(detail::linked_attachments) {
                rows.push(field(
                    "Linked attachments ",
                    format!("{attachments} · token counts unavailable"),
                ));
            }
            if let Some(unattributed) = change.unattributed {
                rows.push(fields([
                    (
                        "Linked tool text ",
                        change
                            .tool_tokens
                            .map_or_else(|| "—".into(), |n| format!("~{}", grouped(n))),
                    ),
                    ("After linked text ", format!("~{}", grouped(unattributed))),
                ]));
                if unattributed < 0 {
                    rows.push(
                        Line::styled(
                            "Visible tool text estimate exceeds the input change.",
                            MUTED,
                        )
                        .into(),
                    );
                }
            }
        }
        if index == 0 {
            rows.push(field(
                "First model ",
                label(request.model.as_deref().unwrap_or("—"), 100),
            ));
            rows.push(Row::Section(if startup_open {
                "▾ Input breakdown [f]"
            } else {
                "▸ Input breakdown [f]"
            }));
            if startup_open {
                rows.extend(startup::category_rows(
                    self.startup.as_ref(),
                    &self.baseline,
                ));
            }
        } else {
            rows.push(Row::Section(if evidence_open {
                EVIDENCE_SECTION
            } else {
                "▸ Request evidence [e]"
            }));
            if evidence_open {
                if let Some(report) = evidence {
                    rows.extend(report.rows.iter().map(|row| {
                        match row {
                            evidence::Row::Fact(name, value) => Line::from(vec![
                                Span::styled(format!("{name}  "), LABEL),
                                Span::raw(value.clone()),
                            ])
                            .into(),
                            evidence::Row::Note(note) => Line::styled(*note, MUTED).into(),
                        }
                    }));
                } else {
                    rows.push(Line::styled("Reading request evidence…", MUTED).into());
                }
            }
        }
        rows.extend(self.actions(index, actions_open));
        rows.extend([
            Line::default().into(),
            Row::Section("Metadata"),
            fields([
                ("Cached ", number(request.usage.cached)),
                ("Output ", grouped(request.usage.output)),
            ]),
        ]);
        if index > 0 {
            rows.push(field(
                "Model    ",
                label(request.model.as_deref().unwrap_or("—"), 100),
            ));
        }
        rows.push(field("Recorded ", local(request.at, "%Y-%m-%d %H:%M:%S")));
        rows
    }

    fn actions(&self, index: usize, open: bool) -> Vec<Row> {
        let mut rows = vec![Row::Section(if open {
            "▾ Actions [a]"
        } else {
            "▸ Actions [a]"
        })];
        let Some(tools) = &self.tools else {
            if open {
                rows.push(Line::styled("Journal actions are unavailable.", MUTED).into());
            }
            return rows;
        };
        let results = &tools.by_request[index];
        let calls = &tools.calls_by_request[index];
        if !results.is_empty() {
            rows.push(Line::styled("Linked results · estimated text tokens", LABEL).into());
            let limit = if open { results.len() } else { 1 };
            for result in results.iter().take(limit) {
                let size = result
                    .estimate
                    .map_or_else(|| "—".into(), |count| format!("~{}", grouped(count)));
                rows.push(Row::ToolResult {
                    prefix: format!("{}  {size}  ", result.route(index + 1)),
                    description: result.description(),
                });
            }
        }
        if open && !calls.is_empty() {
            rows.push(Line::styled(format!("Calls issued by #{}", index + 1), LABEL).into());
            for call in calls {
                let result = match call.result {
                    ResultState::Unobserved => "No result recorded".to_owned(),
                    ResultState::Unlinked => "Result recorded · request link unavailable".into(),
                    ResultState::Linked {
                        request,
                        missing_text,
                    } => {
                        let target = request + 1;
                        let coverage = if missing_text {
                            " · text unavailable"
                        } else {
                            ""
                        };
                        format!("Result linked to #{target}{coverage}")
                    }
                };
                rows.push(
                    Line::from(vec![
                        Span::raw(call.tool.description.clone()),
                        Span::styled(format!(" · {result}"), MUTED),
                    ])
                    .into(),
                );
            }
        }
        if open && results.is_empty() && calls.is_empty() {
            rows.push(Line::styled("No linked results or calls recorded.", MUTED).into());
        }
        rows
    }
}

fn turns(requests: &[Request], markers: &[i64], prompts: Vec<Prompt>) -> Vec<Turn> {
    let mut turns = Vec::new();
    let mut request_start = 0;
    let mut marker_start = 0;
    let mut title = None;
    for prompt in prompts {
        let request_end = requests.partition_point(|request| request.offset < prompt.offset);
        let marker_end = markers.partition_point(|&marker| marker < prompt.offset);
        if title.is_some() || request_start < request_end || marker_start < marker_end {
            turns.push(Turn {
                prompt: title,
                requests: request_start..request_end,
                markers: marker_start..marker_end,
            });
        }
        title = Some(prompt.preview);
        request_start = request_end;
        marker_start = marker_end;
    }
    if title.is_some() || request_start < requests.len() || marker_start < markers.len() {
        turns.push(Turn {
            prompt: title,
            requests: request_start..requests.len(),
            markers: marker_start..markers.len(),
        });
    }
    turns
}

fn short(input: i64) -> String {
    if input >= 1_000 {
        compact(input as u64)
    } else {
        grouped(input)
    }
}

pub struct Browser {
    session: Session,
    history: History,
    expanded: HashSet<usize>,
    items: Vec<Item>,
    cursor: usize,
    offset: usize,
    focus: Focus,
    reader: Reader,
    list_area: Rect,
    snapshot_area: Rect,
    actions_open: bool,
    startup_open: bool,
    evidence_open: bool,
    evidence: Option<(evidence::Query, Option<evidence::Report>)>,
}

impl Browser {
    pub fn new(
        session: Session,
        requests: Vec<Request>,
        markers: Vec<i64>,
        tools: Option<Attribution>,
        startup: Option<SessionSample>,
        baseline: BaselineLink,
    ) -> Self {
        let history = History::new(&session, requests, markers, tools, startup, baseline);
        let initial = history
            .rise
            .map(|(index, _)| index)
            .or_else(|| history.requests.len().checked_sub(1));
        let expanded = initial
            .map(|index| history.turn_of(index))
            .into_iter()
            .collect();
        let mut browser = Self {
            session,
            history,
            expanded,
            items: Vec::new(),
            cursor: 0,
            offset: 0,
            focus: Focus::Sessions,
            reader: Reader::default(),
            list_area: Rect::default(),
            snapshot_area: Rect::default(),
            actions_open: true,
            startup_open: true,
            evidence_open: false,
            evidence: None,
        };
        browser.rebuild(initial.map(Item::Request));
        browser
    }

    pub fn baseline_link(&self) -> &BaselineLink {
        &self.history.baseline
    }

    pub(super) fn update_baselines(&mut self, baselines: &[crate::startup::Baseline]) {
        self.history.baseline =
            crate::startup::baseline_link(self.history.startup.as_ref(), baselines);
        self.replace_snapshot();
    }

    pub(super) fn can_save_baseline(&self) -> bool {
        self.history
            .startup
            .as_ref()
            .is_some_and(|sample| sample.snapshot.control)
    }

    pub(super) fn selection(&self) -> Option<Selection> {
        let item = match self.selected()? {
            Item::Request(index) => SelectedItem::Request(self.history.requests[index].clone()),
            Item::Compaction(index) => SelectedItem::Compaction(self.history.markers[index]),
            Item::Turn(index) => {
                let turn = &self.history.turns[index];
                SelectedItem::Turn(turn.requests.start, turn.prompt.clone())
            }
        };
        Some(Selection {
            item,
            stamp: self.session.stamp,
            focus: self.focus,
            evidence_open: self.evidence_open,
            actions_open: self.actions_open,
            startup_open: self.startup_open,
        })
    }

    pub(super) fn matches_example(&self, target: &crate::review::ExampleTarget) -> bool {
        // The review's estimates describe the journal revision it inspected.
        // Even equal counters cannot identify rewritten tool output.
        self.session.stamp == target.stamp
            && std::fs::symlink_metadata(&self.session.path).is_ok_and(|metadata| {
                metadata.is_file()
                    && crate::journal::FileStamp::from_meta(&metadata) == target.stamp
            })
            && self
                .history
                .requests
                .get(target.index - 1..=target.index)
                .is_some_and(|pair| pair == target.pair)
    }

    pub(super) fn open_request(&mut self, request: usize, expand_evidence: bool) -> bool {
        if request >= self.history.requests.len() {
            return false;
        }
        self.focus = Focus::Details;
        self.evidence_open = expand_evidence && request > 0;
        self.jump_to(request);
        true
    }

    pub(super) fn preserve_selection(&mut self, previous: &Self) {
        if let Some(selection) = previous.selection() {
            self.restore_selection(&selection);
        }
    }

    pub(super) fn restore_selection(&mut self, state: &Selection) {
        if !self.session.stamp.same_file(state.stamp) {
            return;
        }
        let item = match &state.item {
            SelectedItem::Request(old) => self
                .history
                .requests
                .iter()
                .position(|request| request == old)
                .map(Item::Request),
            SelectedItem::Compaction(old) => self
                .history
                .markers
                .iter()
                .position(|offset| offset == old)
                .map(Item::Compaction),
            SelectedItem::Turn(start, prompt) => self
                .history
                .turns
                .iter()
                .position(|turn| turn.requests.start == *start && turn.prompt == *prompt)
                .map(Item::Turn),
        };
        if let Some(item) = item {
            if self.selected() == Some(item)
                && self.focus == state.focus
                && self.evidence_open == state.evidence_open
                && self.actions_open == state.actions_open
                && self.startup_open == state.startup_open
            {
                return;
            }
            self.focus = state.focus;
            self.evidence_open = state.evidence_open;
            self.actions_open = state.actions_open;
            self.startup_open = state.startup_open;
            if let Item::Request(index) = item {
                self.expanded.insert(self.history.turn_of(index));
            }
            self.rebuild(Some(item));
        }
    }

    pub(super) fn open_startup(&mut self) {
        if !self.history.requests.is_empty() {
            self.startup_open = true;
            self.jump_to(0);
            self.focus = Focus::Details;
        }
    }

    fn rebuild(&mut self, selected: Option<Item>) {
        self.items.clear();
        for (index, turn) in self.history.turns.iter().enumerate() {
            if turn.prompt.is_some() {
                self.items.push(Item::Turn(index));
            }
            let expanded = turn.prompt.is_none() || self.expanded.contains(&index);
            let mut markers = turn.markers.clone().peekable();
            for request in turn.requests.clone() {
                while markers.peek().is_some_and(|&marker| {
                    self.history.markers[marker] <= self.history.requests[request].offset
                }) {
                    if let Some(marker) = markers.next() {
                        self.items.push(Item::Compaction(marker));
                    }
                }
                if expanded {
                    self.items.push(Item::Request(request));
                }
            }
            self.items.extend(markers.map(Item::Compaction));
        }
        self.cursor = selected
            .and_then(|item| self.items.iter().position(|&candidate| candidate == item))
            .unwrap_or(0);
        self.update_snapshot();
    }

    fn selected(&self) -> Option<Item> {
        self.items.get(self.cursor).copied()
    }

    fn select(&mut self, index: usize) {
        let cursor = index.min(self.items.len().saturating_sub(1));
        if cursor != self.cursor {
            self.cursor = cursor;
            self.update_snapshot();
        }
    }

    fn move_by(&mut self, delta: isize) {
        self.select(self.cursor.saturating_add_signed(delta));
    }

    fn jump_to(&mut self, request: usize) {
        self.expanded.insert(self.history.turn_of(request));
        self.rebuild(Some(Item::Request(request)));
        if self.snapshot_area.height == 0 {
            self.focus = Focus::Details;
        }
    }

    fn update_snapshot(&mut self) {
        self.reader.reset();
        self.replace_snapshot();
        let visible_rows = self.snapshot_area.height.max(self.list_area.height);
        if self.evidence_open
            && visible_rows <= 7
            && matches!(self.selected(), Some(Item::Request(index)) if index > 0)
        {
            self.reader.jump_to(EVIDENCE_SECTION);
        }
    }

    fn replace_snapshot(&mut self) {
        let rows = match self.selected() {
            Some(Item::Turn(index)) => self.history.turn_rows(index),
            Some(Item::Request(index)) => {
                let evidence = self
                    .evidence
                    .as_ref()
                    .filter(|(query, _)| self.evidence_open && query.index == index)
                    .and_then(|(_, report)| report.as_ref());
                self.history.request_rows(
                    index,
                    self.actions_open,
                    self.startup_open,
                    self.evidence_open,
                    evidence,
                )
            }
            Some(Item::Compaction(marker)) => self.history.compact_rows(marker),
            None => vec![Line::styled("No recorded requests.", MUTED).into()],
        };
        self.reader.replace(rows);
    }

    pub(super) fn pending_evidence(&mut self) -> Option<evidence::Query> {
        let Some(Item::Request(index)) = self.selected() else {
            return None;
        };
        if !self.evidence_open
            || self
                .evidence
                .as_ref()
                .is_some_and(|(query, _)| query.index == index)
        {
            return None;
        }
        let query = evidence::Query::new(
            &self.session,
            &self.history.requests,
            &self.history.markers,
            index,
        )?;
        self.evidence = Some((query.clone(), None));
        Some(query)
    }

    pub(super) fn receive_evidence(
        &mut self,
        query: evidence::Query,
        report: evidence::Report,
    ) -> bool {
        let Some((_, current)) = self
            .evidence
            .as_mut()
            .filter(|(pending, _)| *pending == query)
        else {
            return false;
        };
        *current = Some(report);
        if self.evidence_open && self.selected() == Some(Item::Request(query.index)) {
            let position = self.reader.section_position();
            self.replace_snapshot();
            if let Some((section, offset)) = position {
                self.reader.jump_to_offset(section, offset);
            }
            return true;
        }
        false
    }

    fn activate(&mut self) {
        if self.focus != Focus::Sessions {
            return;
        }
        match self.selected() {
            Some(Item::Turn(index)) => {
                if !self.expanded.remove(&index) {
                    self.expanded.insert(index);
                }
                self.rebuild(Some(Item::Turn(index)));
            }
            Some(_) => self.focus = Focus::Details,
            None => {}
        }
    }

    pub fn event(&mut self, event: Event) {
        match event {
            Event::Key(key) if key.kind != KeyEventKind::Release => match key.code {
                KeyCode::Tab | KeyCode::BackTab => {
                    self.focus = if self.focus == Focus::Sessions {
                        Focus::Details
                    } else {
                        Focus::Sessions
                    };
                }
                KeyCode::Left => self.focus = Focus::Sessions,
                KeyCode::Right => self.focus = Focus::Details,
                KeyCode::Enter | KeyCode::Char(' ') => self.activate(),
                KeyCode::Char('s' | 'ы') => self.open_startup(),
                KeyCode::Char('p' | 'з') => {
                    if let Some(peak) = self.history.peak {
                        self.jump_to(peak);
                    }
                }
                KeyCode::Char('g' | 'п') => {
                    if let Some((rise, _)) = self.history.rise {
                        self.jump_to(rise);
                    }
                }
                KeyCode::Char('a' | 'ф') if matches!(self.selected(), Some(Item::Request(_))) => {
                    self.actions_open = !self.actions_open;
                    self.update_snapshot();
                }
                KeyCode::Char('f' | 'а') if self.selected() == Some(Item::Request(0)) => {
                    self.startup_open = !self.startup_open;
                    self.update_snapshot();
                }
                KeyCode::Char('e' | 'у') if matches!(self.selected(), Some(Item::Request(index)) if index > 0) =>
                {
                    self.evidence_open = !self.evidence_open;
                    if self.evidence_open {
                        self.focus = Focus::Details;
                    }
                    self.update_snapshot();
                }
                KeyCode::PageUp if self.focus == Focus::Details => {
                    self.reader.move_by(-(self.reader.page() as isize))
                }
                KeyCode::PageDown if self.focus == Focus::Details => {
                    self.reader.move_by(self.reader.page() as isize)
                }
                KeyCode::PageUp => self.move_by(-(self.list_area.height as isize)),
                KeyCode::PageDown => self.move_by(self.list_area.height as isize),
                KeyCode::Up if self.focus == Focus::Details => self.reader.move_by(-1),
                KeyCode::Down if self.focus == Focus::Details => self.reader.move_by(1),
                KeyCode::Home if self.focus == Focus::Details => self.reader.top = 0,
                KeyCode::End if self.focus == Focus::Details => {
                    self.reader.top = self.reader.max_top()
                }
                KeyCode::Up => self.move_by(-1),
                KeyCode::Down => self.move_by(1),
                KeyCode::Home => self.select(0),
                KeyCode::End => self.select(self.items.len().saturating_sub(1)),
                _ => {}
            },
            Event::Mouse(mouse) => {
                let position = Position::new(mouse.column, mouse.row);
                if mouse.kind == MouseEventKind::Down(crossterm::event::MouseButton::Left)
                    && self.list_area.contains(position)
                {
                    let index = self.offset + usize::from(mouse.row - self.list_area.y);
                    if index < self.items.len() {
                        self.focus = Focus::Sessions;
                        self.select(index);
                        self.activate();
                    }
                    return;
                }
                let distance = match mouse.kind {
                    MouseEventKind::ScrollUp => -3,
                    MouseEventKind::ScrollDown => 3,
                    _ => return,
                };
                if self.list_area.contains(position) {
                    self.move_by(distance);
                } else if self.snapshot_area.contains(position) {
                    self.reader.move_by(distance);
                }
            }
            _ => {}
        }
    }

    fn chart(&self, width: u16) -> (String, Line<'static>) {
        let requests = &self.history.requests;
        if requests.is_empty() {
            return (
                "Input by request".into(),
                Line::styled("No recorded requests.", MUTED),
            );
        }
        let index = match self.selected() {
            Some(Item::Request(index)) => index,
            Some(Item::Turn(turn)) => self.history.turns[turn].requests.start,
            Some(Item::Compaction(marker)) => {
                let (before, after) = self.history.requests_around(marker);
                after.or(before).unwrap_or(0)
            }
            None => 0,
        };
        let capacity = usize::from(width / 2).max(1).min(requests.len());
        let start = index
            .saturating_sub(capacity / 2)
            .min(requests.len() - capacity);
        let end = start + capacity;
        let max = self
            .history
            .peak
            .map_or(1, |index| requests[index].usage.input)
            .max(1) as u128;
        let mut spans = Vec::with_capacity(capacity * 2);
        let mut epoch = start.checked_sub(1).map_or(0, |i| {
            self.history
                .markers
                .partition_point(|&marker| marker <= requests[i].offset)
        });
        for (offset, request) in requests[start..end].iter().enumerate() {
            let next_epoch = self
                .history
                .markers
                .partition_point(|&marker| marker <= request.offset);
            spans.push(if next_epoch > epoch {
                Span::styled("│", LABEL)
            } else {
                Span::raw(" ")
            });
            let bars = ["·", "▁", "▂", "▃", "▄", "▅", "▆", "▇", "█"];
            let level = (request.usage.input as u128 * 8).div_ceil(max) as usize;
            let style = if start + offset == index {
                LABEL
            } else {
                TEXT.fg(READER)
            };
            spans.push(Span::styled(bars[level], style));
            epoch = next_epoch;
        }
        (
            format!(
                "Input by request · #{}–#{end} / {} · │ compact",
                start + 1,
                requests.len()
            ),
            Line::from(spans),
        )
    }

    pub fn render(&mut self, frame: &mut Frame<'_>, entry: Option<&Entry>) {
        let area = frame.area();
        if area.width < MIN_WIDTH || area.height < MIN_HEIGHT {
            self.list_area = Rect::default();
            self.snapshot_area = Rect::default();
            frame.render_widget(
                Paragraph::new(format!(
                    "Resize to {MIN_WIDTH} × {MIN_HEIGHT} · Esc sessions"
                ))
                .wrap(Wrap { trim: true }),
                area,
            );
            return;
        }
        let show_chart = area.height >= 17;
        let (heading, sparkline) = self.chart(area.width);
        let rise_scope = "g comparable · same model and segment";
        let caption_with_scope = format!("{heading} · {rise_scope}");
        let scope_in_caption =
            show_chart && Span::raw(&caption_with_scope).width() <= usize::from(area.width);
        let [title, totals, caption, graph, scope, content, footer] = Layout::vertical([
            Constraint::Length(1),
            Constraint::Length(1),
            Constraint::Length(u16::from(show_chart)),
            Constraint::Length(u16::from(show_chart)),
            Constraint::Length(u16::from(!scope_in_caption)),
            Constraint::Min(1),
            Constraint::Length(2),
        ])
        .areas(area);
        let name = entry
            .map(|entry| entry.name.as_str())
            .or_else(|| {
                self.history
                    .turns
                    .iter()
                    .find_map(|turn| turn.prompt.as_deref())
            })
            .unwrap_or("Untitled session");
        let title_text = format!(
            "Lens › Context · {} · {} · {}",
            entry.map_or_else(|| self.session.short_id(), |entry| entry.id.as_str()),
            self.session.client.name(),
            name,
        );
        frame.render_widget(
            Paragraph::new(Line::styled(
                fit(&title_text, usize::from(area.width)),
                TEXT,
            )),
            title,
        );
        let input = |index: usize| short(self.history.requests[index].usage.input);
        let targets = area.width >= 49;
        let peak = self.history.peak.map_or_else(
            || "—".into(),
            |index| {
                let id = index + 1;
                if targets {
                    format!("#{id} {}", input(index))
                } else {
                    format!("#{id}")
                }
            },
        );
        let rise = self.history.rise.map_or_else(
            || "—".into(),
            |(index, delta)| {
                let id = index + 1;
                if targets {
                    format!("#{id} +{}", short(delta))
                } else {
                    format!("#{id}")
                }
            },
        );
        let segment = if area.width >= 57 {
            "Segment rise"
        } else {
            "Rise"
        };
        let jumps = format!("Peak [p] {peak} · {segment} [g] {rise}");
        let metrics = if let Some(last) = self.history.requests.len().checked_sub(1)
            && area.width >= 95
        {
            format!("First {} · Latest {} · {jumps}", input(0), input(last))
        } else {
            jumps
        };
        frame.render_widget(Paragraph::new(Line::styled(metrics, LABEL)), totals);
        if show_chart {
            let caption_text = if scope_in_caption {
                caption_with_scope
            } else {
                heading
            };
            frame.render_widget(Paragraph::new(Line::styled(caption_text, MUTED)), caption);
            frame.render_widget(Paragraph::new(sparkline), graph);
        }
        if !scope_in_caption {
            frame.render_widget(Paragraph::new(Line::styled(rise_scope, MUTED)), scope);
        }

        self.list_area = Rect::default();
        self.snapshot_area = Rect::default();
        if area.width >= WIDE {
            let [rail, list, snapshot] = Layout::horizontal([
                Constraint::Length(2),
                Constraint::Length((area.width / 3).clamp(28, 46)),
                Constraint::Min(1),
            ])
            .areas(content);
            frame.render_widget(Paragraph::new(Line::styled("‹", MUTED)), rail);
            self.render_list(frame, list);
            self.render_snapshot(frame, snapshot);
        } else if self.focus == Focus::Sessions {
            self.render_list(frame, content);
        } else {
            self.render_snapshot(frame, content);
        }
        let (keys, navigation) = if area.width >= WIDE {
            let keys = match self.focus {
                Focus::Sessions => "↑↓ / PgUp/PgDn history · Enter expand/open · Tab snapshot",
                Focus::Details => "↑↓ / PgUp/PgDn snapshot · Tab history",
            };
            (
                keys,
                "e evidence · s first · t time · b baselines · r refresh · Esc back",
            )
        } else {
            let keys = match self.focus {
                Focus::Sessions => "↑↓ history · Enter · Tab snapshot",
                Focus::Details => "↑↓ / PgUp/PgDn · Tab history",
            };
            let controls = if area.width >= 52 {
                "e evidence · b baselines · t time · r reload · Esc back"
            } else {
                "e Evidence b Base t Time r Esc Back"
            };
            (keys, controls)
        };
        frame.render_widget(
            Paragraph::new(vec![
                Line::styled(keys, TEXT),
                Line::styled(navigation, MUTED),
            ]),
            footer,
        );
    }

    fn render_list(&mut self, frame: &mut Frame<'_>, area: Rect) {
        let block = pane("Turns and requests".into(), Focus::Sessions, self.focus);
        let inner = block.inner(area);
        frame.render_widget(block, area);
        self.list_area = inner;
        let height = usize::from(inner.height).max(1);
        self.offset = self
            .offset
            .min(self.cursor)
            .max((self.cursor + 1).saturating_sub(height));
        let width = usize::from(inner.width);
        let lines: Vec<_> = self
            .items
            .iter()
            .enumerate()
            .skip(self.offset)
            .take(height)
            .map(|(index, &item)| {
                let expanded = matches!(item, Item::Turn(turn) if self.expanded.contains(&turn));
                let (name, value) = self.history.item_label(item, expanded);
                let selected = index == self.cursor;
                let gap = width.saturating_sub(Span::raw(&value).width() + 3);
                let style = if selected {
                    SELECTED
                } else if matches!(item, Item::Compaction(_)) {
                    LABEL
                } else {
                    TEXT
                };
                let lead = if selected { "› " } else { "  " };
                Line::styled(format!("{lead}{} {value}", fit(&name, gap)), style)
            })
            .collect();
        frame.render_widget(Paragraph::new(lines), inner);
    }

    fn render_snapshot(&mut self, frame: &mut Frame<'_>, area: Rect) {
        let title = match self.selected() {
            Some(Item::Request(index)) => format!("Snapshot #{}", index + 1),
            Some(Item::Turn(_)) => "Turn summary".into(),
            Some(Item::Compaction(_)) => "Before and after".into(),
            None => "Snapshot".into(),
        };
        let block = pane(title, Focus::Details, self.focus);
        self.snapshot_area = block.inner(area);
        frame.render_widget(block, area);
        self.reader.render(frame, self.snapshot_area);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::journal::{Client, FileStamp, Usage};

    fn session() -> Session {
        Session {
            key: "codex:fixture".into(),
            client: Client::Codex,
            path: Default::default(),
            stamp: FileStamp {
                dev: 0,
                ino: 0,
                size: 0,
                mtime: 0,
                mtime_ns: 0,
                changed_at_ns: 0,
            },
            offset: 50,
            started: None,
            ended: None,
            last_request: None,
            cwd: None,
            model: None,
            bad_records: 0,
            requests: 4,
            peak: Some(42_000),
            cached: 0,
            input_with_cache_counts: 0,
            compactions: 1,
        }
    }

    fn samples() -> Vec<Request> {
        [29_000, 31_000, 42_000, 17_000]
            .into_iter()
            .enumerate()
            .map(|(index, input)| Request {
                sample: index.to_string(),
                offset: (index as i64 + 1) * 10,
                at: None,
                model: Some("fixture".into()),
                usage: Usage {
                    input,
                    cached: None,
                    output: 1,
                },
            })
            .collect()
    }

    #[test]
    fn recorded_requests_without_a_prompt_stay_visible_and_empty_turns_remain_selectable() {
        let attribution = Attribution {
            prompts: [(15, "First"), (37, "Second"), (50, "Pending")]
                .into_iter()
                .map(|(offset, title)| Prompt {
                    offset,
                    preview: title.into(),
                })
                .collect(),
            by_request: (0..4).map(|_| Vec::new()).collect(),
            calls_by_request: (0..4).map(|_| Vec::new()).collect(),
            ..Attribution::default()
        };
        let mut browser = Browser::new(
            session(),
            samples(),
            vec![34],
            Some(attribution),
            None,
            BaselineLink::UnknownSetup,
        );
        assert!(browser.selected() == Some(Item::Request(2)));
        browser.expanded.clear();
        browser.expanded.insert(2);
        browser.rebuild(Some(Item::Request(3)));
        assert!(
            browser.items
                == [
                    Item::Request(0),
                    Item::Turn(1),
                    Item::Compaction(0),
                    Item::Turn(2),
                    Item::Request(3),
                    Item::Turn(3),
                ]
        );
        assert_eq!(browser.history.requests_around(0), (Some(2), Some(3)));
        browser.select(1);
        browser.activate();
        assert!(browser.items[2..5] == [Item::Request(1), Item::Request(2), Item::Compaction(0),]);
        browser.activate();
        assert!(browser.items[2] == Item::Compaction(0));
        assert!(browser.items.last() == Some(&Item::Turn(3)));
    }

    #[test]
    fn a_compaction_interval_requires_a_request_between_consecutive_markers() {
        let history = History::new(
            &session(),
            samples(),
            vec![34, 36],
            None,
            None,
            BaselineLink::UnknownSetup,
        );
        assert_eq!(history.requests_around(0), (Some(2), None));
        assert_eq!(history.requests_around(1), (None, Some(3)));
    }

    #[test]
    fn peak_and_rise_jump_to_different_requests_across_compaction() {
        let mut requests = samples();
        requests[3].usage.input = 70_000;
        let mut browser = Browser::new(
            session(),
            requests,
            vec![34],
            None,
            None,
            BaselineLink::UnknownSetup,
        );
        assert!(browser.selected() == Some(Item::Request(2)));
        assert_eq!(browser.history.rise, Some((2, 11_000)));
        for (key, expected) in [('p', 3), ('g', 2)] {
            browser.event(Event::Key(crossterm::event::KeyEvent::new(
                KeyCode::Char(key),
                crossterm::event::KeyModifiers::NONE,
            )));
            assert!(browser.selected() == Some(Item::Request(expected)));
        }
    }

    #[test]
    fn startup_jump_focuses_the_snapshot_and_reopens_its_categories() {
        let mut browser = Browser::new(
            session(),
            samples(),
            vec![34],
            None,
            None,
            BaselineLink::UnknownSetup,
        );
        browser.snapshot_area = Rect::new(40, 6, 56, 12);
        browser.startup_open = false;
        browser.event(Event::Key(crossterm::event::KeyEvent::new(
            KeyCode::Char('s'),
            crossterm::event::KeyModifiers::NONE,
        )));
        assert!(browser.selected() == Some(Item::Request(0)));
        assert!(browser.focus == Focus::Details);
        assert!(browser.startup_open);
    }
}
