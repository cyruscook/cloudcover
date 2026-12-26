use std::error::Error;

use cloudcover_aws::{AwsError, AwsProvider};
use cloudcover_core::{ApiMethod, CloudProvider};
use serde_json::{Value, json};

const SOURCE: &str = "https://servicereference.us-east-1.amazonaws.com/v1/assurance/assurance.json";

fn reviewed_evidence(entry: &Value, name: &str) -> Result<Vec<String>, Box<dyn Error>> {
    let document = &entry["document"];
    let Some(operations) = document.get("Operations") else {
        // Only the two recorded action-only snapshots establish this fallback.
        // An unknown or empty operation table is not another reviewed state.
        match entry["source_sha256"].as_str() {
            Some(
                "04d6b9af01864595e8125d50ca89dc4df0b11a2cfc1ee0cab6a319d11ce64a20"
                | "d48b3ea582f664ae315632fb4ee085d3f6923b7103436f6e2c88bb6d9fb21672",
            ) => return Ok(vec![format!("assurance:{name}")]),
            _ => return Err("unreviewed action-only Assurance document".into()),
        }
    };
    let operations = operations.as_array().ok_or("invalid operation table")?;
    let matches: Vec<_> = operations.iter().filter(|o| o["Name"] == name).collect();
    let [operation] = matches.as_slice() else {
        return Err("missing or ambiguous Assurance operation".into());
    };
    let fixture: Value =
        serde_json::from_str(include_str!("fixtures/assurance-operation-review.json"))?;
    let reviewed = fixture["operations"]
        .as_array()
        .ok_or("fixture operations")?
        .iter()
        .find(|o| o["Name"] == name)
        .ok_or("unreviewed operation")?;
    let normalize = |value: &Value| -> Result<Vec<String>, Box<dyn Error>> {
        let mut rows = value
            .as_array()
            .ok_or("invalid action links")?
            .iter()
            .map(serde_json::to_string)
            .collect::<Result<Vec<_>, _>>()?;
        rows.sort();
        Ok(rows)
    };
    if normalize(&operation["AuthorizedActions"])? != normalize(&reviewed["AuthorizedActions"])? {
        return Err("unreviewed Assurance action or context change".into());
    }
    let mut permissions = operation["AuthorizedActions"]
        .as_array()
        .ok_or("links")?
        .iter()
        .map(|link| {
            Ok(format!(
                "{}:{}",
                link["Service"].as_str().ok_or("service")?,
                link["Name"].as_str().ok_or("action")?
            ))
        })
        .collect::<Result<Vec<_>, Box<dyn Error>>>()?;
    permissions.sort();
    Ok(permissions)
}

#[test]
fn evidence_contract_rejects_unreviewed_or_ambiguous_links() -> Result<(), Box<dyn Error>> {
    let fixture: Value =
        serde_json::from_str(include_str!("fixtures/assurance-operation-review.json"))?;
    let entry = json!({"document":{"Operations":fixture["operations"]}});
    assert_eq!(
        reviewed_evidence(&entry, "AcceptInvitation")?,
        ["assurance:AcceptInvitation", "iam:PassRole"]
    );
    let mut reordered = entry.clone();
    reordered["document"]["Operations"][0]["AuthorizedActions"]
        .as_array_mut()
        .ok_or("links")?
        .reverse();
    assert_eq!(
        reviewed_evidence(&entry, "AcceptInvitation")?,
        reviewed_evidence(&reordered, "AcceptInvitation")?
    );
    for context in [
        Value::Null,
        json!({}),
        json!({"iam:PassedToService":["other.amazonaws.com"]}),
        json!({"iam:PassedToService":["assurance.amazonaws.com"],"unknown":["condition"]}),
    ] {
        let mut changed = entry.clone();
        changed["document"]["Operations"][0]["AuthorizedActions"][1]["Context"] = context;
        assert!(reviewed_evidence(&changed, "AcceptInvitation").is_err());
    }
    for links in [
        json!([]),
        json!([{"Service":"assurance","Name":"AcceptInvitation"}]),
        json!([{"Service":"iam","Name":"PassRole"}]),
    ] {
        let mut changed = entry.clone();
        changed["document"]["Operations"][0]["AuthorizedActions"] = links;
        assert!(reviewed_evidence(&changed, "AcceptInvitation").is_err());
    }
    let mut duplicated = entry.clone();
    duplicated["document"]["Operations"]
        .as_array_mut()
        .ok_or("operations")?
        .push(fixture["operations"][0].clone());
    assert!(reviewed_evidence(&duplicated, "AcceptInvitation").is_err());
    assert!(reviewed_evidence(&json!({"document":{"Operations":[]}}), "AcceptInvitation").is_err());
    assert!(
        reviewed_evidence(
            &json!({"document":{},"source_sha256":"unknown"}),
            "AcceptInvitation"
        )
        .is_err()
    );
    Ok(())
}

