use std::{
    error::Error,
    fmt::Write,
    fs,
    path::PathBuf,
    process::{Command, Output},
    sync::atomic::{AtomicU64, Ordering},
};

use cloudcover_aws::{AwsError, AwsProvider};
use cloudcover_core::{CloudProvider, Language, ResolvedSdk, Sdk, SdkModule};

struct Project(PathBuf);

impl Project {
    fn new(
        language: &str,
        assurance: bool,
        operation: &str,
        mixed: bool,
    ) -> Result<Self, Box<dyn Error>> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let project = loop {
            let path = std::env::temp_dir().join(format!(
                "cloudcover assurance review-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            match fs::create_dir(&path) {
                Ok(()) => break Self(path),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(error) => return Err(error.into()),
            }
        };
        if language == "go" {
            let module = include_str!("fixtures/assurance-review/go.mod");
            let module = if assurance {
                module.to_owned()
            } else {
                module
                    .lines()
                    .filter(|line| !line.contains("/assurance "))
                    .collect::<Vec<_>>()
                    .join("\n")
            };
            project.write("go.mod", &module)?;
            project.write("go.sum", include_str!("fixtures/assurance-review/go.sum"))?;
            let service = if assurance { "assurance" } else { "s3" };
            let (import, parameter, call) = if mixed {
                (
                    ";s \"github.com/aws/aws-sdk-go-v2/service/s3\"",
                    ",other *s.Client",
                    ";other.GetObject(ctx,nil)",
                )
            } else {
                ("", "", "")
            };
            project.write("main.go", &format!("package fixture\nimport (\"context\";a \"github.com/aws/aws-sdk-go-v2/service/{service}\"{import})\nfunc Run(ctx context.Context,c *a.Client{parameter}){{c.{operation}(ctx,nil){call}}}\n"))?;
        } else {
            project.write("package.json", "{\"type\":\"module\"}")?;
            // Controlled declarations identify SDK calls; no SDK JavaScript is
            // executed. Actual-package previews separately test both bot heads.
            for (service, version, client, commands) in [
                (
                    "assurance",
                    "3.1183.0",
                    "AssuranceClient",
                    &[
                        "AcceptInvitation",
                        "CreateEnvironment",
                        "UpdateEnvironment",
                        "GetEnvironment",
                        "ListEnvironments",
                        "GetResourceActivitiesQueryResults",
                    ][..],
                ),
                ("s3", "3.1137.0", "S3Client", &["GetObject"][..]),
            ] {
                let root = format!("node_modules/@aws-sdk/client-{service}");
                project.write(&format!("{root}/package.json"), &format!("{{\"name\":\"@aws-sdk/client-{service}\",\"version\":\"{version}\",\"types\":\"index.d.ts\"}}"))?;
                let mut types = format!(
                    "export declare class {client} {{constructor(config:unknown);send(command:unknown):Promise<unknown>;}}\n"
                );
                for name in commands {
                    writeln!(
                        types,
                        "export declare class {name}Command {{constructor(input:unknown);}}"
                    )?;
                }
                project.write(&format!("{root}/index.d.ts"), &types)?;
            }
            let (service, client) = if assurance {
                ("assurance", "AssuranceClient")
            } else {
                ("s3", "S3Client")
            };
            let other = if mixed {
                "import {S3Client,GetObjectCommand} from '@aws-sdk/client-s3';new S3Client({}).send(new GetObjectCommand({}));"
            } else {
                ""
            };
            project.write("main.js", &format!("import {{{client},{operation}Command}} from '@aws-sdk/client-{service}';new {client}({{}}).send(new {operation}Command({{}}));{other}\n"))?;
        }
        Ok(project)
    }

    fn write(&self, name: &str, contents: &str) -> Result<(), Box<dyn Error>> {
        let path = self.0.join(name);
        fs::create_dir_all(path.parent().ok_or("fixture has no parent")?)?;
        fs::write(path, contents)?;
        Ok(())
    }

