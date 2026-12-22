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
Issue-Commit: d032a12999297e79cbab431a11a7d7c736f7bcf1

# GetAccessPolicy and DeleteAccessPolicy answer HTTP 400 for an access policy CreateAccessPolicy already created

> _Note: this issue was identified against the code base at commit `d032a12999297e79cbab431a11a7d7c736f7bcf1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetAccessPolicy

## Description
2 net-new causes on OpenSearch Serverless (service token `aoss`, sigv4Name/arnNamespace `aoss`, sdkId OpenSearchServerless, awsJson1_0). In the `CreateAccessPolicy` idempotent-`clientToken` fixture the create steps are accepted, but EVERY later call that addresses the created policy by its `(type, name)` pair is refused with HTTP 400: the read of the policy and the delete of the policy both diverge. The shared fault is that an access policy this emulator reports as created is not addressable afterwards by `GetAccessPolicy`/`DeleteAccessPolicy` — those two refuse the `(type, name)` pair with a client-error status instead of serving/removing the stored record.

Cause 1 of 2: GetAccessPolicy refuses a stored access policy with HTTP 400 instead of returning its detail (fixture `opensearchserverless-create-access-policy-idempotent-clienttoken`, step `task#4`).
  AWS: Smithy model `com.amazonaws.opensearchserverless#GetAccessPolicy` — input `type` (AccessPolicyType, values: `data`) required, `name` (PolicyName, @length 3..32, @pattern `^[a-z][a-z0-9-]+$`) required; output `accessPolicyDetail` (AccessPolicyDetail); errors `ValidationException` (HTTP 400, "Thrown when the HTTP request contains invalid input or is missing required input"), `ResourceNotFoundException` (HTTP 404, "Thrown when accessing or deleting a resource that does not exist"), `InternalServerException` (HTTP 500). The op is @readonly. So for a policy that exists and a request whose `type` is the modeled enum value and whose `name` satisfies the member's length and pattern, AWS returns HTTP 200 with `accessPolicyDetail` carrying `type`, `name`, `description`, `policy` (the document, whitespace-stripped), `policyVersion`, `createdDate` and `lastModifiedDate`. There are only two legitimate non-200 answers for a well-formed request: 404 `ResourceNotFoundException` when the pair names nothing, and 500 `InternalServerException`; HTTP 400 `ValidationException` is reserved for input the model itself rejects.
  Emulator: the replayed step gets HTTP 400 where the recording has 200, and the body carries no `accessPolicyDetail` at all ($.accessPolicyDetail missing, expected the detail of the policy named by the request — type `data`, a PolicyName of 30 characters matching `^[a-z][a-z0-9-]+$`, the `data` policy document created earlier in the same fixture with its minted `policyVersion`). The request is well-formed against the model (required `type` present and equal to the single modeled value `data`; required `name` within 3..32 and matching the pattern), and the policy was created by an accepted `CreateAccessPolicy` earlier in the SAME fixture, so neither 400 nor a missing detail is a legal answer. Note the status is 400, NOT the 404 `ResourceNotFoundException` this emulator's own not-found path words as "Policy with name <name> and type <type> is not found" — so this is not a plain missing-record answer either.
  Why: a client that creates an access policy and then reads it back — the normal verify-after-create and the normal "fetch the policyVersion before UpdateAccessPolicy" flow — gets a 400 client error for a policy that exists. An SDK treats 400 `ValidationException` as non-retryable and as the caller's fault, so the caller cannot recover: it cannot read the policy it just created, cannot obtain its `policyVersion`, and therefore cannot update it. Anything built on data-access-control setup (grant a principal access to a collection, then confirm it) breaks.
  Fix: `GetAccessPolicy`'s request path in the aoss service crate — the pre-handler input validation/deserialization for `GetAccessPolicyInput` and the handler's own `AccessPolicyType` guard, which are the only two 400-producing exits for this operation. The lookup must address the stored record by its `(type, name)` pair and answer 200 with the detail; 400 must be reserved for input the model rejects, and an absent record must be 404 `ResourceNotFoundException`. Hypothesis (neither model nor recording states it): the `type`/`name` members of the read request are not reaching the handler as the create's members did, so the handler's enum guard (or the boundary's required-member check) refuses a request the model accepts — the create path, which checks the same enum, is accepted in this fixture.
  Traces: opensearchserverless-create-access-policy-idempotent-clienttoken#task#4 (GetAccessPolicy, expected 200, got 400, $.accessPolicyDetail missing).

Cause 2 of 2: DeleteAccessPolicy refuses a stored access policy with HTTP 400 instead of deleting it (fixture `opensearchserverless-create-access-policy-idempotent-clienttoken`, step `teardown#5`).
  AWS: Smithy model `com.amazonaws.opensearchserverless#DeleteAccessPolicy` — input `type` (AccessPolicyType, values: `data`) required, `name` (PolicyName, @length 3..32, @pattern `^[a-z][a-z0-9-]+$`) required, `clientToken` (@idempotencyToken, @length 1..512) optional; output `DeleteAccessPolicyResponse` declares NO members; errors `ConflictException` (409), `InternalServerException` (500), `ResourceNotFoundException` (404), `ValidationException` (400). The op is @idempotent. For an existing policy and a well-formed request AWS removes it and returns HTTP 200 with an empty body; the only legitimate refusals are 404 when the pair names nothing, 409 when the resource is not in a deletable state, 500, or 400 for input the model rejects.
  Emulator: the replayed teardown gets HTTP 400 where the recording has 200. The addressed policy is the one `CreateAccessPolicy` created earlier in the same fixture, and the request carries the modeled `type` value `data` plus a `name` inside the member's length and pattern, so the 400 is unwarranted; as with the read, it is not even the 404 this emulator's own not-found wording ("Policy with name <name> and type <type> is not found") would produce.
  Why: teardown is unrunnable. A client cannot delete an access policy it created, so the `(type, name)` pair stays occupied forever and every later `CreateAccessPolicy` for that pair hits 409 `ConflictException` ("Policy with name <name> and type <type> already exists"). Test suites and CloudFormation-style create/delete cycles leak policies and then fail on re-create, and because 400 is non-retryable the caller has no path forward.
  Fix: `DeleteAccessPolicy`'s request path in the aoss service crate — the same two 400-producing exits (input validation/deserialization for `DeleteAccessPolicyInput` and the handler's `AccessPolicyType` guard) that Cause 1 names; the handler must reach its removal of the `(type, name)` record and answer an empty 200, keeping 404 for an absent record.
  Traces: opensearchserverless-create-access-policy-idempotent-clienttoken#teardown#5 (DeleteAccessPolicy, expected 200, got 400).

