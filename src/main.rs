#![cfg_attr(not(test), warn(clippy::print_stderr, clippy::print_stdout))]

#[macro_use]
mod say;

use cosmic::iced::{Limits, Size};
use cosmic_ext_shorthand::app::{App, Cli, Command};
use cosmic_ext_shorthand::settings::Config;
use cosmic_ext_shorthand::{NAME, clip, popup, serve};

const USAGE: &str = "usage: cosmic-ext-shorthand [--show NUMBER]\n       cosmic-ext-shorthand serve | search\n       cosmic-ext-shorthand --version | --help";

fn main() {
    let args: Vec<String> = std::env::args_os()
        .skip(1)
        .map(|a| a.to_string_lossy().into_owned())
        .collect();
    let words: Vec<&str> = args.iter().map(String::as_str).collect();
    // The service and the window are noted when they start; what runs for a moment is not.
    let start = match words.as_slice() {
        [] | ["--show", _] | ["serve"] => cosmic_ext_log::start,
        _ => cosmic_ext_log::start_quietly,
    };
    start(NAME, env!("CARGO_PKG_VERSION"));
    match words.as_slice() {
        [] => window(Cli::default()),
        ["--show", id] => window(Cli {
            command: Some(Command::Show),
            args: vec![id.to_string()],
        }),
        ["serve"] => serve::run(),
        ["search"] => popup::run(),
        [popup::FILL, id, ending] if id.parse::<u32>().is_ok() => {
            popup::fill(id.parse().unwrap_or_default(), ending.to_string())
        }
        [clip::HOLD] => clip::hold(),
        ["--version" | "-V"] => answer!("{NAME} {}", env!("CARGO_PKG_VERSION")),
        ["--help" | "-h"] => answer!("{USAGE}"),
        _ => {
            say!("{USAGE}");
            std::process::exit(2);
        }
    }
}

fn window(cli: Cli) {
    let (w, h) = Config::load().window;
    let settings = cosmic::app::Settings::default()
        .size_limits(Limits::NONE.min_width(360.0).min_height(420.0))
        .size(Size::new(w as f32, h as f32));
    if cosmic::app::run_single_instance::<App>(settings, cli).is_err() {
        cosmic_ext_log::error!("window-failed", "The window stopped with an error");
        std::process::exit(1);
    }
}
