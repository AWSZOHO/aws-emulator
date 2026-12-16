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
Issue-Commit: 8835da7893412b2914409d308a74c9408138da0f

# aoss access policy created under an idempotency clientToken is neither readable nor deletable

> _Note: this issue was identified against the code base at commit `8835da7893412b2914409d308a74c9408138da0f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetAccessPolicy

## Description
2 net-new causes, one root symptom: in the CreateAccessPolicy idempotency-token flow, the data access policy the recording shows as created and readable does not exist, or is not addressable, in the emulator afterwards. Both the read-back and the teardown delete are answered HTTP 400 where AWS answers 200.

Cause 1 of 2 - GetAccessPolicy cannot read back a policy created with a clientToken.
AWS: Smithy: GetAccessPolicy input is {type: AccessPolicyType (required), name: PolicyName (required, @length 3..32, @pattern "^[a-z][a-z0-9-]+$")}, output {accessPolicyDetail: AccessPolicyDetail}, @readonly; its only modeled errors are ValidationException (400), ResourceNotFoundException (404) and InternalServerException (500). After CreateAccessPolicy succeeds - including the idempotent replay where the same clientToken is resubmitted and the service returns the already-created policy rather than a ConflictException - a GetAccessPolicy for that (type, name) returns 200 with accessPolicyDetail carrying name, type, description, policy, policyVersion, createdDate and lastModifiedDate.
Emulator: answers HTTP 400 and serves no accessPolicyDetail at all. 400 is the ValidationException status, so a (type, name) pair that satisfies every modeled constraint on the input - a lower-case, hyphenated name of 30 characters matching ^[a-z][a-z0-9-]+$ and a valid `data` type - is being refused as malformed. Even on the reading that the policy is genuinely absent, 400 is the wrong answer: absence is ResourceNotFoundException with HTTP 404, never 400.
Why: a client that creates a policy and then reads it back - the normal create/confirm sequence, and the sequence every SDK waiter and CloudFormation-style provisioner uses - gets a client-fault refusal for a well-formed request. It cannot distinguish "my request was invalid" from "the resource is not there", and it cannot retry its way out, because 400 is not retryable. The created policy is effectively unreachable.
Hypothesis: the CreateAccessPolicy idempotency path keys the stored policy on the clientToken rather than on (type, name), so the replayed create never materialises the policy under the name the read addresses, and the read then falls through the handler's validation branch instead of its not-found branch.
Fix: CreateAccessPolicy's handler/state - store the created policy keyed by (type, name) and have the clientToken only suppress the duplicate create - plus GetAccessPolicy's handler, which must answer ResourceNotFoundException/404 (not 400) when the named policy is absent.
Traces: opensearchserverless-create-access-policy-idempotent-clienttoken#task#4.

Cause 2 of 2 - DeleteAccessPolicy cannot delete the same policy.
AWS: Smithy: DeleteAccessPolicy input {type (required), name (required, @length 3..32, @pattern "^[a-z][a-z0-9-]+$"), clientToken (idempotencyToken)}, empty output, @idempotent; modeled errors ConflictException (409), ValidationException (400), ResourceNotFoundException (404), InternalServerException (500). Deleting an existing access policy returns 200 with an empty body.
Emulator: answers HTTP 400 for the same well-formed (type, name), so the resource cannot be torn down. As above, a genuinely absent policy is a 404 ResourceNotFoundException, not a 400.
Why: the teardown half of every access-policy workflow fails, leaving the test/account state unclean; a client that must delete-then-recreate a policy is blocked with an unretryable client fault, and the policy-name namespace cannot be reclaimed.
Fix: DeleteAccessPolicy's handler and the shared access-policy lookup in state - resolve the policy by (type, name) and return 404 ResourceNotFoundException when it is missing instead of a 400.
Traces: opensearchserverless-create-access-policy-idempotent-clienttoken#teardown#5.

No open issue covers this flow; the nearest, 20261109T154357Z-cloudformation-iam-opensearchserverless-an-aws-opensearchserverless-accesspolicy-in.md, is about an AccessPolicy never being created from a CloudFormation stack and does not carry these replay keys.

## Evidence
Fixture opensearchserverless-create-access-policy-idempotent-clienttoken (policy name of the form sim2real-probe-idem-<suffix>, type 'data', description 'idempotent clientToken probe'):

Step task#4, GetAccessPolicy - expected status 200, actual 400.
  divergence detail: "status: expected 200, got 400" and "$.accessPolicyDetail: missing (expected {'createdDate': ..., 'description': 'idempotent clientToken probe', 'lastModifiedDate': ..., 'name': '<policy name>', 'policy': [{'Rules': [{'Resource': ['collection/*'], 'Permission': ['aoss:DescribeCollectionItems'], 'ResourceType': 'collection'}], 'Principal': ['arn:aws:iam::<account>:root']}], 'policyVersion': ..., 'type': 'data'}, got None)"
  divergence_key: service=aoss|GetAccessPolicy|status=200->400|keys=$.accessPolicyDetail,status

Step teardown#5, DeleteAccessPolicy - expected status 200, actual 400.
  divergence detail: "status: expected 200, got 400"
  divergence_key: service=aoss|DeleteAccessPolicy|status=200->400|keys=status

Both refusals use the ValidationException status 400 for input that satisfies every modeled constraint on PolicyName (@length 3..32, @pattern ^[a-z][a-z0-9-]+$) and AccessPolicyType; neither GetAccessPolicy nor DeleteAccessPolicy models any other 400 condition for a well-formed (type, name).

## Steps to Reproduce
1. Replay fixture opensearchserverless-create-access-policy-idempotent-clienttoken against the emulator.
2. CreateAccessPolicy with type='data', a name matching ^[a-z][a-z0-9-]+$ (3..32 chars), a data-access policy document and an explicit clientToken; then resubmit the identical request with the SAME clientToken to exercise the idempotent replay.
3. Step task#4: call GetAccessPolicy with that same type and name. Expected 200 with accessPolicyDetail (name, type, description, policy, policyVersion, createdDate, lastModifiedDate); observed HTTP 400 with no accessPolicyDetail.
4. Step teardown#5: call DeleteAccessPolicy with that type and name. Expected 200 with an empty body; observed HTTP 400.
5. Also confirm the not-found contract: GetAccessPolicy/DeleteAccessPolicy for a well-formed name that was never created must answer 404 ResourceNotFoundException, not 400.
