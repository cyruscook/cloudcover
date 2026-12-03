# Gateway workload identity template authorization

AWS distinguishes automatic AgentCore workload identity from opting into an IAM
workload identity template. `iam:PassWorkloadIdentityTemplate` applies when a
CreateGateway request supplies a template, or UpdateGateway changes the template
of an already opted-in gateway. AWS's example scopes the grant to the concrete
template ARN and `StringEquals iam:PassedToService = bedrock-agentcore.amazonaws.com`.
Sources reviewed 2026-12-03:

- [Gateway prerequisites](https://docs.aws.amazon.com/bedrock-agentcore/latest/devguide/gateway-prerequisites-permissions.html)
- [Workload identity setup](https://docs.aws.amazon.com/bedrock-agentcore/latest/devguide/gateway-setup-workload-identity.html)

The exact CreateGateway/UpdateGateway -> iam:PassWorkloadIdentityTemplate direct
tuples are manual-only conditional diagnostics. Neither policy renderer emits
the grant, even with `--include-conditional`, incomplete resource metadata, or
an upstream global declaration. Reviewed library consumers must present the
diagnostic and independently review request applicability. The strict bare
policy APIs reject conditional authorization. Evidence APIs still expose the
link; evidence is not a generated policy or request-specific scope assurance.
The independent UpdateGateway -> CreateGateway manual-review hold is unchanged.

## CLI request evidence boundary

SDK analyzers retain operation identity, not request arguments. They cannot
distinguish an omitted template from a known literal or a present but unresolved
value. When this new link is present, the CLI rejects the whole SDK request,
including mixed requests, before emitting JSON or HCL. Concrete template grant
generation is explicitly unsupported. This gate depends on the catalog exposing
the link; it does not add general SDK argument analysis to historical snapshots.

Only these exact Terraform AWS provider versions and managed resource entrypoints
prove omission: `aws_bedrockagentcore_gateway` create/update at 6.54.0, 6.64.0 and
6.74.0. Their schema has computed `workload_identity_details`, no template input,
and Create/Update expand a model without a template field into the SDK request.
The CLI records this source-derived omission separately from operation identity;
all selected origins must prove it. A supported SDK mapping version alone does not
confer omission proof. New provider versions need a separate source review.
The selected `--lifecycle` changes entrypoint selection, not authorization of an
individual UpdateGateway call. Existing holds still reject the complete request.

The corresponding tagged provider `go.mod` files pin bedrockagentcorecontrol
v1.46.0, v1.65.0 and v1.75.0 respectively. The upstream Go module's CreateGatewayInput
and UpdateGatewayInput structs at each version also lack WorkloadIdentityTemplateArn
(verified from checksum-authenticated Go module sources). This supports omission
for these exact entrypoints without interpreting computed identity output as input.

Exact upstream `internal/service/bedrockagentcore/gateway.go` SHA-256 records:

| Provider tag | Source | SHA-256 |
| --- | --- | --- |
| v6.54.0 | [gateway.go](https://github.com/hashicorp/terraform-provider-aws/blob/v6.54.0/internal/service/bedrockagentcore/gateway.go) | ce0ad83e92a03305bb35fc1ff0bad6b11b74880c8f2a68cc8d39c688110822b4 |
| v6.64.0 | [gateway.go](https://github.com/hashicorp/terraform-provider-aws/blob/v6.64.0/internal/service/bedrockagentcore/gateway.go) | 6d1da3d1c0ae82f790dce36b88cffe6ca46730606a4a6e4353d8c21fb7fabcd2 |
| v6.74.0 | [gateway.go](https://github.com/hashicorp/terraform-provider-aws/blob/v6.74.0/internal/service/bedrockagentcore/gateway.go) | edb9b3c2ee171d48fb976ead1704b72bddcc5b54eaf0d780e6b9f3f525492e77 |

This source change does not update pinned data, approve a candidate catalog,
resolve the other SAR scope/context/coverage changes, or authorize publication.
