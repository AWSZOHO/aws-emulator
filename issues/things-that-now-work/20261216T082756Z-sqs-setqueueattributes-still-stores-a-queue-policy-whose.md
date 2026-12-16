Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: sqs.queue-policy-action-names-outside-the-sqs-action-list-rejected
Issue-Shape-Id: com.amazonaws.sqs#AmazonSQS
Issue-Key: sqs.queue-policy-action-names-outside-the-sqs-action-list-rejected|_error#12|AssertionError|raise AssertionError(f"expected the call to be refused, but it succeeded: {result!r}")
Issue-Finder-Service: com.amazonaws.sqs#AmazonSQS
Issue-Trace-Services: com.amazonaws.sqs#AmazonSQS
Issue-Commit: 1f5ab4e59a8989d7dbac808e1536533b7e40f3d3

# sqs: SetQueueAttributes still stores a queue Policy whose Action is outside SQS's action list (partial wildcards, SendMessageBatch, unknown names, bare "*") with HTTP 200 instead of refusing it with InvalidParameterValue

> _Note: this issue was identified against the code base at commit `1f5ab4e59a8989d7dbac808e1536533b7e40f3d3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SetQueueAttributes

## Description
1 net-new root cause under the suite heading `### sqs` — the only failing check under that heading the report marks neither ALREADY FILED nor OWNED (the other twelve are all OWNED by open SQS issues and are skipped). PER-SERVICE BOOTSTRAP GATE: get_bootstrap_status() reports only `service-com-amazonaws-codaaccess-codaaccess-20261007` pending; `service-com-amazonaws-sqs-amazonsqs` is in the bootstrapped set and served every call in this check with 2xx (CreateQueue, GetQueueAttributes, SetQueueAttributes, SendMessage, sts:GetCallerIdentity, the iam role calls), so this is a fidelity finding, not a bootstrap gap.

PRIOR ART: resolved issue 20261203T050924Z-sqs-setqueueattributes-stores-a-queue-policy-whose-action.md carries this exact check id and this exact cause and claims it fixed; a resolved issue never covers a failure, and the emulator's answer is unchanged (still HTTP 200 with an empty body for the first offending Action), so the cause is re-filed here. The nearest OPEN SQS issues — 20261209T162225Z-sqs-6-causes-in-queue-url-addressing-addpermission.md (AddPermission labels/principals and queue-URL addressing) and 20261121T000000Z-sqs-3-causes-left-open-anonymous-sendmessage-trace-header-and-invalid-action.md (the Query protocol's InvalidAction sentence for an unknown wire `Action=` parameter) — are different surfaces and carry neither this replay key nor this cause. This is NOT a refusal-class regression (the emulator answers 200 where AWS refuses), so it is deliberately not opened with the REOPENS wording.

Cause 1 of 1: SetQueueAttributes accepts and stores a queue `Policy` document whose statement `Action` is not a name SQS publishes as a policy action, instead of refusing the whole call.
Failing check: sqs.queue-policy-action-names-outside-the-sqs-action-list-rejected

