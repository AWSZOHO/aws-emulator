Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: xray.concurrent-put-resource-policy-optimistic-lock xray.put-resource-policy-optimistic-lock-fails xray.delete-resource-policy-wrong-revision-fails xray.put-resource-policy-lockout-prevented xray.resource-policy-lockout-prevention-rejected xray.put-resource-policy-roundtrip-and-list
Issue-Shape-Id: com.amazonaws.xray#AWSXRay
Issue-Key: xray.concurrent-put-resource-policy-optimistic-lock|run#15|AssertionError|assert all(m == expected for m in messages), messages
Issue-Key: xray.put-resource-policy-optimistic-lock-fails|run#12|AssertionError|assert put_message == f"Another concurrent request has modified the resource policy {name}", (
Issue-Key: xray.delete-resource-policy-wrong-revision-fails|run#12|AssertionError|assert error.get("Message") == (
Issue-Key: xray.put-resource-policy-lockout-prevented|run#15|AssertionError|assert message == (
Issue-Key: xray.resource-policy-lockout-prevention-rejected|_error_code#11|AssertionError|raise AssertionError(f"expected the call to be rejected, but it SUCCEEDED and returned {result!r}")
Issue-Key: xray|DeleteResourcePolicy|InvalidRequestException
Issue-Finder-Service: com.amazonaws.xray#AWSXRay
Issue-Trace-Services: com.amazonaws.xray#AWSXRay
Issue-Commit: 174712b979f6e54d965423cd53074a697880e43a

# X-Ray resource-policy refusals: lockout check misses a self-naming Deny, and every refusal message is the Smithy doc sentence instead of AWS's wording (5 causes)

