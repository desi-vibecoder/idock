mod actions;
mod config;
mod desktop;
mod drawer;
mod niri;
mod style;
mod ui;

use config::Config;
use gtk4::gio::ApplicationFlags;
use gtk4::prelude::*;
use gtk4::Application;
use std::path::PathBuf;
use std::process::ExitCode;

const APP_ID: &str = "io.github.desi_vibecoder.idock";

#[derive(Debug, Default)]
struct CliArgs {
    config_path: Option<PathBuf>,
    css_path: Option<PathBuf>,
    monitor: Option<String>,
    all_monitors: bool,
    multi_monitor_mode: Option<config::MultiMonitorMode>,
    icon_size: Option<i32>,
    max_width: Option<i32>,
    bg_color: Option<String>,
    icon_theme: Option<String>,
    auto_hide: Option<bool>,
    touch_mode: Option<bool>,
    fit_to_screen: Option<bool>,
    list_monitors: bool,
    print_default_config: bool,
    validate_config: bool,
    show_help: bool,
    show_version: bool,
}

fn parse_args() -> Result<CliArgs, String> {
    let mut parsed = CliArgs::default();
    let mut args = std::env::args().skip(1);

    while let Some(arg) = args.next() {
        match arg.as_str() {
            "-h" | "--help" => parsed.show_help = true,
            "-V" | "--version" => parsed.show_version = true,
            "--print-default-config" => parsed.print_default_config = true,
            "--validate-config" => parsed.validate_config = true,
            "--list-monitors" => parsed.list_monitors = true,
            "--all-monitors" => parsed.all_monitors = true,
            "--auto-hide" => parsed.auto_hide = Some(true),
            "--no-auto-hide" => parsed.auto_hide = Some(false),
            "--touch" => parsed.touch_mode = Some(true),
            "--no-touch" => parsed.touch_mode = Some(false),
            "--fit-to-screen" => parsed.fit_to_screen = Some(true),
            "--no-fit-to-screen" => parsed.fit_to_screen = Some(false),
            "-c" | "--config" => {
                let value = args
                    .next()
                    .ok_or_else(|| format!("missing path argument for {arg}"))?;
                parsed.config_path = Some(PathBuf::from(value));
            }
            "--css" => {
                let value = args
                    .next()
                    .ok_or_else(|| format!("missing path argument for {arg}"))?;
                parsed.css_path = Some(PathBuf::from(value));
            }
            "-m" | "--monitor" => {
                let value = args
                    .next()
                    .ok_or_else(|| format!("missing monitor name argument for {arg}"))?;
                parsed.monitor = Some(value);
            }
            "--multi-monitor-mode" => {
                let value = args
                    .next()
                    .ok_or_else(|| format!("missing mode argument for {arg}"))?;
                let mode = match value.to_ascii_lowercase().as_str() {
                    "dependent" => config::MultiMonitorMode::Dependent,
                    "independent" => config::MultiMonitorMode::Independent,
                    other => {
                        return Err(format!(
                            "invalid --multi-monitor-mode '{other}': expected 'dependent' or 'independent'"
                        ));
                    }
                };
                parsed.multi_monitor_mode = Some(mode);
            }
            "--icon-size" => {
                let value = args
                    .next()
                    .ok_or_else(|| format!("missing pixel value for {arg}"))?;
                let px: i32 = value.parse().map_err(|_| {
                    format!("invalid --icon-size value '{value}': expected 20..=128")
                })?;
                parsed.icon_size = Some(px);
            }
            "--max-width" => {
                let value = args
                    .next()
                    .ok_or_else(|| format!("missing pixel value for {arg}"))?;
                let px: i32 = value.parse().map_err(|_| {
                    format!("invalid --max-width value '{value}': expected 160..=4096")
                })?;
                parsed.max_width = Some(px);
            }
            "--bg-color" => {
                let value = args
                    .next()
                    .ok_or_else(|| format!("missing color value for {arg}"))?;
                parsed.bg_color = Some(value);
            }
            "--icon-theme" => {
                let value = args
                    .next()
                    .ok_or_else(|| format!("missing icon theme name for {arg}"))?;
                parsed.icon_theme = Some(value);
            }
            other => {
                return Err(format!(
                    "unknown argument: {other} (run with --help for usage)"
                ));
            }
        }
    }

    Ok(parsed)
}

fn print_help() {
    println!(
        "\
idock {} — iPadOS-style floating dock for niri (Arch Linux / Arch Linux ARM)

USAGE:
    idock [OPTIONS]

OPTIONS:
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
    -h, --help                     Print this help message",
        env!("CARGO_PKG_VERSION")
    );
}

