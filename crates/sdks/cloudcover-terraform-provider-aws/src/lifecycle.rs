//! Reviewed lifecycle applicability, separate from absence in the raw call map.
//! No API/IAM tuple is fabricated. Unlisted versions/entrypoints remain unknown.
use crate::{TerraformProviderAwsMappingsLookup, sdk_method_mappings};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct LifecycleInapplicability {
    pub reason: &'static str,
    pub source: &'static str,
    pub source_sha256: &'static str,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ReviewedLifecycleApplicability {
    NotApplicable(&'static LifecycleInapplicability),
    /// A reviewed rule exists, but the bundled callback evidence disagrees.
    Unverified,
}

const REASON: &str = "The provider registers create/read/delete only and both role and policy_arn are ForceNew. There is no in-place update handler; changes require replacement (create/delete).";
const SOURCE_HASH: &str = "08547f76e59cc71c3a2e55b82db3f7569edd9ec9b4e61c782c46629fd83c4ea8";
const V673: LifecycleInapplicability = LifecycleInapplicability {
    reason: REASON,
    source: "https://github.com/hashicorp/terraform-provider-aws/blob/22e15d8b32e0c8bac1378a058b6d087c0191c1da/internal/service/iam/role_policy_attachment.go",
    source_sha256: SOURCE_HASH,
};
const V674: LifecycleInapplicability = LifecycleInapplicability {
    reason: REASON,
    source: "https://github.com/hashicorp/terraform-provider-aws/blob/37a03ed2ae866e067de31f8288c039ab53e132f1/internal/service/iam/role_policy_attachment.go",
    source_sha256: SOURCE_HASH,
};

type Callback<'a> = (&'a str, Vec<(&'a str, &'a str)>);

/// Returns reviewed evidence only for the exact supported version/entrypoint.
/// `None` is not proof of inapplicability: callers must still require a mapping.
/// `Unverified` must reject the request, including if an unexpected update row
/// appears. Provider-schema JSON alone does not establish callback absence.
#[must_use]
pub fn reviewed_lifecycle_applicability(
    version: &str,
    kind: &str,
    type_name: &str,
    action: &str,
) -> Option<ReviewedLifecycleApplicability> {
    if (kind, type_name, action) != ("resource", "aws_iam_role_policy_attachment", "update") {
        return None;
    }
    let evidence = match version {
        "6.73.0" => &V673,
        "6.74.0" => &V674,
        // Source equality in 6.75 does not admit its withheld data snapshot.
        _ => return None,
    };
    let TerraformProviderAwsMappingsLookup::Supported(rows) = sdk_method_mappings(version) else {
        return Some(ReviewedLifecycleApplicability::Unverified);
    };
    let callbacks = rows
        .filter(|row| row.kind == kind && row.type_name == type_name)
        .map(|row| {
            (
                row.action,
                row.api_methods.map(|api| (api.service, api.name)).collect(),
            )
        })
        .collect();
    Some(if reviewed_callbacks(callbacks) {
        ReviewedLifecycleApplicability::NotApplicable(evidence)
    } else {
        ReviewedLifecycleApplicability::Unverified
    })
}

fn reviewed_callbacks(mut rows: Vec<Callback<'_>>) -> bool {
    rows.sort_unstable_by_key(|row| row.0);
    for (_, apis) in &mut rows {
        apis.sort_unstable();
    }
    rows == [
        (
            "create",
            vec![
                ("iam", "AttachRolePolicy"),
                ("iam", "ListAttachedRolePolicies"),
            ],
        ),
        ("delete", vec![("iam", "DetachRolePolicy")]),
        ("read", vec![("iam", "ListAttachedRolePolicies")]),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    fn reviewed() -> Vec<Callback<'static>> {
        vec![
            (
                "create",
                vec![
                    ("iam", "AttachRolePolicy"),
                    ("iam", "ListAttachedRolePolicies"),
                ],
            ),
            ("read", vec![("iam", "ListAttachedRolePolicies")]),
            ("delete", vec![("iam", "DetachRolePolicy")]),
        ]
    }
    #[test]
    fn only_exact_supported_versions_and_resource_update_have_reviewed_absence() {
        for version in ["6.73.0", "6.74.0"] {
            assert!(matches!(
                reviewed_lifecycle_applicability(
                    version,
                    "resource",
                    "aws_iam_role_policy_attachment",
                    "update"
                ),
                Some(ReviewedLifecycleApplicability::NotApplicable(_))
            ));
        }
        for version in ["6.72.0", "6.73.1", "6.75.0", "6.76.0", "06.74.0"] {
            assert_eq!(
                reviewed_lifecycle_applicability(
                    version,
                    "resource",
                    "aws_iam_role_policy_attachment",
                    "update"
                ),
                None
            );
        }
        for (kind, name, action) in [
            ("list_resource", "aws_iam_role_policy_attachment", "update"),
            ("resource", "aws_iam_user_policy_attachment", "update"),
            ("resource", "aws_iam_role_policy_attachment", "delete"),
        ] {
            assert_eq!(
                reviewed_lifecycle_applicability("6.74.0", kind, name, action),
                None
            );
        }
        assert!(matches!(
            sdk_method_mappings("6.75.0"),
            TerraformProviderAwsMappingsLookup::Unknown
        ));
    }
    #[test]
    fn changed_missing_ambiguous_or_added_callbacks_fail_closed() {
        assert!(reviewed_callbacks(reviewed()));
        let mut reordered = reviewed();
        reordered.reverse();
        reordered[2].1.reverse();
        assert!(reviewed_callbacks(reordered));
        let mut missing = reviewed();
        missing.pop();
        assert!(!reviewed_callbacks(missing));
        let mut duplicate = reviewed();
        duplicate.push(duplicate[0].clone());
        assert!(!reviewed_callbacks(duplicate));
        for apis in [vec![], vec![("iam", "AttachRolePolicy")]] {
            let mut update = reviewed();
            update.push(("update", apis));
            assert!(!reviewed_callbacks(update));
        }
        for api in [
            ("iam", "TagRole"),
            ("other", "AttachRolePolicy"),
            ("iam", "AttachRolePolicy"),
        ] {
            let mut changed = reviewed();
            changed[0].1.push(api);
            assert!(!reviewed_callbacks(changed));
        }
    }
}
