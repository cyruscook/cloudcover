use std::error::Error;

use cloudcover_aws::{AwsError, AwsProvider};
use cloudcover_core::{ApiMethod, CloudProvider};

#[test]
fn incomplete_streaming_scope_rejects_the_entire_policy() -> Result<(), Box<dyn Error>> {
    let provider = AwsProvider::new();
    for (service, name) in [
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
