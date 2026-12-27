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
        let extra = if mixed {
            format!("\nrequire {control} v1.45.1\n")
        } else {
            String::new()
        };
        project.write("go.mod", &format!("module example.com/offline-http2\n\ngo 1.24.0\n\nrequire {module} v{version}\n{extra}"))?;
        let mut modules = format!("# {module} v{version}\n## explicit; go 1.24.0\n{module}\n");
        if mixed {
            write!(
                modules,
                "# {control} v1.45.1\n## explicit; go 1.24.0\n{control}\n"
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
            project.write(&format!("vendor/{control}/client.go"), "package runtime\nimport \"context\"\ntype Client struct{}\nfunc (c *Client) ListBuckets(ctx context.Context, input any) (any,error) {return nil,nil}\n")?;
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
            ";normal.ListBuckets(ctx,nil)"
        } else {
            ""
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

#[test]
fn historical_streaming_calls_are_complete_or_reject_without_stdout() -> Result<(), Box<dyn Error>>
{
    for (service, version, operation, expected_action) in [
        ("assurance", "1.0.0", "Chat", Some("assurance:Chat")),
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
    ] {
        let module = format!("github.com/aws/aws-sdk-go-v2/service/{service}");
        for mixed in [false, true] {
            let project = Project::new(&module, operation, version, true, mixed, true)?;
            for format in ["json", "terraform"] {
                for conditional in [false, true] {
                    let output = project.policy(format, conditional)?;
                    let error = String::from_utf8(output.stderr)?;
                    if let Some(action) = expected_action {
                        assert!(output.status.success(), "{service} {error}");
                        let policy = String::from_utf8(output.stdout)?;
                        assert!(policy.contains(action), "{service} {policy}");
                        assert_eq!(policy.contains("s3:ListAllMyBuckets"), mixed);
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
