mod command;
mod error;
mod policy;
mod version;

fn main() -> std::process::ExitCode {
    command::run_main()
}
