use crate::config::PinnedApp;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DesktopEntry {
    pub id: String,
    pub name: String,
    pub icon: Option<String>,
    pub exec: Option<String>,
    pub startup_wm_class: Option<String>,
    pub terminal: bool,
    pub no_display: bool,
    pub hidden: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedApp {
    pub key: String,
    pub desktop_id: Option<String>,
    pub name: String,
    pub icon: Option<String>,
    pub command: Vec<String>,
    pub terminal: bool,
    pub match_app_ids: Vec<String>,
    pub pinned: bool,
}

impl ResolvedApp {
    pub fn matches_app_id(&self, app_id: &str) -> bool {
        let needle = app_id.trim();
        if needle.is_empty() {
            return false;
        }
        let needle_lower = needle.to_ascii_lowercase();
        let needle_stripped = needle_lower
            .strip_suffix(".desktop")
            .unwrap_or(&needle_lower);

        self.match_app_ids.iter().any(|candidate| {
            let cand = candidate.trim().to_ascii_lowercase();
            let cand_stripped = cand.strip_suffix(".desktop").unwrap_or(&cand);
            !cand_stripped.is_empty() && cand_stripped == needle_stripped
        })
    }
}

pub fn xdg_application_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();

    if let Ok(xdg_data_home) = std::env::var("XDG_DATA_HOME") {
        if !xdg_data_home.trim().is_empty() {
            dirs.push(PathBuf::from(xdg_data_home).join("applications"));
        }
    } else if let Ok(home) = std::env::var("HOME") {
        if !home.trim().is_empty() {
            dirs.push(PathBuf::from(&home).join(".local/share/applications"));
            dirs.push(PathBuf::from(home).join(".local/share/flatpak/exports/share/applications"));
        }
    }

    if let Ok(xdg_data_dirs) = std::env::var("XDG_DATA_DIRS") {
        for base in xdg_data_dirs.split(':').filter(|p| !p.trim().is_empty()) {
            dirs.push(PathBuf::from(base).join("applications"));
        }
    } else {
        dirs.push(PathBuf::from("/usr/local/share/applications"));
        dirs.push(PathBuf::from("/usr/share/applications"));
    }

    dirs.push(PathBuf::from("/var/lib/flatpak/exports/share/applications"));
    dirs
}

pub fn scan_desktop_entries(dirs: &[PathBuf]) -> HashMap<String, DesktopEntry> {
    let mut entries = HashMap::new();
    // Higher-precedence directories appear earlier; keep first match for a given desktop ID.
    for dir in dirs {
        scan_dir(dir, dir, &mut entries);
    }
    entries
}

fn scan_dir(root: &Path, current: &Path, entries: &mut HashMap<String, DesktopEntry>) {
    let Ok(read_dir) = fs::read_dir(current) else {
        return;
    };
    for item in read_dir.flatten() {
        let path = item.path();
        if path.is_dir() {
            scan_dir(root, &path, entries);
            continue;
        }
        if path.extension().and_then(|e| e.to_str()) != Some("desktop") {
            continue;
        }
        let Ok(rel) = path.strip_prefix(root) else {
            continue;
        };
        let rel_str = rel.to_string_lossy().replace('/', "-");
        let id = rel_str
            .strip_suffix(".desktop")
            .unwrap_or(&rel_str)
            .to_string();

        if entries.contains_key(&id) {
            continue;
        }
        if let Ok(content) = fs::read_to_string(&path) {
            if let Some(entry) = parse_desktop_entry(&id, &content) {
                entries.insert(id, entry);
            }
        }
    }
}

pub fn parse_desktop_entry(id: &str, content: &str) -> Option<DesktopEntry> {
    let mut in_main_section = false;
    let mut entry_type: Option<String> = None;
    let mut name: Option<String> = None;
    let mut icon: Option<String> = None;
    let mut exec: Option<String> = None;
    let mut startup_wm_class: Option<String> = None;
    let mut terminal = false;
    let mut no_display = false;
    let mut hidden = false;

    for raw_line in content.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            in_main_section = line == "[Desktop Entry]";
            continue;
        }
        if !in_main_section {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let key = key.trim();
        let value = value.trim();
        match key {
            "Type" => entry_type = Some(value.to_string()),
            "Name" => name = Some(value.to_string()),
            "Icon" => icon = (!value.is_empty()).then(|| value.to_string()),
            "Exec" => exec = (!value.is_empty()).then(|| value.to_string()),
            "StartupWMClass" => startup_wm_class = (!value.is_empty()).then(|| value.to_string()),
            "Terminal" => terminal = value.eq_ignore_ascii_case("true"),
            "NoDisplay" => no_display = value.eq_ignore_ascii_case("true"),
            "Hidden" => hidden = value.eq_ignore_ascii_case("true"),
            _ => {}
        }
    }

    if let Some(ref t) = entry_type {
        if t != "Application" {
            return None;
        }
    }

    Some(DesktopEntry {
        id: id.to_string(),
        name: name.unwrap_or_else(|| id.to_string()),
        icon,
        exec,
        startup_wm_class,
        terminal,
        no_display,
        hidden,
    })
}

