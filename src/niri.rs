use serde::Deserialize;
use serde_json::json;
use std::collections::{BTreeMap, VecDeque};
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::Duration;

const MAX_FOCUS_HISTORY: usize = 64;

#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
pub struct NiriWindow {
    pub id: u64,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub app_id: Option<String>,
    #[serde(default)]
    pub workspace_id: Option<u64>,
    #[serde(default)]
    pub is_focused: bool,
    #[serde(default)]
    pub is_urgent: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NiriEvent {
    WindowsChanged(Vec<NiriWindow>),
    WindowOpenedOrChanged(NiriWindow),
    WindowClosed { id: u64 },
    WindowFocusChanged { id: Option<u64> },
    WindowUrgencyChanged { id: u64, urgent: bool },
}

#[derive(Debug, Clone)]
pub enum IpcMessage {
    Connected,
    Disconnected(String),
    Event(NiriEvent),
}

#[derive(Debug, Default, Clone)]
pub struct WindowTracker {
    windows: BTreeMap<u64, NiriWindow>,
    focus_history: VecDeque<u64>,
    focused_id: Option<u64>,
}

impl WindowTracker {
    pub fn apply(&mut self, event: NiriEvent) {
        match event {
            NiriEvent::WindowsChanged(windows) => {
                self.windows.clear();
                let mut new_focused = None;
                for win in windows {
                    if win.is_focused {
                        new_focused = Some(win.id);
                    }
                    self.windows.insert(win.id, win);
                }
                self.focus_history
                    .retain(|id| self.windows.contains_key(id));
                self.focused_id = new_focused;
                if let Some(id) = new_focused {
                    self.record_focus(id);
                }
            }
            NiriEvent::WindowOpenedOrChanged(win) => {
                let id = win.id;
                let is_focused = win.is_focused;
                if is_focused {
                    for existing in self.windows.values_mut() {
                        existing.is_focused = false;
                    }
                    self.focused_id = Some(id);
                    self.record_focus(id);
                } else if self.focused_id == Some(id) {
                    self.focused_id = None;
                }
                self.windows.insert(id, win);
            }
            NiriEvent::WindowClosed { id } => {
                self.windows.remove(&id);
                self.focus_history.retain(|existing| *existing != id);
                if self.focused_id == Some(id) {
                    self.focused_id = None;
                }
            }
            NiriEvent::WindowFocusChanged { id } => {
                for existing in self.windows.values_mut() {
                    existing.is_focused = Some(existing.id) == id;
                }
                self.focused_id = id;
                if let Some(focused_id) = id {
                    self.record_focus(focused_id);
                }
            }
            NiriEvent::WindowUrgencyChanged { id, urgent } => {
                if let Some(win) = self.windows.get_mut(&id) {
                    win.is_urgent = urgent;
                }
            }
        }
    }

    fn record_focus(&mut self, id: u64) {
        self.focus_history.retain(|existing| *existing != id);
        self.focus_history.push_back(id);
        while self.focus_history.len() > MAX_FOCUS_HISTORY {
            self.focus_history.pop_front();
        }
    }

    pub fn focused_window(&self) -> Option<&NiriWindow> {
        self.focused_id
            .and_then(|id| self.windows.get(&id))
            .or_else(|| self.windows.values().find(|w| w.is_focused))
    }

    pub fn previous_window(&self) -> Option<&NiriWindow> {
        let current = self.focused_id;
        self.focus_history
            .iter()
            .rev()
            .copied()
            .find(|id| Some(*id) != current && self.windows.contains_key(id))
            .and_then(|id| self.windows.get(&id))
    }

    pub fn windows_matching<F>(&self, predicate: F) -> Vec<&NiriWindow>
    where
        F: Fn(&str) -> bool,
    {
        self.windows
            .values()
            .filter(|win| win.app_id.as_deref().map(&predicate).unwrap_or(false))
            .collect()
    }

    pub fn all_windows(&self) -> impl Iterator<Item = &NiriWindow> {
        self.windows.values()
    }

