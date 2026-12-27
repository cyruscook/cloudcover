use std::error::Error;

use cloudcover_aws::{AwsError, AwsProvider};
use cloudcover_core::{ApiMethod, CloudProvider};

#[test]
fn incomplete_streaming_scope_rejects_the_entire_policy() -> Result<(), Box<dyn Error>> {
    let provider = AwsProvider::new();
    for (service, name) in [
        ("bedrock", "AgenticRetrieveStream"),
        ("polly", "StartSpeechSynthesisStream"),
        ("bedrock-agentcore", "InvokeHarness"),
        ("bedrock-agentcore", "InvokeAgentRuntimeCommand"),
    ] {
        let method = ApiMethod::new(service, name);
        assert!(
            !provider.iam_permissions(&method)?.is_empty(),
            "retain evidence"
        );
        let diagnostic = provider
            .authorization_disposition(&method)
            .ok_or("diagnostic")?;
        assert_eq!(diagnostic.kind, "manual_review");
        assert!(diagnostic.blocks_policy());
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
                    let error = result.err().ok_or("partial streaming policy escaped")?;
                    assert!(
                        matches!(&error, AwsError::UnresolvedAuthorization {service:s,name:n} if s==service && n==name)
                    );
                    let message = error.to_string();
                    assert!(message.contains("entire request"), "{message}");
                    assert!(message.contains("both conditional modes"), "{message}");
                }
            }
        }
    }
    for (service, name) in [
        ("polly", "SynthesizeSpeech"),
        ("bedrock-agentcore", "InvokeAgentRuntime"),
    ] {
        let method = ApiMethod::new(service, name);
        assert!(provider.authorization_disposition(&method).is_none());
        provider.permissions_policy(std::slice::from_ref(&method))?;
        provider.permissions_policy_hcl(&[method])?;
    }
    Ok(())
}

#[test]
fn reviewed_direct_authorization_keeps_exact_scope_without_workflow_dependencies()
-> Result<(), Box<dyn Error>> {
    let provider = AwsProvider::new();
    let evidence: serde_json::Value =
        serde_json::from_str(include_str!("fixtures/streaming-authorization-review.json"))?;
    for case in evidence["unchanged_policies"]
        .as_array()
        .ok_or("policies")?
    {
        let method = ApiMethod::new(
            case["service"].as_str().ok_or("service")?,
            case["operation"].as_str().ok_or("operation")?,
        );
        if let Some(disposition) = provider.authorization_disposition(&method) {
            assert_eq!(method.service(), "bedrock");
            assert_eq!(method.name(), "InvokeModelWithBidirectionalStream");
            assert!(disposition.blocks_policy());
            assert!(
                provider
                    .permissions_policy(std::slice::from_ref(&method))
                    .is_err()
            );
            assert!(
                provider
                    .permissions_policy_hcl(std::slice::from_ref(&method))
                    .is_err()
            );
            continue;
        }
        assert_eq!(
            provider.permissions_policy(std::slice::from_ref(&method))?,
            case["policy"]
        );
        assert_eq!(
            provider.permissions_policy_hcl(std::slice::from_ref(&method))?,
            case["hcl"].as_str().ok_or("hcl")?
        );
        for include in [false, true] {
            assert_eq!(
                provider
                    .review_permissions_policy(std::slice::from_ref(&method), include)?
                    .policy,
                case["policy"]
            );
            assert_eq!(
                provider
                    .review_permissions_policy_hcl(std::slice::from_ref(&method), include)?
                    .policy,
                case["hcl"].as_str().ok_or("hcl")?
            );
        }
    }
    let agentic = ApiMethod::new("bedrock", "AgenticRetrieveStream");
    assert_eq!(
        provider.iam_permissions(&agentic)?,
        ["bedrock:AgenticRetrieveStream", "bedrock:Retrieve"]
    );
    let diagnostic = provider
        .authorization_disposition(&agentic)
        .ok_or("agentic diagnostic")?;
    for missing in evidence["documented_missing_caller_permissions"]
        .as_array()
        .ok_or("missing permissions")?
    {
        let action = missing.as_str().ok_or("action")?;
        assert!(!provider.iam_permissions(&agentic)?.contains(&action));
        assert!(
            diagnostic
                .message
                .contains(action.trim_start_matches("bedrock:"))
        );
    }
    // The exact operation hold must not disable the independently invoked action/API.
    let retrieve = ApiMethod::new("bedrock", "Retrieve");
    assert!(provider.authorization_disposition(&retrieve).is_none());
    provider.permissions_policy(&[retrieve])?;
    Ok(())
}
