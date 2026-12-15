Issue-Source: trace-sweep-divergence
Issue-Trace: cfdeep-invalidation-pagination-walk
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cfdeep-invalidation-pagination-walk cloudfront-distribution-create-invalidate-monitor-webacl cloudfront-icc-caller-reference-retry-and-conflict cloudfront-icc-distribution-identifier-mistakes cloudfront-icc-path-format-mistakes cloudfront-icc-per-object-batch-too-large cloudfront-icc-readback-identifier-and-paging-mistakes cloudfront-icc-reference-invalidation-settles-completed cloudfront-icc-sdk-batch-construction-mistakes cloudfront-invalidation-create-get-list cloudfront-invalidation-lifecycle cloudfront-connection-function-publish-lifecycle cloudfront-distribution-tenant-create-and-invalidate
Issue-Shape-Id: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Key: cloudfront|CreateInvalidation|2xx->2xx|$headers.location
Issue-Key: cloudfront|CreateConnectionFunction|2xx->2xx|$headers.location
Issue-Key: cloudfront|CreateInvalidationForDistributionTenant|2xx->2xx|$headers.location
Issue-Finder-Service: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Trace-Services: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Commit: 4684d15d6d3b5d41a8af578aa1599e233e8c3c8e

# CloudFront Location headers name an identifier that identifies no created resource

