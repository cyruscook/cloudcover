use cloudcover_aws::AwsProvider;
use cloudcover_core::ApiMethod;

#[test]
fn reviewed_read_list_operations_preserve_the_entire_ordinary_policy()
-> Result<(), Box<dyn std::error::Error>> {
    let p = AwsProvider::new();
    let methods = [
        ApiMethod::new("secretsmanager", "DescribeSecret"),
        ApiMethod::new("secretsmanager", "ListSecrets"),
    ];
    for include in [false, true] {
        let json = p.review_read_only_permissions_policy(&methods, include)?;
        assert_eq!(
            json.policy,
            p.review_permissions_policy(&methods, include)?.policy
        );
        let hcl = p.review_read_only_permissions_policy_hcl(&methods, include)?;
        assert_eq!(
            hcl.policy,
            p.review_permissions_policy_hcl(&methods, include)?.policy
        );
        let parsed: hcl::Body = hcl::from_str(&hcl.policy)?;
        assert_ne!(parsed.0, Vec::<hcl::Structure>::new());
        assert_eq!(
            json.conditional_permissions,
            Vec::<cloudcover_aws::ConditionalPermission>::new()
        );
    }
    Ok(())
}

#[test]
fn direct_conditional_and_downstream_mutations_and_unknown_coverage_reject_both_formats()
-> Result<(), Box<dyn std::error::Error>> {
    let p = AwsProvider::new();
    for (service, name, reason) in [
        ("dynamodb", "DescribeTable", "dynamodb:ReplicateSettings"),
        ("iam", "AttachRolePolicy", "SAR write"),
        ("iam", "TagRole", "SAR write"),
        ("appstream", "CreateFleet", "SAR write"),
        ("s3", "GetObject", "kms:Decrypt"),
        ("iam", "GetRole", "downstream FAS coverage"),
        ("missing", "UnknownOperation", "unknown AWS API method"),
    ] {
        for include in [false, true] {
            let methods = [
                ApiMethod::new("secretsmanager", "DescribeSecret"),
                ApiMethod::new(service, name),
            ];
            let json = p
                .review_read_only_permissions_policy(&methods, include)
                .err()
                .ok_or("expected strict rejection")?
                .to_string();
            let hcl = p
                .review_read_only_permissions_policy_hcl(&methods, include)
                .err()
                .ok_or("expected strict rejection")?
                .to_string();
            assert_eq!(json, hcl);
            assert!(json.contains(reason), "{service}:{name}: {json}");
        }
    }
    Ok(())
}
