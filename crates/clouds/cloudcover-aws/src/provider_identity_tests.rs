use super::*;

#[test]
fn subscription_tag_clients_cannot_borrow_another_clients_authorization() {
    for (packages, service) in [
        (
            [
                "github.com/aws/aws-sdk-go-v2/service/marketplacereporting",
                "@aws-sdk/client-marketplace-reporting",
            ],
            "aws-marketplace",
        ),
        (
            [
                "github.com/aws/aws-sdk-go-v2/service/partnercentralanalytics",
                "@aws-sdk/client-partnercentral-analytics",
            ],
            "partnercentral",
        ),
    ] {
        for name in ["ListTagsForResource", "TagResource", "UntagResource"] {
            for package in packages {
                assert_eq!(catalog_sdk_api_method(package, service, name), None);
                assert_eq!(catalog_sdk_api_method(package, "unrecognized", name), None);
                let (resolved, unresolved) =
                    resolve_sdk_operations(package, [(service, name)].into_iter());
                assert_eq!(resolved, Vec::<ApiMethod>::new());
                assert_eq!(unresolved, [ApiMethod::new(service, name)]);
            }
        }
    }
    // Existing catalog/deployment/account/selling clients retain their generic
    // API contract. This guard does not invent a narrowed IAM action or ARN.
    for (package, service) in [
        (
            "github.com/aws/aws-sdk-go-v2/service/marketplacecatalog",
            "aws-marketplace",
        ),
        ("@aws-sdk/client-marketplace-catalog", "aws-marketplace"),
        ("@aws-sdk/client-marketplace-deployment", "aws-marketplace"),
        (
            "github.com/aws/aws-sdk-go-v2/service/partnercentralselling",
            "partnercentral",
        ),
        ("@aws-sdk/client-partnercentral-selling", "partnercentral"),
    ] {
        for name in ["ListTagsForResource", "TagResource", "UntagResource"] {
            assert_eq!(
                catalog_sdk_api_method(package, service, name),
                Some(ApiMethod::new(service, name))
            );
        }
    }
}

#[test]
fn installed_client_models_keep_their_service_identity() -> Result<(), AwsError> {
    let provider = AwsProvider::new();
    assert_eq!(
        provider.resolve_client_operation("SFN", "StartExecution")?,
        ApiMethod::new("states", "StartExecution")
    );
    for service in ["AppConfigCloudExtension", "appconfigcloudextension"] {
        for operation in ["GetConfiguration", "GetFlag"] {
            assert!(matches!(
                provider.resolve_client_operation(service, operation),
                Err(AwsError::UnknownApiMethod { .. })
            ));
        }
    }
    // A refreshed SAR may publish this alias; it remains independent evidence,
    // and cannot authorize treating a local extension as the legacy client.
    if generated::SDK_METHOD_MAPPINGS.iter().any(|row| {
        sdk_service_identifier(row.sdk_name) == "appconfigcloudextension"
            && row.api_name == "GetConfiguration"
    }) {
        assert_eq!(
            catalog_api_method("AppConfigCloudExtension", "GetConfiguration"),
            Some(ApiMethod::new("appconfig", "GetConfiguration"))
        );
    }
    for (service, operation, canonical) in [
        ("AppConfig", "GetConfiguration", "appconfig"),
        ("AppConfigData", "GetLatestConfiguration", "appconfig"),
    ] {
        assert_eq!(
            provider.resolve_client_operation(service, operation)?,
            ApiMethod::new(canonical, operation)
        );
    }
    assert!(
        provider
            .resolve_client_operation("S3", "CreateUser")
            .is_err()
    );
    Ok(())
}

#[test]
fn cloud_extension_identity_precedes_a_known_signing_name() {
    for package in [
        "github.com/aws/aws-sdk-go-v2/service/appconfigcloudextension",
        "@aws-sdk/client-appconfigcloudextension",
    ] {
        let source = [
            ("appconfig", "GetConfiguration"),
            ("appconfig", "GetFlag"),
            ("appconfigdata", "GetLatestConfiguration"),
            ("appconfig", "StartConfigurationSession"),
        ];
        let (resolved, unresolved) = resolve_sdk_operations(package, source.into_iter());
        assert_eq!(resolved, Vec::<ApiMethod>::new());
        assert_eq!(
            unresolved,
            source
                .into_iter()
                .map(|(service, name)| ApiMethod::new(service, name))
                .collect::<Vec<_>>()
        );
    }
}

#[test]
fn legacy_appconfig_and_appconfig_data_keep_their_identity() {
    for package in [
        "github.com/aws/aws-sdk-go-v2/service/appconfig",
        "github.com/aws/aws-sdk-go/service/appconfig",
        "@aws-sdk/client-appconfig",
    ] {
        assert_eq!(
            catalog_sdk_api_method(package, "appconfig", "GetConfiguration"),
            Some(ApiMethod::new("appconfig", "GetConfiguration"))
        );
    }
    for package in [
        "github.com/aws/aws-sdk-go-v2/service/appconfigdata",
        "@aws-sdk/client-appconfigdata",
    ] {
        for name in ["GetLatestConfiguration", "StartConfigurationSession"] {
            assert_eq!(
                catalog_sdk_api_method(package, "appconfig", name),
                Some(ApiMethod::new("appconfig", name))
            );
        }
    }
}
