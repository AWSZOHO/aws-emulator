Issue-Source: trace-sweep-divergence
Issue-Trace: cloudfront-distribution-tenant-lifecycle
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cloudfront-distribution-tenant-lifecycle cloudfront-get-public-key-wrong-resource-type-id-rejected cloudfront-public-key-and-key-group-lifecycle
Issue-Shape-Id: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Key: cloudfront|ListDistributionTenants|2xx->2xx|$.ListDistributionTenantsResult.DistributionTenantList.DistributionTenantSummary.ETag
Issue-Key: cloudfront|GetPublicKey|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Finder-Service: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Trace-Services: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Commit: 9ae98e2e63135a328e159c195e147031a1abaf83

# CloudFront read paths publish values AWS does not: a resynthesized distribution-tenant ETag and the wrong NoSuchPublicKey message

> _Note: this issue was identified against the code base at commit `9ae98e2e63135a328e159c195e147031a1abaf83`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListDistributionTenants

## Description
Two net-new wire divergences in CloudFront read paths. Both are reads that return a 2xx/4xx with the right shape but a value that is not the one AWS publishes for that resource: a list summary that reports an entity version the entity does not have, and a not-found refusal that reports the wrong message for a malformed identifier. Neither is claimed by any open issue (the replay reports no owner for either cluster).

Cause 1 of 2: ListDistributionTenants reports a DistributionTenantSummary.ETag that is not the tenant's current version.
AWS: Smithy (cloudfront 2020-05-31) DistributionTenantSummary.ETag is a required member documented as "The current version of the distribution tenant" — i.e. the SAME opaque version token that CreateDistributionTenant/GetDistributionTenant return in the ETag response header for that tenant, and the token the client must hand back as If-Match on UpdateDistributionTenant/DeleteDistributionTenant. ListDistributionTenants (POST /2020-05-31/distribution-tenants, 200) therefore has to echo each tenant's stored version, not compute a new one; the value's spelling is unspecified, but its identity with the tenant's current version is the requirement.
Emulator: in fixture cloudfront-distribution-tenant-lifecycle the tenant is created and read earlier in the same run, and the list step then reports a DIFFERENT ETag for that same tenant — replay detail "$.ListDistributionTenantsResult.DistributionTenantList.DistributionTenantSummary.ETag: value_mismatch (expected 'EJZ50Z92T9DP30', got 'E1MJV490Q2CKJ1')". The expected token is the one the emulator itself issued for the tenant earlier in the same run (the harness correlates it), so this is not an environment-dependent value: the list path mints/derives a version per call instead of reading the one the tenant holds. Status 200 and every other member matched.
Why: a client that lists tenants and then updates or deletes one — the documented read-modify-write flow, and what every SDK pager feeds into UpdateDistributionTenant — sends the listed ETag as If-Match and is refused with a precondition failure, or worse overwrites against a version that never existed. Optimistic concurrency built on list output cannot work at all.
Fix: the ListDistributionTenants handler/serializer, where the summary is projected from stored tenant state — it must read the tenant's persisted version field, the same one the create/get/update paths return in the ETag header, rather than generating a token at serialization time.
Traces: cloudfront-distribution-tenant-lifecycle#task#4.

Cause 2 of 2: GetPublicKey's 404 for a syntactically invalid public-key id carries the generic "does not exist" text instead of AWS's malformed-id message.
AWS: Smithy GetPublicKey (GET /2020-05-31/public-key/{Id}, Id is a required @httpLabel) models NoSuchPublicKey as its only not-found error, httpError 404. Recorded behavior: when the path label is not a well-formed CloudFront public-key id — e.g. an identifier belonging to a different resource type — AWS answers 404 with Error.Code NoSuchPublicKey and the FIXED message text "Id format is invalid". That message has no variable parts: AWS does not echo the offending id, so the whole string is the requirement.
Emulator: same status (404) and same Error.Code, but Error.Message is "The specified CloudFront public key does not exist." — replay detail "$.ErrorResponse.Error.Message: value_mismatch (expected 'Id format is invalid', got 'The specified CloudFront public key does not exist.')". The emulator routes every GetPublicKey miss through one lookup-failure message and never distinguishes "the id is not a public-key id" from "no such public key".
Why: a client cannot tell a malformed/mistyped identifier (a caller bug — retrying or re-listing will never help) from a genuinely absent key (a race or a deleted key, where a refresh is the right response), because both refusals read identically. Error-message assertions and operator runbooks keyed on AWS's wording also fail.
Fix: the GetPublicKey handler's identifier-resolution branch — it must validate the {Id} path label's form before the state lookup and select AWS's malformed-id message for that class, keeping the existing message for a well-formed id that is simply absent. The same split already exists as a defect for other resources: open issues 20261208T143102Z-cloudfront-reopens-field-level-encryption-forwarding-flag-profile.md (GetFieldLevelEncryptionProfile's 'Id format is invalid') and 20261209T101102Z-cloudfront-path-parameter-refusals-answer-the-wrong-error.md (invalid path identifiers answering the wrong error class) describe sibling cases but do NOT cover GetPublicKey, which the replay reports as unowned.
Traces: cloudfront-get-public-key-wrong-resource-type-id-rejected#task#3, cloudfront-public-key-and-key-group-lifecycle#task#10.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout: 1829 steps, 1686 passed, score 92.2%, 74 divergence clusters — 72 already owned by open issues, these 2 unowned.

