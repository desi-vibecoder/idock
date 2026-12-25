use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Config {
    /// Icon width/height in logical pixels (24..=128).
    pub icon_size: i32,
    /// Horizontal padding inside the floating dock pill.
    pub padding_x: i32,
    /// Vertical padding inside the floating dock pill.
    pub padding_y: i32,
    /// Spacing between dock items.
    pub item_spacing: i32,
    /// Gap between the bottom screen edge and the floating dock pill.
    pub margin_bottom: i32,
    /// Corner radius of the dock pill.
    pub corner_radius: i32,
    /// Glass background opacity (0.1..=1.0).
    pub opacity: f64,
    /// Visual theme: "auto", "dark", or "light".
    pub theme: ThemeMode,
    /// Wayland layer-shell layer: "top" or "overlay".
    pub layer: LayerMode,
    /// Reserve space so niri tiles windows above the dock instead of behind it.
    pub exclusive_zone: bool,
    /// Optional output connector name (e.g. "eDP-1"). None lets the compositor pick.
    pub monitor: Option<String>,
    /// Show hover tooltips above icons and buttons.
    pub show_tooltips: bool,
    /// Show iPadOS-style running indicator dots/pills under open apps.
    pub show_running_dots: bool,
    /// Show unpinned running apps between pinned apps and the right action buttons.
    pub show_unpinned_running: bool,
    /// Show the Back button on the right side of the dock.
    pub show_back_button: bool,
    /// Show the Close Active Window button on the right side of the dock.
    pub show_close_button: bool,
    /// Behavior when pressing the Back button.
    pub back_action: BackAction,
    /// Custom command executed when `back_action = "command"`.
    pub back_command: Vec<String>,
    /// Fall back to focusing the previous window if key injection (`wtype`/`ydotool`) is unavailable.
    pub back_fallback_to_previous_window: bool,
    /// Preferred terminal emulator for `.desktop` entries with `Terminal=true`.
    pub terminal: Option<String>,
    /// Hover/press transition speed in milliseconds (0..=1000).
    pub animation_duration_ms: u64,
    /// Pinned applications shown on the left side of the dock.
    pub pinned: Vec<PinnedApp>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "kebab-case")]
pub enum ThemeMode {
    #[default]
    Auto,
    Dark,
    Light,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "kebab-case")]
pub enum LayerMode {
    #[default]
    Top,
    Overlay,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "kebab-case")]
pub enum BackAction {
    /// Switch focus back to the previously focused window via niri IPC.
    #[default]
    FocusPrevious,
    /// Send Alt+Left via wtype/ydotool/dotool for browser and app Back navigation.
    AltLeft,
    /// Send XF86Back via wtype/ydotool/dotool.
    Xf86Back,
    /// Focus the column to the left via niri IPC.
    ColumnLeft,
    /// Run `back_command`.
    Command,
}

impl BackAction {
    pub fn label(self) -> &'static str {
        match self {
            BackAction::FocusPrevious => "Back (Previous Window)",
            BackAction::AltLeft => "Back (Alt+Left)",
            BackAction::Xf86Back => "Back (XF86Back)",
            BackAction::ColumnLeft => "Back (Column Left)",
            BackAction::Command => "Back (Custom Command)",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(default)]
pub struct PinnedApp {
    /// Desktop file ID without `.desktop` suffix (e.g. "firefox", "org.gnome.Nautilus").
    pub desktop_id: String,
    /// Optional display name override for tooltips and context menu.
    pub name: Option<String>,
    /// Optional icon name or absolute path override.
    pub icon: Option<String>,
    /// Optional exec command override.
    pub exec: Option<String>,
    /// Optional primary Wayland app_id override for matching running windows.
    pub app_id: Option<String>,
    /// Additional Wayland app_ids that should map to this pinned icon.
    pub match_app_ids: Vec<String>,
    /// Force running inside the configured terminal emulator.
    pub terminal: Option<bool>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            icon_size: 48,
            padding_x: 14,
            padding_y: 10,
            item_spacing: 8,
            margin_bottom: 12,
            corner_radius: 26,
            opacity: 0.72,
            theme: ThemeMode::Auto,
            layer: LayerMode::Top,
            exclusive_zone: false,
            monitor: None,
            show_tooltips: true,
            show_running_dots: true,
            show_unpinned_running: false,
            show_back_button: true,
            show_close_button: true,
            back_action: BackAction::FocusPrevious,
            back_command: Vec::new(),
            back_fallback_to_previous_window: true,
            terminal: None,
            animation_duration_ms: 140,
            pinned: vec![
                PinnedApp {
                    desktop_id: "firefox".into(),
                    name: Some("Firefox".into()),
                    icon: Some("firefox".into()),
                    app_id: Some("firefox".into()),
                    ..Default::default()
                },
                PinnedApp {
                    desktop_id: "org.gnome.Nautilus".into(),
                    name: Some("Files".into()),
                    icon: Some("system-file-manager".into()),
                    app_id: Some("org.gnome.Nautilus".into()),
                    match_app_ids: vec!["nautilus".into()],
                    ..Default::default()
                },
                PinnedApp {
                    desktop_id: "foot".into(),
                    name: Some("Terminal".into()),
                    icon: Some("utilities-terminal".into()),
                    app_id: Some("foot".into()),
                    match_app_ids: vec!["Alacritty".into(), "kitty".into()],
                    ..Default::default()
                },
                PinnedApp {
                    desktop_id: "code".into(),
                    name: Some("Code".into()),
                    icon: Some("visual-studio-code".into()),
                    app_id: Some("code".into()),
                    match_app_ids: vec!["Code".into(), "code-oss".into()],
                    ..Default::default()
                },
            ],
        }
    }
}

