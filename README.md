# CloudCover

CloudCover analyzes supported cloud SDK calls and Terraform provider entrypoints to generate AWS IAM policy templates.

Terraform analysis uses local configuration and bundled provider mappings without running a plan or apply. Review resource placeholders, conditional requirements and downstream coverage diagnostics before using the output; it does not prove the exact permissions needed for a particular plan.

## Installation

Install the command with [Homebrew](https://brew.sh/) on macOS or Linux:

```sh
brew install cyruscook/tap/cloudcover
```

Alternatively, install with [cargo-binstall](https://github.com/cargo-bins/cargo-binstall#installation):

```sh
cargo binstall cloudcover-cli
```

## Usage: Terraform

Terraform analysis requires an initialized root module with
`.terraform.lock.hcl`. Roots that call child modules also require
`.terraform/modules/modules.json`; Terraform normally omits this manifest when
there are no module calls:

```sh
cloudcover policy --language terraform ./path/to/root-module
```

CloudCover analyzes the root module and every reachable child module recorded in
the initialized Terraform module manifest, including remote modules. The command
writes an AWS IAM policy as JSON to standard output by default.

The default policy covers create, read, update, and delete. For a plan, use
`--lifecycle read` to export the AWS provider permissions for managed-resource
refresh and data-source reads.

```sh
cloudcover policy --language terraform --lifecycle read ./path/to/root-module
```

Combine operations with commas, such as `--lifecycle create,read,update`, or
repeat `--lifecycle`. Each operation includes the AWS calls made by its
provider handler, including shared helper calls. Data sources contribute only
when `read` is selected. The selection covers provider operations for the
configuration. Terraform backend access and state locking need separate
permissions.

Terraform AWS provider v6.75.0 mappings are withheld entirely. Its InfluxDB
create handlers can restore from a backup, but the public flat API-list contract
cannot retain request applicability or enforce the provider's `NEW_RESOURCE`
restriction. Version lookup and policy generation reject v6.75, including mixed
requests and every lifecycle selection. The snapshot is absent from packaged JSON,
Rust mappings and the data browser; source generation refuses to publish it.
No subset of that version is presented as supported.

Use a genuinely matching supported provider release, or author and review the
v6.75 policy separately. Do not relabel a v6.75 configuration as an older version.
For an actual restore, explicitly set `restore_mode = "NEW_RESOURCE"` and enforce
`timestream-influxdb:RestoreMode = NEW_RESOURCE` on a concrete backup ARN.
See the [publication boundary and source review](docs/terraform-675-source-review.md).

Use `--format terraform` to write a Terraform `aws_iam_policy_document` data
source in HCL. The same lifecycle selection applies.

```sh
cloudcover policy --language terraform --lifecycle read --format terraform ./path/to/root-module
```

## Usage: Go

Run `cloudcover` with the path to a Go project:

```sh
cloudcover policy --language go ./path/to/project
```

## Usage: JavaScript/TypeScript

Run `cloudcover` with a JavaScript or TypeScript project that has a local
`typescript` package and installed AWS SDK v3 client packages:

```sh
cloudcover policy --language javascript ./path/to/project
cloudcover policy --language typescript ./path/to/project
```

JavaScript and TypeScript analysis requires Node.js on `PATH`.

Review stderr diagnostics before using a generated policy. For the reviewed
request-dependent direct links, ordinary output omits optional grants and
explains their applicability. `--include-conditional` explicitly includes them
in either output format; review request parameters and resource scopes first.
AppStream PassRole remains diagnostic-only and requires a separate manual grant
for a concrete validated role ARN and the documented service condition.
See [direct authorization review](docs/sar-authorization-review.md) for the exact
tuples, advanced-use limitations, and the library review API.

AWS SDK v3 support includes `@aws-sdk/lib-dynamodb` document commands,
`DynamoDBDocument` convenience methods, and pagination helpers, alongside the
low-level `@aws-sdk/client-*` packages. Mappings use the installed exact package
versions; for example, document `GetCommand` requires DynamoDB `GetItem`
permissions.
When present, `tsconfig.json` or `jsconfig.json` sets the project entrypoints.

## Usage: Python (boto3)

Run CloudCover with the Python environment that contains your project's boto3
and botocore. For a project with a virtual environment:

```sh
CLOUDCOVER_PYTHON=./.venv/bin/python cloudcover policy --language python .
```

CloudCover defaults to `python3` on Unix and `python` on Windows. It parses
`.py` files and resolves low-level client calls against the selected
interpreter's installed botocore models. For example,
`boto3.client("s3").list_objects_v2(Bucket="reports")` requires
`s3:ListBucket`. Literal service names, import aliases and clients created
through a boto3 session are supported. High-level resources, transfer helpers,
and dynamically selected methods fall outside this analysis.

## Usage: Ruby (AWS SDK v3)

Install your project's bundled gems and run from the project directory with
Ruby 2.7 or later on `PATH`:

```sh
bundle install
cloudcover policy --language ruby .
```

CloudCover parses `.rb` files and reads the generated operation models in the
installed service gems, including the STS model in `aws-sdk-core`. For
example, `Aws::States::Client.new.start_execution(...)`
maps to `states:StartExecution`. When a Bundler lockfile is present, CloudCover
uses its service gem versions. It looks in RubyGems paths and the bundle under
`vendor/bundle` or `BUNDLE_PATH`. Without a lockfile it uses the newest
installed stable version of each service gem when available.

Both analyzers work offline with the installed SDKs and support JSON and
`--format terraform`. Calls through application wrappers, clients shared
across files, metaprogramming, or dynamic imports can escape static analysis.
A recognized call with an unavailable SDK model or
an unresolved authorization mapping stops policy generation.

## Scheduled mapping updates

GitHub Actions refreshes Terraform AWS provider data and the AWS SDK mappings
daily. Each workflow tests changed data and creates or updates a dedicated
automation PR; runs with no data changes do not create a commit or PR.

| Mapping | Daily schedule (UTC) | Manual generation |
| --- | --- | --- |
| Terraform AWS provider | 06:17 | Exact `version`, inclusive `from`/`to` range, or all stable releases |
| AWS SDK Go v1 | 06:37 | All stable v1 releases from a fresh bare SDK clone |
| AWS SDK Go v2 | 06:47 | Exact service `tag` (for example, `service/s3/v1.104.0`), or all stable service releases |
| AWS SDK JavaScript/TypeScript v3 | 06:57 | All stable current and historical client package releases |

Run these workflows from the repository's Actions tab using **Run workflow**.
Scheduled Go v2 and JavaScript/TypeScript updates retain recorded histories and
report known withheld releases separately; manual generation remains strict.
Go v1 regenerates its complete history because its generator replaces the output.
JavaScript and TypeScript share the same SDK mapping data and update workflow.
