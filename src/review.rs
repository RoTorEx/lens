use std::collections::{BTreeMap, HashSet};
use std::io::Write;
use std::path::Path;

use anyhow::{Context, Result};
use chrono::{DateTime, SecondsFormat, TimeDelta, Utc};
use serde::Serialize;

use crate::index::{Index, Refresh, Request, ReviewInput};
use crate::journal::{Client, Discovery, Usage};
use crate::startup::Baseline;
use crate::{detail, evidence, grouped, label, signed, telemetry};

const PEAK_THRESHOLD: i64 = 150_000;
const GROWTH_CASES_PER_CLIENT: usize = 3;

#[derive(clap::Args)]
pub struct Args {
    /// Length of the review period (e.g. 7d).
    #[arg(long, default_value = "7d", value_parser = crate::parse_days)]
    since: TimeDelta,
    /// Exclusive endpoint, including its offset (RFC 3339).
    #[arg(long)]
    until: Option<DateTime<Utc>>,
    /// Write versioned evidence as JSON for the harness supervisor.
    #[arg(long)]
    json: bool,
}

#[derive(Clone, Copy, Serialize)]
struct Period {
    start_ms: i64,
    end_ms: i64,
}

impl Period {
    fn contains(self, timestamp: Option<i64>) -> bool {
        timestamp.is_some_and(|at| (self.start_ms..self.end_ms).contains(&at))
    }
}

#[derive(Serialize, Default)]
struct Counts {
    requests: usize,
    input_tokens: i64,
    output_tokens: i64,
    cache_samples: usize,
    cache_read_tokens: i64,
    cache_eligible_input: i64,
}

impl Counts {
    fn observe(&mut self, usage: &Usage) {
        self.requests += 1;
        self.input_tokens += usage.input;
        self.output_tokens += usage.output;
        if let Some(cached) = usage
            .cached
            .filter(|cached| (0..=usage.input).contains(cached))
        {
            self.cache_samples += 1;
            self.cache_read_tokens += cached;
            self.cache_eligible_input += usage.input;
        }
    }
}

#[derive(Serialize)]
struct Peak {
    session: String,
    request: usize,
    input_tokens: i64,
}

#[derive(Serialize, Default)]
struct ClientFacts {
    journals: usize,
    peak: Option<Peak>,
    journals_above_150k: usize,
    compaction_markers: i64,
    usage: Counts,
    by_model: BTreeMap<String, Counts>,
}

#[derive(Serialize)]
struct Growth {
    session: String,
    client: Client,
    request: usize,
    reported_change: i64,
    linked_results: Option<usize>,
    estimates: Option<usize>,
    complete_results: Option<usize>,
    visible_tool_tokens: Option<i64>,
    visible_tool_tokens_by_name: BTreeMap<String, i64>,
}

#[derive(Serialize)]
struct Startup {
    id: i64,
    client: Client,
    model: String,
    harness_version: Option<String>,
    measured_at_ms: i64,
    control_status: &'static str,
    reported_input: i64,
    capacity: Option<i64>,
    method: &'static str,
    categories: Vec<StartupCategory>,
    duplicate_skill_entries: BTreeMap<String, usize>,
}

#[derive(Serialize)]
struct StartupCategory {
    name: String,
    estimated_tokens: Option<i64>,
}

impl Startup {
    fn from_baseline(baseline: Baseline, period: Period) -> Option<Self> {
        let snapshot = baseline.snapshot;
        let measured_at_ms = snapshot
            .measured_at
            .filter(|at| period.contains(Some(*at)))?;
        let mut duplicate_skill_entries = BTreeMap::new();
        let categories = snapshot
            .categories
            .iter()
            .map(|category| {
                if category.name == "Skills" && !category.deferred {
                    for source in &category.sources {
                        *duplicate_skill_entries
                            .entry(source.name.clone())
                            .or_default() += 1;
                    }
                }
                StartupCategory {
                    name: category.name.clone(),
                    estimated_tokens: (!category.deferred).then_some(category.tokens),
                }
            })
            .collect();
        duplicate_skill_entries.retain(|_, count| *count > 1);
        Some(Self {
            id: baseline.id,
            client: snapshot.client,
            control_status: snapshot.status(),
            model: snapshot.model,
            harness_version: snapshot.harness_version,
            measured_at_ms,
            reported_input: snapshot.reported,
            capacity: snapshot.capacity,
            method: snapshot.method.name(),
            categories,
            duplicate_skill_entries,
        })
    }
}

#[derive(Serialize)]
struct Packet {
    schema_version: u8,
    period: Period,
    journal_roots_seen: usize,
    unreadable_during_refresh: usize,
    bad_records_in_active_journals: i64,
    undated_requests_in_index: i64,
    empty_usage_samples_excluded: i64,
    clients: BTreeMap<&'static str, ClientFacts>,
    growth_examples: Vec<Growth>,
    growth_examples_skipped_source_boundary: usize,
    startup_baselines: Vec<Startup>,
    unreadable_startup_baselines_in_index: usize,
    timing_status: &'static str,
    recordings_started_in_period: Vec<telemetry::ReviewRecording>,
}