> _Note: this issue was identified against the code base at commit `4684d15d6d3b5d41a8af578aa1599e233e8c3c8e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateInvalidation

## Description
Three causes, one shared fault: on three CloudFront create routes the `Location` response header is a URI whose trailing identifier segment does not IDENTIFY the resource the call just created. The replay verdict on `$headers.location` for all three clusters is `resource_not_identified`.

This is a DIFFERENT fault from the Location divergences already filed, and none of those issues carries these three replay keys:

* The open issue 20261109T120741Z-cloudfront-create-responses-announce-a-location-uri-on.md covers the Location of ten OTHER create operations (CreatePublicKey, CreateCachePolicy, CreateOriginRequestPolicy, CreateFieldLevelEncryptionConfig, CreateFieldLevelEncryptionProfile, CreateKeyGroup, CreateKeyValueStore, CreateOriginAccessControl, CreateCloudFrontOriginAccessIdentity) and its verdict is `host_not_own` - the URI's AUTHORITY. None of those ten clusters appears in this replay and none of the three clusters below fails on the authority, so the authority is not what is being reported here.
* The open issue 20261114T142904Z-cloudfront-reopens-generated-identifiers-and-published-domain-names.md owns `cloudfront|CreateResponseHeadersPolicy|2xx->2xx|$headers.location` plus the OAI S3CanonicalUserId and the distribution DomainName keys. It does not carry CreateInvalidation, CreateInvalidationForDistributionTenant or CreateConnectionFunction.
* The resolved issues 20261029T212223Z-... and 20261109T120741Z-... do not own a live failure in any case.

In every one of the three clusters the path SHAPE is right and every identifier in the URI that names an ALREADY EXISTING resource matches exactly (the distribution id in cause 1, the distribution-tenant id in cause 3, the account segment of the ARN in cause 2). The ONE segment that fails is the identifier of the resource created by that very step.

Hypothesis (stated by neither the model nor the recording): the value minted for that segment is not a per-resource identifier the service can afterwards be addressed by. The identifiers this emulator mints are slices of a single boot-constant byte stream shared across resource kinds - the invalidation id emitted here, `IJZ50Z92T9DP3GZNI4PND7H2SV`, carries the same `JZ50Z92T9DP3` stem as the field-level-encryption-profile id `PJZ50Z92T9DP30` recorded in the sibling issue above, and that issue records the same boot-constant provenance for the uuid-form ids and the 64-hex canonical user id. The fix is therefore in the identifier MINTING plus the header's derivation from the stored record, not in templating any recorded string: the concrete ids, ports, hosts and account numbers quoted below are per-run values and are not themselves requirements.

Cause 1 of 3: CreateInvalidation's Location does not identify the invalidation it created.
AWS: 201 with `Location: <endpoint>/2020-05-31/distribution/<distribution id>/invalidation/<invalidation id>`, where the trailing segment is the id of the invalidation this call created - the same id the response payload reports as `Invalidation$Id`, so a GET of the URI reads that invalidation back (Smithy: CreateInvalidation output member `Location` is bound to the `Location` httpHeader and documented "The fully qualified URI of the distribution and invalidation batch request, including the Invalidation ID"; `Invalidation` is the httpPayload; http {method POST, uri /2020-05-31/distribution/{DistributionId}/invalidation, code 201}).
Emulator: 201, body accepted, but `$headers.location` diverges with verdict `resource_not_identified` - the distribution segment of the URI matches the distribution the fixture created, while the trailing invalidation segment names no invalidation the response identifies. Recorded `.../distribution/E7IYCGPKTANSF3/invalidation/IBM5B2ULLUSKHZAOLO538EHQTE` vs emitted `.../distribution/E7IYCGPKTANSF3/invalidation/IJZ50Z92T9DP3GZNI4PND7H2SV`.
Why: `Location` is the address a client is handed to address the new invalidation with. An SDK's redirect handling, a CLI, or any caller that follows the header to GetInvalidation addresses an invalidation the service does not hold, so the create -> poll-until-Completed round trip - the whole point of an invalidation - cannot be driven from the create response.
Fix: CreateInvalidation's response construction (the `Location` derivation, `crate::state::location_uri` + `crate::state::invalidation_path`) together with the invalidation id minting it is built from (`allocate_invalidation_id` in the cloudfront store): the header must be derived from the id of the record actually stored, and that id must be minted per invalidation rather than drawn from a boot-constant stream.
Traces: cfdeep-invalidation-pagination-walk#task#2 (12 affected steps, incl. cfdeep-invalidation-pagination-walk#task#3, cloudfront-invalidation-lifecycle#task#2, cloudfront-invalidation-create-get-list#task#2, cloudfront-distribution-create-invalidate-monitor-webacl#task#3, cloudfront-icc-caller-reference-retry-and-conflict#task#2).

Cause 2 of 3: CreateConnectionFunction's Location does not identify the connection function it created.
AWS: 201 with `Location: <endpoint>/2020-05-31/connection-function/<connection function ARN>`, whose ARN's own last segment is the id the service minted for the new function - the identifier the connection-function surface addresses it by afterwards (Smithy: CreateConnectionFunction output member `Location` bound to the `Location` httpHeader, documented "The location of the connection function"; `ConnectionFunctionSummary` is the httpPayload; http {method POST, uri /2020-05-31/connection-function, code 201}).
Emulator: 201, body accepted, `$headers.location` diverges with verdict `resource_not_identified`. The ARN prefix (partition, empty region, account, resource type) matches; only the `cf_...` id segment fails to identify the created function. Recorded `.../connection-function/arn:aws:cloudfront::000000000000:connection-function/cf_3Lao2PJV4a8S4gzBsty1rri5cTR` vs emitted `.../connection-function/arn:aws:cloudfront::000000000000:connection-function/cf_lwnQgf8efPuSTisCCC2UXNPjc43`.
Why: a client that follows Location to describe, publish or delete the function it just created - or that extracts the ARN from the header to pass to another API - names a function the service cannot resolve, so the create -> publish -> use sequence breaks at the first hop.
Fix: CreateConnectionFunction's response construction (the `Location` derivation) and the connection-function id minting in the cloudfront store's connection-function slice (`crate::state::connection_functions`): mint a per-function id and build the header's ARN from the stored record.
Traces: cloudfront-connection-function-publish-lifecycle#task#1.

Cause 3 of 3: CreateInvalidationForDistributionTenant's Location does not identify the invalidation it created.
AWS: 201 with `Location: <endpoint>/2020-05-31/distribution-tenant/<tenant id>/invalidation/<invalidation id>`, the trailing segment being the id of the invalidation created for that tenant (Smithy: CreateInvalidationForDistributionTenant output member `Location` bound to the `Location` httpHeader, documented "The location for the invalidation"; `Invalidation` is the httpPayload; http {method POST, uri /2020-05-31/distribution-tenant/{Id}/invalidation, code 201}).
Emulator: 201, body accepted, `$headers.location` diverges with verdict `resource_not_identified`. The tenant segment matches the tenant the fixture created earlier in the same run (`dt_YnhSdmG6Nxz9M2BnSLnOc4C12MA` on both sides), which is what isolates the fault to the trailing invalidation id. Recorded `.../invalidation/I7C8ZPV5CUORWZJ8H49T7EODL8` vs emitted `.../invalidation/I7THQC25A0YN0L00PA318JRIWE`.
Why/Fix: as cause 1, on the tenant invalidation route - CreateInvalidationForDistributionTenant's response construction plus `crate::state::distribution_tenant_invalidation_path` and the invalidation id minting behind it. This cluster pairs with cause 1 to show the fault follows the INVALIDATION identifier rather than the route: the same header on the same resource kind fails under both the distribution and the distribution-tenant parent.
Traces: cloudfront-distribution-tenant-create-and-invalidate#task#5.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout: emulator_up=true (/__admin/health answered 200, the data listener accepts), 260 fixtures replayed, 1829 steps, 1687 passed, 127 mismatched, 15 blocked, score 92.2%, 74 divergence clusters, bootstrap_signal=false. Every cluster carries service=cloudfront. 71 of the 74 carry a non-empty stub_path or a non-empty owned_by and are skipped; the three clusters below are the only ones with stub_path="" and owned_by=[].

1. CreateInvalidation, expected_status 201 == actual_status 201, divergence_key `service=cloudfront|CreateInvalidation|status=201->201|keys=$headers.location`, fixture cfdeep-invalidation-pagination-walk step task#2, affected_count=12:
   $headers.location: resource_not_identified (expected 'https://cloudfront.amazonaws.com/2020-05-31/distribution/E7IYCGPKTANSF3/invalidation/IBM5B2ULLUSKHZAOLO538EHQTE', got 'https://127.0.0.1:39741/2020-05-31/distribution/E7IYCGPKTANSF3/invalidation/IJZ50Z92T9DP3GZNI4PND7H2SV').
   Other affected steps: cfdeep-invalidation-pagination-walk#task#3, cloudfront-distribution-create-invalidate-monitor-webacl#task#3, cloudfront-icc-caller-reference-retry-and-conflict#task#2, cloudfront-icc-distribution-identifier-mistakes#task#5, cloudfront-icc-path-format-mistakes#task#5, cloudfront-icc-per-object-batch-too-large#task#3, cloudfront-icc-readback-identifier-and-paging-mistakes#task#2, cloudfront-icc-reference-invalidation-settles-completed#task#2, cloudfront-icc-sdk-batch-construction-mistakes#task#6, cloudfront-invalidation-create-get-list#task#2, cloudfront-invalidation-lifecycle#task#2.
   Note the distribution id E7IYCGPKTANSF3 renders IDENTICALLY on both sides while the invalidation id does not: the already-existing resource in the URI is identified, the just-created one is not.

2. CreateConnectionFunction, 201 == 201, divergence_key `service=cloudfront|CreateConnectionFunction|status=201->201|keys=$headers.location`, fixture cloudfront-connection-function-publish-lifecycle step task#1, affected_count=1:
   $headers.location: resource_not_identified (expected 'https://cloudfront.amazonaws.com/2020-05-31/connection-function/arn:aws:cloudfront::000000000000:connection-function/cf_3Lao2PJV4a8S4gzBsty1rri5cTR', got 'https://127.0.0.1:38371/2020-05-31/connection-function/arn:aws:cloudfront::000000000000:connection-function/cf_lwnQgf8efPuSTisCCC2UXNPjc43').
   The ARN prefix arn:aws:cloudfront::000000000000:connection-function/ is byte-identical on both sides; only the id segment differs.

3. CreateInvalidationForDistributionTenant, 201 == 201, divergence_key `service=cloudfront|CreateInvalidationForDistributionTenant|status=201->201|keys=$headers.location`, fixture cloudfront-distribution-tenant-create-and-invalidate step task#5, affected_count=1:
   $headers.location: resource_not_identified (expected 'https://cloudfront.amazonaws.com/2020-05-31/distribution-tenant/dt_YnhSdmG6Nxz9M2BnSLnOc4C12MA/invalidation/I7C8ZPV5CUORWZJ8H49T7EODL8', got 'https://127.0.0.1:39509/2020-05-31/distribution-tenant/dt_YnhSdmG6Nxz9M2BnSLnOc4C12MA/invalidation/I7THQC25A0YN0L00PA318JRIWE').
   The tenant id dt_YnhSdmG6Nxz9M2BnSLnOc4C12MA renders identically on both sides; only the invalidation id differs.

Verdict discrimination: this replay reports NO `host_not_own` cluster on `$headers.location` for any operation, while the ten clusters of the open issue 20261109T120741Z-cloudfront-create-responses-announce-a-location-uri-on.md were all `host_not_own`. The checkout now roots announced URIs at the endpoint the request reached (services/service-com-amazonaws-cloudfront-cloudfront2020-05-31/src/state/announced_url.rs lines 42-95: `announced_base` / `location_uri`, with the unused production constant `SERVICE_ENDPOINT = "cloudfront.amazonaws.com"` at src/state.rs line 1368). That is why the host:port shown in the 'got' values above is not the finding; the finding is the trailing identifier segment, which the verdict `resource_not_identified` names. The identifier minting the three handlers draw from is reachable at src/ops/create_invalidation.rs lines 305 and 332-340 (`allocate_invalidation_id` -> `invalidation_path` -> `location_uri`) and src/state/identity.rs lines 55-63 (`invalidation_path`, `distribution_tenant_invalidation_path`). The provenance evidence for the boot-constant stream is cross-issue: the emitted invalidation id IJZ50Z92T9DP3GZNI4PND7H2SV shares the stem JZ50Z92T9DP3 with the FLE-profile id PJZ50Z92T9DP30 recorded in 20261109T120741Z-..., and 20261114T142904Z-... records the same constant-generator finding for the uuid-form ids and the 64-hex S3CanonicalUserId.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from that checkout; replay the wire corpus (trace set simparity-wire-aws-v1). Confirm emulator_up=true and bootstrap_signal=false before reading any divergence.
2. Representative step (cause 1): fixture cfdeep-invalidation-pagination-walk, step task#2 - POST /2020-05-31/distribution/{DistributionId}/invalidation with an InvalidationBatch, then read the `Location` response header and the `Invalidation` payload. Take the last path segment of Location and GET /2020-05-31/distribution/{DistributionId}/invalidation/{that segment}: it must read back the invalidation this create reported, i.e. the segment must be that invalidation's own `Invalidation$Id`. Replay reports `resource_not_identified` on $headers.location for this step.
3. Cause 2: fixture cloudfront-connection-function-publish-lifecycle, step task#1 - POST /2020-05-31/connection-function, read `Location`, and compare the id at the end of the ARN it carries with the id the `ConnectionFunctionSummary` payload reports; then follow the URI to describe the function.
4. Cause 3: fixture cloudfront-distribution-tenant-create-and-invalidate, step task#5 - POST /2020-05-31/distribution-tenant/{Id}/invalidation, read `Location`, and compare its trailing invalidation id with the `Invalidation$Id` in the payload; note the tenant segment of the same URI DOES match, which isolates the fault to the created resource's own identifier.
5. In all three cases ignore the authority of the URI: it is the emulator's own endpoint by design (src/state/announced_url.rs) and no cluster in this replay fails on it. Compare the trailing identifier's identity and provenance, not any recorded literal: re-minting the recorded id string is not a fix, and ids, hosts, ports and account numbers differ per run.

## Resolution

The PROVENANCE this issue names — identifiers drawn from a stream every store shares — is
FIXED, for every kind of identifier and token this service mints; the residual replay
difference on the three keys, the minted token itself, is DECLINED as a per-run,
server-generated value.

- The mint FIXED: the counter every id, domain label and version token is rendered from
  started at the same value in every store, and the scramble and the renderings are pure
  functions of it, so each identifier the service handed out was the k-th element of ONE
  fixed stream — two stores minted the same id for their first invalidation, and the stem
  shared between an invalidation id and a field-level-encryption-profile id recorded in a
  sibling issue is two stores rendering one draw at two widths. The counter now starts from
  an origin drawn once per store from the process's random hash seed and the creation
  instant (`state::store::fresh_mint_origin`, reached by the one draw every mint goes
  through, `mint_u64`), so an identifier is the resource's own rather than a function of how
  many resources were created before it, while distinct counters still render distinctly.
  `tests/all/minted_identifiers_are_a_stores_own.rs` pins it across the kinds the mint
  renders (a distribution id and the version token beside it, the invalidation ids of both
  surfaces that create one, and a connection function's opaque id announced through its ARN)
  and across two stores served the identical request sequence.
- The three `Location` derivations were already the stored record's: each of the three
  creates builds its URI from the id it inserted, which is the id its payload reports and the
  id its own read answers to (`create_invalidation`, `create_invalidation_for_distribution_tenant`,
  `create_connection_function`; pinned by `tests/all/minted_invalidation_identifier.rs` and
  `tests/all/announced_location_identifier.rs`, the connection function's ARN resolving
  through `state::connection_functions::connection_function`), so nothing in them changed.
- The three causes' residual DECLINED: with the mint per store, the only remaining difference
  on all three keys is the token itself — a per-run, server-generated identifier that already
  carries CloudFront's form for its kind, is unique, is stable across reads and is the value
  the resource answers to. Reproducing one recording's token is not a requirement, and the
  announced authority stays the endpoint the request reached, as the resolved
  20261119T145348Z-cloudfront-location-uris-on-create-do-not-identify.md records of the
  alternative.
