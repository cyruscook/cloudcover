use std::{
    collections::{BTreeMap, BTreeSet},
    env,
    error::Error,
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Output},
    sync::mpsc,
    thread,
};

use clap::{ArgGroup, Parser};
use semver::Version;
use serde::{Deserialize, Serialize};
use tempfile::NamedTempFile;

#[path = "../admission.rs"]
mod admission;
#[path = "../data.rs"]
mod data;

use data::{ApiMethodRefRow, CompactMappingRow, MappingState, SdkDataFile, SdkDataRelease};

const SDK_REPOSITORY: &str = "https://github.com/aws/aws-sdk-go-v2";
const SDK_MODULE_PREFIX: &str = "github.com/aws/aws-sdk-go-v2/service/";

#[derive(Debug, Parser)]
#[command(
    name = "generate-aws-sdk-go-v2-data",
    about = "Generate checked-in per-service aws-sdk-go-v2 mapping data",
    disable_version_flag = true,
    group = ArgGroup::new("selection").required(true).args(["tags", "all", "latest"])
)]
#[allow(clippy::struct_excessive_bools)] // Independent CLI flags; Clap enforces valid combinations.
struct Args {
    #[arg(
        long = "tag",
        value_name = "SERVICE_TAG",
        action = clap::ArgAction::Append,
        help = "AWS tag such as service/s3/v1.104.0"
    )]
    tags: Vec<String>,

    #[arg(long, conflicts_with = "all")]
    latest: bool,
    #[arg(long)]
    all: bool,

    #[arg(
        long,
        value_name = "PATH",
        default_value = concat!(env!("CARGO_MANIFEST_DIR"), "/data")
    )]
    output_dir: PathBuf,

    #[arg(
        long,
        value_name = "PATH",
        help = "Persistent analyzer and bounded Go module cache",
        default_value = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../target/aws-sdk-go-v2-data")
    )]
    work_dir: PathBuf,

    #[arg(
        long,
        value_name = "PATH",
        help = "Local aws-sdk-go-v2 git repository used instead of the module proxy"
    )]
    repository_dir: Option<PathBuf>,
    #[arg(long)]
    force: bool,
    #[arg(long, requires = "all", conflicts_with_all = ["tags", "latest", "force"],
        help = "Scheduled proposal: retain shipped histories and report known whole-release holds")]
    defer_known_withheld: bool,
}

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
struct ServiceRelease {
    service: String,
    module_path: String,
    version: Version,
    tag: String,
}

#[derive(Clone, Debug)]
enum ExistingRelease {
    Delta(SdkDataRelease),
    Snapshot(MappingState),
}

#[derive(Clone, Default)]
struct ExistingService {
    module_path: String,
    releases: BTreeMap<Version, ExistingRelease>,
}

#[derive(Clone, Debug, Deserialize)]
struct MappingRow {
    package: String,
    receiver: String,
    method: String,
    api_methods: Vec<ApiMethodRefRow>,
}

#[derive(Deserialize)]
struct LegacySdkDataFile {
    module_path: String,
    module_version: String,
    remove: Vec<(String, String, String)>,
    upsert: Vec<CompactMappingRow>,
}

#[derive(Deserialize)]
struct GoModuleDownload {
    #[serde(rename = "Dir")]
    dir: Option<PathBuf>,
    #[serde(rename = "Error")]
    error: Option<String>,
}

type GeneratorResult<T> = Result<T, Box<dyn Error + Send + Sync>>;
type ExistingServices = BTreeMap<String, ExistingService>;

fn main() {
    if let Err(error) = run() {
        eprintln!("error: {error}");
        std::process::exit(1);
    }
}

