use std::{fs, path::Path, process::Command};

#[cfg(not(test))]
fn main() {
    let directory =
        std::path::PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").unwrap_or_default());
    // Packaged builds watch Cargo's metadata. In checkouts this file is absent,
    // deliberately refreshing the small local Git stamp on every build: commits
    // and dirty dependency inputs can change without editing CLI source files.
    println!("cargo:rerun-if-changed=.cargo_vcs_info.json");
    println!(
        "cargo:rustc-env=CLOUDCOVER_CLI_SOURCE={}",
        source_revision(&directory)
    );
}

pub(crate) fn source_revision(directory: &Path) -> String {
    let metadata = directory.join(".cargo_vcs_info.json");
    match fs::read(metadata) {
        Ok(bytes) => {
            return packaged_revision(&bytes)
                .unwrap_or_else(|| "unknown (unverified package metadata)".to_owned());
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(_) => return "unknown (unreadable package metadata)".to_owned(),
    }
    checkout_revision(directory).unwrap_or_else(|| "unknown".to_owned())
}

fn packaged_revision(bytes: &[u8]) -> Option<String> {
    let value: serde_json::Value = serde_json::from_slice(bytes).ok()?;
    if value.get("path_in_vcs")?.as_str()? != "crates/cloudcover-cli" {
        return None;
    }
    let git = value.get("git")?;
    if let Some(dirty) = git.get("dirty")
        && dirty.as_bool()?
    {
        return Some("unknown (modified package)".to_owned());
    }
    let sha = git.get("sha1")?.as_str()?;
    valid_revision(sha).then(|| format!("{sha} (Cargo package metadata)"))
}

fn checkout_revision(directory: &Path) -> Option<String> {
    let root = git(directory, &["rev-parse", "--show-toplevel"])?;
    let root = std::path::PathBuf::from(String::from_utf8(root).ok()?.trim())
        .canonicalize()
        .ok()?;
    let directory = directory.canonicalize().ok()?;
    // Never borrow the revision of a containing project when a registry/vendor
    // crate is unpacked there. Its own manifest must be tracked at this path.
    if directory.strip_prefix(&root).ok()? != Path::new("crates/cloudcover-cli") {
        return None;
    }
    git(
        &root,
        &[
            "ls-files",
            "--error-unmatch",
            "--",
            "crates/cloudcover-cli/Cargo.toml",
        ],
    )?;
    let status = git(
        &root,
        &["status", "--porcelain", "--untracked-files=normal"],
    )?;
    if !status.is_empty() {
        return Some("unknown (modified checkout)".to_owned());
    }
    let sha = String::from_utf8(git(&root, &["rev-parse", "HEAD"])?).ok()?;
    let sha = sha.trim();
    valid_revision(sha).then(|| format!("{sha} (Git checkout)"))
}

fn git(directory: &Path, args: &[&str]) -> Option<Vec<u8>> {
    let result = Command::new("git")
        .args(["-c", "core.fsmonitor=false"])
        .args(args)
        .current_dir(directory)
        .env("GIT_OPTIONAL_LOCKS", "0")
        .output()
        .ok()?;
    result.status.success().then_some(result.stdout)
}
fn valid_revision(value: &str) -> bool {
    value.len() == 40
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
