type BuildResult<T> = Result<T, Box<dyn std::error::Error>>;
#[path = "../authorization_evidence.rs"]
mod authorization_evidence;
use cloudcover_aws::{AwsError, AwsProvider};
use cloudcover_core::{ApiMethod, CloudProvider};
#[test]
fn inference_scope_drift_rejects_whole_requests_in_both_modes_and_formats()
-> Result<(), Box<dyn std::error::Error>> {
    let provider = AwsProvider::new();
    let catalog: serde_json::Value =
        serde_json::from_str(include_str!("../data/sar/catalog.json"))?;
    let review: serde_json::Value =
        serde_json::from_str(include_str!("../data/bedrock-inference-scope-review.json"))?;
    for name in [
        "Converse",
        "ConverseStream",
        "InvokeModel",
        "InvokeModelWithBidirectionalStream",
        "InvokeModelWithResponseStream",
        "StartAsyncInvoke",
    ] {
        let historical = authorization_evidence::fingerprint(&catalog, "bedrock", name)
            .ok()
            .as_deref()
            == review["operations"][name].as_str();
        let method = ApiMethod::new("bedrock", name);
        assert!(
            !provider.iam_permissions(&method)?.is_empty(),
            "raw evidence lost for {name}"
        );
        assert_eq!(
            provider.authorization_disposition(&method).is_none(),
            historical
        );
        for request in [
            vec![method.clone()],
            vec![ApiMethod::new("s3", "GetObject"), method.clone()],
        ] {
            for include in [false, true] {
                for result in [
                    provider.permissions_policy(&request).map(|_| ()),
                    provider.permissions_policy_hcl(&request).map(|_| ()),
                    provider
                        .review_permissions_policy(&request, include)
                        .map(|_| ()),
                    provider
                        .review_permissions_policy_hcl(&request, include)
                        .map(|_| ()),
                ] {
                    if historical {
                        result?;
                    } else {
                        assert!(matches!(
                            result,
                            Err(AwsError::UnresolvedAuthorization { .. })
                        ));
                    }
                }
            }
        }
    }
    Ok(())
}
