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

fn assert_withheld(path: &Path) -> Result<(), Box<dyn Error>> {
    for lifecycle in [
        None,
        Some("create"),
        Some("read"),
        Some("read,update"),
        Some("delete"),
    ] {
        for format in ["json", "terraform"] {
            for conditional in [false, true] {
                let out = policy(path, lifecycle, format, conditional)?;
                let stderr = String::from_utf8(out.stderr)?;
                assert_eq!(out.status.code(), Some(1), "{stderr}");
                assert!(out.stdout.is_empty(), "partial {format} policy escaped");
                assert!(
                    stderr.contains("unsupported version")
                        && stderr.contains("6.75.0")
                        && stderr.contains("terraform-provider-aws"),
                    "{stderr}"
                );
            }
        }
    }
    Ok(())
}

#[test]
fn withheld_release_rejects_ordinary_known_unknown_dynamic_and_mixed_requests()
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
                assert_withheld(&fixture.0)?;
            }
        }
    }
    Ok(())
}

#[test]
fn whole_withheld_release_has_no_safe_looking_partial_subset() -> Result<(), Box<dyn Error>> {
    for resource in [
        "aws_s3_bucket",
        "aws_iam_user",
        "aws_eventbridgev2_event_bus",
        "aws_timestreaminfluxdb_db_backup",
    ] {
        let fixture = Fixture::new("6.75.0")?;
        fixture.write(
            "main.tf",
            &format!("resource \"{resource}\" \"example\" {{}}\n"),
        )?;
        assert_withheld(&fixture.0)?;
    }
    Ok(())
}

#[test]
fn json_configuration_and_reachable_child_cannot_hide_the_withheld_version()
-> Result<(), Box<dyn Error>> {
    let fixture = Fixture::new("6.75.0")?;
    fixture.write("main.tf", "resource \"aws_s3_bucket\" \"supported\" {}\nmodule \"child\" { source = \"example/db/aws\" }\n")?;
    fixture.write(
        ".terraform/modules/modules.json",
        r#"{"Modules":[{"Key":"child","Dir":".terraform/modules/child"}]}"#,
    )?;
    fixture.write(".terraform/modules/child/db.tf.json", r#"{"resource":{"aws_timestreaminfluxdb_db_cluster":{"example":{"name":"example","restore":[{"source_db_backup_id":"backup-example","restore_mode":"NEW_RESOURCE"}]}}}}"#)?;
    assert_withheld(&fixture.0)?;
    Ok(())
}

#[test]
fn matching_historical_provider_remains_usable() -> Result<(), Box<dyn Error>> {
    for resource in [
        "aws_timestreaminfluxdb_db_cluster",
        "aws_timestreaminfluxdb_db_instance",
    ] {
        let fixture = Fixture::new("6.74.0")?;
        fixture.write(
            "main.tf",
            &format!("resource \"{resource}\" \"example\" {{ name = \"example\" }}\n"),
        )?;
        for lifecycle in [
            None,
            Some("create"),
            Some("read"),
            Some("update"),
            Some("delete"),
            Some("read,update,delete"),
        ] {
            for format in ["json", "terraform"] {
                for conditional in [false, true] {
                    let out = policy(&fixture.0, lifecycle, format, conditional)?;
                    assert!(
                        out.status.success(),
                        "{}",
                        String::from_utf8_lossy(&out.stderr)
                    );
                    assert!(!String::from_utf8_lossy(&out.stdout).contains("RestoreFromDbBackup"));
                }
            }
        }
    }
    Ok(())
}
