mod authorization;
mod conditional;
mod disposition;
pub mod fas;
mod generated;
mod model;
mod policy;
mod provider;
mod read_only;

pub use authorization::AuthorizationCoverage;
pub use conditional::{ConditionalPermission, ReviewedPolicy};
pub use disposition::OperationDisposition;
pub use provider::{AwsError, AwsProvider};
pub use read_only::ReadOnlyPolicyError;

pub use model::{IamContextKey, IamPermission, IamResource};

/// Returns IAM permissions and their Service Authorization Reference metadata.
#[must_use]
pub fn iam_permission_catalog() -> &'static [IamPermission] {
    generated::IAM_PERMISSIONS
}
