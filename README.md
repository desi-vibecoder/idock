# idock

An **iPadOS-style floating dock** built in **Rust** with **GTK4** and **gtk4-layer-shell** for the **niri** Wayland compositor on **Arch Linux (`x86_64`)** and **Arch Linux ARM (`aarch64`)**.

```
╭─────────────────────────────────────────────────────────────────╮
│  [Firefox]  [Files]  [Terminal]  [Code]   │   ⠿     ‹     ×     │
│      ▬         •                                                │
╰─────────────────────────────────────────────────────────────────╯
   Left: Pinned apps (running dot / pill)    Right: Drawer, Back & Close
```

## Features

- **iPadOS frosted-glass floating pill** — rounded translucent dock anchored bottom-center with soft shadow, top specular edge, smooth hover/tap animations, and automatic dark/light theme support.
- **Touch-compatible** — generous minimum tap targets (`touch_min_target = 48`), long-press context menus (`GestureLongPress`), tap/swipe-up to reveal from the bottom indicator bar, swipe-down on the dock to hide, and touch-friendly popover rows.
- **Auto-hide** — slides away smoothly after `auto_hide_delay_ms`, shrinking to a subtle iPadOS home-indicator grabber strip so apps underneath keep full click/touch access. Stays visible while hovering, holding a menu or app drawer open, or when no windows are open on niri (`auto_hide_keep_visible_when_empty = true`).
- **Display selection & hotplug** — pin `idock` to a specific monitor by connector (`eDP-1`, `HDMI-A-1`) or model substring via `monitor = "..."` or `-m / --monitor`. List outputs with `idock --list-monitors`. Automatically moves onto the configured monitor when hot-plugged.
- **Configurable icon size, icon pack & background color** — tune `icon_size` (`20..=128`), `icon_theme` (or `--icon-theme`; auto-detects from GTK4, GTK3, KDE `kdeglobals`, or `gsettings` when unset, checking icon packs before absolute `.desktop` icon paths), `bg_color` (`#RGB`, `#RRGGBB`, `#RRGGBBAA`, `rgb(...)`, or `rgba(...)`), and `opacity` in `config.toml` or via CLI flags. When `theme = "auto"`, text/icon/dot contrast adapts automatically to your `bg_color` luminance.
- **Left: pinned application icons** — resolved directly from XDG `.desktop` files (including Flatpak exports), with crisp icon-theme lookup, running indicator dots, elongated focused pill, urgent highlight, window cycling on tap/click, and right-click / long-press popover menus (*Focus / Switch Windows*, *New Window*, *Close*).
- **Right: App Drawer, Back & Close Active Window buttons** — circular frosted controls rendered with razor-sharp HiDPI Cairo vectors (no extra icon theme required). Never steals keyboard focus (`keyboard_interactivity = None`), so actions always target the active window.
  - **App Drawer (`⠿`, toggle with `show_app_drawer = true`)** — opens a full-display `Overlay` launcher listing all visible installed `.desktop` applications with live search, kinetic touch scrolling, and Enter-to-launch; dismiss with `×`, `Escape`, or tapping empty space.
  - **Back (`‹`) & Close (`×`)** — configurable tap and press-and-hold actions in `config.toml` (`back_action`, `back_hold_action`, `close_action`, `close_hold_action`, plus matching `*_command` arrays). Defaults: Back focuses the previous window (`back_hold_action = "none"`); Close closes the active window on tap and runs `systemctl suspend` on hold.
- **Native niri IPC** — connects directly to `$NIRI_SOCKET` using JSON-lines over `EventStream` with automatic reconnection and forward compatibility across niri versions.

## Dependencies

### Arch Linux / Arch Linux ARM

```bash
sudo pacman -S --needed gtk4 gtk4-layer-shell cargo rust pkgconf
```

Optional (for browser/app `Alt+Left` or `XF86Back` key injection):

```bash
sudo pacman -S --needed wtype
# Alternatives: ydotool or dotool
```

## Build & Install

### From source

```bash
git clone https://github.com/desi-vibecoder/idock.git
cd idock
cargo build --release
sudo install -Dm755 target/release/idock /usr/local/bin/idock
```

### With `PKGBUILD` (x86_64 & aarch64)

```bash
cd packaging/arch
makepkg -si
```

> **Note:** Update `source` / `sha256sums` in [PKGBUILD](packaging/arch/PKGBUILD) once you cut a tagged release (`v0.1.0`), or switch to a local checkout for development builds.

## Running with niri

Add to `~/.config/niri/config.kdl` (see [packaging/niri/idock.kdl](packaging/niri/idock.kdl)):

```kdl
spawn-at-startup "idock"

layer-rule {
    match namespace="^idock$"
    geometry-corner-radius 26
}
```

Or run as a systemd user service (after installing to `/usr/bin/idock`):

```bash
systemctl --user enable --now idock.service
```

## Configuration

