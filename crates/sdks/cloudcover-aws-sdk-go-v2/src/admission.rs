// Shared by the generator and build-time raw history reader. Public lookups use
// the same policy compiled into ADMISSION_FLOORS, without a runtime dependency.
use semver::Version;
use serde::Deserialize;
use std::sync::OnceLock;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Policy {
    schema_version: u32,
    holds: Vec<Hold>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Hold {
    pub package: String,
    pub from_version: String,
    reason: String,
}

fn policy() -> Result<&'static Policy, String> {
    static POLICY: OnceLock<Result<Policy, String>> = OnceLock::new();
    POLICY
        .get_or_init(|| {
            let p: Policy = serde_json::from_str(include_str!("../release-admission.json"))
                .map_err(|e| e.to_string())?;
            if p.schema_version != 1 || p.holds.is_empty() {
                return Err("invalid release admission policy".to_owned());
            }
            let mut names = std::collections::BTreeSet::new();
            for hold in &p.holds {
                let version = Version::parse(&hold.from_version).map_err(|e| e.to_string())?;
                if !names.insert(&hold.package)
                    || hold.package.is_empty()
                    || hold.reason.trim().is_empty()
                    || !version.pre.is_empty()
                    || !version.build.is_empty()
                    || version.to_string() != hold.from_version
                {
                    return Err("invalid release admission hold".to_owned());
                }
            }
            Ok(p)
        })
        .as_ref()
        .map_err(Clone::clone)
}

pub fn check(package: &str, version: &Version) -> Result<(), String> {
    for hold in holds()? {
        if hold.package == package
            && version >= &Version::parse(&hold.from_version).map_err(|e| e.to_string())?
        {
            return Err(format!(
                "SDK release admission blocked: {package}@{version}: {}",
                hold.reason
            ));
        }
    }
    Ok(())
}

pub fn holds() -> Result<&'static [Hold], String> {
    Ok(&policy()?.holds)
}
