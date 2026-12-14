use crate::backend::LogLevel;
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

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct Display {
    pub wrap: bool,
    pub colors: bool,
}

impl Default for Display {
    fn default() -> Self {
        Self {
            wrap: true,
            colors: true,
        }
    }
}

#[derive(Default)]
struct Log {
    lines: VecDeque<(String, LogLevel)>,
    display: Display,
    bytes: usize,
    revision: u64,
    launch_revision: u64,
    cleared: bool,
    paused: bool,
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

pub(crate) fn begin(instance: &Path, editor_open: bool) {
    let buffer = open(instance);
    let mut log = buffer.lock().unwrap();
    let revision = REVISION.fetch_add(1, Ordering::Relaxed);
    *log = Log {
        display: log.display,
        paused: editor_open && log.paused,
        revision,
        launch_revision: revision,
        ..Log::default()
    };
}

pub(crate) fn set_limits(instance: &Path, config: &str) {
    open(instance).lock().unwrap().limits = Limits::from_config(config);
}

pub(crate) fn display(instance: &Path) -> Display {
    buffer(instance)
        .map(|log| log.lock().unwrap().display)
        .unwrap_or_default()
}

pub(crate) fn set_display(instance: &Path, display: Display) {
    open(instance).lock().unwrap().display = display;
}

pub(crate) fn set_paused(instance: &Path, paused: bool) {
    let buffer = open(instance);
    let mut log = buffer.lock().unwrap();
    if log.paused != paused {
        log.paused = paused;
        log.revision = REVISION.fetch_add(1, Ordering::Relaxed);
    }
}

pub(crate) fn backend_line(instance: &Path, message: &str, level: LogLevel) {
    let buffer = open(instance);
    let mut log = buffer.lock().unwrap();
    for line in message.lines() {
        append(&mut log, line, level);
    }
}

pub(crate) fn report(instance: &Path, message: &str) {
    let message = format!("[Launcher] {message}");
    backend_line(instance, &message, LogLevel::Launcher);
}

fn append(log: &mut Log, line: &str, mut level: LogLevel) {
    if log.paused || log.stopped {
        return;
    }
    let mut line = if line.len() > MAX_LINE {
        level = LogLevel::Warning;
        "[An overlong console line was omitted.]\n".into()
    } else {
        line.to_owned()
    };
    if !line.ends_with('\n') {
        line.push('\n');
    }
    let max_lines = log.limits.lines;
    if log.limits.stop_on_overflow
        && (log.lines.len() + 1 >= max_lines || log.bytes + line.len() + OVERFLOW.len() > MAX_BYTES)
    {
        line = OVERFLOW.to_owned();
        level = LogLevel::Warning;
        log.stopped = true;
    }
    log.bytes += line.len();
    log.lines.push_back((line, level));
    while log.bytes > MAX_BYTES || log.lines.len() > max_lines {
        if let Some((old, _)) = log.lines.pop_front() {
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

pub(crate) struct Snapshot {
    pub revision: u64,
    pub launch_revision: u64,
    pub text: String,
    pub levels: Vec<LogLevel>,
    pub display: Display,
    pub show_saved_log: bool,
    pub paused: bool,
}

pub(crate) fn snapshot_changed(instance: &Path, previous: Option<u64>) -> Option<Snapshot> {
    let buffer = buffer(instance)?;
    let log = buffer.lock().unwrap();
    if previous == Some(log.revision) {
        return None;
    }
    let mut text = String::with_capacity(log.bytes);
    let mut levels = Vec::with_capacity(log.lines.len());
    for (line, level) in &log.lines {
        text.push_str(line);
        levels.push(*level);
    }
    Some(Snapshot {
        revision: log.revision,
        launch_revision: log.launch_revision,
        text,
        levels,
        display: log.display,
        show_saved_log: log.launch_revision == 0 && !log.cleared && log.lines.is_empty(),
        paused: log.paused,
    })
}

pub(crate) fn clear(instance: &Path, launch_revision: u64) -> bool {
    let buffer = open(instance);
    let mut log = buffer.lock().unwrap();
    if log.launch_revision != launch_revision {
        return false;
    }
    log.lines.clear();
    log.bytes = 0;
    log.stopped = false;
    log.cleared = true;
    log.revision = REVISION.fetch_add(1, Ordering::Relaxed);
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pause_discards_lines_and_follow_keeps_only_pre_pause_and_new_lines() {
        let instance = Path::new("console-pause-test");
        begin(instance, false);
        backend_line(instance, "before pause", LogLevel::Info);
        set_paused(instance, true);
        let paused = snapshot_changed(instance, None).unwrap();
        assert!(paused.paused);
        assert_eq!(paused.text, "before pause\n");

        backend_line(instance, "discarded game output", LogLevel::Info);
        report(instance, "discarded launcher output");
        assert!(snapshot_changed(instance, Some(paused.revision)).is_none());
        let reopened = snapshot_changed(instance, None).unwrap();
        assert!(reopened.paused);
        assert_eq!(reopened.text, paused.text);

        set_paused(instance, false);
        let following = snapshot_changed(instance, Some(paused.revision)).unwrap();
        assert!(!following.paused);
        assert_eq!(following.text, "before pause\n");
        backend_line(instance, "after follow", LogLevel::Launcher);
        let updated = snapshot_changed(instance, Some(following.revision)).unwrap();
        assert_eq!(updated.text, "before pause\nafter follow\n");
        assert_eq!(updated.levels, [LogLevel::Info, LogLevel::Launcher]);
    }

    #[test]
    fn clear_suppresses_saved_fallback_and_preserves_live_pause() {
        let instance = Path::new("console-clear-test");
        assert!(clear(instance, 0));
        let saved_cleared = snapshot_changed(instance, None).unwrap();
        assert!(!saved_cleared.show_saved_log);
        assert!(saved_cleared.text.is_empty());

        begin(instance, false);
        backend_line(instance, "before clear", LogLevel::Info);
        set_paused(instance, true);
        let before_clear = snapshot_changed(instance, None).unwrap();
        assert!(clear(instance, before_clear.launch_revision));
        backend_line(instance, "discarded after clear", LogLevel::Warning);
        let cleared = snapshot_changed(instance, None).unwrap();
        assert!(cleared.paused);
        assert!(!cleared.show_saved_log);
        assert!(cleared.text.is_empty());

        set_paused(instance, false);
        backend_line(instance, "after follow", LogLevel::Launcher);
        let resumed = snapshot_changed(instance, Some(cleared.revision)).unwrap();
        assert_eq!(resumed.text, "after follow\n");
    }

    #[test]
    fn replacement_launch_carries_pause_only_while_editor_is_open() {
        let instance = Path::new("console-launch-test");
        let display = Display {
            wrap: false,
            colors: false,
        };
        set_display(instance, display);
        begin(instance, false);
        backend_line(instance, "old launch", LogLevel::Launcher);
        set_paused(instance, true);
        let old = snapshot_changed(instance, None).unwrap();

        begin(instance, true);
        backend_line(instance, "discarded replacement output", LogLevel::Launcher);
        let open_editor = snapshot_changed(instance, Some(old.revision)).unwrap();
        assert!(open_editor.paused);
        assert!(open_editor.text.is_empty());
        assert!(!open_editor.show_saved_log);

        begin(instance, false);
        backend_line(instance, "new launch", LogLevel::Launcher);
        assert!(!clear(instance, old.launch_revision));
        let next = snapshot_changed(instance, Some(open_editor.revision)).unwrap();
        assert!(!next.paused);
        assert_eq!(next.text, "new launch\n");
        assert!(next.display == display);
    }
}
