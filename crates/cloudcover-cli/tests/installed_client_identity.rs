#![cfg(unix)]

use serde_json::json;
use std::{
    error::Error,
    fs,
    os::unix::fs::PermissionsExt,
    path::PathBuf,
    process::Command,
    sync::atomic::{AtomicU64, Ordering},
};

struct Project(PathBuf);
impl Project {
    fn new(
        language: &str,
        service: &str,
        operation: &str,
        mixed: bool,
    ) -> Result<Self, Box<dyn Error>> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "cloudcover installed identity-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&dir)?;
        let project = Self(dir);
        let file = project.0.join(if language == "python" {
            "app.py"
        } else {
            "app.rb"
        });
        fs::write(
            &file,
            "# Controlled installed-model boundary fixture; source is never executed.\n",
        )?;
        let mut candidates = Vec::new();
        if mixed {
            candidates.push(("S3", "GetObject"));
        }
        candidates.push((service, operation));
        let calls: Vec<_> = candidates.into_iter().map(|(service, operation)| {
            if language == "python" {
                json!({"reference":{"module":"boto3","receiver":service,"name":operation},"candidate":{"service":service,"name":operation},"path":file,"line":1,"column":1})
            } else {
                json!({"package":"aws-sdk-controlled-model","version":"0.0.0","client":format!("Aws::{service}::Client"),"method":operation,"service":service,"operation":operation,"path":file,"line":1,"column":1})
            }
        }).collect();
        let response =
            json!({"calls":calls,"diagnostics":[],"sdk_version":"controlled-model-boundary"});
        fs::write(
            project.0.join("response.json"),
            serde_json::to_vec(&response)?,
        )?;
        // Substitute only the analyzer subprocess boundary. This exercises the
        // real CLI's installed-client resolver and both renderers without gems,
        // boto3, network access, or changing the pinned SAR. Separate local
        // verification uses the actual installed botocore model and live SAR.
        let runner = if language == "python" {
            "python-model"
        } else {
            "ruby"
        };
        fs::write(
            project.0.join(runner),
            "#!/usr/bin/env python3\nimport pathlib,sys\nsys.stdin.buffer.read()\nsys.stdout.buffer.write(pathlib.Path(__file__).with_name('response.json').read_bytes())\n",
        )?;
        fs::set_permissions(project.0.join(runner), fs::Permissions::from_mode(0o700))?;
        Ok(project)
    }
    fn policy(
        &self,
        language: &str,
        format: &str,
        conditional: bool,
    ) -> Result<std::process::Output, Box<dyn Error>> {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_cloudcover"));
        cmd.args(["policy", "--language", language, "--format", format]);
        if conditional {
            cmd.arg("--include-conditional");
        }
        cmd.env("CLOUDCOVER_PYTHON", self.0.join("python-model"));
        let mut paths = vec![self.0.clone()];
        paths.extend(std::env::split_paths(
            &std::env::var_os("PATH").unwrap_or_default(),
        ));
        cmd.env("PATH", std::env::join_paths(paths)?);
        Ok(cmd.arg(&self.0).output()?)
    }
}
impl Drop for Project {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn gateway_template_unknown_request_evidence_rejects_the_whole_policy() -> Result<(), Box<dyn Error>>
{
    let template = cloudcover_aws::AwsProvider::new()
        .iam_permissions(&cloudcover_core::ApiMethod::new(
            "bedrock-agentcore",
            "CreateGateway",
        ))?
        .contains(&"iam:PassWorkloadIdentityTemplate");
    for language in ["python", "ruby"] {
        for mixed in [false, true] {
            // Controlled operation-only analyzer evidence cannot prove omission.
            // Actual argument shapes are separately exercised with installed SDKs.
            let project =
                Project::new(language, "BedrockAgentCoreControl", "CreateGateway", mixed)?;
            for format in ["json", "terraform"] {
                for conditional in [false, true] {
                    let output = project.policy(language, format, conditional)?;
                    let stderr = String::from_utf8(output.stderr)?;
                    if template {
                        assert_eq!(output.status.code(), Some(1), "{stderr}");
                        assert!(
                            output.stdout.is_empty(),
                            "partial {language}/{format} policy"
                        );
                        assert!(
                            stderr.contains("unsupported request evidence")
                                && stderr.contains("omission is not proven"),
                            "{stderr}"
                        );
                        assert!(stderr.contains(
                            "StringEquals iam:PassedToService = bedrock-agentcore.amazonaws.com"
                        ));
                    } else {
                        assert!(output.status.success(), "{stderr}");
                        assert!(
                            !String::from_utf8(output.stdout)?
                                .contains("iam:PassWorkloadIdentityTemplate")
                        );
                    }
                }
            }
        }
    }
    Ok(())
}

#[test]
fn local_extension_models_cannot_emit_legacy_or_partial_policies() -> Result<(), Box<dyn Error>> {
    for language in ["python", "ruby"] {
        for operation in ["GetConfiguration", "GetFlag"] {
            for mixed in [false, true] {
                let project = Project::new(language, "AppConfigCloudExtension", operation, mixed)?;
                for format in ["json", "terraform"] {
                    for conditional in [false, true] {
                        let output = project.policy(language, format, conditional)?;
                        let stderr = String::from_utf8(output.stderr)?;
                        assert_eq!(output.status.code(), Some(1), "{stderr}");
                        assert!(
                            output.stdout.is_empty(),
                            "partial {language}/{format} policy"
                        );
                        assert!(
                            stderr.contains(&format!(
                                "unknown AWS API method AppConfigCloudExtension:{operation}"
                            )),
                            "{stderr}"
                        );
                    }
                }
            }
        }
    }
    Ok(())
}

#[test]
fn supported_installed_client_identities_keep_their_policies() -> Result<(), Box<dyn Error>> {
    for language in ["python", "ruby"] {
        for (service, operation, permission) in [
            (
                "AppConfig",
                "GetConfiguration",
                "appconfig:GetConfiguration",
            ),
            (
                "AppConfigData",
                "GetLatestConfiguration",
                "appconfig:GetLatestConfiguration",
            ),
            ("SFN", "StartExecution", "states:StartExecution"),
        ] {
            let project = Project::new(language, service, operation, false)?;
            for format in ["json", "terraform"] {
                for conditional in [false, true] {
                    let output = project.policy(language, format, conditional)?;
                    assert!(
                        output.status.success(),
                        "{}",
                        String::from_utf8_lossy(&output.stderr)
                    );
                    assert!(String::from_utf8(output.stdout)?.contains(permission));
                }
            }
        }
    }
    Ok(())
}