fn run() -> GeneratorResult<()> {
    let mut args = Args::parse();
    args.output_dir = absolute_path(&args.output_dir)?;
    args.work_dir = absolute_path(&args.work_dir)?;
    args.repository_dir = args
        .repository_dir
        .map(|path| absolute_path(&path))
        .transpose()?;
    ensure_command_available("git")?;
    let selected = select_releases(&args)?;
    let (admitted, mut report) = admit_selection(selected, args.defer_known_withheld)?;
    // Validate every retained history, even for a known-only no-op.
    let existing = load_existing(&args.output_dir)?;
    report.prepared_release_count = admitted
        .iter()
        .filter(|r| {
            existing
                .get(&r.module_path)
                .is_none_or(|s| !s.releases.contains_key(&r.version))
        })
        .count();
    if args.defer_known_withheld && report.prepared_release_count == 0 {
        println!("{}", serde_json::to_string(&report)?);
        return Ok(());
    }
    fs::create_dir_all(&args.output_dir)?;
    fs::create_dir_all(&args.work_dir)?;
    ensure_command_available("go")?;
    let mut releases_by_service = BTreeMap::<String, BTreeSet<ServiceRelease>>::new();
    for release in admitted {
        releases_by_service
            .entry(release.module_path.clone())
            .or_default()
            .insert(release);
    }
    for service in existing.values() {
        for version in service.releases.keys() {
            releases_by_service
                .entry(service.module_path.clone())
                .or_default()
                .insert(ServiceRelease {
                    service: service_name(&service.module_path)?,
                    module_path: service.module_path.clone(),
                    version: version.clone(),
                    tag: format!("service/{}/v{version}", service_name(&service.module_path)?),
                });
        }
    }

    let analyzer_path = args.work_dir.join("aws-sdk-go-v2-analyzer");
    let generator_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("generator");
    command(
        "go",
        &["build", "-o", path_arg(&analyzer_path)?, "./main.go"],
        Some(&generator_dir),
    )?;
    let module_cache = args.work_dir.join("go-mod-cache");
    fs::create_dir_all(&module_cache)?;

    let mut prepared = Vec::new();
    for (module_path, releases) in releases_by_service {
        let service = service_name(&module_path)?;
        let existing_service = existing.get(&module_path);
        if args.defer_known_withheld
            && releases
                .iter()
                .all(|r| existing_service.is_some_and(|s| s.releases.contains_key(&r.version)))
        {
            continue;
        }
        let mut analyzed = analyze_missing_releases(
            &releases,
            existing_service,
            args.force,
            &analyzer_path,
            &module_cache,
            args.repository_dir.as_deref(),
        )?;
        if args.defer_known_withheld {
            reject_empty_analysis(&module_path, &analyzed)?;
        }
        let output_releases =
            rewrite_releases(&releases, existing_service, &mut analyzed, args.force)?;
        let file = SdkDataFile {
            module_path,
            releases: output_releases,
        };
        prepared.push((service, file));
    }
    // Finish all analysis/validation before replacing the first service file.
    // Publication retains the existing per-file atomic IO boundary.
    for (service, file) in prepared {
        persist_data_file(&args.output_dir, &service, &file)?;
        let legacy_dir = args.output_dir.join(&service);
        if legacy_dir.is_dir() {
            fs::remove_dir_all(legacy_dir)?;
        }
    }
    if args.defer_known_withheld {
        println!("{}", serde_json::to_string(&report)?);
    }
    Ok(())
}

fn reject_empty_analysis(
    module_path: &str,
    analyzed: &BTreeMap<Version, MappingState>,
) -> GeneratorResult<()> {
    if let Some((version, _)) = analyzed.iter().find(|(_, state)| state.is_empty()) {
        return Err(format!(
            "scheduled SDK analysis returned empty mappings for {module_path}@v{version}"
        )
        .into());
    }
    Ok(())
}

fn admit_selection(
    selected: Vec<ServiceRelease>,
    defer_known_withheld: bool,
) -> GeneratorResult<(Vec<ServiceRelease>, SelectionReport)> {
    let mut report = SelectionReport {
        schema_version: 1,
        selected_release_count: selected.len(),
        prepared_release_count: 0,
        deferred_release_count: 0,
        deferred_releases: Vec::new(),
        deferred_preview_truncated: false,
    };
    let mut admitted = Vec::new();
    // Only a validated policy match is a deferral; never classify error text.
    for release in selected {
        if defer_known_withheld
            && let Some(reason) = admission::held_reason(&release.module_path, &release.version)?
        {
            report.deferred_release_count += 1;
            if report.deferred_releases.len() < 100 {
                report.deferred_releases.push(DeferredRelease {
                    tag: release.tag,
                    reason,
                });
            } else {
                report.deferred_preview_truncated = true;
            }
        } else {
            admission::check(&release.module_path, &release.version)?;
            admitted.push(release);
        }
    }
    Ok((admitted, report))
}