#[test]
fn exact_primary_records_remain_review_evidence() -> Result<(), Box<dyn Error>> {
    let fixture: Value =
        serde_json::from_str(include_str!("fixtures/assurance-operation-review.json"))?;
    assert_eq!(fixture["source"], SOURCE);
    assert_eq!(
        fixture["artifact_sha256"],
        "b80666d06b64a7f42862c5954bf35f9968ffca5ec818d63f754bff68354bd289"
    );
    let rows = fixture["operations"].as_array().ok_or("records")?;
    assert_eq!(rows.len(), 3);
    for (row, expected) in
        rows.iter()
            .zip(["AcceptInvitation", "CreateEnvironment", "UpdateEnvironment"])
    {
        assert_eq!(row["Name"], expected);
        let links = row["AuthorizedActions"].as_array().ok_or("actions")?;
        let role: Vec<_> = links
            .iter()
            .filter(|link| link["Service"] == "iam")
            .collect();
        assert_eq!(role.len(), 1);
        assert_eq!(
            role[0],
            &json!({"Service":"iam","Name":"PassRole","Context":{"iam:PassedToService":["assurance.amazonaws.com"]}})
        );
        assert_eq!(
            links.len(),
            if expected == "CreateEnvironment" {
                3
            } else {
                2
            }
        );
        assert!(links.contains(&json!({"Service":"assurance","Name":expected})));
        assert_eq!(
            links.contains(&json!({"Service":"assurance","Name":"TagResource"})),
            expected == "CreateEnvironment"
        );
    }
    Ok(())
}

#[test]
fn assurance_holds_reject_whole_policies_without_inventing_grants() -> Result<(), Box<dyn Error>> {
    let provider = AwsProvider::new();
    let catalog: Value = serde_json::from_str(include_str!("../data/sar/catalog.json"))?;
    let entry = catalog["services"]
        .as_array()
        .ok_or("services")?
        .iter()
        .find(|entry| entry["service"] == "assurance")
        .ok_or("Assurance evidence")?;
    for name in ["AcceptInvitation", "CreateEnvironment", "UpdateEnvironment"] {
        let method = ApiMethod::new("assurance", name);
        assert!(provider.list_api_methods().contains(&method));
        let diagnostic = provider
            .authorization_disposition(&method)
            .ok_or("diagnostic")?;
        assert_eq!(diagnostic.kind, "manual_review");
        assert_eq!(diagnostic.source, SOURCE);
        assert!(diagnostic.blocks_policy());
        // Evidence APIs preserve the exact compiled snapshot's reviewed links.
        // This never authorizes a grant: all four rendering APIs still reject.
        assert_eq!(
            provider.iam_permissions(&method)?,
            reviewed_evidence(entry, name)?
        );
        for request in [
            vec![method.clone()],
            vec![
                ApiMethod::new("assurance", "GetEnvironment"),
                method.clone(),
            ],
            vec![method, ApiMethod::new("s3", "GetObject")],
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
                    let error = result.err().ok_or("partial Assurance policy escaped")?;
                    assert!(
                        matches!(&error,AwsError::UnresolvedAuthorization{service,name:n} if service=="assurance" && n==name)
                    );
                    let message = error.to_string();
                    for expected in [
                        "entire request",
                        "both conditional modes",
                        "iam:PassRole",
                        "iam:PassedToService=assurance.amazonaws.com",
                        "concrete",
                        "review",
                    ] {
                        assert!(message.contains(expected), "{message}");
                    }
                    assert_eq!(
                        message.contains("assurance:TagResource"),
                        name == "CreateEnvironment"
                    );
                    assert_eq!(
                        message.contains("evidence conflict"),
                        name == "AcceptInvitation"
                    );
                    if name != "AcceptInvitation" {
                        assert!(message.contains("explicit, omitted and unresolved"));
                    }
                }
            }
        }
    }
    Ok(())
}

#[test]
fn unrelated_assurance_reference_calls_keep_policies() -> Result<(), Box<dyn Error>> {
    let provider = AwsProvider::new();
    for name in ["GetEnvironment", "ListEnvironments"] {
        let method = ApiMethod::new("assurance", name);
        assert!(provider.authorization_disposition(&method).is_none());
        for include in [false, true] {
            let json =
                provider.review_permissions_policy(std::slice::from_ref(&method), include)?;
            assert!(
                json.policy
                    .to_string()
                    .contains(&format!("assurance:{name}"))
            );
            let hcl =
                provider.review_permissions_policy_hcl(std::slice::from_ref(&method), include)?;
            assert!(hcl.policy.contains(&format!("assurance:{name}")));
        }
    }
    Ok(())
}

#[test]
fn previously_unknown_queries_never_gain_unreviewed_policies() -> Result<(), Box<dyn Error>> {
    let provider = AwsProvider::new();
    for name in [
        "GetResourceActivitiesQueryResults",
        "StartResourceActivitiesQuery",
    ] {
        let method = ApiMethod::new("assurance", name);
        let mapped = provider.list_api_methods().contains(&method);
        assert_eq!(
            provider.authorization_disposition(&method).is_some(),
            mapped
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
                    let error = result.err().ok_or("new query grant escaped")?;
                    if mapped {
                        assert!(
                            matches!(error,AwsError::UnresolvedAuthorization{ref service,ref name} if service=="assurance" && name==method.name())
                        );
                        assert!(
                            error
                                .to_string()
                                .contains("Newly mapped, previously unresolved")
                        );
                    } else {
                        assert!(matches!(error, AwsError::UnknownApiMethod { .. }));
                    }
                }
            }
        }
    }
    Ok(())
}
