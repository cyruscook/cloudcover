# Subscription SDK release admission

Whole SDK releases are withheld while their subscription tag authorization is
unreviewed. Individual IAM calls are not deleted from apparently supported
releases. SDK admission is separate from the provider's permission dispositions.

| Exact SDK identity | Held from version |
| --- | --- |
| `github.com/aws/aws-sdk-go-v2/service/marketplacereporting` | 1.17.0 |
| `github.com/aws/aws-sdk-go-v2/service/partnercentralanalytics` | 1.0.0 |
| `@aws-sdk/client-marketplace-reporting` | 3.1185.0 |
| `@aws-sdk/client-partnercentral-analytics` | 3.1185.0 |

Each crate's `release-admission.json` supplies the same package/version bounds
to generation, raw-history validation, static builds and public exact lookups.
Later versions of these clients also require review. A new upstream alias does
not remove a hold. Unrelated clients with the same version are unaffected.

Official Go source at `1426a866032c53deeb83264e7e5b10ab72007653` and JS
3.1185.0 package models establish DataSubscription inputs. The pinned SAR instead
resolves five tag/list families to unrelated ARN families. Analytics
ListTagsForResource separately introduces an unreviewed global listing path.
Request selectors do not establish IAM resource scope, dependencies or conditions.

## Generation and policy behavior

Normal/manual generation rejects an entire selection containing a held release.
Go's scheduled `--all --defer-known-withheld` mode and JS's `--scheduled` mode
report known whole-release deferrals while retaining shipped histories and
preparing unaffected additions. Known-only no-ops do not replace data. Invalid
discovery, corrupt or held existing data, and unexpected analysis errors remain
failures. Reports are bounded proposals, not semantic approval or publication
authority. Go prepares all analysis before replacing service files; publication
retains its existing per-file atomic IO boundary, not a multi-file transaction.

The Terraform generator checks the requested Go module version before compatible
snapshot selection. Unavailable unheld versions retain newest-not-newer fallback;
held requests cannot fall back to an older accepted version or reuse a pre-hold
analysis cache. Raw validation and static builds reject held releases even when
their mapping delta is empty. Public Rust lookups return `None`; provider and CLI
requests fail as a whole, including mixed requests and both output formats.

## Packaged raw data

Inspect an actual crate archive against the reviewed source policy and its
included raw-data digest, release count and snapshot index:

```sh
python3 tools/metadata_contracts.py --package-archive path/to/sdk.crate
```

This read-only check never extracts archive paths or authorizes publication.
Metadata sidecars bind policy and extractor hashes; `legacy_unverified` coverage
does not attest historical upstream completeness. Verified Cargo builds enforce
admission. Arbitrary raw JSON readers, unverified hand-built archives or callers
that ignore admission errors are outside this boundary. Consumers must require
successful admission rather than flatten rejected data or silently select an
older release. SDK admission does not qualify new IAM grants or the SAR refresh.
