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
        let control = "github.com/aws/aws-sdk-go-v2/service/s3";
        let control_version = "1.45.1";
        let control_method = "ListBuckets";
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
        let expected_action = if service == "context" {
            context_streaming_action()?
        } else {
            expected_action
        };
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
                        assert_eq!(policy.contains("s3:ListAllMyBuckets"), mixed);
                        if service == "context" {
                            let arn = "arn:${Partition}:context:${Region}:${Account}:agent-context/${AgentContextId}";
                            let rendered_arn = if format == "terraform" {
                                arn.replace("${", "$${")
                            } else {
                                arn.to_owned()
                            };
                            assert!(policy.contains(&rendered_arn), "{policy}");
                            if format == "json" {
                                let parsed: serde_json::Value = serde_json::from_str(&policy)?;
                                let statements =
                                    parsed["Statement"].as_array().ok_or("statements")?;
                                let statement = statements
                                    .iter()
                                    .find(|s| s["Action"] == serde_json::json!([action]))
                                    .ok_or("Context statement")?;
                                assert_eq!(statement["Resource"], arn);
                                assert_eq!(statements.len(), if mixed { 2 } else { 1 });
                            }
                        }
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
                assert_eq!(policy.contains("s3:ListAllMyBuckets"), mixed);
            }
        }
    }
    Ok(())
}

// AWS Context is distinct from Bedrock Agent Runtime. The historical catalogue
// lacks this service; the reviewed new operation has one agent-context-scoped
// action. Do not turn any future metadata change into an automatic positive
// control. Primary permission and request evidence:
// https://docs.aws.amazon.com/context/latest/userguide/agentic-retrieval.html
// https://docs.aws.amazon.com/context/latest/APIReference/API_AgenticRetrieveStream.html
fn context_streaming_action() -> Result<Option<&'static str>, Box<dyn Error>> {
    use serde_json::{Value, json};
    let catalog: Value = serde_json::from_str(include_str!(
        "../../clouds/cloudcover-aws/data/sar/catalog.json"
    ))?;
    let services: Vec<_> = catalog["services"]
        .as_array()
        .ok_or("services")?
        .iter()
        .filter(|s| s["service"] == "context")
        .collect();
    if services.is_empty() {
        return Ok(None);
    }
    assert_eq!(services.len(), 1, "ambiguous Context service");
    let document = &services[0]["document"];
    for (key, name, expected) in [
        (
            "Operations",
            "AgenticRetrieveStream",
            json!({
                "Name": "AgenticRetrieveStream",
                "AuthorizedActions": [{"Name": "AgenticRetrieveStream", "Service": "context"}]
            }),
        ),
        (
            "Actions",
            "AgenticRetrieveStream",
            json!({
                "Name": "AgenticRetrieveStream",
                "Annotations": {"Properties": {"IsDataPlane": true, "IsList": false,
                    "IsPermissionManagement": false, "IsTaggingOnly": false, "IsWrite": false}},
                "Resources": [{"Name": "agent-context"}],
                "SupportedBy": {"IAM Access Analyzer Policy Generation": false,
                    "IAM Action Last Accessed": false}
            }),
        ),
        (
            "Resources",
            "agent-context",
            json!({
                "Name": "agent-context",
                "ARNFormats": ["arn:${Partition}:context:${Region}:${Account}:agent-context/${AgentContextId}"],
                "ConditionKeys": ["aws:ResourceTag/${TagKey}"]
            }),
        ),
    ] {
        let rows: Vec<_> = document[key]
            .as_array()
            .ok_or("Context evidence")?
            .iter()
            .filter(|r| r["Name"] == name)
            .collect();
        assert_eq!(rows.len(), 1, "missing or ambiguous Context {key}");
        let mut actual = rows[0].clone();
        if key == "Operations" {
            actual
                .as_object_mut()
                .ok_or("Context operation")?
                .remove("SDK");
        }
        assert_eq!(
            actual, expected,
            "Context authorization evidence requires review"
        );
    }
    Ok(Some("context:AgenticRetrieveStream"))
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

#[test]
fn endpoint_control_preserves_history_or_rejects_whole_request() -> Result<(), Box<dyn Error>> {
    let provider = cloudcover_aws::AwsProvider::new();
    let method = cloudcover_core::ApiMethod::new("sagemaker", "InvokeEndpoint");
    let diagnostic = provider.authorization_disposition(&method);
    let catalog: serde_json::Value = serde_json::from_str(include_str!(
        "../../clouds/cloudcover-aws/data/sar/catalog.json"
    ))?;
    let links = catalog["services"]
        .as_array()
        .ok_or("services")?
        .iter()
        .find(|s| s["service"] == "sagemaker")
        .ok_or("service")?["document"]["Operations"]
        .as_array()
        .ok_or("operations")?
        .iter()
        .find(|o| o["Name"] == "InvokeEndpoint")
        .ok_or("operation")?["AuthorizedActions"]
        .as_array()
        .ok_or("links")?;
    let held = links
        .iter()
        .any(|a| a["Service"] == "sagemaker" && a["Name"] == "CallWithBearerToken");
    assert_eq!(
        diagnostic.is_some(),
        held,
        "known refreshed carrier must retain its hold"
    );
    if let Some(d) = diagnostic {
        assert!(d.blocks_policy());
        assert_eq!(d.kind, "manual_review");
        assert!(d.message.contains("sagemaker:CallWithBearerToken"));
    }
    for mixed in [false, true] {
        let project = Project::new(
            "github.com/aws/aws-sdk-go-v2/service/sagemakerruntime",
            "InvokeEndpoint",
            "1.50.7",
            true,
            mixed,
            true,
        )?;
        for format in ["json", "terraform"] {
            for conditional in [false, true] {
                let out = project.policy(format, conditional)?;
                if diagnostic.is_some() {
                    assert_eq!(out.status.code(), Some(1));
                    assert_eq!(
                        out.stdout,
                        Vec::<u8>::new(),
                        "partial endpoint policy escaped"
                    );
                    let error = String::from_utf8(out.stderr)?;
                    assert!(error.contains("sagemaker:InvokeEndpoint"), "{error}");
                    assert!(error.contains("entire request"), "{error}");
                } else {
                    assert!(
                        out.status.success(),
                        "{}",
                        String::from_utf8_lossy(&out.stderr)
                    );
                    assert!(String::from_utf8(out.stdout)?.contains("sagemaker:InvokeEndpoint"));
                }
            }
        }
    }
    Ok(())
}
