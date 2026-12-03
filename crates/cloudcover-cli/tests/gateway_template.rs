//! Offline consumer contract. Run unchanged against paired SAR snapshots too.
use cloudcover_aws::AwsProvider;
use cloudcover_core::ApiMethod;
use std::{
    error::Error,
    fs,
    path::PathBuf,
    process::Command,
    sync::atomic::{AtomicU64, Ordering},
};

struct Project(PathBuf);
impl Project {
    fn new() -> Result<Self, Box<dyn Error>> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let p = Self(std::env::temp_dir().join(format!(
            "cloudcover-gateway-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        )));
        fs::create_dir(&p.0)?;
        Ok(p)
    }
    fn terraform(version: &str) -> Result<Self, Box<dyn Error>> {
        let p = Self::new()?;
        fs::write(
            p.0.join("main.tf"),
            "terraform {\n required_providers {\n aws = { source = \"hashicorp/aws\" }\n }\n}\nresource \"aws_bedrockagentcore_gateway\" \"test\" {}\n",
        )?;
        fs::write(
            p.0.join(".terraform.lock.hcl"),
            format!(
                "provider \"registry.terraform.io/hashicorp/aws\" {{\n version = \"{version}\"\n}}\n"
            ),
        )?;
        Ok(p)
    }
    fn policy(
        &self,
        format: &str,
        conditional: bool,
        lifecycle: &str,
    ) -> Result<std::process::Output, Box<dyn Error>> {
        let mut c = Command::new(env!("CARGO_BIN_EXE_cloudcover"));
        c.args([
            "policy",
            "--language",
            "terraform",
            "--format",
            format,
            "--lifecycle",
            lifecycle,
        ]);
        if conditional {
            c.arg("--include-conditional");
        }
        Ok(c.arg(&self.0).output()?)
    }
}
impl Drop for Project {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn has_template_link() -> Result<bool, Box<dyn Error>> {
    Ok(AwsProvider::new()
        .iam_permissions(&ApiMethod::new("bedrock-agentcore", "CreateGateway"))?
        .contains(&"iam:PassWorkloadIdentityTemplate"))
}

#[test]
fn exact_terraform_versions_prove_create_omission_without_adding_a_template_grant()
-> Result<(), Box<dyn Error>> {
    let template = has_template_link()?;
    for version in ["6.54.0", "6.64.0", "6.74.0"] {
        let p = Project::terraform(version)?;
        for format in ["json", "terraform"] {
            for conditional in [false, true] {
                let out = p.policy(format, conditional, "create")?;
                let stderr = String::from_utf8(out.stderr)?;
                assert!(out.status.success(), "{version}/{format}: {stderr}");
                let stdout = String::from_utf8(out.stdout)?;
                assert!(stdout.contains("bedrock-agentcore:CreateGateway"));
                assert!(!stdout.contains("iam:PassWorkloadIdentityTemplate"));
                assert_eq!(
                    stderr.contains("omits workloadIdentityTemplateArn; not rendered"),
                    template
                );
            }
        }
    }
    Ok(())
}

#[test]
fn unreviewed_version_cannot_inherit_template_omission_proof() -> Result<(), Box<dyn Error>> {
    let template = has_template_link()?;
    // A supported mapping version is not proof of reviewed request omission.
    let p = Project::terraform("6.65.0")?;
    for format in ["json", "terraform"] {
        for conditional in [false, true] {
            let out = p.policy(format, conditional, "create")?;
            if template {
                assert!(!out.status.success());
                assert_eq!(out.stdout, [] as [u8; 0]);
                assert!(String::from_utf8(out.stderr)?.contains("omission is not proven"));
            } else {
                assert!(
                    out.status.success(),
                    "{}",
                    String::from_utf8_lossy(&out.stderr)
                );
            }
        }
    }
    Ok(())
}

#[test]
fn terraform_update_and_full_lifecycle_keep_independent_authorization_hold()
-> Result<(), Box<dyn Error>> {
    let method = ApiMethod::new("bedrock-agentcore", "UpdateGateway");
    let blocked = AwsProvider::new()
        .authorization_disposition(&method)
        .is_some_and(cloudcover_aws::OperationDisposition::blocks_policy);
    let p = Project::terraform("6.74.0")?;
    for lifecycle in ["update", "create,read,update,delete"] {
        for format in ["json", "terraform"] {
            for conditional in [false, true] {
                let out = p.policy(format, conditional, lifecycle)?;
                if blocked {
                    assert!(!out.status.success());
                    assert_eq!(out.stdout, [] as [u8; 0]);
                    let stderr = String::from_utf8(out.stderr)?;
                    assert!(
                        stderr.contains("UpdateGateway") && stderr.contains("manual_review"),
                        "{stderr}"
                    );
                } else {
                    assert!(
                        out.status.success(),
                        "{}",
                        String::from_utf8_lossy(&out.stderr)
                    );
                    assert!(
                        !String::from_utf8(out.stdout)?
                            .contains("iam:PassWorkloadIdentityTemplate")
                    );
                }
            }
        }
    }
    Ok(())
}
