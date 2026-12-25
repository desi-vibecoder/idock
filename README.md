# idock

An **iPadOS-style floating dock** built in **Rust** with **GTK4** and **gtk4-layer-shell** for the **niri** Wayland compositor on **Arch Linux (`x86_64`)** and **Arch Linux ARM (`aarch64`)**.

```
╭─────────────────────────────────────────────────────────╮
│  [Firefox]  [Files]  [Terminal]  [Code]   │   ‹     ×   │
│      ▬         •                                        │
╰─────────────────────────────────────────────────────────╯
   Left: Pinned apps (running dot / pill)    Right: Back & Close
```

## Features

- **iPadOS frosted-glass floating pill** — rounded translucent dock anchored bottom-center with soft shadow, top specular edge, smooth hover magnification, and automatic dark/light theme support.
- **Left: pinned application icons** — resolved directly from XDG `.desktop` files (including Flatpak exports), with crisp icon-theme lookup, running indicator dots, elongated focused pill, urgent highlight, window cycling on click, and right-click popover menus (*Focus / Switch Windows*, *New Window*, *Close*).
- **Right: Back & Close Active Window buttons** — circular frosted controls rendered with razor-sharp HiDPI Cairo vectors (no extra icon theme required). Never steals keyboard focus (`keyboard_interactivity = None`), so actions always target the active window.
- **Native niri IPC** — connects directly to `$NIRI_SOCKET` using JSON-lines over `EventStream` with automatic reconnection and forward compatibility across niri versions. No version-pinned `niri-ipc` crate coupling.
- **Arch Linux & Arch Linux ARM ready** — official dependencies (`gtk4`, `gtk4-layer-shell`) are packaged for both `x86_64` and `aarch64`, with a `PKGBUILD`, systemd user unit, and niri snippet included.
- **Optional unpinned running apps** — disabled by default to keep the layout minimal; enable with `show_unpinned_running = true`.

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

### Back button modes

Configure `back_action` in `config.toml`:

| Value | Behavior | Extra tools |
| --- | --- | --- |
| `"focus-previous"` *(default)* | Focus the previously focused window using niri IPC (tracked focus history, with native `FocusWindowPrevious` fallback). | None |
| `"alt-left"` | Sends `Alt+Left` for browser/file-manager back navigation. | `wtype`, `ydotool`, or `dotool` |
| `"xf86-back"` | Sends `XF86Back` key. | `wtype`, `ydotool`, or `dotool` |
| `"column-left"` | Calls niri `FocusColumnLeft`. | None |
| `"command"` | Runs custom `back_command = ["..."]`. | User-defined |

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
    --print-default-config Print the default config.toml to stdout
    --validate-config      Validate the config file and exit
-V, --version              Print version information
-h, --help                 Print this help message
```

## License

[MIT](LICENSE)
