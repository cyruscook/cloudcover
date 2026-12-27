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
            "cloudcover payment-review-{}-{}",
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
        project.write("go.mod", &format!("module example.com/offline-payments\n\ngo 1.24.0\n\nrequire {module} v{version}\n{extra}"))?;
        let mut modules = format!("# {module} v{version}\n## explicit; go 1.24.0\n{module}\n");
        if mixed {
            write!(
                modules,
                "# {control} v1.50.7\n## explicit; go 1.24.0\n{control}\n"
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
        project.write(&format!("vendor/{module}/client.go"), &format!("package paymentsfixture\nimport \"context\"\nvar _ context.Context\ntype Client struct{{}}\nfunc (c *Client) Options() any {{return nil}}\n{api}"))?;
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
            format!("c.{operation_name}(ctx,nil)")
        } else {
            "c.Options()".into()
        };
        let extra_call = if mixed {
            ";normal.InvokeEndpoint(ctx,nil)"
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
fn payment_reads_never_emit_empty_or_partial_cli_policies() -> Result<(), Box<dyn Error>> {
    for operation in ["GetPaymentInstrument", "ListPaymentInstruments"] {
        for mixed in [false, true] {
            let project = Project::new(
                "github.com/aws/aws-sdk-go-v2/service/payments",
                operation,
                "1.0.0",
                true,
                mixed,
                true,
            )?;
            for format in ["json", "terraform"] {
                for conditional in [false, true] {
                    let out = project.policy(format, conditional)?;
                    assert_eq!(out.status.code(), Some(1));
                    assert_eq!(
                        out.stdout,
                        Vec::<u8>::new(),
                        "partial Payments policy escaped"
                    );
                    let error = String::from_utf8(out.stderr)?;
                    assert!(error.contains("aws-portal:ViewPaymentMethods"), "{error}");
                    assert!(error.contains("both conditional modes"), "{error}");
                }
            }
        }
    }
    Ok(())
}