fn list_monitors() -> ExitCode {
    if let Some(socket) = niri::niri_socket_path() {
        match niri::list_outputs(&socket) {
            Ok(outputs) => {
                if outputs.is_empty() {
                    println!("No outputs reported by niri.");
                } else {
                    for out in outputs {
                        let details = match (&out.make, &out.model) {
                            (Some(make), Some(model)) => format!("{make} {model}"),
                            (None, Some(model)) => model.clone(),
                            (Some(make), None) => make.clone(),
                            (None, None) => "Unknown display".into(),
                        };
                        let res = out
                            .logical_size
                            .map(|(w, h)| format!("{w}x{h}"))
                            .unwrap_or_else(|| "unknown size".into());
                        println!("{}\t{}\t{}", out.name, res, details);
                    }
                }
                return ExitCode::SUCCESS;
            }
            Err(err) => {
                eprintln!("idock: failed to query niri outputs: {err}");
                return ExitCode::FAILURE;
            }
        }
    }

    eprintln!("idock: NIRI_SOCKET is not set; run inside a niri session to list outputs");
    ExitCode::FAILURE
}

fn main() -> ExitCode {
    let cli = match parse_args() {
        Ok(args) => args,
        Err(err) => {
            eprintln!("idock: {err}");
            return ExitCode::from(2);
        }
    };

    if cli.show_help {
        print_help();
        return ExitCode::SUCCESS;
    }
    if cli.show_version {
        println!("idock {}", env!("CARGO_PKG_VERSION"));
        return ExitCode::SUCCESS;
    }
    if cli.print_default_config {
        print!("{}", Config::default_config_toml());
        return ExitCode::SUCCESS;
    }
    if cli.list_monitors {
        return list_monitors();
    }

    let (mut config, resolved_path) =
        match Config::load_or_create_default(cli.config_path.as_deref()) {
            Ok(pair) => pair,
            Err(err) => {
                eprintln!("idock: {err}");
                return ExitCode::FAILURE;
            }
        };

    // Apply CLI overrides and re-validate before startup.
    if cli.all_monitors {
        config.monitor = Some("all".into());
        config.monitors.clear();
    } else if let Some(monitor) = cli.monitor {
        let trimmed = monitor.trim();
        config.monitor = (!trimmed.is_empty()).then(|| trimmed.to_string());
        config.monitors.clear();
    }
    if let Some(mode) = cli.multi_monitor_mode {
        config.multi_monitor_mode = mode;
    }
    if let Some(icon_size) = cli.icon_size {
        config.icon_size = icon_size;
    }
    if let Some(max_width) = cli.max_width {
        config.max_width = Some(max_width);
    }
    if let Some(fit_to_screen) = cli.fit_to_screen {
        config.fit_to_screen = fit_to_screen;
    }
    if let Some(bg_color) = cli.bg_color {
        config.bg_color = (!bg_color.trim().is_empty()).then_some(bg_color);
    }
    if let Some(icon_theme) = cli.icon_theme {
        config.icon_theme = (!icon_theme.trim().is_empty()).then_some(icon_theme);
    }
    if let Some(auto_hide) = cli.auto_hide {
        config.auto_hide = auto_hide;
    }
    if let Some(touch_mode) = cli.touch_mode {
        config.touch_mode = touch_mode;
    }

    if let Err(err) = config.validate() {
        eprintln!("idock: invalid configuration: {err}");
        return ExitCode::FAILURE;
    }

    if cli.validate_config {
        println!("idock: config valid ({})", resolved_path.display());
        return ExitCode::SUCCESS;
    }

    if let Some(ref css_path) = cli.css_path {
        if !css_path.is_file() {
            eprintln!("idock: CSS file does not exist: {}", css_path.display());
            return ExitCode::FAILURE;
        }
    }

    let app = Application::builder()
        .application_id(APP_ID)
        .flags(ApplicationFlags::HANDLES_OPEN | ApplicationFlags::NON_UNIQUE)
        .build();

    let custom_css = cli.css_path.clone();
    let config_path = resolved_path.clone();
    app.connect_activate(move |app| {
        ui::build_ui(app, config.clone(), custom_css.clone(), config_path.clone());
    });

    // Pass empty argv so GTK doesn't reject idock's own CLI flags.
    let status = app.run_with_args::<&str>(&[]);
    if status == gtk4::glib::ExitCode::SUCCESS {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}
