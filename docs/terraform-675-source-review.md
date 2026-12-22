# Terraform AWS v6.75.0 source review

The complete v6.75 snapshot remains withheld from publication. The upstream tag resolves to HashiCorp commit
`1a255867a555566ae80f4af1ccc930e775c941c7`.

## List interception

[Registration and dispatch](https://github.com/hashicorp/terraform-provider-aws/blob/1a255867a555566ae80f4af1ccc930e775c941c7/internal/provider/framework/wrap.go)
installs list tag interceptors only when the registration enables Tags.
The reviewed protocol files are byte-identical to v6.74.0. The bounded
adapter accepts these two exact clean upstream commits; file hashes and whole
checkout checks still apply. Unknown or changed list protocols retain conservative
traversal rather than inherit a proof of unreachable code.

The [IAM User registration](https://github.com/hashicorp/terraform-provider-aws/blob/1a255867a555566ae80f4af1ccc930e775c941c7/internal/service/iam/service_package_gen.go)
selects tag type User.
[Its list handler](https://github.com/hashicorp/terraform-provider-aws/blob/1a255867a555566ae80f4af1ccc930e775c941c7/internal/service/iam/user_list.go)
calls ListUsers and, for IncludeResource, findUserByName/GetUser.
[Flattening](https://github.com/hashicorp/terraform-provider-aws/blob/1a255867a555566ae80f4af1ccc930e775c941c7/internal/service/iam/user.go)
sets TagsOut to Some even for empty/nil tags, before SetResult. Identity-only
results skip tag interception; error paths do not reach SetResult. Thus normal
list output needs GetUser and ListUsers, without any List*Tags call.
If a real typed fallback is reached elsewhere, the
[dispatcher](https://github.com/hashicorp/terraform-provider-aws/blob/1a255867a555566ae80f4af1ccc930e775c941c7/internal/service/iam/tags_gen.go)
routes User only to ListUserTags. Direct tag calls and arbitrary switches retain
conservative traversal.

## Source operation evidence

Names below are AWS API operations, not a declaration that IAM authorization is
known. CRUD refers to the individual create/read/update/delete handlers.
Provider sources are linked at the exact commit above.

| Entrypoint | Source conclusion |
| --- | --- |
| IAM User list | GetUser + ListUsers. Tag reads are unreachable on ordinary list results. |
| [DevOps Agent asset-file list](https://github.com/hashicorp/terraform-provider-aws/blob/1a255867a555566ae80f4af1ccc930e775c941c7/internal/service/devopsagent/asset_file_list.go) | No Tags registration. ListAssetFiles/GetAssetFile and conditional GetAsset/GetAgentSpace error disambiguation; no ListTagsForResource. |
| [SMS association list](https://github.com/hashicorp/terraform-provider-aws/blob/1a255867a555566ae80f4af1ccc930e775c941c7/internal/service/pinpointsmsvoicev2/protect_configuration_association_list.go) | No Tags registration. DescribeConfigurationSets only. The plain protect-configuration registration enables tags. |
| [EBS default encryption list](https://github.com/hashicorp/terraform-provider-aws/blob/1a255867a555566ae80f4af1ccc930e775c941c7/internal/service/ec2/ebs_encryption_by_default_list.go) | No Tags registration. GetEbsEncryptionByDefault only; no DescribeTags. |
| [EFS mount-target list](https://github.com/hashicorp/terraform-provider-aws/blob/1a255867a555566ae80f4af1ccc930e775c941c7/internal/service/efs/mount_target_list.go) | No Tags registration. DescribeMountTargets and full-resource DescribeMountTargetSecurityGroups; no ListTagsForResource. |
| [Continuum collector list/CRUD](https://github.com/hashicorp/terraform-provider-aws/blob/1a255867a555566ae80f4af1ccc930e775c941c7/internal/service/continuum/collector.go) | No tag registration. List: GetCollector/ListCollectors. Create: CreateCollector/GetCollector. Read: GetCollector. Update: UpdateCollector. Delete: DeleteCollector/GetCollector. Includes waiter/error branches. |
| [Continuum integration list/CRUD](https://github.com/hashicorp/terraform-provider-aws/blob/1a255867a555566ae80f4af1ccc930e775c941c7/internal/service/continuum/integration.go) | List: ListIntegrations. Create: CreateIntegration/GetIntegration. Read: GetIntegration. Update: GetIntegration/UpdateIntegration. Delete: DeleteIntegration. No tag registration. |
| [EventBridge V2 bus list/CRUD](https://github.com/hashicorp/terraform-provider-aws/blob/1a255867a555566ae80f4af1ccc930e775c941c7/internal/service/eventbridgev2/event_bus.go) | ARN tags enabled. List: DescribeEventBus/ListEventBuses/ListTagsForResource. Create: CreateEventBus/DescribeEventBus. Delete: DeleteEventBus/DescribeEventBus. Read includes wrapper ListTagsForResource; Update includes conditional TagResource/UntagResource and DescribeEventBus/UpdateEventBus. |
| [Timestream InfluxDB backup data-source/list/CRUD](https://github.com/hashicorp/terraform-provider-aws/blob/1a255867a555566ae80f4af1ccc930e775c941c7/internal/service/timestreaminfluxdb/db_backup.go) | Data-source ListDbBackups; list GetDbBackup/ListDbBackups/ListTagsForResource. Create CreateDbBackup/GetDbBackup; delete DeleteDbBackup/GetDbBackup. Read includes ListTagsForResource and GetDbBackup. Update is tags-only: TagResource/UntagResource, not an empty/no-call row. |
| [InfluxDB cluster create](https://github.com/hashicorp/terraform-provider-aws/blob/1a255867a555566ae80f4af1ccc930e775c941c7/internal/service/timestreaminfluxdb/db_cluster.go) | CreateDbCluster/GetDbCluster or the request-dependent RestoreFromDbBackup branch. |
| [InfluxDB instance create](https://github.com/hashicorp/terraform-provider-aws/blob/1a255867a555566ae80f4af1ccc930e775c941c7/internal/service/timestreaminfluxdb/db_instance.go) | CreateDbInstance/GetDbInstance or request-dependent RestoreFromDbBackup. |

## Publication boundary: complete v6.75 snapshot withheld

The v6.75 cluster and instance Create handlers call RestoreFromDbBackup only
when a restore block is present and reject REPLACE_EXISTING
([cluster](https://github.com/hashicorp/terraform-provider-aws/blob/1a255867a555566ae80f4af1ccc930e775c941c7/internal/service/timestreaminfluxdb/db_cluster.go#L570),
[instance](https://github.com/hashicorp/terraform-provider-aws/blob/1a255867a555566ae80f4af1ccc930e775c941c7/internal/service/timestreaminfluxdb/db_instance.go#L631)).
AWS documents that mode as destructive and provides an IAM mode restriction:
[restore guide](https://docs.aws.amazon.com/timestream/latest/developerguide/influxdb2-customer-managed-backup-restore.html),
[action and condition reference](https://docs.aws.amazon.com/service-authorization/latest/reference/list_timestream-influxdb.html).

A CLI-only hold is insufficient. The public model is an iterable API-name list;
its raw JSON and serialized provider mappings have no request applicability,
unsupported-entry status, concrete backup scope or enforceable mode condition.
Flattening discards Terraform origin, so the ordinary API renderer cannot recover
those restrictions. Deleting just the call, using an empty API list, an invented
sentinel, or retaining a grant with a warning would be unsafe. A per-entry schema
change needs independent review of every existing consumer and legacy decoder.

The flat metadata contract therefore withholds the complete v6.75 snapshot. There is no v6.75
JSON delta in the package, no indexed Rust version and no browser snapshot. Public
lookup returns Unknown; AwsProvider rejects the requested version before returning
any mapping. CLI requests fail with empty stdout, including mixed resources,
JSON/HCL, both conditional modes, and every lifecycle selection. No apparently
safe subset is exposed. No public enum, error shape or mapping schema changes.

Default generation recovers interrupted publication, then rejects the exact
v6.75 selection before analysis.
Shared Rust data validation also rejects that version even if restore evidence
is missing or a false unsupported marker is supplied. Any future flat mapping
containing RestoreFromDbBackup is rejected as a complete snapshot, including an
ambiguous service spelling. This is enforced for raw inputs, cached snapshots,
replacements and the standalone Go analyzer's JSON output. Metadata contracts
check the same boundary. Nothing silently drops the reachable API call.

Scheduled discovery explicitly uses `--all --defer-known-withheld`. The same
typed admission rule defers the complete v6.75 release and reports `deferred`
when no snapshot is prepared. It does not claim that the latest provider is
supported. Manual exact selection and default `--all` stay strict. Deferral
first checks the recorded metadata manifests without rewriting them, and
still validates existing data and recovery state; corrupt inputs, unknown
restore evidence, discovery failures and analysis/publication faults remain
errors. Other selected releases still undergo full analysis and atomic output
validation. The existing manifest, tests and publication gates remain required;
the selection report never authorizes a push or a partial release.

| Public surface | Result |
| --- | --- |
| SDK crate provider_versions / sdk_method_mappings | v6.75 absent / Unknown; older snapshots unchanged. |
| SDK row/api iterators and packaged data/*.json | No v6.75 mapping is available to flatten. |
| AwsProvider list_sdks / sdk_method_mappings and serialized mappings | v6.75 absent / unsupported-version error; no partial Vec. |
| CLI policy, JSON and HCL | Whole v6.75 request rejected, including non-create lifecycles. |
| Site-data generate / Terraform JSON browser files | Latest remains v6.74; no v6.75 index or stale version file. |
| Rust generator and standalone Go analyzer | Refuse unsafe complete output, rather than emit a partial snapshot. |
| Explicit SDK/API operation interfaces and independent IAM evidence | Existing contract unchanged; no fabricated request or condition. |

Supported fallback: use a genuinely matching supported provider release, or
review and author v6.75 permissions separately. Do not edit a lock file to apply
v6.74 mappings to v6.75 code. An actual manual restore must explicitly configure
NEW_RESOURCE and use the concrete backup ARN with an enforced StringEquals
condition on timestream-influxdb:RestoreMode. Automatic v6.75 policy generation
remains unsupported until a reviewed request/origin-aware contract exists.

## Native framework resource hooks

These resources expose inner CRUD handlers, but actual provider dispatch runs
[transparent tag interception](https://github.com/hashicorp/terraform-provider-aws/blob/1a255867a555566ae80f4af1ccc930e775c941c7/internal/provider/framework/tags_interceptor.go).
After a successful non-null Read with no context TagsOut it calls ListTags.
Before Update, changed tags call UpdateTags (conditional TagResource and
UntagResource). Create passes tags inline; Delete has no tag hook.
Backup inherits
[withNoOpUpdate](https://github.com/hashicorp/terraform-provider-aws/blob/1a255867a555566ae80f4af1ccc930e775c941c7/internal/framework/with_noop_update.go),
which copies plan to state; wrapper calls remain reachable.

For exactly these two registrations, the analyzer adds the actual servicePackage
helper roots for read/update, using the existing SDK mapping traversal. It does
not hardcode permission names. Receipt hashes bind wrapper, interception, embedded
handler, registration, resource and tag helpers. Missing, ambiguous or changed
evidence rejects generation rather than produce an incomplete/permissionless
summary. Future releases need source review before this bounded adapter extends.
This is not a general fix for every historical framework wrapper.
In particular, the inherited InfluxDB cluster/instance read/update rows omit
these native tag hooks too. Their tagged registrations and inner handlers show
the same wrapper boundary. Those four historical rows need a separate bounded
source/data review; they are not certified as complete.

## Authorization limits

The user-facing Terraform CLI still rejects list queries, including .tfquery.hcl,
.tfquery.json and list blocks in .tf. Withheld-version policy requests fail with empty stdout; supported historical
versions retain managed-resource analysis.
These source mappings do not implement list-query analysis or request-argument
inference. Conditional source branches are conservatively unioned.
The pinned `events` document explicitly indexes the `eventbridgev2` SDK name on
its operations, including the tag calls. EventBridge V2 therefore has positive
operation evidence using `events` permissions; its v6.75 Terraform snapshot is
withheld. A missing same-name service document is not evidence of a gap.
Continuum's operations lack direct authorization evidence. Their v6.75 Terraform
entrypoints are also unavailable with the complete withheld snapshot.

The manifest retains the repository's `legacy_unverified` source
classification; local exact-tag/source receipts do not silently upgrade that
public provenance claim. Mapping an SDK API is distinct from resolving its IAM
authorization. New operations absent from the pinned SAR remain incomplete and
must reject whole policy rendering. This provider-source evidence does not resolve the separate SAR authorization
review.
