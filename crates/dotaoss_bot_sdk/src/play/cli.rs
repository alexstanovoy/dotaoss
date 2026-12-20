//! Shared CLI runtime helpers (`tracing` setup and non-panicking stdout output).

use std::io::{self, Write};

/// Initializes stderr `tracing-subscriber` logging from `RUST_LOG`, falling back to `warn` on an
/// invalid filter. Safe to call repeatedly without panicking if a global subscriber already exists.
pub fn init_tracing() {
    use tracing_subscriber::EnvFilter;

    let mut invalid_env = None;
    let filter = match std::env::var_os(EnvFilter::DEFAULT_ENV) {
        Some(_) => match EnvFilter::try_from_default_env() {
            Ok(filter) => filter,
            Err(err) => {
                invalid_env = Some(err.to_string());
                EnvFilter::new("warn")
            }
        },
        None => EnvFilter::new("warn"),
    };
    let installed = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(io::stderr)
        .try_init();
    if installed.is_ok()
        && let Some(error) = invalid_env
    {
        tracing::warn!(error = %error, "invalid RUST_LOG filter; falling back to warn");
    }
}

/// Writes one line to stdout without panicking if stdout is closed (e.g., `BrokenPipe`).
pub fn write_stdout_line(line: &str) -> io::Result<()> {
    let mut out = io::stdout().lock();
    writeln!(out, "{line}")
}
