use crate::config::{ButtonAction, Config};
use crate::niri::{
    close_window_payload, focus_column_left_payload, focus_window_payload,
    focus_window_previous_payload, niri_socket_path, quit_payload, send_request, spawn_payload,
    toggle_overview_payload, WindowTracker,
};
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

const FALLBACK_TERMINALS: &[(&str, &[&str])] = &[
    ("foot", &["-e"]),
    ("alacritty", &["-e"]),
    ("kitty", &["--"]),
    ("wezterm", &["start", "--"]),
    ("ghostty", &["-e"]),
    ("gnome-terminal", &["--"]),
    ("xterm", &["-e"]),
];

pub fn close_active_window(tracker: &WindowTracker) {
    let Some(socket) = niri_socket_path() else {
        eprintln!("idock: cannot close active window — NIRI_SOCKET is not set");
        return;
    };
    let target_id = tracker.focused_window().map(|w| w.id);
    if let Err(err) = send_request(&socket, &close_window_payload(target_id)) {
        eprintln!("idock: close active window failed: {err}");
    }
}

pub fn focus_window(id: u64) {
    let Some(socket) = niri_socket_path() else {
        eprintln!("idock: cannot focus window {id} — NIRI_SOCKET is not set");
        return;
    };
    if let Err(err) = send_request(&socket, &focus_window_payload(id)) {
        eprintln!("idock: focus window {id} failed: {err}");
    }
}

pub fn close_window(id: u64) {
    let Some(socket) = niri_socket_path() else {
        eprintln!("idock: cannot close window {id} — NIRI_SOCKET is not set");
        return;
    };
    if let Err(err) = send_request(&socket, &close_window_payload(Some(id))) {
        eprintln!("idock: close window {id} failed: {err}");
    }
}

pub fn suspend_system() {
    spawn_detached("systemctl", &["suspend".to_string()]);
}

pub fn quit_niri(skip_confirmation: bool) {
    let Some(socket) = niri_socket_path() else {
        eprintln!("idock: cannot exit niri — NIRI_SOCKET is not set");
        return;
    };
    if let Err(err) = send_request(&socket, &quit_payload(skip_confirmation)) {
        eprintln!("idock: exit niri failed: {err}");
    }
}

pub fn toggle_overview() {
    let Some(socket) = niri_socket_path() else {
        eprintln!("idock: cannot toggle overview — NIRI_SOCKET is not set");
        return;
    };
    if let Err(err) = send_request(&socket, &toggle_overview_payload()) {
        eprintln!("idock: toggle overview failed: {err}");
    }
}

pub fn execute_button_action(
    action: ButtonAction,
    custom_command: &[String],
    config: &Config,
    tracker: &WindowTracker,
) {
    match action {
        ButtonAction::None | ButtonAction::AppDrawer => {}
        ButtonAction::FocusPrevious => {
            focus_previous_window(tracker);
        }
        ButtonAction::ColumnLeft => {
            if let Some(socket) = niri_socket_path() {
                if let Err(err) = send_request(&socket, &focus_column_left_payload()) {
                    eprintln!("idock: focus-column-left failed: {err}");
                }
            } else {
                eprintln!("idock: cannot focus column left — NIRI_SOCKET is not set");
            }
        }
        ButtonAction::AltLeft => {
            if !send_alt_left() {
                if config.back_fallback_to_previous_window {
                    eprintln!(
                        "idock: wtype/ydotool/dotool not available for alt-left; falling back to focus-previous"
                    );
                    focus_previous_window(tracker);
                } else {
                    eprintln!(
                        "idock: install wtype (recommended), ydotool, or dotool for alt-left"
                    );
                }
            }
        }
        ButtonAction::Xf86Back => {
            if !send_xf86_back() {
                if config.back_fallback_to_previous_window {
                    eprintln!(
                        "idock: wtype/ydotool/dotool not available for xf86-back; falling back to focus-previous"
                    );
                    focus_previous_window(tracker);
                } else {
                    eprintln!(
                        "idock: install wtype (recommended), ydotool, or dotool for xf86-back"
                    );
                }
            }
        }
        ButtonAction::CloseWindow => {
            if tracker.focused_window().is_some() {
                close_active_window(tracker);
            }
        }
        ButtonAction::Suspend => {
            suspend_system();
        }
        ButtonAction::QuitNiri => {
            quit_niri(config.quit_skip_confirmation);
        }
        ButtonAction::Command => {
            if let Some((program, args)) = custom_command.split_first() {
                spawn_detached(program, args);
            }
        }
    }
}

