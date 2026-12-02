use std::{
    io::{self, Write},
    path::{Path, PathBuf},
    process::{Command, ExitStatus, Stdio},
};

use cloudcover_core::{ApiMethod, RubyMethodReference, SdkModule};
use serde::Deserialize;
use thiserror::Error;

const ANALYZER: &str = concat!(
    include_str!("analyze.rb"),
    "\n",
    include_str!("models.rb"),
    "\n",
    include_str!("runner.rb"),
);

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RubyAnalysis {
    calls: Vec<RubyCall>,
    modules: Vec<SdkModule>,
}

impl RubyAnalysis {
    #[must_use]
    pub fn calls(&self) -> &[RubyCall] {
        &self.calls
    }

    #[must_use]
    pub fn modules(&self) -> &[SdkModule] {
        &self.modules
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RubyCall {
    reference: RubyMethodReference,
    candidate: ApiMethod,
    path: PathBuf,
    line: usize,
    column: usize,
}

impl RubyCall {
    #[must_use]
    pub fn reference(&self) -> &RubyMethodReference {
        &self.reference
    }

    /// Returns the AWS operation identity as it appears in the installed Ruby SDK model.
    #[must_use]
    pub fn candidate(&self) -> &ApiMethod {
        &self.candidate
    }

    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    #[must_use]
    pub const fn line(&self) -> usize {
        self.line
    }

    #[must_use]
    pub const fn column(&self) -> usize {
        self.column
    }
}

#[derive(Debug, Error)]
pub enum RubyAnalysisError {
    #[error("path is not a directory: {}", path.display())]
    NotDirectory { path: PathBuf },
    #[error("Ruby is required to analyze Ruby source: {0}")]
    RubyUnavailable(#[source] io::Error),
    #[error("failed to communicate with the Ruby analyzer: {0}")]
    RubyIo(#[source] io::Error),
    #[error("Ruby analyzer exited with {status}: {stderr}")]
    RubyFailed { status: ExitStatus, stderr: String },
    #[error("failed to parse Ruby analyzer response: {0}")]
    InvalidResponse(#[source] serde_json::Error),
    #[error("{0}")]
    Analyzer(String),
}

/// Analyzes Ruby source and resolves low-level AWS client methods against installed v3 gems.
///
/// The analyzer reads the Ruby syntax and generated gem models without loading project code or
/// AWS SDK code. Returned operation identities can be resolved by the AWS provider.
///
/// # Errors
/// Returns an error when Ruby cannot analyze the directory, an AWS client call
/// cannot be resolved from installed gem metadata, or a source diagnostic prevents resolution.
pub fn analyze_dir(path: impl AsRef<Path>) -> Result<RubyAnalysis, RubyAnalysisError> {
    let path = path.as_ref();
    if !path.is_dir() {
        return Err(RubyAnalysisError::NotDirectory {
            path: path.to_path_buf(),
        });
    }

    let mut child = Command::new("ruby")
        .env_remove("RUBYOPT")
        .env_remove("RUBYLIB")
        .env_remove("RUBYGEMS_GEMDEPS")
        .args(["--disable=gems,rubyopt", "--", "-"])
        .arg(path)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(RubyAnalysisError::RubyUnavailable)?;
    let write_result = child
        .stdin
        .take()
        .ok_or_else(|| io::Error::other("Ruby stdin is unavailable"))
        .and_then(|mut stdin| stdin.write_all(ANALYZER.as_bytes()));
    let output = child
        .wait_with_output()
        .map_err(RubyAnalysisError::RubyIo)?;
    if !output.status.success() {
        return Err(RubyAnalysisError::RubyFailed {
            status: output.status,
            stderr: String::from_utf8_lossy(&output.stderr).trim().to_owned(),
        });
    }
    write_result.map_err(RubyAnalysisError::RubyIo)?;

    let response: AnalyzerResponse =
        serde_json::from_slice(&output.stdout).map_err(RubyAnalysisError::InvalidResponse)?;
    response.into_analysis()
}

#[derive(Deserialize)]
struct AnalyzerResponse {
    calls: Vec<ModelCall>,
    diagnostics: Vec<String>,
}

impl AnalyzerResponse {
    fn into_analysis(self) -> Result<RubyAnalysis, RubyAnalysisError> {
        if !self.diagnostics.is_empty() {
            return Err(RubyAnalysisError::Analyzer(self.diagnostics.join("\n")));
        }

        let mut modules = self
            .calls
            .iter()
            .map(|call| SdkModule::new(&call.package, &call.version))
            .collect::<Vec<_>>();
        modules.sort();
        modules.dedup();

        let calls = self
            .calls
            .into_iter()
            .map(|call| RubyCall {
                reference: RubyMethodReference::new(call.package, Some(call.client), call.method),
                candidate: ApiMethod::new(call.service, call.operation),
                path: call.path,
                line: call.line,
                column: call.column,
            })
            .collect();

        Ok(RubyAnalysis { calls, modules })
    }
}

#[derive(Deserialize)]
struct ModelCall {
    package: String,
    version: String,
    client: String,
    method: String,
    service: String,
    operation: String,
    path: PathBuf,
    line: usize,
    column: usize,
}