No open issue covers these: the open OpenSearch Serverless issues are `20261029T175047Z-opensearchserverless-updateindex-validation` (UpdateIndex writing into a non-ACTIVE collection) and the two CloudFormation-side ones (`...-cloudformation-iam-opensearchserverless-...`, `...-cloudformation-opensearchserverless-3-net-new-causes-...`), none of which touch GetAccessPolicy/DeleteAccessPolicy on the aoss wire surface.

## Evidence
Replay of trace set simparity-wire-aws-v1 (emulator up; /__admin/health 200, data listener accepting; 215 steps, 210 passed, score 97.7%).

Cause 1 — fixture opensearchserverless-create-access-policy-idempotent-clienttoken, step task#4, operation GetAccessPolicy, verdict mismatch:
  expected status 200, actual status 400
  detail: "status: expected 200, got 400\n$.accessPolicyDetail: missing (expected {'createdDate': '<shaped-not-asserted>', 'description': 'idempotent clientToken probe', 'lastModifiedDate': '<shaped-not-asserted>', 'name': 'sim2real-probe-idem-fcc8755bf4', 'policy': [{'Rules': [{'Resource': ['collection/*'], 'Permission': ['aoss:DescribeCollectionItems'], 'ResourceType': 'collection'}], 'Principal': ['arn:aws:iam::000000000000:root']}], 'policyVersion': '{{policy_version}}', 'type': 'data'}, got None)"
  divergence_key: service=aoss|GetAccessPolicy|status=200->400|keys=$.accessPolicyDetail,status
  Expected (AWS): 200 with accessPolicyDetail.{type,name,description,policy,policyVersion,createdDate,lastModifiedDate} for the stored policy. Fixed text of the shape is the member set; the concrete name, description, document, version and dates above are this recording's values filling that template, not requirements.
  Actual (emulator): 400 and no accessPolicyDetail member.