#[derive(Serialize)]
struct DeferredRelease {
    tag: String,
    reason: &'static str,
}
#[derive(Serialize)]
struct SelectionReport {
    schema_version: u32,
    selected_release_count: usize,
    prepared_release_count: usize,
    deferred_release_count: usize,
    deferred_releases: Vec<DeferredRelease>,
    deferred_preview_truncated: bool,
}

// Replay original history independently: successor deltas are relative to their
// original predecessor, never to an inserted/replaced output snapshot.
fn rewrite_releases(
    releases: &BTreeSet<ServiceRelease>,
    existing: Option<&ExistingService>,
    analyzed: &mut BTreeMap<Version, MappingState>,
    force: bool,
) -> GeneratorResult<Vec<SdkDataRelease>> {
    let mut original = MappingState::new();
    let mut rewritten = MappingState::new();
    let mut output = Vec::with_capacity(releases.len());
    for release in releases {
        let prior = existing.and_then(|service| service.releases.get(&release.version));
        if let Some(prior) = prior {
            match prior {
                ExistingRelease::Snapshot(snapshot) => original = snapshot.clone(),
                ExistingRelease::Delta(delta) => {
                    data::validate_and_apply_release(&mut delta.clone(), &mut original)?;
                }
            }
        }
        let current = if !force && prior.is_some() {
            original.clone()
        } else {
            analyzed
                .remove(&release.version)
                .ok_or_else(|| format!("missing analyzed mapping for {}", release.tag))?
        };
        let delta = delta_release(&release.version.to_string(), &rewritten, &current);
        data::validate_and_apply_release(&mut delta.clone(), &mut rewritten)?;
        output.push(delta);
    }
    Ok(output)
}

fn select_releases(args: &Args) -> GeneratorResult<Vec<ServiceRelease>> {
    let mut releases = BTreeSet::new();
    if args.all || args.latest {
        let output = command(
            "git",
            &[
                "ls-remote",
                "--tags",
                "--refs",
                SDK_REPOSITORY,
                "refs/tags/service/*/v*",
            ],
            None,
        )?;
        let stdout = String::from_utf8(output.stdout)?;
        let mut discovered = Vec::new();
        for line in stdout.lines() {
            if !args.defer_known_withheld {
                if let Some((_, reference)) = line.split_once('\t')
                    && let Some(tag) = reference.strip_prefix("refs/tags/")
                    && let Ok(release) = parse_service_tag(tag)
                {
                    discovered.push(release);
                }
                continue;
            }
            let (oid, reference) = line
                .split_once('\t')
                .ok_or("invalid SDK discovery record")?;
            if ![40, 64].contains(&oid.len()) || !oid.bytes().all(|b| b.is_ascii_hexdigit()) {
                return Err("invalid SDK discovery object identity".into());
            }
            let tag = reference
                .strip_prefix("refs/tags/")
                .ok_or("invalid SDK discovery reference")?;
            match parse_service_tag(tag) {
                Ok(release) => discovered.push(release),
                Err(error) => {
                    // These are outside the existing public stable-service scope.
                    // Malformed versions/nested unknown namespaces remain errors.
                    // Only these exact nested modules have reviewed non-public evidence.
                    let excluded = is_known_nested_internal_tag(tag)
                        || tag
                            .strip_prefix("service/")
                            .and_then(|raw| raw.rsplit_once("/v"))
                            .and_then(|(service, raw)| {
                                let internal = service.strip_prefix("internal/");
                                let name = internal.unwrap_or(service);
                                if name.is_empty() || name.contains('/') {
                                    return None;
                                }
                                Version::parse(raw)
                                    .ok()
                                    .map(|v| (internal.is_some(), raw, v))
                            })
                            .is_some_and(|(internal, raw, v)| {
                                v.to_string() == raw
                                    && (internal || !v.pre.is_empty() || !v.build.is_empty())
                            });
                    if !excluded {
                        return Err(error);
                    }
                }
            }
        }
        if args.latest {
            let mut latest = BTreeMap::<String, ServiceRelease>::new();
            for release in discovered {
                match latest.get(&release.module_path) {
                    Some(existing) if existing.version >= release.version => {}
                    Some(_) | None => {
                        latest.insert(release.module_path.clone(), release);
                    }
                }
            }
            releases.extend(latest.into_values());
        } else {
            releases.extend(discovered);
        }
    } else {
        for tag in &args.tags {
            releases.insert(parse_service_tag(tag)?);
        }
    }
    if releases.is_empty() {
        return Err("no stable AWS service releases matched the selection".into());
    }
    Ok(releases.into_iter().collect())
}

