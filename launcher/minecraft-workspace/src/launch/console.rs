use std::{
    collections::VecDeque,
    path::{Path, PathBuf},
    sync::{
        Arc, LazyLock, Mutex,
        atomic::{AtomicU64, Ordering},
    },
};

const MAX_BYTES: usize = 8 * 1024 * 1024;
const MAX_LINE: usize = 32 * 1024;
const MAX_INSTANCES: usize = 24;
const OVERFLOW: &str =
    "[The console limit was reached. Minecraft is still writing to its log files.]\n";

#[derive(Clone, Copy)]
struct Limits {
    lines: usize,
    stop_on_overflow: bool,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            lines: 100_000,
            stop_on_overflow: true,
        }
    }
}

impl Limits {
    fn from_config(config: &str) -> Self {
        let defaults = Self::default();
        Self {
            lines: crate::client::setting(config, "ConsoleMaxLines")
                .and_then(|lines| lines.parse().ok())
                .filter(|lines| (10_000..=1_000_000).contains(lines))
                .unwrap_or(defaults.lines),
            stop_on_overflow: crate::client::setting(config, "ConsoleOverflowStop")
                .map_or(defaults.stop_on_overflow, |value| {
                    !value.eq_ignore_ascii_case("false") && value != "0"
                }),
        }
    }
}

#[derive(Default)]
struct Log {
    lines: VecDeque<String>,
    bytes: usize,
    revision: u64,
    limits: Limits,
    stopped: bool,
}

type Buffer = Arc<Mutex<Log>>;
static LOGS: LazyLock<Mutex<VecDeque<(PathBuf, Buffer)>>> =
    LazyLock::new(|| Mutex::new(VecDeque::new()));
static REVISION: AtomicU64 = AtomicU64::new(1);

fn open(instance: &Path) -> Buffer {
    let mut logs = LOGS.lock().unwrap();
    let log = logs
        .iter()
        .position(|(path, _)| path == instance)
        .and_then(|index| logs.remove(index))
        .unwrap_or_else(|| (instance.to_owned(), Arc::new(Mutex::new(Log::default()))));
    let buffer = Arc::clone(&log.1);
    logs.push_back(log);
    if logs.len() > MAX_INSTANCES {
        logs.pop_front();
    }
    buffer
}

pub(crate) fn begin(instance: &Path) {
    let buffer = Arc::new(Mutex::new(Log {
        revision: REVISION.fetch_add(1, Ordering::Relaxed),
        ..Log::default()
    }));
    let mut logs = LOGS.lock().unwrap();
    logs.retain(|(path, _)| path != instance);
    logs.push_back((instance.to_owned(), buffer));
    if logs.len() > MAX_INSTANCES {
        logs.pop_front();
    }
}

pub(crate) fn set_limits(instance: &Path, config: &str) {
    open(instance).lock().unwrap().limits = Limits::from_config(config);
}

pub(crate) fn backend_line(instance: &Path, message: &str) {
    for line in message.lines() {
        append(&open(instance), line.as_bytes(), line.len() > MAX_LINE);
    }
}

pub(crate) fn report(instance: &Path, message: &str) {
    let message = format!("[Launcher] {message}");
    append(
        &open(instance),
        message.as_bytes(),
        message.len() > MAX_LINE,
    );
}

fn append(log: &Buffer, line: &[u8], truncate: bool) {
    let mut line = if truncate {
        "[An overlong console line was omitted.]\n".into()
    } else {
        String::from_utf8_lossy(line).into_owned()
    };
    if !line.ends_with('\n') {
        line.push('\n');
    }
    let mut log = log.lock().unwrap();
    if log.stopped {
        return;
    }
    let max_lines = log.limits.lines;
    if log.limits.stop_on_overflow
        && (log.lines.len() + 1 >= max_lines || log.bytes + line.len() + OVERFLOW.len() > MAX_BYTES)
    {
        line = OVERFLOW.to_owned();
        log.stopped = true;
    }
    log.bytes += line.len();
    log.lines.push_back(line);
    while log.bytes > MAX_BYTES || log.lines.len() > max_lines {
        if let Some(old) = log.lines.pop_front() {
            log.bytes -= old.len();
        }
    }
    log.revision = REVISION.fetch_add(1, Ordering::Relaxed);
}

fn buffer(instance: &Path) -> Option<Buffer> {
    LOGS.lock()
        .unwrap()
        .iter()
        .find_map(|(path, log)| (path == instance).then(|| Arc::clone(log)))
}

pub(crate) fn snapshot_changed(instance: &Path, previous: Option<u64>) -> Option<(u64, String)> {
    let buffer = buffer(instance)?;
    let log = buffer.lock().unwrap();
    (previous != Some(log.revision))
        .then(|| (log.revision, log.lines.iter().map(String::as_str).collect()))
}

pub(crate) fn clear(instance: &Path) {
    if let Some(buffer) = buffer(instance) {
        let mut log = buffer.lock().unwrap();
        log.lines.clear();
        log.bytes = 0;
        log.stopped = false;
        log.revision = REVISION.fetch_add(1, Ordering::Relaxed);
    }
}
