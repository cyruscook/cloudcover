#[path = "../build.rs"]
mod build_script;

use std::{env, error::Error, fs, process::Command};

const FIXTURE: &str = r#"
{
  "packages": [
    {
      "package": "@aws-sdk/client-bedrock-runtime",
      "releases": [
        {
          "version": "3.1136.0",
          "remove": [],
          "upsert": [{
            "receiver": "BedrockRuntimeClient",
            "method": "sendInvokeModel",
            "api_methods": [{"service": "bedrock", "name": "InvokeModel"}]
          }]
        },
        {
          "version": "3.1137.0",
          "remove": [["BedrockRuntimeClient", "sendInvokeModel"]],
          "upsert": [{
            "receiver": "BedrockRuntimeClient",
            "method": "sendConverse",
            "api_methods": [{"service": "bedrock", "name": "Converse"}]
          }]
        }
      ]
    },
    {
      "package": "@aws-sdk/client-s3",
      "releases": [{
        "version": "3.2.0",
        "remove": [],
        "upsert": [{
          "receiver": "S3Client",
          "method": "sendPutObject",
          "api_methods": [{"service": "s3", "name": "PutObject"}]
        }]
      },
      {"version": "3.10.0", "remove": [], "upsert": []},
      {"version": "3.100.0", "remove": [], "upsert": []},
      {"version": "3.1137.0", "remove": [], "upsert": []}]
    }
  ]
}
"#;

#[test]
fn generated_lookup_supports_arbitrary_packages_and_exact_releases() -> Result<(), Box<dyn Error>> {
    let generated = build_script::generate(FIXTURE)?;
    assert_eq!(generated.matches("_MAPPINGS: &[u32]").count(), 3);
    let temp_dir = env::temp_dir().join(format!(
        "cloudcover-js-v3-release-lookup-{}",
        std::process::id()
    ));
    fs::create_dir_all(&temp_dir)?;
    fs::write(temp_dir.join("generated.rs"), generated)?;

    let library = env::var("CARGO_MANIFEST_DIR")?;
    let harness = format!(
        r#"
include!({library:?});

fn main() {{
    const BEDROCK: &str = "@aws-sdk/client-bedrock-runtime";
    assert_eq!(service_modules(), &[BEDROCK, "@aws-sdk/client-s3"]);
    assert_eq!(service_versions(BEDROCK), Some(&["3.1136.0", "3.1137.0"][..]));
    assert_eq!(service_method_mappings(BEDROCK, "3.1136.0").unwrap()[0].method, "sendInvokeModel");
    assert_eq!(service_method_mappings(BEDROCK, "3.1137.0").unwrap()[0].method, "sendConverse");
    assert!(service_method_mappings(BEDROCK, "3.1135.0").is_none());
    assert!(service_method_mappings("@aws-sdk/client-not-present", "3.1137.0").is_none());
    assert!(service_versions("@aws-sdk/client-not-present").is_none());
    for version in ["3.2.0", "3.10.0", "3.100.0", "3.1137.0"] {{
        assert_eq!(service_method_mappings("@aws-sdk/client-s3", version).unwrap()[0].method, "sendPutObject");
    }}
}}
"#,
        library = format!("{library}/src/lib.rs")
    );
    let harness_path = temp_dir.join("harness.rs");
    let executable_path = temp_dir.join("harness");
    fs::write(&harness_path, harness)?;

    let rustc = env::var_os("RUSTC").unwrap_or_else(|| "rustc".into());
    let compilation = Command::new(rustc)
        .arg("--edition=2024")
        .arg(&harness_path)
        .arg("-o")
        .arg(&executable_path)
        .env("OUT_DIR", &temp_dir)
        .output()?;
    assert!(
        compilation.status.success(),
        "fixture compilation failed: {}",
        String::from_utf8_lossy(&compilation.stderr)
    );
    let execution = Command::new(&executable_path).output()?;
    assert!(
        execution.status.success(),
        "fixture lookup failed: {}",
        String::from_utf8_lossy(&execution.stderr)
    );
    fs::remove_dir_all(temp_dir)?;
    Ok(())
}

#[test]
fn every_generated_release_is_indexed_at_its_exact_version() -> Result<(), Box<dyn Error>> {
    for package in cloudcover_aws_sdk_js_v3::service_modules() {
        let versions = cloudcover_aws_sdk_js_v3::service_versions(package)
            .ok_or_else(|| format!("{package} has no indexed versions"))?;
        assert_ne!(
            versions,
            &[] as &[&str],
            "{package} has no generated versions"
        );

        for version in versions {
            let mappings = cloudcover_aws_sdk_js_v3::service_method_mappings(package, version)
                .ok_or_else(|| format!("{package}@{version} has no indexed mappings"))?;
            assert!(
                !mappings.is_empty(),
                "{package}@{version} has no generated mappings"
            );
        }
    }
    Ok(())
}

#[test]
fn historical_releases_preserve_operation_availability_and_retired_packages()
-> Result<(), Box<dyn Error>> {
    const S3: &str = "@aws-sdk/client-s3";
    let oldest = cloudcover_aws_sdk_js_v3::service_method_mappings(S3, "3.0.0")
        .ok_or("missing first stable S3 release")?;
    let latest_version = cloudcover_aws_sdk_js_v3::service_versions(S3)
        .and_then(|versions| versions.last())
        .ok_or("missing S3 versions")?;
    let latest = cloudcover_aws_sdk_js_v3::service_method_mappings(S3, latest_version)
        .ok_or("missing latest S3 release")?;
    assert!(
        oldest
            .iter()
            .any(|mapping| mapping.method == "GetObjectCommand")
    );
    assert!(
        !oldest
            .iter()
            .any(|mapping| mapping.method == "GetObjectAttributesCommand")
    );
    assert!(
        latest
            .iter()
            .any(|mapping| mapping.method == "GetObjectAttributesCommand")
    );
    assert!(cloudcover_aws_sdk_js_v3::service_versions("@aws-sdk/client-codestar").is_some());
    Ok(())
}

