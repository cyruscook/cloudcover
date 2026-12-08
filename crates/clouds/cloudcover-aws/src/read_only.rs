//! Opt-in policy safety check. Never filters permissions from an operation.
use std::collections::BTreeSet;

use cloudcover_core::ApiMethod;

use crate::{AwsError, conditional, fas, generated, policy};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Access {
    Read,
    List,
    Mutating,
    Unknown,
}

/// Failure to establish a strict read-only policy. Existing AWS errors and
/// ordinary policy APIs retain their contract; this is an additive opt-in API.
#[derive(Debug, thiserror::Error)]
pub enum ReadOnlyPolicyError {
    #[error(transparent)]
    Authorization(#[from] AwsError),
    #[error("strict read-only policy rejected {service}:{name}: {reason}. No policy generated")]
    Unverified {
        service: String,
        name: String,
        reason: String,
    },
}

fn rejected(method: &ApiMethod, reason: String) -> ReadOnlyPolicyError {
    ReadOnlyPolicyError::Unverified {
        service: method.service().to_owned(),
        name: method.name().to_owned(),
        reason,
    }
}

fn check_access(
    method: &ApiMethod,
    permission: &str,
    access: Access,
    conditional: bool,
) -> Result<(), ReadOnlyPolicyError> {
    let reason = if conditional {
        "request-dependent authorization has no proven request applicability"
    } else {
        match access {
            Access::Read | Access::List => return Ok(()),
            Access::Mutating => {
                "SAR write, tagging or permissions-management classification is not permitted"
            }
            Access::Unknown => "SAR access classification is incomplete, ambiguous or unrecognized",
        }
    };
    Err(rejected(method, format!("{permission}: {reason}")))
}

pub(crate) fn ensure(methods: &[ApiMethod]) -> Result<(), ReadOnlyPolicyError> {
    let mut pending: BTreeSet<_> = methods.iter().cloned().collect();
    let mut visited = BTreeSet::new();
    let mut coverage = Vec::new();
    while let Some(method) = pending.pop_first() {
        if !visited.insert(method.clone()) {
            continue;
        }
        crate::disposition::ensure_policy_supported(&method)?;
        for action in policy::resolve_direct_actions(&method)? {
            let access = generated::READ_ONLY_ACCESS
                .binary_search_by_key(&action.permission, |row| row.0)
                .map_or(Access::Unknown, |index| {
                    generated::READ_ONLY_ACCESS[index].1
                });
            check_access(
                &method,
                action.permission,
                access,
                conditional::classify(&method, action).is_some(),
            )?;
        }
        if generated::CONTEXT_FREE_OPERATIONS
            .binary_search(&(method.service(), method.name()))
            .is_err()
        {
            return Err(rejected(&method, "explicit context-free operation evidence is unavailable (fallback, unresolved, ambiguous or context-bearing mapping)".to_owned()));
        }
        coverage.push((method.clone(), fas::coverage(&method)?));
        for dependency in fas::dependencies(&method)? {
            for operation in &dependency.rule.downstream_operations {
                pending.insert(ApiMethod::new(
                    &dependency.rule.downstream_service,
                    operation,
                ));
            }
        }
    }
    // Check known grants first so a mutating dependency is not masked by a
    // different operation's missing FAS review. Neither outcome renders output.
    for (method, level) in coverage {
        if level == fas::FasCoverage::Unknown {
            return Err(rejected(&method, "downstream FAS coverage has not been reviewed; read-only authorization cannot be established".to_owned()));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn all_access_and_request_classifications_fail_closed() {
        let method = ApiMethod::new("example", "Read");
        for access in [
            Access::Read,
            Access::List,
            Access::Mutating,
            Access::Unknown,
        ] {
            for conditional in [false, true] {
                let result = check_access(&method, "example:Permission", access, conditional);
                assert_eq!(
                    result.is_ok(),
                    !conditional && matches!(access, Access::Read | Access::List)
                );
            }
        }
    }
}
