use std::{
    collections::{BTreeMap, BTreeSet},
    ffi::OsString,
    fmt::Write as _,
    path::Path,
};

use cloudcover_aws::AwsProvider;
use cloudcover_core::{
    ApiMethod, CloudProvider, GoMethodReference, Language, MethodReference, ResolvedSdk, Sdk,
    SdkMethodMapping, TerraformMethodReference,
};
use cloudcover_terraform::TerraformLifecycle;

use crate::error::CliError;

#[derive(Default)]
struct PolicyInput {
    methods: Vec<ApiMethod>,
    // True only if every selected origin of this operation proves omission.
    gateway_template_omitted: BTreeMap<ApiMethod, bool>,
}

fn gateway_template_link(diagnostic: &cloudcover_aws::ConditionalPermission) -> bool {
    diagnostic.service == "bedrock-agentcore"
        && matches!(diagnostic.operation, "CreateGateway" | "UpdateGateway")
        && diagnostic.permission == "iam:PassWorkloadIdentityTemplate"
}

impl PolicyInput {
    fn proves_template_omission(&self, diagnostic: &cloudcover_aws::ConditionalPermission) -> bool {
        self.gateway_template_omitted
            .get(&ApiMethod::new(diagnostic.service, diagnostic.operation))
            == Some(&true)
    }

    fn validate_request_evidence(
        &self,
        diagnostics: &[cloudcover_aws::ConditionalPermission],
    ) -> Result<(), CliError> {
        for diagnostic in diagnostics.iter().filter(|d| gateway_template_link(d)) {
            if !self.proves_template_omission(diagnostic) {
                return Err(CliError::Runtime(format!(
                    "unsupported request evidence for {}:{}: workloadIdentityTemplateArn omission is not proven; absent, concrete and unresolved SDK arguments are not distinguished by this analyzer. No policy was emitted. {} Source: {}",
                    diagnostic.service,
                    diagnostic.operation,
                    diagnostic.manual_step.unwrap_or(diagnostic.applicability),
                    diagnostic.source
                )));
            }
        }
        Ok(())
    }
}

pub(crate) fn build_policy(
    path: OsString,
    language: Language,
    include_conditional: bool,
    lifecycle: &[TerraformLifecycle],
) -> Result<serde_json::Value, CliError> {
    let input = build_policy_input(path, language, lifecycle)?;
    let api_methods = &input.methods;
    report_fas_coverage(api_methods)?;
    let review = AwsProvider::new()
        .review_permissions_policy(api_methods, include_conditional)
        .map_err(|error| CliError::Runtime(error.to_string()))?;
    input.validate_request_evidence(&review.conditional_permissions)?;
    report_legacy_dispositions(api_methods);
    report_conditional(&review.conditional_permissions, include_conditional, &input);
    Ok(review.policy)
}

pub(crate) fn build_terraform_policy(
    path: OsString,
    language: Language,
    include_conditional: bool,
    lifecycle: &[TerraformLifecycle],
) -> Result<String, CliError> {
    let input = build_policy_input(path, language, lifecycle)?;
    let api_methods = &input.methods;
    report_fas_coverage(api_methods)?;
    let review = AwsProvider::new()
        .review_permissions_policy_hcl(api_methods, include_conditional)
        .map_err(|error| CliError::Runtime(error.to_string()))?;
    input.validate_request_evidence(&review.conditional_permissions)?;
    report_legacy_dispositions(api_methods);
    report_conditional(&review.conditional_permissions, include_conditional, &input);
    Ok(review.policy)
}

fn legacy_dispositions(
    methods: &[ApiMethod],
) -> Vec<&'static cloudcover_aws::OperationDisposition> {
    let mut diagnostics: Vec<_> = methods
        .iter()
        .filter_map(|method| AwsProvider::new().authorization_disposition(method))
        .filter(|diagnostic| !diagnostic.blocks_policy())
        .collect();
    diagnostics.sort_unstable_by_key(|d| (d.service, d.operation));
    diagnostics.dedup();
    diagnostics
}

fn report_legacy_dispositions(methods: &[ApiMethod]) {
    for diagnostic in legacy_dispositions(methods) {
        eprintln!("Deprecated API: {diagnostic}");
    }
}

