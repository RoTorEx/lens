use std::time::{Duration, Instant};

use crossterm::event::{Event, KeyCode, KeyEventKind, KeyModifiers, MouseEventKind};
use ratatui::Frame;
use ratatui::layout::{Constraint, Layout};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Paragraph, Wrap};

use super::{LABEL, MUTED, READER, TEXT, reader};
use crate::telemetry::{Activity, Report, Row};

pub struct View {
    pub key: String,
    pub pending: bool,
    heading: String,
    reader: reader::Reader,
    journal: bool,
    otlp: bool,
    approvals: bool,
    next_refresh: Option<Instant>,
}

pub enum Action {
    Stay,
    Back,
    Refresh,
    Quit,
}

impl View {
    pub fn new(key: String) -> Self {
        let mut view = Self {
            key,
            pending: true,
            heading: "Time".into(),
            reader: reader::Reader::default(),
            journal: false,
            otlp: false,
            approvals: false,
            next_refresh: None,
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
                let position = self.reader.section_position().filter(|(name, _)| {
                    report
                        .rows
                        .iter()
                        .any(|row| matches!(row, Row::Section(section) if section == name))
                });
                self.heading = report.heading;
                self.journal = report
                    .rows
                    .iter()
                    .any(|row| matches!(row, Row::Section("Journal timeline")));
                self.otlp = report
                    .rows
                    .iter()
                    .any(|row| matches!(row, Row::Section("OTLP timeline")));
                self.approvals = report
                    .rows
                    .iter()
                    .any(|row| matches!(row, Row::Section("Approval stream")));
                self.reader
                    .replace(report.rows.into_iter().map(row).collect());
                if let Some((section, offset)) = position {
                    self.reader.jump_to_offset(section, offset);
                } else {
                    self.reader.reset();
                }
            }
            Err(_) => {
                self.otlp = false;
                self.journal = false;
                self.approvals = false;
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
                KeyCode::Char('j' | 'о') if self.journal => {
                    self.reader.jump_to("Journal timeline")
                }
                KeyCode::Char('o' | 'щ') if self.otlp => self.reader.jump_to("OTLP timeline"),
                KeyCode::Char('a' | 'ф') if self.approvals => {
                    self.reader.jump_to("Approval stream")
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
            return;
        }
        let title_rows = if area.width < 45 { 2 } else { 1 };
        let mut keys = if self.pending {
            "Esc back · ↑↓ scroll · Refreshing…".to_owned()
        } else {
            "Esc back · ↑↓ scroll · r refresh · q quit".to_owned()
        };
        if self.journal {
            keys.push_str(" · j journal");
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
        frame.render_widget(keys, footer);
    }
}

fn row(row: Row) -> reader::Row {
    match row {
        Row::Section(section) => reader::Row::Section(section),
        Row::Fact(label, value) => reader::Row::TimeFact(label, value),
        Row::Note(note) => Line::styled(note, MUTED).into(),
        Row::Activity(mark) => reader::Row::TimeActivity(mark),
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
