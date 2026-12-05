use std::{
    error::Error,
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
    sync::atomic::{AtomicU64, Ordering},
};

// Controlled initialized-module inputs. Neither Terraform nor AWS is executed.
struct Fixture(PathBuf);

impl Fixture {
    fn new(version: &str) -> Result<Self, Box<dyn Error>> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let path = std::env::temp_dir().join(format!(
            "cloudcover restore hold-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path)?;
        let result = Self(path);
        result.write(".terraform.lock.hcl", &format!("provider \"registry.terraform.io/hashicorp/aws\" {{\n version = \"{version}\"\n hashes = []\n}}\n"))?;
        Ok(result)
    }

    fn write(&self, name: &str, text: &str) -> Result<(), Box<dyn Error>> {
        let path = self.0.join(name);
        fs::create_dir_all(path.parent().ok_or("missing parent")?)?;
        fs::write(path, text)?;
        Ok(())
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn policy(
    path: &Path,
    lifecycle: Option<&str>,
    format: &str,
    conditional: bool,
) -> Result<Output, Box<dyn Error>> {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_cloudcover"));
    cmd.args(["policy", "--language", "terraform", "--format", format]);
    if let Some(lifecycle) = lifecycle {
        cmd.args(["--lifecycle", lifecycle]);
    }
    if conditional {
        cmd.arg("--include-conditional");
    }
    Ok(cmd.arg(path).output()?)
}

fn assert_held(path: &Path) -> Result<(), Box<dyn Error>> {
    for lifecycle in [None, Some("create"), Some("read,create")] {
        for format in ["json", "terraform"] {
            for conditional in [false, true] {
                let out = policy(path, lifecycle, format, conditional)?;
                let stderr = String::from_utf8(out.stderr)?;
                assert_eq!(out.status.code(), Some(1), "{stderr}");
                assert!(out.stdout.is_empty(), "partial {format} policy escaped");
                for message in [
                    "manual review",
                    "no policy was generated",
                    "cannot distinguish",
                    "NEW_RESOURCE",
                    "concrete backup ARN",
                    "StringEquals",
                    "timestream-influxdb:RestoreMode",
                    "--include-conditional does not override",
                ] {
                    assert!(stderr.contains(message), "missing {message}: {stderr}");
                }
            }
        }
    }
    Ok(())
}

#[test]
fn ordinary_known_unknown_dynamic_and_unsupported_restore_inputs_hold_whole_requests()
-> Result<(), Box<dyn Error>> {
    for resource in [
        "aws_timestreaminfluxdb_db_cluster",
        "aws_timestreaminfluxdb_db_instance",
    ] {
        for restore in [
            "",
            "restore {\n source_db_backup_id = \"backup-example\"\n restore_mode = \"NEW_RESOURCE\"\n}",
            "restore { source_db_backup_id = \"backup-example\" }",
            "restore {\n source_db_backup_id = var.backup_id\n restore_mode = var.restore_mode\n}",
            "dynamic \"restore\" {\n for_each = var.restores\n content { source_db_backup_id = restore.value.id }\n}",
            "restore {\n source_db_backup_id = \"backup-example\"\n restore_mode = \"REPLACE_EXISTING\"\n}",
        ] {
            for mixed in [false, true] {
                let fixture = Fixture::new("6.75.0")?;
                let mut text = format!(
                    "resource \"{resource}\" \"example\" {{\n name = \"example\"\n{restore}\n}}\n"
                );
                if mixed {
                    text.push_str("resource \"aws_s3_bucket\" \"supported\" {}\n");
                }
                fixture.write("main.tf", &text)?;
                assert_held(&fixture.0)?;
            }
        }
    }
    Ok(())
}

#[test]
fn json_configuration_and_reachable_child_cannot_hide_the_hold() -> Result<(), Box<dyn Error>> {
    let fixture = Fixture::new("6.75.0")?;
    fixture.write("main.tf", "resource \"aws_s3_bucket\" \"supported\" {}\nmodule \"child\" { source = \"example/db/aws\" }\n")?;
    fixture.write(
        ".terraform/modules/modules.json",
        r#"{"Modules":[{"Key":"child","Dir":".terraform/modules/child"}]}"#,
    )?;
    fixture.write(".terraform/modules/child/db.tf.json", r#"{"resource":{"aws_timestreaminfluxdb_db_cluster":{"example":{"name":"example","restore":[{"source_db_backup_id":"backup-example","restore_mode":"NEW_RESOURCE"}]}}}}"#)?;
    assert_held(&fixture.0)?;
    Ok(())
}

#[test]
fn historical_create_and_non_create_lifecycles_preserve_outputs() -> Result<(), Box<dyn Error>> {
    for resource in [
        "aws_timestreaminfluxdb_db_cluster",
        "aws_timestreaminfluxdb_db_instance",
    ] {
        let old = Fixture::new("6.74.0")?;
        let new = Fixture::new("6.75.0")?;
        let text = format!(
            "resource \"{resource}\" \"example\" {{\n name = \"example\"\n tags = {{ example = \"value\" }}\n}}\n"
        );
        old.write("main.tf", &text)?;
        new.write("main.tf", &text)?;
        for format in ["json", "terraform"] {
            for conditional in [false, true] {
                let historical = policy(&old.0, Some("create"), format, conditional)?;
                assert!(
                    historical.status.success(),
                    "{}",
                    String::from_utf8_lossy(&historical.stderr)
                );
                assert!(
                    !String::from_utf8_lossy(&historical.stdout).contains("RestoreFromDbBackup")
                );
                for lifecycle in ["read", "update", "delete", "read,update,delete"] {
                    let before = policy(&old.0, Some(lifecycle), format, conditional)?;
                    let after = policy(&new.0, Some(lifecycle), format, conditional)?;
                    assert!(
                        before.status.success(),
                        "{}",
                        String::from_utf8_lossy(&before.stderr)
                    );
                    assert!(
                        after.status.success(),
                        "{}",
                        String::from_utf8_lossy(&after.stderr)
                    );
                    assert_eq!(before.stdout, after.stdout);
                    assert!(
                        !String::from_utf8_lossy(&after.stdout).contains("RestoreFromDbBackup")
                    );
                }
            }
        }
    }
    Ok(())
}

#[test]
fn unrelated_normal_create_still_works() -> Result<(), Box<dyn Error>> {
    let old = Fixture::new("6.74.0")?;
    let new = Fixture::new("6.75.0")?;
    for resource in ["aws_s3_bucket", "aws_iam_user"] {
        let text = format!("resource \"{resource}\" \"example\" {{}}\n");
        old.write("main.tf", &text)?;
        new.write("main.tf", &text)?;
        for lifecycle in [None, Some("create")] {
            for format in ["json", "terraform"] {
                for conditional in [false, true] {
                    let before = policy(&old.0, lifecycle, format, conditional)?;
                    let after = policy(&new.0, lifecycle, format, conditional)?;
                    assert!(
                        before.status.success(),
                        "{}",
                        String::from_utf8_lossy(&before.stderr)
                    );
                    assert!(
                        after.status.success(),
                        "{}",
                        String::from_utf8_lossy(&after.stderr)
                    );
                    assert_eq!(before.stdout, after.stdout);
                }
            }
        }
    }
    Ok(())
}