fn report_conditional(
    diagnostics: &[cloudcover_aws::ConditionalPermission],
    included: bool,
    input: &PolicyInput,
) {
    for diagnostic in diagnostics {
        if gateway_template_link(diagnostic) && input.proves_template_omission(diagnostic) {
            eprintln!(
                "Conditional authorization: {}:{} -> {} not applicable: the exact reviewed Terraform provider entrypoint omits workloadIdentityTemplateArn; not rendered. Source: {} (reviewed {}).",
                diagnostic.service,
                diagnostic.operation,
                diagnostic.permission,
                diagnostic.source,
                diagnostic.reviewed
            );
            continue;
        }
        let disposition = if diagnostic.manual_step.is_some() {
            "manual grant required; not rendered"
        } else if included {
            "included by explicit opt-in"
        } else {
            "excluded from ordinary grants"
        };
        if let Some(step) = diagnostic.manual_step {
            eprintln!("Manual authorization: {step}");
        }
        eprintln!(
            "Conditional authorization: {}:{} -> {} {disposition}. {} Review request applicability and resource scopes; --include-conditional includes eligible links; manual-only grants remain diagnostics. Source: {} (reviewed {}).",
            diagnostic.service,
            diagnostic.operation,
            diagnostic.permission,
            diagnostic.applicability,
            diagnostic.source,
            diagnostic.reviewed
        );
    }
}

fn report_fas_coverage(methods: &[ApiMethod]) -> Result<(), CliError> {
    if methods
        .iter()
        .any(|method| method.service() == "s3" && method.name() == "CreateSession")
    {
        eprintln!(
            "S3 Express: this conservative policy includes s3express:CreateSession. Go SDK helper calls can be conditional; ordinary general-purpose GetObject does not require this grant. Bucket, endpoint and session mode are not inferred. Review directory-bucket/access-point resource placeholders and session scope before use. Sources: https://docs.aws.amazon.com/AmazonS3/latest/API/API_CreateSession.html"
        );
    }
    let provider = AwsProvider::new();
    let mut possible = 0;
    let mut unknown = 0;
    for method in methods {
        match provider
            .fas_coverage(method)
            .map_err(|error| CliError::Runtime(error.to_string()))?
        {
            cloudcover_aws::fas::FasCoverage::DocumentedDependencies => possible += 1,
            cloudcover_aws::fas::FasCoverage::Unknown => unknown += 1,
            cloudcover_aws::fas::FasCoverage::ReviewedNoDependencies => {}
        }
    }
    if possible > 0 {
        eprintln!(
            "FAS: included possible downstream requirements for {possible} operations. Review applicability and replace key/Region resource placeholders. Sources: https://github.com/cyruscook/cloudcover/blob/main/crates/clouds/cloudcover-aws/data/fas.json"
        );
    }
    if unknown > 0 {
        eprintln!(
            "FAS: supplement coverage is unknown for {unknown} operations; generated policies may need additional downstream permissions."
        );
    }
    Ok(())
}

fn build_policy_input(
    path: OsString,
    language: Language,
    lifecycle: &[TerraformLifecycle],
) -> Result<PolicyInput, CliError> {
    if language == Language::Terraform {
        return build_terraform_policy_input(&path, lifecycle);
    }
    Ok(PolicyInput {
        methods: build_api_methods(path, language, lifecycle)?,
        ..PolicyInput::default()
    })
}

fn build_api_methods(
    path: OsString,
    language: Language,
    lifecycle: &[TerraformLifecycle],
) -> Result<Vec<ApiMethod>, CliError> {
    match language {
        Language::Go => build_go_api_methods(path),
        Language::Terraform => Ok(build_terraform_policy_input(&path, lifecycle)?.methods),
        Language::JavaScript | Language::TypeScript => {
            build_javascript_api_methods(&path, language)
        }
        Language::Python => {
            let analysis = cloudcover::python::analyze_dir(&path).map_err(|error| {
                CliError::Runtime(format!("failed to analyze Python code: {error}"))
            })?;
            if !analysis.diagnostics().is_empty() {
                let diagnostics = analysis
                    .diagnostics()
                    .iter()
                    .map(ToString::to_string)
                    .collect::<Vec<_>>()
                    .join("\n");
                return Err(CliError::Runtime(format!(
                    "failed to analyze Python code:\n{diagnostics}"
                )));
            }
            resolve_client_operations(
                analysis
                    .calls()
                    .iter()
                    .map(|call| (call.candidate(), call.path(), call.line(), call.column())),
            )
        }
        Language::Ruby => {
            let analysis = cloudcover::ruby::analyze_dir(&path).map_err(|error| {
                CliError::Runtime(format!("failed to analyze Ruby code: {error}"))
            })?;
            resolve_client_operations(
                analysis
                    .calls()
                    .iter()
                    .map(|call| (call.candidate(), call.path(), call.line(), call.column())),
            )
        }
    }
}

