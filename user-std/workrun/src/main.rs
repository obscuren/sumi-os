//! One job per invocation. There is deliberately no command-line interface.
#[cfg(target_os = "sumi")]
fn main() -> std::process::ExitCode {
    if workrun::guest::serve().is_ok() {
        std::process::ExitCode::SUCCESS
    } else {
        std::process::ExitCode::FAILURE
    }
}

#[cfg(not(target_os = "sumi"))]
fn main() -> std::process::ExitCode {
    std::process::ExitCode::FAILURE
}
