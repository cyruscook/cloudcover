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
            "cloudcover startups-review-{}-{}",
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
        project.write("go.mod", &format!("module example.com/offline-startups\n\ngo 1.24.0\n\nrequire {module} v{version}\n{extra}"))?;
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
        project.write(&format!("vendor/{module}/client.go"), &format!("package startupsfixture\nimport \"context\"\nvar _ context.Context\ntype Client struct{{}}\nfunc (c *Client) Options() any {{return nil}}\n{api}"))?;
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
fn startup_spend_never_emits_an_incomplete_cli_policy() -> Result<(), Box<dyn Error>> {
    // On shipped data this module is unsupported. The exact pending Go proposal
    // adds it; the same test must then reach the operation-specific policy hold.
    let bundled = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../sdks/cloudcover-aws-sdk-go-v2/data/startups.json")
        .exists();
    for version in ["1.0.0", "1.1.0", "1.2.0", "1.2.1", "1.2.2", "1.2.3"] {
        for mixed in [false, true] {
            let project = Project::new(
                "github.com/aws/aws-sdk-go-v2/service/startups",
                "GetSpendSummary",
                version,
                true,
                mixed,
                true,
            )?;
            for format in ["json", "terraform"] {
                for conditional in [false, true] {
                    let out = project.policy(format, conditional)?;
                    assert_eq!(out.status.code(), Some(1));
                    assert!(out.stdout.is_empty(), "partial policy escaped");
                    let error = String::from_utf8(out.stderr)?;
                    if bundled {
                        for expected in [
                            "GetSpendSummary",
                            "ce:GetCostAndUsage",
                            "ce:GetCostForecast",
                            "billing:GetCredits",
                            "aws-portal:ViewBilling",
                            "both conditional modes",
                        ] {
                            assert!(error.contains(expected), "{error}");
                        }
                    } else {
                        assert!(
                            error.contains("unsupported") && error.contains("startups"),
                            "{error}"
                        );
                    }
                }
            }
        }
        if bundled {
            let getter = Project::new(
                "github.com/aws/aws-sdk-go-v2/service/startups",
                "GetSpendSummary",
                version,
                false,
                false,
                true,
            )?;
            for format in ["json", "terraform"] {
                assert!(getter.policy(format, false)?.status.success());
            }
        }
    }
    let control = Project::new(
        "github.com/aws/aws-sdk-go-v2/service/s3",
        "ListBuckets",
        "1.45.1",
        true,
        false,
        true,
    )?;
    for format in ["json", "terraform"] {
        for conditional in [false, true] {
            assert!(control.policy(format, conditional)?.status.success());
        }
    }
    Ok(())
}