> _Note: this issue was identified against the code base at commit `174712b979f6e54d965423cd53074a697880e43a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutResourcePolicy

## Description
Five net-new behavioral root causes in the X-Ray resource-policy surface (PutResourcePolicy / DeleteResourcePolicy). They all live in the resource-policy handlers and the shared message constants those handlers draw from, which is why they are filed together. The common shape of four of them: the emulator answers the correct error CODE but uses the Smithy *documentation sentence* of the error shape as the error MESSAGE, where AWS emits a request-specific message naming the policy. The fifth is an over-permissive gap: a self-locking policy document AWS refuses is accepted with 200.

Relationship to already-open issues: 20261215T082000Z-xray-x-ray-resource-policy-revision-errors-and-returned.md was raised from the WIRE corpus and its causes 2 and 4 describe the same two revision-conflict message constants as Cause 1 and Cause 2 below; those two causes are restated here because they are also reached behaviorally and because this issue's check ids are the ones a fixer must re-replay. Causes 3, 4 and 5 are NOT in that issue, nor in 20261022T013648Z-xray-putresourcepolicy-stub.md (PutResourcePolicy now answers 200/400, so these are fidelity gaps on top of it), nor in 20261022T142349Z / 20261209T162240Z, which own the group / sampling / trace-graph response clusters only.

Cause 1 of 5 — PutResourcePolicy's stale-revision refusal does not carry AWS's message (failing checks: xray.put-resource-policy-optimistic-lock-fails, xray.concurrent-put-resource-policy-optimistic-lock).
AWS: 400 InvalidPolicyRevisionIdException (Smithy: PutResourcePolicy errors include InvalidPolicyRevisionIdException, httpError 400; PutResourcePolicyRequest$PolicyRevisionId is the optimistic-lock input) with Message = "Another concurrent request has modified the resource policy <PolicyName>". Fixed text: "Another concurrent request has modified the resource policy " (no "or deleted" — that is DeleteResourcePolicy's wording); variable part: the request's own PolicyName, appended verbatim. The concrete name in any one replay is that run's value, not part of the template.
Emulator: 400 InvalidPolicyRevisionIdException with Message = "A policy revision id was provided which does not match the latest policy revision." — verbatim the first sentence of the Smithy doc for shape InvalidPolicyRevisionIdException, naming no policy at all. Identical text is returned for every racer in the concurrent variant.
Why: clients and operators match on this message to tell an optimistic-concurrency conflict from other 400s and to learn WHICH policy lost the race; with no PolicyName in the text, a client managing several policies cannot attribute the conflict, and any log pattern or alarm keyed to AWS's wording never fires.
Fix: PutResourcePolicy's revision-mismatch branch and the shared message constant it uses — the message must be built from the request's PolicyName and must be distinct from DeleteResourcePolicy's.

Cause 2 of 5 — DeleteResourcePolicy's stale-revision refusal does not carry AWS's message (failing checks: xray.delete-resource-policy-wrong-revision-fails; also asserted later in xray.put-resource-policy-optimistic-lock-fails).
AWS: 400 InvalidPolicyRevisionIdException (Smithy: DeleteResourcePolicy errors include InvalidPolicyRevisionIdException, httpError 400) with Message = "Another concurrent request has modified or deleted the resource policy <PolicyName>". Fixed text: "Another concurrent request has modified or deleted the resource policy "; variable part: the request's PolicyName.
Emulator: 400 InvalidPolicyRevisionIdException with the same doc sentence as Cause 1, "A policy revision id was provided which does not match the latest policy revision." — so the emulator collapses two differently worded AWS classes into one constant and drops the policy name.
Why: as Cause 1, plus a client that distinguishes "modified" from "modified or deleted" to decide whether to re-read or re-create the policy cannot do so.
Fix: DeleteResourcePolicy's revision-mismatch branch and the shared message constant.

Cause 3 of 5 — LockoutPreventionException's message is the Smithy doc sentence, not AWS's message (failing check: xray.put-resource-policy-lockout-prevented).
AWS: 400 LockoutPreventionException (Smithy: PutResourcePolicy errors include LockoutPreventionException, httpError 400) with Message = "The new resource policy will not allow the caller of this request to call PutResourcePolicy in the future." — the whole message is fixed text, with no variable part.
Emulator: 400 LockoutPreventionException with Message = "The provided resource policy would prevent the caller of this request from calling PutResourcePolicy in the future." — verbatim the `doc` string of shape LockoutPreventionException in the Smithy model, which is prose describing the error, not the message AWS returns.
Why: the code is right but the text is not AWS's, so a client or test that surfaces or matches the refusal reason sees a different sentence than production; operators reading an emulator-backed run cannot correlate it with the message in real logs.
Fix: PutResourcePolicy's lockout-prevention branch — replace the doc-string constant with AWS's fixed message text.

Cause 4 of 5 — the lockout-prevention check does not detect a Deny statement naming the caller's own principal, so a self-locking policy is accepted (failing check: xray.resource-policy-lockout-prevention-rejected). This is the most severe cause: the emulator ACCEPTS a call AWS refuses.
AWS: 400 LockoutPreventionException with the message in Cause 3, and the policy is NOT persisted, when the submitted document contains a statement with Effect=Deny, Action covering xray:PutResourcePolicy and a Principal that resolves to the caller's own identity (the ARN GetCallerIdentity reports), and BypassPolicyLockoutCheck is absent/false. With BypassPolicyLockoutCheck=true the same document is accepted and listed (Smithy: PutResourcePolicyRequest$BypassPolicyLockoutCheck, boolean, default false — the documented opt-out of this very check).
Emulator: returns HTTP 200 and persists the policy (response carries ResourcePolicy with PolicyName, the echoed document and PolicyRevisionId "1"). A wildcard-Principal / Action "xray:*" Deny IS refused (Cause 3's check reaches the message assertion), so the check appears to be shaped on the wildcard form only and does not evaluate a Deny whose Principal.AWS is the caller's concrete ARN with Action "xray:PutResourcePolicy".
Why: the emulator lets a caller install exactly the policy AWS exists to stop — one that locks the account out of its own PutResourcePolicy. A user validating a guardrail against the emulator concludes the dangerous document is acceptable, then has the same deployment rejected by AWS; and the BypassPolicyLockoutCheck flag becomes meaningless because the unbypassed path already succeeds.
Fix: PutResourcePolicy's policy-lockout evaluation — it must resolve the statement's Principal against the caller's identity (not only wildcards) and treat an explicit Deny of xray:PutResourcePolicy on the caller as lockout, refusing before any state write, while still honouring BypassPolicyLockoutCheck=true.

Cause 5 of 5 — DeleteResourcePolicy of an absent policy returns an invented message (failing check: xray.put-resource-policy-roundtrip-and-list).
AWS: 400 InvalidRequestException (Smithy: DeleteResourcePolicy errors include InvalidRequestException, httpError 400 defaulted; documented as "the request is missing required parameters or has invalid parameters") with Message = "The resource policy <PolicyName> does not exist." Fixed text: "The resource policy " ... " does not exist." including the terminating period; variable part: the request's PolicyName.
Emulator: 400 InvalidRequestException with Message = "Policy with name <PolicyName> does not exist" — different fixed text and no terminating period. (The error code here is correct; this is the no-revision-id delete of a name not held, which is a different input class from cause 3 of 20261215T082000Z, where a delete that DOES state a revision id answers the wrong error shape.)
Why: the refusal is correctly classed but worded differently from AWS, so idempotent-delete helpers that treat AWS's exact "The resource policy X does not exist." as benign re-raise here, and the check's own teardown path (which whitelists that exact pair) breaks.
Fix: DeleteResourcePolicy's policy-not-found branch and the message helper it calls.

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator from this checkout (183/193 passed; the xray service 163/170). All six failures below are mismatches, i.e. the emulator answered and answered differently.

Cause 1 — xray.put-resource-policy-optimistic-lock-fails:
  AssertionError: unexpected message: 'A policy revision id was provided which does not match the latest policy revision.'
  expected: put_message == f"Another concurrent request has modified the resource policy {name}"
  (the error CODE InvalidPolicyRevisionIdException matched; only the message diverged)
Cause 1 — xray.concurrent-put-resource-policy-optimistic-lock (5 racers pinning one base revision; exactly one won and four were refused with the right code):
  AssertionError: ['A policy revision id was provided which does not match the latest policy revision.', x4]
  expected each: "Another concurrent request has modified the resource policy <PolicyName>"

Cause 2 — xray.delete-resource-policy-wrong-revision-fails:
  AssertionError: the refusal must name the policy, got {'Message': 'A policy revision id was provided which does not match the latest policy revision.', 'Code': 'InvalidPolicyRevisionIdException'}
  expected: "Another concurrent request has modified or deleted the resource policy <PolicyName>"

Cause 3 — xray.put-resource-policy-lockout-prevented:
  AssertionError: unexpected message: 'The provided resource policy would prevent the caller of this request from calling PutResourcePolicy in the future.'
  expected: "The new resource policy will not allow the caller of this request to call PutResourcePolicy in the future."
  (reached only because the wildcard-Deny document WAS refused with LockoutPreventionException, so the code path exists)

Cause 4 — xray.resource-policy-lockout-prevention-rejected:
  AssertionError: expected the call to be rejected, but it SUCCEEDED and returned {'ResponseMetadata': {'HTTPStatusCode': 200, ...}, 'ResourcePolicy': {'PolicyName': '<name>', 'PolicyDocument': '{"Version": "2012-10-17", "Statement": [{"Sid": "DenySelfPutResourcePolicy", "Effect": "Deny", "Principal": {"AWS": "<the caller ARN from GetCallerIdentity>"}, "Action": "xray:PutResourcePolicy", "Resource": "*"}]}', 'PolicyRevisionId': '1', 'LastUpdatedTime': ...}}
  expected: 400 LockoutPreventionException, document not persisted. (The specific ARN, policy name, revision and timestamp above are that run's values; the requirement is that a Deny of xray:PutResourcePolicy on the caller's own principal is refused.)

Cause 5 — xray.put-resource-policy-roundtrip-and-list:
  AssertionError: unexpected message: 'Policy with name <PolicyName> does not exist'
  expected: f"The resource policy {name} does not exist."
  (second DeleteResourcePolicy of the same name, no PolicyRevisionId; Code InvalidRequestException matched)

Smithy consulted (model services/service-com-amazonaws-xray-awsxray/smithy-model/com-amazonaws-xray-awsxray.json):
  PutResourcePolicy — input PolicyName (required, @length 1..128, @pattern ^[\w+=,.@-]+$), PolicyDocument (required), PolicyRevisionId, BypassPolicyLockoutCheck (boolean, default false); output ResourcePolicy; errors InvalidPolicyRevisionIdException/LockoutPreventionException/MalformedPolicyDocumentException/PolicyCountLimitExceededException/PolicySizeLimitExceededException @400, ThrottledException @429; POST /PutResourcePolicy, 200.
  DeleteResourcePolicy — input PolicyName (required, same constraints), PolicyRevisionId; errors InvalidPolicyRevisionIdException @400, InvalidRequestException @400 (defaulted), ThrottledException @429.
  Shape docs the emulator is emitting as messages: LockoutPreventionException.doc = "The provided resource policy would prevent the caller of this request from calling PutResourcePolicy in the future."; InvalidPolicyRevisionIdException.doc = "A policy revision id was provided which does not match the latest policy revision. ..." — both appear verbatim as the emulator's Message values, which is the signature of this cluster.

## Steps to Reproduce
1. Boot the xray emulator from this checkout and replay the simparity-behavioral-aws-v1 suite (xray service).
2. Cause 1: PutResourcePolicy a policy, keep its PolicyRevisionId, PutResourcePolicy again with that revision (advancing it), then PutResourcePolicy a third time still pinning the now-stale revision. Observe 400 InvalidPolicyRevisionIdException whose Message is the doc sentence instead of "Another concurrent request has modified the resource policy <PolicyName>". Re-replay xray.put-resource-policy-optimistic-lock-fails and, for the racing form (5 concurrent Puts pinning one base revision, 1 winner and 4 refusals), xray.concurrent-put-resource-policy-optimistic-lock.
3. Cause 2: with the same setup, DeleteResourcePolicy using the stale PolicyRevisionId. Observe the same doc sentence instead of "Another concurrent request has modified or deleted the resource policy <PolicyName>". Re-replay xray.delete-resource-policy-wrong-revision-fails.
4. Cause 3: PutResourcePolicy a document with Effect=Deny, Principal "*", Action "xray:*", Resource "*" and no BypassPolicyLockoutCheck. The code LockoutPreventionException is right; the Message is "The provided resource policy would prevent..." instead of "The new resource policy will not allow the caller of this request to call PutResourcePolicy in the future.". Re-replay xray.put-resource-policy-lockout-prevented.
5. Cause 4: read the caller ARN from GetCallerIdentity, then PutResourcePolicy a document with one statement {Effect: Deny, Principal: {AWS: <that caller ARN>}, Action: "xray:PutResourcePolicy", Resource: "*"} and no BypassPolicyLockoutCheck. The emulator returns 200 and ListResourcePolicies shows the policy; AWS returns 400 LockoutPreventionException and stores nothing. Then repeat with BypassPolicyLockoutCheck=true and confirm it is accepted and listed (that half must keep working). Re-replay xray.resource-policy-lockout-prevention-rejected.
6. Cause 5: PutResourcePolicy a policy, DeleteResourcePolicy it (no PolicyRevisionId), then DeleteResourcePolicy the same name again. Observe 400 InvalidRequestException with Message "Policy with name <PolicyName> does not exist" instead of "The resource policy <PolicyName> does not exist.". Re-replay xray.put-resource-policy-roundtrip-and-list.