// Tagged upstream go.mod files declare these exact internal testing modules.
// The unsuffixed Go module path supports v0/v1, including prereleases, but
// not arbitrary build metadata or a v2+ module requiring a new path review.
fn is_known_nested_internal_tag(tag: &str) -> bool {
    tag.strip_prefix("service/")
        .and_then(|raw| raw.rsplit_once("/v"))
        .filter(|(module, _)| {
            matches!(
                *module,
                "bedrockruntime/internal/testing" | "s3/internal/configtesting"
            )
        })
        .map(|(_, raw)| raw)
        .and_then(|raw| Version::parse(raw).ok().map(|version| (raw, version)))
        .is_some_and(|(raw, version)| {
            version.to_string() == raw && version.major <= 1 && version.build.is_empty()
        })
}

fn parse_service_tag(tag: &str) -> GeneratorResult<ServiceRelease> {
    let raw = tag
        .strip_prefix("service/")
        .ok_or_else(|| format!("unsupported AWS service tag {tag:?}"))?;
    let (service, raw_version) = raw
        .rsplit_once("/v")
        .ok_or_else(|| format!("unsupported AWS service tag {tag:?}"))?;
    if service.is_empty() || service.contains('/') {
        return Err(format!("tag {tag:?} does not identify a public service module").into());
    }
    let version = data::parse_canonical_version(raw_version)?;
    Ok(ServiceRelease {
        service: service.to_owned(),
        module_path: format!("{SDK_MODULE_PREFIX}{service}"),
        version,
        tag: tag.to_owned(),
    })
}