fn focus_previous_window(tracker: &WindowTracker) {
    let Some(socket) = niri_socket_path() else {
        eprintln!("idock: cannot focus previous window — NIRI_SOCKET is not set");
        return;
    };
    if let Some(prev) = tracker.previous_window() {
        if let Err(err) = send_request(&socket, &focus_window_payload(prev.id)) {
            eprintln!("idock: failed to focus previous window {}: {err}", prev.id);
        }
        return;
    }
    // Fall back to niri's native FocusWindowPrevious action (available on newer niri versions)
    // in case windows were focused before idock launched.
    if let Err(err) = send_request(&socket, &focus_window_previous_payload()) {
        eprintln!("idock: no previous window tracked and FocusWindowPrevious failed: {err}");
    }
}

pub fn launch_app(command: &[String], terminal: bool, preferred_terminal: Option<&str>) {
    if command.is_empty() {
        eprintln!("idock: cannot launch app — empty command");
        return;
    }

    let final_cmd = if terminal {
        wrap_in_terminal(command, preferred_terminal)
    } else {
        command.to_vec()
    };

    if let Some(socket) = niri_socket_path() {
        if send_request(&socket, &spawn_payload(&final_cmd)).is_ok() {
            return;
        }
    }

    if let Some((program, args)) = final_cmd.split_first() {
        spawn_detached(program, args);
    }
}

fn wrap_in_terminal(command: &[String], preferred_terminal: Option<&str>) -> Vec<String> {
    if let Some(term) = preferred_terminal.filter(|t| !t.trim().is_empty()) {
        let flag = FALLBACK_TERMINALS
            .iter()
            .find(|(name, _)| *name == term)
            .map(|(_, flags)| *flags)
            .unwrap_or(&["-e"]);
        let mut out = vec![term.to_string()];
        out.extend(flag.iter().map(|s| s.to_string()));
        out.extend(command.iter().cloned());
        return out;
    }

    for (term, flags) in FALLBACK_TERMINALS {
        if is_in_path(term) {
            let mut out = vec![(*term).to_string()];
            out.extend(flags.iter().map(|s| s.to_string()));
            out.extend(command.iter().cloned());
            return out;
        }
    }

    command.to_vec()
}

fn send_alt_left() -> bool {
    if is_in_path("wtype") && run_ok("wtype", &["-M", "alt", "-k", "Left", "-m", "alt"]) {
        return true;
    }
    // Linux evdev keycodes: KEY_LEFTALT = 56, KEY_LEFT = 105
    if is_in_path("ydotool") && run_ok("ydotool", &["key", "56:1", "105:1", "105:0", "56:0"]) {
        return true;
    }
    if is_in_path("dotool") && run_dotool("key alt+left\n") {
        return true;
    }
    false
}

fn send_xf86_back() -> bool {
    if is_in_path("wtype") && run_ok("wtype", &["-k", "XF86Back"]) {
        return true;
    }
    // Linux evdev keycode: KEY_BACK = 158
    if is_in_path("ydotool") && run_ok("ydotool", &["key", "158:1", "158:0"]) {
        return true;
    }
    if is_in_path("dotool") && run_dotool("key XF86Back\n") {
        return true;
    }
    false
}

fn run_ok(program: &str, args: &[&str]) -> bool {
    Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

fn run_dotool(input: &str) -> bool {
    let Ok(mut child) = Command::new("dotool")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    else {
        return false;
    };
    if let Some(mut stdin) = child.stdin.take() {
        if stdin.write_all(input.as_bytes()).is_err() {
            return false;
        }
    }
    child.wait().map(|s| s.success()).unwrap_or(false)
}

fn spawn_detached(program: &str, args: &[String]) {
    if let Err(err) = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    {
        eprintln!("idock: failed to spawn {program}: {err}");
    }
}

pub fn is_in_path(binary: &str) -> bool {
    if binary.contains('/') {
        return Path::new(binary).is_file();
    }
    let Some(path_var) = std::env::var_os("PATH") else {
        return false;
    };
    std::env::split_paths(&path_var).any(|dir| dir.join(binary).is_file())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wrap_in_terminal_respects_preferred_terminal() {
        let wrapped = wrap_in_terminal(&["htop".into()], Some("kitty"));
        assert_eq!(wrapped, vec!["kitty", "--", "htop"]);
    }
}
