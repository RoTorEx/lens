use std::time::{Duration, Instant};

use crossterm::event::{Event, KeyCode, KeyEventKind, KeyModifiers, MouseEventKind};
use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Position, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Paragraph, Wrap};

use super::{LABEL, MUTED, READER, TEXT, reader};
use crate::telemetry::{Activity, Report, Row, SESSION_TIMELINE};

pub struct View {
    pub target: Target,
    pub pending: bool,
    heading: String,
    reader: reader::Reader,
    session_timeline: bool,
    otlp: bool,
    approvals: bool,
    next_refresh: Option<Instant>,
    contents: Rect,
    linked_sessions: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    Session(String),
    Recording(i64),
}

pub enum Action {
    Stay,
    Back,
    Refresh,
    Quit,
    Recordings,
    Open(reader::Link),
}

impl View {
    pub fn new(target: Target) -> Self {
        let mut view = Self {
            target,
            pending: true,
            heading: "Time".into(),
            reader: reader::Reader::default(),
            session_timeline: false,
            otlp: false,
            approvals: false,
            next_refresh: None,
            contents: Rect::default(),
            linked_sessions: false,
        };
        view.reader
            .replace(vec![Line::styled("Loading timing…", MUTED).into()]);
        view
    }

    pub fn refresh_due(&self) -> bool {
        !self.pending && self.next_refresh.is_some_and(|at| at <= Instant::now())
    }

    pub fn update(&mut self, report: anyhow::Result<Report>) {
        self.pending = false;
        match report {
            Ok(report) => {
                self.next_refresh = report
                    .live_approvals
                    .then(|| Instant::now() + Duration::from_secs(2));
                let reveal_link = self.reader.visible_link().is_some();
                let position = self.reader.section_position().filter(|(name, _)| {
                    report
                        .rows
                        .iter()
                        .any(|row| matches!(row, Row::Section(section) if section == name))
                });
                self.heading = report.heading;
                self.session_timeline = report
                    .rows
                    .iter()
                    .any(|row| matches!(row, Row::Section(SESSION_TIMELINE)));
                self.otlp = report
                    .rows
                    .iter()
                    .any(|row| matches!(row, Row::Section("OTLP timeline")));
                self.approvals = report
                    .rows
                    .iter()
                    .any(|row| matches!(row, Row::Section("Approval stream")));
                self.linked_sessions = report
                    .rows
                    .iter()
                    .any(|row| matches!(row, Row::Session(..)));
                self.reader
                    .replace(report.rows.into_iter().map(row).collect());
                if let Some((section, offset)) = position {
                    self.reader.jump_to_offset(section, offset);
                }
                if reveal_link && self.reader.selected_link().is_some() {
                    self.reader.focus_link();
                }
            }
            Err(_) => {
                self.otlp = false;
                self.session_timeline = false;
                self.approvals = false;
                self.linked_sessions = false;
                self.next_refresh = None;
                self.reader.reset();
                self.reader.replace(vec![
                    Line::styled("Timing is unavailable. Press r to try again.", MUTED).into(),
                ]);
            }
        }
    }

    pub fn event(&mut self, event: Event) -> Action {
        match event {
            Event::Key(key) if key.kind != KeyEventKind::Release => match key.code {
                KeyCode::Esc | KeyCode::Char('t' | 'е') => return Action::Back,
                KeyCode::Char('q' | 'й') => return Action::Quit,
                KeyCode::Char('c' | 'с') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                    return Action::Quit;
                }
                KeyCode::Char('r' | 'к') if !self.pending => return Action::Refresh,
                KeyCode::Char('l' | 'д') => return Action::Recordings,
                KeyCode::Tab | KeyCode::BackTab if self.linked_sessions => {
                    if self.reader.selected_link().is_some() {
                        self.reader.unfocus_link();
                    } else {
                        self.reader.focus_link();
                    }
                }
                KeyCode::Enter => {
                    if let Some(link) = self.reader.visible_link() {
                        return Action::Open(link.clone());
                    }
                }
                KeyCode::Char('j' | 'о') if self.session_timeline => {
                    self.reader.jump_to(SESSION_TIMELINE)
                }
                KeyCode::Char('o' | 'щ') if self.otlp => self.reader.jump_to("OTLP timeline"),
                KeyCode::Char('a' | 'ф') if self.approvals => {
                    self.reader.jump_to("Approval stream")
                }
                KeyCode::Up if self.reader.selected_link().is_some() => {
                    self.reader.move_link(-1);
                }
                KeyCode::Down if self.reader.selected_link().is_some() => {
                    self.reader.move_link(1);
                }
                KeyCode::Up => self.reader.move_by(-1),
                KeyCode::Down => self.reader.move_by(1),
                KeyCode::PageUp => self.reader.move_by(-(self.reader.page() as isize)),
                KeyCode::PageDown => self.reader.move_by(self.reader.page() as isize),
                KeyCode::Home => self.reader.top = 0,
                KeyCode::End => self.reader.top = self.reader.max_top(),
                _ => {}
            },
            Event::Mouse(mouse) => match mouse.kind {
                MouseEventKind::Down(crossterm::event::MouseButton::Left)
                    if self
                        .contents
                        .contains(Position::new(mouse.column, mouse.row)) =>
                {
                    if let Some(link) = self
                        .reader
                        .link_at(usize::from(mouse.row - self.contents.y))
                    {
                        return Action::Open(link.clone());
                    }
                }
                MouseEventKind::ScrollUp => self.reader.move_by(-3),
                MouseEventKind::ScrollDown => self.reader.move_by(3),
                _ => {}
            },
            _ => {}
        }
        Action::Stay
    }

    pub fn render(&mut self, frame: &mut Frame<'_>) {
        let area = frame.area();
        if area.width == 0 || area.height < 3 {
            self.contents = Rect::default();
            return;
        }
        let title_rows = if area.width < 45 { 2 } else { 1 };
        let mut keys = if self.pending {
            "Esc back · ↑↓ scroll · Refreshing…".to_owned()
        } else {
            "Esc back · ↑↓ scroll · r refresh · q quit".to_owned()
        };
        keys.push_str(" · l recordings");
        if self.linked_sessions {
            keys.push_str(if self.reader.selected_link().is_some() {
                " · Tab back to scroll · Enter open"
            } else {
                " · Tab sessions · Enter open"
            });
        }
        if self.session_timeline {
            keys.push_str(" · j session timeline");
        }
        if self.otlp {
            keys.push_str(" · o OTLP");
        }
        if self.approvals {
            keys.push_str(" · a approvals");
        }
        let keys = Paragraph::new(keys).style(TEXT).wrap(Wrap { trim: true });
        let footer_rows = keys
            .line_count(area.width)
            .min(usize::from(area.height.saturating_sub(3))) as u16;
        let [title, contents, footer] = Layout::vertical([
            Constraint::Length(title_rows),
            Constraint::Min(1),
            Constraint::Length(footer_rows),
        ])
        .areas(area);
        frame.render_widget(
            Paragraph::new(format!("Lens › {}", self.heading))
                .style(TEXT.add_modifier(Modifier::BOLD))
                .wrap(Wrap { trim: true }),
            title,
        );
        self.reader.render(frame, contents);
        self.contents = contents;
        frame.render_widget(keys, footer);
    }
}

