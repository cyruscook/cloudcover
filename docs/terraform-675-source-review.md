# Terraform AWS v6.75.0 source review

This supersedes the generated output proposed in #115 at
`739ebc6128c94042412fada8e406d7bd694bf8ae`. It does not modify that bot branch.
The upstream tag resolves to HashiCorp commit
`1a255867a555566ae80f4af1ccc930e775c941c7`.

## List interception

[Registration and dispatch](https://github.com/hashicorp/terraform-provider-aws/blob/1a255867a555566ae80f4af1ccc930e775c941c7/internal/provider/framework/wrap.go)
installs list tag interceptors only when the registration enables Tags.
The reviewed protocol files are byte-identical to v6.74.0. The existing bounded
adapter now accepts these two exact clean upstream commits; file hashes and whole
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
routes User only to ListUserTags. Tests retain that fallback and a Role control;
the fix does not erase direct tag calls or prune arbitrary switches.

## Review of all 28 proposed upserts

Names below are AWS API operations, not a declaration that IAM authorization is
known. CRUD means the individual create/read/update/delete rows (four rows).
Provider sources are linked at the exact commit above.

| Entrypoint | Rows | Source conclusion |
| --- | ---: | --- |
| IAM User list | 1 | GetUser + ListUsers. Remove all eight tag APIs. |
| [DevOps Agent asset-file list](https://github.com/hashicorp/terraform-provider-aws/blob/1a255867a555566ae80f4af1ccc930e775c941c7/internal/service/devopsagent/asset_file_list.go) | 1 | No Tags registration. Keep ListAssetFiles/GetAssetFile and conditional GetAsset/GetAgentSpace error disambiguation; remove ListTagsForResource. |
| [SMS association list](https://github.com/hashicorp/terraform-provider-aws/blob/1a255867a555566ae80f4af1ccc930e775c941c7/internal/service/pinpointsmsvoicev2/protect_configuration_association_list.go) | 1 | No Tags registration. DescribeConfigurationSets only. The tag-enabled plain protect-configuration remains a positive control. |
| [EBS default encryption list](https://github.com/hashicorp/terraform-provider-aws/blob/1a255867a555566ae80f4af1ccc930e775c941c7/internal/service/ec2/ebs_encryption_by_default_list.go) | 1 | No Tags registration. GetEbsEncryptionByDefault only; remove DescribeTags. |
| [EFS mount-target list](https://github.com/hashicorp/terraform-provider-aws/blob/1a255867a555566ae80f4af1ccc930e775c941c7/internal/service/efs/mount_target_list.go) | 1 | No Tags registration. Keep DescribeMountTargets and full-resource DescribeMountTargetSecurityGroups; remove ListTagsForResource. |
| [Continuum collector list/CRUD](https://github.com/hashicorp/terraform-provider-aws/blob/1a255867a555566ae80f4af1ccc930e775c941c7/internal/service/continuum/collector.go) | 5 | No tag registration. List: GetCollector/ListCollectors. Create: CreateCollector/GetCollector. Read: GetCollector. Update: UpdateCollector. Delete: DeleteCollector/GetCollector. Keep all, including waiter/error branches. |
| [Continuum integration list/CRUD](https://github.com/hashicorp/terraform-provider-aws/blob/1a255867a555566ae80f4af1ccc930e775c941c7/internal/service/continuum/integration.go) | 5 | List: ListIntegrations. Create: CreateIntegration/GetIntegration. Read: GetIntegration. Update: GetIntegration/UpdateIntegration. Delete: DeleteIntegration. No tag registration. Keep all. |
| [EventBridge V2 bus list/CRUD](https://github.com/hashicorp/terraform-provider-aws/blob/1a255867a555566ae80f4af1ccc930e775c941c7/internal/service/eventbridgev2/event_bus.go) | 5 | ARN tags enabled. Keep list DescribeEventBus/ListEventBuses/ListTagsForResource. Keep create CreateEventBus/DescribeEventBus and delete DeleteEventBus/DescribeEventBus. Add wrapper ListTagsForResource to read and TagResource/UntagResource to update, retaining DescribeEventBus/UpdateEventBus. |
| [Timestream InfluxDB backup data-source/list/CRUD](https://github.com/hashicorp/terraform-provider-aws/blob/1a255867a555566ae80f4af1ccc930e775c941c7/internal/service/timestreaminfluxdb/db_backup.go) | 6 | Data-source ListDbBackups; list GetDbBackup/ListDbBackups/ListTagsForResource. Create CreateDbBackup/GetDbBackup; delete DeleteDbBackup/GetDbBackup. Add read ListTagsForResource beside GetDbBackup. Update is tags-only: TagResource/UntagResource, not an empty/no-call row. |
| [InfluxDB cluster create](https://github.com/hashicorp/terraform-provider-aws/blob/1a255867a555566ae80f4af1ccc930e775c941c7/internal/service/timestreaminfluxdb/db_cluster.go) | 1 | Keep CreateDbCluster/GetDbCluster and the new RestoreFromDbBackup branch. |
| [InfluxDB instance create](https://github.com/hashicorp/terraform-provider-aws/blob/1a255867a555566ae80f4af1ccc930e775c941c7/internal/service/timestreaminfluxdb/db_instance.go) | 1 | Keep CreateDbInstance/GetDbInstance and RestoreFromDbBackup. |

The nine corrections versus #115 are three already-corrected v6.74 list rows,
two newly untagged list rows and four managed-resource rows. Other proposed API
sets are retained. Historical generated releases are not rewritten.

## Terraform create/restore policy hold

The API evidence above is not sufficient to render a safe Terraform restore
grant. The v6.75 cluster and instance Create handlers call RestoreFromDbBackup
only when a restore block is present; both explicitly reject REPLACE_EXISTING
([cluster](https://github.com/hashicorp/terraform-provider-aws/blob/1a255867a555566ae80f4af1ccc930e775c941c7/internal/service/timestreaminfluxdb/db_cluster.go#L570),
[instance](https://github.com/hashicorp/terraform-provider-aws/blob/1a255867a555566ae80f4af1ccc930e775c941c7/internal/service/timestreaminfluxdb/db_instance.go#L631)).
AWS documents that mode as destructive and provides an IAM mode restriction:
[restore guide](https://docs.aws.amazon.com/timestream/latest/developerguide/influxdb2-customer-managed-backup-restore.html),
[action and condition reference](https://docs.aws.amazon.com/service-authorization/latest/reference/list_timestream-influxdb.html).

The current Terraform analyzer returns only type/lifecycle and provider version.
It retains neither restore presence nor mode. API flattening also loses caller
origin. Adding an unconditioned restore grant, inferring omitted inputs, or
silently deleting the call would therefore be unsafe. No automatic Terraform
restore grant is supported by this patch.

The CLI holds both v6.75 resource Create entries before flattening (even if their
restore evidence is missing), and any Terraform mapping that contains the restore
operation. A policy-statement check also rejects the restore action or ambiguous
wildcard actions introduced by a future carrier. JSON and HCL use that check
before returning any output. Mixed requests fail as a whole, and conditional
opt-in cannot override the hold. Explicit known NEW_RESOURCE configuration is
held too, because the analyzer cannot establish it from the retained model.

Supported fallback: select only the separate non-create lifecycles actually
needed, then review their existing coverage limitations. This does not fix the
four inherited tag omissions described below. Create/restore policies must be
authored and reviewed separately. For an actual restore, explicitly configure
restore_mode NEW_RESOURCE and scope the manual grant to the concrete backup ARN
with an enforced StringEquals timestream-influxdb:RestoreMode = NEW_RESOURCE
condition. Ordinary creation must not acquire restore access by default.

Generated mapping bytes retain every actual provider API call as reference
evidence. Independent SDK/API policy interfaces retain their existing behavior;
they receive explicit operations and cannot recover Terraform provenance after
flattening. Library consumers must not bypass the Terraform CLI hold by treating
the flat mapping as a reviewed create policy. Supporting automatic restore will
require request evidence and origin-aware, enforced IAM constraints, not a global
exception for RestoreFromDbBackup.

## Native framework resource hooks

The new resources expose inner CRUD handlers, but actual provider dispatch runs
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
the same wrapper boundary, but those four rows were not changed by #115. They
need a separate bounded source/data review; this repair neither rewrites that
history nor certifies those inherited mappings as complete.

## Validation boundary

Controlled executable fixtures cover identity-only, full users with nil/empty/
present tags, actual User/Role fallback, retained direct tags and parent-error
reads, and native tag read/update interception. They use recording clients only.
Real-source receipt tests verify both reviewed tags and reject file drift.
Mapping tests verify real generated rows; public provider tests exercise JSON and
parsed/round-tripped HCL, both conditional modes, and mixed unknown rejection.

The user-facing Terraform CLI still rejects list queries, including .tfquery.hcl,
.tfquery.json and list blocks in .tf. New-version regressions test this rejection
with empty stdout and managed-resource read parity through the actual CLI.
These source mappings do not implement list-query analysis or request-argument
inference. Conditional source branches are conservatively unioned.
The pinned `events` document explicitly indexes the `eventbridgev2` SDK name on
its operations, including the tag calls. EventBridge V2 therefore has positive
CLI coverage using `events` permissions; a missing same-name service document is
not evidence of an authorization gap. Continuum's operations, in contrast, lack
direct authorization evidence and remain whole-request errors.

The generated manifest retains the repository's `legacy_unverified` source
classification; local exact-tag/source receipts do not silently upgrade that
public provenance claim. Mapping an SDK API is distinct from resolving its IAM
authorization. New operations absent from the pinned SAR remain incomplete and
must reject whole policy rendering. No live AWS execution was performed. SAR
guards, raw checksum pairs and publication boundaries are unchanged; the held SAR
draft is not cleared by this provider-source repair.
