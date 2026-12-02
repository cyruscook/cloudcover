use std::{io, path::PathBuf, process::ExitStatus};

use thiserror::Error;

#[derive(Debug, Error)]
pub enum PythonAnalysisError {
    #[error("path is not a directory: {}", path.display())]
    NotDirectory { path: PathBuf },
    #[error("could not start Python interpreter {}: {source}. Set CLOUDCOVER_PYTHON to the executable for a Python environment with boto3 installed.", executable.display())]
    PythonUnavailable {
        executable: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("could not communicate with the Python analyzer: {0}")]
    PythonIo(#[source] io::Error),
    #[error("Python analyzer exited with {status}: {stderr}")]
    PythonFailed { status: ExitStatus, stderr: String },
    #[error("failed to parse Python analyzer response: {0}")]
    InvalidResponse(#[source] serde_json::Error),
    #[error("{0}")]
    Analyzer(String),
}
