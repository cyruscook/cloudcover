//! Additional evidence for opt-in strict rendering; ordinary projections stay unchanged.
use std::{collections::BTreeMap, fmt::Write};

use serde_json::Value;

use super::BuildResult;

// AWS defines the four access properties; all false means read. IsDataPlane is
// an independent, optional classification, not permission to mutate resources.
// https://docs.aws.amazon.com/service-authorization/latest/reference/service-reference.html
fn access(action: &Value) -> &'static str {
    let Some(annotations) = action.get("Annotations").and_then(Value::as_object) else {
        return "Unknown";
    };
    let Some(props) = annotations.get("Properties").and_then(Value::as_object) else {
        return "Unknown";
    };
    let required = [
        "IsList",
        "IsPermissionManagement",
        "IsTaggingOnly",
        "IsWrite",
    ];
    if annotations.len() != 1
        || required
            .iter()
            .any(|key| props.get(*key).and_then(Value::as_bool).is_none())
        || props.iter().any(|(key, value)| {
            (!required.contains(&key.as_str()) && key != "IsDataPlane") || !value.is_boolean()
        })
    {
        return "Unknown";
    }
    if ["IsPermissionManagement", "IsTaggingOnly", "IsWrite"]
        .iter()
        .any(|key| props[*key] == true)
    {
        "Mutating"
    } else if props["IsList"] == true {
        "List"
    } else {
        "Read"
    }
}

fn context_free(operation: &Value) -> bool {
    let Some(fields) = operation.as_object() else {
        return false;
    };
    if fields
        .keys()
        .any(|key| !["Name", "SDK", "AuthorizedActions"].contains(&key.as_str()))
    {
        return false;
    }
    let Some(links) = operation.get("AuthorizedActions").and_then(Value::as_array) else {
        return false;
    };
    let mut seen = std::collections::BTreeSet::new();
    !links.is_empty()
        && links.iter().all(|link| {
            let Some(object) = link.as_object() else {
                return false;
            };
            let Some(service) = link.get("Service").and_then(Value::as_str) else {
                return false;
            };
            let Some(name) = link.get("Name").and_then(Value::as_str) else {
                return false;
            };
            // Any present Context, even null/empty, or unknown link field requires
            // review. Neither ordinary renderers nor analyzers preserve it generally.
            object.len() == 2
                && !service.is_empty()
                && !name.is_empty()
                && seen.insert((service, name))
        })
}

pub(super) fn generate(contents: &[u8]) -> BuildResult<String> {
    // Reuse the existing duplicate-key parser. Ambiguity disables this opt-in
    // evidence, without changing ordinary catalog admission/error semantics.
    let catalog = super::passrole_preservation::context_catalog(contents).ok();
    let mut actions = BTreeMap::new();
    let mut operations = BTreeMap::new();
    if let Some(services) = catalog.as_ref().and_then(|c| c["services"].as_array()) {
        for service in services {
            let prefix = service["service"]
                .as_str()
                .ok_or("strict read metadata service")?;
            let document = &service["document"];
            for action in document["Actions"]
                .as_array()
                .ok_or("strict read metadata actions")?
            {
                let name = action["Name"]
                    .as_str()
                    .ok_or("strict read metadata action name")?;
                if actions
                    .insert(format!("{prefix}:{name}"), access(action))
                    .is_some()
                {
                    return Err("duplicate strict read action".into());
                }
            }
            if let Some(rows) = document["Operations"].as_array() {
                for operation in rows {
                    let name = operation["Name"]
                        .as_str()
                        .ok_or("strict read metadata operation name")?;
                    if operations
                        .insert((prefix, name), context_free(operation))
                        .is_some()
                    {
                        return Err("duplicate strict read operation".into());
                    }
                }
            }
        }
    }
    let mut code = String::from(
        "pub(super) const READ_ONLY_ACCESS: &[(&str, crate::read_only::Access)] = &[\n",
    );
    for (permission, level) in actions {
        writeln!(code, "({permission:?}, crate::read_only::Access::{level}),")?;
    }
    code.push_str("];\npub(super) const CONTEXT_FREE_OPERATIONS: &[(&str, &str)] = &[\n");
    for (operation, free) in operations {
        if free {
            writeln!(code, "{operation:?},")?;
        }
    }
    code.push_str("];\n");
    Ok(code)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    fn action() -> Value {
        json!({"Annotations":{"Properties":{"IsList":false,"IsPermissionManagement":false,"IsTaggingOnly":false,"IsWrite":false}}})
    }
    #[test]
    fn complete_known_properties_are_required_and_no_mutating_bit_is_ignored() -> BuildResult<()> {
        assert_eq!(access(&action()), "Read");
        for plane in [true, false] {
            let mut a = action();
            a["Annotations"]["Properties"]["IsDataPlane"] = json!(plane);
            assert_eq!(access(&a), "Read");
        }
        for key in [
            "IsList",
            "IsPermissionManagement",
            "IsTaggingOnly",
            "IsWrite",
        ] {
            let mut a = action();
            a["Annotations"]["Properties"][key] = json!(true);
            assert_eq!(
                access(&a),
                if key == "IsList" { "List" } else { "Mutating" }
            );
            for invalid in [Value::Null, json!("false"), json!(0)] {
                a["Annotations"]["Properties"][key] = invalid;
                assert_eq!(access(&a), "Unknown");
            }
            a["Annotations"]["Properties"]
                .as_object_mut()
                .ok_or("properties")?
                .remove(key);
            assert_eq!(access(&a), "Unknown");
        }
        let mut extra = action();
        extra["Annotations"]["Properties"]["FutureCategory"] = json!(false);
        assert_eq!(access(&extra), "Unknown");
        assert_eq!(access(&json!({})), "Unknown");
        Ok(())
    }
    #[test]
    fn absent_mapping_context_and_duplicate_links_are_not_proven_context_free() {
        let op = json!({"Name":"Read","AuthorizedActions":[{"Service":"example","Name":"Read"}]});
        assert!(context_free(&op));
        for context in [Value::Null, json!({}), json!({"key":["value"]})] {
            let mut changed = op.clone();
            changed["AuthorizedActions"][0]["Context"] = context;
            assert!(!context_free(&changed));
        }
        for links in [
            json!([]),
            Value::Null,
            json!([{"Service":"example","Name":"Read"},{"Service":"example","Name":"Read"}]),
        ] {
            let mut changed = op.clone();
            changed["AuthorizedActions"] = links;
            assert!(!context_free(&changed));
        }
        assert!(!context_free(&json!({"Name":"Read"})));
    }
    #[test]
    fn duplicate_json_keys_disable_all_strict_evidence_without_admitting_a_last_value()
    -> BuildResult<()> {
        let code = generate(br#"{"services":[],"services":[]}"#)?;
        assert!(!code.contains("Access::Read"));
        assert_eq!(code.matches("= &[\n];").count(), 2);
        Ok(())
    }
}
