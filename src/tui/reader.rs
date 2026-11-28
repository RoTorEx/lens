use std::path::{Path, PathBuf};

use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Paragraph, Scrollbar, ScrollbarOrientation, ScrollbarState, Wrap};

use super::list::Entry;
use super::{LABEL, MUTED, READER, SELECTED, TEXT};
use crate::detail::Attribution;
use crate::index::Session;
use crate::{cache_share, grouped, label, local, number, span};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Link {
    Request(usize),
    Session(String, Option<Box<crate::review::ExampleTarget>>),
    Recording(i64),
}

pub enum Row {
    TimeActivity(crate::telemetry::Activity),
    TimeFact(&'static str, String),
    Section(&'static str),
    Line(Line<'static>),
    ToolResult { prefix: String, description: String },
    Link(Line<'static>, Link),
}

impl From<Line<'static>> for Row {
    fn from(line: Line<'static>) -> Self {
        Self::Line(line)
    }
}

impl Row {
    fn line(&self, width: u16, selected: bool) -> Line<'static> {
        match self {
            Self::TimeActivity(mark) => super::time::activity_line(mark, width),
            Self::TimeFact(label, value) => super::time::fact_line(label, value, width),
            Self::Section(name) => separator(name, width),
            Self::Line(line) => line.clone(),
            Self::Link(line, _) if selected => Line::styled(line.to_string(), SELECTED),
            Self::Link(line, _) => line.clone(),
            Self::ToolResult {
                prefix,
                description,
            } => Line::from(vec![
                Span::styled(prefix.clone(), LABEL),
                Span::raw(description.clone()),
            ]),
        }
    }
}

#[derive(Default)]
pub struct Reader {
    rows: Vec<Row>,
    starts: Vec<usize>,
    width: u16,
    height: usize,
    pub top: usize,
    pending_section: Option<(&'static str, usize)>,
    link: Option<usize>,
    reveal_selected: bool,
}

impl Reader {
    pub fn replace(&mut self, rows: Vec<Row>) {
        let target = self.selected_link().cloned();
        self.rows = rows;
        self.starts.clear();
        self.link = target.and_then(|target| {
            self.rows
                .iter()
                .position(|row| matches!(row, Row::Link(_, link) if *link == target))
        });
    }

    pub fn selected_link(&self) -> Option<&Link> {
        match self.rows.get(self.link?)? {
            Row::Link(_, link) => Some(link),
            _ => None,
        }
    }

    pub fn visible_link(&self) -> Option<&Link> {
        let index = self.link?;
        let start = *self.starts.get(index)?;
        let end = *self.starts.get(index + 1)?;
        (start < self.top + self.height && end > self.top)
            .then(|| self.selected_link())
            .flatten()
    }

    pub fn link_at(&self, line: usize) -> Option<&Link> {
        if line >= self.height || self.starts.is_empty() {
            return None;
        }
        match self.rows.get(self.locate(self.top + line))? {
            Row::Link(_, link) => Some(link),
            _ => None,
        }
    }

    pub fn focus_link(&mut self) {
        if self.link.is_none() {
            self.link = self
                .rows
                .iter()
                .position(|row| matches!(row, Row::Link(..)));
        }
        self.reveal_selected = self.link.is_some();
        self.reveal_link();
    }

    pub fn unfocus_link(&mut self) {
        self.link = None;
        self.reveal_selected = false;
    }

    pub fn move_link(&mut self, step: isize) -> bool {
        let Some(index) = self.link else {
            self.focus_link();
            return self.link.is_some();
        };
        let next = if step < 0 {
            self.rows[..index]
                .iter()
                .rposition(|row| matches!(row, Row::Link(..)))
        } else {
            self.rows[index + 1..]
                .iter()
                .position(|row| matches!(row, Row::Link(..)))
                .map(|next| index + 1 + next)
        };
        if let Some(next) = next {
            self.link = Some(next);
            self.reveal_selected = true;
            self.reveal_link();
        }
        true
    }

    fn reveal_link(&mut self) {
        let Some(start) = self.link.and_then(|index| self.starts.get(index)).copied() else {
            return;
        };
        if start < self.top || start >= self.top + self.height {
            self.top = start.min(self.max_top());
        }
        self.reveal_selected = false;
    }

    pub fn max_top(&self) -> usize {
        self.total().saturating_sub(self.height)
    }

    pub fn page(&self) -> usize {
        self.height.saturating_sub(1).max(1)
    }

    pub fn move_by(&mut self, lines: isize) {
        self.top = self.top.saturating_add_signed(lines).min(self.max_top());
    }

    pub fn reset(&mut self) {
        self.top = 0;
        self.pending_section = None;
        self.link = None;
        self.reveal_selected = false;
    }

    pub fn jump_to(&mut self, section: &'static str) {
        self.jump_to_offset(section, 0);
    }

    pub fn jump_to_offset(&mut self, section: &'static str, offset: usize) {
        self.pending_section = Some((section, offset));
    }

    pub fn section_position(&self) -> Option<(&'static str, usize)> {
        if self.rows.is_empty() || self.starts.is_empty() {
            return None;
        }
        let index = self.locate(self.top).min(self.rows.len() - 1);
        self.rows[..=index]
            .iter()
            .enumerate()
            .rev()
            .find_map(|(index, row)| match row {
                Row::Section(name) => Some((*name, self.top.saturating_sub(self.starts[index]))),
                _ => None,
            })
    }

    fn total(&self) -> usize {
        self.starts.last().copied().unwrap_or(0)
    }

    fn locate(&self, top: usize) -> usize {
        self.starts
            .partition_point(|&start| start <= top)
            .saturating_sub(1)
    }

    fn measure(&mut self, width: u16, height: usize) {
        let at_end = self.top > 0 && self.top == self.max_top();
        if self.width != width || self.starts.is_empty() {
            let anchor = self.locate(self.top);
            let inside = self.starts.get(anchor).map_or(0, |start| self.top - start);
            let mut starts = Vec::with_capacity(self.rows.len() + 1);
            starts.push(0);
            let mut next = 0;
            for row in &self.rows {
                next += match row {
                    Row::Section(_) => 1,
                    Row::Line(line) if line.width() <= usize::from(width) => 1,
                    _ => line_height(&row.line(width, false), width),
                };
                starts.push(next);
            }
            if !self.starts.is_empty() && anchor < self.rows.len() {
                self.top = starts[anchor] + inside.min(starts[anchor + 1] - starts[anchor] - 1);
            }
            self.width = width;
            self.starts = starts;
        }

        self.height = height;
        self.top = if at_end {
            self.max_top()
        } else {
            self.top.min(self.max_top())
        };
        if let Some((section, offset)) = self.pending_section
            && let Some(index) = self
                .rows
                .iter()
                .position(|row| matches!(row, Row::Section(name) if *name == section))
        {
            self.top = self.starts[index]
                .saturating_add(offset)
                .min(self.max_top());
            self.pending_section = None;
        }
        if self.reveal_selected {
            self.reveal_link();
        }
    }

    pub fn render(&mut self, frame: &mut Frame<'_>, area: Rect) {
        if area.width < 2 || area.height == 0 {
            return;
        }
        let [page, gutter] =
            Layout::horizontal([Constraint::Min(1), Constraint::Length(1)]).areas(area);
        self.measure(page.width, usize::from(page.height));

        // Limit the widget's scroll to a wrapped fragment of a single row.
        // The document position stays usize, independent of terminal cell coordinates.
        let start = self.locate(self.top);
        let mut y = page.y;
        for index in start..self.rows.len() {
            let inside = self.top.saturating_sub(self.starts[index]);
            let line = self.rows[index].line(page.width, self.link == Some(index));
            let total = self.starts[index + 1] - self.starts[index];
            let height = (total - inside).min(usize::from(page.bottom() - y)) as u16;
            let area = Rect { y, height, ..page };
            frame.render_widget(paragraph(line).scroll((inside as u16, 0)), area);
            y += height;
            if y == page.bottom() {
                break;
            }
        }

        if self.max_top() > 0 {
            let scrollbar = Scrollbar::new(ScrollbarOrientation::VerticalRight)
                .begin_symbol(None)
                .end_symbol(None)
                .track_symbol(Some("│"))
                .thumb_symbol("┃")
                .track_style(MUTED)
                .thumb_style(Style::new().fg(READER));
            let mut state = ScrollbarState::new(self.max_top() + 1)
                .viewport_content_length(self.height)
                .position(self.top);
            frame.render_stateful_widget(scrollbar, gutter, &mut state);
        }
    }
}

fn paragraph(line: Line<'static>) -> Paragraph<'static> {
    Paragraph::new(line).style(TEXT).wrap(Wrap { trim: false })
}

fn line_height(line: &Line<'static>, width: u16) -> usize {
    if line.width() <= usize::from(width) {
        1
    } else {
        paragraph(line.clone()).line_count(width).max(1)
    }
}

fn separator(name: &str, width: u16) -> Line<'static> {
    let title = format!("─ {name} ");
    let trail = usize::from(width).saturating_sub(Span::raw(&title).width());
    Line::styled(format!("{title}{}", "─".repeat(trail)), LABEL)
}

pub(super) fn field(name: &'static str, value: String) -> Row {
    Line::from(vec![Span::styled(name, LABEL), Span::raw(value)]).into()
}

pub(super) fn fields<const N: usize>(fields: [(&'static str, String); N]) -> Row {
    let mut spans = Vec::with_capacity(N * 3);
    for (index, (name, value)) in fields.into_iter().enumerate() {
        if index > 0 {
            spans.push(Span::styled("  ·  ", MUTED));
        }
        spans.push(Span::styled(name, LABEL));
        spans.push(Span::raw(value));
    }
    Line::from(spans).into()
}

pub fn summary(entry: &Entry, home: &Path) -> Vec<Row> {
    let session = &entry.session;
    let project = session.cwd.as_deref().map_or_else(
        || "—".to_owned(),
        |directory| label(&visible_project(directory, home), 4096),
    );
    const TIMESTAMP: &str = "%Y-%m-%d %H:%M:%S";
    vec![
        Row::Section("Metadata"),
        field("Name         ", entry.name.clone()),
        field("Project      ", project),
        field("Client       ", session.client.name().into()),
        field(
            "Latest model ",
            label(session.model.as_deref().unwrap_or("—"), 100),
        ),
        field("Created      ", local(session.started, TIMESTAMP)),
        field("Last request ", local(session.last_request, TIMESTAMP)),
        Line::default().into(),
    ]
}

pub fn usage(session: &Session) -> [Row; 4] {
    [
        Row::Section("Usage"),
        field("Peak input   ", full_peak(session.peak)),
        fields([
            ("Requests ", grouped(session.requests)),
            ("Cache ", cache_share(session)),
            ("Compactions ", grouped(session.compactions)),
            ("Span ", span(session.started, session.ended).to_string()),
        ]),
        Line::default().into(),
    ]
}

/// The project path shown to the operator: the Git root when available,
/// relative to the home directory.
pub(crate) fn visible_project(directory: &str, home: &Path) -> String {
    let path = project_directory(directory);
    match path.strip_prefix(home) {
        Ok(relative) if relative.as_os_str().is_empty() => "~".to_owned(),
        Ok(relative) => format!("~/{}", relative.display()),
        Err(_) => path.to_string_lossy().into_owned(),
    }
}

fn project_directory(directory: &str) -> PathBuf {
    let original = Path::new(directory);
    if !original.is_absolute() {
        return original.to_owned();
    }
    let Ok(path) = original.canonicalize() else {
        return original.to_owned();
    };
    path.ancestors()
        .find(|parent| parent.join(".git").exists())
        .map(Path::to_owned)
        .unwrap_or(path)
}

fn full_peak(value: Option<i64>) -> String {
    match value {
        Some(count) if count >= 1_000 => format!("{} ({})", compact(count as u64), grouped(count)),
        _ => number(value),
    }
}

pub(super) fn compact(count: u64) -> String {
    let count = count as u128;
    let units = [
        (1_000_u128, 'K'),
        (1_000_000, 'M'),
        (1_000_000_000, 'B'),
        (1_000_000_000_000, 'T'),
        (1_000_000_000_000_000, 'Q'),
        (1_000_000_000_000_000_000, 'E'),
    ];
    for (unit, suffix) in units {
        let hundredths = (count * 100 + unit / 2) / unit;
        if hundredths < 100_000 || suffix == 'E' {
            return format!("{}.{:02}{suffix}", hundredths / 100, hundredths % 100);
        }
    }
    unreachable!("all u64 counts fit through E")
}

pub fn tool_activity(tools: Option<&Attribution>) -> Vec<Row> {
    let mut rows = vec![Row::Section("Tool activity")];
    if let Some(tools) = tools {
        let largest: Vec<_> = tools
            .largest()
            .into_iter()
            .take(3)
            .map(|(request, output)| (request, output.route(request), output))
            .collect();
        let calls = grouped(tools.call_count() as i64);
        let headline = if largest.is_empty() {
            format!("{calls} calls · No measurable results")
        } else {
            format!("{calls} calls · Open a result to inspect its request")
        };
        rows.push(Line::raw(headline).into());
        let route_width = largest
            .iter()
            .map(|(_, route, _)| route.chars().count())
            .max()
            .unwrap_or(0);
        for (request, route, output) in largest {
            let tokens = format!("~{}", number(output.estimate));
            rows.push(Row::Link(
                Line::from(vec![
                    Span::styled(format!("{route:>route_width$}  {tokens:>8}  "), LABEL),
                    Span::raw(output.tool.description.clone()),
                ]),
                Link::Request(request - 1),
            ));
        }
        if tools.has_script_references {
            rows.push(Line::styled("↳ Tool names found in scripts", LABEL).into());
        }
        let mut missing = Vec::new();
        if tools.unmatched > 0 {
            missing.push(format!(
                "{} results without a request",
                grouped(tools.unmatched as i64)
            ));
        }
        if tools.partial > 0 {
            missing.push(format!(
                "{} results missing text",
                grouped(tools.partial as i64)
            ));
        }
        if tools.unassigned_calls > 0 {
            missing.push(format!(
                "{} calls without a request",
                grouped(tools.unassigned_calls as i64)
            ));
        }
        if !missing.is_empty() {
            rows.push(Line::styled(missing.join(" · "), MUTED).into());
        }
    } else {
        rows.push(Line::styled("Tool estimates unavailable for this journal.", MUTED).into());
    }
    rows.push(Line::default().into());
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_section_jump_survives_async_loading_and_resets_when_the_session_changes() {
        let mut reader = Reader::default();
        reader.replace(vec![Line::raw("Loading…").into()]);
        reader.jump_to("Startup");
        reader.measure(50, 2);
        assert_eq!(reader.top, 0);
        let details = || {
            vec![
                Row::Section("Metadata"),
                Row::Section("Startup"),
                Line::raw("First model").into(),
                Line::raw("First input").into(),
            ]
        };
        reader.replace(details());
        reader.measure(50, 2);
        assert_eq!(reader.top, 1);

        reader.jump_to("Startup");
        reader.reset();
        reader.replace(details());
        reader.measure(50, 2);
        assert_eq!(reader.top, 0);
    }

    #[test]
    fn compact_token_counts_round_and_promote_units() {
        assert_eq!(compact(540_905), "540.91K");
        assert_eq!(compact(1_234_567), "1.23M");
        assert_eq!(compact(999_995), "1.00M");
        assert_eq!(compact(1_234_567_890), "1.23B");
    }

    #[test]
    fn wrapped_links_keep_their_request_when_focused_or_clicked() {
        let mut reader = Reader::default();
        reader.replace(vec![
            Line::raw("Header").into(),
            Line::raw("About this request").into(),
            Line::raw("Tools").into(),
            Row::Link(
                Line::raw("Read path/with/a/very/long/file/name"),
                Link::Request(2),
            ),
            Row::Link(Line::raw("Another result"), Link::Request(4)),
        ]);
        reader.focus_link();
        reader.measure(19, 3);
        assert_eq!(reader.visible_link(), Some(&Link::Request(2)));
        assert_eq!(reader.link_at(1), Some(&Link::Request(2)));
        assert!(reader.move_link(1));
        assert_eq!(reader.visible_link(), Some(&Link::Request(4)));
    }

    #[test]
    fn scrolling_reaches_the_end_of_a_wrapped_tool_path() {
        let mut reader = Reader::default();
        reader.replace(vec![Row::ToolResult {
            prefix: "#1 → #2  ~3,000  ".into(),
            description: format!(
                "read_file · tests/{}/unique-report.log",
                "nested/".repeat(18)
            ),
        }]);
        let mut terminal =
            ratatui::Terminal::new(ratatui::backend::TestBackend::new(43, 3)).unwrap();
        terminal
            .draw(|frame| reader.render(frame, frame.area()))
            .unwrap();
        assert!(reader.max_top() > 0);
        reader.top = reader.max_top();
        terminal
            .draw(|frame| reader.render(frame, frame.area()))
            .unwrap();
        let visible: String = terminal
            .backend()
            .buffer()
            .content
            .iter()
            .map(|cell| cell.symbol())
            .filter(|symbol| !matches!(*symbol, " " | "┃" | "│"))
            .collect();
        assert!(visible.contains("unique-report.log"), "{visible}");
    }

    #[test]
    fn scroll_reaches_the_end_of_long_details_and_tracks_resize() {
        let mut reader = Reader::default();
        let rows = (0..69_999)
            .map(|_| {
                Line::raw("a long content row that wraps when the terminal gets narrow").into()
            })
            .chain([Line::raw("Last request").into()])
            .collect();
        reader.replace(rows);
        reader.measure(80, 20);
        reader.top = reader.max_top();
        assert_eq!(reader.locate(reader.top), 69_980);

        reader.measure(35, 24);
        assert_eq!(reader.top, reader.max_top());
        assert!(reader.top > usize::from(u16::MAX));

        let mut terminal =
            ratatui::Terminal::new(ratatui::backend::TestBackend::new(35, 24)).unwrap();
        terminal
            .draw(|frame| reader.render(frame, frame.area()))
            .unwrap();
        let visible: String = terminal
            .backend()
            .buffer()
            .content
            .iter()
            .map(|cell| cell.symbol())
            .collect();
        assert!(visible.contains("Last request"));
        assert!(visible.contains('┃'));
    }
}
