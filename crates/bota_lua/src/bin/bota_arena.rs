#![forbid(unsafe_code)]

fn main() -> std::process::ExitCode {
    match bota_lua::native::local_arena::run(std::env::args_os().skip(1)) {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(error) => {
            eprintln!(
                "bota_arena: {}",
                bota_lua::native::cli::escape_diagnostic(error.as_ref())
            );
            std::process::ExitCode::FAILURE
        }
    }
}
