#![cfg(all(feature = "generator", unix))]

use serde_json::{Value, json};
use std::{error::Error, fs, os::unix::fs::PermissionsExt, path::Path, process::Command};

fn script(path: &Path, source: &str) -> Result<(), Box<dyn Error>> {
    fs::write(path, source)?;
    fs::set_permissions(path, fs::Permissions::from_mode(0o755))?;
    Ok(())
}
fn snapshot(module: &str) -> Value {
    json!({"module_path":module,"releases":[{"module_version":"1.0.0","remove":[],"upsert":[[module,"Client","Old",[["s3","Old"]]]]}]})
}

#[test]
#[allow(clippy::too_many_lines)]
fn actual_scheduled_workflow_defers_only_known_holds_and_keeps_fatal_errors_red()
-> Result<(), Box<dyn Error>> {
    let root = tempfile::tempdir()?;
    let output = root.path().join("data");
    let work = root.path().join("work");
    let bin = root.path().join("bin");
    fs::create_dir(&output)?;
    fs::create_dir(&bin)?;
    let s3 = output.join("s3.json");
    let untouched = output.join("unselected.json");
    let old = serde_json::to_vec_pretty(&snapshot("github.com/aws/aws-sdk-go-v2/service/s3"))?;
    let other =
        serde_json::to_vec_pretty(&snapshot("github.com/aws/aws-sdk-go-v2/service/unselected"))?;
    fs::write(&s3, &old)?;
    fs::write(&untouched, &other)?;
    let log = root.path().join("analysis.log");
    let analyzer = root.path().join("analyzer");
    script(
        &analyzer,
        r#"#!/bin/sh
printf '%s\n' "$5" >> "$TEST_ANALYSIS_LOG"
if [ "$TEST_CASE" = empty-analysis ]; then echo '[]'; exit 0; fi
if [ "$TEST_CASE" = invalid-analysis ]; then echo 'invalid JSON'; exit 0; fi
if [ "$TEST_CASE" = empty-analysis-late ] && [ "$5" = github.com/aws/aws-sdk-go-v2/service/zzz ]; then echo '[]'; exit 0; fi
if [ "$5" = github.com/aws/aws-sdk-go-v2/service/zzz ]; then echo 'controlled unexpected analysis fault' >&2; exit 73; fi
printf '[{"package":"%s","receiver":"Client","method":"New","api_methods":[{"service":"s3","name":"New"}]}]\n' "$5"
"#,
    )?;
    script(
        &bin.join("git"),
        r#"#!/bin/sh
case "$1" in
  --version) exit 0 ;;
  ls-remote)
    if [ "$TEST_CASE" = discovery-fault ]; then echo 'controlled discovery fault' >&2; exit 72; fi
    if [ "$TEST_CASE" = bounded ]; then
      i=0; while [ "$i" -lt 105 ]; do printf '%040d\trefs/tags/service/marketplacereporting/v1.17.%s\n' 0 "$i"; i=$((i+1)); done; exit 0
    fi
    if [ "$TEST_CASE" = malformed ]; then echo 'not a git record'; exit 0; fi
    if [ "$TEST_CASE" = unknown-nested ]; then printf '%040d\trefs/tags/service/other/internal/testing/v1.0.0-preview\n' 0; exit 0; fi
    if [ "$TEST_CASE" = public-nested ]; then printf '%040d\trefs/tags/service/bedrockruntime/public/testing/v1.0.0\n' 0; exit 0; fi
    if [ "$TEST_CASE" = invalid-testing-version ]; then printf '%040d\trefs/tags/service/bedrockruntime/internal/testing/v1.0.0-preview.01\n' 0; exit 0; fi
    if [ "$TEST_CASE" = incompatible-testing-major ]; then printf '%040d\trefs/tags/service/bedrockruntime/internal/testing/v2.0.0\n' 0; exit 0; fi
    if [ "$TEST_CASE" = invalid-tag ]; then printf '%040d\trefs/tags/service/s3/vbad\n' 0; exit 0; fi
    if [ "$TEST_CASE" = empty ]; then exit 0; fi
    printf '%040d\trefs/tags/service/marketplacereporting/v1.17.0\n' 0
    printf '%040d\trefs/tags/service/partnercentralanalytics/v1.0.0\n' 0
    printf '%040d\trefs/tags/service/s3/v1.1.0-rc.1\n' 0
    printf '%040d\trefs/tags/service/internal/s3shared/v1.0.0\n' 0
    printf '%040d\trefs/tags/service/s3/internal/configtesting/v0.1.0\n' 0
    printf '%040d\trefs/tags/service/s3/internal/configtesting/v1.1.4\n' 0
    printf '%040d\trefs/tags/service/bedrockruntime/internal/testing/v1.0.0-preview\n' 0
    printf '%040d\trefs/tags/service/bedrockruntime/internal/testing/v1.0.0-preview.1\n' 0
    printf '%040d\trefs/tags/service/bedrockruntime/internal/testing/v1.0.1-preview\n' 0
    printf '%040d\trefs/tags/service/bedrockruntime/internal/testing/v1.0.0\n' 0
    if [ "$TEST_CASE" != known-only ]; then printf '%040d\trefs/tags/service/s3/v1.0.1\n' 0; fi
    if [ "$TEST_CASE" = fatal-late ] || [ "$TEST_CASE" = empty-analysis-late ]; then printf '%040d\trefs/tags/service/zzz/v1.0.0\n' 0; fi ;;
  *) echo 'unexpected controlled git invocation' >&2; exit 91 ;;
