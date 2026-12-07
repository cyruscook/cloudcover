use std::{error::Error, fs, path::PathBuf, process::Command};

use serde_json::{Value, json};

struct Root(PathBuf);

impl Root {
    fn new(json_format: bool) -> Result<Self, Box<dyn Error>> {
        let root = Self(std::env::temp_dir().join(format!(
            "cloudcover-terraform-coverage-{}-{json_format}",
            std::process::id()
        )));
        fs::create_dir(&root.0)?;
        fs::write(
            root.0.join(".terraform.lock.hcl"),
            "provider \"registry.terraform.io/hashicorp/aws\" {\n version = \"6.74.0\"\n}\n",
        )?;
        let attachment =
            json!({"user":"example-user", "policy_arn":"arn:aws:iam::111122223333:policy/example"});
        let validation =
            json!({"certificate_arn":"arn:aws:acm:us-east-1:111122223333:certificate/example"});
        if json_format {
            fs::write(
                root.0.join("main.tf.json"),
                serde_json::to_vec(&json!({"resource":{
                    "aws_s3_bucket":{"example":{"bucket":"example-cloudcover-review"}},
                    "aws_iam_user_policy_attachment":{"example":attachment},
                    "aws_acm_certificate_validation":{"one":validation,"two":validation}
                }}))?,
            )?;
        } else {
            fs::write(
                root.0.join("main.tf"),
                r#"
resource "aws_s3_bucket" "example" { bucket = "example-cloudcover-review" }
resource "aws_iam_user_policy_attachment" "example" {
  user = "example-user"
  policy_arn = "arn:aws:iam::111122223333:policy/example"
}
resource "aws_acm_certificate_validation" "one" {
  certificate_arn = "arn:aws:acm:us-east-1:111122223333:certificate/example"
}
resource "aws_acm_certificate_validation" "two" {
  certificate_arn = "arn:aws:acm:us-east-1:111122223333:certificate/example"
}
"#,
            )?;
        }
        Ok(root)
    }
}
impl Drop for Root {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn every_selected_missing_terraform_reference_is_reported_once() -> Result<(), Box<dyn Error>> {
    for json_format in [false, true] {
        let root = Root::new(json_format)?;
        for format in ["json", "terraform"] {
            for conditional in [false, true] {
                for (lifecycle, expected) in [
                    (
                        None,
                        vec![
                            "resource aws_acm_certificate_validation update",
                            "resource aws_iam_user_policy_attachment update",
                        ],
                    ),
                    (
                        Some("update"),
                        vec![
                            "resource aws_acm_certificate_validation update",
                            "resource aws_iam_user_policy_attachment update",
                        ],
                    ),
                ] {
                    let mut command = Command::new(env!("CARGO_BIN_EXE_cloudcover"));
                    command.args(["policy", "--language", "terraform", "--format", format]);
                    if conditional {
                        command.arg("--include-conditional");
                    }
                    if let Some(lifecycle) = lifecycle {
                        command.args(["--lifecycle", lifecycle]);
                    }
                    let output = command.arg(&root.0).output()?;
                    assert_eq!(output.status.code(), Some(1));
                    assert_eq!(output.stdout, Vec::<u8>::new(), "partial policy escaped");
                    let stderr = String::from_utf8(output.stderr)?;
                    let actual: Vec<_> = stderr
                        .lines()
                        .map(|line| line.trim_start_matches("error: "))
                        .map(|line| {
                            line.strip_prefix(
                                "Terraform reference is not mapped by AWS provider data: ",
                            )
                            .ok_or("unexpected diagnostic")
                        })
                        .collect::<Result<_, _>>()?;
                    assert_eq!(actual, expected, "{stderr}");
                }
            }
        }
        let output = Command::new(env!("CARGO_BIN_EXE_cloudcover"))
            .args(["policy", "--language", "terraform", "--lifecycle", "read"])
            .arg(&root.0)
            .output()?;
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let policy: Value = serde_json::from_slice(&output.stdout)?;
        let text = policy.to_string();
        assert!(text.contains("iam:ListAttachedUserPolicies"));
        assert!(text.contains("acm:DescribeCertificate"));
        assert!(!text.contains("iam:AttachUserPolicy"));
        assert!(!text.contains("s3:CreateBucket"));
        assert!(
            !root.0.join(".terraform").exists(),
            "analysis initialized Terraform"
        );
    }
    Ok(())
}
