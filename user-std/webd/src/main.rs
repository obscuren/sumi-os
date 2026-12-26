//! The assistant's web service. Only a client with `/svc/web` in its view may ask it.

#[cfg(target_os = "sumi")]
mod program;

#[cfg(target_os = "sumi")]
fn main() -> std::process::ExitCode {
    program::main()
}

#[cfg(not(target_os = "sumi"))]
fn main() {
    eprintln!("webd runs on Sumi");
}
