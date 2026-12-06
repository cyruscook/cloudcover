#[path = "../build.rs"]
mod build_metadata;
use std::{
    error::Error,
    fs,
    path::PathBuf,
    process::Command,
    sync::atomic::{AtomicU64, Ordering},
};

struct Temp(PathBuf);
impl Temp {
    fn new() -> Result<Self, Box<dyn Error>> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let p = Self(std::env::temp_dir().join(format!(
            "cloudcover-version-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        )));
        fs::create_dir(&p.0)?;
        Ok(p)
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn global_version_needs_no_project_toolchain_or_interpreter() -> Result<(), Box<dyn Error>> {
    let root = Temp::new()?;
    let output = Command::new(env!("CARGO_BIN_EXE_cloudcover"))
        .arg("--version")
        .current_dir(&root.0)
        .env("PATH", "")
        .env("CLOUDCOVER_PYTHON", "missing-interpreter")
        .env("AWS_EC2_METADATA_DISABLED", "true")
        .output()?;
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(output.stderr, Vec::<u8>::new());
    let text = String::from_utf8(output.stdout)?;
    assert!(text.starts_with(&format!(
        "cloudcover {}\nCLI source revision: ",
        env!("CARGO_PKG_VERSION")
    )));
    let expected = cloudcover_terraform_provider_aws::provider_versions()
        .iter()
        .rev()
        .find(|version| {
            matches!(
                cloudcover_terraform_provider_aws::sdk_method_mappings(version),
                cloudcover_terraform_provider_aws::TerraformProviderAwsMappingsLookup::Supported(_)
            )
        })
        .ok_or("no supported data")?;
    assert!(
        text.ends_with(&format!(
            "Newest supported bundled Terraform AWS provider data: {expected}\n"
        )),
        "{text}"
    );
    assert_eq!(fs::read_dir(&root.0)?.count(), 0);
    let help = Command::new(env!("CARGO_BIN_EXE_cloudcover"))
        .arg("--help")
        .output()?;
    assert!(help.status.success());
    assert!(String::from_utf8(help.stdout)?.contains("cloudcover --version"));
    for args in [["--version", "extra"], ["policy", "--version"]] {
        let result = Command::new(env!("CARGO_BIN_EXE_cloudcover"))
            .args(args)
            .output()?;
        assert_eq!(result.status.code(), Some(2));
        assert_eq!(result.stdout, Vec::<u8>::new());
    }
    Ok(())
}

#[test]
fn package_metadata_is_labelled_and_invalid_or_modified_inputs_are_not_claimed()
-> Result<(), Box<dyn Error>> {
    let temp = Temp::new()?;
    let file = temp.0.join(".cargo_vcs_info.json");
    let sha = "a".repeat(40);
    for (value, expected) in [
        (
            serde_json::json!({"git":{"sha1":sha},"path_in_vcs":"crates/cloudcover-cli"}),
            format!("{sha} (Cargo package metadata)"),
        ),
        (
            serde_json::json!({"git":{"sha1":sha,"dirty":false},"path_in_vcs":"crates/cloudcover-cli"}),
            format!("{sha} (Cargo package metadata)"),
        ),
        (
            serde_json::json!({"git":{"sha1":sha,"dirty":true},"path_in_vcs":"crates/cloudcover-cli"}),
            "unknown (modified package)".to_owned(),
        ),
        (
            serde_json::json!({"git":{"sha1":"invalid"},"path_in_vcs":"crates/cloudcover-cli"}),
            "unknown (unverified package metadata)".to_owned(),
        ),
        (
            serde_json::json!({"git":{"sha1":sha},"path_in_vcs":"other-package"}),
            "unknown (unverified package metadata)".to_owned(),
        ),
    ] {
        fs::write(&file, serde_json::to_vec(&value)?)?;
        assert_eq!(build_metadata::source_revision(&temp.0), expected);
    }
    fs::write(&file, "{invalid")?;
    assert!(build_metadata::source_revision(&temp.0).starts_with("unknown"));
    fs::remove_file(&file)?;
    assert_eq!(build_metadata::source_revision(&temp.0), "unknown");
    Ok(())
}

#[test]
fn only_a_clean_tracked_checkout_supplies_a_git_revision() -> Result<(), Box<dyn Error>> {
    let root = Temp::new()?;
    let package = root.0.join("crates/cloudcover-cli");
    fs::create_dir_all(&package)?;
    let manifest = package.join("Cargo.toml");
    fs::write(&manifest, "# controlled metadata fixture\n")?;
    let run = |args: &[&str]| -> Result<Vec<u8>, Box<dyn Error>> {
        let out = Command::new("git")
            .args(args)
            .current_dir(&root.0)
            .output()?;
        if !out.status.success() {
            return Err(String::from_utf8_lossy(&out.stderr).into_owned().into());
        }
        Ok(out.stdout)
    };
    run(&["init", "-q"])?;
    run(&["add", "."])?;
    run(&[
        "-c",
        "user.name=Fixture",
        "-c",
        "user.email=fixture@example.invalid",
        "commit",
        "-qm",
        "fixture",
    ])?;
    let sha = String::from_utf8(run(&["rev-parse", "HEAD"])?)?;
    assert_eq!(
        build_metadata::source_revision(&package),
        format!("{} (Git checkout)", sha.trim())
    );
    fs::write(&manifest, "# modified\n")?;
    assert_eq!(
        build_metadata::source_revision(&package),
        "unknown (modified checkout)"
    );
    run(&["checkout", "--", "crates/cloudcover-cli/Cargo.toml"])?;
    fs::write(root.0.join("untracked"), "unknown input")?;
    assert_eq!(
        build_metadata::source_revision(&package),
        "unknown (modified checkout)"
    );
    // A registry/vendor crate under a containing project must not borrow its SHA.
    let vendor = root.0.join("vendor/cloudcover-cli");
    fs::create_dir_all(&vendor)?;
    assert_eq!(build_metadata::source_revision(&vendor), "unknown");
    Ok(())
}
