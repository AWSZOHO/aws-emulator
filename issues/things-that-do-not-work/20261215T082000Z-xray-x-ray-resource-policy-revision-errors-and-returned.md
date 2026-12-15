Issue-Source: trace-sweep-divergence
Issue-Trace: xray-delete-resource-policy-name-length-bound
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: xray-delete-resource-policy-name-length-bound xray-delete-resource-policy-name-pattern xray-resource-policy-management
Issue-Shape-Id: com.amazonaws.xray#AWSXRay
Issue-Key: xray|PutResourcePolicy|2xx->2xx|$.ResourcePolicy.PolicyDocument
Issue-Key: xray|DeleteResourcePolicy|4xx->4xx|$.Message
Issue-Key: xray|DeleteResourcePolicy|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: xray|PutResourcePolicy|4xx->4xx|$.Message
Issue-Finder-Service: com.amazonaws.xray#AWSXRay
Issue-Trace-Services: com.amazonaws.xray#AWSXRay
Issue-Commit: d39fd8b52ad86ad945f3c5bfebdf17d6c490a66b

# X-Ray resource policy revision errors and returned policy document diverge from AWS

> _Note: this issue was identified against the code base at commit `d39fd8b52ad86ad945f3c5bfebdf17d6c490a66b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutResourcePolicy

## Description
Four net-new causes in the X-Ray resource-policy surface (PutResourcePolicy / DeleteResourcePolicy): the policy document the service reports back is not the rendering AWS reports, and every revision-conflict refusal carries the wrong message — and, for one input class, the wrong error shape entirely. All four are in the resource-policy handlers and their shared message constants, which is why they are filed together. They are NOT covered by the open issue 20261022T013648Z-xray-putresourcepolicy-stub.md (that issue asks for PutResourcePolicy to be implemented at all; it now answers 200/400, so these are fidelity gaps on top of it), nor by 20261022T142349Z-xray-x-ray-group-and-trace-segment-destination-responses.md or 20261209T162240Z-xray-x-ray-success-response-serialization-drops-and-fabricates.md, which own the group / sampling / trace-graph response clusters only.

Cause 1 of 4 — PutResourcePolicy reports the submitted document text instead of AWS's rendering of it (fixture xray-delete-resource-policy-name-length-bound, step task#1; same cluster: task#3, task#6).
AWS: recorded behavior only — the Smithy model types PutResourcePolicyRequest$PolicyDocument and ResourcePolicy$PolicyDocument as plain strings with no normalization trait, and the output member is documented as "the resource policy document, as provided in the PutResourcePolicyRequest". The recording nevertheless shows HTTP 200 whose $.ResourcePolicy.PolicyDocument differs from the request text: a policy statement whose `Action` element was submitted as a one-element array is reported with that element as a bare scalar string, every other part of the document (Version, Sid, Effect, Principal, Resource, Condition and their order) unchanged. Hypothesis: AWS parses the IAM policy document and re-serializes it canonically, collapsing a single-valued policy element to a scalar, so the document a reader gets back is the canonical form of what was stored, not the submitted bytes.
Emulator: returns 200 with the request's document echoed verbatim, so the one-element `Action` array survives as an array. state/resource_policies.rs stores `policy_document: document.to_string()` ("stored as submitted") and ResourcePolicyRecord::to_resource_policy clones that string straight onto the wire.
Why: a client that stores a policy and then compares, diffs or re-submits the document it reads back (the usual read-modify-write on a resource policy, and any assertion that the grant it installed is the grant in force) sees a document that is byte-different from AWS's for the same input, so equality checks that pass against AWS fail here, and a config-drift detector reports permanent drift.
Fix: PutResourcePolicy's state write / response rendering — the single place a stored document becomes a wire value, so ListResourcePolicies reports the same rendering.

Cause 2 of 4 — DeleteResourcePolicy's revision-conflict message is the model's doc sentence, not AWS's message (fixture xray-delete-resource-policy-name-length-bound, step task#4; same cluster: xray-delete-resource-policy-name-pattern#task#1, xray-resource-policy-management#task#7, xray-resource-policy-management#teardown#8).
AWS: 400 InvalidPolicyRevisionIdException (Smithy: DeleteResourcePolicy errors include InvalidPolicyRevisionIdException, httpError 400; DeleteResourcePolicyRequest$PolicyRevisionId — "if the provided revision id does not match the latest policy revision id, an InvalidPolicyRevisionIdException exception is returned") with $.Message = "Another concurrent request has modified or deleted the resource policy <PolicyName>". Fixed text: "Another concurrent request has modified or deleted the resource policy "; variable part: the request's own PolicyName, appended verbatim (the recording's long probe name is only that run's value, not part of the template).
Emulator: 400 with $.Message = "A policy revision id was provided which does not match the latest policy revision." — the model's documentation sentence for the shape, carrying no PolicyName at all (crate::state::INVALID_POLICY_REVISION_MESSAGE, services/service-com-amazonaws-xray-awsxray/src/state/resource_policies.rs).
Why: callers and operators match on this message to tell an optimistic-concurrency conflict from other 400s and to learn WHICH policy lost the race; the emulator's text names no policy, so a client handling several policies cannot attribute the conflict and any log/alarm pattern keyed to AWS's wording never fires.
Fix: DeleteResourcePolicy's revision-mismatch branch and the shared message constant it uses — the message must be built from the request's PolicyName.

Cause 3 of 4 — DeleteResourcePolicy of a policy that is not held answers the wrong error shape and message (fixture xray-delete-resource-policy-name-length-bound, step task#8).
AWS: 400 InvalidPolicyRevisionIdException with the same $.Message = "Another concurrent request has modified or deleted the resource policy <PolicyName>" — i.e. a delete that states a revision for a name the account does not hold is the SAME "modified or deleted" class, not a missing-parameter class (Smithy: InvalidPolicyRevisionIdException, "a policy revision id was provided which does not match the latest policy revision"; InvalidRequestException is documented as "the request is missing required parameters or has invalid parameters").
Emulator: 400 with x-amzn-errortype: InvalidRequestException and $.Message = "Policy with name <PolicyName> does not exist" — an error shape AWS does not use for this input and a message of the emulator's own invention (delete_resource_policy.rs's not-held branch via crate::state::no_such_policy_message).
Why: an SDK raises the error class from x-amzn-errortype, so a client that catches InvalidPolicyRevisionIdException (the documented atomic-delete failure) does not catch this refusal at all and surfaces an unexpected InvalidRequestException instead — the delete-if-revision-matches idiom breaks rather than being retried.
Fix: DeleteResourcePolicy's handler — a stated revision that matches nothing in force, including the case where the policy is absent, belongs in the InvalidPolicyRevisionIdException branch with that branch's message.

Cause 4 of 4 — PutResourcePolicy's revision-conflict message is likewise the doc sentence, and AWS's wording for the Put class differs from the Delete one (fixture xray-resource-policy-management, step task#4).
AWS: 400 InvalidPolicyRevisionIdException (Smithy: PutResourcePolicy errors include InvalidPolicyRevisionIdException, httpError 400) with $.Message = "Another concurrent request has modified the resource policy <PolicyName>" — fixed text "Another concurrent request has modified the resource policy " (no "or deleted", unlike DeleteResourcePolicy) plus the request's PolicyName.
Emulator: 400 with $.Message = "A policy revision id was provided which does not match the latest policy revision.", the same constant as cause 2 — so the emulator collapses two differently worded AWS classes into one message and drops the policy name.
Why: same as cause 2, and additionally a client that distinguishes "modified" from "modified or deleted" to decide whether to re-read or re-create the policy cannot do so.
Fix: PutResourcePolicy's revision-mismatch branch — it needs its own message template, built from the request's PolicyName, separate from DeleteResourcePolicy's.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator (49 fixtures, 263 steps, 227 passed):

Cause 1 — xray-delete-resource-policy-name-length-bound#task#1, PutResourcePolicy, expected 200 / actual 200:
  $.ResourcePolicy.PolicyDocument: value_mismatch
    expected: {"Version":"2012-10-17","Statement":[{"Sid":"SnsTraceWrite","Effect":"Allow","Principal":{"Service":"sns.amazonaws.com"},"Action":"xray:PutTraceSegments","Resource":"*","Condition":{"StringEquals":{"aws:SourceAccount":"000000000000"}}}]}
    actual:   {"Version":"2012-10-17","Statement":[{"Sid":"SnsTraceWrite","Effect":"Allow","Principal":{"Service":"sns.amazonaws.com"},"Action":["xray:PutTraceSegments"],"Resource":"*","Condition":{"StringEquals":{"aws:SourceAccount":"000000000000"}}}]}
  (cluster also: #task#3, #task#6)

Cause 2 — xray-delete-resource-policy-name-length-bound#task#4, DeleteResourcePolicy, expected 400 / actual 400:
  $.Message: expected 'Another concurrent request has modified or deleted the resource policy <PolicyName>'
             actual   'A policy revision id was provided which does not match the latest policy revision.'
  (cluster also: xray-delete-resource-policy-name-pattern#task#1, xray-resource-policy-management#task#7, xray-resource-policy-management#teardown#8)

Cause 3 — xray-delete-resource-policy-name-length-bound#task#8, DeleteResourcePolicy, expected 400 / actual 400:
  $.Message: expected 'Another concurrent request has modified or deleted the resource policy <PolicyName>'
             actual   'Policy with name <PolicyName> does not exist'
  $headers.x-amzn-errortype: shape_mismatch, actual 'InvalidRequestException' (AWS answers InvalidPolicyRevisionIdException for this input)

Cause 4 — xray-resource-policy-management#task#4, PutResourcePolicy, expected 400 / actual 400:
  $.Message: expected 'Another concurrent request has modified the resource policy <PolicyName>'
             actual   'A policy revision id was provided which does not match the latest policy revision.'

Emulator source backing the diagnosis: services/service-com-amazonaws-xray-awsxray/src/state/resource_policies.rs:101-112 (INVALID_POLICY_REVISION_MESSAGE, no_such_policy_message) and :135-144 (to_resource_policy echoes the stored text); services/service-com-amazonaws-xray-awsxray/src/ops/put_resource_policy.rs:267-309; services/service-com-amazonaws-xray-awsxray/src/ops/delete_resource_policy.rs:157-189.

Smithy consulted: PutResourcePolicy (errors InvalidPolicyRevisionIdException/LockoutPrevention/MalformedPolicyDocument/PolicyCountLimit/PolicySizeLimit @400, Throttled @429; output ResourcePolicy), DeleteResourcePolicy (errors InvalidPolicyRevisionIdException @400, InvalidRequestException @400, Throttled @429), shapes InvalidPolicyRevisionIdException / InvalidRequestException / ResourcePolicy / PolicyDocument (model services/service-com-amazonaws-xray-awsxray/smithy-model/com-amazonaws-xray-awsxray.json).

## Steps to Reproduce
1. Boot the xray emulator from this checkout and replay the simparity-wire-aws-v1 corpus.
2. Cause 1: PutResourcePolicy with a PolicyName and a policy document whose statement writes `"Action": ["xray:PutTraceSegments"]` (a one-element array). Read $.ResourcePolicy.PolicyDocument from the 200: the emulator returns the array form, AWS returns `"Action":"xray:PutTraceSegments"`. Replay xray-delete-resource-policy-name-length-bound#task#1 (also #task#3, #task#6).
3. Cause 2: store a policy, then DeleteResourcePolicy for it with a PolicyRevisionId that is not the one in force. Observe 400 whose Message is the model's doc sentence instead of 'Another concurrent request has modified or deleted the resource policy <PolicyName>'. Replay xray-delete-resource-policy-name-length-bound#task#4.
4. Cause 3: DeleteResourcePolicy naming a PolicyName the account does not hold, with a PolicyRevisionId. Observe x-amzn-errortype: InvalidRequestException and Message 'Policy with name <PolicyName> does not exist' instead of InvalidPolicyRevisionIdException with the 'modified or deleted' message. Replay xray-delete-resource-policy-name-length-bound#task#8.
5. Cause 4: PutResourcePolicy for an existing PolicyName with a stale PolicyRevisionId. Observe the same doc sentence instead of 'Another concurrent request has modified the resource policy <PolicyName>'. Replay xray-resource-policy-management#task#4.