impl Config {
    pub fn default_path() -> PathBuf {
        if let Ok(xdg) = std::env::var("XDG_CONFIG_HOME") {
            if !xdg.trim().is_empty() {
                return PathBuf::from(xdg).join("idock").join("config.toml");
            }
        }
        if let Ok(home) = std::env::var("HOME") {
            if !home.trim().is_empty() {
                return PathBuf::from(home)
                    .join(".config")
                    .join("idock")
                    .join("config.toml");
            }
        }
        PathBuf::from("config.toml")
    }

    pub fn load_or_create_default(explicit_path: Option<&Path>) -> Result<(Self, PathBuf), String> {
        let path = explicit_path
            .map(PathBuf::from)
            .unwrap_or_else(Self::default_path);

        if path.exists() {
            let contents = fs::read_to_string(&path)
                .map_err(|e| format!("failed to read config {}: {e}", path.display()))?;
            let config = Self::from_toml_str(&contents)
                .map_err(|e| format!("failed to parse config {}: {e}", path.display()))?;
            return Ok((config, path));
        }

        if explicit_path.is_some() {
            return Err(format!("config file does not exist: {}", path.display()));
        }

        let default_toml = Self::default_config_toml();
        if let Some(parent) = path.parent() {
            if let Err(e) = fs::create_dir_all(parent) {
                eprintln!(
                    "idock: warning: could not create config directory {}: {e}",
                    parent.display()
                );
                return Ok((Self::default(), path));
            }
        }
        if let Err(e) = fs::write(&path, default_toml) {
            eprintln!(
                "idock: warning: could not write default config {}: {e}",
                path.display()
            );
        }
        Ok((Self::default(), path))
    }

    pub fn from_toml_str(input: &str) -> Result<Self, String> {
        let config: Self = toml::from_str(input).map_err(|e| e.to_string())?;
        config.validate()?;
        Ok(config)
    }

    pub fn validate(&self) -> Result<(), String> {
        if !(24..=128).contains(&self.icon_size) {
            return Err(format!(
                "icon_size must be between 24 and 128, got {}",
                self.icon_size
            ));
        }
        if !(0..=64).contains(&self.padding_x) {
            return Err(format!(
                "padding_x must be between 0 and 64, got {}",
                self.padding_x
            ));
        }
        if !(0..=64).contains(&self.padding_y) {
            return Err(format!(
                "padding_y must be between 0 and 64, got {}",
                self.padding_y
            ));
        }
        if !(0..=48).contains(&self.item_spacing) {
            return Err(format!(
                "item_spacing must be between 0 and 48, got {}",
                self.item_spacing
            ));
        }
        if !(0..=256).contains(&self.margin_bottom) {
            return Err(format!(
                "margin_bottom must be between 0 and 256, got {}",
                self.margin_bottom
            ));
        }
        if !(0..=64).contains(&self.corner_radius) {
            return Err(format!(
                "corner_radius must be between 0 and 64, got {}",
                self.corner_radius
            ));
        }
        if !self.opacity.is_finite() || !(0.1..=1.0).contains(&self.opacity) {
            return Err(format!(
                "opacity must be between 0.1 and 1.0, got {}",
                self.opacity
            ));
        }
        if self.animation_duration_ms > 1000 {
            return Err(format!(
                "animation_duration_ms must be <= 1000, got {}",
                self.animation_duration_ms
            ));
        }
        if self.back_action == BackAction::Command
            && self
                .back_command
                .first()
                .map(|s| s.trim().is_empty())
                .unwrap_or(true)
        {
            return Err(
                "back_command must contain at least one executable when back_action = \"command\""
                    .into(),
            );
        }
        for (idx, item) in self.pinned.iter().enumerate() {
            let has_id = !item.desktop_id.trim().is_empty();
            let has_exec = item
                .exec
                .as_deref()
                .map(|e| !e.trim().is_empty())
                .unwrap_or(false);
            if !has_id && !has_exec {
                return Err(format!("pinned[{idx}] must set either desktop_id or exec"));
            }
        }
        Ok(())
    }

