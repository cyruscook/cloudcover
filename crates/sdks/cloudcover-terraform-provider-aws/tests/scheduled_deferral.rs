#![cfg(all(feature = "generator", unix))]

use std::{error::Error, fs, os::unix::fs::PermissionsExt, path::PathBuf, process::Command};

use serde_json::{Value, json};

// Exercise the actual executable and scheduled arguments. Only upstream tag
// discovery is replaced; neither Terraform, AWS nor provider code is executed.
struct Fixture {
    root: tempfile::TempDir,
    output: PathBuf,
    work: PathBuf,
}

impl Fixture {
    fn new() -> Result<Self, Box<dyn Error>> {
        let root = tempfile::tempdir()?;
        let bin = root.path().join("bin");
        fs::create_dir(&bin)?;
        let git = bin.join("git");
        fs::write(
            &git,
            r#"#!/bin/sh
[ "$*" = 'ls-remote --tags --refs https://github.com/hashicorp/terraform-provider-aws v*' ] || exit 91
case "$DISCOVERY_CASE" in
  fault) echo 'controlled discovery failure' >&2; exit 42 ;;
  empty) exit 0 ;;
esac
printf '%s\trefs/tags/v6.74.0\n' '1111111111111111111111111111111111111111'
printf '%s\trefs/tags/v6.75.0\n' '2222222222222222222222222222222222222222'
if [ "$DISCOVERY_CASE" = 'future' ]; then
  printf '%s\trefs/tags/v6.76.0\n' '3333333333333333333333333333333333333333'
fi
"#,
        )?;
        fs::set_permissions(git, fs::Permissions::from_mode(0o755))?;
        let output = root.path().join("data");
        let work = root.path().join("work");
        fs::create_dir(&output)?;
        let fixture = Self { root, output, work };
        fixture.write(
            "6.74.0",
            &json!({"provider_version":"6.74.0","remove":[],
            "upsert":[["resource","aws_s3_bucket","read",[["s3","GetObject"]]]]}),
        )?;
        Ok(fixture)
    }

    fn write(&self, version: &str, value: &Value) -> Result<(), Box<dyn Error>> {
        fs::write(
            self.output.join(format!("{version}.json")),
            serde_json::to_vec(value)?,
        )?;
        Ok(())
    }

    fn run(&self, case: &str, args: &[&str]) -> Result<std::process::Output, Box<dyn Error>> {
        Ok(
            Command::new(env!("CARGO_BIN_EXE_generate-terraform-provider-aws-data"))
                .args(args)
                .arg("--output-dir")
                .arg(&self.output)
                .arg("--work-dir")
                .arg(&self.work)
                .env("PATH", self.root.path().join("bin"))
                .env("DISCOVERY_CASE", case)
                .env("GOPROXY", "off")
                .output()?,
        )
    }
}

#[test]
fn scheduled_deferral_is_a_reported_no_update_and_manual_defaults_stay_strict()
-> Result<(), Box<dyn Error>> {
    let f = Fixture::new()?;
    let before = fs::read(f.output.join("6.74.0.json"))?;
    let result = f.run(
        "held",
        &["--all", "--from", "6.64.0", "--defer-known-withheld"],
    )?;
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let report: Value = serde_json::from_slice(&result.stdout)?;
    assert_eq!(report["schema_version"], 1);
    assert_eq!(report["outcome"], "deferred");
    assert_eq!(report["selected_release_count"], 2);
    assert_eq!(report["analysis_candidate_count"], 1);
    assert_eq!(report["prepared_release_count"], 0);
    assert_eq!(report["deferred_releases"][0]["version"], "6.75.0");
    assert_eq!(
        report["deferred_releases"][0]["code"],
        "request_scoped_restore"
    );
    assert_eq!(
        report["deferred_releases"]
            .as_array()
            .ok_or("deferrals")?
            .len(),
        1
    );
    assert_eq!(fs::read(f.output.join("6.74.0.json"))?, before);
    assert_eq!(fs::read_dir(&f.output)?.count(), 1);
    assert!(!f.work.exists());
    for args in [
        vec!["--version", "6.75.0"],
        vec!["--all", "--from", "6.64.0"],
        vec!["--version", "6.75.0", "--defer-known-withheld"],
    ] {
        let result = f.run("held", &args)?;
        assert!(!result.status.success());
        assert_eq!(result.stdout, Vec::<u8>::new());
    }
    Ok(())
}

