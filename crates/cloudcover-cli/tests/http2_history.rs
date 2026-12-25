use cloudcover_aws::AwsProvider;
use cloudcover_core::{CloudProvider, Language, ResolvedSdk, Sdk, SdkModule};
use serde_json::Value;
use std::{
    error::Error,
    fmt::Write as _,
    fs,
    path::PathBuf,
    process::Command,
    sync::atomic::{AtomicU64, Ordering},
};

const MODULE: &str = "github.com/aws/aws-sdk-go-v2/service/sagemakerruntimehttp2";
const OPERATION: &str = "InvokeEndpointWithBidirectionalStream";

struct Project(PathBuf);
impl Project {
    fn new(
        version: &str,
        operation: bool,
        mixed: bool,
        public_operation: bool,
    ) -> Result<Self, Box<dyn Error>> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let project = Self(std::env::temp_dir().join(format!(
            "cloudcover http2-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        )));
        fs::create_dir(&project.0)?;
        // Controlled vendored type declarations exercise the real Go analyzer
        // offline. SDK implementation is never run. Immutable source evidence
        // and separate real-module probes establish the version/API identities.
        let control = "github.com/aws/aws-sdk-go-v2/service/sagemakerruntime";
        let extra = if mixed {
            format!("\nrequire {control} v1.50.7\n")
        } else {
            String::new()
        };
        project.write("go.mod", &format!("module example.com/offline-http2\n\ngo 1.24.0\n\nrequire {MODULE} v{version}\n{extra}"))?;
        let mut modules = format!("# {MODULE} v{version}\n## explicit; go 1.24.0\n{MODULE}\n");
        if mixed {
            write!(
                modules,
                "# {control} v1.50.7\n## explicit; go 1.24.0\n{control}\n"
            )?;
        }
        project.write("vendor/modules.txt", &modules)?;
        let api = if public_operation {
            format!(
                "func (c *Client) {OPERATION}(ctx context.Context, input any) (any,error) {{ return nil,nil }}\n"
            )
        } else {
            String::new()
        };
        project.write(&format!("vendor/{MODULE}/client.go"), &format!("package http2\nimport \"context\"\nvar _ context.Context\ntype Client struct{{}}\nfunc (c *Client) Options() any {{return nil}}\n{api}"))?;
        if mixed {
            project.write(&format!("vendor/{control}/client.go"), "package runtime\nimport \"context\"\ntype Client struct{}\nfunc (c *Client) InvokeEndpoint(ctx context.Context, input any) (any,error) {return nil,nil}\n")?;
        }
        let import = if mixed {
            format!(";r \"{control}\"")
        } else {
            String::new()
        };
        let param = if mixed { ",normal *r.Client" } else { "" };
        let call = if operation {
            format!("c.{OPERATION}(ctx,nil)")
        } else {
            "c.Options()".into()
        };
        let extra_call = if mixed {
            ";normal.InvokeEndpoint(ctx,nil)"
        } else {
            ""
        };
        project.write("main.go", &format!("package fixture\nimport(\"context\";h \"{MODULE}\"{import})\nfunc Run(ctx context.Context,c *h.Client{param}){{{call}{extra_call}}}\n"))?;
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
fn historical_and_proposal_http2_calls_cannot_emit_empty_or_partial_policies()
-> Result<(), Box<dyn Error>> {
    for version in ["1.0.12", "1.9.7", "1.9.8"] {
        for mixed in [false, true] {
            let project = Project::new(version, true, mixed, true)?;
            for format in ["json", "terraform"] {
                for conditional in [false, true] {
                    let output = project.policy(format, conditional)?;
                    assert_eq!(
                        output.status.code(),
                        Some(1),
                        "{version}: {}",
                        String::from_utf8_lossy(&output.stderr)
                    );
                    assert!(
                        output.stdout.is_empty(),
                        "{version} emitted a partial policy"
                    );
                    let error = String::from_utf8(output.stderr)?;
                    if version == "1.9.8" && error.contains("unsupported version") {
                        // The captured proposal need not be in the shipped pin.
                        assert!(error.contains(MODULE));
                    } else {
                        assert!(error.contains("incomplete AWS catalog mapping"), "{error}");
                        assert!(error.contains(OPERATION), "{error}");
                    }
                }
            }
        }
    }
    Ok(())
}

#[test]
fn known_getters_and_pre_operation_versions_are_not_fabricated_api_calls()
-> Result<(), Box<dyn Error>> {
    for (version, has_operation) in [
        ("1.0.0", false),
        ("1.0.11", false),
        ("1.0.12", true),
        ("1.9.7", true),
    ] {
        for mixed in [false, true] {
            let project = Project::new(version, false, mixed, has_operation)?;
            for format in ["json", "terraform"] {
                for conditional in [false, true] {
                    let output = project.policy(format, conditional)?;
                    assert!(
                        output.status.success(),
                        "{}",
                        String::from_utf8_lossy(&output.stderr)
                    );
                    let text = String::from_utf8(output.stdout)?;
                    assert!(!text.contains(OPERATION));
                    if format == "json" {
                        let policy: Value = serde_json::from_str(&text)?;
                        let statements = policy["Statement"].as_array().ok_or("statements")?;
                        assert_eq!(statements.len(), usize::from(mixed));
                        if mixed {
                            assert_eq!(
                                statements[0]["Action"],
                                serde_json::json!(["sagemaker:InvokeEndpoint"])
                            );
                        }
                    } else {
                        assert_eq!(text.contains("sagemaker:InvokeEndpoint"), mixed);
                    }
                }
            }
        }
    }
    let impossible = Project::new("1.0.11", true, false, false)?;
    for format in ["json", "terraform"] {
        for conditional in [false, true] {
            let output = impossible.policy(format, conditional)?;
            assert_eq!(output.status.code(), Some(1));
            assert_eq!(output.stdout, [] as [u8; 0]);
            assert!(String::from_utf8(output.stderr)?.contains("undefined"));
        }
    }
    Ok(())
}

#[test]
fn shared_provider_preserves_unresolved_authorization_for_every_corrected_version()
-> Result<(), Box<dyn Error>> {
    let evidence: Value = serde_json::from_str(include_str!(
        "../../sdks/cloudcover-aws-sdk-go-v2/tests/fixtures/http2-source-evidence.json"
    ))?;
    let provider = AwsProvider::new();
    for release in evidence["historical"].as_array().ok_or("history")? {
        if release["public_service_operation"] != true {
            continue;
        }
        let version = release["version"].as_str().ok_or("version")?;
        let sdk = ResolvedSdk::new(Sdk::new("aws-sdk-go-v2", Language::Go))
            .with_modules([SdkModule::new(MODULE, format!("v{version}"))]);
        let mappings = provider.sdk_method_mappings(&sdk)?;
        assert_eq!(mappings.len(), 1, "{version}");
        let mapping = &mappings[0];
        assert!(!mapping.is_complete(), "{version} invented authorization");
        assert_eq!(mapping.api_methods(), []);
        assert_eq!(mapping.unresolved_api_methods().len(), 1);
        assert_eq!(mapping.unresolved_api_methods()[0].service(), "sagemaker");
        assert_eq!(mapping.unresolved_api_methods()[0].name(), OPERATION);
    }
    Ok(())
}
