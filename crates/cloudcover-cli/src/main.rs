mod command;
mod error;
mod policy;
mod terraform_restore;

fn main() -> std::process::ExitCode {
    command::run_main()
}