pub fn find_desktop_entry<'a>(
    entries: &'a HashMap<String, DesktopEntry>,
    identifier: &str,
) -> Option<&'a DesktopEntry> {
    let trimmed = identifier.trim();
    if trimmed.is_empty() {
        return None;
    }
    let clean = trimmed.strip_suffix(".desktop").unwrap_or(trimmed);
    if let Some(entry) = entries.get(clean) {
        if !entry.hidden {
            return Some(entry);
        }
    }

    let clean_lower = clean.to_ascii_lowercase();
    entries.values().find(|entry| {
        if entry.hidden {
            return false;
        }
        entry.id.eq_ignore_ascii_case(clean)
            || entry
                .id
                .rsplit('.')
                .next()
                .map(|tail| tail.eq_ignore_ascii_case(clean))
                .unwrap_or(false)
            || entry
                .startup_wm_class
                .as_deref()
                .map(|wm| wm.to_ascii_lowercase() == clean_lower)
                .unwrap_or(false)
    })
}

pub fn list_launchable_apps(entries: &HashMap<String, DesktopEntry>) -> Vec<ResolvedApp> {
    let mut apps: Vec<ResolvedApp> = entries
        .values()
        .filter(|entry| !entry.hidden && !entry.no_display)
        .filter_map(|entry| {
            let exec = entry.exec.as_deref()?;
            let command = parse_exec_command(exec);
            if command.is_empty() {
                return None;
            }
            let mut match_app_ids = vec![entry.id.clone()];
            if let Some(ref wm) = entry.startup_wm_class {
                if !match_app_ids.iter().any(|v| v.eq_ignore_ascii_case(wm)) {
                    match_app_ids.push(wm.clone());
                }
            }
            Some(ResolvedApp {
                key: format!("drawer:{}", entry.id),
                desktop_id: Some(entry.id.clone()),
                name: entry.name.clone(),
                icon: entry.icon.clone().or_else(|| Some(entry.id.clone())),
                command,
                terminal: entry.terminal,
                match_app_ids,
                pinned: false,
            })
        })
        .collect();

    apps.sort_by(|a, b| {
        a.name
            .to_ascii_lowercase()
            .cmp(&b.name.to_ascii_lowercase())
            .then_with(|| a.desktop_id.cmp(&b.desktop_id))
    });
    apps
}

pub fn resolve_pinned_apps(
    pinned: &[PinnedApp],
    entries: &HashMap<String, DesktopEntry>,
) -> Vec<ResolvedApp> {
    pinned
        .iter()
        .enumerate()
        .map(|(idx, item)| resolve_single_pinned(idx, item, entries))
        .collect()
}

fn resolve_single_pinned(
    idx: usize,
    item: &PinnedApp,
    entries: &HashMap<String, DesktopEntry>,
) -> ResolvedApp {
    let desktop = find_desktop_entry(entries, &item.desktop_id);

    let desktop_id = desktop.map(|e| e.id.clone()).or_else(|| {
        (!item.desktop_id.trim().is_empty()).then(|| {
            item.desktop_id
                .trim()
                .strip_suffix(".desktop")
                .unwrap_or(item.desktop_id.trim())
                .to_string()
        })
    });

    let name = item
        .name
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .map(str::to_string)
        .or_else(|| desktop.map(|e| e.name.clone()))
        .or_else(|| desktop_id.clone())
        .unwrap_or_else(|| format!("App {}", idx + 1));

    let icon = item
        .icon
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .map(str::to_string)
        .or_else(|| desktop.and_then(|e| e.icon.clone()));

    let exec_str = item
        .exec
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .or_else(|| desktop.and_then(|e| e.exec.as_deref()))
        .or(desktop_id.as_deref());

    let command = exec_str.map(parse_exec_command).unwrap_or_default();

    let terminal = item
        .terminal
        .or_else(|| desktop.map(|e| e.terminal))
        .unwrap_or(false);

    let mut match_app_ids = Vec::new();
    let mut push_unique = |val: &str| {
        let trimmed = val.trim();
        if !trimmed.is_empty()
            && !match_app_ids
                .iter()
                .any(|existing: &String| existing.eq_ignore_ascii_case(trimmed))
        {
            match_app_ids.push(trimmed.to_string());
        }
    };

    if let Some(ref explicit) = item.app_id {
        push_unique(explicit);
    }
    for extra in &item.match_app_ids {
        push_unique(extra);
    }
    if !item.desktop_id.trim().is_empty() {
        push_unique(&item.desktop_id);
        if let Some(tail) = item.desktop_id.trim().rsplit('.').next() {
            push_unique(tail);
        }
    }
    if let Some(entry) = desktop {
        push_unique(&entry.id);
        if let Some(ref wm) = entry.startup_wm_class {
            push_unique(wm);
        }
    }

    let key = format!("pinned:{}:{}", idx, desktop_id.as_deref().unwrap_or(&name));

    ResolvedApp {
        key,
        desktop_id,
        name,
        icon,
        command,
        terminal,
        match_app_ids,
        pinned: true,
    }
}

