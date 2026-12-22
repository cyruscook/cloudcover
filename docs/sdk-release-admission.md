# Subscription SDK release admission

This source-only boundary defers whole SDK releases while the new subscription
tag authorization is unreviewed. It does not remove IAM calls from apparently
supported releases. It supplements, and is independent of, the caller-aware
provider hold in #119.

| Exact SDK identity | Held from version | Existing releases retained |
| --- | --- | --- |
| `github.com/aws/aws-sdk-go-v2/service/marketplacereporting` | 1.17.0 | 93 |
| `github.com/aws/aws-sdk-go-v2/service/partnercentralanalytics` | 1.0.0 | None; new module |
| `@aws-sdk/client-marketplace-reporting` | 3.1185.0 | 352 |
| `@aws-sdk/client-partnercentral-analytics` | 3.1185.0 | None; new package |

Each SDK crate carries its own `release-admission.json`. The generator, raw-data
validator and build script read that same policy; the builder emits its version
bounds into private constants used by public exact-version lookups. Package and
version match together; unrelated SDKs with the same version remain unchanged.
Later versions of the held clients also require review. Removing a hold is an
explicit source change, not a consequence of a newly published upstream alias.

The evidence boundary is main `a725c9677a7a74a41d572fef9cd79046f0f56bc4`,
Go #117 `4e06a5c8a7c466d6b105b9d373844f436f9188ab`, and JS #118
`229205de98919b437f83f259d37bd5f799a97ef8`. Official Go source at
`1426a866032c53deeb83264e7e5b10ab72007653` and the integrity-verified JS
3.1185.0 packages establish DataSubscription inputs. The production SAR pin
instead resolves five tag/list families to unrelated ARN families. Analytics
ListTagsForResource separately introduces an unreviewed global listing path.
No new DataSubscription authorization, dependent action or condition is inferred.

## Failure behavior

Normal/manual generators preflight the complete selection before analysis or
output replacement. A mixed selection containing a held release fails; it does not
publish safe-looking partial output or silently fall back to an older release.
The Terraform generator checks the resolved Go module request against the same
holds before selecting a compatible snapshot. Unavailable, unheld versions keep
the existing newest-not-newer fallback. The cache identity includes these hold
bounds so analyses made under an earlier decision cannot bypass the handoff.
JS latest-mode error skipping occurs after this preflight and cannot swallow it.
The scheduled JS proposal path retains its separate shipped-history baseline:
known held releases are reported as whole-release deferrals, never included in
the proposed carrier. Unknown faults still fail before output replacement.
Go also rejects contaminated existing histories before writing any service.

Raw-history validation and static builds reject a held version even if its
mapping delta is empty. There is no partial compiled table. Public Rust exact
lookups return their existing `None`; higher-level callers retain the established
unsupported-version errors. The current checked-in histories and raw pair remain
unchanged, so every existing supported release stays available. A policy request
requiring a held release fails as a whole, including mixed requests and both
output formats and conditional modes.

The existing metadata contract command enforces admission before reproducing
sidecar manifests. Sidecars now record the admission policy and modified extractor hashes;
coverage remains `legacy_unverified`. This does not upgrade upstream attestation.

## Packaged raw data and limits

A read-only check inspects the actual `.crate` carrier, binds its policy bytes to
this reviewed source tree, validates every contained raw history and compares its
raw-data digest/count/index with its included manifest:

```sh
python3 tools/metadata_contracts.py --package-archive path/to/sdk.crate
```

It never extracts tar member paths or authorizes publication. Normal generation,
metadata validation and verified Cargo builds reject the four candidate releases.
The source PR itself contains only the unchanged historical data; its two actual
package payloads can be checked with the command above. Existing CI validation
will reject #117/#118 after this source boundary lands, pending a separately
reviewed disposition or explicit withholding of the four releases. The Terraform workflow handles only its typed known-release deferral as a
successful no-update outcome. Unexpected faults remain failures; write-token
steps and permissions are unchanged. The already merged JS scheduled path is
retained.

There is no universal protection for arbitrary raw JSON readers or a hand-built
archive used without admission. In the tested Cargo version, failed verification
does not produce the final `.crate` artifact. Raw SDK consumers must require
successful admission rather than ignore an error, select
the previous version automatically, or flatten a rejected snapshot. The archive
check is an explicit local check, not a newly installed release gate. This patch
does not approve either complete SDK update, any new grant, or the held SAR
refresh, and it is not a general IAM semantic audit of unrelated changes.