    fn policy(
        &self,
        language: &str,
        format: &str,
        include: bool,
    ) -> Result<Output, Box<dyn Error>> {
        let mut command = Command::new(env!("CARGO_BIN_EXE_cloudcover"));
        command.args(["policy", "--language", language, "--format", format]);
        if include {
            command.arg("--include-conditional");
        }
        command.env(
            "NODE_PATH",
            PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../langs/cloudcover-javascript/analyzer/fixtures/dynamodb/node_modules"),
        );
        Ok(command.arg(&self.0).output()?)
    }
}

impl Drop for Project {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn sdk_available(language: &str) -> Result<bool, Box<dyn Error>> {
    let (name, kind, package, version) = if language == "go" {
        (
            "aws-sdk-go-v2",
            Language::Go,
            "github.com/aws/aws-sdk-go-v2/service/assurance",
            "v1.0.0",
        )
    } else {
        (
            "aws-sdk-js-v3",
            Language::JavaScript,
            "@aws-sdk/client-assurance",
            "3.1183.0",
        )
    };
    let sdk =
        ResolvedSdk::new(Sdk::new(name, kind)).with_modules([SdkModule::new(package, version)]);
    match AwsProvider::new().sdk_method_mappings(&sdk) {
        Ok(_) => Ok(true),
        Err(
            AwsError::UnsupportedSdkModule { path } | AwsError::UnsupportedJsSdkPackage { path },
        ) if path == package => Ok(false),
        Err(error) => Err(error.into()),
    }
}

#[test]
fn held_and_unknown_assurance_calls_never_emit_partial_cli_policies() -> Result<(), Box<dyn Error>>
{
    for language in ["go", "javascript", "typescript"] {
        let available = sdk_available(language)?;
        for operation in [
            "AcceptInvitation",
            "CreateEnvironment",
            "UpdateEnvironment",
            "GetResourceActivitiesQueryResults",
        ] {
            for mixed in [false, true] {
                let project = Project::new(language, true, operation, mixed)?;
                for format in ["json", "terraform"] {
                    for include in [false, true] {
                        let output = project.policy(language, format, include)?;
                        let stderr = String::from_utf8(output.stderr)?;
                        assert_eq!(output.status.code(), Some(1), "{stderr}");
                        assert_eq!(
                            output.stdout,
                            Vec::<u8>::new(),
                            "partial {language}/{format} policy escaped"
                        );
                        if available && operation != "GetResourceActivitiesQueryResults" {
                            assert!(
                                stderr.contains("entire request")
                                    && stderr.contains("assurance.amazonaws.com"),
                                "{stderr}"
                            );
                        } else if available {
                            assert!(
                                stderr.contains("incomplete AWS catalog mapping"),
                                "{stderr}"
                            );
                        } else {
                            assert!(
                                stderr.contains("unsupported") && stderr.contains("assurance"),
                                "{stderr}"
                            );
                        }
                    }
                }
            }
        }
    }
    Ok(())
}

#[test]
fn unrelated_cli_calls_preserve_support_and_assurance_reference_views() -> Result<(), Box<dyn Error>>
{
    for language in ["go", "javascript", "typescript"] {
        let available = sdk_available(language)?;
        for (assurance, operation) in [
            (true, "GetEnvironment"),
            (true, "ListEnvironments"),
            (false, "GetObject"),
        ] {
            let project = Project::new(language, assurance, operation, false)?;
            for format in ["json", "terraform"] {
                for include in [false, true] {
                    let output = project.policy(language, format, include)?;
                    let stderr = String::from_utf8(output.stderr)?;
                    if assurance && !available {
                        // Exercise the current unsupported-SDK contract, rather
                        // than skipping these calls before the bot data lands.
                        assert_eq!(output.status.code(), Some(1), "{stderr}");
                        assert_eq!(output.stdout, Vec::<u8>::new());
                    } else {
                        assert!(output.status.success(), "{language}/{format}: {stderr}");
                        let service = if assurance { "assurance" } else { "s3" };
                        assert!(
                            String::from_utf8(output.stdout)?
                                .contains(&format!("{service}:{operation}"))
                        );
                    }
                }
            }
        }
    }
    Ok(())
}
