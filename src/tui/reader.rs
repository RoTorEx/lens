use std::path::{Path, PathBuf};

use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Paragraph, Scrollbar, ScrollbarOrientation, ScrollbarState, Wrap};

use super::list::{Entry, fit};
use super::{LABEL, MUTED, READER, TEXT};
use crate::detail::{self, Attribution};
use crate::index::{Request, Session};
use crate::{cache_share, grouped, label, local, number, signed, span};

pub enum Row {
    TimeActivity(crate::telemetry::Activity),
    TimeFact(&'static str, String),
    Section(&'static str),
    Line(Line<'static>),
    ToolResult { prefix: String, description: String },
    RequestHeader,
    Request(RequestRow),
}

impl From<Line<'static>> for Row {
    fn from(line: Line<'static>) -> Self {
        Self::Line(line)
    }
}

pub struct RequestRow {
    cells: [String; 7],
    called: String,
}

impl Row {
    fn lines(&self, width: u16) -> [Option<Line<'static>>; 2] {
        match self {
            Self::TimeActivity(mark) => [Some(super::time::activity_line(mark, width)), None],
            Self::TimeFact(label, value) => {
                [Some(super::time::fact_line(label, value, width)), None]
            }
            Self::Section(name) => [Some(separator(name, width)), None],
            Self::Line(line) => [Some(line.clone()), None],
            Self::ToolResult {
                prefix,
                description,
            } => [
                Some(Line::from(vec![
                    Span::styled(prefix.clone(), LABEL),
                    Span::raw(description.clone()),
                ])),
                None,
            ],
            Self::RequestHeader => request_lines(None, usize::from(width)),
            Self::Request(row) => request_lines(Some(row), usize::from(width)),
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
}

impl Reader {
    pub fn replace(&mut self, rows: Vec<Row>) {
        self.rows = rows;
        self.starts.clear();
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
                    _ => row
                        .lines(width)
                        .into_iter()
                        .flatten()
                        .map(|line| line_height(&line, width))
                        .sum::<usize>(),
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
        'page: for index in start..self.rows.len() {
            let mut inside = self.top.saturating_sub(self.starts[index]);
            for line in self.rows[index].lines(page.width).into_iter().flatten() {
                let total = line_height(&line, page.width);
                if inside >= total {
                    inside -= total;
                    continue;
                }
                let height = (total - inside).min(usize::from(page.bottom() - y)) as u16;
                let area = Rect { y, height, ..page };
                frame.render_widget(paragraph(line).scroll((inside as u16, 0)), area);
                inside = 0;
                y += height;
                if y == page.bottom() {
                    break 'page;
                }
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
        |directory| {
            let path = project_directory(directory);
            let visible = match path.strip_prefix(home) {
                Ok(relative) if relative.as_os_str().is_empty() => "~".to_owned(),
                Ok(relative) => format!("~/{}", relative.display()),
                Err(_) => path.to_string_lossy().into_owned(),
            };
            label(&visible, 4096)
        },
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

fn request_lines(request: Option<&RequestRow>, width: usize) -> [Option<Line<'static>>; 2] {
    const WIDTHS: [usize; 7] = [5, 8, 8, 7, 8, 10, 14];
    let headings = [
        "Req",
        "Input",
        "Cache",
        "Out",
        "Δ Input",
        "Tool text~",
        "Time",
    ];
    let cells = request.map_or(headings, |row| row.cells.each_ref().map(String::as_str));
    let occupied = |columns: usize| WIDTHS[..columns].iter().sum::<usize>() + (columns - 1) * 2;
    let columns = [7, 6, 5]
        .into_iter()
        .find(|&columns| occupied(columns) <= width);
    let time_column = columns == Some(7);
    let tool_columns = columns.is_some_and(|columns| columns >= 6);
    let called_width = width.saturating_sub(occupied(7) + 2);
    let called_column = called_width >= 18;
    let style = if request.is_none() { LABEL } else { TEXT };
    let line = if let Some(columns) = columns {
        let mut aligned: Vec<_> = cells[..columns]
            .iter()
            .zip(WIDTHS)
            .enumerate()
            .map(|(index, (value, width))| {
                if index == 0 || index == 6 {
                    fit(value, width)
                } else {
                    table_number(value, width)
                }
            })
            .collect();
        if called_column {
            let called = request.map_or("Called", |row| row.called.as_str());
            aligned.push(fit(called, called_width));
        }
        Line::styled(aligned.join("  ").trim_end().to_owned(), style)
    } else if request.is_some() {
        Line::raw(format!(
            "{}  In {}  Cache {}  Out {}",
            cells[0], cells[1], cells[2], cells[3]
        ))
    } else {
        Line::styled("Req · Input · Cache · Out", LABEL)
    };

    let mut notes = Vec::new();
    if let Some(row) = request {
        if columns.is_none() && cells[4] != "—" {
            notes.push(format!("Δ {}", cells[4]));
        }
        if !tool_columns && cells[5] != "—" {
            notes.push(format!("Tool text ~{}", cells[5]));
        }
        if !time_column && cells[6] != "—" {
            notes.push(cells[6].to_owned());
        }
        if !called_column && !row.called.is_empty() {
            let called = fit(&row.called, width.saturating_sub(9));
            notes.push(format!("Called {}", called.trim_end()));
        }
    }
    let note = (!notes.is_empty()).then(|| Line::raw(format!("  {}", notes.join(" · "))));
    [Some(line), note]
}

fn table_number(value: &str, width: usize) -> String {
    if Span::raw(value).width() <= width {
        return format!("{value:>width$}");
    }
    if let Ok(count) = value.replace(',', "").parse::<i64>() {
        let sign = if count.is_negative() {
            "-"
        } else if value.starts_with('+') {
            "+"
        } else {
            ""
        };
        let shortened = format!("{sign}{}", compact(count.unsigned_abs()));
        return format!("{shortened:>width$}");
    }
    fit(value, width)
}

pub fn tool_activity(tools: Option<&Attribution>) -> Vec<Row> {
    let mut rows = vec![Row::Section("Tool activity")];
    if let Some(tools) = tools {
        let largest: Vec<_> = tools
            .largest()
            .into_iter()
            .take(3)
            .map(|(request, output)| (output.route(request), output))
            .collect();
        let calls = grouped(tools.call_count() as i64);
        let headline = if largest.is_empty() {
            format!("{calls} calls · No measurable results")
        } else {
            format!("{calls} calls · Called → received · ~tokens")
        };
        rows.push(Line::raw(headline).into());
        let route_width = largest
            .iter()
            .map(|(route, _)| route.chars().count())
            .max()
            .unwrap_or(0);
        for (route, output) in largest {
            let tokens = format!("~{}", number(output.estimate));
            rows.push(Row::ToolResult {
                prefix: format!("{route:>route_width$}  {tokens:>8}  "),
                description: output.tool.description.clone(),
            });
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

pub fn timeline(
    requests: &[Request],
    compactions: &[i64],
    tools: Option<&Attribution>,
) -> Vec<Row> {
    let mut rows = vec![Row::Section("Request timeline")];
    if let Some(model) = requests
        .first()
        .and_then(|request| request.model.as_deref())
    {
        rows.push(Line::styled(format!("Model {}", label(model, 80)), LABEL).into());
    }
    rows.push(Row::RequestHeader);
    let mut previous = None;
    for (i, request) in requests.iter().enumerate() {
        let outputs = tools.map_or(&[][..], |tools| tools.by_request[i].as_slice());
        let change = detail::request_change(previous, request, outputs, compactions);
        if change.compacted {
            rows.push(Line::styled("Context compacted", LABEL).into());
        }
        if change.model_changed {
            let model = label(request.model.as_deref().unwrap_or("—"), 80);
            rows.push(Line::styled(format!("Model changed to {model}"), LABEL).into());
        }

        rows.push(Row::Request(RequestRow {
            cells: [
                format!("#{}", i + 1),
                grouped(request.usage.input),
                number(request.usage.cached),
                grouped(request.usage.output),
                change.delta.map_or_else(|| "—".to_owned(), signed),
                number(change.tool_tokens),
                local(request.at, "%m-%d %H:%M:%S"),
            ],
            called: tools.map_or_else(String::new, |tools| {
                detail::call_summary(&tools.calls_by_request[i])
            }),
        }));
        previous = Some(request);
    }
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
    use crate::journal::Usage;

    #[test]
    fn compact_token_counts_round_and_promote_units() {
        assert_eq!(compact(540_905), "540.91K");
        assert_eq!(compact(1_234_567), "1.23M");
        assert_eq!(compact(999_995), "1.00M");
        assert_eq!(compact(1_234_567_890), "1.23B");
    }

    #[test]
    fn a_model_switch_is_shown_at_the_request_boundary() {
        let requests = ["first", "second"].map(|name| Request {
            offset: 0,
            at: None,
            model: Some(name.into()),
            usage: Usage {
                input: 1,
                cached: None,
                output: 1,
            },
        });
        let text: Vec<_> = timeline(&requests, &[], None)
            .into_iter()
            .flat_map(|row| {
                row.lines(100)
                    .into_iter()
                    .flatten()
                    .map(|line| line.to_string())
            })
            .collect();
        let model_change = text
            .iter()
            .position(|line| line == "Model changed to second")
            .unwrap();
        assert!(text[model_change + 1].starts_with("#2 "));
    }

    #[test]
    fn request_columns_gain_tools_then_timestamps_as_the_pane_grows() {
        let row = RequestRow {
            cells: [
                "#12",
                "10,000",
                "5,000",
                "400",
                "+1,200",
                "900",
                "11-24 13:00:00",
            ]
            .map(str::to_owned),
            called: "exec ↳ git status".into(),
        };
        let [main, note] = request_lines(Some(&row), 52);
        assert!(main.unwrap().to_string().contains("+1,200"));
        let note = note.unwrap().to_string();
        assert!(note.contains("Tool text ~900"));
        assert!(note.contains("Called exec ↳ git status"));
        let [main, note] = request_lines(Some(&row), 110);
        let main = main.unwrap();
        assert!(main.width() <= 110);
        let line = main.to_string();
        assert!(line.contains("900"));
        assert!(line.contains("900  11-24 13:00:00  exec ↳ git status"));
        assert!(note.is_none());
        let [header, _] = request_lines(None, 110);
        assert!(header.unwrap().to_string().contains("Tool text~  Time"));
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
