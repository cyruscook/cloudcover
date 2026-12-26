use cloudcover_aws_sdk_go_v2::service_method_mappings;
use serde::Deserialize;
use std::error::Error;

#[derive(Deserialize)]
struct Evidence {
    releases: Vec<Release>,
}
#[derive(Deserialize)]
struct Release {
    module: String,
    version: String,
    methods: Vec<Method>,
}
#[derive(Deserialize)]
struct Method {
    #[serde(rename = "method")]
    name: String,
    public_rpc: bool,
    api_refs: Vec<(String, String)>,
}

#[test]
fn public_lookup_matches_every_reviewed_streaming_release() -> Result<(), Box<dyn Error>> {
    let evidence: Evidence =
        serde_json::from_str(include_str!("fixtures/streaming-source-evidence.json"))?;
    assert_eq!(evidence.releases.len(), 829);
    for release in evidence.releases {
        let rows = service_method_mappings(&release.module, &release.version)
            .ok_or("historical release disappeared")?
            .collect::<Vec<_>>();
        assert!(
            !rows
                .iter()
                .any(|row| row.receiver == "Client" && row.method == "Options")
        );
        for method in release.methods {
            let row = rows
                .iter()
                .find(|row| row.receiver == "Client" && row.method == method.name);
            assert_eq!(
                row.is_some(),
                method.public_rpc,
                "{}@{} {}",
                release.module,
                release.version,
                method.name
            );
            if let Some(row) = row {
                let refs = row
                    .api_methods
                    .iter()
                    .map(|api| (api.service.to_owned(), api.name.to_owned()))
                    .collect::<Vec<_>>();
                assert_eq!(refs, method.api_refs);
            }
        }
    }
    Ok(())
}