fn growths_in_period<'a>(
    requests: &'a [Request],
    compactions: &'a [i64],
    period: Period,
) -> impl Iterator<Item = (usize, i64)> + 'a {
    requests
        .windows(2)
        .enumerate()
        .filter_map(move |(index, pair)| {
            if pair[0].usage.input == 0
                || pair[0].model.is_none()
                || pair[0].at > pair[1].at
                || !pair.iter().all(|request| period.contains(request.at))
            {
                return None;
            }
            let change = detail::request_change(Some(&pair[0]), &pair[1], None, compactions);
            change
                .delta
                .filter(|&tokens| tokens > 0 && !change.compacted && !change.model_changed)
                .map(|tokens| (index + 1, tokens))
        })
}

fn packet(
    input: ReviewInput,
    discovery: &Discovery,
    refresh: &Refresh,
    path: &Path,
    period: Period,
) -> Packet {
    let mut clients = BTreeMap::<_, ClientFacts>::new();
    let mut candidates = Vec::new();
    let mut bad_records = 0;
    for (position, (session, requests, compactions)) in input.timelines.iter().enumerate() {
        let facts = clients.entry(session.client.id()).or_default();
        facts.journals += 1;
        bad_records += session.bad_records;
        let mut session_peak = 0;
        for (index, request) in requests.iter().enumerate().filter(|(_, row)| {
            period.contains(row.at) && (row.usage.input > 0 || row.usage.output > 0)
        }) {
            facts.usage.observe(&request.usage);
            facts
                .by_model
                .entry(request.model.as_deref().unwrap_or("unknown").to_owned())
                .or_default()
                .observe(&request.usage);
            session_peak = session_peak.max(request.usage.input);
            if facts
                .peak
                .as_ref()
                .is_none_or(|peak| request.usage.input > peak.input_tokens)
            {
                facts.peak = Some(Peak {
                    session: session.key.clone(),
                    request: index + 1,
                    input_tokens: request.usage.input,
                });
            }
        }
        facts.journals_above_150k += usize::from(session_peak > PEAK_THRESHOLD);
        candidates.extend(
            growths_in_period(requests, compactions, period)
                .map(|(index, delta)| (delta, position, index)),
        );
    }
    for (client, count) in input.compactions {
        clients
            .entry(Client::from_id(&client).id())
            .or_default()
            .compaction_markers = count;
    }

    candidates.sort_by_key(|&(delta, position, index)| (std::cmp::Reverse(delta), position, index));
    let mut samples_by_client = BTreeMap::new();
    let mut sampled_journals = HashSet::new();
    let mut growth_examples = Vec::new();
    let mut growth_examples_skipped_source_boundary = 0;
    for (delta, position, index) in candidates {
        let (session, requests, compactions) = &input.timelines[position];
        let samples = samples_by_client.entry(session.client.id()).or_insert(0);
        if *samples >= GROWTH_CASES_PER_CLIENT || sampled_journals.contains(&position) {
            continue;
        }
        if session.client == Client::Claude
            && evidence::Query::new(session, requests, compactions, index)
                .is_some_and(|query| query.inspect().boundary)
        {
            growth_examples_skipped_source_boundary += 1;
            continue;
        }
        *samples += 1;
        sampled_journals.insert(position);
        let mut row = Growth {
            session: session.key.clone(),
            client: session.client,
            request: index + 1,
            reported_change: delta,
            linked_results: None,
            estimates: None,
            complete_results: None,
            visible_tool_tokens: None,
            visible_tool_tokens_by_name: BTreeMap::new(),
        };
        if let Ok(actions) = detail::collect(session, requests, compactions) {
            let linked = &actions.by_request[index];
            row.linked_results = Some(linked.len());
            row.estimates = Some(
                linked
                    .iter()
                    .filter(|output| output.estimate.is_some())
                    .count(),
            );
            row.complete_results = Some(linked.iter().filter(|output| output.complete).count());
            row.visible_tool_tokens = linked
                .iter()
                .filter_map(|output| output.estimate)
                .reduce(i64::saturating_add);
            for output in linked {
                if let Some(tokens) = output.estimate {
                    *row.visible_tool_tokens_by_name
                        .entry(output.tool.name().to_owned())
                        .or_default() += tokens;
                }
            }
        }
        growth_examples.push(row);
    }

    let (timing_status, recordings_started_in_period) =
        match telemetry::review_recordings(path, period.start_ms, period.end_ms) {
            Ok(Some(runs)) => ("available", runs),
            Ok(None) => ("missing", Vec::new()),
            Err(_) => ("unreadable", Vec::new()),
        };
    Packet {
        schema_version: 1,
        period,
        journal_roots_seen: discovery.roots_found,
        unreadable_during_refresh: refresh.unreadable,
        bad_records_in_active_journals: bad_records,
        undated_requests_in_index: input.undated_requests,
        empty_usage_samples_excluded: input.empty_usage_samples,
        clients,
        growth_examples,
        growth_examples_skipped_source_boundary,
        startup_baselines: input
            .baselines
            .into_iter()
            .filter_map(|baseline| Startup::from_baseline(baseline, period))
            .collect(),
        unreadable_startup_baselines_in_index: input.unreadable_baselines,
        timing_status,
        recordings_started_in_period,
    }
}

