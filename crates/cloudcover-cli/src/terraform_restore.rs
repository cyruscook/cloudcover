//! Terraform's current analysis retains type/lifecycle, not restore inputs.
//! Keep this hold before origin is lost by flattening SDK mappings into API
//! methods. Independent SDK/API policy generation has a different contract.

use cloudcover_core::{Language, SdkMethodMapping, TerraformMethodReference};
use serde_json::Value;

use crate::error::CliError;

const RESTORE: &str = "timestream-influxdb:RestoreFromDbBackup";
const MANUAL: &str = "Terraform InfluxDB create/restore authorization requires manual review; no policy was generated. The analyzer cannot distinguish ordinary create from restore or establish the required NEW_RESOURCE mode restriction. --include-conditional does not override this hold. Select lifecycles excluding create only to export those separate operations, with their existing coverage limitations. Author create/restore permissions separately: an actual restore must use restore_mode = NEW_RESOURCE and a concrete backup ARN with an enforced StringEquals timestream-influxdb:RestoreMode = NEW_RESOURCE condition. Reference mappings are API evidence, not a reviewed create/restore policy. See docs/terraform-675-source-review.md.";

fn held() -> CliError {
    CliError::Runtime(MANUAL.to_owned())
}

pub(crate) fn check_entry(
    version: &str,
    reference: &TerraformMethodReference,
    mapping: &SdkMethodMapping,
) -> Result<(), CliError> {
    // Hold the exact newly affected entries even if their API evidence becomes
    // incomplete. Older profiles contain no restore call and retain behavior.
    let new_entry = version == "6.75.0"
        && reference.kind() == "resource"
        && reference.action() == "create"
        && matches!(
            reference.type_name(),
            "aws_timestreaminfluxdb_db_cluster" | "aws_timestreaminfluxdb_db_instance"
        );
    let restore = mapping
        .api_methods()
        .iter()
        .chain(mapping.unresolved_api_methods())
        .any(|api| api.service() == "timestream-influxdb" && api.name() == "RestoreFromDbBackup");
    if new_entry || restore {
        return Err(held());
    }
    Ok(())
}

pub(crate) fn check_rendered_policy(language: Language, policy: &Value) -> Result<(), CliError> {
    if language != Language::Terraform {
        return Ok(());
    }
    let statements = policy["Statement"].as_array().ok_or_else(held)?;
    for statement in statements {
        match &statement["Action"] {
            Value::String(action) => check_action(action)?,
            Value::Array(actions) => {
                for action in actions {
                    check_action(action.as_str().ok_or_else(held)?)?;
                }
            }
            _ => return Err(held()),
        }
    }
    Ok(())
}

fn check_action(action: &str) -> Result<(), CliError> {
    let wildcard = action.contains('*') || action.contains('?');
    let possibly_restore_service = action.split_once(':').is_none_or(|(service, _)| {
        service.eq_ignore_ascii_case("timestream-influxdb")
            || service.contains('*')
            || service.contains('?')
    });
    if action.eq_ignore_ascii_case(RESTORE) || (wildcard && possibly_restore_service) {
        return Err(held());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use cloudcover_core::{ApiMethod, MethodReference, Sdk};
    use serde_json::json;

    fn mapping(reference: &TerraformMethodReference, api: Vec<ApiMethod>) -> SdkMethodMapping {
        SdkMethodMapping::new(
            Sdk::new("terraform-provider-aws", Language::Terraform),
            MethodReference::Terraform(reference.clone()),
            api,
        )
    }

    #[test]
    fn exact_new_entries_stay_held_if_restore_evidence_disappears() {
        for name in [
            "aws_timestreaminfluxdb_db_cluster",
            "aws_timestreaminfluxdb_db_instance",
        ] {
            let reference = TerraformMethodReference::new("resource", name, "create");
            let empty = mapping(&reference, vec![]);
            assert!(check_entry("6.75.0", &reference, &empty).is_err());
            assert!(check_entry("6.74.0", &reference, &empty).is_ok());
        }
    }

    #[test]
    fn any_terraform_restore_source_is_held_before_flattening() {
        let reference = TerraformMethodReference::new("resource", "future_resource", "update");
        let restore = ApiMethod::new("timestream-influxdb", "RestoreFromDbBackup");
        let resolved = mapping(&reference, vec![restore.clone()]);
        let unresolved = mapping(&reference, vec![]).with_unresolved_api_methods(vec![restore]);
        assert!(check_entry("future", &reference, &resolved).is_err());
        assert!(check_entry("future", &reference, &unresolved).is_err());
        assert!(check_entry("6.75.0", &reference, &mapping(&reference, vec![])).is_ok());
    }

    #[test]
    fn rendered_carriers_mixed_actions_and_ambiguous_shapes_cannot_escape() {
        for policy in [
            json!({"Statement":[{"Action": RESTORE}]}),
            json!({"Statement":[{"Action":["s3:GetObject",RESTORE]}]}),
            // A condition alone cannot establish request applicability. The
            // current model supports no automatic Terraform restore grant.
            json!({"Statement":[{"Action":[RESTORE],"Condition":{"StringEquals":{"timestream-influxdb:RestoreMode":"NEW_RESOURCE"}}}]}),
            json!({"Statement":[{"Action":["timestream-influxdb:Restore*"]}]}),
            json!({"Statement":[{"Action":["TIMESTREAM-INFLUXDB:restorefromdbbackup"]}]}),
            json!({"Statement":[{"Action":["timestream-*:Restore*"]}]}),
            json!({"Statement":[{"Action":["*"]}]}),
            json!({"Statement":[{"Action":[42]}]}),
            json!({"Statement":[{}]}),
            json!({}),
        ] {
            assert!(check_rendered_policy(Language::Terraform, &policy).is_err());
        }
        assert!(check_rendered_policy(Language::Terraform, &json!({"Statement":[]})).is_ok());
        assert!(
            check_rendered_policy(
                Language::Terraform,
                &json!({"Statement":[{"Action":["s3:GetObject"]}]})
            )
            .is_ok()
        );
        assert!(
            check_rendered_policy(
                Language::Terraform,
                &json!({"Statement":[{"Action":["s3:*"]}]})
            )
            .is_ok()
        );
    }

    #[test]
    fn independent_sdk_languages_keep_their_existing_contract() {
        let policy = json!({"Statement":[{"Action":[RESTORE]}]});
        for language in [
            Language::Go,
            Language::JavaScript,
            Language::TypeScript,
            Language::Python,
            Language::Ruby,
        ] {
            assert!(check_rendered_policy(language, &policy).is_ok());
        }
    }
}
