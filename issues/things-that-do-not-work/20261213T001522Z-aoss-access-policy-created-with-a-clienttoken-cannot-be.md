Issue-Source: trace-sweep-divergence
Issue-Trace: opensearchserverless-create-access-policy-idempotent-clienttoken
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: opensearchserverless-create-access-policy-idempotent-clienttoken
Issue-Shape-Id: com.amazonaws.opensearchserverless#OpenSearchServerless
Issue-Key: aoss|GetAccessPolicy|2xx->4xx|$.accessPolicyDetail
Issue-Key: aoss|GetAccessPolicy|2xx->4xx|status
Issue-Key: aoss|DeleteAccessPolicy|2xx->4xx|status
Issue-Finder-Service: com.amazonaws.opensearchserverless#OpenSearchServerless
Issue-Trace-Services: com.amazonaws.opensearchserverless#OpenSearchServerless
Issue-Commit: fdc463efde4e6a71099d896226a579cb4f15c58f

# Access policy created with a clientToken cannot be read or deleted: 400 instead of 200

> _Note: this issue was identified against the code base at commit `fdc463efde4e6a71099d896226a579cb4f15c58f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetAccessPolicy

## Description
This bundle has 2 causes, both in the data access-policy lifecycle of the opensearchserverless (aoss) emulator. In the recorded probe a data access policy is created with an idempotency clientToken (the create steps of the fixture replay clean), and then the policy is read and finally deleted. Both of the later lifecycle calls on that same (type, name) pair are refused with HTTP 400 instead of being served, so the resource the emulator itself reports as created is neither readable nor deletable.

Cause 1 of 2: GetAccessPolicy answers HTTP 400 for an existing policy instead of 200 with accessPolicyDetail.
AWS: Smithy model com.amazonaws.opensearchserverless#GetAccessPolicy - input {type: AccessPolicyType (one of: data) @required, name: PolicyName @required @length(min 3, max 32) @pattern ^[a-z][a-z0-9-]+$}; output {accessPolicyDetail: AccessPolicyDetail}; errors ValidationException (HTTP 400), ResourceNotFoundException (HTTP 404), InternalServerException (HTTP 500). AWS returns 200 and the stored AccessPolicyDetail (name, type, description, policy document, policyVersion, createdDate, lastModifiedDate) when the policy exists. HTTP 400 / ValidationException is reserved for input that violates those modeled constraints ("Thrown when the HTTP request contains invalid input or is missing required input"); a policy that is simply absent is HTTP 404 ResourceNotFoundException ("Thrown when accessing or deleting a resource that does not exist"). The recorded response for this step is 200 with the full accessPolicyDetail for the policy the preceding create returned, so neither 400 nor 404 is admissible here. Message rule: for ValidationException the fixed text is AWS's validation-failure wording and its variable parts are the member name and the offending value taken from the request; for ResourceNotFoundException the fixed text is the not-found wording and its variable parts are the policy name and type from the request. Names, ids and policyVersion values in the recording are per-run values, not requirements.
Emulator: the step is answered with HTTP 400 and a body carrying no accessPolicyDetail member at all (replay: "status: expected 200, got 400" and "$.accessPolicyDetail: missing ... got None"), for a name/type pair that the request names exactly as the preceding, passing CreateAccessPolicy step did and that satisfies every modeled constraint on PolicyName (lowercase/digit/hyphen, 30 characters) and AccessPolicyType (data). The handler in services/service-com-amazonaws-opensearchserverless-opensearchserverless/src/ops/get_access_policy.rs can only produce 400 from its AccessPolicyType value-list refusal and 404 from its store miss, so a 400 on a well-formed request for an existing policy means the request is refused before the handler (boundary validation of the Get input) or the type/name pair the create stored is not the pair the read looks up. Hypothesis: the clientToken bookkeeping in the create path (state::remember_token / state::replayed_access_policy and the policy_token_value key) stores the record under a key the read path does not reconstruct, so the read never reaches the stored record and the request is rejected rather than served.
Why: a client that creates an access policy with an idempotency token and then reads it back - which is what every SDK retry wrapper, CloudFormation-style provisioner and "create then verify" script does - gets a client-error 400 for a request AWS answers with the policy. 400 is not retryable and not a not-found, so the client cannot distinguish "my input was invalid" from "the resource is missing", and code that branches on ResourceNotFoundException to decide whether to create never takes that branch.
Fix: GetAccessPolicy's request path for this service - the input validation/routing that precedes the handler and the (type, name) lookup against the access-policy store in crate::state - must serve the stored record with 200, and must restrict 400 to inputs that actually violate the modeled PolicyName/AccessPolicyType constraints, falling back to 404 ResourceNotFoundException when no policy is stored.
Traces: opensearchserverless-create-access-policy-idempotent-clienttoken#task#4.

Cause 2 of 2: DeleteAccessPolicy answers HTTP 400 for an existing policy instead of an empty 200.
AWS: Smithy model com.amazonaws.opensearchserverless#DeleteAccessPolicy - input {type: AccessPolicyType (one of: data) @required, name: PolicyName @required @length(min 3, max 32) @pattern ^[a-z][a-z0-9-]+$, clientToken: ClientToken @idempotencyToken @length(min 1, max 512)}; output has no members; errors ConflictException (HTTP 409), ValidationException (HTTP 400), ResourceNotFoundException (HTTP 404), InternalServerException (HTTP 500). Deleting an existing policy is HTTP 200 with an empty body; 404 ResourceNotFoundException is the answer for a policy that does not exist, and 400 ValidationException only for input violating the modeled constraints. The recorded teardown response is 200.
Emulator: the step is answered with HTTP 400 (replay: "status: expected 200, got 400"), for the same policy the fixture created and for a request whose type and name satisfy the model. As with the read, services/service-com-amazonaws-opensearchserverless-opensearchserverless/src/ops/delete_access_policy.rs itself can only answer 400 for an off-list AccessPolicyType and 404 for a store miss, so the refusal happens before the handler or against a key the create did not write.
Why: teardown of a policy created through the clientToken path fails with a non-retryable client error, so test harnesses and provisioners leak the resource and later re-creates hit ConflictException; a client that treats 404 as "already gone" never reaches that path because the status is 400.
Fix: DeleteAccessPolicy's request path for this service - the pre-handler input validation and the (type, name) removal against the access-policy store in crate::state - must remove the stored record and answer an empty 200, reserving 400 for genuinely invalid input and 404 for an absent policy.
Traces: opensearchserverless-create-access-policy-idempotent-clienttoken#teardown#5.

Neither cause is covered by the two open aoss issues: 20261210T014436Z-aoss-createindex-accepts-a-duplicate-index-and-getindex-omits.md concerns CreateIndex/GetIndex index metadata, and 20261210T014436Z-aoss-validation-message-lists-length-before-pattern-for.md concerns the ordering of constraint clauses inside a validation message for the ingestion-job operations.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the booted emulator (emulator_up=true, /__admin/health 200).

Cause 1 - fixture opensearchserverless-create-access-policy-idempotent-clienttoken, step task#4, operation GetAccessPolicy, verdict mismatch:
  expected status 200, actual status 400
  detail: "status: expected 200, got 400" and "$.accessPolicyDetail: missing (expected {'createdDate': '<shaped-not-asserted>', 'description': 'idempotent clientToken probe', 'lastModifiedDate': '<shaped-not-asserted>', 'name': 'sim2real-probe-idem-fcc8755bf4', 'policy': [{'Rules': [{'Resource': ['collection/*'], 'Permission': ['aoss:DescribeCollectionItems'], 'ResourceType': 'collection'}], 'Principal': ['arn:aws:iam::000000000000:root']}], 'policyVersion': '{{policy_version}}', 'type': 'data'}, got None)"
  divergence_key: service=aoss|GetAccessPolicy|status=200->400|keys=$.accessPolicyDetail,status
  Expected per model: 200 + accessPolicyDetail; absent policy would be 404 ResourceNotFoundException; 400 ValidationException only for input violating PolicyName @length(3,32)/@pattern ^[a-z][a-z0-9-]+$ or the AccessPolicyType value list. The recorded name/policyVersion/dates are per-run values; the requirement is the status, the error class and the presence and shape of accessPolicyDetail.

Cause 2 - fixture opensearchserverless-create-access-policy-idempotent-clienttoken, step teardown#5, operation DeleteAccessPolicy, verdict mismatch:
  expected status 200, actual status 400
  detail: "status: expected 200, got 400"
  divergence_key: service=aoss|DeleteAccessPolicy|status=200->400|keys=status
  Expected per model: empty 200; absent policy would be 404 ResourceNotFoundException.

The CreateAccessPolicy steps of the same fixture replayed clean, so the emulator reported the policy as created before refusing to read or delete it.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (replay_wire_corpus) for trace set simparity-wire-aws-v1.
2. Or drive the fixture by hand against the aoss endpoint:
   a. CreateAccessPolicy with type=data, a PolicyName matching ^[a-z][a-z0-9-]+$ of 3..32 characters, a valid data-access policy document, and a clientToken -> emulator answers 200 with accessPolicyDetail.
   b. CreateAccessPolicy again with the same clientToken and the same type/name (the idempotent replay) -> 200 with the same detail.
   c. GetAccessPolicy with the same type and name -> emulator answers HTTP 400 with no accessPolicyDetail; AWS answers 200 with the stored AccessPolicyDetail (fixture opensearchserverless-create-access-policy-idempotent-clienttoken, step task#4).
   d. DeleteAccessPolicy with the same type and name -> emulator answers HTTP 400; AWS answers an empty 200 (same fixture, step teardown#5).
3. Re-replay fixture opensearchserverless-create-access-policy-idempotent-clienttoken, steps task#4 and teardown#5, to confirm a fix.