    pub fn default_config_toml() -> &'static str {
        r#"# idock configuration (~/.config/idock/config.toml)
# iPadOS-style floating dock for niri on Arch Linux / Arch Linux ARM

# Layout & appearance
icon_size = 48
padding_x = 14
padding_y = 10
item_spacing = 8
margin_bottom = 12
corner_radius = 26
opacity = 0.72
theme = "auto"            # "auto" | "dark" | "light"
layer = "top"             # "top" | "overlay"
exclusive_zone = false    # true reserves space above the dock in niri
animation_duration_ms = 140
# monitor = "eDP-1"       # uncomment to pin to a specific output

# Visibility options
show_tooltips = true
show_running_dots = true
show_unpinned_running = false
show_back_button = true
show_close_button = true

# Right-side Back button behavior:
# - "focus-previous" : switch to the previously focused window via niri IPC (no extra deps)
# - "alt-left"       : send Alt+Left via wtype/ydotool/dotool for browser/app navigation
# - "xf86-back"      : send XF86Back via wtype/ydotool/dotool
# - "column-left"    : focus the column to the left in niri
# - "command"        : run `back_command`
back_action = "focus-previous"
back_fallback_to_previous_window = true
# back_command = ["wtype", "-M", "alt", "-k", "Left", "-m", "alt"]

# Optional terminal emulator for Terminal=true desktop entries
# terminal = "foot"

# Pinned applications shown on the left side of the dock
[[pinned]]
desktop_id = "firefox"
name = "Firefox"
icon = "firefox"
app_id = "firefox"

[[pinned]]
desktop_id = "org.gnome.Nautilus"
name = "Files"
icon = "system-file-manager"
app_id = "org.gnome.Nautilus"
match_app_ids = ["nautilus"]

[[pinned]]
desktop_id = "foot"
name = "Terminal"
icon = "utilities-terminal"
app_id = "foot"
match_app_ids = ["Alacritty", "kitty"]

[[pinned]]
desktop_id = "code"
name = "Code"
icon = "visual-studio-code"
app_id = "code"
match_app_ids = ["Code", "code-oss"]
"#
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_config_toml_parses_and_validates() {
        let parsed = Config::from_toml_str(Config::default_config_toml()).unwrap();
        assert_eq!(parsed, Config::default());
    }

    #[test]
    fn partial_toml_uses_defaults() {
        let toml = r#"
icon_size = 56
theme = "dark"
back_action = "alt-left"
"#;
        let parsed = Config::from_toml_str(toml).unwrap();
        assert_eq!(parsed.icon_size, 56);
        assert_eq!(parsed.theme, ThemeMode::Dark);
        assert_eq!(parsed.back_action, BackAction::AltLeft);
        assert!(parsed.show_close_button);
        assert!(parsed.show_back_button);
    }

    #[test]
    fn rejects_invalid_opacity() {
        let err = Config::from_toml_str("opacity = 1.5").unwrap_err();
        assert!(err.contains("opacity"));
    }

    #[test]
    fn rejects_command_back_action_without_command() {
        let err = Config::from_toml_str("back_action = \"command\"").unwrap_err();
        assert!(err.contains("back_command"));
    }

    #[test]
    fn rejects_empty_pinned_entry() {
        let err = Config::from_toml_str("[[pinned]]\nname = \"Broken\"\n").unwrap_err();
        assert!(err.contains("pinned[0]"));
    }
}
