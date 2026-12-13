use std::{
    error::Error,
    fs,
    path::PathBuf,
    process::{Command, Output},
    sync::atomic::{AtomicU64, Ordering},
};

struct Root(PathBuf);
impl Root {
    fn new(version: &str, extra: &str) -> Result<Self, Box<dyn Error>> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let root = Self(std::env::temp_dir().join(format!(
            "cloudcover-role-lifecycle-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        )));
        fs::create_dir(&root.0)?;
        fs::write(
            root.0.join(".terraform.lock.hcl"),
            format!(
                "provider \"registry.terraform.io/hashicorp/aws\" {{\n version=\"{version}\"\n}}\n"
            ),
        )?;
        fs::write(
            root.0.join("main.tf"),
            format!(
                r#"
resource "aws_iam_role_policy_attachment" "example" {{
  role="example-role"
  policy_arn="arn:aws:iam::111122223333:policy/example"
}}
{extra}
"#
            ),
        )?;
        Ok(root)
    }
    fn use_json(&self) -> Result<(), Box<dyn Error>> {
        fs::remove_file(self.0.join("main.tf"))?;
        fs::write(
            self.0.join("main.tf.json"),
            serde_json::to_vec(
                &serde_json::json!({"resource":{"aws_iam_role_policy_attachment":{"example":{"role":"example-role","policy_arn":"arn:aws:iam::111122223333:policy/example"}}}}),
            )?,
        )?;
        Ok(())
    }
    fn policy(
        &self,
        format: &str,
        conditional: bool,
        lifecycle: Option<&str>,
    ) -> Result<Output, Box<dyn Error>> {
        let mut command = Command::new(env!("CARGO_BIN_EXE_cloudcover"));
        command.args(["policy", "--language", "terraform", "--format", format]);
        if conditional {
            command.arg("--include-conditional");
        }
        if let Some(lifecycle) = lifecycle {
            command.args(["--lifecycle", lifecycle]);
        }
        Ok(command.arg(&self.0).output()?)
    }
}
impl Drop for Root {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn full_role_attachment_is_exactly_create_read_delete_and_update_only_is_not_success()
-> Result<(), Box<dyn Error>> {
    for version in ["6.73.0", "6.74.0"] {
        for json_input in [false, true] {
            let root = Root::new(version, "")?;
            if json_input {
                root.use_json()?;
            }
            for format in ["json", "terraform"] {
                for conditional in [false, true] {
                    let full = root.policy(format, conditional, None)?;
                    let explicit = root.policy(format, conditional, Some("create,read,delete"))?;
                    assert!(
                        full.status.success(),
                        "{}",
                        String::from_utf8_lossy(&full.stderr)
                    );
                    assert!(
                        explicit.status.success(),
                        "{}",
                        String::from_utf8_lossy(&explicit.stderr)
                    );
                    assert_eq!(full.stdout, explicit.stdout);
                    let policy = String::from_utf8(full.stdout)?;
                    for action in [
                        "iam:AttachRolePolicy",
                        "iam:DetachRolePolicy",
                        "iam:ListAttachedRolePolicies",
                    ] {
                        assert!(policy.contains(action));
                    }
                    assert!(!policy.contains("iam:CreateRole"));
                    let stderr = String::from_utf8(full.stderr)?;
                    assert!(
                        stderr.contains("not applicable")
                            && stderr.contains("ForceNew")
                            && stderr.contains("no in-place update handler"),
                        "{stderr}"
                    );
                    let update = root.policy(format, conditional, Some("update"))?;
                    assert_eq!(update.status.code(), Some(1));
                    assert_eq!(update.stdout, Vec::<u8>::new());
                    assert!(
                        String::from_utf8(update.stderr)?
                            .contains("no applicable provider handlers")
                    );
                    let read = root.policy(format, conditional, Some("read"))?;
                    assert!(read.status.success());
                    assert!(!String::from_utf8(read.stderr)?.contains("not applicable"));
                }
            }
        }
    }
    Ok(())
}

#[test]
fn unknown_updates_and_unreviewed_or_withheld_versions_remain_errors() -> Result<(), Box<dyn Error>>
{
    let unknown = Root::new(
        "6.74.0",
        r#"resource "aws_iam_user_policy_attachment" "example" {
 user="example-user"
 policy_arn="arn:aws:iam::111122223333:policy/example"
}"#,
    )?;
    for format in ["json", "terraform"] {
        for conditional in [false, true] {
            let output = unknown.policy(format, conditional, None)?;
            assert_eq!(output.status.code(), Some(1));
            assert_eq!(output.stdout, Vec::<u8>::new());
            assert!(
                String::from_utf8(output.stderr)?
                    .contains("resource aws_iam_user_policy_attachment update")
            );
        }
    }
    for version in ["6.72.0", "6.75.0", "6.76.0"] {
        let root = Root::new(version, "")?;
        for format in ["json", "terraform"] {
            for conditional in [false, true] {
                let output = root.policy(format, conditional, None)?;
                assert_eq!(output.status.code(), Some(1));
                assert_eq!(output.stdout, Vec::<u8>::new());
                let stderr = String::from_utf8(output.stderr)?;
                assert!(!stderr.contains("not applicable"), "{stderr}");
                if version == "6.72.0" {
                    assert!(stderr.contains("not mapped"));
                } else {
                    assert!(stderr.contains("unsupported version"));
                }
            }
        }
    }
    Ok(())
}

#[test]
fn mixed_update_keeps_other_handlers_without_attachment_grants() -> Result<(), Box<dyn Error>> {
    let root = Root::new(
        "6.74.0",
        r#"resource "aws_s3_bucket" "example" { bucket="example-review" }"#,
    )?;
    for format in ["json", "terraform"] {
        for conditional in [false, true] {
            let output = root.policy(format, conditional, Some("update"))?;
            assert!(
                output.status.success(),
                "{}",
                String::from_utf8_lossy(&output.stderr)
            );
            let policy = String::from_utf8(output.stdout)?;
            assert!(policy.contains("s3:"));
            assert!(!policy.contains("iam:AttachRolePolicy"));
            assert!(!policy.contains("iam:DetachRolePolicy"));
            assert!(String::from_utf8(output.stderr)?.contains("not applicable"));
        }
    }
    Ok(())
}