esac
"#,
    )?;
    script(
        &bin.join("go"),
        r#"#!/bin/sh
case "$1" in
  version) exit 0 ;;
  build) cp "$TEST_ANALYZER" "$3" ;;
  mod) if [ "$TEST_CASE" = missing-module ]; then echo '{}'; else printf '{"Dir":"%s"}\n' "$TEST_SOURCE"; fi ;;
  *) echo 'unexpected controlled go invocation' >&2; exit 91 ;;
esac
"#,
    )?;
    // Execute the exact scheduled workflow shell. Cargo is replaced only at
    // its invocation boundary by the already-built, real Rust executable.
    script(
        &bin.join("cargo"),
        r#"#!/bin/sh
while [ "$1" != -- ]; do shift; done
shift
exec "$TEST_GENERATOR" "$@" --output-dir "$TEST_OUTPUT" --work-dir "$TEST_WORK"
"#,
    )?;
    let workflow = include_str!("../../../../.github/workflows/update-aws-sdk-go-v2-data.yml");
    let scheduled = workflow
        .split("- name: Generate scheduled stable service proposal")
        .nth(1)
        .ok_or("scheduled step")?
        .split("\n      - name:")
        .next()
        .ok_or("step end")?;
    assert!(scheduled.contains("if: github.event_name == 'schedule'"));
    let shell = scheduled
        .split("run: ")
        .nth(1)
        .ok_or("scheduled command")?
        .trim();
    assert!(shell.ends_with("--all --defer-known-withheld"));
    let manual = workflow
        .split("- name: Generate all stable service releases")
        .nth(1)
        .ok_or("manual step")?
        .split("\n      - name:")
        .next()
        .ok_or("manual end")?;
    assert!(manual.contains("github.event_name == 'workflow_dispatch' && inputs.tag == ''"));
    assert!(!manual.contains("--defer-known-withheld"));
    let path = format!("{}:{}", bin.display(), std::env::var("PATH")?);
    let run = |case: &str, args: Option<&[&str]>| {
        let mut cmd = if let Some(args) = args {
            let mut cmd = Command::new(env!("CARGO_BIN_EXE_generate-aws-sdk-go-v2-data"));
            cmd.args(args)
                .arg("--output-dir")
                .arg(&output)
                .arg("--work-dir")
                .arg(&work);
            cmd
        } else {
            let mut cmd = Command::new("bash");
            cmd.args(["-e", "-c", shell]);
            cmd
        };
        cmd.env("PATH", &path)
            .env("TEST_CASE", case)
            .env("TEST_ANALYZER", &analyzer)
            .env("TEST_SOURCE", root.path())
            .env("TEST_ANALYSIS_LOG", &log)
            .env(
                "TEST_GENERATOR",
                env!("CARGO_BIN_EXE_generate-aws-sdk-go-v2-data"),
            )
            .env("TEST_OUTPUT", &output)
            .env("TEST_WORK", &work)
            .output()
    };
    let noop = run("known-only", None)?;
    assert!(
        noop.status.success(),
        "{}",
        String::from_utf8_lossy(&noop.stderr)
    );
    let report: Value = serde_json::from_slice(&noop.stdout)?;
    assert_eq!(report["deferred_release_count"], 2);
    assert_eq!(report["prepared_release_count"], 0);
    assert_eq!(
        report["deferred_releases"]
            .as_array()
            .ok_or("deferrals")?
            .len(),
        2
    );
    assert!(!work.exists());
    assert!(!log.exists());
    assert_eq!(fs::read(&s3)?, old);
    let bounded = run("bounded", None)?;
    assert!(bounded.status.success());
    let report: Value = serde_json::from_slice(&bounded.stdout)?;
    assert_eq!(report["deferred_release_count"], 105);
    assert_eq!(
        report["deferred_releases"]
            .as_array()
            .ok_or("preview")?
            .len(),
        100
    );
    assert_eq!(report["deferred_preview_truncated"], true);
    assert!(!work.exists());
    for args in [
        vec!["--all"],
        vec!["--tag", "service/marketplacereporting/v1.17.0"],
    ] {
        let rejected = run("known-only", Some(&args))?;
        assert_eq!(rejected.status.code(), Some(1));
        assert_eq!(rejected.stdout, Vec::<u8>::new());
        assert!(String::from_utf8(rejected.stderr)?.contains("SDK release admission blocked"));
    }
    for args in [
        vec!["--all", "--force", "--defer-known-withheld"],
        vec!["--tag", "service/s3/v1.0.1", "--defer-known-withheld"],
    ] {
        assert!(!run("known-only", Some(&args))?.status.success());
    }
    for case in [
        "malformed",
        "invalid-tag",
        "unknown-nested",
        "public-nested",
        "invalid-testing-version",
        "incompatible-testing-major",
        "empty",
        "discovery-fault",
        "fatal-late",
        "empty-analysis",
        "empty-analysis-late",
        "invalid-analysis",
        "missing-module",
        "corrupt",
        "held-history",
        "legacy-corrupt",
        "identity-drift",
        "ambiguous-history",
    ] {
        let extra = output.join("marketplacereporting.json");
        if case == "corrupt" {
            fs::write(&extra, "{")?;
        }
        if case == "held-history" {
            let mut held = snapshot("github.com/aws/aws-sdk-go-v2/service/marketplacereporting");
            held["releases"][0]["module_version"] = json!("1.17.0");
            fs::write(&extra, serde_json::to_vec(&held)?)?;
        }
        if case == "identity-drift" {
            fs::write(
                &extra,
                serde_json::to_vec(&snapshot("github.com/aws/aws-sdk-go-v2/service/other"))?,
            )?;
        }
        let duplicate = output.join("s3");
        if case == "ambiguous-history" {
            fs::create_dir(&duplicate)?;
            fs::write(
                duplicate.join("1.0.0.json"),
                r#"{"module_path":"github.com/aws/aws-sdk-go-v2/service/s3","module_version":"1.0.0","remove":[],"upsert":[]}"#,
            )?;
        }
        let legacy = output.join("legacy");
        if case == "legacy-corrupt" {
            fs::create_dir(&legacy)?;
            fs::write(
                legacy.join("1.0.0.json"),
                r#"{"module_path":"github.com/aws/aws-sdk-go-v2/service/legacy","module_version":"1.0.0","remove":[["p","C","Missing"]],"upsert":[]}"#,
            )?;
        }
        let result = run(case, None)?;
        assert_eq!(
            result.status.code(),
            Some(1),
            "{case}: {}",
            String::from_utf8_lossy(&result.stderr)
        );
        assert!(result.stdout.is_empty(), "{case}");
        if case == "empty-analysis" {
            assert!(String::from_utf8_lossy(&result.stderr).contains(
                "scheduled SDK analysis returned empty mappings for github.com/aws/aws-sdk-go-v2/service/s3@v1.0.1"
            ));
        }
        if case == "empty-analysis-late" {
            assert!(String::from_utf8_lossy(&result.stderr).contains(
                "scheduled SDK analysis returned empty mappings for github.com/aws/aws-sdk-go-v2/service/zzz@v1.0.0"
            ));
        }
        assert_eq!(fs::read(&s3)?, old, "{case}: early service changed");
        assert_eq!(
            fs::read(&untouched)?,
            other,
            "{case}: retained service changed"
        );
        assert!(!output.join("zzz.json").exists());
        if extra.exists() {
            fs::remove_file(extra)?;
        }
        if legacy.exists() {
            fs::remove_dir_all(legacy)?;
        }
        if duplicate.exists() {
            fs::remove_dir_all(duplicate)?;
        }
    }
    if log.exists() {
        fs::remove_file(&log)?;
    }
    let mixed = run("mixed", None)?;
    assert!(
        mixed.status.success(),
        "{}",
        String::from_utf8_lossy(&mixed.stderr)
    );
    let report: Value = serde_json::from_slice(&mixed.stdout)?;
    assert_eq!(report["deferred_release_count"], 2);
    assert_eq!(report["prepared_release_count"], 1);
    let added: Value = serde_json::from_slice(&fs::read(&s3)?)?;
    assert_eq!(
        added["releases"][0],
        serde_json::from_slice::<Value>(&old)?["releases"][0]
    );
    assert_eq!(added["releases"][1]["module_version"], "1.0.1");
    assert_eq!(fs::read(&untouched)?, other);
    assert_eq!(fs::read_to_string(&log)?.lines().count(), 1);
    assert_eq!(fs::read_dir(&output)?.count(), 2);
    let bytes = fs::read(&s3)?;
    let repeat = run("mixed", None)?;
    assert!(repeat.status.success());
    assert_eq!(
        serde_json::from_slice::<Value>(&repeat.stdout)?["prepared_release_count"],
        0
    );
    assert_eq!(fs::read(&s3)?, bytes);
    let manual = run("mixed", Some(&["--tag", "service/s3/v1.0.1"]))?;
    assert!(
        manual.status.success(),
        "{}",
        String::from_utf8_lossy(&manual.stderr)
    );
    assert_eq!(manual.stdout, Vec::<u8>::new());
    assert_eq!(serde_json::from_slice::<Value>(&fs::read(&s3)?)?, added);
    Ok(())
}
