//! Preserve reviewed operation closures; a shared IAM action is not API scope evidence.
use super::{BuildResult, authorization_evidence::fingerprint};
use serde_json::Value;
use std::{collections::BTreeMap, fmt::Write};

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Review {
    baseline_catalog_sha256: String,
    operations: BTreeMap<String, String>,
}

pub(super) fn generate(contents: &[u8]) -> BuildResult<String> {
    let catalog: Value = serde_json::from_slice(contents)?;
    let review: Review =
        serde_json::from_str(include_str!("data/bedrock-inference-scope-review.json"))?;
    if review.baseline_catalog_sha256
        != "004d21619dbe95ebb3c4f77600173de02bbe7a84a80c83afbc21e2b8008b215a"
        || review
            .operations
            .keys()
            .map(String::as_str)
            .collect::<Vec<_>>()
            != [
                "Converse",
                "ConverseStream",
                "InvokeModel",
                "InvokeModelWithBidirectionalStream",
                "InvokeModelWithResponseStream",
                "StartAsyncInvoke",
            ]
    {
        return Err("invalid Bedrock scope review".into());
    }
    let mut rows = String::new();
    for (operation, expected) in review.operations {
        if fingerprint(&catalog, "bedrock", &operation).ok().as_ref() != Some(&expected) {
            let message = "Changed Bedrock inference authorization requires operation-specific scope review. The shared IAM action's resource alternatives do not establish applicability to this API or its requested model. Review concrete model, project, router, guardrail and other request-dependent authorization before supplying a separately reviewed policy. Policy generation is blocked for the entire request in both conditional modes; no new resource alternative or permission is inferred.";
            writeln!(
                rows,
                "crate::disposition::OperationDisposition {{ service: \"bedrock\", operation: {operation:?}, kind: \"manual_review\", message: {message:?}, source: \"https://docs.aws.amazon.com/service-authorization/latest/reference/list_bedrock.html\" }},"
            )?;
        }
    }
    Ok(rows)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_history_is_preserved_and_scope_or_context_drift_blocks() -> BuildResult<()> {
        let bytes = include_bytes!("data/sar/catalog.json");
        let baseline: Value = serde_json::from_slice(bytes)?;
        let historical = format!("{:x}", <sha2::Sha256 as sha2::Digest>::digest(bytes))
            == "004d21619dbe95ebb3c4f77600173de02bbe7a84a80c83afbc21e2b8008b215a";
        assert_eq!(generate(bytes)?.is_empty(), historical);
        for category in ["Resources", "Operations", "Actions"] {
            let mut changed = baseline.clone();
            let doc = changed["services"]
                .as_array_mut()
                .ok_or("services")?
                .iter_mut()
                .find(|s| s["service"] == "bedrock")
                .ok_or("bedrock")?;
            let row = doc["document"][category]
                .as_array_mut()
                .ok_or("table")?
                .iter_mut()
                .find(|row| {
                    row["Name"]
                        == match category {
                            "Resources" => "foundation-model",
                            "Operations" => "InvokeModelWithBidirectionalStream",
                            _ => "InvokeModel",
                        }
                })
                .ok_or("row")?;
            match category {
                "Resources" => {
                    row["ARNFormats"] = serde_json::json!(["arn:aws:bedrock:*:*:unreviewed/*"]);
                }
                "Operations" => {
                    row["AuthorizedActions"][0]["Context"] =
                        serde_json::json!({"bedrock:SmartRouterArn":["unreviewed"]});
                }
                _ => row["Resources"]
                    .as_array_mut()
                    .ok_or("resources")?
                    .push(serde_json::json!({"Name":"unknown"})),
            }
            assert!(
                generate(&serde_json::to_vec(&changed)?)?
                    .contains("InvokeModelWithBidirectionalStream")
            );
        }
        Ok(())
    }
}
