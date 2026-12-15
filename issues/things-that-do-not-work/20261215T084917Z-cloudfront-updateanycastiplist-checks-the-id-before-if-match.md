Issue-Source: trace-sweep-divergence
Issue-Trace: cloudfront-anycast-ip-list-update-address-type-enum-edge
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cloudfront-anycast-ip-list-update-address-type-enum-edge
Issue-Shape-Id: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Key: cloudfront|UpdateAnycastIpList|4xx->4xx|$.ErrorResponse.Error.Code
Issue-Key: cloudfront|UpdateAnycastIpList|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: cloudfront|UpdateAnycastIpList|4xx->4xx|status
Issue-Finder-Service: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Trace-Services: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Commit: 3a054763f85027e4d5518761aa5232cc20815afa

# CloudFront UpdateAnycastIpList checks the id before If-Match, answering 404 EntityNotFound where AWS answers 400 InvalidIfMatchVersion

> _Note: this issue was identified against the code base at commit `3a054763f85027e4d5518761aa5232cc20815afa`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateAnycastIpList

## Description
One net-new wire divergence on CloudFront's Anycast static IP list resource. Every other cluster the replay reported for this corpus is already owned by an open issue (20261114T142904Z-cloudfront-reopens-generated-identifiers-and-published-domain-names.md, 20261212T164641Z-cloudfront-location-headers-name-an-identifier-that-identifies.md, 20261208T143102Z-cloudfront-distribution-reads-diverge-create-echoes-a-changed.md, 20261208T143102Z-cloudfront-reopens-field-level-encryption-forwarding-flag-profile.md, 20261202T020006Z-cloudfront-reopens-deletepublickey-refuses-a-current-etag-delete.md, 20261209T101102Z-cloudfront-updateoriginrequestpolicy-accepts-an-invalid-policy-name-and.md, 20261215T073324Z-cloudfront-listdistributiontenants-reports-a-distributiontenantsummary-etag-that-is.md); none of them covers the Anycast IP list path, and no open issue mentions anycast at all.

