use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
pub enum Language {
    Python,
    Go,
    Terraform,
    JavaScript,
    TypeScript,
    Ruby,
}
