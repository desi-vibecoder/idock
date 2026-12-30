# idock — iPadOS-Style Floating Dock for niri (Wayland)

**idock** is a lightweight, **iPadOS-style floating dock and full-display app drawer** for the **niri Wayland compositor** on **Arch Linux (`x86_64`)** and **Arch Linux ARM (`aarch64`)**, built in **Rust** with **GTK4** and **gtk4-layer-shell**. It supports touchscreens (including **Squeekboard** on-screen keyboard), smart auto-hide, multi-monitor setups (`dependent` and `independent` modes), custom icon packs, and configurable tap/hold button actions.

<p align="center">
  <img src="images/2.png" alt="idock floating dock with long-press context menu on niri Wayland (Arch Linux ARM iPhone 7)" width="320" />
  &nbsp;&nbsp;
  <img src="images/1.png" alt="idock floating dock above Squeekboard on-screen keyboard with fastfetch on Arch Linux ARM iPhone 7" width="320" />
</p>

>iphone 7 running [archlinuxarm](https://github.com/OrchardLinux/archlinuxarm) using [squeekboard](https://gitlab.gnome.org/World/Phosh/squeekboard) and [eww](https://github.com/elkowar/eww.git)

## [orchardlinux](https://orchardlinux.org/)

You can find config for above setup [here](examples/config-iphone-7.toml)

## Features

- **iPadOS frosted-glass floating pill** — rounded translucent dock anchored bottom-center with soft shadow, top specular edge, and automatic dark/light theme support.
- **Touchscreen-first (`touch_mode = true`)** — generous tap targets (`touch_min_target = 48`), long-press context menus (`GestureLongPress`), tap/swipe-up to reveal from the bottom indicator bar, swipe-down on the dock to hide, and clean no-highlight taps (disables hover/active/focus highlights, focused background pills, and tooltip popups on dock icons, action buttons, and App Drawer tiles while keeping the running indicator dot/bar).
- **Auto-hide** — slides away smoothly after `auto_hide_delay_ms`, shrinking to a subtle iPadOS home-indicator grabber strip so apps underneath keep full click/touch access. Stays visible while hovering, touching, scrolling, holding a menu or app drawer open, or when no windows are open on niri (`auto_hide_keep_visible_when_empty = true`).
- **Multi-monitor (`dependent` & `independent`)** — pin `idock` to one display (`monitor = "eDP-1"`), several (`monitors = ["eDP-1", "HDMI-A-1"]`), or all (`monitor = "all"` / `--all-monitors`) with hotplug support inside a single process and shared niri IPC stream. Choose `dependent` (mirrored config, per-monitor auto-hide) or `independent` (per-monitor `[[monitor_configs]]` overrides or standalone TOML files).
- **Configurable icon size, icon pack & background color** — tune `icon_size` (`20..=128`), `icon_theme` (or `--icon-theme`; auto-detects from GTK4, GTK3, KDE `kdeglobals`, or `gsettings` when unset, checking icon packs before absolute `.desktop` icon paths), `bg_color` (`#RGB`, `#RRGGBB`, `#RRGGBBAA`, `rgb(...)`, or `rgba(...)`), and `opacity` in `config.toml` or via CLI flags. When `theme = "auto"`, text/icon/dot contrast adapts automatically to your `bg_color` luminance.
- **Left: pinned application icons** — resolved directly from XDG `.desktop` files (including Flatpak exports), with crisp icon-theme lookup, running indicator dots, elongated focused pill, urgent highlight, window cycling on tap/click, and right-click / long-press popover menus (*Focus / Switch Windows*, *New Window*, *Close*).
- **Right: App Drawer, System & Tray, Back & Close Active Window buttons** — circular frosted controls rendered with razor-sharp HiDPI Cairo vectors (no extra icon theme required). Never steals keyboard focus (`keyboard_interactivity = None`), so actions always target the active window.
  - **App Drawer (`⠿`, toggle with `show_app_drawer = true`)** — opens a full-display `Top`-layer app launcher (covering top bar struts while letting **Squeekboard** render on top) listing all visible installed `.desktop` applications with live search, kinetic touch scrolling, and Enter-to-launch; dismiss with `×`, `Escape`, or tapping empty space. Tapping search switches to `Exclusive` keyboard mode and signals Squeekboard via `text-input-v3` and `sm.puri.OSK0` D-Bus.
  - **System & Tray stack (`show_tray_button = true`)** — opens a macOS-stack-style frosted popover showing live system stats (`idock_cpu`, `idock_ram`, `idock_disk`, `idock_battery`, `idock_temps`, `idock_net`, `idock_time`, plus collapsible `idock_config_dir` / `idock_cmd` / `idock_executable`) and background running apps via the **StatusNotifierItem (SNI)** D-Bus tray (`org.kde.StatusNotifierWatcher` + `com.canonical.dbusmenu`). Polls live stats on demand only while the popup is open (or queried via CLI).
  - **Back (`‹`) & Close (`×`)** — configurable tap and press-and-hold actions in `config.toml` (`back_action`, `back_hold_action`, `close_action`, `close_hold_action`, plus matching `*_command` arrays). Defaults: Back focuses the previous window (`back_hold_action = "none"`); Close closes the active window on tap and runs `systemctl suspend` on hold.
- **Eww-style Magic Variables (zero extra dependencies)** — exposes all 10 lowercase variables (`idock_cpu`, `idock_ram`, `idock_disk`, `idock_battery`, `idock_temps`, `idock_net`, `idock_time`, `idock_config_dir`, `idock_cmd`, `idock_executable`) directly from `/proc`, `/sys`, and GIO filesystem info, accessible via `idock state [--json]` and `idock get <variable>` (queries the running daemon over `$XDG_RUNTIME_DIR/idock.sock` with one-shot fallback).
- **Native niri IPC** — connects directly to `$NIRI_SOCKET` using JSON-lines over `EventStream` with automatic reconnection and forward compatibility across niri versions.

## Magic Variables & System Tray

```bash
idock state            # Eww-style `name: value` dump of all 10 variables
idock state --json     # Single JSON object containing all 10 variables
idock get idock_cpu    # JSON value for one variable (e.g. idock_battery, idock_ram, idock_time)
```

All 10 variables mirror Eww's schema in lowercase: `idock_temps`, `idock_ram`, `idock_disk`, `idock_battery` (with `energy_*` → `charge_*` → `capacity` fallbacks, `total_avg`, and `plugged` — no missing-`uWh` warning spam on ARM), `idock_cpu`, `idock_net`, `idock_time`, `idock_config_dir`, `idock_cmd`, and `idock_executable`.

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

On first launch, `idock` writes a default configuration file to `~/.config/idock/config.toml` (or `$XDG_CONFIG_HOME/idock/config.toml`). See [examples/config.toml](examples/config.toml) for a fully commented PC/desktop configuration, or [examples/config-iphone-7.toml](examples/config-iphone-7.toml) for the iPhone 7 setup.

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
# auto_hide_handle_color = "#ffffffcc" # optional bar color (#RGB, #RRGGBB, #RRGGBBAA, rgb/rgba)
auto_hide_keep_visible_when_empty = true

# Touch compatibility
touch_mode = true
touch_min_target = 48     # 28..=96 px
long_press_ms = 450       # hold duration for app menu
swipe_up_overview = true  # swipe up (hidden or shown) to toggle niri overview
swipe_up_overview_ratio = 0.5 # 0.5 = center of display height (0.1..=0.95)
# swipe_up_overview_distance = 260 # optional explicit px override (40..=2000)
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

### Multi-monitor setup (`dependent` & `independent`)

List connected outputs inside niri:

```bash
idock --list-monitors
```

**Dependent mode** (default — mirrors one config across multiple displays with per-monitor auto-hide and scoped CSS, sharing a single niri IPC stream):

```toml
monitor = "all"                    # or monitors = ["eDP-1", "HDMI-A-1"]
multi_monitor_mode = "dependent"
```

**Independent mode** (separate pinned apps, icon sizes, colors, icon packs, or standalone TOML files per display inside a single process):

```toml
monitors = ["eDP-1", "HDMI-A-1"]
multi_monitor_mode = "independent"

[[monitor_configs]]
monitor = "HDMI-A-1"
# config = "external.toml"         # optional standalone file relative to this config dir
icon_size = 56
bg_color = "#11111b"
touch_mode = false

[[monitor_configs.pinned]]
desktop_id = "code"
name = "Code"
icon = "visual-studio-code"
```

When `multi_monitor_mode = "independent"` and neither `monitor` nor `monitors` is set, `idock` automatically targets the displays listed in `[[monitor_configs]]`.

### Touchscreen & Squeekboard support

When `touch_mode = true` (default):

- Tap/hover/focus highlights, focused background pills, and hover tooltip popups are suppressed on dock icons, Back/Close/App Drawer buttons, and App Drawer tiles (the running/focused indicator dot/bar stays visible).
- The App Drawer uses `Layer::Top` (`exclusive_zone = -1`) so **Squeekboard** (also on `Top`) renders cleanly above it instead of being hidden behind `Overlay`.
- Tapping the App Drawer search entry switches keyboard interactivity to `Exclusive`, focuses the input, and invokes Squeekboard via `text-input-v3` and D-Bus (`sm.puri.OSK0.SetVisible`). For best results under niri, leave `GTK_IM_MODULE` unset or set `GTK_IM_MODULE=wayland`.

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
-c, --config <PATH>            Path to TOML configuration file
    --css <PATH>               Path to an extra CSS stylesheet override
-m, --monitor <NAME>           Display connector, comma list, or 'all' (overrides config)
    --all-monitors             Show dock on every connected display
    --multi-monitor-mode <M>   'dependent' (mirrored) or 'independent' (per-monitor configs)
    --list-monitors            List connected displays from niri IPC and exit
    --icon-size <PX>           Icon size in logical pixels, 20..=128 (overrides config)
    --icon-theme <NAME>        GTK icon theme (icon pack) name (overrides config)
    --max-width <PX>           Max dock width in logical pixels, 160..=4096
    --fit-to-screen            Auto-fit dock to target display width (overrides config)
    --no-fit-to-screen         Disable automatic screen-width fitting
    --bg-color <COLOR>         Dock background color (#RGB, #RRGGBB, #RRGGBBAA, rgb/rgba)
    --auto-hide                Enable auto-hide (overrides config)
    --no-auto-hide             Disable auto-hide (overrides config)
    --touch                    Enable touch optimizations (overrides config)
    --no-touch                 Disable touch optimizations (overrides config)
    --print-default-config     Print the default config.toml to stdout
    --validate-config          Validate the config file and exit
-V, --version                  Print version information
-h, --help                     Print this help message
```

## FAQ

**How do I add a dock to the niri Wayland compositor?**  
Install `idock` (requires `gtk4` and `gtk4-layer-shell`) and add `spawn-at-startup "idock"` to `~/.config/niri/config.kdl`.

**Does idock work on Arch Linux ARM (`aarch64`) and mobile Linux?**  
Yes. It builds cleanly on both `x86_64` and `aarch64`, auto-fits narrow displays (down to phone widths like `375px`) with kinetic horizontal scrolling, and supports touchscreens and Squeekboard.

**How do I run idock on multiple monitors?**  
Set `monitor = "all"` (or `monitors = ["eDP-1", "HDMI-A-1"]`) in `~/.config/idock/config.toml`, or pass `--all-monitors`. Use `multi_monitor_mode = "dependent"` to mirror one config, or `"independent"` with `[[monitor_configs]]` for per-monitor layouts, colors, and pinned apps.

**Why isn't my icon pack showing up?**  
Set `icon_theme = "Your-Pack-Name"` (or `--icon-theme`) in `config.toml`. When unset, `idock` checks `gtk-4.0/settings.ini`, `gtk-3.0/settings.ini`, KDE `kdeglobals`, and `gsettings`.

## License

[MIT](LICENSE)
