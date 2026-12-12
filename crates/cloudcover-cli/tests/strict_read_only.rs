use serde_json::{Value, json};
use std::{
    error::Error,
    fs,
    path::PathBuf,
    process::{Command, Output},
    sync::atomic::{AtomicU64, Ordering},
};
struct Root(PathBuf);
impl Root {
    fn new(version: &str, kind: &str, json_input: bool) -> Result<Self, Box<dyn Error>> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let root = Self(std::env::temp_dir().join(format!(
            "cloudcover-strict-read-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        )));
        fs::create_dir(&root.0)?;
        fs::write(
            root.0.join(".terraform.lock.hcl"),
            format!(
                "provider \"registry.terraform.io/hashicorp/aws\" {{\nversion=\"{version}\"\n}}\n"
            ),
        )?;
        let secret = "data \"aws_secretsmanager_secret_rotation\" \"example\" { secret_id=\"example\" }\nresource \"aws_secretsmanager_secret_rotation\" \"managed\" {\n secret_id=\"example-managed\"\n rotation_lambda_arn=\"arn:aws:lambda:us-east-1:111122223333:function:example\"\n rotation_rules { automatically_after_days=30 }\n }\n";
        let table = "resource \"aws_dynamodb_table\" \"example\" {\n name=\"example\"\n hash_key=\"id\"\n attribute {\n name=\"id\"\n type=\"S\"\n }\n }\n";
        let bucket = "resource \"aws_s3_bucket\" \"example\" { bucket=\"example-review\" }\n";
        let text = match kind {
            "secret" => secret.to_owned(),
            "table" => table.to_owned(),
            "mixed" => format!("{secret}{table}"),
            "bucket" => bucket.to_owned(),
            _ => return Err("unknown synthetic kind".into()),
        };
        if json_input {
            let mut value = json!({});
            if ["secret", "mixed"].contains(&kind) {
                value["data"] = json!({"aws_secretsmanager_secret_rotation":{"example":{"secret_id":"example"}}});
                value["resource"]["aws_secretsmanager_secret_rotation"] = json!({"managed":{"secret_id":"example-managed","rotation_lambda_arn":"arn:aws:lambda:us-east-1:111122223333:function:example","rotation_rules":[{"automatically_after_days":30}]}});
            }
            if ["table", "mixed"].contains(&kind) {
                value["resource"]["aws_dynamodb_table"] = json!({"example":{"name":"example","hash_key":"id","attribute":[{"name":"id","type":"S"}]}});
            }
            if kind == "bucket" {
                value["resource"] =
                    json!({"aws_s3_bucket":{"example":{"bucket":"example-review"}}});
            }
            fs::write(root.0.join("main.tf.json"), serde_json::to_vec(&value)?)?;
        } else {
            fs::write(root.0.join("main.tf"), text)?;
        }
        Ok(root)
    }
    fn run(&self, format: &str, include: bool, extra: &[&str]) -> Result<Output, Box<dyn Error>> {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_cloudcover"));
        cmd.args(["policy", "--language", "terraform", "--format", format]);
        if include {
            cmd.arg("--include-conditional");
        }
        Ok(cmd.args(extra).arg(&self.0).output()?)
    }
}
impl Drop for Root {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn strict_read_selects_only_reads_and_matches_successful_ordinary_read()
-> Result<(), Box<dyn Error>> {
    for version in ["6.73.0", "6.74.0"] {
        for input_json in [false, true] {
            let root = Root::new(version, "secret", input_json)?;
            for format in ["json", "terraform"] {
                for include in [false, true] {
                    let strict = root.run(format, include, &["--read-only"])?;
                    assert!(
                        strict.status.success(),
                        "{}",
                        String::from_utf8_lossy(&strict.stderr)
                    );
                    let read = root.run(format, include, &["--lifecycle", "read"])?;
                    assert!(read.status.success());
                    assert_eq!(strict.stdout, read.stdout);
                    let explicit =
                        root.run(format, include, &["--read-only", "--lifecycle", "read"])?;
                    assert!(explicit.status.success());
                    assert_eq!(strict.stdout, explicit.stdout);
                    let text = String::from_utf8(strict.stdout)?;
                    assert!(text.contains("secretsmanager:DescribeSecret"));
                    for forbidden in [
                        "CreateSecret",
                        "DeleteSecret",
                        "TagResource",
                        "UntagResource",
                        "PutResourcePolicy",
                    ] {
                        assert!(!text.contains(forbidden), "{text}");
                    }
                    if format == "json" {
                        let parsed: Value = serde_json::from_str(&text)?;
                        assert_eq!(
                            parsed["Statement"][0]["Action"],
                            json!(["secretsmanager:DescribeSecret"])
                        );
                    }
                }
            }
            assert!(!root.0.join(".terraform").exists());
        }
    }
    Ok(())
}

#[test]
fn write_dependency_and_unknown_coverage_fail_without_any_partial_policy()
-> Result<(), Box<dyn Error>> {
    for json_input in [false, true] {
        for (kind, expected) in [
            ("table", "dynamodb:ReplicateSettings"),
            ("mixed", "dynamodb:ReplicateSettings"),
            ("bucket", "downstream FAS coverage"),
        ] {
            let root = Root::new("6.74.0", kind, json_input)?;
            for format in ["json", "terraform"] {
                for include in [false, true] {
                    let strict = root.run(format, include, &["--read-only"])?;
                    assert_eq!(strict.status.code(), Some(1));
                    assert_eq!(strict.stdout, Vec::<u8>::new());
                    let error = String::from_utf8(strict.stderr)?;
                    assert!(error.contains(expected), "{error}");
                    let ordinary = root.run(format, include, &["--lifecycle", "read"])?;
                    assert!(
                        ordinary.status.success(),
                        "{}",
                        String::from_utf8_lossy(&ordinary.stderr)
                    );
                    if kind != "bucket" {
                        assert!(
                            String::from_utf8(ordinary.stdout)?
                                .contains("dynamodb:ReplicateSettings")
                        );
                    }
                }
            }
        }
    }
    Ok(())
}

#[test]
fn strict_option_cannot_select_mutating_lifecycles_or_admit_a_withheld_version()
-> Result<(), Box<dyn Error>> {
    let root = Root::new("6.74.0", "secret", false)?;
    for extra in [
        vec!["--read-only", "--lifecycle", "create"],
        vec!["--lifecycle", "read,update", "--read-only"],
        vec!["--read-only", "--language", "go"],
    ] {
        let out = root.run("json", false, &extra)?;
        assert_eq!(out.status.code(), Some(2));
        assert_eq!(out.stdout, Vec::<u8>::new());
    }
    let withheld = Root::new("6.75.0", "secret", false)?;
    for format in ["json", "terraform"] {
        for include in [false, true] {
            let out = withheld.run(format, include, &["--read-only"])?;
            assert_eq!(out.status.code(), Some(1));
            assert_eq!(out.stdout, Vec::<u8>::new());
            assert!(String::from_utf8(out.stderr)?.contains("unsupported version"));
        }
    }
    Ok(())
}
