use std::{
    error::Error,
    fs,
    path::PathBuf,
    process::{Command, Output},
    sync::atomic::{AtomicU64, Ordering},
};

struct Project(PathBuf);

impl Project {
    fn new() -> Result<Self, Box<dyn Error>> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        loop {
            let path = std::env::temp_dir().join(format!(
                "cloudcover appconfig identity-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            match fs::create_dir(&path) {
                Ok(()) => return Ok(Self(path)),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(error) => return Err(error.into()),
            }
        }
    }

    fn write(&self, name: &str, contents: &str) -> Result<(), Box<dyn Error>> {
        let path = self.0.join(name);
        fs::create_dir_all(path.parent().ok_or("fixture has no parent")?)?;
        fs::write(path, contents)?;
        Ok(())
    }

    fn go(
        extension: bool,
        data: bool,
        operation: &str,
        mixed: bool,
    ) -> Result<Self, Box<dyn Error>> {
        let project = Self::new()?;
        let module = include_str!("fixtures/appconfig-identity/go.mod");
        let module = if extension {
            module.to_owned()
        } else {
            module
                .lines()
                .filter(|line| !line.contains("/appconfigcloudextension "))
                .collect::<Vec<_>>()
                .join("\n")
        };
        project.write("go.mod", &module)?;
        project.write("go.sum", include_str!("fixtures/appconfig-identity/go.sum"))?;
        let client = if extension {
            "appconfigcloudextension"
        } else if data {
            "appconfigdata"
        } else {
            "appconfig"
        };
        let import = if mixed {
            "b \"github.com/aws/aws-sdk-go-v2/service/appconfig\""
        } else {
            ""
        };
        let parameter = if mixed { ", old *b.Client" } else { "" };
        let legacy_call = if mixed {
            "old.GetConfiguration(ctx,nil)"
        } else {
            ""
        };
        project.write(
            "main.go",
            &format!(
                "package fixture\nimport (\"context\";a \"github.com/aws/aws-sdk-go-v2/service/{client}\";{import})\nfunc Run(ctx context.Context,c *a.Client{parameter}){{c.{operation}(ctx,nil);{legacy_call}}}\n"
            ),
        )?;
        Ok(project)
    }

    // Controlled type declarations represent imports only. No JavaScript SDK
    // implementation is executed; real package checks are separate local probes.
    fn javascript(
        extension: bool,
        data: bool,
        operation: &str,
        mixed: bool,
    ) -> Result<Self, Box<dyn Error>> {
        let project = Self::new()?;
        project.write("package.json", "{\"type\":\"module\"}")?;
        for (package, version, client, command) in [
            (
                "appconfigcloudextension",
                "3.1183.0",
                "AppConfigCloudExtensionClient",
                "GetConfigurationCommand",
            ),
            (
                "appconfig",
                "3.1172.0",
                "AppConfigClient",
                "GetConfigurationCommand",
            ),
            (
                "appconfigdata",
                "3.1172.0",
                "AppConfigDataClient",
                "GetLatestConfigurationCommand",
            ),
        ] {
            let root = format!("node_modules/@aws-sdk/client-{package}");
            project.write(&format!("{root}/package.json"), &format!("{{\"name\":\"@aws-sdk/client-{package}\",\"version\":\"{version}\",\"types\":\"index.d.ts\"}}"))?;
            project.write(&format!("{root}/index.d.ts"), &format!("export declare class {client} {{constructor(config: unknown);send(command: unknown): Promise<unknown>;}}\nexport declare class {command} {{constructor(input: unknown);}}\nexport declare class GetFlagCommand {{constructor(input: unknown);}}\n"))?;
        }
        let (package, client) = if extension {
            ("appconfigcloudextension", "AppConfigCloudExtensionClient")
        } else if data {
            ("appconfigdata", "AppConfigDataClient")
        } else {
            ("appconfig", "AppConfigClient")
        };
        let legacy = if mixed {
            "import {AppConfigClient as Old,GetConfigurationCommand as OldGet} from '@aws-sdk/client-appconfig';\nnew Old({}).send(new OldGet({}));\n"
        } else {
            ""
        };
        project.write("main.js", &format!("import {{{client},{operation}Command}} from '@aws-sdk/client-{package}';\nnew {client}({{}}).send(new {operation}Command({{}}));\n{legacy}"))?;
        Ok(project)
    }

    fn policy(
        &self,
        language: &str,
        format: &str,
        conditional: bool,
    ) -> Result<Output, Box<dyn Error>> {
        let mut command = Command::new(env!("CARGO_BIN_EXE_cloudcover"));
        command.args(["policy", "--language", language, "--format", format]);
        if conditional {
            command.arg("--include-conditional");
        }
        // CI already installs this locked compiler fixture. Avoid a new package
        // installation or symlink requirement in these controlled JS projects.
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

#[test]
fn cloud_extension_requests_never_emit_a_legacy_or_partial_policy() -> Result<(), Box<dyn Error>> {
    for operation in ["GetConfiguration", "GetFlag"] {
        for mixed in [false, true] {
            let go = Project::go(true, false, operation, mixed)?;
            let javascript = Project::javascript(true, false, operation, mixed)?;
            for (project, language) in [
                (&go, "go"),
                (&javascript, "javascript"),
                (&javascript, "typescript"),
            ] {
                for format in ["json", "terraform"] {
                    for conditional in [false, true] {
                        let output = project.policy(language, format, conditional)?;
                        let stderr = String::from_utf8(output.stderr)?;
                        assert_eq!(output.status.code(), Some(1), "{stderr}");
                        assert_eq!(
                            output.stdout,
                            Vec::<u8>::new(),
                            "partial {language}/{format} policy escaped"
                        );
                        assert!(stderr.contains("appconfigcloudextension"), "{stderr}");
                    }
                }
            }
        }
    }
    Ok(())
}

#[test]
fn legacy_appconfig_and_data_clients_still_generate_policies() -> Result<(), Box<dyn Error>> {
    for (data, operation) in [
        (false, "GetConfiguration"),
        (true, "GetLatestConfiguration"),
    ] {
        let go = Project::go(false, data, operation, false)?;
        let javascript = Project::javascript(false, data, operation, false)?;
        for (project, language) in [
            (&go, "go"),
            (&javascript, "javascript"),
            (&javascript, "typescript"),
        ] {
            for format in ["json", "terraform"] {
                for conditional in [false, true] {
                    let output = project.policy(language, format, conditional)?;
                    let stderr = String::from_utf8(output.stderr)?;
                    assert!(output.status.success(), "{language}/{format}: {stderr}");
                    assert!(
                        String::from_utf8(output.stdout)?
                            .contains(&format!("appconfig:{operation}"))
                    );
                }
            }
        }
    }
    Ok(())
}
