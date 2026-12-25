mod actions;
mod config;
mod desktop;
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
    -c, --config <PATH>        Path to TOML configuration file
        --css <PATH>           Path to an extra CSS stylesheet override
        --print-default-config Print the default config.toml to stdout
        --validate-config      Validate the config file and exit
    -V, --version              Print version information
    -h, --help                 Print this help message",
        env!("CARGO_PKG_VERSION")
    );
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

    let (config, resolved_path) = match Config::load_or_create_default(cli.config_path.as_deref()) {
        Ok(pair) => pair,
        Err(err) => {
            eprintln!("idock: {err}");
            return ExitCode::FAILURE;
        }
    };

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
    app.connect_activate(move |app| {
        ui::build_ui(app, config.clone(), custom_css.clone());
    });

    // Pass empty argv so GTK doesn't reject idock's own CLI flags.
    let status = app.run_with_args::<&str>(&[]);
    if status == gtk4::glib::ExitCode::SUCCESS {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}
