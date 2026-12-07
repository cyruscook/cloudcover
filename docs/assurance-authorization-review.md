# Assurance evidence and request holds

Run [47273255640](https://github.com/cyruscook/cloudcover/actions/runs/47273255640)
on `a725c9677a7a74a41d572fef9cd79046f0f56bc4` failed an evidence assertion,
not an escaped policy grant. The test assumed action-only SAR evidence on every
snapshot. Existing manual-review holds already rejected AcceptInvitation,
CreateEnvironment and UpdateEnvironment in both formats and conditional modes.
Publication and write-token steps were skipped.

## Primary-source review, 2026-12-04

| Operation | Request and authorization evidence | Conservative disposition |
| --- | --- | --- |
| AcceptInvitation | [API](https://docs.aws.amazon.com/assurance/latest/APIReference/API_AcceptInvitation.html) and botocore input accept only `environmentArn`; the API documents `iam:CreateServiceLinkedRole`. The SAR operation record instead links `iam:PassRole` with `iam:PassedToService=assurance.amazonaws.com`. [Cross-account documentation](https://docs.aws.amazon.com/assurance/latest/userguide/cross-account-assessments.html) describes automatic service-linked-role setup. | Conflicting sources. A concrete environment ARN does not resolve the conflict. Keep the whole request unsupported; infer neither grant. |
| CreateEnvironment | [API](https://docs.aws.amazon.com/assurance/latest/APIReference/API_CreateEnvironment.html) has optional `operatorRole`, `identityStore.identityCenterRole`, and tags. [IAM guide](https://docs.aws.amazon.com/assurance/latest/userguide/security-iam-service-with-iam.html) ties PassRole to supplied roles with the exact service condition; tags require TagResource. It also describes service-linked-role creation. | A literal ARN is not a complete authorization review. Omitted and unresolved inputs do not establish permissionless behavior. Keep the whole request blocked, with no inferred roles, tags or additional dependent grants. |
| UpdateEnvironment | [API](https://docs.aws.amazon.com/assurance/latest/APIReference/API_UpdateEnvironment.html) has optional `operatorRole` and `identityStore.config.identityCenterRole`; omission can preserve existing configuration. | Keep the whole request blocked for explicit, omitted and unresolved values. No ARN or condition is synthesized. |
| StartResourceActivitiesQuery, GetResourceActivitiesQueryResults | Unknown on the production pin; the candidate adds same-name operation/action links. Those two paths were explicitly unresolved in the existing SDK review. | Preserve UnknownApiMethod when absent. If mapped, require separate operation/request/resource review and block the whole policy. Reference evidence stays available. |

SDK analysis retains operation identities, not these request arguments. There is
no new request-value interpreter or opt-in permission grant. Bare and reviewed
JSON/HCL APIs reject the held operations, including mixed requests. Independent
GetEnvironment/ListEnvironments reference policies retain their behavior. The
Gateway and other SAR holds are unchanged.

The evidence assertion now checks the compiled snapshot against exact reviewed
authorization shapes. Action-only evidence is accepted only for the two recorded
historical Assurance document hashes. Operation-bearing evidence must match the
existing three-record fixture, including its complete Context. Changed, missing,
extra or ambiguous links fail the contract; link reordering is cosmetic. This is
an evidence contract, not approval to grant any listed action.

## Immutable records and reproduction limits

- Existing operation fixture: public [Assurance SAR JSON](https://servicereference.us-east-1.amazonaws.com/v1/assurance/assurance.json), SHA-256 `b80666d06b64a7f42862c5954bf35f9968ffca5ec818d63f754bff68354bd289`. This same document is in the separately acquired representative pair.
- Official [botocore 1.44.18 model](https://github.com/boto/botocore/blob/1.44.18/botocore/data/assurance/2022-07-26/service-2.json), SHA-256 `b2733910933ff96bdfaca8bb92e6f7c3baeb4db11a068cd95acbf08d029aec0b`. API version `2022-07-26`, service ID `Assurance`; AcceptInvitation requires only environmentArn; environment roles are optional members.
- Production catalog/manifest: `004d21619dbe95ebb3c4f77600173de02bbe7a84a80c83afbc21e2b8008b215a` / `34db3804c92573c29e4765e1db0d4d1dda91df0edf7d806f17efce0b1cc39cd9`.
- Representative December 4 catalog/manifest: `facf429ce4bb03734659d36cb9537e3aedcf78f048b332768f38216426c50325` / `88828be34148e9d99793efe40f3ab3bc3391afad2f6afac62466fd5ff700b9b7`.
- The failed run logged catalog `d2b6ed9803a4db5361fe14cc405a55f4fa9c0876c3d76f601531e8bb48401acc` and uploaded no artifacts. The representative pair reproduces its exact assertion mechanism; it is not the original run's complete snapshot.

No raw pin, manifest, workflow, updater branch or permission setting is changed.
This source repair does not make the held SAR refresh publishable. Runtime AWS
authorization and provider execution are not established by offline analysis.