AWS: Smithy (com.amazonaws.sqs#AmazonSQS) models SetQueueAttributes with required QueueUrl and required Attributes (QueueAttributeMap, xmlName Attribute, flattened), an EMPTY output at HTTP 200, and the errors InvalidAddress (client, 404), InvalidAttributeName (400), InvalidAttributeValue (400), InvalidSecurity (403), OverLimit (403), QueueDoesNotExist (400 / AWS.SimpleQueueService.NonExistentQueue), RequestThrottled (403) and UnsupportedOperation (400 / AWS.SimpleQueueService.UnsupportedOperation). The per-value ActionName rule and the code it travels under are NOT modelled — recorded behavior only, and asserted byte-for-byte by the check: SQS validates every statement's `Action` against its own published action list BEFORE storing the document and refuses the call with Error.Code `InvalidParameterValue` and Error.Message `Value <action> for parameter ActionName is invalid. Reason: Please refer to the appropriate WSDL for a list of valid actions.` The FIXED text is `Value ` + ` for parameter ActionName is invalid. Reason: Please refer to the appropriate WSDL for a list of valid actions.`; the ONLY variable part is `<action>`, the offending Action string copied verbatim out of the submitted policy. Values AWS refuses that way, each its own row in the check: a partial wildcard (`sqs:Send*`, `sqs:*Message`), a name that is not a policy action (`sqs:SendMessageBatch`), an unknown action (`sqs:Bogus`), and bare `*`. Values AWS accepts: the full service wildcard `sqs:*`, and a lower-cased canonical name (`sqs:sendmessage`), which is stored exactly as written and is enforced. A refused SetQueueAttributes is atomic: the previously stored Policy stays in force byte-for-byte and the principal it granted keeps being able to send.

Emulator: every one of those five Action values is ACCEPTED. The first row (`sqs:Send*`) answers HTTP 200 with an empty JSON body (`content-type: application/x-amz-json-1.0`, `content-length: 2`) and no Error member at all, so the check fails at its first refusal assertion with `expected the call to be refused, but it succeeded`. The document AWS rejects is therefore what the queue now holds, and the rows after it (including bare `*`) are never reached. The legs BEFORE it pass and isolate the defect to ActionName validation: the lower-case `sqs:sendmessage` policy is stored as written, read back unchanged, and enforced for the assumed-role session's SendMessage.

Why: a client relying on AWS's behavior gets an over-permissive policy silently installed. A deployment, a policy linter or a least-privilege audit developed against the emulator stores `"Action": "*"` or `"Action": "sqs:Send*"` on a queue, reads it back and sees it in force — and then the identical call is refused in production with InvalidParameterValue, so the same template cannot deploy. Worse, because the emulator stores the document rather than refusing it, nothing distinguishes a policy AWS considers valid from one it rejects: a security test asserting "SQS refuses a wildcard Action" passes against AWS and silently misses the grant here, and a test reading the queue's effective grants sees a wildcard grant that could never exist on AWS.

Fix: the SetQueueAttributes handler's Policy validation in the SQS crate (the attribute-validation stage that parses the `Policy` attribute before it is written to queue state) — validate every statement's `Action`, whether a single string or a list, against SQS's published action list; refuse the WHOLE call with Error.Code InvalidParameterValue and the ActionName sentence above (the offending value substituted); leave the stored Policy attribute untouched on refusal; and keep accepting `sqs:*` and canonical action names irrespective of case. The same validation belongs on CreateQueue's Policy attribute.

Traces: the failing check above (run -> _error, check source lines 42 and 92 as the report prints them). No per-run value is part of the requirement: the queue name, queue URL, queue ARN, role/session ARN, account id and request id of this run merely fill the message and policy templates.

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator built from this checkout (emulator serving; bootstrap_signal false — 1890/2071 checks passed, 91.3%; 146 mismatched, 35 errored, 0 skipped, 0 unloadable). Per-service line: `sqs` 13 failed, of which 12 are marked OWNED and this is the one that is not.

[mismatch] sqs.queue-policy-action-names-outside-the-sqs-action-list-rejected
  File "check_sqs_queue_policy_action_names_outside_the_sqs_action_list_rejected.py", line 42, in run -> err = _error(lambda a=action: sqs.set_queue_attributes(QueueUrl=url, Attributes={"Policy": json.dumps(_policy(role_arn, queue_arn, a))}))
  File "check_sqs_queue_policy_action_names_outside_the_sqs_action_list_rejected.py", line 92, in _error -> raise AssertionError(f"expected the call to be refused, but it succeeded: {result!r}")
  AssertionError: expected the call to be refused, but it succeeded: {'ResponseMetadata': {'RequestId': '23699aed-9aa4-47a8-a657-ec8342a29588', 'HTTPStatusCode': 200, 'HTTPHeaders': {'content-type': 'application/x-amz-json-1.0', 'x-amzn-requestid': '...', 'content-length': '2', 'date': '...'}, 'RetryAttempts': 0}}

Expected (AWS), for each of the five Action values the check walks — 'sqs:Send*', 'sqs:*Message', 'sqs:SendMessageBatch', 'sqs:Bogus', '*' — SetQueueAttributes with Attributes={'Policy': '{"Version":"2012-10-17","Statement":[{"Sid":"role","Effect":"Allow","Principal":{"AWS":"<role arn>"},"Action":"<action>","Resource":"<queue arn>"}]}'} is refused with Error.Code 'InvalidParameterValue' and Error.Message exactly `Value <action> for parameter ActionName is invalid. Reason: Please refer to the appropriate WSDL for a list of valid actions.`, and GetQueueAttributes(AttributeNames=['Policy']) still returns the previously stored document (the lower-case 'sqs:sendmessage' grant), under which the granted session's SendMessage still succeeds.

Actual (emulator): the call SUCCEEDS — HTTP 200, empty body, no Error — for the first such Action ('sqs:Send*'), so the document AWS rejects is stored on the queue. The rows for 'sqs:*Message', 'sqs:SendMessageBatch', 'sqs:Bogus' and '*', the post-refusal "the old grant is still enforced" send, the acceptance of 'sqs:*', and the owner-side drain asserting exactly ['after-refused-updates', 'lower-case-action'] were never reached.

Legs that PASS before it, isolating the defect: SetQueueAttributes with Action 'sqs:sendmessage' is accepted; GetQueueAttributes returns that Action string byte-for-byte as written (lower-cased, not canonicalised); the assumed-role session's SendMessage under it becomes allowed.

Model basis: Smithy com.amazonaws.sqs#AmazonSQS SetQueueAttributes — required QueueUrl, required Attributes (QueueAttributeMap), empty output; modelled errors InvalidAddress/InvalidAttributeName/InvalidAttributeValue/InvalidSecurity/OverLimit/QueueDoesNotExist/RequestThrottled/UnsupportedOperation. InvalidParameterValue and the ActionName sentence are recorded behavior, not modelled.

## Steps to Reproduce
1. git_clone the repo, then run_behavioral_suite (it builds and boots the emulator).
2. Re-replay the check id in trace_ids: sqs.queue-policy-action-names-outside-the-sqs-action-list-rejected.
3. Or directly: sts GetCallerIdentity for the account; sqs CreateQueue a standard queue and read its QueueArn with GetQueueAttributes; iam CreateRole trusting arn:aws:iam::<account>:root for sts:AssumeRole; sts AssumeRole for a session.
4. sqs SetQueueAttributes with Attributes={'Policy': '{"Version":"2012-10-17","Statement":[{"Sid":"role","Effect":"Allow","Principal":{"AWS":"<role arn>"},"Action":"sqs:sendmessage","Resource":"<queue arn>"}]}'} — this must be ACCEPTED, must read back with the Action string exactly as written, and the assumed-role session's sqs:SendMessage must become allowed (this leg already works).
5. For each Action value in ('sqs:Send*', 'sqs:*Message', 'sqs:SendMessageBatch', 'sqs:Bogus', '*'), call sqs SetQueueAttributes with the same policy but that Action.
   Expected: HTTP 400 with Error.Code 'InvalidParameterValue' and Error.Message `Value <that action> for parameter ActionName is invalid. Reason: Please refer to the appropriate WSDL for a list of valid actions.`; and GetQueueAttributes(AttributeNames=['Policy']) still returning the step-4 document unchanged.
   Actual: HTTP 200 with an empty body, and the rejected document is now the queue's Policy.
6. Still required once step 5 refuses: the granted session's sqs:SendMessage must still succeed after all five refusals; SetQueueAttributes with Action 'sqs:*' must be accepted and read back as 'sqs:*'; and the owner must then receive exactly the two bodies sent under the valid policies.
7. Check CreateQueue's Policy attribute for the same missing validation.
