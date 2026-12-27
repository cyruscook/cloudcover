use cloudcover_core::ApiMethod;

use crate::{AwsError, generated};

/// A reviewed lifecycle or manual authorization diagnostic.
/// Acknowledgment never means that caller IAM permissions are unnecessary.
#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize)]
pub struct OperationDisposition {
    pub service: &'static str,
    pub operation: &'static str,
    /// `retired`, `deprecated_sdk_api`, or `manual_review`.
    pub kind: &'static str,
    pub message: &'static str,
    pub source: &'static str,
}

impl OperationDisposition {
    /// Whether this diagnostic blocks policy output for the compiled snapshot.
    /// Retained, exactly reviewed Network Firewall mappings remain usable with
    /// deprecation warnings. An absent raw mapping is never revived by a name
    /// match or a generated fallback operation.
    #[must_use]
    pub fn blocks_policy(&self) -> bool {
        self.kind != "deprecated_sdk_api"
            || !generated::REVIEWED_LEGACY_OPERATIONS.contains(&(self.service, self.operation))
    }
}

impl std::fmt::Display for OperationDisposition {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{}:{} ({}): {} Evidence: {}",
            self.service, self.operation, self.kind, self.message, self.source
        )?;
        if self.kind == "deprecated_sdk_api" {
            if self.blocks_policy() {
                f.write_str(" The pinned SAR omits the operation; policy generation is blocked.")?;
            } else {
                f.write_str(" The pinned SAR retains the exact reviewed mapping; historical permissions are preserved with this warning.")?;
            }
        }
        Ok(())
    }
}

pub(crate) fn lookup(method: &ApiMethod) -> Option<&'static OperationDisposition> {
    // A privilege blocker must take precedence over an informational lifecycle warning.
    generated::GLOBAL_SCOPE_AUTHORIZATION_DISPOSITIONS
        .iter()
        .chain(generated::PRIVILEGED_AUTHORIZATION_DISPOSITIONS)
        .chain(STREAMING_SCOPE_REVIEW)
        .chain(INCOMPLETE_OPERATION_AUTHORIZATION)
        .chain(generated::AUTHORIZATION_DISPOSITIONS)
        .find(|d| d.service == method.service() && d.operation == method.name())
        .or_else(|| {
            // Preserve UnknownApiMethod on the historical pin. A newly mapped
            // query is not independently reviewed by accepting a catalog refresh.
            let diagnostic = ASSURANCE_QUERY_REVIEW
                .iter()
                .find(|d| d.service == method.service() && d.operation == method.name())?;
            generated::OPERATIONS
                .iter()
                .any(|operation| {
                    operation.service == method.service() && operation.name == method.name()
                })
                .then_some(diagnostic)
        })
}

// Exact operation holds: request selectors and richer primary authorization evidence
// cannot be represented by the pinned action resources. Evidence is retained;
// conditional opt-in cannot turn incomplete scope into a generated grant.
const STREAMING_SCOPE_REVIEW: &[OperationDisposition] = &[
    OperationDisposition {
        service: "bedrock",
        operation: "AgenticRetrieveStream",
        kind: "manual_review",
        message: "Incomplete agentic retrieval authorization: the pinned operation links only AgenticRetrieveStream and Retrieve, omitting documented caller permissions GetDocumentContent on knowledge-base scope and InvokeModelWithResponseStream. Guardrail, memory, KMS and retrieval-instruction permissions also depend on the request. Review the selected knowledge bases, models and optional features before supplying a separately reviewed policy. Policy generation is blocked for the entire request in both conditional modes; no missing permission or broader resource scope is inferred.",
        source: "https://docs.aws.amazon.com/bedrock/latest/userguide/kb-test-agentic-retrieve.html#required-permissions-for-agentic-retrieval",
    },
    OperationDisposition {
        service: "polly",
        operation: "StartSpeechSynthesisStream",
        kind: "manual_review",
        message: "Incomplete custom-voice authorization: the pinned lexicon-only action resources do not establish voice scope or request-dependent KMS requirements. Review the concrete voice, lexicons and encryption key before supplying a separately reviewed policy. Policy generation is blocked for the entire request in both conditional modes; no voice ARN, KMS permission or wildcard is inferred.",
        source: "https://docs.aws.amazon.com/polly/latest/dg/synthesizing-custom-voices.html",
    },
    OperationDisposition {
        service: "bedrock-agentcore",
        operation: "InvokeHarness",
        kind: "manual_review",
        message: "Incomplete harness authorization: AWS requires InvokeHarness and InvokeAgentRuntime on the harness ARN, whereas the pinned InvokeAgentRuntime resources establish runtime scope only. Review the concrete harness and endpoint before supplying a separately reviewed policy. Policy generation is blocked for the entire request in both conditional modes; no broader resource alternative is inferred.",
        source: "https://docs.aws.amazon.com/bedrock-agentcore/latest/devguide/harness-security.html",
    },
    OperationDisposition {
        service: "bedrock-agentcore",
        operation: "InvokeAgentRuntimeCommand",
        kind: "manual_review",
        message: "Incomplete command authorization: the request can select a runtime or harness and a custom endpoint, but the pinned action resources establish runtime scope only. The analyzer does not retain evidence sufficient to distinguish these scopes. Review the concrete target and endpoint before supplying a separately reviewed policy. Policy generation is blocked for the entire request in both conditional modes; no harness scope or wildcard is inferred.",
        source: "https://docs.aws.amazon.com/bedrock-agentcore/latest/devguide/harness-security.html",
    },
];

