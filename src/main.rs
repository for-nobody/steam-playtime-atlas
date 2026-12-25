#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use std::io::{self, IsTerminal, Write};
use std::process::ExitCode;
use steam_playtime_atlas::lifecycle::launch_product;

fn main() -> ExitCode {
    let response = launch_product(std::env::args_os().skip(1));
    if !response.stdout.is_empty()
        && io::stdout()
            .lock()
            .write_all(response.stdout.as_bytes())
            .is_err()
    {
        let _ = io::stderr().lock().write_all(b"EXECUTION_FAILED\n");
        return ExitCode::FAILURE;
    }
    if !response.stderr.is_empty() {
        let _ = io::stderr().lock().write_all(response.stderr.as_bytes());
        if io::stderr().is_terminal() {
            let _ = writeln!(
                io::stderr().lock(),
                "{}",
                steam_playtime_atlas::cli_message(if response.exit_code == 2 {
                    "cli.invalid"
                } else {
                    "cli.error"
                })
            );
        }
    }
    ExitCode::from(response.exit_code)
}
