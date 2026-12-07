use cloudcover_terraform_provider_aws::{
    TerraformProviderAwsMappingsLookup, provider_versions, sdk_method_mappings,
};

pub(crate) fn text() -> String {
    let provider = newest_supported(provider_versions(), |version| {
        match sdk_method_mappings(version) {
            TerraformProviderAwsMappingsLookup::Supported(_) => Some(true),
            TerraformProviderAwsMappingsLookup::Unsupported(_) => Some(false),
            TerraformProviderAwsMappingsLookup::Unknown => None,
        }
    })
    .unwrap_or("unknown");
    format!(
        "cloudcover {}\nCLI source revision: {}\nNewest supported bundled Terraform AWS provider data: {provider}",
        env!("CARGO_PKG_VERSION"),
        option_env!("CLOUDCOVER_CLI_SOURCE").unwrap_or("unknown")
    )
}

fn newest_supported<'a>(
    versions: &[&'a str],
    supported: impl Fn(&str) -> Option<bool>,
) -> Option<&'a str> {
    let mut newest = None;
    for &version in versions {
        let key = stable_version(version)?;
        if supported(version)? && newest.is_none_or(|(previous, _)| key > previous) {
            newest = Some((key, version));
        }
    }
    newest.map(|(_, version)| version)
}
fn stable_version(raw: &str) -> Option<(u64, u64, u64)> {
    let mut parts = raw.split('.');
    let mut values = [0u64; 3];
    for value in &mut values {
        let part = parts.next()?;
        if part.is_empty()
            || (part.len() > 1 && part.starts_with('0'))
            || !part.bytes().all(|b| b.is_ascii_digit())
        {
            return None;
        }
        *value = part.parse().ok()?;
    }
    parts
        .next()
        .is_none()
        .then_some((values[0], values[1], values[2]))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn newest_means_numeric_supported_data_not_an_unverified_version_guess() {
        let versions = ["6.9.0", "6.75.0", "6.74.0"];
        assert_eq!(
            newest_supported(&versions, |v| Some(v != "6.75.0")),
            Some("6.74.0")
        );
        assert_eq!(
            newest_supported(&versions, |v| (v != "6.75.0").then_some(true)),
            None
        );
        assert_eq!(newest_supported(&versions, |_| Some(false)), None);
        for bad in ["06.74.0", "6.74", "6.74.0+unverified"] {
            assert_eq!(newest_supported(&["6.74.0", bad], |_| Some(true)), None);
        }
        let reported = text();
        let expected = provider_versions().iter().rev().find(|version| {
            matches!(
                sdk_method_mappings(version),
                TerraformProviderAwsMappingsLookup::Supported(_)
            )
        });
        assert!(expected.is_some_and(|version| reported.ends_with(*version)));
    }
}