fn resolve_client_operations<'a>(
    calls: impl IntoIterator<Item = (&'a ApiMethod, &'a Path, usize, usize)>,
) -> Result<Vec<ApiMethod>, CliError> {
    let provider = AwsProvider::new();
    let mut api_methods = BTreeSet::new();
    for (candidate, path, line, column) in calls {
        let method = provider
            .resolve_client_operation(candidate.service(), candidate.name())
            .map_err(|error| {
                CliError::Runtime(format!("{}:{line}:{column}: {error}", path.display()))
            })?;
        api_methods.insert(method);
    }
    Ok(api_methods.into_iter().collect())
}

fn build_go_api_methods(path: OsString) -> Result<Vec<ApiMethod>, CliError> {
    let provider = AwsProvider::new();
    let analysis = cloudcover_go::analyze_dir(path)
        .map_err(|error| CliError::Runtime(format!("failed to analyze Go code: {error}")))?;
    let mut methods_by_sdk = BTreeMap::<(String, Option<String>, String), SdkMethodMapping>::new();
    for sdk_name in ["aws-sdk-go-v2", "aws-sdk-go-v1"] {
        let resolved_sdk = ResolvedSdk::new(Sdk::new(sdk_name, Language::Go))
            .with_modules(analysis.modules().iter().cloned());
        for mapping in provider
            .sdk_method_mappings(&resolved_sdk)
            .map_err(|error| CliError::Runtime(error.to_string()))?
        {
            let MethodReference::Go(go_method) = mapping.method() else {
                continue;
            };
            methods_by_sdk.insert(go_method_key(go_method), mapping);
        }
    }

    let mut api_methods = BTreeSet::new();
    for go_method in analysis.methods() {
        if let Some(mapping) = methods_by_sdk.get(&go_method_key(go_method)) {
            api_methods.extend(complete_api_methods(mapping)?.iter().cloned());
        }
    }
    Ok(api_methods.into_iter().collect())
}

fn terraform_omits_gateway_template(
    version: &str,
    method: &TerraformMethodReference,
    api: &ApiMethod,
) -> bool {
    // Exact reviewed schema and request construction, not a version range.
    // Each has computed workload_identity_details only; Create/Update expand
    // a model without WorkloadIdentityTemplateArn. See docs/gateway-template-review.md.
    matches!(version, "6.54.0" | "6.64.0" | "6.74.0")
        && method.kind() == "resource"
        && method.type_name() == "aws_bedrockagentcore_gateway"
        && api.service() == "bedrock-agentcore"
        && matches!(
            (method.action(), api.name()),
            ("create", "CreateGateway") | ("update", "UpdateGateway")
        )
}