On first launch, `idock` writes a default configuration file to `~/.config/idock/config.toml` (or `$XDG_CONFIG_HOME/idock/config.toml`). See [examples/config.toml](examples/config.toml) for all options.

### Appearance, Display, Auto-Hide & Touch

```toml
# Specify display (run `idock --list-monitors` inside niri)
monitor = "eDP-1"

# Icon size (logical pixels, 20..=128) & side gap
icon_size = 52
outer_padding_x = 16

# Responsive fitting for narrow/phone screens (e.g. iPhone 7 at 375px logical width)
fit_to_screen = true
# max_width = 375         # optional explicit cap (160..=4096)

# Background color (#RGB, #RRGGBB, #RRGGBBAA, rgb(...), rgba(...))
bg_color = "#1e1e2e"
opacity = 0.78
theme = "auto"            # adapts foreground contrast to bg_color luminance
# icon_theme = "Papirus-Dark" # override GTK icon pack (auto-detected if unset)

# Auto-hide
auto_hide = true
auto_hide_delay_ms = 650
auto_hide_trigger_height = 10
auto_hide_trigger_width = 220
auto_hide_show_handle = true
auto_hide_keep_visible_when_empty = true

# Touch compatibility
touch_mode = true
touch_min_target = 48     # 28..=96 px
long_press_ms = 450       # hold duration for app menu
```

On narrow displays (such as phones running OrchardLinux / Arch Linux ARM), `fit_to_screen = true` automatically tightens padding, scales icons and touch targets down, keeps the dock centered with explicit bottom-only anchoring, and enables kinetic horizontal touch scrolling for the pinned app strip if there are many icons.

Note: When `auto_hide = true`, `exclusive_zone` is automatically disabled so tiled windows can occupy the full screen height underneath the auto-hiding dock.

### Back & Close button actions

Both the Back (`‹`) and Close (`×`) buttons support independent tap and press-and-hold actions in `config.toml`:

- `back_action` *(default `"focus-previous"`)* / `back_command`
- `back_hold_action` *(default `"none"`)* / `back_hold_command`
- `close_action` *(default `"close-window"`)* / `close_command`
- `close_hold_action` *(default `"suspend"`)* / `close_hold_command`
- `quit_skip_confirmation` *(default `false` — skips niri's exit confirmation dialog when any slot is `"quit-niri"`)*

| Value | Behavior | Extra tools |
| --- | --- | --- |
| `"none"` | Disabled (no action). | None |
| `"focus-previous"` | Focus the previously focused window using niri IPC (with native `FocusWindowPrevious` fallback). | None |
| `"alt-left"` | Sends `Alt+Left` for browser/file-manager back navigation. | `wtype`, `ydotool`, or `dotool` |
| `"xf86-back"` | Sends `XF86Back` key. | `wtype`, `ydotool`, or `dotool` |
| `"column-left"` | Calls niri `FocusColumnLeft`. | None |
| `"close-window"` | Closes the currently focused window via niri IPC. | None |
| `"suspend"` | Runs `systemctl suspend`. | `systemd` |
| `"quit-niri"` | Exits niri via `Action::Quit`. | None |
| `"app-drawer"` | Toggles the full-display App Drawer. | None |
| `"command"` | Runs the matching `*_command = ["..."]` array. | User-defined |

When `back_fallback_to_previous_window = true`, `alt-left` and `xf86-back` fall back to focusing the previous window if no key-injection tool is installed.

### Pinning applications

```toml
[[pinned]]
desktop_id = "org.gnome.Nautilus"
name = "Files"
icon = "system-file-manager"
app_id = "org.gnome.Nautilus"
match_app_ids = ["nautilus"]
```

You can find a running window's `app_id` in niri with:

```bash
niri msg windows
```

### CLI flags

```text
-c, --config <PATH>        Path to TOML configuration file
    --css <PATH>           Path to an extra CSS stylesheet override
-m, --monitor <NAME>       Display connector or model substring (overrides config)
    --list-monitors        List connected displays from niri IPC and exit
    --icon-size <PX>       Icon size in logical pixels, 20..=128 (overrides config)
    --icon-theme <NAME>    GTK icon theme (icon pack) name (overrides config)
    --max-width <PX>       Max dock width in logical pixels, 160..=4096
    --fit-to-screen        Auto-fit dock to target display width (overrides config)
    --no-fit-to-screen     Disable automatic screen-width fitting
    --bg-color <COLOR>     Dock background color (#RGB, #RRGGBB, #RRGGBBAA, rgb/rgba)
    --auto-hide            Enable auto-hide (overrides config)
    --no-auto-hide         Disable auto-hide (overrides config)
    --touch                Enable touch optimizations (overrides config)
    --no-touch             Disable touch optimizations (overrides config)
    --print-default-config Print the default config.toml to stdout
    --validate-config      Validate the config file and exit
-V, --version              Print version information
-h, --help                 Print this help message
```

## License

[MIT](LICENSE)
