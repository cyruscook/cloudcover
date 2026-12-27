use std::{
    error::Error,
    fmt::Write as _,
    fs,
    path::PathBuf,
    process::Command,
    sync::atomic::{AtomicU64, Ordering},
};

struct Project(PathBuf);
impl Project {
    fn new(
        module: &str,
        operation_name: &str,
        version: &str,
        operation: bool,
        mixed: bool,
        public_operation: bool,
    ) -> Result<Self, Box<dyn Error>> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let project = Self(std::env::temp_dir().join(format!(
            "cloudcover streaming-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        )));
        fs::create_dir(&project.0)?;
        // Controlled vendored type declarations exercise the real Go analyzer
        // offline. SDK implementation is never run. Immutable source evidence
        // and separate real-module probes establish the version/API identities.
        let (control, control_version, control_method) = if module.ends_with("/bedrockruntime") {
            (
                "github.com/aws/aws-sdk-go-v2/service/s3",
                "1.45.1",
                "GetObject",
            )
        } else {
            (
                "github.com/aws/aws-sdk-go-v2/service/sagemakerruntime",
                "1.50.7",
                "InvokeEndpoint",
            )
        };
        let extra = if mixed {
            format!("\nrequire {control} v{control_version}\n")
        } else {
            String::new()
        };
        project.write("go.mod", &format!("module example.com/offline-http2\n\ngo 1.24.0\n\nrequire {module} v{version}\n{extra}"))?;
        let mut modules = format!("# {module} v{version}\n## explicit; go 1.24.0\n{module}\n");
        if mixed {
            write!(
                modules,
                "# {control} v{control_version}\n## explicit; go 1.24.0\n{control}\n"
            )?;
        }
        project.write("vendor/modules.txt", &modules)?;
        let api = if public_operation {
            format!(
                "func (c *Client) {operation_name}(ctx context.Context, input any) (any,error) {{ return nil,nil }}\n"
            )
        } else {
            String::new()
        };
        project.write(&format!("vendor/{module}/client.go"), &format!("package http2\nimport \"context\"\nvar _ context.Context\ntype Client struct{{}}\nfunc (c *Client) Options() any {{return nil}}\n{api}"))?;
        if mixed {
            project.write(&format!("vendor/{control}/client.go"), &format!("package runtime\nimport \"context\"\ntype Client struct{{}}\nfunc (c *Client) {control_method}(ctx context.Context, input any) (any,error) {{return nil,nil}}\n"))?;
        }
        let import = if mixed {
            format!(";r \"{control}\"")
        } else {
            String::new()
        };
        let param = if mixed { ",normal *r.Client" } else { "" };
        let call = if operation {
            format!("c.{operation_name}(ctx,nil)")
        } else {
            "c.Options()".into()
        };
        let extra_call = if mixed {
            format!(";normal.{control_method}(ctx,nil)")
        } else {
            String::new()
        };
        project.write("main.go", &format!("package fixture\nimport(\"context\";h \"{module}\"{import})\nfunc Run(ctx context.Context,c *h.Client{param}){{{call}{extra_call}}}\n"))?;
        Ok(project)
    }
    fn write(&self, name: &str, text: &str) -> Result<(), Box<dyn Error>> {
        let path = self.0.join(name);
        fs::create_dir_all(path.parent().ok_or("fixture parent")?)?;
        fs::write(path, text)?;
        Ok(())
    }
    fn policy(
        &self,
        format: &str,
        conditional: bool,
    ) -> Result<std::process::Output, Box<dyn Error>> {
        let mut command = Command::new(env!("CARGO_BIN_EXE_cloudcover"));
        command.args(["policy", "--language", "go", "--format", format]);
        if conditional {
            command.arg("--include-conditional");
        }
        Ok(command
            .arg(&self.0)
            .env("GOPROXY", "off")
            .env("GOFLAGS", "-mod=vendor")
            .env("AWS_EC2_METADATA_DISABLED", "true")
            .output()?)
    }
}
impl Drop for Project {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

const STREAMING_CASES: &[(&str, &str, &str, Option<&str>)] = &[
    ("assurance", "1.0.0", "Chat", Some("assurance:Chat")),
    (
        "bedrockruntime",
        "1.64.3",
        "Converse",
        Some("bedrock:InvokeModel"),
    ),
    (
        "bedrockruntime",
        "1.64.3",
        "ConverseStream",
        Some("bedrock:InvokeModelWithResponseStream"),
    ),
    (
        "bedrockruntime",
        "1.64.3",
        "InvokeModel",
        Some("bedrock:InvokeModel"),
    ),
    (
        "bedrockruntime",
        "1.64.3",
        "InvokeModelWithResponseStream",
        Some("bedrock:InvokeModelWithResponseStream"),
    ),
    (
        "bedrockruntime",
        "1.64.3",
        "StartAsyncInvoke",
        Some("bedrock:InvokeModel"),
    ),
    ("bedrockagentcore", "1.62.1", "InvokeHarness", None),
    (
        "bedrockagentcore",
        "1.62.1",
        "InvokeAgentRuntimeCommand",
        None,
    ),
    (
        "bedrockagentruntime",
        "1.67.5",
        "AgenticRetrieveStream",
        None,
    ),
    (
        "bedrockruntime",
        "1.64.3",
        "InvokeModelWithBidirectionalStream",
        Some("bedrock:InvokeModel"),
    ),
    (
        "connecthealth",
        "1.16.3",
        "StartMedicalScribeListeningSession",
        Some("health-agent:StartMedicalScribeListeningSession"),
    ),
    ("context", "1.0.0", "AgenticRetrieveStream", None),
    ("devopsagent", "1.26.0", "SendMessage", None),
    ("polly", "1.69.3", "StartSpeechSynthesisStream", None),
    (
        "sagemakergatewayruntime",
        "1.0.3",
        "InvokeGlobalInferenceGatewayWithResponseStream",
        None,
    ),
];

#[test]
fn historical_streaming_calls_are_complete_or_reject_without_stdout() -> Result<(), Box<dyn Error>>
{
    check_streaming_cases(
        STREAMING_CASES
            .iter()
            .copied()
            .filter(|case| case.0 != "bedrockruntime"),
    )
}

#[test]
fn inference_scope_preserves_history_or_rejects_all_cli_output() -> Result<(), Box<dyn Error>> {
    check_streaming_cases(
        STREAMING_CASES
            .iter()
            .copied()
            .filter(|case| case.0 == "bedrockruntime"),
    )
}

fn check_streaming_cases<'a>(
    cases: impl Iterator<Item = (&'a str, &'a str, &'a str, Option<&'a str>)>,
) -> Result<(), Box<dyn Error>> {
    for (service, version, operation, expected_action) in cases {
        let module = format!("github.com/aws/aws-sdk-go-v2/service/{service}");
        for mixed in [false, true] {
            let project = Project::new(&module, operation, version, true, mixed, true)?;
            for format in ["json", "terraform"] {
                for conditional in [false, true] {
                    let output = project.policy(format, conditional)?;
                    let error = String::from_utf8(output.stderr)?;
                    let scope_blocked = service == "bedrockruntime"
                        && cloudcover_aws::AwsProvider::new()
                            .authorization_disposition(&cloudcover_core::ApiMethod::new(
                                "bedrock", operation,
                            ))
                            .is_some_and(cloudcover_aws::OperationDisposition::blocks_policy);
                    if scope_blocked {
                        assert_eq!(output.status.code(), Some(1));
                        assert_eq!(
                            output.stdout,
                            Vec::<u8>::new(),
                            "partial inference policy escaped"
                        );
                        assert!(error.contains("operation-specific scope review"), "{error}");
                        continue;
                    }
                    if let Some(action) = expected_action {
                        assert!(output.status.success(), "{service} {error}");
                        let policy = String::from_utf8(output.stdout)?;
                        assert!(policy.contains(action), "{service} {policy}");
                        assert_eq!(
                            policy.contains(if service == "bedrockruntime" {
                                "s3:GetObject"
                            } else {
                                "sagemaker:InvokeEndpoint"
                            }),
                            mixed
                        );
                    } else {
                        assert_eq!(output.status.code(), Some(1), "{service} {error}");
                        assert!(output.stdout.is_empty(), "{service} leaked partial policy");
                        assert!(error.contains(operation), "{service} {error}");
                    }
                }
            }
            let getter = Project::new(&module, operation, version, false, mixed, true)?;
            for format in ["json", "terraform"] {
                let output = getter.policy(format, false)?;
                assert!(
                    output.status.success(),
                    "{}",
                    String::from_utf8_lossy(&output.stderr)
                );
                let policy = String::from_utf8(output.stdout)?;
                assert!(!policy.contains(operation));
                assert_eq!(
                    policy.contains(if service == "bedrockruntime" {
                        "s3:GetObject"
                    } else {
                        "sagemaker:InvokeEndpoint"
                    }),
                    mixed
                );
            }
        }
    }
    Ok(())
}

#[test]
fn agentic_retrieval_rejects_direct_and_mixed_requests_at_history_boundaries()
-> Result<(), Box<dyn Error>> {
    let module = "github.com/aws/aws-sdk-go-v2/service/bedrockagentruntime";
    for version in ["1.53.0", "1.67.5"] {
        for mixed in [false, true] {
            let project =
                Project::new(module, "AgenticRetrieveStream", version, true, mixed, true)?;
            for format in ["json", "terraform"] {
                for conditional in [false, true] {
                    let output = project.policy(format, conditional)?;
                    assert_eq!(output.status.code(), Some(1));
                    assert!(output.stdout.is_empty(), "partial agentic policy escaped");
                    let error = String::from_utf8(output.stderr)?;
                    for text in [
                        "GetDocumentContent",
                        "InvokeModelWithResponseStream",
                        "both conditional modes",
                    ] {
                        assert!(error.contains(text), "{error}");
                    }
                }
            }
        }
    }
    Ok(())
}