Cause 2 — fixture opensearchserverless-create-access-policy-idempotent-clienttoken, step teardown#5, operation DeleteAccessPolicy, verdict mismatch:
  expected status 200, actual status 400
  detail: "status: expected 200, got 400"
  divergence_key: service=aoss|DeleteAccessPolicy|status=200->400|keys=status
  Expected (AWS): 200 with an empty body (DeleteAccessPolicyResponse models no members).
  Actual (emulator): 400.

Model evidence (smithy_query on services/service-com-amazonaws-opensearchserverless-opensearchserverless/smithy-model/com-amazonaws-opensearchserverless-opensearchserverless.json):
  service_info: sdkId OpenSearchServerless, version 2021-11-01, protocol awsJson1_0, arnNamespace/sigv4Name aoss.
  GetAccessPolicy: input {type (AccessPolicyType, required), name (PolicyName, required, length 3..32, pattern ^[a-z][a-z0-9-]+$)}; output {accessPolicyDetail}; errors InternalServerException(500), ResourceNotFoundException(404), ValidationException(400); readonly.
  DeleteAccessPolicy: input {type (required), name (required), clientToken (idempotencyToken, length 1..512)}; output {} (no members); errors ConflictException(409), InternalServerException(500), ResourceNotFoundException(404), ValidationException(400); idempotent.
  CreateAccessPolicy: output {accessPolicyDetail}; errors ConflictException(409), InternalServerException(500), ServiceQuotaExceededException(402), ValidationException(400).
The replayed requests satisfy every modeled input constraint, so ValidationException (the operations' only modeled 400) does not apply; the policy exists, so ResourceNotFoundException (404) does not apply either.

Code context (file/line citations only): services/service-com-amazonaws-opensearchserverless-opensearchserverless/src/ops/get_access_policy.rs:163-180 and src/ops/delete_access_policy.rs:167-184 are the handlers' only 400 exits (the AccessPolicyType guard); get_access_policy.rs:182-197 and delete_access_policy.rs:186-201 are the 404 not-found exits, and src/state.rs:2705 is the not-found wording. src/ops/create_access_policy.rs:243-322 is the create that stores the record and its clientToken entry; src/state.rs:3929 and src/state.rs:4008 are the delete and the clientToken replay lookups.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay trace set simparity-wire-aws-v1.
2. Replay fixture `opensearchserverless-create-access-policy-idempotent-clienttoken` against the aoss (OpenSearch Serverless, awsJson1_0) endpoint. Its earlier steps call CreateAccessPolicy with type `data`, a PolicyName matching ^[a-z][a-z0-9-]+$, a data-access policy document and a clientToken, re-sending the same clientToken to exercise the idempotent replay; those steps are accepted.
3. Step task#4 — call GetAccessPolicy with the same {type: "data", name: <that policy name>}. Observed: HTTP 400 with no accessPolicyDetail. Expected: HTTP 200 with accessPolicyDetail for the stored policy.
4. Step teardown#5 — call DeleteAccessPolicy with the same {type: "data", name: <that policy name>}. Observed: HTTP 400. Expected: HTTP 200 with an empty body, and the pair free to be created again.
5. Both steps must pass on re-replay; a 404 ResourceNotFoundException is NOT an acceptable substitute, since the policy was created in step 1 of the same fixture.
