use cloudcover_core::TerraformMethodReference;

pub type TerraformAnalysisError = cloudcover_go::GoAnalysisError;

/// Lifecycle operations supported for managed resources and data sources.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TerraformLifecycle {
    Create,
    Read,
    Update,
    Delete,
}

impl TerraformLifecycle {
    pub const ALL: [Self; 4] = [Self::Create, Self::Read, Self::Update, Self::Delete];

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Create => "create",
            Self::Read => "read",
            Self::Update => "update",
            Self::Delete => "delete",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TerraformAnalysis {
    methods: Vec<TerraformMethodReference>,
    provider_version: String,
}

impl TerraformAnalysis {
    #[must_use]
    pub fn methods(&self) -> &[TerraformMethodReference] {
        &self.methods
    }

    /// Select provider entrypoints that run during any of the requested operations.
    /// Data sources participate in the read lifecycle.
    pub fn methods_for_lifecycle<'a>(
        &'a self,
        lifecycle: &'a [TerraformLifecycle],
    ) -> impl Iterator<Item = &'a TerraformMethodReference> {
        self.methods.iter().filter(|method| {
            lifecycle
                .iter()
                .any(|operation| operation.as_str() == method.action())
        })
    }

    #[must_use]
    pub fn provider_version(&self) -> &str {
        &self.provider_version
    }
}

/// Analyze a Terraform root module and its initialized module graph.
///
/// # Errors
///
/// Returns [`TerraformAnalysisError`] when the path is invalid, Terraform's
/// initialization metadata is missing or invalid, or analysis fails.
pub fn analyze_dir(
    path: impl AsRef<std::path::Path>,
) -> Result<TerraformAnalysis, TerraformAnalysisError> {
    let (methods, provider_version) = cloudcover_go::analyze_terraform(path)?;
    Ok(TerraformAnalysis {
        methods,
        provider_version,
    })
}
