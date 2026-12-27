use std::error::Error;

use cloudcover_aws::{AwsError, AwsProvider};
use cloudcover_core::{ApiMethod, CloudProvider};
use serde_json::{Value, json};

#[test]
fn payment_instrument_reads_never_return_an_incomplete_or_partial_policy()
-> Result<(), Box<dyn Error>> {
    let provider = AwsProvider::new();
    for operation in ["GetPaymentInstrument", "ListPaymentInstruments"] {
        assert_blocked(provider, operation)?;
    }
    let supported = ApiMethod::new("s3", "GetObject");
    assert!(provider.authorization_disposition(&supported).is_none());
    provider.permissions_policy(std::slice::from_ref(&supported))?;
    provider.permissions_policy_hcl(&[supported])?;
    assert!(matches!(
        provider.permissions_policy(&[ApiMethod::new("payments", "Unknown")]),
        Err(AwsError::UnknownApiMethod { .. })
    ));
    Ok(())
}

fn assert_blocked(provider: AwsProvider, operation: &str) -> Result<(), Box<dyn Error>> {
    let method = ApiMethod::new("payments", operation);
    assert!(provider.list_api_methods().contains(&method));
    let diagnostic = provider
        .authorization_disposition(&method)
        .ok_or("missing Payments diagnostic")?;
    assert!(diagnostic.blocks_policy());
    assert_eq!(diagnostic.kind, "manual_review");
    assert_eq!(
        diagnostic.source,
        "https://docs.aws.amazon.com/service-authorization/latest/reference/list_payments.html"
    );
    // Preserve independent evidence for the exact reviewed snapshot. Enriched
    // metadata must not acknowledge the manual hold or authorize either action.
    let evidence = provider.iam_permissions(&method)?;
    assert!(evidence.contains(&format!("payments:{operation}").as_str()));
    let catalog: Value = serde_json::from_str(include_str!("../data/sar/catalog.json"))?;
    let entry = catalog["services"]
        .as_array()
        .ok_or("services")?
        .iter()
        .find(|entry| entry["service"] == "payments")
        .ok_or("Payments")?;
    assert_eq!(evidence, reviewed_evidence(entry, operation)?);

    let supported = ApiMethod::new("s3", "GetObject");
    for request in [
        vec![method.clone()],
        vec![supported.clone(), method.clone()],
        vec![method.clone(), supported.clone()],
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
                let error = result.err().ok_or("partial payment policy escaped")?;
                assert!(matches!(
                    &error,
                    AwsError::UnresolvedAuthorization { service, name }
                    if service == "payments" && name == operation
                ));
                let message = error.to_string();
                for expected in [
                    "entire request",
                    operation,
                    "aws-portal:ViewPaymentMethods",
                    "both conditional modes",
                ] {
                    assert!(message.contains(expected), "{message}");
                }
            }
        }
    }
    Ok(())
}

// This is an evidence contract, not permission to render the reviewed links.
// Unknown operation tables, extra links and changed contexts still stop validation.
fn reviewed_evidence(entry: &Value, name: &str) -> Result<Vec<String>, Box<dyn Error>> {
    if !["GetPaymentInstrument", "ListPaymentInstruments"].contains(&name) {
        return Err("unreviewed operation".into());
    }
    let Some(operations) = entry["document"].get("Operations") else {
        if entry["source_sha256"]
            == "8a305e66c4f8da7f7571d88a359c90622e85c3fe755d34663c4ef82948b31bcf"
        {
            return Ok(vec![format!("payments:{name}")]);
        }
        return Err("unreviewed action-only Payments document".into());
    };
    let matches = operations
        .as_array()
        .ok_or("operation table")?
        .iter()
        .filter(|op| op["Name"] == name)
        .collect::<Vec<_>>();
    let [operation] = matches.as_slice() else {
        return Err("missing or ambiguous Payments operation".into());
    };
    let fixture: Value =
        serde_json::from_str(include_str!("fixtures/payments-operation-review.json"))?;
    let reviewed = fixture["operations"]
        .as_array()
        .ok_or("fixture")?
        .iter()
        .find(|op| op["Name"] == name)
        .ok_or("unreviewed operation")?;
    let normalize = |links: &Value| -> Result<Vec<String>, Box<dyn Error>> {
        let mut rows = links
            .as_array()
            .ok_or("action links")?
            .iter()
            .map(serde_json::to_string)
            .collect::<Result<Vec<_>, _>>()?;
        rows.sort();
        Ok(rows)
    };
    if normalize(&operation["AuthorizedActions"])? != normalize(&reviewed["AuthorizedActions"])? {
        return Err("unreviewed Payments action or context".into());
    }
    Ok(vec![
        "aws-portal:ViewPaymentMethods".to_owned(),
        format!("payments:{name}"),
    ])
}

#[test]
fn evidence_contract_rejects_unknown_missing_duplicate_or_changed_links()
-> Result<(), Box<dyn Error>> {
    let fixture: Value =
        serde_json::from_str(include_str!("fixtures/payments-operation-review.json"))?;
    for name in ["GetPaymentInstrument", "ListPaymentInstruments"] {
        let good = json!({"document":{"Operations":fixture["operations"]}});
        assert_eq!(
            reviewed_evidence(&good, name)?,
            ["aws-portal:ViewPaymentMethods", &format!("payments:{name}")]
        );
        let index = usize::from(name == "ListPaymentInstruments");
        let mut changed = good.clone();
        changed["document"]["Operations"][index]["AuthorizedActions"][1]["Context"] =
            json!({"unknown":["value"]});
        let mut missing = good.clone();
        missing["document"]["Operations"][index]["AuthorizedActions"] = json!([]);
        let mut duplicate = good.clone();
        let op = duplicate["document"]["Operations"][index].clone();
        duplicate["document"]["Operations"]
            .as_array_mut()
            .ok_or("operations")?
            .push(op);
        let mut extra = good.clone();
        extra["document"]["Operations"][index]["AuthorizedActions"]
            .as_array_mut()
            .ok_or("links")?
            .push(json!({"Service":"payments","Name":"Unknown"}));
        for bad in [
            changed,
            missing,
            duplicate,
            extra,
            json!({"document":{"Operations":[]}}),
            json!({"source_sha256":"unknown","document":{}}),
        ] {
            assert!(reviewed_evidence(&bad, name).is_err());
        }
        let mut reordered = good;
        reordered["document"]["Operations"][index]["AuthorizedActions"]
            .as_array_mut()
            .ok_or("links")?
            .reverse();
        assert!(reviewed_evidence(&reordered, name).is_ok());
    }
    Ok(())
}