pub fn resolve_running_app(app_id: &str, entries: &HashMap<String, DesktopEntry>) -> ResolvedApp {
    let desktop = find_desktop_entry(entries, app_id);
    let name = desktop
        .map(|e| e.name.clone())
        .unwrap_or_else(|| app_id.to_string());
    let icon = desktop
        .and_then(|e| e.icon.clone())
        .or_else(|| Some(app_id.to_string()));
    let command = desktop
        .and_then(|e| e.exec.as_deref())
        .map(parse_exec_command)
        .unwrap_or_else(|| vec![app_id.to_string()]);
    let terminal = desktop.map(|e| e.terminal).unwrap_or(false);

    let mut match_app_ids = vec![app_id.to_string()];
    if let Some(entry) = desktop {
        if !match_app_ids
            .iter()
            .any(|v| v.eq_ignore_ascii_case(&entry.id))
        {
            match_app_ids.push(entry.id.clone());
        }
        if let Some(ref wm) = entry.startup_wm_class {
            if !match_app_ids.iter().any(|v| v.eq_ignore_ascii_case(wm)) {
                match_app_ids.push(wm.clone());
            }
        }
    }

    ResolvedApp {
        key: format!("running:{}", app_id.to_ascii_lowercase()),
        desktop_id: desktop.map(|e| e.id.clone()),
        name,
        icon,
        command,
        terminal,
        match_app_ids,
        pinned: false,
    }
}

/// Tokenizes a `.desktop` `Exec=` line and strips Freedesktop field codes (`%u`, `%F`, etc.).
pub fn parse_exec_command(exec: &str) -> Vec<String> {
    let mut args = Vec::new();
    let mut current = String::new();
    let mut in_token = false;
    let mut quote: Option<char> = None;
    let mut chars = exec.chars().peekable();

    while let Some(ch) = chars.next() {
        match quote {
            Some('"') => match ch {
                '"' => quote = None,
                '\\' => {
                    if let Some(escaped) = chars.next() {
                        current.push(escaped);
                    }
                }
                _ => current.push(ch),
            },
            Some('\'') => {
                if ch == '\'' {
                    quote = None;
                } else {
                    current.push(ch);
                }
            }
            Some(_) => unreachable!(),
            None => match ch {
                ' ' | '\t' | '\n' | '\r' => {
                    if in_token {
                        push_if_not_field_code(&mut args, &mut current);
                        in_token = false;
                    }
                }
                '"' | '\'' => {
                    quote = Some(ch);
                    in_token = true;
                }
                '\\' => {
                    in_token = true;
                    if let Some(escaped) = chars.next() {
                        current.push(escaped);
                    }
                }
                _ => {
                    in_token = true;
                    current.push(ch);
                }
            },
        }
    }

    if in_token {
        push_if_not_field_code(&mut args, &mut current);
    }

    args
}

fn push_if_not_field_code(args: &mut Vec<String>, current: &mut String) {
    let raw = std::mem::take(current);
    // Drop standalone field codes like %f, %F, %u, %U, %i, %c, %k, etc.
    if raw.len() == 2 && raw.starts_with('%') {
        let code = raw.as_bytes()[1];
        if matches!(
            code,
            b'f' | b'F'
                | b'u'
                | b'U'
                | b'd'
                | b'D'
                | b'n'
                | b'N'
                | b'i'
                | b'c'
                | b'k'
                | b'v'
                | b'm'
        ) {
            return;
        }
        if code == b'%' {
            args.push("%".to_string());
            return;
        }
    }
    let cleaned = strip_inline_field_codes(&raw);
    if !cleaned.is_empty() {
        args.push(cleaned);
    }
}

