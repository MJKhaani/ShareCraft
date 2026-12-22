//! Bounded redacted event-file diagnostics shared by desktop frontends.
use crate::manager::Phase;
use std::{
    fs,
    io::{self, Read, Write},
    path::{Path, PathBuf},
    sync::Mutex,
    time::{SystemTime, UNIX_EPOCH},
};
const MAX_BYTES: u64 = 1024 * 1024;
static LOCK: Mutex<()> = Mutex::new(());
use serde::{Deserialize, Serialize};
use std::sync::{
    atomic::{AtomicBool, AtomicU8, AtomicUsize, Ordering::Relaxed},
    mpsc, OnceLock,
};
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[repr(u8)]
pub enum Level {
    Off,
    Error,
    Warn,
    #[default]
    Info,
    Debug,
    Trace,
}
impl Level {
    pub const ALL: [Self; 6] = [
        Self::Off,
        Self::Error,
        Self::Warn,
        Self::Info,
        Self::Debug,
        Self::Trace,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::Error => "Error",
            Self::Warn => "Warn",
            Self::Info => "Info",
            Self::Debug => "Debug",
            Self::Trace => "Trace",
        }
    }
    fn allows(self, event: Event) -> bool {
        event.level() <= self
    }
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub enum Operation {
    Startup,
    Listener,
    Discovery,
    SaveSettings,
    LoadSettings,
    Instance,
    History,
    Tray,
    Receive,
    Send,
    Credentials,
    FileCheck,
    LogDirectory,
    Notification,
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub enum Fault {
    NotFound,
    PermissionDenied,
    AddressInUse,
    AddressUnavailable,
    ConnectionRefused,
    Disconnected,
    TimedOut,
    StorageFull,
    InvalidData,
    Unavailable,
    Other,
}
impl From<io::ErrorKind> for Fault {
    fn from(kind: io::ErrorKind) -> Self {
        use io::ErrorKind::*;
        match kind {
            NotFound => Self::NotFound,
            PermissionDenied => Self::PermissionDenied,
            AddrInUse => Self::AddressInUse,
            AddrNotAvailable => Self::AddressUnavailable,
            ConnectionRefused => Self::ConnectionRefused,
            ConnectionReset | BrokenPipe | UnexpectedEof | ConnectionAborted | NotConnected => {
                Self::Disconnected
            }
            TimedOut | WouldBlock => Self::TimedOut,
            StorageFull => Self::StorageFull,
            InvalidInput | InvalidData => Self::InvalidData,
            Unsupported => Self::Unavailable,
            _ => Self::Other,
        }
    }
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub enum Event {
    DesktopStarting,
    DesktopStarted,
    DesktopStartFailed,
    DesktopStopped,
    DiscoveryStarted,
    DiscoveryFinished,
    DiscoveryFailed,
    ReceiverFailed,
    SettingsSaved,
    SettingsFailed,
    NotificationSubmitted,
    NotificationFailed,
    WindowsToastError(u32),
    JobPhase(Phase),
    Failure {
        operation: Operation,
        reason: Fault,
        os_code: Option<i32>,
    },
    Transfer {
        id: u64,
        outgoing: bool,
        phase: Phase,
    },
    TransferError {
        id: u64,
        stage: Phase,
        reason: Fault,
        os_code: Option<i32>,
    },
    PeersFound(usize),
    TrayReady,
    ReceiverPaused,
    ReceiverResumed,
    DropStaged(usize),
    DropRejected,
    QueueAdded(u64),
    QueueHeld(u64, bool),
    QueuePrioritized(u64),
    QueueRemoved(u64),
    QueueDispatched(u64, u64),
    QueuePaused,
    QueueResumed,
    RetryStaged,
    LogTest,
}
impl Event {
    pub fn level(self) -> Level {
        use Event::*;
        match self {
            DesktopStartFailed
            | DiscoveryFailed
            | ReceiverFailed
            | SettingsFailed
            | WindowsToastError(_)
            | NotificationFailed
            | Failure { .. }
            | TransferError { .. }
            | JobPhase(Phase::Failed)
            | Transfer {
                phase: Phase::Failed,
                ..
            } => Level::Error,
            DropRejected
            | JobPhase(Phase::Declined)
            | Transfer {
                phase: Phase::Declined,
                ..
            } => Level::Warn,
            DiscoveryStarted | DiscoveryFinished | SettingsSaved => Level::Trace,
            DropStaged(_)
            | QueueAdded(_)
            | QueueRemoved(_)
            | QueueDispatched(_, _)
            | QueueHeld(_, _)
            | QueuePrioritized(_)
            | NotificationSubmitted
            | PeersFound(_) => Level::Debug,
            Transfer { phase, .. } | JobPhase(phase) if !phase.terminal() => Level::Debug,
            _ => Level::Info,
        }
    }
}
pub fn failure(operation: Operation, e: &io::Error) {
    record(Event::Failure {
        operation,
        reason: e.kind().into(),
        os_code: e.raw_os_error(),
    });
}
type Sink = fn(Level, &str) -> bool;
static SINK: OnceLock<Sink> = OnceLock::new();
static LEVEL: AtomicU8 = AtomicU8::new(Level::Off as u8);
static NATIVE: AtomicBool = AtomicBool::new(false);
static DROPPED: AtomicUsize = AtomicUsize::new(0);
static FILE_ERRORS: AtomicUsize = AtomicUsize::new(0);
static OS_ERRORS: AtomicUsize = AtomicUsize::new(0);
static RECENT: Mutex<std::collections::VecDeque<(Level, String)>> =
    Mutex::new(std::collections::VecDeque::new());
pub fn configure(level: Level, native: bool, sink: Sink) {
    let _ = SINK.set(sink);
    NATIVE.store(native, Relaxed);
    LEVEL.store(level as u8, Relaxed);
}
pub fn status() -> String {
    format!(
        "Dropped {} · File errors {} · OS errors {}",
        DROPPED.load(Relaxed),
        FILE_ERRORS.load(Relaxed),
        OS_ERRORS.load(Relaxed)
    )
}
pub fn recent() -> Vec<String> {
    recent_filtered(Level::Trace, 8)
}
/// Filter the in-memory view independently of the configured recording level.
pub fn recent_filtered(level: Level, limit: usize) -> Vec<String> {
    select_recent(&RECENT.lock().unwrap(), level, limit)
}
fn select_recent(
    lines: &std::collections::VecDeque<(Level, String)>,
    level: Level,
    limit: usize,
) -> Vec<String> {
    lines
        .iter()
        .rev()
        .filter(|(severity, _)| *severity <= level)
        .take(limit.min(128))
        .map(|(_, line)| line.clone())
        .collect()
}
fn timestamp() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}
fn code_label(code: Option<i32>) -> String {
    code.map(|c| format!(" (OS {c})")).unwrap_or_default()
}
fn describe(ts: u64, event: Event) -> String {
    let detail = match event {
        Event::WindowsToastError(code) => format!("Windows toast failed (HRESULT 0x{code:08X})"),
        Event::Transfer {
            id,
            outgoing,
            phase,
        } => format!(
            "{} #{id} · {phase:?}",
            if outgoing { "Send" } else { "Receive" }
        ),
        Event::TransferError {
            id,
            stage,
            reason,
            os_code,
        } => format!("Job #{id} · {stage:?} · {reason:?}{}", code_label(os_code)),
        Event::Failure {
            operation,
            reason,
            os_code,
        } => format!("{operation:?} · {reason:?}{}", code_label(os_code)),
        Event::DropStaged(n) => format!("Drop · {n} new items"),
        Event::DropRejected => "Drop rejected · check recipient, path or selection limits".into(),
        Event::QueueAdded(id) => format!("Queued #{id}"),
        Event::QueueRemoved(id) => format!("Removed queued #{id}"),
        Event::QueueHeld(id, held) => {
            format!("Queue #{id} · {}", if held { "held" } else { "released" })
        }
        Event::QueuePrioritized(id) => format!("Moved queued #{id} to front"),
        Event::QueueDispatched(id, job) => format!("Queue #{id} started job #{job}"),
        Event::PeersFound(n) => format!("Discovery · {n} devices"),
        _ => format!("{event:?}"),
    };
    format!("{ts} {} {detail}", event.level().label())
}
enum Message {
    Write(u64, Event, bool),
    Flush(mpsc::Sender<()>),
}
static QUEUE: OnceLock<mpsc::SyncSender<Message>> = OnceLock::new();
fn queue() -> &'static mpsc::SyncSender<Message> {
    QUEUE.get_or_init(|| {
        let (tx, rx) = mpsc::sync_channel(256);
        let _ = std::thread::Builder::new()
            .name("sharecraft-log".into())
            .spawn(move || {
                while let Ok(msg) = rx.recv() {
                    match msg {
                        Message::Flush(reply) => {
                            let _ = reply.send(());
                        }
                        Message::Write(ts, event, native) => {
                            let line = describe(ts, event);
                            {
                                let mut recent = RECENT.lock().unwrap();
                                if recent.len() == 128 {
                                    recent.pop_front();
                                }
                                recent.push_back((event.level(), line.clone()));
                            }
                            if directory().and_then(|p| record_at(&p, ts, event)).is_err() {
                                FILE_ERRORS.fetch_add(1, Relaxed);
                            }
                            if native && SINK.get().is_some_and(|sink| !sink(event.level(), &line))
                            {
                                OS_ERRORS.fetch_add(1, Relaxed);
                            }
                        }
                    }
                }
            });
        tx
    })
}
pub fn record(event: Event) {
    if !Level::ALL[LEVEL.load(Relaxed) as usize].allows(event) {
        return;
    }
    if queue()
        .try_send(Message::Write(timestamp(), event, NATIVE.load(Relaxed)))
        .is_err()
    {
        DROPPED.fetch_add(1, Relaxed);
    }
}
pub fn flush() {
    if let Some(q) = QUEUE.get() {
        let (tx, rx) = mpsc::channel();
        if q.try_send(Message::Flush(tx)).is_ok() {
            let _ = rx.recv_timeout(std::time::Duration::from_millis(300));
        }
    }
}
pub fn directory() -> io::Result<PathBuf> {
    if let Some(p) = std::env::var_os("SHARECRAFT_LOG_DIR").filter(|v| !v.is_empty()) {
        return Ok(p.into());
    }
    let home = || {
        std::env::var_os("HOME")
            .map(PathBuf::from)
            .ok_or_else(|| io::Error::other("HOME unavailable; set SHARECRAFT_LOG_DIR"))
    };
    if cfg!(windows) {
        Ok(std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .ok_or_else(|| io::Error::other("LOCALAPPDATA unavailable"))?
            .join("ShareCraft/Logs"))
    } else if cfg!(target_os = "macos") {
        Ok(home()?.join("Library/Logs/ShareCraft"))
    } else {
        Ok(std::env::var_os("XDG_STATE_HOME")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .map(Ok)
            .unwrap_or_else(|| home().map(|p| p.join(".local/state")))?
            .join("sharecraft/logs"))
    }
}
fn check_file(p: &Path) -> io::Result<Option<u64>> {
    match fs::symlink_metadata(p) {
        Ok(m) if m.is_file() && !m.file_type().is_symlink() => Ok(Some(m.len())),
        Ok(_) => Err(io::Error::other("diagnostic path is not a regular file")),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}
fn record_at(dir: &Path, ts: u64, event: Event) -> io::Result<()> {
    let _guard = LOCK
        .lock()
        .map_err(|_| io::Error::other("diagnostic lock poisoned"))?;
    fs::create_dir_all(dir)?;
    let path = dir.join("desktop.log");
    if check_file(&path)?.is_some_and(|n| n >= MAX_BYTES) {
        let old = dir.join("desktop.log.1");
        if check_file(&old)?.is_some() {
            fs::remove_file(&old)?;
        }
        fs::rename(&path, &old)?;
    }
    let mut opts = fs::OpenOptions::new();
    opts.create(true).append(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let mut file = opts.open(path)?;
    // Closed typed events only. Never write arbitrary error strings.
    writeln!(
        file,
        "{ts} {} {}",
        event.level().label(),
        serde_json::to_string(&event)?
    )
}
fn tail_at(dir: &Path) -> io::Result<String> {
    let _guard = LOCK
        .lock()
        .map_err(|_| io::Error::other("diagnostic lock poisoned"))?;
    let path = dir.join("desktop.log");
    let Some(len) = check_file(&path)? else {
        return Ok(String::new());
    };
    if len > MAX_BYTES + 256 {
        return Err(io::Error::other("diagnostic file exceeds read limit"));
    }
    let mut data = Vec::new();
    fs::File::open(path)?
        .take(MAX_BYTES + 257)
        .read_to_end(&mut data)?;
    if data.len() as u64 > MAX_BYTES + 256 {
        return Err(io::Error::other("diagnostic file grew beyond limit"));
    }
    let text = String::from_utf8_lossy(&data);
    // Only export recognized records, even if a local file was edited.
    let allowed = [
        "DesktopStarting",
        "DesktopStarted",
        "DesktopStartFailed",
        "DesktopStopped",
        "DiscoveryStarted",
        "DiscoveryFinished",
        "DiscoveryFailed",
        "ReceiverFailed",
        "SettingsSaved",
        "SettingsFailed",
        "NotificationSubmitted",
        "NotificationFailed",
        "JobPhase(Connecting)",
        "JobPhase(Handshake)",
        "JobPhase(Verify)",
        "JobPhase(AwaitingApproval)",
        "JobPhase(AwaitingPeer)",
        "JobPhase(Transferring)",
        "JobPhase(Completed)",
        "JobPhase(Failed)",
        "JobPhase(Cancelled)",
        "JobPhase(Declined)",
    ];
    let mut lines: Vec<_> = text
        .lines()
        .rev()
        .filter_map(|line| {
            let (ts, raw) = line.split_once(' ')?;
            let ts = ts.parse::<u64>().ok()?;
            if allowed.contains(&raw) {
                return Some(format!("{ts} {raw}"));
            }
            let (level, json) = raw.split_once(' ')?;
            let event: Event = serde_json::from_str(json).ok()?;
            (level == event.level().label()).then(|| describe(ts, event))
        })
        .take(100)
        .collect();
    lines.reverse();
    Ok(lines.join("\n"))
}
pub fn tail() -> io::Result<String> {
    tail_at(&directory()?)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn viewer_filters_before_limiting_and_keeps_newest_first() {
        let lines = [
            (Level::Error, "failed".into()),
            (Level::Warn, "declined".into()),
            (Level::Info, "ready".into()),
        ]
        .into();
        assert_eq!(
            select_recent(&lines, Level::Warn, 2),
            ["declined", "failed"]
        );
        assert_eq!(select_recent(&lines, Level::Error, 1), ["failed"]);
        assert!(select_recent(&lines, Level::Off, 10).is_empty());
        assert_eq!(Event::DropRejected.level(), Level::Warn);
        assert!(describe(1, Event::QueueDispatched(3, 42)).contains("Queue #3 started job #42"));
    }
    #[test]
    fn thresholds_and_safe_error_details() {
        let event = Event::Failure {
            operation: Operation::Listener,
            reason: io::ErrorKind::AddrInUse.into(),
            os_code: Some(10048),
        };
        assert!(!Level::Off.allows(event));
        assert!(Level::Error.allows(event));
        assert!(!Level::Warn.allows(Event::DesktopStarted));
        assert!(!Level::Info.allows(Event::PeersFound(2)));
        assert!(Level::Debug.allows(Event::PeersFound(2)));
        assert!(!Level::Debug.allows(Event::SettingsSaved));
        assert!(Level::Trace.allows(Event::SettingsSaved));
        let dir = tempfile::tempdir().unwrap();
        record_at(dir.path(), 1, event).unwrap();
        let t = tail_at(dir.path()).unwrap();
        assert!(t.contains("AddressInUse") && t.contains("10048"));
    }
    #[test]
    fn diagnostic_filter_and_rotation() {
        let dir = tempfile::tempdir().unwrap();
        record_at(dir.path(), 123, Event::DesktopStarted).unwrap();
        let path = dir.path().join("desktop.log");
        let mut file = fs::OpenOptions::new().append(true).open(&path).unwrap();
        writeln!(file, "123 private-path-secret").unwrap();
        drop(file);
        let t = tail_at(dir.path()).unwrap();
        assert!(t.contains("DesktopStarted"));
        assert!(!t.contains("private-path-secret"));
        fs::write(&path, vec![b'x'; MAX_BYTES as usize]).unwrap();
        record_at(dir.path(), 123, Event::DesktopStopped).unwrap();
        assert!(dir.path().join("desktop.log.1").exists());
        assert!(tail_at(dir.path()).unwrap().contains("DesktopStopped"));
    }
}
