use std::error::Error;

use cloudcover_aws::{AwsError, AwsProvider};
use cloudcover_core::{ApiMethod, CloudProvider};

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
    // Preserve independent evidence. A diagnostic must not invent the missing
    // billing link in raw metadata or authorize either action automatically.
    let evidence = provider.iam_permissions(&method)?;
    assert!(evidence.contains(&format!("payments:{operation}").as_str()));
    assert!(!evidence.contains(&"aws-portal:ViewPaymentMethods"));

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
