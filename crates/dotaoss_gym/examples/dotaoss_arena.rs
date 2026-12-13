#![forbid(unsafe_code)]

mod arena;

fn main() -> std::process::ExitCode {
    match arena::run(std::env::args_os().skip(1)) {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(error) => {
            eprintln!(
                "dotaoss_arena: {}",
                dotaoss_lua::native::cli::escape_diagnostic(error.as_ref())
            );
            std::process::ExitCode::FAILURE
        }
    }
}
