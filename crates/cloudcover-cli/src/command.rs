use std::{env, ffi::OsString, process::ExitCode};

use cloudcover_core::Language;
use cloudcover_terraform::TerraformLifecycle;

use crate::{
    error::CliError,
    policy::{build_policy, build_terraform_policy},
};

#[derive(Clone, Copy)]
enum OutputFormat {
    Json,
    Terraform,
}

pub(crate) const USAGE: &str = "Usage: cloudcover policy [--language go|terraform|javascript|typescript|python|ruby] [--format json|terraform] [--include-conditional] [--lifecycle <OPERATION[,OPERATION...]>] <PATH>\n\n--lifecycle (Terraform only): select create, read, update, or delete. Repeat the option or separate operations with commas. Defaults to all four.\n\ncloudcover --version: show the CLI version, available source revision and newest supported bundled provider data.";

pub(crate) fn run_main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(CliError::Help) => {
            println!("{USAGE}");
            ExitCode::SUCCESS
        }
        Err(CliError::Usage(message)) => {
            eprintln!("{message}");
            eprintln!("{USAGE}");
            ExitCode::from(2)
        }
        Err(CliError::Runtime(message)) => {
            eprintln!("error: {message}");
            ExitCode::from(1)
        }
    }
}

fn run() -> Result<(), CliError> {
    let mut args = env::args_os();
    let _program = args.next();

    match args.next() {
        None => Err(CliError::Usage("missing command".to_owned())),
        Some(command) if is_help_flag(&command) => Err(CliError::Help),
        Some(command) if command == "--version" => {
            if args.next().is_some() {
                return Err(CliError::Usage(
                    "--version does not accept other arguments".to_owned(),
                ));
            }
            println!("{}", crate::version::text());
            Ok(())
        }
        Some(command) if command == "policy" => run_policy(&args.collect::<Vec<_>>()),
        Some(command) => Err(CliError::Usage(format!(
            "unsupported command: {}",
            command.to_string_lossy()
        ))),
    }
}

fn run_policy(args: &[OsString]) -> Result<(), CliError> {
    if args.len() == 1 && is_help_flag(&args[0]) {
        return Err(CliError::Help);
    }
    let mut language = Language::Go;
    let mut format = OutputFormat::Json;
    let mut path = None;
    let mut include_conditional = false;
    let mut lifecycle = Vec::new();
    let mut index = 0;
    while index < args.len() {
        let argument = &args[index];
        if is_help_flag(argument) {
            return Err(CliError::Help);
        }
        if argument == "--include-conditional" {
            include_conditional = true;
            index += 1;
            continue;
        }
        if argument == "--language" {
            let value = args
                .get(index + 1)
                .ok_or_else(|| CliError::Usage("missing value for --language".to_owned()))?;
            language = match value.to_string_lossy().as_ref() {
                "go" => Language::Go,
                "terraform" => Language::Terraform,
                "javascript" => Language::JavaScript,
                "typescript" => Language::TypeScript,
                "python" => Language::Python,
                "ruby" => Language::Ruby,
                _ => {
                    return Err(CliError::Usage(format!(
                        "unsupported language: {}",
                        value.to_string_lossy()
                    )));
                }
            };
            index += 2;
            continue;
        }
        if argument == "--format" {
            let value = args
                .get(index + 1)
                .ok_or_else(|| CliError::Usage("missing value for --format".to_owned()))?;
            format = match value.to_string_lossy().as_ref() {
                "json" => OutputFormat::Json,
                "terraform" => OutputFormat::Terraform,
                _ => {
                    return Err(CliError::Usage(format!(
                        "unsupported format: {}",
                        value.to_string_lossy()
                    )));
                }
            };
            index += 2;
            continue;
        }
        if argument == "--lifecycle" {
            extend_lifecycle(args.get(index + 1), &mut lifecycle)?;
            index += 2;
            continue;
        }
        if argument.to_string_lossy().starts_with('-') {
            return Err(CliError::Usage(format!(
                "unsupported option: {}",
                argument.to_string_lossy()
            )));
        }
        if path.replace(argument.clone()).is_some() {
            return Err(CliError::Usage("too many positional arguments".to_owned()));
        }
        index += 1;
    }

    if !lifecycle.is_empty() && language != Language::Terraform {
        return Err(CliError::Usage(
            "--lifecycle requires --language terraform".to_owned(),
        ));
    }
    let lifecycle = if lifecycle.is_empty() {
        &TerraformLifecycle::ALL
    } else {
        lifecycle.as_slice()
    };
    let path = path.ok_or_else(|| CliError::Usage("missing path".to_owned()))?;
    match format {
        OutputFormat::Json => {
            let policy = build_policy(path, language, include_conditional, lifecycle)?;
            let stdout = serde_json::to_string_pretty(&policy).map_err(|error| {
                CliError::Runtime(format!("failed to encode policy JSON: {error}"))
            })?;
            println!("{stdout}");
        }
        OutputFormat::Terraform => {
            println!(
                "{}",
                build_terraform_policy(path, language, include_conditional, lifecycle)?
            );
        }
    }
    Ok(())
}

fn extend_lifecycle(
    value: Option<&OsString>,
    lifecycle: &mut Vec<TerraformLifecycle>,
) -> Result<(), CliError> {
    let value = value
        .filter(|value| !value.to_string_lossy().starts_with('-'))
        .ok_or_else(|| CliError::Usage("missing value for --lifecycle".to_owned()))?;
    for name in value.to_string_lossy().split(',').map(str::trim) {
        let operation = TerraformLifecycle::ALL
            .into_iter()
            .find(|operation| operation.as_str() == name)
            .ok_or_else(|| {
                CliError::Usage(format!(
                    "unsupported Terraform lifecycle operation: {name:?}"
                ))
            })?;
        if !lifecycle.contains(&operation) {
            lifecycle.push(operation);
        }
    }
    Ok(())
}

fn is_help_flag(argument: &OsString) -> bool {
    argument == "-h" || argument == "--help"
}
