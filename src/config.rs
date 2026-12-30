use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RgbaColor {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: Option<f64>,
}

impl RgbaColor {
    /// Parses `#RGB`, `#RRGGBB`, `#RRGGBBAA`, `rgb(r, g, b)`, or `rgba(r, g, b, a)`.
    pub fn parse(raw: &str) -> Result<Self, String> {
        let s = raw.trim();
        if let Some(hex) = s.strip_prefix('#') {
            return match hex.len() {
                3 => {
                    let r = parse_hex_nibble(&hex[0..1])?;
                    let g = parse_hex_nibble(&hex[1..2])?;
                    let b = parse_hex_nibble(&hex[2..3])?;
                    Ok(Self { r, g, b, a: None })
                }
                6 => {
                    let r = parse_hex_byte(&hex[0..2])?;
                    let g = parse_hex_byte(&hex[2..4])?;
                    let b = parse_hex_byte(&hex[4..6])?;
                    Ok(Self { r, g, b, a: None })
                }
                8 => {
                    let r = parse_hex_byte(&hex[0..2])?;
                    let g = parse_hex_byte(&hex[2..4])?;
                    let b = parse_hex_byte(&hex[4..6])?;
                    let a = f64::from(parse_hex_byte(&hex[6..8])?) / 255.0;
                    Ok(Self {
                        r,
                        g,
                        b,
                        a: Some(a),
                    })
                }
                _ => Err(format!(
                    "invalid hex color '{raw}': expected #RGB, #RRGGBB, or #RRGGBBAA"
                )),
            };
        }

        let lower = s.to_ascii_lowercase();
        if let Some(inner) = lower
            .strip_prefix("rgba(")
            .and_then(|v| v.strip_suffix(')'))
        {
            let parts: Vec<&str> = inner.split(',').map(str::trim).collect();
            if parts.len() != 4 {
                return Err(format!(
                    "invalid rgba() color '{raw}': expected 4 comma-separated components"
                ));
            }
            let r = parse_u8_channel(parts[0], raw)?;
            let g = parse_u8_channel(parts[1], raw)?;
            let b = parse_u8_channel(parts[2], raw)?;
            let a: f64 = parts[3]
                .parse()
                .map_err(|_| format!("invalid alpha value in '{raw}'"))?;
            if !a.is_finite() || !(0.0..=1.0).contains(&a) {
                return Err(format!(
                    "invalid alpha value in '{raw}': must be between 0.0 and 1.0"
                ));
            }
            return Ok(Self {
                r,
                g,
                b,
                a: Some(a),
            });
        }

        if let Some(inner) = lower.strip_prefix("rgb(").and_then(|v| v.strip_suffix(')')) {
            let parts: Vec<&str> = inner.split(',').map(str::trim).collect();
            if parts.len() != 3 {
                return Err(format!(
                    "invalid rgb() color '{raw}': expected 3 comma-separated components"
                ));
            }
            let r = parse_u8_channel(parts[0], raw)?;
            let g = parse_u8_channel(parts[1], raw)?;
            let b = parse_u8_channel(parts[2], raw)?;
            return Ok(Self { r, g, b, a: None });
        }

        Err(format!(
            "invalid color '{raw}': use #RGB, #RRGGBB, #RRGGBBAA, rgb(...), or rgba(...)"
        ))
    }

    /// Relative perceptual luminance in `0.0..=1.0`.
    pub fn luminance(self) -> f64 {
        (0.2126 * f64::from(self.r) + 0.7152 * f64::from(self.g) + 0.0722 * f64::from(self.b))
            / 255.0
    }

    /// Shifts RGB brightness by `delta` (`-1.0..=1.0`) and returns a CSS `rgba(...)` string.
    pub fn to_css_rgba_shifted(self, delta: f64, alpha: f64) -> String {
        let shift = |c: u8| -> u8 {
            if delta >= 0.0 {
                (f64::from(c) + (255.0 - f64::from(c)) * delta)
                    .round()
                    .clamp(0.0, 255.0) as u8
            } else {
                (f64::from(c) * (1.0 + delta)).round().clamp(0.0, 255.0) as u8
            }
        };
        format!(
            "rgba({}, {}, {}, {:.2})",
            shift(self.r),
            shift(self.g),
            shift(self.b),
            alpha.clamp(0.0, 1.0)
        )
    }
}

fn parse_hex_nibble(s: &str) -> Result<u8, String> {
    let val = u8::from_str_radix(s, 16).map_err(|_| format!("invalid hex digit '{s}'"))?;
    Ok(val * 17)
}

fn parse_hex_byte(s: &str) -> Result<u8, String> {
    u8::from_str_radix(s, 16).map_err(|_| format!("invalid hex byte '{s}'"))
}