fn row(row: Row) -> reader::Row {
    match row {
        Row::Section(section) => reader::Row::Section(section),
        Row::Fact(label, value) => reader::Row::TimeFact(label, value),
        Row::Note(note) => Line::styled(note, MUTED).into(),
        Row::Activity(mark) => reader::Row::TimeActivity(mark),
        Row::Session(key, id) => reader::Row::Link(
            Line::styled(format!("Open session {id}"), LABEL),
            reader::Link::Session(key, None),
        ),
    }
}

pub(super) fn fact_line(label: &str, value: &str, width: u16) -> Line<'static> {
    let label_width = if width >= 72 { 22 } else { 0 };
    Line::from(vec![
        Span::styled(format!("{label:<label_width$}  "), LABEL),
        Span::styled(value.to_owned(), TEXT),
    ])
}

pub(super) fn activity_line(mark: &Activity, width: u16) -> Line<'static> {
    let mut spans = vec![Span::styled(format!("{:>9}  ", mark.offset), MUTED)];
    let style = if mark.failed {
        Style::new().fg(Color::LightRed)
    } else {
        Style::new().fg(READER)
    };
    if width >= 80 {
        let chart_width = usize::from(((width - 62) / 2).clamp(12, 32));
        let start = usize::from(mark.start) * (chart_width - 1) / 1000;
        let end = usize::from(mark.end) * (chart_width - 1) / 1000;
        let track = Style::new().fg(Color::DarkGray);
        let mark = if !mark.ranged || start == end {
            "◆".to_owned()
        } else {
            "━".repeat(end - start + 1)
        };
        spans.extend([
            Span::styled("·".repeat(start), track),
            Span::styled(mark, style),
            Span::styled(format!("{}  ", "·".repeat(chart_width - end - 1)), track),
        ]);
    }
    spans.extend([
        Span::styled(
            format!("{:<13} ", mark.lane),
            if mark.failed { style } else { LABEL },
        ),
        Span::styled(format!("{}{}", mark.label, mark.measurement), TEXT),
    ]);
    Line::from(spans)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crossterm::event::KeyEvent;
    use ratatui::{Terminal, backend::TestBackend};

    #[test]
    fn live_refresh_keeps_the_open_session_link_in_focus() {
        let report = |approvals: &str| Report {
            heading: "Recording #1".into(),
            rows: vec![
                Row::Fact("Approvals", approvals.into()),
                Row::Section("Approval stream"),
                Row::Session("codex:session-id".into(), "session-id".into()),
            ],
            live_approvals: true,
        };
        let mut view = View::new(Target::Recording(1));
        let mut terminal = Terminal::new(TestBackend::new(132, 25)).unwrap();
        let mut draw = |view: &mut View| {
            terminal.draw(|frame| view.render(frame)).unwrap();
        };

        view.update(Ok(report("1 request")));
        draw(&mut view);
        view.event(Event::Key(KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE)));
        draw(&mut view);

        view.update(Ok(report("2 requests")));
        draw(&mut view);
        assert!(matches!(
            view.event(Event::Key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE))),
            Action::Open(reader::Link::Session(key, None)) if key == "codex:session-id"
        ));
    }
}