#[allow(clippy::too_many_lines)] // Read and validate both retained legacy and compact histories.
fn load_existing(output_dir: &Path) -> GeneratorResult<ExistingServices> {
    let mut services = ExistingServices::new();
    if !output_dir.exists() {
        return Ok(services);
    }
    for entry in fs::read_dir(output_dir)? {
        let path = entry?.path();
        if path.is_dir() {
            let service = path
                .file_name()
                .and_then(|name| name.to_str())
                .ok_or_else(|| format!("invalid service data directory: {}", path.display()))?;
            let module_path = format!("{SDK_MODULE_PREFIX}{service}");
            let target = services
                .entry(module_path.clone())
                .or_insert_with(|| ExistingService {
                    module_path: module_path.clone(),
                    ..ExistingService::default()
                });
            for version_entry in fs::read_dir(path)? {
                let version_path = version_entry?.path();
                if version_path
                    .extension()
                    .is_none_or(|extension| extension != "json")
                {
                    continue;
                }
                let file: LegacySdkDataFile =
                    serde_json::from_str(&fs::read_to_string(&version_path)?).map_err(|error| {
                        format!("{}: invalid JSON: {error}", version_path.display())
                    })?;
                if file.module_path != module_path {
                    return Err(format!("{}: wrong module path", version_path.display()).into());
                }
                let version = data::parse_canonical_version(&file.module_version)?;
                admission::check(&module_path, &version)?;
                if target
                    .releases
                    .insert(
                        version,
                        ExistingRelease::Delta(SdkDataRelease {
                            module_version: file.module_version,
                            remove: file.remove,
                            upsert: file.upsert,
                        }),
                    )
                    .is_some()
                {
                    return Err("ambiguous existing SDK release".into());
                }
            }
            continue;
        }
        if path.extension().is_none_or(|extension| extension != "json") {
            continue;
        }
        let file: SdkDataFile = serde_json::from_str(&fs::read_to_string(&path)?)
            .map_err(|error| format!("{}: invalid JSON: {error}", path.display()))?;
        let module_path = file.module_path.clone();
        let service = path
            .file_stem()
            .and_then(|s| s.to_str())
            .ok_or("invalid SDK data filename")?;
        let expected = format!("{SDK_MODULE_PREFIX}{service}");
        let mut validated_file = file.clone();
        let mut validation_state = MappingState::new();
        let versions = data::validate_and_apply_file(
            &mut validated_file,
            Some(&expected),
            &mut validation_state,
        )
        .map_err(|error| format!("{}: {error}", path.display()))?;
        let target = services
            .entry(module_path.clone())
            .or_insert_with(|| ExistingService {
                module_path,
                ..ExistingService::default()
            });
        let mut releases = file.releases.into_iter();
        let mut snapshot = releases
            .next()
            .ok_or("validated SDK file has no releases")?;
        let mut state = MappingState::new();
        data::validate_and_apply_release(&mut snapshot, &mut state)
            .map_err(|error| format!("{}: {error}", path.display()))?;
        if target
            .releases
            .insert(versions[0].clone(), ExistingRelease::Snapshot(state))
            .is_some()
        {
            return Err("ambiguous existing SDK release".into());
        }
        for (release, version) in releases.zip(versions.into_iter().skip(1)) {
            if target
                .releases
                .insert(version, ExistingRelease::Delta(release))
                .is_some()
            {
                return Err("ambiguous existing SDK release".into());
            }
        }
    }
    for service in services.values() {
        let mut state = MappingState::new();
        for release in service.releases.values() {
            match release {
                ExistingRelease::Snapshot(snapshot) => state = snapshot.clone(),
                ExistingRelease::Delta(delta) => {
                    data::validate_and_apply_release(&mut delta.clone(), &mut state)?;
                }
            }
        }
    }
    Ok(services)
}

fn rows_to_state(rows: Vec<MappingRow>) -> GeneratorResult<MappingState> {
    let mut state = MappingState::new();
    for row in rows {
        let key = (row.package, row.receiver, row.method);
        let mut api_methods = row.api_methods;
        api_methods.sort();
        api_methods.dedup();
        if api_methods.is_empty() {
            return Err(format!("mapping {} has no API methods", key.2).into());
        }
        if let Some(existing) = state.get(&key) {
            if existing != &api_methods {
                return Err(
                    format!("mapping rows disagree for {} {}.{}", key.0, key.1, key.2).into(),
                );
            }
        } else {
            state.insert(key, api_methods);
        }
    }
    Ok(state)
}

fn delta_release(
    module_version: &str,
    previous: &MappingState,
    current: &MappingState,
) -> SdkDataRelease {
    SdkDataRelease {
        module_version: module_version.to_owned(),
        remove: previous
            .keys()
            .filter(|key| !current.contains_key(*key))
            .cloned()
            .collect(),
        upsert: current
            .iter()
            .filter(|(key, api_methods)| {
                previous
                    .get(*key)
                    .is_none_or(|existing| existing.as_slice() != api_methods.as_slice())
            })
            .map(|((package, receiver, method), api_methods)| {
                (
                    package.clone(),
                    receiver.clone(),
                    method.clone(),
                    api_methods
                        .iter()
                        .map(|api_method| (api_method.service.clone(), api_method.name.clone()))
                        .collect(),
                )
            })
            .collect(),
    }
}
fn analyze_missing_releases(
    releases: &BTreeSet<ServiceRelease>,
    existing_service: Option<&ExistingService>,
    force: bool,
    analyzer_path: &Path,
    module_cache: &Path,
    repository_dir: Option<&Path>,
) -> GeneratorResult<BTreeMap<Version, MappingState>> {
    let pending = releases
        .iter()
        .filter(|release| {
            force
                || existing_service
                    .is_none_or(|service| !service.releases.contains_key(&release.version))
        })
        .cloned()
        .collect::<Vec<_>>();
    if pending.is_empty() {
        return Ok(BTreeMap::new());
    }

    let worker_count = thread::available_parallelism()
        .map_or(1, std::num::NonZeroUsize::get)
        .min(pending.len());
    let chunk_size = pending.len().div_ceil(worker_count);
    let (sender, receiver) = mpsc::channel();
    let mut analyzed = BTreeMap::new();
    let mut first_error = None;

    thread::scope(|scope| {
        for chunk in pending.chunks(chunk_size) {
            let sender = sender.clone();
            scope.spawn(move || {
                for release in chunk {
                    let result =
                        analyze_release(release, analyzer_path, module_cache, repository_dir);
                    if sender.send((release.version.clone(), result)).is_err() {
                        return;
                    }
                }
            });
        }
        drop(sender);
        for (version, result) in receiver {
            match result {
                Ok(state) => {
                    analyzed.insert(version, state);
                }
                Err(error) if first_error.is_none() => first_error = Some(error),
                Err(_) => {}
            }
        }
    });

    if let Some(error) = first_error {
        return Err(error);
    }
    if analyzed.len() != pending.len() {
        return Err(format!(
            "analyzed {} of {} pending releases",
            analyzed.len(),
            pending.len()
        )
        .into());
    }
    Ok(analyzed)
}