Cause 1 — cloudfront / ListDistributionTenants, fixture cloudfront-distribution-tenant-lifecycle step task#4 (divergence_key service=cloudfront|ListDistributionTenants|status=200->200|keys=$.ListDistributionTenantsResult.DistributionTenantList.DistributionTenantSummary.ETag):
  expected status 200, actual status 200
  $.ListDistributionTenantsResult.DistributionTenantList.DistributionTenantSummary.ETag: value_mismatch (expected 'EJZ50Z92T9DP30', got 'E1MJV490Q2CKJ1')
  Expected = the version token the emulator itself returned for this tenant earlier in the same fixture; actual = a different token minted by the list path. Requirement is identity with the tenant's current version (Smithy: DistributionTenantSummary.ETag, required, "The current version of the distribution tenant"), not any particular literal.
  affected_count 1.

Cause 2 — cloudfront / GetPublicKey, fixture cloudfront-get-public-key-wrong-resource-type-id-rejected step task#3 (divergence_key service=cloudfront|GetPublicKey|status=404->404|keys=$.ErrorResponse.Error.Message):
  expected status 404, actual status 404; Error.Code matched (NoSuchPublicKey, Smithy httpError 404)
  $.ErrorResponse.Error.Message: value_mismatch (expected 'Id format is invalid', got 'The specified CloudFront public key does not exist.')
  Fixed text, no variable parts: 'Id format is invalid' is required verbatim.
  affected_count 2: cloudfront-get-public-key-wrong-resource-type-id-rejected#task#3, cloudfront-public-key-and-key-group-lifecycle#task#10.

## Steps to Reproduce
Cause 1 (ListDistributionTenants ETag):
1. CreateDistributionTenant for a multi-tenant distribution; record the ETag response header (call it V).
2. GetDistributionTenant for that tenant and confirm its ETag header is V.
3. POST /2020-05-31/distribution-tenants (ListDistributionTenants) and read DistributionTenantList/DistributionTenantSummary/ETag for that tenant.
4. Observed: a token different from V. Expected: exactly V. Follow-up: pass the listed token as If-Match to UpdateDistributionTenant — AWS accepts it, the emulator refuses the precondition.
Replay: fixture cloudfront-distribution-tenant-lifecycle, step task#4.

Cause 2 (GetPublicKey malformed id):
1. GET /2020-05-31/public-key/{Id} with an Id that is not a well-formed CloudFront public-key id (e.g. an identifier of another resource type, as the fixture does).
2. Observed: 404, Error.Code NoSuchPublicKey, Error.Message "The specified CloudFront public key does not exist."
3. Expected: 404, Error.Code NoSuchPublicKey, Error.Message "Id format is invalid".
4. Contrast: GET the same path with a well-formed but absent public-key id — that case keeps the "does not exist" message.
Replay: fixtures cloudfront-get-public-key-wrong-resource-type-id-rejected step task#3 and cloudfront-public-key-and-key-group-lifecycle step task#10.

## Resolution

Cause 2 FIXED (both of its fixtures replay green, the replay key reports `fixed`); cause 1
DECLINED again as a per-run generated value, with the equality it is about pinned end to end.

- Cause 2: the branch boundary on the four `Id`-addressed public key routes now reads the
  NAMESPACE the submitted value CLAIMS, the reading the field-level encryption records' routes
  already give their own identifiers
  (`src/state/path_identifiers.rs::public_key_id_is_resolvable`,
  `field_level_encryption_id_is_resolvable`): CloudFront issues a public key its identifier as
  this kind's namespace letter over a body of the issued width in the identifier alphabet, so a
  value claiming a namespace of that letter mint which a public key does not own — another kind's
  letter at any width, or this kind's own letter over a body of any other width or outside the
  alphabet — was written as an identifier issued for something else and earns the identifier the
  route reports it cannot READ. A value claiming no namespace of that mint (a letter no kind of
  this service issues an identifier under, a UUID, a namespace label, a recased or hyphenated
  value) stays the store's to answer for, as does this kind's own letter over a body of the issued
  width, where the miss keeps the absent-key sentence — which is what
  `cloudfront-public-key-error-paths#task#2` and
  `cloudfront-public-key-duplicate-and-notfound-errors#task#3` record. The cross product of every
  namespace letter this service mints under and every width either side of the issued one is
  pinned by `tests/all/public_key_id_namespace_claim_over_every_letter.rs`, and the suites that
  had encoded the width as the store's business were corrected row by row to the stricter
  sentence.
- Cause 1: a tenant's version token lives in ONE field of its record, minted only by the calls
  that change the tenant, and every projection that reports an `ETag` — both listings' summary
  (through `store::distribution_tenant_summary`), the tenant's own read, its create, its update
  and its web ACL association — reads that field. What remains is the TEXT of the token, which
  this service generates per run and no rule derives from the request, so the recorded literal
  cannot be reproduced without fitting that one recording. The equality the cause states is
  pinned by `tests/all/tenant_listing_version_token.rs`,
  `tests/all/tenant_listed_version_token_is_the_delete_precondition.rs` and the
  by-customization listing's own suite.
