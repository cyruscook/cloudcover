use std::{
    env, fmt,
    io::{self, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

use cloudcover_core::{ApiMethod, PythonMethodReference};
use serde::Deserialize;

use super::PythonAnalysisError;

const ANALYZER: &str = concat!(
    include_str!("analyzer/analyzer.py"),
    "\n",
    include_str!("analyzer/resolve.py"),
);

const DEFAULT_INTERPRETER: &str = if cfg!(windows) { "python" } else { "python3" };

/// Source locations and model matches for a Python project.
/// Check [`Self::diagnostics`] before generating a policy. A diagnostic means
/// some of the project's calls could not be resolved.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PythonAnalysis {
    calls: Vec<PythonCall>,
    diagnostics: Vec<PythonDiagnostic>,
    sdk_version: Option<String>,
}

impl PythonAnalysis {
    #[must_use]
    pub fn calls(&self) -> &[PythonCall] {
        &self.calls
    }

    #[must_use]
    pub fn diagnostics(&self) -> &[PythonDiagnostic] {
        &self.diagnostics
    }

    /// Returns the installed boto3 version when model resolution was needed.
    #[must_use]
    pub fn sdk_version(&self) -> Option<&str> {
        self.sdk_version.as_deref()
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
pub struct PythonCall {
    reference: PythonMethodReference,
    candidate: ApiMethod,
    path: PathBuf,
    line: usize,
    column: usize,
}

impl PythonCall {
    #[must_use]
    pub fn reference(&self) -> &PythonMethodReference {
        &self.reference
    }

    /// The botocore model's AWS service ID and API operation name.
    #[must_use]
    pub fn candidate(&self) -> &ApiMethod {
        &self.candidate
    }

    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    #[must_use]
    pub fn line(&self) -> usize {
        self.line
    }

    /// One-based UTF-8 byte column.
    #[must_use]
    pub fn column(&self) -> usize {
        self.column
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
pub struct PythonDiagnostic {
    path: PathBuf,
    line: Option<usize>,
    column: Option<usize>,
    message: String,
}

impl PythonDiagnostic {
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    #[must_use]
    pub fn line(&self) -> Option<usize> {
        self.line
    }

    #[must_use]
    pub fn column(&self) -> Option<usize> {
        self.column
    }

    #[must_use]
    pub fn message(&self) -> &str {
        &self.message
    }
}

impl fmt::Display for PythonDiagnostic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.path().display())?;
        if let Some(line) = self.line() {
            write!(f, ":{line}")?;
        }
        if let Some(column) = self.column() {
            write!(f, ":{column}")?;
        }
        write!(f, ": {}", self.message())
    }
}

#[derive(Deserialize)]
struct AnalyzerResponse {
    #[serde(default)]
    calls: Vec<PythonCall>,
    #[serde(default)]
    diagnostics: Vec<PythonDiagnostic>,
    sdk_version: Option<String>,
    error: Option<String>,
}

/// Analyzes Python source using the selected interpreter's installed boto3 and botocore.
/// Set `CLOUDCOVER_PYTHON` to select an interpreter, including one in a virtual environment.
/// Analyzing a directory does not import its Python modules or call AWS.
///
/// # Errors
/// Returns an error if the directory cannot be scanned, Python cannot be run, or the installed
/// AWS SDK models cannot be loaded.
pub fn analyze_dir(path: impl AsRef<Path>) -> Result<PythonAnalysis, PythonAnalysisError> {
    let path = path.as_ref();
    if !path.is_dir() {
        return Err(PythonAnalysisError::NotDirectory {
            path: path.to_path_buf(),
        });
    }

    let executable = env::var_os("CLOUDCOVER_PYTHON")
        .map_or_else(|| PathBuf::from(DEFAULT_INTERPRETER), PathBuf::from);
    // Stream the embedded analyzer into isolated Python to stay below OS argument-size limits.
    let mut child = Command::new(&executable)
        .args(["-I", "-B", "-"])
        .arg(path)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|source| PythonAnalysisError::PythonUnavailable { executable, source })?;
    let write_result = child
        .stdin
        .take()
        .ok_or_else(|| io::Error::other("Python stdin is unavailable"))
        .and_then(|mut stdin| stdin.write_all(ANALYZER.as_bytes()));
    let output = child
        .wait_with_output()
        .map_err(PythonAnalysisError::PythonIo)?;
    if !output.status.success() {
        return Err(PythonAnalysisError::PythonFailed {
            status: output.status,
            stderr: String::from_utf8_lossy(&output.stderr).trim().to_owned(),
        });
    }
    write_result.map_err(PythonAnalysisError::PythonIo)?;

    let AnalyzerResponse {
        calls,
        diagnostics,
        sdk_version,
        error,
    } = serde_json::from_slice(&output.stdout).map_err(PythonAnalysisError::InvalidResponse)?;
    if let Some(error) = error {
        return Err(PythonAnalysisError::Analyzer(error));
    }

    Ok(PythonAnalysis {
        calls,
        diagnostics,
        sdk_version,
    })
}