fn analyze_release(
    release: &ServiceRelease,
    analyzer_path: &Path,
    module_cache: &Path,
    repository_dir: Option<&Path>,
) -> GeneratorResult<MappingState> {
    let service_dir = download_service_module(release, module_cache, repository_dir)?;
    let analyzed = analyze(analyzer_path, &service_dir, &release.module_path);
    if repository_dir.is_some() {
        remove_extracted_service(&service_dir)?;
    }
    rows_to_state(analyzed?)
}

fn download_service_module(
    release: &ServiceRelease,
    module_cache: &Path,
    repository_dir: Option<&Path>,
) -> GeneratorResult<PathBuf> {
    if let Some(repository_dir) = repository_dir {
        return extract_service_from_repository(release, module_cache, repository_dir);
    }
    let query = format!("{}@v{}", release.module_path, release.version);
    let output = Command::new("go")
        .args(["mod", "download", "-json", &query])
        .env("GOMODCACHE", module_cache)
        .output()?;
    if !output.status.success() {
        return command_failure("go mod download", &output);
    }
    let download: GoModuleDownload = serde_json::from_slice(&output.stdout)?;
    if let Some(error) = download.error {
        return Err(format!("failed to download {query}: {error}").into());
    }
    download
        .dir
        .ok_or_else(|| format!("go mod download returned no directory for {query}").into())
}

fn extract_service_from_repository(
    release: &ServiceRelease,
    module_cache: &Path,
    repository_dir: &Path,
) -> GeneratorResult<PathBuf> {
    let source_dir = module_cache
        .join("sources")
        .join(&release.service)
        .join(release.version.to_string());
    let service_dir = source_dir.join("service").join(&release.service);
    if service_dir.is_dir() {
        return Ok(service_dir);
    }
    fs::create_dir_all(&source_dir)?;
    let archive = source_dir.join("source.tar");
    let service_path = format!("service/{}/*.go", release.service);
    command(
        "git",
        &[
            "-C",
            path_arg(repository_dir)?,
            "archive",
            "--format=tar",
            "--output",
            path_arg(&archive)?,
            &release.tag,
            &service_path,
        ],
        None,
    )?;
    command(
        "tar",
        &["-xf", path_arg(&archive)?, "-C", path_arg(&source_dir)?],
        None,
    )?;
    fs::remove_file(archive)?;
    Ok(service_dir)
}

fn analyze(
    analyzer_path: &Path,
    service_dir: &Path,
    module_path: &str,
) -> GeneratorResult<Vec<MappingRow>> {
    let output = command(
        path_arg(analyzer_path)?,
        &[
            "--fast",
            "--service-dir",
            path_arg(service_dir)?,
            "--module-path",
            module_path,
        ],
        None,
    )?;
    Ok(serde_json::from_slice(&output.stdout)?)
}

