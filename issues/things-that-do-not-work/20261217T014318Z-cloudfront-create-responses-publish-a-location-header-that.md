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
Issue-Commit: f505a4f5087a7113b3837e23ea265afd6823d384

# CloudFront create responses publish a Location header that does not identify the created resource

> _Note: this issue was identified against the code base at commit `f505a4f5087a7113b3837e23ea265afd6823d384`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateInvalidation

## Description
Three CloudFront create operations answer the modeled 201 but the Location header they publish does not name the resource that the same response's payload describes, so the URL is not resolvable back to the created resource. The host:port part of the URL is environment-dependent and is NOT the finding — the identifier in the path is.

Cause 1 of 3: CreateInvalidation's Location path carries an invalidation id that is not the Invalidation.Id returned in the body.
AWS: Smithy CreateInvalidation (POST /2020-05-31/distribution/{DistributionId}/invalidation, success 201) binds output member Location to the Location header and Invalidation (httpPayload) to the body. AWS publishes Location as <endpoint>/2020-05-31/distribution/<DistributionId>/invalidation/<InvalidationId> where <InvalidationId> is exactly the Invalidation.Id of the invalidation just created; the recording shows the two agreeing (…/distribution/EXRE6COAD2O261/invalidation/IBM5B2ULLUSKHZAOLO538EHQTE). The DistributionId path segment is taken from the request.
Emulator: the replay verdict for $headers.location is resource_not_identified — the id in the Location path resolves to no resource, while $.Invalidation.Id in the same response was accepted, i.e. the Location's identifier is not the body's identifier (got …/distribution/EXRE6COAD2O261/invalidation/I2B5EAUNRBIVMVO906LXOQGVBK). The cluster covers 12 steps across 12 fixtures.
Why: a client that follows the Location header to GET the invalidation it just created (the documented create-then-poll flow) requests an invalidation id that does not exist and is answered NoSuchInvalidation, even though the invalidation was created.
Fix: the CreateInvalidation handler's response assembly in the cloudfront service crate must build Location from the same invalidation record it serializes into the body, instead of generating a second identifier.
Traces: cfdeep-invalidation-pagination-walk#task#2 (representative) plus the other 11 steps in the cluster, e.g. cloudfront-invalidation-lifecycle#task#2, cloudfront-icc-caller-reference-retry-and-conflict#task#2.

Cause 2 of 3: CreateConnectionFunction's Location path does not identify the created connection function.
AWS: Smithy CreateConnectionFunction (POST /2020-05-31/connection-function, success 201) binds Location to the Location header and ConnectionFunctionSummary to the payload; the recording publishes <endpoint>/2020-05-31/connection-function/arn:aws:cloudfront::<accountId>:connection-function/<functionName>, with the ARN of the function described in the body.
Emulator: resource_not_identified on $headers.location — the ARN in the Location path names a function the emulator does not resolve (got …/connection-function/arn:aws:cloudfront::000000000000:connection-function/cf_zXb53uHPqspuZml0ih4lwwRYmu4).
Why: same as cause 1 — the create-then-read handle the API hands back is dead.
Fix: CreateConnectionFunction's handler must derive Location from the ConnectionFunctionSummary it returns.
Traces: cloudfront-connection-function-publish-lifecycle#task#1.

Cause 3 of 3: CreateInvalidationForDistributionTenant's Location path carries an invalidation id that is not the one in the body.
AWS: the operation returns 201 with Location <endpoint>/2020-05-31/distribution-tenant/<TenantId>/invalidation/<InvalidationId>, <InvalidationId> being the created invalidation's Id; the recorded tenant id segment matched, only the invalidation id did not.
Emulator: resource_not_identified on $headers.location.
Why: same as cause 1, for the distribution-tenant invalidation flow.
Fix: same response assembly path for the tenant invalidation handler.
Traces: cloudfront-distribution-tenant-create-and-invalidate#task#5.

## Evidence
Cluster service=cloudfront|CreateInvalidation|status=201->201|keys=$headers.location (representative cfdeep-invalidation-pagination-walk#task#2, affected_count 12): "$headers.location: resource_not_identified (expected 'https://cloudfront.amazonaws.com/2020-05-31/distribution/EXRE6COAD2O261/invalidation/IBM5B2ULLUSKHZAOLO538EHQTE', got 'https://127.0.0.1:43181/2020-05-31/distribution/EXRE6COAD2O261/invalidation/I2B5EAUNRBIVMVO906LXOQGVBK')" — the distribution-id segment agrees, the invalidation-id segment does not resolve. Cluster service=cloudfront|CreateConnectionFunction|status=201->201|keys=$headers.location (cloudfront-connection-function-publish-lifecycle#task#1): "resource_not_identified (expected '.../connection-function/arn:aws:cloudfront::000000000000:connection-function/cf_3Lao2PJV4a8S4gzBsty1rri5cTR', got '.../connection-function/arn:aws:cloudfront::000000000000:connection-function/cf_zXb53uHPqspuZml0ih4lwwRYmu4')". Cluster service=cloudfront|CreateInvalidationForDistributionTenant|status=201->201|keys=$headers.location (cloudfront-distribution-tenant-create-and-invalidate#task#5): "resource_not_identified (expected '.../distribution-tenant/dt_SaiwnU65xc25danSt2H2OgNhSaY/invalidation/I7C8ZPV5CUORWZJ8H49T7EODL8', got '.../distribution-tenant/dt_SaiwnU65xc25danSt2H2OgNhSaY/invalidation/ISHUBGLVQT9MAKMPHJFSIHTXIU')" — the tenant-id segment agrees, the invalidation-id segment does not. In all three the body's own identifier member was accepted, so only the header's identifier diverges.

## Steps to Reproduce
1. Replay fixture cfdeep-invalidation-pagination-walk step task#2: POST /2020-05-31/distribution/<DistributionId>/invalidation, then compare the Location response header's last path segment with $.Invalidation.Id in the same response body — they must be equal; observe that they are not. 2. Replay cloudfront-connection-function-publish-lifecycle#task#1 and compare Location's ARN with $.ConnectionFunctionSummary's ARN/Name. 3. Replay cloudfront-distribution-tenant-create-and-invalidate#task#5 and compare Location's invalidation segment with the body's Invalidation.Id.
