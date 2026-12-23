//! Figures that need a whole journal: iterations, calls, failures and the
//! input by destination. They come from the same story as the session view, in
//! the same 15-minute slots as Home, and only numbers are stored.

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError, mpsc};

use serde_json::{Value, json};

use crate::home::SLOT_MS;
use crate::index::Timeline;
use crate::story::{CLASSES, Story};

/// Changes when the meaning of a stored figure changes, so that old and new
/// figures never meet on one page.
pub const VERSION: u32 = 2;
const WORKERS: usize = 4;
/// Journals handed to the workers at a time. Work stops soon after the page
/// stops asking.
pub const QUEUE: usize = 48;
/// A journal that keeps changing is given up after this many reads.
pub const ATTEMPTS: u32 = 3;

/// Row fields after the slot start; `split` and `to` hold one number per
/// class of `story::CLASS_IDS`.
pub const FIELDS: [&str; 4] = ["its", "calls", "failed", "judged"];

/// `{calls: whether the log records calls, price: [USD, its input,
/// incomplete], rows: [[slot, …FIELDS, …split, …to]]}`
pub fn figures(story: &Story, times: &[i64]) -> Value {
    const HEAD: usize = FIELDS.len();
    let mut slots = BTreeMap::<i64, [i64; HEAD + 2 * CLASSES]>::new();
    let slot = |request: usize| times[request].div_euclid(SLOT_MS) * SLOT_MS;
    let empty = [0; HEAD + 2 * CLASSES];
    for (request, split) in story.splits.iter().enumerate() {
        let row = slots.entry(slot(request)).or_insert(empty);
        for (class, tokens) in split.iter().enumerate() {
            row[HEAD + class] += tokens;
        }
    }
    for iteration in &story.iterations {
        slots.entry(slot(iteration.from)).or_insert(empty)[0] += 1;
    }
    for call in &story.calls {
        let row = slots.entry(slot(call.request)).or_insert(empty);
        row[1] += 1;
        row[2] += i64::from(call.failed == Some(true));
        row[3] += i64::from(call.failed.is_some());
        row[HEAD + CLASSES + call.to] += 1;
    }
    let rows: Vec<Vec<i64>> = slots
        .into_iter()
        .map(|(start, row)| std::iter::once(start).chain(row).collect())
        .collect();
    let price = story
        .price
        .map(|price| json!([price.usd, price.input, price.incomplete]));
    json!({ "calls": story.records_calls, "price": price, "rows": rows })
}

struct Job {
    revision: String,
    timeline: Timeline,
    codex: PathBuf,
}

pub struct Done {
    pub session: String,
    pub revision: String,
    /// `None` when the journal could not be read.
    pub figures: Option<Value>,
    /// The journal changed during the read and is worth another try.
    pub changed: bool,
}

/// Reads journals on a few threads while the page is being served.
pub struct Reader {
    queue: Arc<Mutex<VecDeque<Job>>>,
    sender: mpsc::Sender<Done>,
    results: mpsc::Receiver<Done>,
    running: HashSet<String>,
    pub attempts: HashMap<String, u32>,
}

impl Reader {
    pub fn new() -> Self {
        let (sender, results) = mpsc::channel();
        Self {
            queue: Arc::default(),
            sender,
            results,
            running: HashSet::new(),
            attempts: HashMap::new(),
        }
    }

    pub fn busy(&self) -> usize {
        self.running.len()
    }

    pub fn has(&self, session: &str) -> bool {
        self.running.contains(session)
    }

    /// Queues journals and starts the threads that read them. A thread ends
    /// when the queue is empty.
    pub fn add(&mut self, codex: &Path, jobs: Vec<(String, Timeline)>) {
        {
            let mut queue = self.queue.lock().unwrap_or_else(PoisonError::into_inner);
            for (revision, timeline) in jobs {
                self.running.insert(timeline.0.key.clone());
                queue.push_back(Job {
                    revision,
                    timeline,
                    codex: codex.to_owned(),
                });
            }
        }
        // The queue holds the count of live threads: every one of them owns a
        // clone of it.
        for _ in Arc::strong_count(&self.queue) - 1..self.running.len().min(WORKERS) {
            let (queue, sender) = (Arc::clone(&self.queue), self.sender.clone());
            std::thread::spawn(move || {
                loop {
                    let job = queue
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .pop_front();
                    let Some(job) = job else { break };
                    if sender.send(read(job)).is_err() {
                        break;
                    }
                }
            });
        }
    }

    pub fn take(&mut self) -> Vec<Done> {
        let done: Vec<Done> = self.results.try_iter().collect();
        for done in &done {
            self.running.remove(&done.session);
        }
        done
    }
}

fn read(job: Job) -> Done {
    let (session, requests, compactions) = job.timeline;
    let key = session.key.clone();
    let times = crate::home::times(&requests, session.started);
    // A malformed journal must not take the reading thread down.
    let story = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        crate::web::tell(&job.codex, &session, requests, &compactions)
    }));
    let changed = matches!(&story, Ok(Err(error)) if error.chain().any(|cause| {
        cause
            .downcast_ref::<std::io::Error>()
            .is_some_and(|error| error.kind() == std::io::ErrorKind::Interrupted)
    }));
    Done {
        session: key,
        revision: job.revision,
        figures: story.ok().and_then(Result::ok).map(|s| figures(&s, &times)),
        changed,
    }
}