fn strip_inline_field_codes(token: &str) -> String {
    let mut out = String::with_capacity(token.len());
    let mut chars = token.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '%' {
            if let Some(&next) = chars.peek() {
                if next == '%' {
                    chars.next();
                    out.push('%');
                    continue;
                }
                if matches!(
                    next,
                    'f' | 'F' | 'u' | 'U' | 'd' | 'D' | 'n' | 'N' | 'i' | 'c' | 'k' | 'v' | 'm'
                ) {
                    chars.next();
                    continue;
                }
            }
        }
        out.push(ch);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_desktop_entry_ignoring_actions_section() {
        let content = r#"
[Desktop Entry]
Type=Application
Name=Firefox
Exec=/usr/lib/firefox/firefox %u
Icon=firefox
StartupWMClass=firefox
Terminal=false

[Desktop Action new-window]
Name=Open a New Window
Exec=/usr/lib/firefox/firefox --new-window %u
"#;
        let entry = parse_desktop_entry("firefox", content).unwrap();
        assert_eq!(entry.name, "Firefox");
        assert_eq!(entry.exec.as_deref(), Some("/usr/lib/firefox/firefox %u"));
        assert_eq!(entry.icon.as_deref(), Some("firefox"));
        assert_eq!(entry.startup_wm_class.as_deref(), Some("firefox"));
        assert!(!entry.terminal);
    }

    #[test]
    fn strips_field_codes_and_preserves_quotes() {
        assert_eq!(
            parse_exec_command(r#"/usr/bin/env "FOO=bar baz" /opt/app/run --flag=%U %F %%"#),
            vec![
                "/usr/bin/env",
                "FOO=bar baz",
                "/opt/app/run",
                "--flag=",
                "%"
            ]
        );
    }

    #[test]
    fn resolves_pinned_app_with_matching_aliases() {
        let mut entries = HashMap::new();
        entries.insert(
            "org.gnome.Nautilus".into(),
            DesktopEntry {
                id: "org.gnome.Nautilus".into(),
                name: "Files".into(),
                icon: Some("org.gnome.Nautilus".into()),
                exec: Some("nautilus --new-window %U".into()),
                startup_wm_class: Some("nautilus".into()),
                terminal: false,
                no_display: false,
                hidden: false,
            },
        );
        let pinned = vec![PinnedApp {
            desktop_id: "org.gnome.Nautilus".into(),
            ..Default::default()
        }];
        let resolved = resolve_pinned_apps(&pinned, &entries);
        assert_eq!(resolved[0].name, "Files");
        assert_eq!(resolved[0].command, vec!["nautilus", "--new-window"]);
        assert!(resolved[0].matches_app_id("org.gnome.Nautilus"));
        assert!(resolved[0].matches_app_id("Nautilus"));
        assert!(!resolved[0].matches_app_id("firefox"));
    }

    #[test]
    fn lists_only_visible_launchable_apps_sorted() {
        let mut entries = HashMap::new();
        entries.insert(
            "zed".into(),
            DesktopEntry {
                id: "zed".into(),
                name: "Zed".into(),
                icon: Some("zed".into()),
                exec: Some("zed %U".into()),
                startup_wm_class: None,
                terminal: false,
                no_display: false,
                hidden: false,
            },
        );
        entries.insert(
            "alacritty".into(),
            DesktopEntry {
                id: "alacritty".into(),
                name: "alacritty".into(),
                icon: Some("Alacritty".into()),
                exec: Some("alacritty".into()),
                startup_wm_class: Some("Alacritty".into()),
                terminal: false,
                no_display: false,
                hidden: false,
            },
        );
        entries.insert(
            "hidden-app".into(),
            DesktopEntry {
                id: "hidden-app".into(),
                name: "Hidden".into(),
                icon: None,
                exec: Some("hidden".into()),
                startup_wm_class: None,
                terminal: false,
                no_display: false,
                hidden: true,
            },
        );
        entries.insert(
            "nodisplay-app".into(),
            DesktopEntry {
                id: "nodisplay-app".into(),
                name: "NoDisplay".into(),
                icon: None,
                exec: Some("nodisplay".into()),
                startup_wm_class: None,
                terminal: false,
                no_display: true,
                hidden: false,
            },
        );
        entries.insert(
            "no-exec".into(),
            DesktopEntry {
                id: "no-exec".into(),
                name: "NoExec".into(),
                icon: None,
                exec: None,
                startup_wm_class: None,
                terminal: false,
                no_display: false,
                hidden: false,
            },
        );

        let apps = list_launchable_apps(&entries);
        let names: Vec<&str> = apps.iter().map(|a| a.name.as_str()).collect();
        assert_eq!(names, vec!["alacritty", "Zed"]);
        assert_eq!(apps[1].command, vec!["zed"]);
    }
}
