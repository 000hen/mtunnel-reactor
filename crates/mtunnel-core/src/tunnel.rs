use std::{
    collections::VecDeque,
    io::{self, BufRead, BufReader, Read, Write},
    path::PathBuf,
    process::{Child, ChildStdin, Command, Stdio},
    sync::{Arc, Condvar, Mutex, MutexGuard},
    thread,
    time::Duration,
};

#[cfg(windows)]
use std::os::windows::process::CommandExt;

use thiserror::Error;

use crate::{
    config::{ConfigurationError, TunnelConfiguration},
    diagnostics::{self, Level},
    protocol::{self, Event},
    status::Status,
};

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// With diagnostics on the backend can narrate thousands of lines; older ones are dropped.
pub const MAX_LOG_LINES: usize = 5000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Host,
    Client,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Channel {
    App,
    StdOut,
    StdErr,
    StdIn,
}

impl Channel {
    pub fn name(self) -> &'static str {
        match self {
            Self::App => "App",
            Self::StdOut => "StdOut",
            Self::StdErr => "StdErr",
            Self::StdIn => "StdIn",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LogLine {
    pub sequence: u64,
    pub time: String,
    pub channel: Channel,
    pub level: Level,
    /// A rendered sentence, never raw JSON.
    pub text: String,
    pub detail: Option<String>,
    pub raw: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Session {
    pub id: String,
    pub port: Option<u16>,
    pub addr: Option<String>,
    pub tier: Option<String>,
}

/// The UI-facing state at one revision.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Snapshot {
    pub revision: u64,
    pub running: bool,
    pub role: Option<Role>,
    pub token: String,
    pub sessions: Vec<Session>,
    pub status: Status,
    pub log_viewer_open: bool,
}

#[derive(Debug, Error)]
pub enum StartError {
    #[error("The tunnel is already running.")]
    AlreadyRunning,
    #[error(transparent)]
    Configuration(#[from] ConfigurationError),
    #[error("Could not start the tunnel: {0}")]
    Io(#[from] io::Error),
}

/// Owns the backend process and everything its streams report.
///
/// Reader threads mutate the state and bump the revision; UI components block on
/// [`Tunnel::wait_for_change`] off the UI thread and then read a [`Snapshot`].
#[derive(Clone)]
pub struct Tunnel {
    shared: Arc<Shared>,
}

impl PartialEq for Tunnel {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.shared, &other.shared)
    }
}

struct Shared {
    executable: PathBuf,
    state: Mutex<State>,
    changed: Condvar,
}

#[derive(Default)]
struct State {
    snapshot: Snapshot,
    child: Option<Child>,
    stdin: Option<ChildStdin>,
    log: VecDeque<LogLine>,
    next_sequence: u64,
}

impl Tunnel {
    pub fn new(executable: PathBuf) -> Self {
        Self {
            shared: Arc::new(Shared {
                executable,
                state: Mutex::default(),
                changed: Condvar::new(),
            }),
        }
    }

    pub fn start_host(
        &self,
        port: u16,
        network: &str,
        configuration: &TunnelConfiguration,
    ) -> Result<(), StartError> {
        self.start(Role::Host, configuration.host_arguments(port, network)?)
    }

    pub fn start_client(
        &self,
        token: &str,
        port: u16,
        configuration: &TunnelConfiguration,
    ) -> Result<(), StartError> {
        self.start(Role::Client, configuration.client_arguments(token, port)?)
    }

    fn start(&self, role: Role, arguments: Vec<String>) -> Result<(), StartError> {
        let mut state = self.lock();
        if state.snapshot.running {
            return Err(StartError::AlreadyRunning);
        }

        state.push_log(
            Channel::App,
            Level::Info,
            format!("Starting tunnel: {}", describe_arguments(&arguments)),
            None,
        );

        let mut command = Command::new(&self.shared.executable);
        command
            .args(&arguments)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        #[cfg(windows)]
        command.creation_flags(CREATE_NO_WINDOW);

        let mut child = match command.spawn() {
            Ok(child) => child,
            Err(error) => {
                state.push_log(Channel::App, Level::Error, error.to_string(), None);
                self.publish(state);
                return Err(error.into());
            }
        };

        let stdout = child.stdout.take().expect("stdout is piped");
        let stderr = child.stderr.take().expect("stderr is piped");

        let snapshot = &mut state.snapshot;
        snapshot.running = true;
        snapshot.role = Some(role);
        snapshot.token.clear();
        snapshot.sessions.clear();
        snapshot.status.reset();
        state.stdin = child.stdin.take();
        state.child = Some(child);
        self.publish(state);

        let tunnel = self.clone();
        thread::spawn(move || {
            read_lines(stdout, |line| {
                tunnel.update(|state| state.handle_stdout(line))
            });
            tunnel.finish();
        });

        let tunnel = self.clone();
        thread::spawn(move || {
            read_lines(stderr, |line| {
                tunnel.update(|state| state.handle_stderr(line))
            });
        });

        Ok(())
    }

    /// Runs once stdout closes. The process may outlive its stdout, so the child stays in the
    /// state (and killable) until it has actually exited.
    fn finish(&self) {
        let exit = loop {
            let polled = match self.lock().child.as_mut() {
                Some(child) => child.try_wait().transpose(),
                None => None,
            };
            if let Some(exit) = polled {
                break exit;
            }
            thread::sleep(Duration::from_millis(100));
        };

        self.update(|state| {
            state.child = None;
            state.stdin = None;
            state.snapshot.running = false;
            state.snapshot.status.mark_stopped();
            let text = match exit {
                Ok(status) if !status.success() => format!("The tunnel has stopped ({status})."),
                Ok(_) => "The tunnel has stopped.".to_owned(),
                Err(error) => {
                    format!("The tunnel has stopped; its exit status is unknown: {error}")
                }
            };
            state.push_log(Channel::App, Level::Info, text, None);
        });
    }

    /// Asks the backend to close every session and exit.
    pub fn shutdown(&self) {
        self.send(protocol::Command::Shutdown);
    }

    pub fn disconnect(&self, session_id: &str) {
        self.send(protocol::Command::Disconnect { session_id });
    }

    pub fn kill(&self) {
        self.update(|state| {
            let Some(child) = state.child.as_mut() else {
                return;
            };
            let (level, text) = match child.kill() {
                Ok(()) => (Level::Info, "Stopping the tunnel…".to_owned()),
                Err(error) => (Level::Error, format!("Could not stop the tunnel: {error}")),
            };
            state.push_log(Channel::App, level, text, None);
        });
    }

    fn send(&self, command: protocol::Command<'_>) {
        let json = protocol::encode(&command);
        self.update(|state| {
            let Some(stdin) = state.stdin.as_mut() else {
                state.push_log(
                    Channel::App,
                    Level::Warn,
                    "The tunnel is not running.".to_owned(),
                    None,
                );
                return;
            };

            match writeln!(stdin, "{json}").and_then(|()| stdin.flush()) {
                Ok(()) => state.push_log_raw(Channel::StdIn, Level::Info, json.clone(), None, json),
                Err(error) => state.push_log(
                    Channel::App,
                    Level::Error,
                    format!("Could not reach the tunnel: {error}"),
                    None,
                ),
            }
        });
    }

    pub fn snapshot(&self) -> Snapshot {
        self.lock().snapshot.clone()
    }

    pub fn log_after(&self, sequence: Option<u64>) -> Vec<LogLine> {
        let state = self.lock();
        let start = sequence.map_or(0, |sequence| {
            state.log.partition_point(|line| line.sequence <= sequence)
        });
        state.log.range(start..).cloned().collect()
    }

    pub fn set_log_viewer_open(&self, open: bool) {
        self.update(|state| state.snapshot.log_viewer_open = open);
    }

    /// Blocks until the revision differs from `revision` or `timeout` elapses.
    pub fn wait_for_change(&self, revision: u64, timeout: Duration) -> Option<u64> {
        let state = self.lock();
        let (state, _) = self
            .shared
            .changed
            .wait_timeout_while(state, timeout, |state| state.snapshot.revision == revision)
            .unwrap_or_else(|poison| poison.into_inner());
        let current = state.snapshot.revision;
        (current != revision).then_some(current)
    }

    fn update(&self, change: impl FnOnce(&mut State)) {
        let mut state = self.lock();
        change(&mut state);
        self.publish(state);
    }

    fn publish(&self, mut state: MutexGuard<'_, State>) {
        state.snapshot.revision += 1;
        drop(state);
        self.shared.changed.notify_all();
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.shared
            .state
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
    }
}

impl State {
    fn handle_stdout(&mut self, line: String) {
        let Ok(event) = protocol::decode(&line) else {
            // Not every stdout line is a control event.
            self.push_log_raw(Channel::StdOut, Level::Info, line.clone(), None, line);
            return;
        };

        let level = if matches!(event, Event::Error { .. }) {
            Level::Error
        } else {
            Level::Info
        };
        self.push_log_raw(Channel::StdOut, level, describe_event(&event), None, line);

        let snapshot = &mut self.snapshot;
        match event {
            Event::Token { token } => snapshot.token = token,
            Event::Connected {
                session_id,
                port,
                addr,
                tier,
            } => {
                snapshot.status.apply_connected(tier.as_deref());
                snapshot.sessions.retain(|session| session.id != session_id);
                snapshot.sessions.push(Session {
                    id: session_id,
                    port,
                    addr,
                    tier,
                });
            }
            Event::Disconnect { session_id } => {
                snapshot.sessions.retain(|session| session.id != session_id);
            }
            Event::List { .. } | Event::Error { .. } | Event::Shutdown => {}
        }
    }

    fn handle_stderr(&mut self, line: String) {
        let record = diagnostics::parse(&line);
        self.snapshot.status.apply(&record);
        let detail = record.detail();
        self.push_log_raw(Channel::StdErr, record.level, record.text, detail, line);
    }

    fn push_log(&mut self, channel: Channel, level: Level, text: String, detail: Option<String>) {
        let raw = text.clone();
        self.push_log_raw(channel, level, text, detail, raw);
    }

    fn push_log_raw(
        &mut self,
        channel: Channel,
        level: Level,
        text: String,
        detail: Option<String>,
        raw: String,
    ) {
        if self.log.len() >= MAX_LOG_LINES {
            self.log.pop_front();
        }
        self.log.push_back(LogLine {
            sequence: self.next_sequence,
            time: local_time(),
            channel,
            level,
            text,
            detail,
            raw,
        });
        self.next_sequence += 1;
    }
}

/// Reads newline-separated lines until EOF or a read error, replacing invalid UTF-8 rather than
/// stopping, so one bad byte cannot silence a stream.
fn read_lines(stream: impl Read, mut each: impl FnMut(String)) {
    let mut reader = BufReader::new(stream);
    let mut buffer = Vec::new();
    loop {
        buffer.clear();
        match reader.read_until(b'\n', &mut buffer) {
            Ok(0) | Err(_) => return,
            Ok(_) => {}
        }
        let line = String::from_utf8_lossy(&buffer);
        let line = line.trim_end_matches(['\r', '\n']);
        if !line.is_empty() {
            each(line.to_owned());
        }
    }
}

fn describe_event(event: &Event) -> String {
    match event {
        Event::Token { .. } => "Connection token ready to share.".to_owned(),
        Event::Connected {
            session_id,
            port,
            addr,
            tier,
        } => {
            let over = tier
                .as_deref()
                .filter(|tier| !tier.is_empty())
                .map(|tier| format!(" over {}", diagnostics::tier_name(Some(tier))))
                .unwrap_or_default();
            let place = match (port, addr) {
                (Some(port), _) if *port > 0 => format!(", forwarding localhost:{port}"),
                (_, Some(addr)) if !addr.is_empty() => format!(" from {addr}"),
                _ => String::new(),
            };
            format!("Session {} connected{over}{place}.", short_id(session_id))
        }
        Event::Disconnect { session_id } => {
            format!("Session {} disconnected.", short_id(session_id))
        }
        Event::List { sessions } => format!("{} active session(s).", sessions.len()),
        Event::Error { error } => error.clone(),
        Event::Shutdown => "The tunnel is shutting down.".to_owned(),
    }
}

fn short_id(session_id: &str) -> String {
    match session_id.char_indices().nth(10) {
        None if session_id.is_empty() => "(unknown)".to_owned(),
        None => session_id.to_owned(),
        Some((end, _)) => format!("{}…", &session_id[..end]),
    }
}

/// The token is a bearer credential and log windows end up in screenshots, so it is redacted.
fn describe_arguments(arguments: &[String]) -> String {
    let mut parts = Vec::with_capacity(arguments.len());
    let mut redact_next = false;
    for argument in arguments {
        if redact_next {
            parts.push("<redacted>");
            redact_next = false;
            continue;
        }
        redact_next = argument == "--token";
        parts.push(argument);
    }
    parts.join(" ")
}

#[cfg(windows)]
fn local_time() -> String {
    use windows_sys::Win32::System::SystemInformation::GetLocalTime;

    // SAFETY: GetLocalTime only writes the provided SYSTEMTIME.
    let time = unsafe {
        let mut time = std::mem::zeroed();
        GetLocalTime(&mut time);
        time
    };
    format!(
        "{:02}:{:02}:{:02}.{:03}",
        time.wHour, time.wMinute, time.wSecond, time.wMilliseconds
    )
}

#[cfg(not(windows))]
fn local_time() -> String {
    String::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn token_is_redacted_from_described_arguments() {
        let arguments = ["--token", "secret", "--port", "0"].map(str::to_owned);
        assert_eq!(
            describe_arguments(&arguments),
            "--token <redacted> --port 0"
        );
    }

    #[test]
    fn session_ids_are_shortened() {
        assert_eq!(short_id(""), "(unknown)");
        assert_eq!(short_id("abc"), "abc");
        assert_eq!(short_id("0123456789abcdef"), "0123456789…");
    }

    #[test]
    fn stdout_events_update_sessions_and_token() {
        let mut state = State::default();
        state.snapshot.status.reset();

        state.handle_stdout(r#"{"action":"TOKEN","token":"t"}"#.to_owned());
        state.handle_stdout(
            r#"{"action":"CONNECTED","session_id":"s1","addr":"/ip4/1.2.3.4","tier":"wireguard"}"#
                .to_owned(),
        );
        state.handle_stdout(r#"{"action":"CONNECTED","session_id":"s2"}"#.to_owned());
        state.handle_stdout(r#"{"action":"DISCONNECT","session_id":"s1"}"#.to_owned());
        state.handle_stdout("plain text".to_owned());

        assert_eq!(state.snapshot.token, "t");
        assert_eq!(state.snapshot.status.tier, "wireguard");
        assert_eq!(state.snapshot.sessions.len(), 1);
        assert_eq!(state.snapshot.sessions[0].id, "s2");

        let texts: Vec<&str> = state.log.iter().map(|line| line.text.as_str()).collect();
        assert_eq!(
            texts,
            [
                "Connection token ready to share.",
                "Session s1 connected over WireGuard from /ip4/1.2.3.4.",
                "Session s2 connected.",
                "Session s1 disconnected.",
                "plain text",
            ]
        );
    }

    #[test]
    fn log_is_bounded_and_readable_after_a_sequence() {
        let mut state = State::default();
        for index in 0..MAX_LOG_LINES + 3 {
            state.push_log(Channel::App, Level::Info, index.to_string(), None);
        }
        assert_eq!(state.log.len(), MAX_LOG_LINES);
        assert_eq!(state.log.front().unwrap().sequence, 3);

        let tunnel = Tunnel::new(PathBuf::new());
        *tunnel.lock() = state;
        let tail = tunnel.log_after(Some(MAX_LOG_LINES as u64));
        assert_eq!(tail.len(), 2);
        assert_eq!(tunnel.log_after(None).len(), MAX_LOG_LINES);
    }

    #[test]
    fn wait_for_change_reports_new_revisions() {
        let tunnel = Tunnel::new(PathBuf::new());
        assert_eq!(tunnel.wait_for_change(0, Duration::from_millis(1)), None);

        tunnel.set_log_viewer_open(true);
        assert_eq!(tunnel.wait_for_change(0, Duration::from_millis(1)), Some(1));
        assert!(tunnel.snapshot().log_viewer_open);
    }

    #[test]
    fn commands_without_a_process_log_a_warning() {
        let tunnel = Tunnel::new(PathBuf::new());
        tunnel.shutdown();
        let log = tunnel.log_after(None);
        assert_eq!(log[0].text, "The tunnel is not running.");
        assert_eq!(log[0].level, Level::Warn);
    }

    #[test]
    fn invalid_utf8_lines_are_kept_and_reading_continues() {
        let input: &[u8] = b"first\r\nbad \xff byte\n\nlast";
        let mut lines = Vec::new();
        read_lines(input, |line| lines.push(line));
        assert_eq!(lines, ["first", "bad \u{FFFD} byte", "last"]);
    }

    #[test]
    fn missing_executable_fails_to_start() {
        let tunnel = Tunnel::new(PathBuf::from("Z:\\does-not-exist\\tunnel.exe"));
        let error = tunnel
            .start_client("tok", 0, &TunnelConfiguration::default())
            .unwrap_err();
        assert!(matches!(error, StartError::Io(_)));
        assert!(!tunnel.snapshot().running);
    }
}
