#![forbid(unsafe_code)]

fn main() -> std::process::ExitCode {
    match bota_lua::native::local_arena::run(std::env::args_os().skip(1)) {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("bota_arena: {}", error.to_string().escape_debug());
            std::process::ExitCode::FAILURE
        }
    }
}
