use std::collections::BTreeMap;

use semver::Version;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ApiMethodRefRow {
    pub service: String,
    pub name: String,
}

#[derive(Clone, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(deny_unknown_fields)]
pub struct TerraformProviderAwsMethodMappingRow {
    pub kind: String,
    pub type_name: String,
    pub action: String,
    pub api_methods: Vec<ApiMethodRefRow>,
}

pub type MappingKey = (String, String, String);
pub type ApiMethodTuple = (String, String);
pub type CompactMappingRow = (String, String, String, Vec<ApiMethodTuple>);
pub type MappingState = BTreeMap<MappingKey, Vec<ApiMethodRefRow>>;

#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TerraformProviderAwsUnsupportedReason {
    AwsSdkGoV1,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct PermissionDataFile {
    pub provider_version: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unsupported_reason: Option<TerraformProviderAwsUnsupportedReason>,
    #[serde(default)]
    pub remove: Vec<MappingKey>,
    #[serde(default)]
    pub upsert: Vec<CompactMappingRow>,
}

pub fn parse_canonical_version(raw: &str) -> Result<Version, String> {
    let version = Version::parse(raw)
        .map_err(|error| format!("invalid semantic version {raw:?}: {error}"))?;
    if !version.pre.is_empty() || !version.build.is_empty() {
        return Err(format!(
            "version {raw:?} must not contain prerelease or build metadata"
        ));
    }
    if version.to_string() != raw {
        return Err(format!("version {raw:?} is not canonical SemVer"));
    }
    Ok(version)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum VersionAdmission {
    RequiresAnalysis,
    KnownWithheld {
        code: &'static str,
        reason: &'static str,
    },
}

/// Classify only an exact reviewed hold; every other version still needs analysis.
#[must_use]
pub fn version_admission(version: &Version) -> VersionAdmission {
    if *version == Version::new(6, 75, 0) {
        return VersionAdmission::KnownWithheld {
            code: "request_scoped_restore",
            reason: "Terraform AWS provider 6.75.0 snapshot is withheld: its create/restore paths require request applicability and an enforced NEW_RESOURCE mode restriction that the flat mapping contract cannot represent; no partial snapshot is supported",
        };
    }
    VersionAdmission::RequiresAnalysis
}

pub fn validate_publishable_version(version: &Version) -> Result<(), String> {
    match version_admission(version) {
        VersionAdmission::RequiresAnalysis => Ok(()),
        VersionAdmission::KnownWithheld { reason, .. } => Err(reason.to_owned()),
    }
}

pub fn validate_and_apply_file(
    file: &mut PermissionDataFile,
    expected_version: Option<&str>,
    state: &mut MappingState,
) -> Result<Version, String> {
    let version = parse_canonical_version(&file.provider_version)?;
    validate_publishable_version(&version)?;
    if let Some(expected_version) = expected_version {
        let expected = parse_canonical_version(expected_version)?;
        if version != expected || file.provider_version != expected_version {
            return Err(format!(
                "provider version {:?} does not match expected {:?}",
                file.provider_version, expected_version
            ));
        }
    }
    if file.unsupported_reason.is_some() {
        if !file.remove.is_empty() || !file.upsert.is_empty() {
            return Err(
                "unsupported permission data must not contain remove or upsert mappings".to_owned(),
            );
        }
        return Ok(version);
    }

    let remove_keys = file
        .remove
        .iter()
        .collect::<std::collections::BTreeSet<_>>();
    let upsert_keys = file
        .upsert
        .iter()
        .map(|row| (&row.0, &row.1, &row.2))
        .collect::<std::collections::BTreeSet<_>>();
    if remove_keys.len() != file.remove.len() || upsert_keys.len() != file.upsert.len() {
        return Err("metadata delta contains duplicate keys".to_owned());
    }
    let mut upsert_rows = file
        .upsert
        .drain(..)
        .map(compact_to_row)
        .collect::<Vec<_>>();
    if !upsert_rows.is_empty() {
        validate_and_normalize_rows(&mut upsert_rows)?;
    }
    file.upsert = upsert_rows.into_iter().map(row_to_compact).collect();

    let upsert_keys = file
        .upsert
        .iter()
        .map(|(kind, type_name, action, _)| (kind, type_name, action))
        .collect::<Vec<_>>();
    if upsert_keys.windows(2).any(|window| window[0] == window[1]) {
        return Err("permission delta contains duplicate upsert keys".to_owned());
    }
    for (kind, type_name, action) in &file.remove {
        if upsert_keys
            .binary_search(&(kind, type_name, action))
            .is_ok()
        {
            return Err(format!(
                "permission delta both removes and upserts {kind} {type_name} {action}"
            ));
        }
    }

    for key in &file.remove {
        if state.remove(key).is_none() {
            return Err(format!(
                "permission delta removes missing mapping {} {} {}",
                key.0, key.1, key.2
            ));
        }
    }
    for compact in &file.upsert {
        let row = compact_to_row(compact.clone());
        let key = mapping_key(&row);
        if state.get(&key) == Some(&row.api_methods) {
            return Err(format!(
                "permission delta redundantly upserts unchanged mapping {} {} {}",
                key.0, key.1, key.2
            ));
        }
        state.insert(key, row.api_methods);
    }

    if state.is_empty() {
        return Err("permission data contains no method mappings".to_owned());
    }
    Ok(version)
}

pub fn validate_and_normalize_rows(
    rows: &mut Vec<TerraformProviderAwsMethodMappingRow>,
) -> Result<(), String> {
    if rows.is_empty() {
        return Err("permission data contains no method mappings".to_owned());
    }

    for row in rows.iter_mut() {
        validate_key(&row.kind, &row.type_name, &row.action)?;
        row.api_methods.sort();
        row.api_methods.dedup();

        for api_method in &row.api_methods {
            if api_method.service.is_empty() || api_method.name.is_empty() {
                return Err(format!(
                    "permission data mapping row {} {} {} has empty api_method fields",
                    row.kind, row.type_name, row.action
                ));
            }
            validate_terraform_authorization(&api_method.service, &api_method.name)?;
        }
    }

    let mut by_key = BTreeMap::<MappingKey, Vec<ApiMethodRefRow>>::new();
    for row in rows.iter() {
        let key = mapping_key(row);
        match by_key.get(&key) {
            Some(existing) if existing != &row.api_methods => {
                return Err(format!(
                    "permission data mapping rows disagree for {} {} {}",
                    row.kind, row.type_name, row.action
                ));
            }
            Some(_) => {}
            None => {
                by_key.insert(key, row.api_methods.clone());
            }
        }
    }

    rows.sort();
    rows.dedup();
    Ok(())
}

pub fn validate_terraform_authorization(service: &str, name: &str) -> Result<(), String> {
    // API-name evidence cannot retain Terraform applicability or enforce IAM
    // mode constraints after flattening. Do not erase the call, substitute a
    // sentinel, or publish a supported-looking partial mapping. The name check
    // also rejects an ambiguous/changed service spelling rather than trusting it.
    if name.eq_ignore_ascii_case("RestoreFromDbBackup") {
        return Err(format!(
            "withheld Terraform mapping {service}:{name}: request applicability and an enforced NEW_RESOURCE mode restriction require a reviewed metadata contract; refusing the complete snapshot"
        ));
    }
    Ok(())
}

fn validate_key(kind: &str, type_name: &str, action: &str) -> Result<(), String> {
    if kind.is_empty() || type_name.is_empty() || action.is_empty() {
        return Err("permission data mapping row has empty kind/type_name/action".to_owned());
    }
    Ok(())
}

fn mapping_key(row: &TerraformProviderAwsMethodMappingRow) -> MappingKey {
    (row.kind.clone(), row.type_name.clone(), row.action.clone())
}

fn compact_to_row(compact: CompactMappingRow) -> TerraformProviderAwsMethodMappingRow {
    TerraformProviderAwsMethodMappingRow {
        kind: compact.0,
        type_name: compact.1,
        action: compact.2,
        api_methods: compact
            .3
            .into_iter()
            .map(|(service, name)| ApiMethodRefRow { service, name })
            .collect(),
    }
}

fn row_to_compact(row: TerraformProviderAwsMethodMappingRow) -> CompactMappingRow {
    (
        row.kind,
        row.type_name,
        row.action,
        row.api_methods
            .into_iter()
            .map(|api_method| (api_method.service, api_method.name))
            .collect(),
    )
}

#[cfg(test)]
mod contract_tests {
    use super::*;

    #[test]
    fn withheld_release_and_restore_evidence_never_become_partial_state() {
        let previous = MappingState::from([(
            (
                "resource".to_owned(),
                "aws_s3_bucket".to_owned(),
                "read".to_owned(),
            ),
            vec![ApiMethodRefRow {
                service: "s3".to_owned(),
                name: "GetBucketLocation".to_owned(),
            }],
        )]);
        for version in ["6.75.0", "6.76.0"] {
            for service in ["timestream-influxdb", "TimestreamInfluxDB", "unrecognized"] {
                for name in ["RestoreFromDbBackup", "restorefromdbbackup"] {
                    let mut file = PermissionDataFile {
                        provider_version: version.to_owned(),
                        unsupported_reason: None,
                        remove: vec![],
                        upsert: vec![(
                            "resource".to_owned(),
                            "aws_example".to_owned(),
                            "create".to_owned(),
                            vec![
                                ("s3".to_owned(), "GetObject".to_owned()),
                                (service.to_owned(), name.to_owned()),
                            ],
                        )],
                    };
                    let mut state = previous.clone();
                    assert!(validate_and_apply_file(&mut file, Some(version), &mut state).is_err());
                    assert_eq!(state, previous);
                }
            }
        }
        // Missing evidence or a fabricated unsupported marker cannot reopen the
        // exact withheld version. No old API contract acquires a new enum case.
        for reason in [
            None,
            Some(TerraformProviderAwsUnsupportedReason::AwsSdkGoV1),
        ] {
            let mut file = PermissionDataFile {
                provider_version: "6.75.0".to_owned(),
                unsupported_reason: reason,
                remove: vec![],
                upsert: vec![],
            };
            assert!(validate_and_apply_file(&mut file, None, &mut previous.clone()).is_err());
        }
        assert!(validate_publishable_version(&Version::new(6, 74, 0)).is_ok());
        assert!(validate_publishable_version(&Version::new(6, 76, 0)).is_ok());
    }

    #[test]
    fn rejects_duplicate_keys_and_null_collections() -> Result<(), Box<dyn std::error::Error>> {
        let mut release: PermissionDataFile = serde_json::from_str(
            r#"{"provider_version":"1.0.0","remove":[],"upsert":[["p","C","M",[["s","A"]]],["p","C","M",[["s","A"]]]]}"#,
        )?;
        let mut state = MappingState::new();
        assert!(validate_and_apply_file(&mut release, None, &mut state).is_err());
        assert!(
            serde_json::from_str::<PermissionDataFile>(
                r#"{"provider_version":"1.0.0","remove":null,"upsert":[]}"#
            )
            .is_err()
        );
        Ok(())
    }
}