fn build_terraform_policy_input(
    path: &OsString,
    lifecycle: &[TerraformLifecycle],
) -> Result<PolicyInput, CliError> {
    let provider = AwsProvider::new();
    let analysis = cloudcover_terraform::analyze_dir(path)
        .map_err(|error| CliError::Runtime(format!("failed to analyze Terraform code: {error}")))?;
    let sdk = Sdk::new("terraform-provider-aws", Language::Terraform)
        .with_version(analysis.provider_version());
    let resolved_sdk = ResolvedSdk::new(sdk);
    let mut methods_by_reference = BTreeMap::<(String, String, String), SdkMethodMapping>::new();
    for mapping in provider
        .sdk_method_mappings(&resolved_sdk)
        .map_err(|error| CliError::Runtime(error.to_string()))?
    {
        let MethodReference::Terraform(terraform_method) = mapping.method() else {
            continue;
        };
        methods_by_reference.insert(terraform_method_key(terraform_method), mapping);
    }

    let mut api_methods = BTreeSet::new();
    let mut gateway_template_omitted = BTreeMap::new();
    for method in analysis.methods_for_lifecycle(lifecycle) {
        let key = terraform_method_key(method);
        let Some(mapped_methods) = methods_by_reference.get(&key) else {
            return Err(CliError::Runtime(format!(
                "Terraform reference is not mapped by AWS provider data: {} {} {}",
                method.kind(),
                method.type_name(),
                method.action()
            )));
        };
        for api in complete_api_methods(mapped_methods)? {
            let omitted =
                terraform_omits_gateway_template(analysis.provider_version(), method, api);
            gateway_template_omitted
                .entry(api.clone())
                .and_modify(|all: &mut bool| *all &= omitted)
                .or_insert(omitted);
            api_methods.insert(api.clone());
        }
    }
    Ok(PolicyInput {
        methods: api_methods.into_iter().collect(),
        gateway_template_omitted,
    })
}

fn go_method_key(method: &GoMethodReference) -> (String, Option<String>, String) {
    (
        method.package().to_owned(),
        method.receiver().map(str::to_owned),
        method.name().to_owned(),
    )
}

fn terraform_method_key(method: &TerraformMethodReference) -> (String, String, String) {
    (
        method.kind().to_owned(),
        method.type_name().to_owned(),
        method.action().to_owned(),
    )
}

fn build_javascript_api_methods(
    path: &OsString,
    language: Language,
) -> Result<Vec<ApiMethod>, CliError> {
    let analysis = cloudcover_javascript::analyze_dir(path).map_err(|error| {
        CliError::Runtime(format!(
            "failed to analyze JavaScript/TypeScript code: {error}"
        ))
    })?;
    let resolved_sdk = ResolvedSdk::new(Sdk::new("aws-sdk-js-v3", language))
        .with_modules(analysis.modules().iter().cloned());
    let mappings = AwsProvider::new()
        .sdk_method_mappings(&resolved_sdk)
        .map_err(|error| CliError::Runtime(error.to_string()))?;
    let mut methods_by_reference = BTreeMap::new();
    for mapping in &mappings {
        if let MethodReference::JavaScript(method) = mapping.method() {
            methods_by_reference.insert(method, mapping);
        }
    }
    let mut api_methods = BTreeSet::new();
    for method in analysis.methods() {
        let mapped_methods = methods_by_reference.get(method).ok_or_else(|| {
            CliError::Runtime(format!(
                "AWS SDK for JavaScript v3 reference is not mapped: {} {}{}",
                method.package(),
                method
                    .receiver()
                    .map_or(String::new(), |receiver| format!("{receiver}.")),
                method.name(),
            ))
        })?;
        api_methods.extend(complete_api_methods(mapped_methods)?.iter().cloned());
    }
    Ok(api_methods.into_iter().collect())
}

fn complete_api_methods(mapping: &SdkMethodMapping) -> Result<&[ApiMethod], CliError> {
    if !mapping.is_complete() {
        let mut message = format!(
            "incomplete AWS catalog mapping for {:?}: unresolved operations {:?}",
            mapping.method(),
            mapping.unresolved_api_methods()
        );
        for diagnostic in mapping
            .unresolved_api_methods()
            .iter()
            .filter_map(|method| AwsProvider::new().authorization_disposition(method))
        {
            write!(message, " Reviewed authorization: {diagnostic}").map_err(|_| {
                CliError::Runtime("could not format reviewed authorization diagnostic".into())
            })?;
        }
        return Err(CliError::Runtime(message));
    }
    Ok(mapping.api_methods())
}

#[cfg(test)]
mod coverage_tests {
    use super::*;