const ASSURANCE_QUERY_REVIEW: &[OperationDisposition] = &[
    OperationDisposition {
        service: "assurance",
        operation: "StartResourceActivitiesQuery",
        kind: "manual_review",
        message: "Newly mapped, previously unresolved Assurance query authorization requires separate operation, request and resource review. Policy generation is blocked for the entire request in both conditional modes; a catalog link is evidence, not approval of a grant.",
        source: "https://servicereference.us-east-1.amazonaws.com/v1/assurance/assurance.json",
    },
    OperationDisposition {
        service: "assurance",
        operation: "GetResourceActivitiesQueryResults",
        kind: "manual_review",
        message: "Newly mapped, previously unresolved Assurance query authorization requires separate operation, request and resource review. Policy generation is blocked for the entire request in both conditional modes; a catalog link is evidence, not approval of a grant.",
        source: "https://servicereference.us-east-1.amazonaws.com/v1/assurance/assurance.json",
    },
];

// Action-only service documents can synthesize same-name operations,
// but do not establish their complete authorization. Refreshed operation links
// are evidence, not approval of their applicability or concrete scope. New SDK mappings must not
// turn that incomplete evidence into a usable policy. Keep these exact operations
// blocked until a separately reviewed source change establishes the full mapping;
// neither a future catalog change nor conditional opt-in acknowledges that review.
const BILLING_REVIEW_MESSAGE: &str = "Incomplete operation authorization: the historical action-only SAR does not establish the full requirements for this Payments operation. AWS's operation table also lists aws-portal:ViewPaymentMethods. Policy generation is blocked for the entire request in both conditional modes. Review the operation-level mapping and billing authorization before supplying a separately reviewed policy; no additional billing permission is automatically granted.";
const ASSURANCE_ROLE_REVIEW_MESSAGE: &str = "Unreviewed request-dependent authorization: the Assurance operation record links iam:PassRole with iam:PassedToService=assurance.amazonaws.com, but a catalog link does not establish request applicability. operatorRole and identityStore.config.identityCenterRole (identityStore.identityCenterRole on create) require concrete requested role scope and separate review. SDK request arguments are not retained: explicit, omitted and unresolved role inputs remain unsupported, not permissionless. Policy generation is blocked for the entire request in both conditional modes; no PassRole grant, role ARN template or policy condition is inferred.";
const ASSURANCE_INVITATION_REVIEW_MESSAGE: &str = "Conflicting operation authorization: the Assurance SAR operation record links iam:PassRole with iam:PassedToService=assurance.amazonaws.com, while the AcceptInvitation API and SDK model accept only environmentArn and document iam:CreateServiceLinkedRole. Neither absent role input nor a concrete environment ARN resolves this evidence conflict. Review the service-linked-role requirements and concrete scope before supplying a separately reviewed policy. Policy generation is blocked for the entire request in both conditional modes; no PassRole grant, service-linked-role grant, role ARN template or policy condition is inferred. API evidence: https://docs.aws.amazon.com/assurance/latest/APIReference/API_AcceptInvitation.html";
const INCOMPLETE_OPERATION_AUTHORIZATION: &[OperationDisposition] = &[
    OperationDisposition {
        service: "startups",
        operation: "GetSpendSummary",
        kind: "manual_review",
        message: "Incomplete caller-authorized FAS dependencies: GetSpendSummary uses the caller identity for ce:GetCostAndUsage, ce:GetCostForecast, billing:GetCredits and aws-portal:ViewBilling. These documented requirements are absent from the pinned FAS supplement. The empty SDK input does not select a dependency-free request. Review the complete downstream authorization before supplying a separately reviewed policy. Policy generation is blocked for the entire request in both conditional modes; no additional permissions or conditions are inferred.",
        source: "https://docs.aws.amazon.com/startupadvisor/latest/userguide/security-iam-service-with-iam.html",
    },
    OperationDisposition {
        service: "assurance",
        operation: "AcceptInvitation",
        kind: "manual_review",
        message: ASSURANCE_INVITATION_REVIEW_MESSAGE,
        source: "https://servicereference.us-east-1.amazonaws.com/v1/assurance/assurance.json",
    },
    OperationDisposition {
        service: "assurance",
        operation: "CreateEnvironment",
        kind: "manual_review",
        message: "Unreviewed request-dependent authorization: the Assurance operation record links iam:PassRole with iam:PassedToService=assurance.amazonaws.com and assurance:TagResource. operatorRole, identityStore.identityCenterRole and tags are request inputs; explicit, omitted and unresolved values remain unsupported because SDK request arguments are not retained. The IAM guide also documents service-linked-role requirements. Review concrete requested role scope, tagging applicability and dependent authorization before supplying a separately reviewed policy. Policy generation is blocked for the entire request in both conditional modes; no tags, PassRole grant, service-linked-role grant, role ARN template or policy condition is inferred.",
        source: "https://servicereference.us-east-1.amazonaws.com/v1/assurance/assurance.json",
    },
    OperationDisposition {
        service: "assurance",
        operation: "UpdateEnvironment",
        kind: "manual_review",
        message: ASSURANCE_ROLE_REVIEW_MESSAGE,
        source: "https://servicereference.us-east-1.amazonaws.com/v1/assurance/assurance.json",
    },
    OperationDisposition {
        service: "payments",
        operation: "GetPaymentInstrument",
        kind: "manual_review",
        message: BILLING_REVIEW_MESSAGE,
        source: "https://docs.aws.amazon.com/service-authorization/latest/reference/list_payments.html",
    },
    OperationDisposition {
        service: "payments",
        operation: "ListPaymentInstruments",
        kind: "manual_review",
        message: BILLING_REVIEW_MESSAGE,
        source: "https://docs.aws.amazon.com/service-authorization/latest/reference/list_payments.html",
    },
];

