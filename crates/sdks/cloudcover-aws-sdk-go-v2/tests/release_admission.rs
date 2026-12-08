#![cfg(feature = "generator")]
use std::{error::Error, fs, process::Command};
#[test]
fn mixed_generator_selection_cannot_partially_publish() -> Result<(), Box<dyn Error>> {
    let root = tempfile::tempdir()?;
    let output = root.path().join("output");
    fs::create_dir(&output)?;
    let sentinel = output.join("s3.json");
    for tag in [
        "service/marketplacereporting/v1.17.0",
        "service/partnercentralanalytics/v1.0.0",
    ] {
        fs::write(&sentinel, "unchanged previous output\n")?;
        let result = Command::new(env!("CARGO_BIN_EXE_generate-aws-sdk-go-v2-data"))
            .args(["--tag", "service/s3/v1.104.0", "--tag", tag, "--output-dir"])
            .arg(&output)
            .arg("--work-dir")
            .arg(root.path().join("work"))
            .env("GOPROXY", "off")
            .output()?;
        assert_eq!(result.status.code(), Some(1));
        assert_eq!(result.stdout, Vec::<u8>::new());
        assert!(String::from_utf8(result.stderr)?.contains("SDK release admission blocked"));
        assert_eq!(
            fs::read_to_string(&sentinel)?,
            "unchanged previous output\n"
        );
        assert_eq!(fs::read_dir(&output)?.count(), 1);
    }
    Ok(())
}