#[test]
fn interrupted_publication_recovers_before_discovery_or_selection_failure()
-> Result<(), Box<dyn Error>> {
    for (case, args, diagnostic) in [
        (
            "fault",
            ["--all", "--defer-known-withheld"],
            "controlled discovery failure",
        ),
        (
            "held",
            ["--version", "6.75.0"],
            "6.75.0 snapshot is withheld",
        ),
    ] {
        let f = Fixture::new()?;
        let before = fs::read(f.output.join("6.74.0.json"))?;
        let backup = f.root.path().join(".data.publish-backup-test");
        let candidate = f.root.path().join(".data.publish-candidate-test");
        fs::rename(&f.output, &backup)?;
        fs::create_dir(&candidate)?;
        fs::write(candidate.join("6.74.0.json"), &before)?;
        let staged = f.work.join("publish-interrupted/data");
        fs::create_dir_all(&staged)?;
        fs::write(staged.join("6.74.0.json"), &before)?;

        let result = f.run(case, &args)?;
        assert_eq!(result.status.code(), Some(1));
        assert_eq!(result.stdout, Vec::<u8>::new());
        assert!(String::from_utf8_lossy(&result.stderr).contains(diagnostic));
        assert_eq!(fs::read(f.output.join("6.74.0.json"))?, before);
        assert!(!candidate.exists());
        assert!(!backup.exists());
        assert_eq!(fs::read_dir(&f.work)?.count(), 0);
    }
    Ok(())
}

#[test]
fn discovery_and_new_version_analysis_faults_stay_red() -> Result<(), Box<dyn Error>> {
    for case in ["fault", "empty", "future"] {
        let f = Fixture::new()?;
        let before = fs::read(f.output.join("6.74.0.json"))?;
        let result = f.run(
            case,
            &["--all", "--from", "6.64.0", "--defer-known-withheld"],
        )?;
        assert_eq!(result.status.code(), Some(1), "{case}");
        assert!(result.stdout.is_empty(), "{case}: partial success report");
        assert_eq!(fs::read(f.output.join("6.74.0.json"))?, before);
        assert_eq!(fs::read_dir(&f.output)?.count(), 1);
        // The future release still requires analysis. The fixture intentionally
        // provides no Go executable: failure must propagate, not become deferral.
        if case == "fault" {
            assert!(
                String::from_utf8_lossy(&result.stderr).contains("controlled discovery failure")
            );
        }
    }
    Ok(())
}

#[test]
fn deferral_does_not_hide_transaction_io_faults() -> Result<(), Box<dyn Error>> {
    let f = Fixture::new()?;
    fs::write(&f.work, "not a work directory")?;
    let before = fs::read(f.output.join("6.74.0.json"))?;
    let result = f.run("held", &["--all", "--defer-known-withheld"])?;
    assert_eq!(result.status.code(), Some(1));
    assert_eq!(result.stdout, Vec::<u8>::new());
    assert_eq!(fs::read(f.output.join("6.74.0.json"))?, before);
    assert_eq!(fs::read_to_string(&f.work)?, "not a work directory");
    Ok(())
}

#[test]
fn deferral_cannot_hide_corrupt_or_withheld_existing_data() -> Result<(), Box<dyn Error>> {
    for corruption in ["invalid_json", "withheld", "restore"] {
        for force in [false, true] {
            let f = Fixture::new()?;
            match corruption {
                "invalid_json" => fs::write(f.output.join("6.74.0.json"), "broken")?,
                "withheld" => f.write("6.75.0", &json!({"provider_version":"6.75.0","remove":[],"upsert":[]}))?,
                _ => f.write("6.76.0", &json!({"provider_version":"6.76.0","remove":[],"upsert":
                    [["resource","aws_example","create",[["timestream-influxdb","RestoreFromDbBackup"]]]]}))?,
            }
            let mut args = vec![
                "--all",
                "--from",
                "6.75.0",
                "--to",
                "6.75.0",
                "--defer-known-withheld",
            ];
            if force {
                args.push("--force");
            }
            let result = f.run("held", &args)?;
            assert_eq!(result.status.code(), Some(1), "{corruption}, force={force}");
            assert_eq!(result.stdout, Vec::<u8>::new());
            assert!(!f.work.exists());
        }
    }
    Ok(())
}