pub(crate) fn ensure_policy_supported(method: &ApiMethod) -> Result<(), AwsError> {
    if let Some(diagnostic) = lookup(method)
        && diagnostic.blocks_policy()
    {
        return Err(AwsError::UnresolvedAuthorization {
            service: method.service().to_owned(),
            name: method.name().to_owned(),
        });
    }
    Ok(())
}

pub(crate) fn unresolved_reason(service: &str, name: &str) -> String {
    if let Some(diagnostic) = lookup(&ApiMethod::new(service, name))
        && diagnostic.blocks_policy()
    {
        return format!(
            "policy generation blocked by reviewed authorization disposition: {diagnostic}"
        );
    }
    let permission = format!("{service}:{name}");
    if let Some(action) = generated::IAM_PERMISSIONS
        .iter()
        .find(|action| action.permission == permission)
    {
        let missing = action
            .resources
            .iter()
            .filter(|resource| resource.arn_formats.is_empty())
            .map(|resource| resource.name)
            .collect::<Vec<_>>();
        if !missing.is_empty() {
            return format!(
                "IAM action {permission} has incomplete resource scope: missing or empty ARN formats for [{}]. Review the pinned SAR resource definitions and references before retrying; policy generation is blocked without wildcard or partial grants.",
                missing.join(", ")
            );
        }
    }
    "the catalog does not establish caller IAM permission requirements".to_owned()
}
