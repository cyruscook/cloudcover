# New subscription tag clients: pinned-catalog hold

Reviewed against main `a725c9677a7a74a41d572fef9cd79046f0f56bc4`, Go update
`4e06a5c8a7c466d6b105b9d373844f436f9188ab` (#117) and JavaScript update
`229205de98919b437f83f259d37bd5f799a97ef8` (#118). The SDK updates remain
separate; this source patch does not modify their branches or data.

The new Marketplace Reporting and Partner Central Analytics clients expose
ListTagsForResource, TagResource and UntagResource on DataSubscription ARNs.
Their signing prefixes also identify older clients. Resolving the signing
prefix first borrows existing generic tag authorization from the pinned SAR.

| New caller | Result before this hold | Missing review |
| --- | --- | --- |
| Marketplace Reporting, all three tag operations | Eight unrelated catalog/deployment/tax ARN families; no DataSubscription ARN. | New client/operation association and the reporting DataSubscription family. |
| Partner Central Analytics, TagResource/UntagResource | Nine unrelated account/selling/benefit ARN families; no DataSubscription ARN. | New client/operation association and analytics DataSubscription family. |
| Partner Central Analytics, ListTagsForResource | Newly reachable global `*`. The current primary action record still has no resource references. | An upstream global representation does not itself approve a new application grant. Keep the new path held for review. |

The narrow source hold covers these exact two clients and three operation names
in Go v2 and JS v3. Resolved permissions become unresolved source evidence, not an
empty/known-no-calls mapping. The existing CLI completeness check rejects whole
requests, including mixed inputs, JSON/HCL and both conditional modes. A new
upstream SDK alias alone cannot lift this application review boundary.

Existing Marketplace Catalog, Deployment and Partner Central Selling clients,
other operations, explicit generic IAM/API interfaces and the raw SDK tuples
retain their existing contracts. The latter are API-reference evidence, not
reviewed policies: consumers must honor client-aware resolution and unresolved
coverage. This patch is not approval to publish either complete SDK update or
the held SAR refresh, and does not solve arbitrary consumers flattening raw SDK
evidence directly into generic API grants.

## Primary evidence

- Official Go releases resolve to AWS SDK commit
  `1426a866032c53deeb83264e7e5b10ab72007653`:
  [Marketplace Reporting v1.17.0](https://github.com/aws/aws-sdk-go-v2/blob/1426a866032c53deeb83264e7e5b10ab72007653/service/marketplacereporting/api_op_TagResource.go)
  and [Partner Central Analytics v1.0.0](https://github.com/aws/aws-sdk-go-v2/blob/1426a866032c53deeb83264e7e5b10ab72007653/service/partnercentralanalytics/api_op_TagResource.go).
  Both require a data-subscription ResourceArn; Analytics also requires Catalog.
- Official JS packages at v3.1185.0 have matching command/aggregate/paginator
  declarations. Their npm SHA-512 integrity values were verified. The official
  repository tag resolves to commit `5552519426067d5442ee21774cabb44679a9b947`.
- [Marketplace SAR](https://servicereference.us-east-1.amazonaws.com/v1/aws-marketplace/aws-marketplace.json),
  read on December 6, SHA-256
  `f8e70033d821f9fa311642dbdb785fe21ca28ed2379f8e5b581b4f84a029a2ac`,
  includes DataSubscription for the tag actions. It also links GetDataSubscription
  to GetSellerReportingData; no dependency is invented from a matching name.
- [Partner Central SAR](https://servicereference.us-east-1.amazonaws.com/v1/partnercentral/partnercentral.json),
  SHA-256 `b2049f491c3b15f5400b57cf39b30d2eb8919f528a36346f5e411696a6f9f6f3`,
  includes the analytics SDK identity and DataSubscription tag resource family.
  Those links and families are absent from the production pin.

Customer Profiles replica operations, subscription CRUD/paginators, and Wickr
retention additions remain unresolved on the production pin. New Wickr retention
operation records also omit AuthorizedActions in the current primary document;
that absence is not evidence of no-IAM behavior. No live AWS calls or policy
application are part of the offline checks. Raw SAR inputs, workflows, repository
settings, #114 and the separate Terraform v6.75 publication hold are unchanged.