#[test]
fn duplicate_exact_package_release_is_rejected() {
    let duplicate = r#"
    {
      "packages": [{
        "package": "@aws-sdk/client-s3",
        "releases": [
          {"version": "3.1137.0", "remove": [], "upsert": []},
          {"version": "3.1137.0", "remove": [], "upsert": []}
        ]
      }]
    }
    "#;
    assert!(build_script::generate(duplicate).is_err());
}

#[test]
fn rejects_unknown_schema_duplicate_package_and_invalid_api_identity() {
    for invalid in [
        r#"{"schema_version":99,"packages":[]}"#,
        r#"{"packages":[{"package":"p","releases":[]},{"package":"p","releases":[]}]}"#,
        r#"{"packages":[{"package":"p","releases":[{"version":"1.0.0","remove":[],"upsert":[{"receiver":null,"method":"M","api_methods":[{"service":"","name":"A"}]}]}]}]}"#,
    ] {
        assert!(build_script::generate(invalid).is_err());
    }
}

#[test]
fn pooled_views_preserve_access_and_reject_unrecorded_spellings() -> Result<(), Box<dyn Error>> {
    const S3: &str = "@aws-sdk/client-s3";
    let rows =
        cloudcover_aws_sdk_js_v3::service_method_mappings(S3, "3.0.0").ok_or("missing S3")?;
    assert_eq!(rows.get(0), Some(&rows[0]));
    assert_eq!(rows.get(rows.len()), None);
    assert_eq!(rows.to_vec(), rows.iter().copied().collect::<Vec<_>>());
    for version in ["03.0.0", "3.0.0+local", "3.0.0-alpha", "3.0.0.0"] {
        assert!(cloudcover_aws_sdk_js_v3::service_method_mappings(S3, version).is_none());
    }
    Ok(())
}

#[test]
fn document_client_history_preserves_wrapper_names_and_helper_availability()
-> Result<(), Box<dyn Error>> {
    const DOCUMENT: &str = "@aws-sdk/lib-dynamodb";
    let first = cloudcover_aws_sdk_js_v3::service_method_mappings(DOCUMENT, "3.8.0")
        .ok_or("missing first document client release")?;
    for (wrapper, operation) in [
        ("GetCommand", "GetItem"),
        ("PutCommand", "PutItem"),
        ("BatchGetCommand", "BatchGetItem"),
        ("BatchWriteCommand", "BatchWriteItem"),
        ("TransactGetCommand", "TransactGetItems"),
        ("TransactWriteCommand", "TransactWriteItems"),
    ] {
        let row = first
            .iter()
            .find(|row| row.receiver.is_none() && row.method == wrapper)
            .ok_or("missing document command")?;
        assert_eq!(
            row.api_methods,
            &[cloudcover_aws_sdk_js_v3::AwsSdkJsV3ApiMethod {
                service: "dynamodb",
                name: operation
            }]
        );
    }
    assert!(!first.iter().any(|row| row.method == "paginateQuery"));
    let paginators = cloudcover_aws_sdk_js_v3::service_method_mappings(DOCUMENT, "3.43.0")
        .ok_or("missing first document paginator release")?;
    for (helper, operation) in [("paginateQuery", "Query"), ("paginateScan", "Scan")] {
        let row = paginators
            .iter()
            .find(|row| row.method == helper)
            .ok_or("missing paginator")?;
        assert_eq!(row.api_methods[0].name, operation);
    }
    let recent = cloudcover_aws_sdk_js_v3::service_method_mappings(DOCUMENT, "3.1155.0")
        .ok_or("missing batch paginator release")?;
    for receiver in [None, Some("DynamoDBDocument")] {
        let row = recent
            .iter()
            .find(|row| row.receiver == receiver && row.method == "paginatedBatchGet")
            .ok_or("missing batch paginator")?;
        assert_eq!(row.api_methods[0].name, "BatchGetItem");
    }
    assert!(
        recent
            .iter()
            .any(|row| row.method == "batchWrite" && row.api_methods[0].name == "BatchWriteItem")
    );
    for version in [
        "3.0.0",
        "3.1137.0+local",
        "3.1137.0-alpha",
        "03.1137.0",
        "999.0.0",
    ] {
        assert!(cloudcover_aws_sdk_js_v3::service_method_mappings(DOCUMENT, version).is_none());
    }
    Ok(())
}

#[test]
fn raw_history_and_public_lookup_reject_whole_held_releases() -> Result<(), Box<dyn Error>> {
    for package in [
        "@aws-sdk/client-marketplace-reporting",
        "@aws-sdk/client-partnercentral-analytics",
    ] {
        for version in ["3.1185.0", "3.1186.0", "4.0.0"] {
            let data = serde_json::json!({"packages":[{"package":package,"releases":[{"version":version,"remove":[],"upsert":[]}]}]});
            assert!(
                build_script::generate(&data.to_string())
                    .err()
                    .ok_or("admitted held history")?
                    .to_string()
                    .contains("SDK release admission blocked")
            );
            assert!(cloudcover_aws_sdk_js_v3::service_method_mappings(package, version).is_none());
        }
    }
    assert!(
        cloudcover_aws_sdk_js_v3::service_method_mappings(
            "@aws-sdk/client-marketplace-reporting",
            "3.1184.0"
        )
        .is_some()
    );
    Ok(())
}