fn remove_extracted_service(service_dir: &Path) -> GeneratorResult<()> {
    let source_dir = service_dir
        .parent()
        .and_then(Path::parent)
        .ok_or_else(|| format!("invalid extracted service path: {}", service_dir.display()))?;
    if source_dir.exists() {
        fs::remove_dir_all(source_dir)?;
    }
    Ok(())
}

fn persist_data_file(output_dir: &Path, service: &str, file: &SdkDataFile) -> GeneratorResult<()> {
    for release in &file.releases {
        admission::check(
            &file.module_path,
            &data::parse_canonical_version(&release.module_version)?,
        )?;
    }
    let path = output_dir.join(format!("{service}.json"));
    let mut temporary = NamedTempFile::new_in(output_dir)?;
    serde_json::to_writer_pretty(temporary.as_file_mut(), file)?;
    temporary.write_all(b"\n")?;
    temporary.as_file().sync_all()?;
    temporary
        .persist(&path)
        .map_err(|error| format!("failed to persist {}: {error}", path.display()))?;
    Ok(())
}

fn service_name(module_path: &str) -> GeneratorResult<String> {
    module_path
        .strip_prefix(SDK_MODULE_PREFIX)
        .filter(|service| !service.is_empty() && !service.contains('/'))
        .map(str::to_owned)
        .ok_or_else(|| format!("unsupported AWS service module {module_path:?}").into())
}

fn ensure_command_available(command_name: &str) -> GeneratorResult<()> {
    let args = if command_name == "go" {
        &["version"][..]
    } else {
        &["--version"][..]
    };
    command(command_name, args, None).map(|_| ())
}

fn command(command_name: &str, args: &[&str], cwd: Option<&Path>) -> GeneratorResult<Output> {
    let mut command = Command::new(command_name);
    command.args(args);
    if let Some(cwd) = cwd {
        command.current_dir(cwd);
    }
    let output = command.output()?;
    if output.status.success() {
        return Ok(output);
    }
    command_failure(command_name, &output)
}

fn command_failure<T>(command_name: &str, output: &Output) -> GeneratorResult<T> {
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    Err(format!(
        "{command_name} failed with status {}\nstdout:\n{stdout}\nstderr:\n{stderr}",
        output.status
    )
    .into())
}

fn absolute_path(path: &Path) -> GeneratorResult<PathBuf> {
    if path.is_absolute() {
        return Ok(path.to_owned());
    }
    Ok(env::current_dir()?.join(path))
}

