#![cfg(all(feature = "generator", unix))]

use std::{error::Error, fs, os::unix::fs::PermissionsExt, process::Command};

use serde_json::{Value, json};

// Run the real Rust generator. Git checkout/module discovery and the Go
// analyzer are controlled local boundaries; this is not upstream extraction.
#[test]
fn sdk_handoff_rejects_held_requests_but_retains_unheld_compatibility() -> Result<(), Box<dyn Error>>
{
    const MODULE: &str = "github.com/aws/aws-sdk-go-v2/service/marketplacereporting";
    for (version, held) in [("1.16.9", false), ("1.17.0", true), ("99.0.0", true)] {
        let root = tempfile::tempdir()?;
        let bin = root.path().join("bin");
        let work = root.path().join("work");
        let output = root.path().join("output");
        let provider = work.join("provider/gopath/src/github.com/hashicorp/terraform-provider-aws");
        fs::create_dir_all(&provider)?;
        fs::create_dir(&bin)?;
        fs::create_dir(&output)?;
        let sentinel = output.join("6.74.0.json");
        let previous = json!({"provider_version":"6.74.0","remove":[],"upsert":
            [["resource","aws_test","read",[["marketplace-reporting","GetBuyerDashboard"]]]]});
        fs::write(&sentinel, serde_json::to_vec(&previous)?)?;
        let before = fs::read(&sentinel)?;
        // Valid cache made at reviewed pre-guard head 7af6310. It must not
        // bypass the new dependency handoff even without --refresh-cache.
        let old_cache = work.join("snapshots/b95c12a57b0831bc/6.74.1.json");
        if held {
            fs::create_dir_all(old_cache.parent().ok_or("cache parent")?)?;
            let mut cached = previous.clone();
            cached["provider_version"] = json!("6.74.1");
            fs::write(&old_cache, serde_json::to_vec(&cached)?)?;
        }
        fs::write(
            provider.join("go.mod"),
            format!(
                "module github.com/hashicorp/terraform-provider-aws\n\nrequire {MODULE} v{version}\n"
            ),
        )?;
        let analyzer = root.path().join("analyzer");
        for (path, script) in [
            (
                bin.join("git"),
                r#"#!/bin/sh
case "$*" in
  'init --quiet '*) exit 0 ;;
  *'remote get-url origin') echo 'https://github.com/hashicorp/terraform-provider-aws' ;;
  *'rev-parse --verify --quiet HEAD') exit 1 ;;
  *'fetch '*|*'checkout '*|*'clean -fdx') exit 0 ;;
  *) echo "unexpected controlled git: $*" >&2; exit 91 ;;
esac
"#,
            ),
            (
                bin.join("go"),
                r#"#!/bin/sh
case "$*" in
  'build -o '*) /bin/cp "$TEST_ANALYZER" "$3" ;;
  'list -m -json all') printf '%s\n' "$TEST_MODULES" ;;
  *) echo "unexpected controlled go: $*" >&2; exit 91 ;;
esac
"#,
            ),
            (
                analyzer.clone(),
                r#"#!/bin/sh
: > "$ANALYZER_CALLED"
printf '%s\n' '[{"kind":"resource","type_name":"aws_test","action":"read","api_methods":[{"service":"marketplace-reporting","name":"GetBuyerDashboard"}]}]'
"#,
            ),
        ] {
            fs::write(&path, script)?;
            fs::set_permissions(path, fs::Permissions::from_mode(0o755))?;
        }
        // Include a legitimate unheld dependency: held requests must reject
        // the complete selection rather than publish the unaffected subset.
        let modules = format!(
            "{}\n{}",
            json!({"Path":MODULE,"Version":format!("v{version}")}),
            json!({"Path":"github.com/aws/aws-sdk-go-v2/service/s3","Version":"v1.104.0"})
        );
        let called = root.path().join("analyzer-called");
        let result = Command::new(env!("CARGO_BIN_EXE_generate-terraform-provider-aws-data"))
            .args(["--version", "6.74.1", "--output-dir"])
            .arg(&output)
            .arg("--work-dir")
            .arg(&work)
            .env("PATH", &bin)
            .env("TEST_ANALYZER", analyzer)
            .env("TEST_MODULES", modules)
            .env("ANALYZER_CALLED", &called)
            .env("GOPROXY", "off")
            .output()?;
        assert!(result.stdout.is_empty());
        let handoff = work.join("cloudcover-aws-sdk-go-v2-mappings.json");
        if held {
            assert_eq!(result.status.code(), Some(1));
            let diagnostic = String::from_utf8(result.stderr)?;
            assert!(
                diagnostic.contains(&format!(
                    "SDK release admission blocked: {MODULE}@{version}"
                )),
                "{diagnostic}"
            );
            assert!(!handoff.exists());
            assert!(!called.exists());
            assert_eq!(fs::read_dir(&output)?.count(), 1);
            assert_eq!(fs::read(&sentinel)?, before);
        } else {
            assert!(
                result.status.success(),
                "{}",
                String::from_utf8_lossy(&result.stderr)
            );
            assert!(called.exists());
            let rows: Vec<Value> = serde_json::from_slice(&fs::read(handoff)?)?;
            assert!(
                rows.iter()
                    .any(|r| r["package"] == MODULE && r["method"] == "GetBuyerDashboard")
            );
            assert!(
                !rows
                    .iter()
                    .any(|r| r["package"] == MODULE && r["method"] == "TagResource")
            );
            assert!(output.join("6.74.1.json").exists());
            let retained: Value = serde_json::from_slice(&fs::read(&sentinel)?)?;
            assert_eq!(retained, previous);
        }
    }
    Ok(())
}
