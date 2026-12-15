Issue-Source: trace-sweep-divergence
Issue-Trace: cloudfront-distribution-tenant-lifecycle
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cloudfront-distribution-tenant-lifecycle
Issue-Shape-Id: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Key: cloudfront|ListDistributionTenants|2xx->2xx|$.ListDistributionTenantsResult.DistributionTenantList.DistributionTenantSummary.ETag
Issue-Finder-Service: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Trace-Services: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Commit: 292ad9845cdf85b9d3c5d2bc2a0d406f3358a3e5

# CloudFront ListDistributionTenants reports a DistributionTenantSummary.ETag that is not the tenant's current version

> _Note: this issue was identified against the code base at commit `292ad9845cdf85b9d3c5d2bc2a0d406f3358a3e5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListDistributionTenants

## Description
One cause, filed on its own because it is the only unowned divergence this replay reported for cloudfront (every other cloudfront cluster carried an `owned_by` open issue). No open issue carries this replay key: the closest neighbours are 20261114T142904Z-cloudfront-reopens-generated-identifiers-and-published-domain-names.md (the FORM of generated ids, canonical user ids and domain names) and 20261202T020006Z-cloudfront-reopens-deletepublickey-refuses-a-current-etag-delete.md / 20261213T025442Z-cloudfront-reopens-updateanycastiplist-still-refuses-a-well-formed-but--r2.md (If-Match handling on OTHER resource kinds); none of them is about the version token a distribution-tenant LISTING publishes, and a resolved issue would not own a live failure in any case.

Cause 1 of 1: the version token ListDistributionTenants publishes for a tenant is not the version that tenant stands at.
AWS: 200 whose every `DistributionTenantSummary` carries `ETag`, a REQUIRED member documented as "The current version of the distribution tenant" (Smithy: ListDistributionTenants -> DistributionTenantList -> DistributionTenantSummary.ETag, required, string; GetDistributionTenant/CreateDistributionTenant/UpdateDistributionTenant each bind the same token to the `ETag` httpHeader, and UpdateDistributionTenant/DeleteDistributionTenant take it back in the REQUIRED `If-Match` header, modelling `PreconditionFailed` 412 and `InvalidIfMatchVersion` 400 for a token that is not the current one). Two requirements follow from that one sentence: a listing and a single-tenant read may never disagree about one tenant's version, and the version advances ONLY when a call changes the tenant - a read, a listing or a status settling from `InProgress` to `Deployed` mints nothing. The recorded step asserts exactly that agreement: its expected value is the version token this same tenant was last seen standing at earlier in the fixture, not a literal AWS string.
Emulator: the listing publishes a DIFFERENT, freshly drawn token for the tenant than the one established for it earlier in the same fixture - expected 'EJZ50Z92T9DP30', got 'E1MJV490Q2CKJ1'. Both strings are draws of this service's own `E`+13 version mint (crate::state::next_etag), and the first of them shares its 12-digit base36 body with the first draw this emulator makes in a boot (the same body appears inside the invalidation id 'IJZ50Z92T9DP3GZNI4PND7H2SV' the replay recorded on CreateInvalidation), so what differs is WHICH mint draw the tenant's record holds at listing time, not the token's form. The concrete tokens are per-run values and are not themselves the requirement. Hypothesis: a write path re-versions a tenant no call changed - the store spends `next_etag()` and overwrites `tenant.etag` in `move_domain_to_tenant` (every tenant that merely RELEASES a name) and in `apply_tenant_web_acl`, and the tenant-create path runs `move_domain_to_tenant` after inserting the new record - so the tenant's version advances behind the caller's back and the listing publishes the newer draw.
Why: `ETag` is the ONLY value a client may put in `If-Match`, and the tenant listing is where a client that did not create the tenant gets it. A client that lists tenants and then conditionally updates or deletes one is refused 412 PreconditionFailed against a token the service itself just published; conversely a client that caches the version token from a create or a get sees the listing claim a version it never saw, so optimistic-concurrency and change-detection logic built on the documented member is wrong in both directions.
Fix: the distribution-tenant version bookkeeping in the cloudfront store - the `next_etag()` spend sites that rewrite `tenant.etag` for a tenant the call did not reconfigure - and, with it, ListDistributionTenants' summary projection, which must report the token the tenant's own create/get/update handed back. The listing handler itself reads the stored token faithfully, so the record is what must stop drifting.
Traces: cloudfront-distribution-tenant-lifecycle#task#4 (1 affected step).

## Evidence
Replay of simparity-wire-aws-v1 against the emulator built from this checkout (emulator_up=true, /__admin/health 200, data listener accepting; 1829 steps, 1769 passed, score 96.7%, 19 divergence clusters). This is the ONE cluster with an empty `stub_path` and an empty `owned_by`:

  service=cloudfront | ListDistributionTenants | status 200 -> 200 | verdict mismatch
  fixture cloudfront-distribution-tenant-lifecycle, step task#4, affected_count=1
  detail: $.ListDistributionTenantsResult.DistributionTenantList.DistributionTenantSummary.ETag:
          value_mismatch (expected 'EJZ50Z92T9DP30', got 'E1MJV490Q2CKJ1')

Status and body shape agree (200, one summary, every other member of it passes); the single diverging key is the summary's version token. Both values have the service's documented `E`+13 version-token form, so the divergence is about WHICH version the listing claims the tenant stands at, not about the token's shape.

Code read while diagnosing (citations only; the recorded tokens are per-run values and no part of the requirement):
- services/service-com-amazonaws-cloudfront-cloudfront2020-05-31/src/ops/list_distribution_tenants.rs:287 - the listing builds each summary with `store.distribution_tenant_summary(stored)`.
- .../src/state/store.rs:575 - `distribution_tenant_summary` delegates to `StoredDistributionTenant::to_summary`.
- .../src/state.rs:2471-2485 - `to_summary` copies `e_tag: self.etag.clone()`, i.e. the listing publishes the STORED token faithfully; so the stored token is what has moved.
- .../src/ops/create_distribution_tenant.rs:490,523,544 - create stores and returns the same minted token, then runs `store.move_domain_to_tenant(...)` for every taken-over domain.
- .../src/state/store.rs:476-498 - `move_domain_to_tenant` mints a token and overwrites `tenant.etag` for every OTHER tenant touched; .../src/state/store.rs:2596-2602 - `apply_tenant_web_acl` does the same. Neither is a call that reconfigured the tenant whose version it advances.
- .../src/state.rs:2339-2347 - `StoredDistributionTenant::settle` correctly mints nothing, so the clock is not the source.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from that checkout; replay the wire corpus (trace set simparity-wire-aws-v1).
2. Representative step: fixture cloudfront-distribution-tenant-lifecycle, step task#4 - POST /2020-05-31/distribution-tenants (ListDistributionTenants) and read DistributionTenantList -> DistributionTenantSummary -> ETag for the tenant the fixture created earlier.
3. Compare that token with the `ETag` response header the SAME tenant's CreateDistributionTenant / GetDistributionTenant / UpdateDistributionTenant returned earlier in the fixture: the listing publishes a different draw of the version mint ('E1MJV490Q2CKJ1' where the tenant stood at 'EJZ50Z92T9DP30' in this run).
4. Confirm the consequence without the corpus: create a distribution tenant (optionally one that takes over a domain another resource holds), list the tenants, and send UpdateDistributionTenant or DeleteDistributionTenant with `If-Match` set to the ETag the LISTING published - it is refused 412 PreconditionFailed, although the service itself published that token as the tenant's current version.
5. Compare the tokens by provenance, not by string: the literal values differ per run, and the requirement is that the listing's token is the one the tenant's own create/get/update handed back.
