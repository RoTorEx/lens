use std::collections::HashMap;

use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Paragraph, Wrap};

use super::{LABEL, SELECTED, TEXT};
use crate::index::Session;
use crate::local;

pub struct Entry {
    pub session: Session,
    pub id: String,
    pub name: String,
}

pub fn entries(
    sessions: Vec<Session>,
    keys: &[String],
    mut titles: HashMap<String, String>,
) -> Vec<Entry> {
    let ids: Vec<_> = keys
        .iter()
        .map(|key| {
            (
                key.as_str(),
                key.split_once(':').map_or(key.as_str(), |(_, id)| id),
            )
        })
        .collect();
    sessions
        .into_iter()
        .map(|session| {
            let id = short_id(&session.key, session.native_id(), &ids);
            let name = titles
                .remove(&session.key)
                .unwrap_or_else(|| "Untitled session".into());
            Entry { session, id, name }
        })
        .collect()
}

fn short_id(key: &str, id: &str, known: &[(&str, &str)]) -> String {
    let start = id.char_indices().rev().nth(5).map_or(0, |(index, _)| index);
    let starts =
        std::iter::once(start).chain(id[..start].char_indices().rev().map(|(index, _)| index));
    for index in starts {
        let suffix = &id[index..];
        if known.iter().all(|&(other_key, other)| {
            other_key == key
                || !(other_key == suffix || other.starts_with(suffix) || other.ends_with(suffix))
        }) {
            return suffix.to_owned();
        }
    }
    key.to_owned()
}

pub fn draw(
    frame: &mut Frame<'_>,
    area: Rect,
    entries: &[&Entry],
    cursor: Option<usize>,
    offset: &mut usize,
    now: i64,
    peak: bool,
) -> Rect {
    let Some(cursor) = cursor else {
        frame.render_widget(
            Paragraph::new("No sessions in this range.")
                .style(TEXT)
                .wrap(Wrap { trim: true }),
            area,
        );
        return Rect::default();
    };

    let width = usize::from(area.width);
    let grid = Grid::new(width, entries);
    let [header, list] = Layout::vertical([Constraint::Length(1), Constraint::Min(0)]).areas(area);
    frame.render_widget(Paragraph::new(grid.heading(peak)), header);

    let max_rows = usize::from(list.height).max(1);
    *offset = (*offset)
        .min(cursor)
        .max((cursor + 1).saturating_sub(max_rows));
    let year = local(Some(now), "%Y");
    let rows = entries
        .iter()
        .enumerate()
        .skip(*offset)
        .take(max_rows)
        .map(|(index, entry)| grid.row(entry, index == cursor, now, &year, peak))
        .collect::<Vec<_>>();
    frame.render_widget(Paragraph::new(rows), list);
    list
}

struct Grid {
    width: usize,
    id: usize,
    name: usize,
}

impl Grid {
    fn new(width: usize, entries: &[&Entry]) -> Self {
        let id = entries
            .iter()
            .map(|entry| Span::raw(&entry.id).width())
            .max()
            .unwrap_or(6)
            .clamp(6, 11);
        Self {
            width,
            id,
            name: width.saturating_sub(id + 22),
        }
    }

    fn heading(&self, peak: bool) -> Line<'static> {
        Line::styled(
            self.line(
                " ",
                "ID",
                "Name",
                "Created",
                if peak { "Peak" } else { "Last" },
            ),
            LABEL,
        )
    }

    fn row(
        &self,
        entry: &Entry,
        selected: bool,
        now: i64,
        year: &str,
        peak: bool,
    ) -> Line<'static> {
        let prefix = if selected { "›" } else { " " };
        let created = short_created(entry.session.started, year);
        let value = if peak {
            entry.session.peak.map_or_else(
                || "—".into(),
                |n| {
                    if n >= 1000 {
                        super::reader::compact(n as u64)
                    } else {
                        n.to_string()
                    }
                },
            )
        } else {
            age(entry.session.last_request, now)
        };
        let style = if selected { SELECTED } else { TEXT };
        Line::styled(
            self.line(prefix, &entry.id, &entry.name, &created, &value),
            style,
        )
    }

    fn line(&self, prefix: &str, id: &str, name: &str, created: &str, last: &str) -> String {
        let id = fit(id, self.id);
        let name = fit(name, self.name);
        let line = format!("{prefix} {id}  {name}  {created:>8} {last:>7}");
        fit(&line, self.width)
    }
}

fn short_created(at: Option<i64>, current_year: &str) -> String {
    let format = if local(at, "%Y") == current_year {
        "%m-%d"
    } else {
        "%y-%m-%d"
    };
    local(at, format)
}

pub fn fit(value: &str, width: usize) -> String {
    let span = Span::raw(value);
    let present = span.width();
    if present <= width {
        return format!("{value}{}", " ".repeat(width - present));
    }
    if width == 0 {
        return String::new();
    }
    let mut result = String::new();
    let mut used = 0;
    for grapheme in span.styled_graphemes(Style::new()) {
        let next = Span::raw(grapheme.symbol).width();
        if used + next >= width {
            break;
        }
        result.push_str(grapheme.symbol);
        used += next;
    }
    format!("{result}…{}", " ".repeat(width - used - 1))
}

fn age(last: Option<i64>, now: i64) -> String {
    let Some(last) = last else {
        return "—".into();
    };
    let seconds = now.saturating_sub(last).max(0) / 1000;
    const DAY: i64 = 86_400;
    let (value, unit) = match seconds {
        0..60 => (seconds, "s"),
        60..3600 => (seconds / 60, "m"),
        3600..DAY => (seconds / 3600, "h"),
        _ if seconds < 7 * DAY => (seconds / DAY, "d"),
        _ if seconds < 30 * DAY => (seconds / (7 * DAY), "w"),
        _ if seconds < 365 * DAY => ((seconds / (30 * DAY)).min(11), "mo"),
        _ => (seconds / (365 * DAY), "y"),
    };
    format!("~{value}{unit}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_short_id_grows_until_it_resolves_against_all_sessions() {
        let codex = "codex:session-a123456";
        let claude = "claude:session-b123456";
        let known = [(codex, "session-a123456"), (claude, "session-b123456")];
        assert_eq!(short_id(codex, "session-a123456", &known), "a123456");
        assert_eq!(short_id(claude, "session-b123456", &known), "b123456");
        assert_eq!(short_id(codex, "session-a123456", &known[..1]), "123456");
    }

    #[test]
    fn last_request_age_changes_units_at_readable_boundaries() {
        for (seconds, expected) in [
            (0, "~0s"),
            (59, "~59s"),
            (60, "~1m"),
            (3600, "~1h"),
            (86_400, "~1d"),
            (604_800, "~1w"),
            (2_592_000, "~1mo"),
            (31_536_000, "~1y"),
        ] {
            assert_eq!(age(Some(0), seconds * 1000), expected);
        }
        assert_eq!(age(None, 0), "—");
    }
}
