use cloudcover_aws_sdk_go_v2::service_method_mappings;
use serde::Deserialize;
use std::error::Error;

#[derive(Deserialize)]
struct Evidence {
    module: String,
    method: String,
    api_service: String,
    api_operation: String,
    historical: Vec<Version>,
    captured_proposal: Vec<Version>,
}
#[derive(Deserialize)]
struct Version {
    version: String,
    #[serde(default)]
    public_service_operation: bool,
}

#[test]
fn historical_http2_mappings_match_immutable_public_operation_evidence()
-> Result<(), Box<dyn Error>> {
    let evidence: Evidence =
        serde_json::from_str(include_str!("fixtures/http2-source-evidence.json"))?;
    for release in &evidence.historical {
        let rows = service_method_mappings(&evidence.module, &release.version)
            .ok_or("reviewed historical release disappeared")?
            .collect::<Vec<_>>();
        if !release.public_service_operation {
            assert!(rows.is_empty(), "{} invented an operation", release.version);
            continue;
        }
        assert_eq!(
            rows.len(),
            1,
            "{} lost its public operation",
            release.version
        );
        let row = &rows[0];
        assert_eq!(row.package, evidence.module);
        assert_eq!(row.receiver, "Client");
        assert_eq!(row.method, evidence.method);
        assert_eq!(row.api_methods.len(), 1);
        let api = row
            .api_methods
            .iter()
            .next()
            .ok_or("missing API evidence")?;
        assert_eq!(api.service, evidence.api_service);
        assert_eq!(api.name, evidence.api_operation);
    }
    // These source-verified proposal versions are not required in the shipped
    // pin. When a refresh adds them, it must retain the same public operation.
    for release in &evidence.captured_proposal {
        if let Some(mut rows) = service_method_mappings(&evidence.module, &release.version) {
            let row = rows
                .find(|row| row.receiver == "Client" && row.method == evidence.method)
                .ok_or("captured proposal lost its verified HTTP/2 operation")?;
            assert_eq!(row.api_methods.len(), 1);
            let api = row
                .api_methods
                .iter()
                .next()
                .ok_or("missing API evidence")?;
            assert_eq!(api.service, evidence.api_service);
            assert_eq!(api.name, evidence.api_operation);
        }
    }
    Ok(())
}
