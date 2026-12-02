use std::error::Error;

use cloudcover_aws::{AwsError, AwsProvider};
use cloudcover_core::{ApiMethod, CloudProvider};
use serde_json::{Value, json};

const SOURCE: &str = "https://servicereference.us-east-1.amazonaws.com/v1/assurance/assurance.json";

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
    for name in ["AcceptInvitation", "CreateEnvironment", "UpdateEnvironment"] {
        let method = ApiMethod::new("assurance", name);
        assert!(provider.list_api_methods().contains(&method));
        let diagnostic = provider
            .authorization_disposition(&method)
            .ok_or("diagnostic")?;
        assert_eq!(diagnostic.kind, "manual_review");
        assert_eq!(diagnostic.source, SOURCE);
        assert!(diagnostic.blocks_policy());
        // The primary records are not imported into the pinned IAM evidence.
        assert_eq!(
            provider.iam_permissions(&method)?,
            [format!("assurance:{name}")]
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
                }
            }
        }
    }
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
    for name in [
        "GetResourceActivitiesQueryResults",
        "StartResourceActivitiesQuery",
    ] {
        assert!(matches!(
            provider.permissions_policy(&[ApiMethod::new("assurance", name)]),
            Err(AwsError::UnknownApiMethod { .. })
        ));
    }
    Ok(())
}
