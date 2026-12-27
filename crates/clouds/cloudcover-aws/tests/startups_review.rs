use std::error::Error;

use cloudcover_aws::{AwsError, AwsProvider};
use cloudcover_core::{ApiMethod, CloudProvider};

#[test]
fn spend_summary_requires_review_without_discarding_direct_evidence() -> Result<(), Box<dyn Error>>
{
    let provider = AwsProvider::new();
    let method = ApiMethod::new("startups", "GetSpendSummary");
    assert!(
        provider
            .iam_permissions(&method)?
            .contains(&"startups:GetSpendSummary")
    );
    let diagnostic = provider
        .authorization_disposition(&method)
        .ok_or("missing disposition")?;
    assert!(diagnostic.blocks_policy());
    assert_eq!(diagnostic.kind, "manual_review");
    assert_eq!(
        diagnostic.source,
        "https://docs.aws.amazon.com/startupadvisor/latest/userguide/security-iam-service-with-iam.html"
    );
    for expected in [
        "ce:GetCostAndUsage",
        "ce:GetCostForecast",
        "billing:GetCredits",
        "aws-portal:ViewBilling",
    ] {
        assert!(diagnostic.message.contains(expected));
    }
    let control = ApiMethod::new("s3", "ListBuckets");
    for request in [
        vec![method.clone()],
        vec![control.clone(), method.clone()],
        vec![method, control],
    ] {
        for conditional in [false, true] {
            for result in [
                provider.permissions_policy(&request).map(|_| ()),
                provider.permissions_policy_hcl(&request).map(|_| ()),
                provider
                    .review_permissions_policy(&request, conditional)
                    .map(|_| ()),
                provider
                    .review_permissions_policy_hcl(&request, conditional)
                    .map(|_| ()),
            ] {
                let error = result.err().ok_or("partial policy escaped")?;
                assert!(
                    matches!(&error, AwsError::UnresolvedAuthorization { service, name } if service == "startups" && name == "GetSpendSummary")
                );
                assert!(error.to_string().contains("entire request"));
            }
        }
    }
    // Unknown FAS coverage alone is not a blanket policy hold.
    let unrelated = [ApiMethod::new("route53", "ListHostedZonesByVPC")];
    provider.permissions_policy(&unrelated)?;
    provider.permissions_policy_hcl(&unrelated)?;
    assert!(matches!(
        provider.permissions_policy(&[ApiMethod::new("startups", "Unknown")]),
        Err(AwsError::UnknownApiMethod { .. })
    ));
    Ok(())
}