    #[test]
    fn template_omission_is_exact_and_unknown_origins_cannot_be_hidden() {
        let create = ApiMethod::new("bedrock-agentcore", "CreateGateway");
        let reference =
            TerraformMethodReference::new("resource", "aws_bedrockagentcore_gateway", "create");
        for version in ["6.54.0", "6.64.0", "6.74.0"] {
            assert!(terraform_omits_gateway_template(
                version, &reference, &create
            ));
        }
        for version in ["6.54.1", "6.64.1", "6.75.0", "", "v6.74.0"] {
            assert!(!terraform_omits_gateway_template(
                version, &reference, &create
            ));
        }
        for (kind, type_name, action) in [
            ("data", "aws_bedrockagentcore_gateway", "create"),
            ("resource", "other", "create"),
            ("resource", "aws_bedrockagentcore_gateway", "update"),
            ("resource", "aws_bedrockagentcore_gateway", "read"),
        ] {
            assert!(!terraform_omits_gateway_template(
                "6.74.0",
                &TerraformMethodReference::new(kind, type_name, action),
                &create
            ));
        }
        let diagnostic = cloudcover_aws::ConditionalPermission {
            service: "bedrock-agentcore",
            operation: "CreateGateway",
            permission: "iam:PassWorkloadIdentityTemplate",
            applicability: "test",
            source: "test",
            reviewed: "test",
            passed_to_service: Some("bedrock-agentcore.amazonaws.com"),
            manual_step: Some("manual only"),
        };
        let mut input = PolicyInput::default();
        assert!(
            input
                .validate_request_evidence(std::slice::from_ref(&diagnostic))
                .is_err()
        );
        input.gateway_template_omitted.insert(create.clone(), true);
        assert!(
            input
                .validate_request_evidence(std::slice::from_ref(&diagnostic))
                .is_ok()
        );
        input.gateway_template_omitted.insert(create, false);
        assert!(input.validate_request_evidence(&[diagnostic]).is_err());
        assert!(input.validate_request_evidence(&[]).is_ok());
    }

    #[test]
    fn removed_legacy_operation_reports_disposition_without_partial_success()
    -> Result<(), Box<dyn std::error::Error>> {
        let mapping = SdkMethodMapping::new(
            Sdk::new("test", Language::Go),
            MethodReference::Go(GoMethodReference::new("pkg", Some("Client".into()), "Call")),
            vec![ApiMethod::new("s3", "GetObject")],
        )
        .with_unresolved_api_methods(vec![ApiMethod::new("network-firewall", "CreateProxy")]);
        let Err(CliError::Runtime(error)) = complete_api_methods(&mapping) else {
            return Err("unexpected partial success or non-runtime error".into());
        };
        assert!(error.contains("incomplete AWS catalog mapping"));
        assert!(error.contains("deprecated_sdk_api"));
        assert!(error.contains("not evidence of endpoint shutdown"));
        Ok(())
    }

    #[test]
    fn retained_legacy_diagnostics_are_visible_and_deduplicated()
    -> Result<(), Box<dyn std::error::Error>> {
        let legacy = ApiMethod::new("network-firewall", "CreateProxy");
        let diagnostic = AwsProvider::new()
            .authorization_disposition(&legacy)
            .ok_or("diagnostic")?;
        let found = legacy_dispositions(&[
            legacy.clone(),
            legacy,
            ApiMethod::new("inspector", "RegisterCrossAccountAccessRole"),
            ApiMethod::new("cloudwatch", "CreateAlert"),
            ApiMethod::new("s3", "GetObject"),
        ]);
        if diagnostic.blocks_policy() {
            assert_eq!(found, [] as [&cloudcover_aws::OperationDisposition; 0]);
        } else {
            assert_eq!(found, [diagnostic]);
            assert!(
                found[0]
                    .to_string()
                    .contains("historical permissions are preserved")
            );
        }
        Ok(())
    }

    #[test]
    fn requested_partial_mapping_fails_but_known_no_calls_succeeds() {
        let mapping = SdkMethodMapping::new(
            Sdk::new("test", Language::Go),
            MethodReference::Go(GoMethodReference::new("pkg", Some("Client".into()), "Call")),
            vec![ApiMethod::new("s3", "GetObject")],
        )
        .with_unresolved_api_methods(vec![ApiMethod::new("unknown", "Missing")]);
        assert!(complete_api_methods(&mapping).is_err());
        let no_calls =
            SdkMethodMapping::new(mapping.sdk().clone(), mapping.method().clone(), vec![]);
        assert!(complete_api_methods(&no_calls).is_ok());
    }
}