fn parse_u8_channel(s: &str, raw: &str) -> Result<u8, String> {
    s.parse::<u8>()
        .map_err(|_| format!("invalid RGB channel '{s}' in '{raw}': expected 0..=255"))
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Config {
    /// Icon width/height in logical pixels (20..=128).
    pub icon_size: i32,
    /// Horizontal padding inside the floating dock pill.
    pub padding_x: i32,
    /// Vertical padding inside the floating dock pill.
    pub padding_y: i32,
    /// Spacing between dock items.
    pub item_spacing: i32,
    /// Gap between the left/right screen edges and the floating dock pill.
    pub outer_padding_x: i32,
    /// Gap between the bottom screen edge and the floating dock pill.
    pub margin_bottom: i32,
    /// Optional explicit maximum dock width in logical pixels (160..=4096).
    pub max_width: Option<i32>,
    /// Automatically scale down padding, icons, and spacing to fit the target display width.
    pub fit_to_screen: bool,
    /// Corner radius of the dock pill.
    pub corner_radius: i32,
    /// Custom background color (`#RGB`, `#RRGGBB`, `#RRGGBBAA`, `rgb(...)`, `rgba(...)`).
    /// When omitted, uses the built-in frosted dark/light glass palette.
    pub bg_color: Option<String>,
    /// Glass background opacity (0.1..=1.0). Applied when `bg_color` has no explicit alpha.
    pub opacity: f64,
    /// Visual theme: "auto", "dark", or "light".
    pub theme: ThemeMode,
    /// Optional GTK icon theme (icon pack) name override, e.g. "Papirus-Dark".
    /// When unset, auto-detects from GTK4/GTK3/KDE/gsettings.
    pub icon_theme: Option<String>,
    /// Wayland layer-shell layer: "top" or "overlay".
    pub layer: LayerMode,
    /// Reserve space so niri tiles windows above the dock instead of behind it.
    /// Automatically ignored while `auto_hide = true`.
    pub exclusive_zone: bool,
    /// Optional output connector name (e.g. "eDP-1", "HDMI-A-1", "all", or comma-separated list).
    /// None lets the compositor pick a single default output (unless `monitors` is set).
    pub monitor: Option<String>,
    /// Optional list of output connector names or model substrings (e.g. ["eDP-1", "HDMI-A-1"]).
    /// Overrides `monitor` when non-empty.
    pub monitors: Vec<String>,
    /// Multi-monitor behavior: "dependent" (mirror base config on every target monitor,
    /// with per-monitor auto-hide) or "independent" (apply per-monitor overrides/configs).
    pub multi_monitor_mode: MultiMonitorMode,
    /// Per-monitor overrides used when `multi_monitor_mode = "independent"`.
    pub monitor_configs: Vec<MonitorConfig>,
    /// Automatically slide the dock down when idle and reveal on hover, tap, or swipe up.
    pub auto_hide: bool,
    /// Delay before hiding after pointer leaves or touch interaction finishes (0..=10000 ms).
    pub auto_hide_delay_ms: u64,
    /// Height in logical pixels of the bottom-edge reveal sensor strip (4..=48).
    pub auto_hide_trigger_height: i32,
    /// Width in logical pixels of the bottom-edge reveal sensor strip (64..=800).
    pub auto_hide_trigger_width: i32,
    /// Show a subtle iPadOS home-indicator grabber pill when auto-hidden.
    pub auto_hide_show_handle: bool,
    /// Custom color for the auto-hide grabber pill (`#RGB`, `#RRGGBB`, `#RRGGBBAA`, `rgb(...)`, `rgba(...)`).
    /// When omitted, uses the built-in dark/light glass indicator color.
    pub auto_hide_handle_color: Option<String>,
    /// Keep the dock visible when no windows are open on niri.
    pub auto_hide_keep_visible_when_empty: bool,
    /// Enable touchscreen optimizations (larger hit targets, long-press menus, swipe gestures).
    pub touch_mode: bool,
    /// Minimum clickable/tappable button dimension in logical pixels when `touch_mode = true` (28..=96).
    pub touch_min_target: i32,
    /// Long-press duration in milliseconds to open an app's context menu on touch (200..=2000).
    pub long_press_ms: u32,
    /// Toggle niri overview when swiping up past the screen center (or configured range) on touch.
    /// Works whether the dock is currently hidden or shown.
    pub swipe_up_overview: bool,
    /// Fraction of monitor logical height to swipe upward to trigger overview (0.1..=0.95; default 0.5 = center).
    pub swipe_up_overview_ratio: f64,
    /// Optional explicit upward swipe distance in logical pixels (40..=2000); overrides `swipe_up_overview_ratio`.
    pub swipe_up_overview_distance: Option<i32>,
    /// Show hover tooltips above icons and buttons.
    pub show_tooltips: bool,
    /// Show iPadOS-style running indicator dots/pills under open apps.
    pub show_running_dots: bool,
    /// Show unpinned running apps between pinned apps and the right action buttons.
    pub show_unpinned_running: bool,
    /// Show the full-display App Drawer button on the dock.
    pub show_app_drawer: bool,
    /// Show the macOS-stack-style System & Tray button on the dock.
    pub show_tray_button: bool,
    /// Enable the built-in `idock_*` magic variables (polled on demand when tray is open or queried).
    pub stats_enabled: bool,
    /// Enable the D-Bus StatusNotifierItem (SNI) system tray inside the tray popup.
    pub enable_system_tray: bool,
    /// Refresh interval in ms for live stats while the tray popup is open (250..=60000).
    pub stats_interval_ms: u64,
    /// Refresh interval in ms for `idock_time` while the tray popup is open (250..=60000).
    pub time_interval_ms: u64,
    /// Show the clickable weekday/date pill to the right of the live clock in System & Tray.
    pub show_date: bool,
    /// strftime format string for the date pill (default `"%a %d/%m/%Y"`, e.g. `"Wed 30/12/2026"`).
    pub date_format: String,
    /// Show the Back button on the right side of the dock.
    pub show_back_button: bool,
    /// Show the Close Active Window button on the right side of the dock.
    pub show_close_button: bool,
    /// Behavior when tapping/clicking the Back button.
    pub back_action: ButtonAction,
    /// Custom command executed when `back_action = "command"`.
    pub back_command: Vec<String>,
    /// Behavior when press-and-holding the Back button.
    pub back_hold_action: ButtonAction,
    /// Custom command executed when `back_hold_action = "command"`.
    pub back_hold_command: Vec<String>,
    /// Behavior when tapping/clicking the Close (`×`) button.
    pub close_action: ButtonAction,
    /// Custom command executed when `close_action = "command"`.
    pub close_command: Vec<String>,
    /// Behavior when press-and-holding the Close (`×`) button.
    pub close_hold_action: ButtonAction,
    /// Custom command executed when `close_hold_action = "command"`.
    pub close_hold_command: Vec<String>,
    /// Skip niri's confirmation dialog when an action is set to `"quit-niri"`.
    pub quit_skip_confirmation: bool,
    /// Fall back to focusing the previous window if key injection (`wtype`/`ydotool`) is unavailable.
    pub back_fallback_to_previous_window: bool,
    /// Preferred terminal emulator for `.desktop` entries with `Terminal=true`.
    pub terminal: Option<String>,
    /// Hover/press/reveal transition speed in milliseconds (0..=1000).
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
pub enum MultiMonitorMode {
    #[default]
    Dependent,
    Independent,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct MonitorConfig {
    /// Connector name (e.g. "eDP-1", "HDMI-A-1") or model substring to match.
    pub monitor: String,
    /// Optional standalone TOML config file path (relative paths resolve against the main config directory).
    pub config: Option<PathBuf>,
    /// Inline config field overrides applied on top of `config` (or the main config).
    #[serde(flatten)]
    pub overrides: toml::Table,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MonitorSelection {
    Default,
    All,
    List(Vec<String>),
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "kebab-case")]
pub enum ButtonAction {
    /// Do nothing.
    None,
    /// Switch focus back to the previously focused window via niri IPC.
    #[default]
    FocusPrevious,
    /// Send Alt+Left via wtype/ydotool/dotool for browser and app Back navigation.
    AltLeft,
    /// Send XF86Back via wtype/ydotool/dotool.
    Xf86Back,
    /// Focus the column to the left via niri IPC.
    ColumnLeft,
    /// Close the currently focused window via niri IPC.
    CloseWindow,
    /// Suspend the system via `systemctl suspend`.
    Suspend,
    /// Exit niri via `Action::Quit` IPC.
    QuitNiri,
    /// Toggle the full-display App Drawer.
    AppDrawer,
    /// Run the button slot's configured `*_command` array.
    Command,
}

impl ButtonAction {
    pub fn label(self) -> &'static str {
        match self {
            ButtonAction::None => "No action",
            ButtonAction::FocusPrevious => "Back (Previous Window)",
            ButtonAction::AltLeft => "Back (Alt+Left)",
            ButtonAction::Xf86Back => "Back (XF86Back)",
            ButtonAction::ColumnLeft => "Back (Column Left)",
            ButtonAction::CloseWindow => "Close Active Window",
            ButtonAction::Suspend => "Suspend",
            ButtonAction::QuitNiri => "Exit niri",
            ButtonAction::AppDrawer => "App Drawer",
            ButtonAction::Command => "Custom Command",
        }
    }

    pub fn short_label(self) -> &'static str {
        match self {
            ButtonAction::None => "none",
            ButtonAction::FocusPrevious => "previous window",
            ButtonAction::AltLeft => "Alt+Left",
            ButtonAction::Xf86Back => "XF86Back",
            ButtonAction::ColumnLeft => "column left",
            ButtonAction::CloseWindow => "close window",
            ButtonAction::Suspend => "suspend",
            ButtonAction::QuitNiri => "exit niri",
            ButtonAction::AppDrawer => "app drawer",
            ButtonAction::Command => "custom command",
        }
    }

    pub fn needs_ipc(self) -> bool {
        matches!(
            self,
            ButtonAction::FocusPrevious
                | ButtonAction::ColumnLeft
                | ButtonAction::CloseWindow
                | ButtonAction::QuitNiri
        )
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
            outer_padding_x: 16,
            margin_bottom: 12,
            max_width: None,
            fit_to_screen: true,
            corner_radius: 26,
            bg_color: None,
            opacity: 0.72,
            theme: ThemeMode::Auto,
            icon_theme: None,
            layer: LayerMode::Top,
            exclusive_zone: false,
            monitor: None,
            monitors: Vec::new(),
            multi_monitor_mode: MultiMonitorMode::Dependent,
            monitor_configs: Vec::new(),
            auto_hide: true,
            auto_hide_delay_ms: 650,
            auto_hide_trigger_height: 10,
            auto_hide_trigger_width: 220,
            auto_hide_show_handle: true,
            auto_hide_handle_color: None,
            auto_hide_keep_visible_when_empty: true,
            touch_mode: true,
            touch_min_target: 48,
            long_press_ms: 450,
            swipe_up_overview: true,
            swipe_up_overview_ratio: 0.5,
            swipe_up_overview_distance: None,
            show_tooltips: true,
            show_running_dots: true,
            show_unpinned_running: false,
            show_app_drawer: true,
            show_tray_button: true,
            stats_enabled: true,
            enable_system_tray: true,
            stats_interval_ms: 2000,
            time_interval_ms: 1000,
            show_date: true,
            date_format: crate::system_stats::DEFAULT_DATE_FORMAT.to_string(),
            show_back_button: true,
            show_close_button: true,
            back_action: ButtonAction::FocusPrevious,
            back_command: Vec::new(),
            back_hold_action: ButtonAction::None,
            back_hold_command: Vec::new(),
            close_action: ButtonAction::CloseWindow,
            close_command: Vec::new(),
            close_hold_action: ButtonAction::Suspend,
            close_hold_command: Vec::new(),
            quit_skip_confirmation: false,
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

    pub fn parsed_bg_color(&self) -> Result<Option<RgbaColor>, String> {
        match self.bg_color.as_deref() {
            Some(raw) if !raw.trim().is_empty() => RgbaColor::parse(raw).map(Some),
            _ => Ok(None),
        }
    }

    pub fn parsed_auto_hide_handle_color(&self) -> Result<Option<RgbaColor>, String> {
        match self.auto_hide_handle_color.as_deref() {
            Some(raw) if !raw.trim().is_empty() => RgbaColor::parse(raw).map(Some),
            _ => Ok(None),
        }
    }

    pub fn validate(&self) -> Result<(), String> {
        if !(20..=128).contains(&self.icon_size) {
            return Err(format!(
                "icon_size must be between 20 and 128, got {}",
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
        if !(0..=64).contains(&self.outer_padding_x) {
            return Err(format!(
                "outer_padding_x must be between 0 and 64, got {}",
                self.outer_padding_x
            ));
        }
        if !(0..=256).contains(&self.margin_bottom) {
            return Err(format!(
                "margin_bottom must be between 0 and 256, got {}",
                self.margin_bottom
            ));
        }
        if let Some(max_w) = self.max_width {
            if !(160..=4096).contains(&max_w) {
                return Err(format!(
                    "max_width must be between 160 and 4096, got {max_w}"
                ));
            }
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
        self.parsed_bg_color()?;
        self.parsed_auto_hide_handle_color()?;
        if self.auto_hide_delay_ms > 10_000 {
            return Err(format!(
                "auto_hide_delay_ms must be <= 10000, got {}",
                self.auto_hide_delay_ms
            ));
        }
        if !(4..=48).contains(&self.auto_hide_trigger_height) {
            return Err(format!(
                "auto_hide_trigger_height must be between 4 and 48, got {}",
                self.auto_hide_trigger_height
            ));
        }
        if !(64..=800).contains(&self.auto_hide_trigger_width) {
            return Err(format!(
                "auto_hide_trigger_width must be between 64 and 800, got {}",
                self.auto_hide_trigger_width
            ));
        }
        if !(28..=96).contains(&self.touch_min_target) {
            return Err(format!(
                "touch_min_target must be between 28 and 96, got {}",
                self.touch_min_target
            ));
        }
        if !(200..=2000).contains(&self.long_press_ms) {
            return Err(format!(
                "long_press_ms must be between 200 and 2000, got {}",
                self.long_press_ms
            ));
        }
        if !self.swipe_up_overview_ratio.is_finite()
            || !(0.1..=0.95).contains(&self.swipe_up_overview_ratio)
        {
            return Err(format!(
                "swipe_up_overview_ratio must be between 0.1 and 0.95, got {}",
                self.swipe_up_overview_ratio
            ));
        }
        if let Some(dist) = self.swipe_up_overview_distance {
            if !(40..=2000).contains(&dist) {
                return Err(format!(
                    "swipe_up_overview_distance must be between 40 and 2000, got {dist}"
                ));
            }
        }
        if self.animation_duration_ms > 1000 {
            return Err(format!(
                "animation_duration_ms must be <= 1000, got {}",
                self.animation_duration_ms
            ));
        }
        if !(250..=60_000).contains(&self.stats_interval_ms) {
            return Err(format!(
                "stats_interval_ms must be between 250 and 60000, got {}",
                self.stats_interval_ms
            ));
        }
        if !(250..=60_000).contains(&self.time_interval_ms) {
            return Err(format!(
                "time_interval_ms must be between 250 and 60000, got {}",
                self.time_interval_ms
            ));
        }
        if self.date_format.trim().is_empty() {
            return Err("date_format must not be empty".to_string());
        }
        for (action_name, action, cmd_name, cmd) in [
            (
                "back_action",
                self.back_action,
                "back_command",
                &self.back_command,
            ),
            (
                "back_hold_action",
                self.back_hold_action,
                "back_hold_command",
                &self.back_hold_command,
            ),
            (
                "close_action",
                self.close_action,
                "close_command",
                &self.close_command,
            ),
            (
                "close_hold_action",
                self.close_hold_action,
                "close_hold_command",
                &self.close_hold_command,
            ),
        ] {
            if action == ButtonAction::Command
                && cmd.first().map(|s| s.trim().is_empty()).unwrap_or(true)
            {
                return Err(format!(
                    "{cmd_name} must contain at least one executable when {action_name} = \"command\""
                ));
            }
        }
        for (idx, item) in self.monitor_configs.iter().enumerate() {
            if item.monitor.trim().is_empty() {
                return Err(format!("monitor_configs[{idx}] must set monitor"));
            }
            if let Some(ref cfg_path) = item.config {
                if cfg_path.as_os_str().is_empty() {
                    return Err(format!(
                        "monitor_configs[{idx}].config must not be an empty path"
                    ));
                }
            } else {
                // Validate inline overrides immediately against the base config.
                self.merge_monitor_override(item, &item.monitor, None)?;
            }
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

    /// Resolves which monitors should host a dock window.
    pub fn target_monitor_specs(&self) -> MonitorSelection {
        let non_empty: Vec<String> = self
            .monitors
            .iter()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();
        if !non_empty.is_empty() {
            if non_empty
                .iter()
                .any(|s| s.eq_ignore_ascii_case("all") || s == "*")
            {
                return MonitorSelection::All;
            }
            return MonitorSelection::List(non_empty);
        }

        if let Some(raw) = self
            .monitor
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            let parts: Vec<String> = raw
                .split(',')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .collect();
            if parts
                .iter()
                .any(|s| s.eq_ignore_ascii_case("all") || s == "*")
            {
                return MonitorSelection::All;
            }
            if !parts.is_empty() {
                return MonitorSelection::List(parts);
            }
        }

        if self.multi_monitor_mode == MultiMonitorMode::Independent
            && !self.monitor_configs.is_empty()
        {
            let specs: Vec<String> = self
                .monitor_configs
                .iter()
                .map(|mc| mc.monitor.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect();
            if !specs.is_empty() {
                return MonitorSelection::List(specs);
            }
        }

        MonitorSelection::Default
    }

    /// Resolves the effective `Config` for a given connected monitor.
    /// In `dependent` mode, returns a clone of the base config pinned to that connector.
    /// In `independent` mode, merges the first matching `[[monitor_configs]]` entry (optional
    /// standalone file plus inline field overrides) on top of the base config.
    pub fn resolve_for_monitor(
        &self,
        connector: Option<&str>,
        model: Option<&str>,
        description: Option<&str>,
        base_config_path: Option<&Path>,
    ) -> Result<Self, String> {
        let mut resolved = if self.multi_monitor_mode == MultiMonitorMode::Independent {
            let matched = self.find_monitor_config(connector, model, description);
            if let Some(entry) = matched {
                self.merge_monitor_override(
                    entry,
                    connector.unwrap_or(&entry.monitor),
                    base_config_path,
                )?
            } else {
                self.clone()
            }
        } else {
            self.clone()
        };

        if let Some(conn) = connector.map(str::trim).filter(|s| !s.is_empty()) {
            resolved.monitor = Some(conn.to_string());
        }
        resolved.monitors.clear();
        resolved.monitor_configs.clear();
        Ok(resolved)
    }

    fn find_monitor_config(
        &self,
        connector: Option<&str>,
        model: Option<&str>,
        description: Option<&str>,
    ) -> Option<&MonitorConfig> {
        if let Some(conn) = connector.map(str::trim).filter(|s| !s.is_empty()) {
            if let Some(exact) = self
                .monitor_configs
                .iter()
                .find(|entry| entry.monitor.trim().eq_ignore_ascii_case(conn))
            {
                return Some(exact);
            }
        }
        self.monitor_configs.iter().find(|entry| {
            let needle = entry.monitor.trim().to_ascii_lowercase();
            if needle.is_empty() {
                return false;
            }
            if needle == "all" || needle == "*" {
                return true;
            }
            let model_hit = model
                .map(|m| m.to_ascii_lowercase().contains(&needle))
                .unwrap_or(false);
            let desc_hit = description
                .map(|d| d.to_ascii_lowercase().contains(&needle))
                .unwrap_or(false);
            model_hit || desc_hit
        })
    }

    fn merge_monitor_override(
        &self,
        entry: &MonitorConfig,
        connector: &str,
        base_config_path: Option<&Path>,
    ) -> Result<Self, String> {
        let mut base_table = if let Some(ref rel_or_abs) = entry.config {
            let full_path = if rel_or_abs.is_absolute() {
                rel_or_abs.clone()
            } else if let Some(parent) = base_config_path.and_then(Path::parent) {
                parent.join(rel_or_abs)
            } else {
                rel_or_abs.clone()
            };
            let content = fs::read_to_string(&full_path).map_err(|e| {
                format!(
                    "failed to read monitor config {} for '{connector}': {e}",
                    full_path.display()
                )
            })?;
            toml::from_str::<toml::Table>(&content).map_err(|e| {
                format!(
                    "failed to parse monitor config {} for '{connector}': {e}",
                    full_path.display()
                )
            })?
        } else {
            let val = toml::Value::try_from(self)
                .map_err(|e| format!("failed to serialize base config for '{connector}': {e}"))?;
            val.as_table().cloned().unwrap_or_default()
        };

        base_table.remove("monitors");
        base_table.remove("multi_monitor_mode");
        base_table.remove("monitor_configs");

        for (key, value) in &entry.overrides {
            if matches!(
                key.as_str(),
                "monitor" | "config" | "monitors" | "multi_monitor_mode" | "monitor_configs"
            ) {
                continue;
            }
            base_table.insert(key.clone(), value.clone());
        }
        base_table.insert(
            "monitor".to_string(),
            toml::Value::String(connector.to_string()),
        );

        let merged: Self = toml::Value::Table(base_table)
            .try_into()
            .map_err(|e| format!("invalid monitor override for '{connector}': {e}"))?;
        merged.validate()?;
        Ok(merged)
    }

    pub fn default_config_toml() -> &'static str {
        r##"# idock configuration (~/.config/idock/config.toml)
# iPadOS-style floating dock for niri on Arch Linux / Arch Linux ARM

# Layout & appearance
icon_size = 48            # logical pixels (20..=128)
padding_x = 14
padding_y = 10
item_spacing = 8
outer_padding_x = 16      # side gap between screen edge and dock pill
margin_bottom = 12
fit_to_screen = true      # auto-scale & enable horizontal scroll on narrow screens
# max_width = 375         # optional explicit width cap in logical pixels (160..=4096)
corner_radius = 26
# bg_color = "#1e1e2e"    # #RGB, #RRGGBB, #RRGGBBAA, rgb(...), or rgba(...)
opacity = 0.72            # applied when bg_color is unset or has no alpha
theme = "auto"            # "auto" | "dark" | "light"
# icon_theme = "Papirus-Dark" # override GTK icon pack (auto-detected if unset)
layer = "top"             # "top" | "overlay"
exclusive_zone = false    # true reserves space when auto_hide = false
animation_duration_ms = 140
# monitor = "eDP-1"       # connector name, comma list ("eDP-1,HDMI-A-1"), or "all"
# monitors = ["eDP-1", "HDMI-A-1"] # explicit list (overrides `monitor` when non-empty)
multi_monitor_mode = "dependent"   # "dependent" (mirrored) | "independent" (per-monitor configs)
# [[monitor_configs]]
# monitor = "HDMI-A-1"
# config = "external.toml" # optional standalone config file (relative to this config dir)
# icon_size = 56           # inline overrides apply on top of `config` or main config
# bg_color = "#11111b"
# [[monitor_configs.pinned]]
# desktop_id = "firefox"
# name = "Firefox"
# icon = "firefox"

# Auto-hide (hover bottom edge, tap handle, or swipe up to reveal; swipe down to hide)
auto_hide = true
auto_hide_delay_ms = 650
auto_hide_trigger_height = 10
auto_hide_trigger_width = 220
auto_hide_show_handle = true
# auto_hide_handle_color = "#ffffffcc" # optional grabber bar color (#RGB, #RRGGBB, #RRGGBBAA, rgb/rgba)
auto_hide_keep_visible_when_empty = true

# Touch compatibility
touch_mode = true         # larger tap targets, long-press menus, swipe gestures
touch_min_target = 48     # minimum button size in logical pixels (28..=96)
long_press_ms = 450       # hold duration to open app menu on touchscreen
swipe_up_overview = true  # swipe up (hidden or shown) to toggle niri overview
swipe_up_overview_ratio = 0.5 # fraction of display height (0.1..=0.95; 0.5 = center)
# swipe_up_overview_distance = 260 # optional explicit logical px override (40..=2000)

# Visibility options
show_tooltips = true
show_running_dots = true
show_unpinned_running = false
show_app_drawer = true
show_tray_button = true
show_back_button = true
show_close_button = true

# Magic variables (idock_cpu, idock_ram, idock_disk, idock_battery, idock_temps,
# idock_net, idock_time, idock_config_dir, idock_cmd, idock_executable) & system tray
stats_enabled = true      # polled on demand when tray popup is open or via `idock get/state`
enable_system_tray = true # StatusNotifierItem (SNI) background apps inside the tray popup
stats_interval_ms = 2000  # live stats refresh while tray popup is open (250..=60000)
time_interval_ms = 1000   # idock_time refresh while tray popup is open (250..=60000)
show_date = true           # show clickable weekday/date pill right of the clock
date_format = "%a %d/%m/%Y" # strftime format (e.g. "%a %d/%m/%Y", "%A %d/%m/%Y", "%d/%m/%Y")

# Right-side button actions (usable for back_action, back_hold_action, close_action, close_hold_action):
# - "none"           : disabled
# - "focus-previous" : switch to the previously focused window via niri IPC (no extra deps)
# - "alt-left"       : send Alt+Left via wtype/ydotool/dotool for browser/app navigation
# - "xf86-back"      : send XF86Back via wtype/ydotool/dotool
# - "column-left"    : focus the column to the left in niri
# - "close-window"   : close the focused window via niri IPC
# - "suspend"        : run `systemctl suspend`
# - "quit-niri"      : exit niri via Action::Quit IPC (see quit_skip_confirmation)
# - "app-drawer"     : toggle the full-display App Drawer
# - "command"        : run the matching `*_command` list below
back_action = "focus-previous"
# back_command = ["wtype", "-M", "alt", "-k", "Left", "-m", "alt"]
back_hold_action = "none"
# back_hold_command = ["swaylock"]
back_fallback_to_previous_window = true

close_action = "close-window"
# close_command = ["niri", "msg", "action", "close-window"]
close_hold_action = "suspend"
# close_hold_command = ["systemctl", "poweroff"]
quit_skip_confirmation = false # applies when an action is set to "quit-niri"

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
"##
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
        let toml = r##"
icon_size = 56
icon_theme = "Papirus-Dark"
bg_color = "#1e1e2e"
monitor = "HDMI-A-1"
auto_hide = false
touch_mode = true
theme = "dark"
back_action = "alt-left"
back_hold_action = "quit-niri"
close_hold_action = "command"
close_hold_command = ["systemctl", "poweroff"]
quit_skip_confirmation = true
"##;
        let parsed = Config::from_toml_str(toml).unwrap();
        assert_eq!(parsed.icon_size, 56);
        assert_eq!(parsed.icon_theme.as_deref(), Some("Papirus-Dark"));
        assert_eq!(parsed.bg_color.as_deref(), Some("#1e1e2e"));
        assert_eq!(parsed.monitor.as_deref(), Some("HDMI-A-1"));
        assert!(!parsed.auto_hide);
        assert!(parsed.touch_mode);
        assert_eq!(parsed.theme, ThemeMode::Dark);
        assert_eq!(parsed.back_action, ButtonAction::AltLeft);
        assert_eq!(parsed.back_hold_action, ButtonAction::QuitNiri);
        assert_eq!(parsed.close_action, ButtonAction::CloseWindow);
        assert_eq!(parsed.close_hold_action, ButtonAction::Command);
        assert_eq!(
            parsed.close_hold_command,
            vec!["systemctl".to_string(), "poweroff".to_string()]
        );
        assert!(parsed.quit_skip_confirmation);
        assert!(parsed.show_close_button);
        assert!(parsed.show_back_button);
    }

    #[test]
    fn parses_hex_and_rgb_colors() {
        let c3 = RgbaColor::parse("#abc").unwrap();
        assert_eq!((c3.r, c3.g, c3.b, c3.a), (0xaa, 0xbb, 0xcc, None));

        let c6 = RgbaColor::parse("#1e1e2e").unwrap();
        assert_eq!((c6.r, c6.g, c6.b, c6.a), (0x1e, 0x1e, 0x2e, None));
        assert!(c6.luminance() < 0.2);

        let c8 = RgbaColor::parse("#ffffffcc").unwrap();
        assert_eq!((c8.r, c8.g, c8.b), (255, 255, 255));
        assert!((c8.a.unwrap() - 0.8).abs() < 0.01);
        assert!(c8.luminance() > 0.9);

        let rgb = RgbaColor::parse("rgb(20, 40, 80)").unwrap();
        assert_eq!((rgb.r, rgb.g, rgb.b, rgb.a), (20, 40, 80, None));

        let rgba = RgbaColor::parse("rgba(240, 244, 250, 0.65)").unwrap();
        assert_eq!((rgba.r, rgba.g, rgba.b), (240, 244, 250));
        assert!((rgba.a.unwrap() - 0.65).abs() < 0.001);
    }

    #[test]
    fn rejects_invalid_bg_color_and_bounds() {
        assert!(Config::from_toml_str("bg_color = \"not-a-color\"").is_err());
        assert!(Config::from_toml_str("bg_color = \"#12345\"").is_err());
        assert!(Config::from_toml_str("bg_color = \"rgba(0,0,0,2.0)\"").is_err());
        assert!(Config::from_toml_str("auto_hide_handle_color = \"not-a-color\"").is_err());
        assert!(Config::from_toml_str("auto_hide_handle_color = \"#12345\"").is_err());
        assert!(Config::from_toml_str("auto_hide_handle_color = \"#ff6961cc\"").is_ok());
        assert!(Config::from_toml_str("date_format = \"   \"").is_err());
        assert!(Config::from_toml_str("date_format = \"%A %d/%m/%Y\"").is_ok());
        assert!(Config::from_toml_str("opacity = 1.5").is_err());
        assert!(Config::from_toml_str("auto_hide_trigger_height = 2").is_err());
        assert!(Config::from_toml_str("touch_min_target = 16").is_err());
        assert!(Config::from_toml_str("max_width = 100").is_err());
        assert!(Config::from_toml_str("long_press_ms = 50").is_err());
        assert!(Config::from_toml_str("swipe_up_overview_ratio = 0.05").is_err());
        assert!(Config::from_toml_str("swipe_up_overview_ratio = 1.0").is_err());
        assert!(Config::from_toml_str("swipe_up_overview_ratio = 0.45").is_ok());
        assert!(Config::from_toml_str("swipe_up_overview_distance = 10").is_err());
        assert!(Config::from_toml_str("swipe_up_overview_distance = 240").is_ok());
        assert!(Config::from_toml_str("icon_size = 20\ntouch_min_target = 28").is_ok());
    }

    #[test]
    fn rejects_command_button_actions_without_command() {
        for (action_key, cmd_key) in [
            ("back_action", "back_command"),
            ("back_hold_action", "back_hold_command"),
            ("close_action", "close_command"),
            ("close_hold_action", "close_hold_command"),
        ] {
            let err = Config::from_toml_str(&format!("{action_key} = \"command\"")).unwrap_err();
            assert!(err.contains(cmd_key), "expected {cmd_key} in {err}");
        }
    }

    #[test]
    fn rejects_empty_pinned_entry() {
        let err = Config::from_toml_str("[[pinned]]\nname = \"Broken\"\n").unwrap_err();
        assert!(err.contains("pinned[0]"));
    }

    #[test]
    fn resolves_target_monitors_and_independent_overrides() {
        let cfg = Config::default();
        assert_eq!(cfg.target_monitor_specs(), MonitorSelection::Default);

        let all_cfg = Config::from_toml_str("monitor = \"all\"").unwrap();
        assert_eq!(all_cfg.target_monitor_specs(), MonitorSelection::All);

        let csv_cfg = Config::from_toml_str("monitor = \"eDP-1, HDMI-A-1\"").unwrap();
        assert_eq!(
            csv_cfg.target_monitor_specs(),
            MonitorSelection::List(vec!["eDP-1".into(), "HDMI-A-1".into()])
        );

        let indep_toml = r##"
icon_size = 44
bg_color = "#1e1e2e"
multi_monitor_mode = "independent"

[[monitor_configs]]
monitor = "HDMI-A-1"
icon_size = 60
bg_color = "#f5f5fa"
touch_mode = false

[[monitor_configs.pinned]]
desktop_id = "code"
name = "Code"
icon = "visual-studio-code"
"##;
        let indep = Config::from_toml_str(indep_toml).unwrap();
        assert_eq!(
            indep.target_monitor_specs(),
            MonitorSelection::List(vec!["HDMI-A-1".into()])
        );

        let hdmi = indep
            .resolve_for_monitor(Some("HDMI-A-1"), None, None, None)
            .unwrap();
        assert_eq!(hdmi.monitor.as_deref(), Some("HDMI-A-1"));
        assert_eq!(hdmi.icon_size, 60);
        assert_eq!(hdmi.bg_color.as_deref(), Some("#f5f5fa"));
        assert!(!hdmi.touch_mode);
        assert_eq!(hdmi.pinned.len(), 1);
        assert_eq!(hdmi.pinned[0].desktop_id, "code");

        let fallback = indep
            .resolve_for_monitor(Some("eDP-1"), None, None, None)
            .unwrap();
        assert_eq!(fallback.icon_size, 44);
        assert_eq!(fallback.bg_color.as_deref(), Some("#1e1e2e"));
        assert!(fallback.touch_mode);
        assert_eq!(fallback.pinned.len(), 4);

        let mut dep = indep.clone();
        dep.multi_monitor_mode = MultiMonitorMode::Dependent;
        let dep_hdmi = dep
            .resolve_for_monitor(Some("HDMI-A-1"), None, None, None)
            .unwrap();
        assert_eq!(dep_hdmi.icon_size, 44);
        assert_eq!(dep_hdmi.pinned.len(), 4);
    }

    #[test]
    fn rejects_invalid_monitor_override() {
        let bad = r##"
multi_monitor_mode = "independent"
[[monitor_configs]]
monitor = "HDMI-A-1"
icon_size = 999
"##;
        assert!(Config::from_toml_str(bad).is_err());

        let empty_mon = r##"
[[monitor_configs]]
monitor = "  "
"##;
        assert!(Config::from_toml_str(empty_mon).is_err());
    }
}