fn path_arg(path: &Path) -> GeneratorResult<&str> {
    path.to_str()
        .ok_or_else(|| format!("path is not valid UTF-8: {}", path.display()).into())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn internal_testing_module_identity_and_versions_are_exact() {
        for version in [
            "0.1.0",
            "1.0.0-preview",
            "1.0.0-preview.1",
            "1.0.1-preview",
            "1.0.0",
        ] {
            let tag = format!("service/bedrockruntime/internal/testing/v{version}");
            assert!(is_known_nested_internal_tag(&tag), "{tag}");
            assert!(
                parse_service_tag(&tag).is_err(),
                "not a public service: {tag}"
            );
        }
        for version in ["0.1.0", "1.0.0", "1.1.4"] {
            let tag = format!("service/s3/internal/configtesting/v{version}");
            assert!(is_known_nested_internal_tag(&tag), "{tag}");
            assert!(parse_service_tag(&tag).is_err());
        }
        for tag in [
            "service/s3/internal/configtestingextra/v1.0.0",
            "service/s3/internal/configtesting/v2.0.0",
            "service/s3/public/configtesting/v1.0.0",
            "service/other/internal/testing/v1.0.0-preview.1",
            "service/bedrockruntime/public/testing/v1.0.0",
            "service/bedrockruntime/internal/testingextra/v1.0.0",
            "service/bedrockruntime/internal/testing/v2.0.0",
            "service/bedrockruntime/internal/testing/v1.0",
            "service/bedrockruntime/internal/testing/v01.0.0",
            "service/bedrockruntime/internal/testing/v1.0.0-preview.01",
            "service/bedrockruntime/internal/testing/v1.0.0+build",
            "service/bedrockruntime/internal/testing/v1.0.0/path",
            "service/bedrockruntime/v1.50.1",
        ] {
            assert!(!is_known_nested_internal_tag(tag), "{tag}");
        }
        assert!(parse_service_tag("service/bedrockruntime/v1.50.1").is_ok());
    }

    fn state(names: &[&str]) -> MappingState {
        names
            .iter()
            .map(|name| {
                (
                    ("pkg".into(), "Client".into(), (*name).into()),
                    vec![ApiMethodRefRow {
                        service: "svc".into(),
                        name: (*name).into(),
                    }],
                )
            })
            .collect()
    }

    fn release(version: &str) -> ServiceRelease {
        ServiceRelease {
            service: "test".into(),
            module_path: "github.com/aws/aws-sdk-go-v2/service/test".into(),
            version: Version::parse(version).unwrap(),
            tag: format!("service/test/v{version}"),
        }
    }

    #[test]
    fn historical_insertion_preserves_successor_snapshots() -> GeneratorResult<()> {
        for successor in [state(&["A"]), state(&["A", "B"])] {
            let first = state(&["A"]);
            let existing = ExistingService {
                module_path: release("1.0.0").module_path,
                releases: BTreeMap::from([
                    (
                        Version::parse("1.0.0")?,
                        ExistingRelease::Snapshot(first.clone()),
                    ),
                    (
                        Version::parse("1.2.0")?,
                        ExistingRelease::Delta(delta_release("1.2.0", &first, &successor)),
                    ),
                ]),
            };
            let releases = BTreeSet::from([release("1.0.0"), release("1.1.0"), release("1.2.0")]);
            let mut analyzed = BTreeMap::from([(Version::parse("1.1.0")?, state(&["B", "C"]))]);
            let rewritten = rewrite_releases(&releases, Some(&existing), &mut analyzed, false)?;
            let mut actual = MappingState::new();
            for mut delta in rewritten {
                data::validate_and_apply_release(&mut delta, &mut actual)?;
            }
            assert_eq!(actual, successor);
        }
        Ok(())
    }

    #[test]
    fn forced_replacements_do_not_replay_old_deltas_on_new_states() -> GeneratorResult<()> {
        let first = state(&["A"]);
        let last = state(&["A", "B"]);
        let existing = ExistingService {
            module_path: release("1.0.0").module_path,
            releases: BTreeMap::from([
                (
                    Version::parse("1.0.0")?,
                    ExistingRelease::Snapshot(first.clone()),
                ),
                (
                    Version::parse("1.2.0")?,
                    ExistingRelease::Delta(delta_release("1.2.0", &first, &last)),
                ),
            ]),
        };
        let releases = BTreeSet::from([release("1.0.0"), release("1.2.0")]);
        let mut analyzed = BTreeMap::from([
            (Version::parse("1.0.0")?, state(&["C"])),
            (Version::parse("1.2.0")?, last.clone()),
        ]);
        let deltas = rewrite_releases(&releases, Some(&existing), &mut analyzed, true)?;
        let mut actual = MappingState::new();
        for mut delta in deltas {
            data::validate_and_apply_release(&mut delta, &mut actual)?;
        }
        assert_eq!(actual, last);
        Ok(())
    }

    #[test]
    fn every_checked_in_history_rewrites_identically() -> GeneratorResult<()> {
        let directory = Path::new(env!("CARGO_MANIFEST_DIR")).join("data");
        for service in load_existing(&directory)?.into_values() {
            let releases = service
                .releases
                .keys()
                .map(|v| ServiceRelease {
                    service: service_name(&service.module_path).unwrap(),
                    module_path: service.module_path.clone(),
                    version: v.clone(),
                    tag: v.to_string(),
                })
                .collect();
            let rewritten =
                rewrite_releases(&releases, Some(&service), &mut BTreeMap::new(), false)?;
            let filename = format!("{}.json", service_name(&service.module_path)?);
            let original: SdkDataFile =
                serde_json::from_str(&fs::read_to_string(directory.join(filename))?)?;
            assert_eq!(rewritten, original.releases, "{}", service.module_path);
        }
        Ok(())
    }
}