Cause 1 of 1: UpdateAnycastIpList resolves the {Id} path label before it validates the If-Match header, so a request whose If-Match is missing or not a valid version identifier is refused with the id-lookup error instead of the If-Match error.
AWS: Smithy (com.amazonaws.cloudfront#Cloudfront2020_05_31) binds UpdateAnycastIpList to http {method: PUT, uri: /2020-05-31/anycast-ip-list/{Id}, code: 200}; input member Id is @required @httpLabel and IfMatch is @required and bound to the If-Match header; modeled errors are AccessDenied (403), EntityNotFound (404, documented "The entity was not found."), InvalidArgument (400), InvalidIfMatchVersion (400, documented "The If-Match version is missing or not valid."), PreconditionFailed (412) and UnsupportedOperation (400). Because IfMatch is @required and is a request-level precondition, AWS evaluates it BEFORE it looks the resource up: the recorded response for this step is HTTP 400 with ErrorResponse.Error.Code "InvalidIfMatchVersion" and Error.Message "The If-Match version is missing or not valid for the resource." That message is entirely fixed text for this error class — it carries no request- or state-derived variable part (no id, name or version is interpolated), so it must be reproduced verbatim. Only once the If-Match is present and well formed does the id lookup run and EntityNotFound become reachable, and only after a successful lookup does a version mismatch become PreconditionFailed (412).
Emulator: the same PUT is answered HTTP 404 with ErrorResponse.Error.Code "EntityNotFound" and Error.Message "The specified Anycast IP list does not exist" — both a different HTTP status (404 vs 400) and a different error code, plus a message AWS does not word that way for any Anycast IP list refusal. Replay detail: "status: expected 400, got 404 / $.ErrorResponse.Error.Code: value_mismatch (expected 'InvalidIfMatchVersion', got 'EntityNotFound') / $.ErrorResponse.Error.Message: value_mismatch (expected 'The If-Match version is missing or not valid for the resource.', got 'The specified Anycast IP list does not exist')".
Why: a client that omits or mangles If-Match is told the resource does not exist. Retry and reconciliation logic keys off the error class: InvalidIfMatchVersion is a non-retryable request-construction defect the caller fixes by re-reading the ETag and resending, whereas EntityNotFound tells the caller the resource is gone and is a signal to stop, recreate, or fail the whole workflow. SDK error typing follows the same split, so a caller catching InvalidIfMatchVersion never sees it here, and 404-vs-400 also changes how generic HTTP middleware classifies the failure (client-not-found vs bad-request). The conditional-write contract on Anycast IP lists is therefore untestable against the emulator, and the precedence bug masks the real cause of the failure.
Hypothesis: the handler fetches the list by {Id} first and returns early on a miss, so the If-Match validation branch is never reached when the id does not resolve.
Fix: UpdateAnycastIpList's request validation in the CloudFront service crate's handler for /2020-05-31/anycast-ip-list/{Id} — validate the required If-Match header (present and a well-formed version identifier) and emit 400 InvalidIfMatchVersion with AWS's fixed sentence "The If-Match version is missing or not valid for the resource." BEFORE performing the id lookup; keep 404 EntityNotFound for an absent id with a valid If-Match, and 412 PreconditionFailed for a well-formed If-Match that is not the list's current version. The same ordering should hold for the sibling Anycast IP list writes that take If-Match.
Traces: cloudfront-anycast-ip-list-update-address-type-enum-edge#task#1.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout: emulator_up=true ("/__admin/health answered 200 and the :35507 data listener accepts"), 1829 steps total, 1769 passed, 52 mismatched, 38 diverged steps, 8 blocked, 20 divergence clusters (all cloudfront), score 96.7%. 19 of the 20 clusters are owned by open issues; this is the only cluster the replay reports with owned_by: [] and stub_path: "".

Cause 1 — fixture cloudfront-anycast-ip-list-update-address-type-enum-edge, step task#1, operation UpdateAnycastIpList:
  expected: HTTP 400, $.ErrorResponse.Error.Code = 'InvalidIfMatchVersion', $.ErrorResponse.Error.Message = 'The If-Match version is missing or not valid for the resource.'
  actual:   HTTP 404, $.ErrorResponse.Error.Code = 'EntityNotFound', $.ErrorResponse.Error.Message = 'The specified Anycast IP list does not exist'
  divergence detail: "status: expected 400, got 404\n$.ErrorResponse.Error.Code: value_mismatch (expected 'InvalidIfMatchVersion', got 'EntityNotFound')\n$.ErrorResponse.Error.Message: value_mismatch (expected 'The If-Match version is missing or not valid for the resource.', got 'The specified Anycast IP list does not exist')"
  divergence_key: service=cloudfront|UpdateAnycastIpList|status=400->404|keys=$.ErrorResponse.Error.Code,$.ErrorResponse.Error.Message,status
  affected_count: 1 (cloudfront-anycast-ip-list-update-address-type-enum-edge#task#1)
  owned_by: [] — no open issue carries this replay key; list_existing_issues(query='anycast') returns nothing.

Model grounding (smithy_query on services/service-com-amazonaws-cloudfront-cloudfront2020-05-31/smithy-model/com-amazonaws-cloudfront-cloudfront2020-05-31.json):
  UpdateAnycastIpList http {method: PUT, uri: /2020-05-31/anycast-ip-list/{Id}, code: 200}; input {Id @required @httpLabel, IfMatch @required httpHeader If-Match, IpAddressType enum[ipv4|ipv6|dualstack], IpamCidrConfigs}; errors AccessDenied(403), EntityNotFound(404), InvalidArgument(400), InvalidIfMatchVersion(400), PreconditionFailed(412), UnsupportedOperation(400).
  InvalidIfMatchVersion: httpError 400, doc "The If-Match version is missing or not valid."
  EntityNotFound: httpError 404, doc "The entity was not found."
The required-ness of IfMatch plus the recorded 400 fixes the evaluation order: If-Match validity is decided before the {Id} lookup. Both the status and the error code are requirements, and the InvalidIfMatchVersion sentence is wholly fixed text with no per-run values.

## Steps to Reproduce
1. git clone the project repo and boot the emulator built from that checkout.
2. Replay the simparity-wire-aws-v1 wire corpus (replay_wire_corpus) and look for the cluster keyed service=cloudfront|UpdateAnycastIpList|status=400->404|keys=$.ErrorResponse.Error.Code,$.ErrorResponse.Error.Message,status.
3. Replay fixture cloudfront-anycast-ip-list-update-address-type-enum-edge up to step task#1.
4. By hand: send PUT /2020-05-31/anycast-ip-list/{Id} for an Anycast IP list id, with a body setting IpAddressType, and with the If-Match header omitted (or set to a value that is not a version identifier).
5. Expected (AWS): HTTP 400 with an ErrorResponse whose Error.Code is 'InvalidIfMatchVersion' and whose Error.Message is exactly 'The If-Match version is missing or not valid for the resource.' Observed: HTTP 404 with Error.Code 'EntityNotFound' and Error.Message 'The specified Anycast IP list does not exist'.
6. Confirm the other branches after the fix: a well-formed If-Match against an id that does not exist must still give 404 EntityNotFound; a well-formed If-Match that is not the list's current version must give 412 PreconditionFailed; an IpAddressType outside ipv4|ipv6|dualstack must give 400 InvalidArgument; a valid conditional update must give 200 with the AnycastIpList payload and a new ETag header.
7. The cluster must disappear from the replay before closing.
