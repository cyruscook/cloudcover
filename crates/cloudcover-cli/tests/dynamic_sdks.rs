use std::{
    error::Error,
    path::PathBuf,
    process::{Command, Output},
};

use serde_json::Value;

fn cloudcover() -> Command {
    Command::new(env!("CARGO_BIN_EXE_cloudcover"))
}

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name)
}

fn policy(language: &str, fixture_name: &str) -> Command {
    let mut command = cloudcover();
    command
        .args(["policy", "--language", language])
        .arg(fixture(fixture_name));
    command
}

fn assert_policy_actions(output: &Output) -> Result<(), Box<dyn Error>> {
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let policy: Value = serde_json::from_slice(&output.stdout)?;
    let mut actions = Vec::new();
    for statement in policy["Statement"].as_array().ok_or("missing statements")? {
        for action in statement["Action"].as_array().ok_or("missing actions")? {
            actions.push(action.as_str().ok_or("action must be a string")?);
        }
    }
    assert!(actions.contains(&"s3:ListBucket"), "{actions:?}");
    assert!(actions.contains(&"states:StartExecution"), "{actions:?}");
    assert!(!actions.contains(&"s3:ListObjectsV2"), "{actions:?}");
    assert!(!actions.contains(&"s3:DeleteBucket"), "{actions:?}");
    Ok(())
}

fn assert_diagnostic(output: &Output, expected: &[&str]) {
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(1), "{stderr}");
    assert!(output.stdout.is_empty(), "{:?}", output.stdout);
    for message in expected {
        assert!(stderr.contains(message), "{stderr}");
    }
}

#[test]
fn policy_help_lists_python_and_ruby() -> Result<(), Box<dyn Error>> {
    let output = cloudcover().args(["policy", "--help"]).output()?;
    assert!(output.status.success());
    let help = String::from_utf8(output.stdout)?;
    assert!(help.contains("python"), "{help}");
    assert!(help.contains("ruby"), "{help}");
    Ok(())
}

#[test]
#[ignore = "requires Python with boto3 and botocore installed"]
fn python_uses_installed_service_models() -> Result<(), Box<dyn Error>> {
    assert_policy_actions(&policy("python", "aws-boto3").output()?)
}

#[test]
#[ignore = "requires Python"]
fn python_reports_unsupported_resource_calls() -> Result<(), Box<dyn Error>> {
    let output = policy("python", "aws-boto3-resource").output()?;
    assert_diagnostic(&output, &["app.py", "boto3 resources"]);
    Ok(())
}

#[test]
#[ignore = "requires Python with boto3 and botocore installed"]
fn python_reports_unresolved_aws_authorization_without_partial_policy() -> Result<(), Box<dyn Error>>
{
    let output = policy("python", "aws-boto3-unresolved").output()?;
    assert_diagnostic(
        &output,
        &["unresolved AWS authorization coverage for s3:RenameObject"],
    );
    Ok(())
}

#[test]
#[ignore = "requires Ruby with aws-sdk-s3 and aws-sdk-states gems installed"]
fn ruby_uses_installed_service_models() -> Result<(), Box<dyn Error>> {
    assert_policy_actions(&policy("ruby", "aws-ruby-sdk").output()?)
}

#[test]
#[ignore = "requires Ruby with aws-sdk-s3 and aws-sdk-states gems installed"]
fn ruby_emits_terraform_policy() -> Result<(), Box<dyn Error>> {
    let output = policy("ruby", "aws-ruby-sdk")
        .args(["--format", "terraform"])
        .output()?;
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let terraform = String::from_utf8(output.stdout)?;
    assert!(terraform.contains(r#"data "aws_iam_policy_document" "cloudcover""#));
    assert!(terraform.contains(r#""s3:ListBucket""#));
    assert!(terraform.contains(r#""states:StartExecution""#));
    assert!(!terraform.contains(r#""s3:DeleteBucket""#));
    Ok(())
}

#[test]
#[ignore = "requires Ruby"]
fn ruby_reports_missing_service_gem() -> Result<(), Box<dyn Error>> {
    let gem_path = fixture("aws-ruby-sdk");
    let output = policy("ruby", "aws-ruby-sdk")
        .env_remove("BUNDLE_PATH")
        .env("GEM_HOME", &gem_path)
        .env("GEM_PATH", &gem_path)
        .output()?;
    assert_diagnostic(&output, &["app.rb", "service gem model is unavailable"]);
    Ok(())
}

#[test]
#[ignore = "requires Ruby with aws-sdk-s3 installed"]
fn ruby_rejects_mismatch_with_locked_gem_version() -> Result<(), Box<dyn Error>> {
    let output = policy("ruby", "aws-ruby-sdk-locked").output()?;
    assert_diagnostic(
        &output,
        &[
            "app.rb",
            "service gem model is unavailable",
            "aws-sdk-s3 999.0.0",
        ],
    );
    Ok(())
}