pub fn show(
    out: &mut dyn Write,
    index: &Index,
    path: &Path,
    discovery: &Discovery,
    refresh: &Refresh,
    args: Args,
) -> Result<()> {
    let end = args.until.unwrap_or_else(Utc::now);
    let start = end
        .checked_sub_signed(args.since)
        .context("the requested review period is too large")?;
    let period = Period {
        start_ms: start.timestamp_millis(),
        end_ms: end.timestamp_millis(),
    };
    let input = index.review_input(period.start_ms, period.end_ms)?;
    let packet = packet(input, discovery, refresh, path, period);
    if args.json {
        serde_json::to_writer_pretty(&mut *out, &packet)?;
        writeln!(out)?;
        return Ok(());
    }

    writeln!(out, "Lens · Review evidence")?;
    writeln!(
        out,
        "{}  →  {}  (end exclusive)",
        start.to_rfc3339_opts(SecondsFormat::Millis, true),
        end.to_rfc3339_opts(SecondsFormat::Millis, true)
    )?;
    writeln!(out, "\nUsage from dated requests")?;
    if packet.clients.is_empty() {
        writeln!(out, "  No usage counters in this period.")?;
    }
    for (client, facts) in &packet.clients {
        let usage = &facts.usage;
        writeln!(
            out,
            "  {}  ·  {} journals  ·  {} requests  ·  {} compaction markers",
            Client::from_id(client).name(),
            facts.journals,
            usage.requests,
            facts.compaction_markers
        )?;
        writeln!(
            out,
            "    Input {}  ·  Output {}",
            grouped(usage.input_tokens),
            grouped(usage.output_tokens)
        )?;
        if let Some(peak) = facts.peak.as_ref() {
            writeln!(
                out,
                "    Peak {}  ·  {} journals above 150K",
                grouped(peak.input_tokens),
                facts.journals_above_150k
            )?;
        }
        if usage.cache_eligible_input > 0 {
            let share = usage.cache_read_tokens as f64 * 100.0 / usage.cache_eligible_input as f64;
            writeln!(
                out,
                "    Cache read {share:.1}%  ·  {} of {} requests covered",
                usage.cache_samples, usage.requests
            )?;
        } else {
            writeln!(out, "    Cache read unavailable")?;
        }
    }
    if !packet.growth_examples.is_empty() {
        writeln!(
            out,
            "\nSelected input rises  ·  reported change and linked visible tool text"
        )?;
        for row in &packet.growth_examples {
            let tool = row.visible_tool_tokens.map_or_else(
                || "unavailable".into(),
                |tokens| format!("~{}", grouped(tokens)),
            );
            writeln!(
                out,
                "  {} #{}  ·  {}  ·  {tool}",
                label(&row.session, 64),
                row.request,
                signed(row.reported_change)
            )?;
        }
    }
    writeln!(out, "\nCoverage")?;
    if packet.empty_usage_samples_excluded > 0 {
        writeln!(
            out,
            "  {} empty usage samples excluded",
            packet.empty_usage_samples_excluded
        )?;
    }
    writeln!(
        out,
        "  {} startup baselines measured in this period",
        packet.startup_baselines.len()
    )?;
    if packet.unreadable_startup_baselines_in_index > 0 {
        writeln!(
            out,
            "  {} unreadable startup baselines in index",
            packet.unreadable_startup_baselines_in_index
        )?;
    }
    match packet.timing_status {
        "available" => {
            let runs = &packet.recordings_started_in_period;
            let native = runs.iter().filter(|run| run.events_in_period > 0).count();
            writeln!(
                out,
                "  {} recordings started  ·  {native} with native events",
                runs.len()
            )?;
        }
        status => writeln!(out, "  Timing database {status}")?,
    }
    if packet.undated_requests_in_index > 0
        || packet.unreadable_during_refresh > 0
        || packet.bad_records_in_active_journals > 0
    {
        writeln!(
            out,
            "  {} undated requests in index  ·  {} unreadable sources  ·  {} unreadable records in active journals",
            packet.undated_requests_in_index,
            packet.unreadable_during_refresh,
            packet.bad_records_in_active_journals
        )?;
    }
    writeln!(
        out,
        "\nUse $harness-supervisor for findings, proposals, and follow-up."
    )?;
    Ok(())
}