    pub fn has_windows(&self) -> bool {
        !self.windows.is_empty()
    }

    /// Picks the window ID to focus when a dock icon is clicked.
    /// If one matching window is already focused, cycles to the next matching window.
    /// Otherwise picks the most recently focused matching window.
    pub fn next_window_to_focus(&self, matching_ids: &[u64]) -> Option<u64> {
        if matching_ids.is_empty() {
            return None;
        }
        if matching_ids.len() == 1 {
            return Some(matching_ids[0]);
        }
        if let Some(current) = self.focused_id {
            if let Some(pos) = matching_ids.iter().position(|id| *id == current) {
                return Some(matching_ids[(pos + 1) % matching_ids.len()]);
            }
        }
        for recent in self.focus_history.iter().rev() {
            if matching_ids.contains(recent) {
                return Some(*recent);
            }
        }
        Some(matching_ids[0])
    }
}

pub fn niri_socket_path() -> Option<PathBuf> {
    std::env::var_os("NIRI_SOCKET")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
}

/// Parses a single JSON line from niri's `EventStream`.
/// Returns `Ok(None)` for valid event variants this dock does not track, keeping
/// compatibility with future niri versions.
pub fn parse_event_line(line: &str) -> Result<Option<NiriEvent>, serde_json::Error> {
    let value: serde_json::Value = serde_json::from_str(line)?;
    let Some(obj) = value.as_object() else {
        return Ok(None);
    };

    if let Some(payload) = obj.get("WindowsChanged") {
        let windows = payload
            .get("windows")
            .cloned()
            .map(serde_json::from_value::<Vec<NiriWindow>>)
            .transpose()?
            .unwrap_or_default();
        return Ok(Some(NiriEvent::WindowsChanged(windows)));
    }
    if let Some(payload) = obj.get("WindowOpenedOrChanged") {
        if let Some(window_val) = payload.get("window") {
            let win: NiriWindow = serde_json::from_value(window_val.clone())?;
            return Ok(Some(NiriEvent::WindowOpenedOrChanged(win)));
        }
    }
    if let Some(payload) = obj.get("WindowClosed") {
        if let Some(id) = payload.get("id").and_then(|v| v.as_u64()) {
            return Ok(Some(NiriEvent::WindowClosed { id }));
        }
    }
    if let Some(payload) = obj.get("WindowFocusChanged") {
        let id = payload.get("id").and_then(|v| v.as_u64());
        return Ok(Some(NiriEvent::WindowFocusChanged { id }));
    }
    if let Some(payload) = obj.get("WindowUrgencyChanged") {
        if let (Some(id), Some(urgent)) = (
            payload.get("id").and_then(|v| v.as_u64()),
            payload.get("urgent").and_then(|v| v.as_bool()),
        ) {
            return Ok(Some(NiriEvent::WindowUrgencyChanged { id, urgent }));
        }
    }

    Ok(None)
}

pub fn close_window_payload(id: Option<u64>) -> serde_json::Value {
    json!({
        "Action": {
            "CloseWindow": {
                "id": id
            }
        }
    })
}

pub fn focus_window_payload(id: u64) -> serde_json::Value {
    json!({
        "Action": {
            "FocusWindow": {
                "id": id
            }
        }
    })
}

pub fn focus_column_left_payload() -> serde_json::Value {
    json!({
        "Action": {
            "FocusColumnLeft": {}
        }
    })
}

pub fn focus_window_previous_payload() -> serde_json::Value {
    json!({
        "Action": {
            "FocusWindowPrevious": {}
        }
    })
}

pub fn spawn_payload(command: &[String]) -> serde_json::Value {
    json!({
        "Action": {
            "Spawn": {
                "command": command
            }
        }
    })
}

pub fn quit_payload(skip_confirmation: bool) -> serde_json::Value {
    json!({
        "Action": {
            "Quit": {
                "skip_confirmation": skip_confirmation
            }
        }
    })
}

pub fn toggle_overview_payload() -> serde_json::Value {
    json!({
        "Action": {
            "ToggleOverview": {}
        }
    })
}

pub fn send_request(socket_path: &Path, payload: &serde_json::Value) -> Result<(), String> {
    let mut stream = UnixStream::connect(socket_path).map_err(|e| {
        format!(
            "failed to connect to niri socket {}: {e}",
            socket_path.display()
        )
    })?;
    stream.set_read_timeout(Some(Duration::from_secs(2))).ok();
    stream.set_write_timeout(Some(Duration::from_secs(2))).ok();

    let mut line = serde_json::to_string(payload).map_err(|e| e.to_string())?;
    line.push('\n');
    stream
        .write_all(line.as_bytes())
        .map_err(|e| format!("failed to write to niri socket: {e}"))?;
    stream
        .flush()
        .map_err(|e| format!("failed to flush niri socket: {e}"))?;

    let mut reader = BufReader::new(stream);
    let mut reply = String::new();
    let bytes = reader
        .read_line(&mut reply)
        .map_err(|e| format!("failed to read niri reply: {e}"))?;
    if bytes == 0 {
        return Ok(());
    }
    let val: serde_json::Value = serde_json::from_str(reply.trim())
        .map_err(|e| format!("invalid JSON reply from niri: {e}"))?;
    if let Some(err) = val.get("Err") {
        return Err(format!("niri rejected request: {err}"));
    }
    Ok(())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NiriOutput {
    pub name: String,
    pub make: Option<String>,
    pub model: Option<String>,
    pub logical_size: Option<(i64, i64)>,
}

pub fn parse_outputs_reply(val: &serde_json::Value) -> Result<Vec<NiriOutput>, String> {
    if let Some(err) = val.get("Err") {
        return Err(format!("niri rejected Outputs request: {err}"));
    }
    let Some(outputs_obj) = val
        .get("Ok")
        .and_then(|ok| ok.get("Outputs"))
        .and_then(|o| o.as_object())
    else {
        return Ok(Vec::new());
    };

    let mut outputs = Vec::with_capacity(outputs_obj.len());
    for (name, info) in outputs_obj {
        let make = info
            .get("make")
            .and_then(|v| v.as_str())
            .map(str::to_string);
        let model = info
            .get("model")
            .and_then(|v| v.as_str())
            .map(str::to_string);
        let logical_size = info
            .get("logical")
            .and_then(|l| Some((l.get("width")?.as_i64()?, l.get("height")?.as_i64()?)));
        outputs.push(NiriOutput {
            name: name.clone(),
            make,
            model,
            logical_size,
        });
    }
    outputs.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(outputs)
}

pub fn list_outputs(socket_path: &Path) -> Result<Vec<NiriOutput>, String> {
    let mut stream = UnixStream::connect(socket_path).map_err(|e| {
        format!(
            "failed to connect to niri socket {}: {e}",
            socket_path.display()
        )
    })?;
    stream.set_read_timeout(Some(Duration::from_secs(2))).ok();
    stream.set_write_timeout(Some(Duration::from_secs(2))).ok();

    stream
        .write_all(b"\"Outputs\"\n")
        .map_err(|e| format!("failed to write Outputs request: {e}"))?;
    stream
        .flush()
        .map_err(|e| format!("failed to flush Outputs request: {e}"))?;

    let mut reader = BufReader::new(stream);
    let mut reply = String::new();
    let bytes = reader
        .read_line(&mut reply)
        .map_err(|e| format!("failed to read niri Outputs reply: {e}"))?;
    if bytes == 0 {
        return Err("EOF waiting for niri Outputs reply".into());
    }
    let val: serde_json::Value = serde_json::from_str(reply.trim())
        .map_err(|e| format!("invalid JSON reply from niri: {e}"))?;
    parse_outputs_reply(&val)
}

pub fn spawn_event_listener(socket_path: Option<PathBuf>, tx: async_channel::Sender<IpcMessage>) {
    thread::Builder::new()
        .name("idock-niri-ipc".into())
        .spawn(move || {
            let mut backoff_ms = 250u64;
            loop {
                let path = socket_path.clone().or_else(niri_socket_path);
                let Some(path) = path else {
                    let _ =
                        tx.send_blocking(IpcMessage::Disconnected("NIRI_SOCKET is not set".into()));
                    thread::sleep(Duration::from_secs(2));
                    continue;
                };

                match run_event_stream(&path, &tx) {
                    Ok(()) => {
                        backoff_ms = 250;
                        let _ = tx.send_blocking(IpcMessage::Disconnected(
                            "niri event stream closed".into(),
                        ));
                    }
                    Err(err) => {
                        let _ = tx.send_blocking(IpcMessage::Disconnected(err));
                    }
                }

                if tx.is_closed() {
                    break;
                }
                thread::sleep(Duration::from_millis(backoff_ms));
                backoff_ms = (backoff_ms * 2).min(5_000);
            }
        })
        .expect("failed to spawn niri IPC listener thread");
}

fn run_event_stream(
    socket_path: &Path,
    tx: &async_channel::Sender<IpcMessage>,
) -> Result<(), String> {
    let mut stream = UnixStream::connect(socket_path)
        .map_err(|e| format!("failed to connect to {}: {e}", socket_path.display()))?;
    stream
        .write_all(b"\"EventStream\"\n")
        .map_err(|e| format!("failed to request EventStream: {e}"))?;
    stream
        .flush()
        .map_err(|e| format!("failed to flush EventStream request: {e}"))?;

    let mut reader = BufReader::new(stream);
    let mut ack = String::new();
    let ack_bytes = reader
        .read_line(&mut ack)
        .map_err(|e| format!("failed to read EventStream ack: {e}"))?;
    if ack_bytes == 0 {
        return Err("EOF waiting for EventStream ack".into());
    }
    let ack_json: serde_json::Value =
        serde_json::from_str(ack.trim()).map_err(|e| format!("invalid EventStream ack: {e}"))?;
    if let Some(err) = ack_json.get("Err") {
        return Err(format!("niri rejected EventStream: {err}"));
    }

    let _ = tx.send_blocking(IpcMessage::Connected);

    let mut line = String::new();
    loop {
        line.clear();
        let n = reader
            .read_line(&mut line)
            .map_err(|e| format!("event stream read error: {e}"))?;
        if n == 0 {
            return Ok(());
        }
        match parse_event_line(&line) {
            Ok(Some(event)) => {
                if tx.send_blocking(IpcMessage::Event(event)).is_err() {
                    return Ok(());
                }
            }
            Ok(None) => {}
            Err(err) => {
                eprintln!(
                    "idock: ignoring malformed niri event ({err}): {}",
                    line.trim()
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_windows_changed_and_ignores_unknown_events() {
        let windows_json = r#"{"WindowsChanged":{"windows":[{"id":7,"title":"Mozilla Firefox","app_id":"firefox","workspace_id":2,"is_focused":true,"is_urgent":false}]}}"#;
        let event = parse_event_line(windows_json).unwrap().unwrap();
        match event {
            NiriEvent::WindowsChanged(wins) => {
                assert_eq!(wins.len(), 1);
                assert_eq!(wins[0].id, 7);
                assert_eq!(wins[0].app_id.as_deref(), Some("firefox"));
                assert!(wins[0].is_focused);
            }
            other => panic!("unexpected event: {other:?}"),
        }

        let unknown = r#"{"SomeFutureNiriEvent":{"foo":"bar"}}"#;
        assert!(parse_event_line(unknown).unwrap().is_none());
    }

    #[test]
    fn tracks_focus_history_and_previous_window() {
        let mut tracker = WindowTracker::default();
        tracker.apply(NiriEvent::WindowsChanged(vec![
            NiriWindow {
                id: 1,
                title: Some("Terminal".into()),
                app_id: Some("foot".into()),
                workspace_id: Some(1),
                is_focused: true,
                is_urgent: false,
            },
            NiriWindow {
                id: 2,
                title: Some("Browser".into()),
                app_id: Some("firefox".into()),
                workspace_id: Some(1),
                is_focused: false,
                is_urgent: false,
            },
            NiriWindow {
                id: 3,
                title: Some("Files".into()),
                app_id: Some("org.gnome.Nautilus".into()),
                workspace_id: Some(1),
                is_focused: false,
                is_urgent: false,
            },
        ]));

        tracker.apply(NiriEvent::WindowFocusChanged { id: Some(2) });
        assert_eq!(tracker.focused_window().unwrap().id, 2);
        assert_eq!(tracker.previous_window().unwrap().id, 1);

        tracker.apply(NiriEvent::WindowFocusChanged { id: Some(3) });
        assert_eq!(tracker.focused_window().unwrap().id, 3);
        assert_eq!(tracker.previous_window().unwrap().id, 2);

        tracker.apply(NiriEvent::WindowClosed { id: 2 });
        assert_eq!(tracker.previous_window().unwrap().id, 1);
    }

    #[test]
    fn cycles_windows_for_same_app() {
        let mut tracker = WindowTracker::default();
        tracker.apply(NiriEvent::WindowsChanged(vec![
            NiriWindow {
                id: 10,
                title: Some("Tab A".into()),
                app_id: Some("firefox".into()),
                workspace_id: Some(1),
                is_focused: false,
                is_urgent: false,
            },
            NiriWindow {
                id: 20,
                title: Some("Tab B".into()),
                app_id: Some("firefox".into()),
                workspace_id: Some(1),
                is_focused: true,
                is_urgent: false,
            },
        ]));
        assert_eq!(tracker.next_window_to_focus(&[10, 20]), Some(10));
        tracker.apply(NiriEvent::WindowFocusChanged { id: Some(10) });
        assert_eq!(tracker.next_window_to_focus(&[10, 20]), Some(20));
    }

    #[test]
    fn request_payloads_match_niri_schema() {
        assert_eq!(
            close_window_payload(Some(42)),
            json!({"Action": {"CloseWindow": {"id": 42}}})
        );
        assert_eq!(
            close_window_payload(None),
            json!({"Action": {"CloseWindow": {"id": null}}})
        );
        assert_eq!(
            focus_window_payload(7),
            json!({"Action": {"FocusWindow": {"id": 7}}})
        );
        assert_eq!(
            spawn_payload(&["firefox".into()]),
            json!({"Action": {"Spawn": {"command": ["firefox"]}}})
        );
        assert_eq!(
            quit_payload(false),
            json!({"Action": {"Quit": {"skip_confirmation": false}}})
        );
        assert_eq!(
            quit_payload(true),
            json!({"Action": {"Quit": {"skip_confirmation": true}}})
        );
        assert_eq!(
            toggle_overview_payload(),
            json!({"Action": {"ToggleOverview": {}}})
        );
    }

    #[test]
    fn parses_outputs_reply_and_tracks_window_presence() {
        let reply = json!({
            "Ok": {
                "Outputs": {
                    "HDMI-A-1": {
                        "make": "LG",
                        "model": "UltraFine",
                        "logical": { "width": 2560, "height": 1440 }
                    },
                    "eDP-1": {
                        "make": "Apple",
                        "model": "Built-in",
                        "logical": { "width": 1728, "height": 1117 }
                    }
                }
            }
        });
        let outputs = parse_outputs_reply(&reply).unwrap();
        assert_eq!(outputs.len(), 2);
        assert_eq!(outputs[0].name, "HDMI-A-1");
        assert_eq!(outputs[0].logical_size, Some((2560, 1440)));
        assert_eq!(outputs[1].name, "eDP-1");
        assert_eq!(outputs[1].model.as_deref(), Some("Built-in"));

        let mut tracker = WindowTracker::default();
        assert!(!tracker.has_windows());
        tracker.apply(NiriEvent::WindowOpenedOrChanged(NiriWindow {
            id: 5,
            title: Some("Term".into()),
            app_id: Some("foot".into()),
            workspace_id: Some(1),
            is_focused: true,
            is_urgent: false,
        }));
        assert!(tracker.has_windows());
        tracker.apply(NiriEvent::WindowClosed { id: 5 });
        assert!(!tracker.has_windows());
    }
}
