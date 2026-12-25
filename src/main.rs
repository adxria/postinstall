#![windows_subsystem = "windows"]

mod audio;
mod catalog;
mod elevate;
mod setting;
mod shell;
#[cfg(test)]
mod tests;
mod ui;
mod winget;

use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().is_some_and(|arg| arg == elevate::FLAG) {
        return elevate::serve(&args[1..]);
    }
    match ui::run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            shell::error_box(&error.to_string());
            ExitCode::FAILURE
        }
    }
}
