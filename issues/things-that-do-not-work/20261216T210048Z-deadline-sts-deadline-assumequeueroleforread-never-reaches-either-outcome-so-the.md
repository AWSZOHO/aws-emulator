Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: deadline__sts.queue-read-credentials-refused-while-the-role-trust-names-another-farm
Issue-Key: deadline__sts.queue-read-credentials-refused-while-the-role-trust-names-another-farm|_until#16|Timeout|time.sleep(pause)
Issue-Finder-Service: com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Trace-Services: com.amazonaws.deadline#Deadline com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Commit: 0bf892f1aa53404cc8d82ace6c0633f2710ec14d

# deadline AssumeQueueRoleForRead never reaches either outcome, so the queue-role trust scenario exhausts its 60 s budget with no verdict

> _Note: this issue was identified against the code base at commit `0bf892f1aa53404cc8d82ace6c0633f2710ec14d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AssumeQueueRoleForRead

## Description
Cause 1 of 1 — AssumeQueueRoleForRead never settles into the answer its queue-role trust implies, so the check is cut off at its 60 s budget.
AWS: Deadline Cloud assumes the queue role with the farm as source ARN. A queue role whose trust admits credentials.deadline.amazonaws.com for that farm serves AssumeQueueRoleForRead with credentials that sign as a session of exactly that role; after the trust is rewritten to name another farm the same call is refused with AccessDeniedException and a message of the form "Could not sts:AssumeRole <queue role arn>. Please check its trust policy to verify that it allows sts:AssumeRole by credentials.deadline.amazonaws.com" — the lead and tail are fixed text and the value between them is the queue role's ARN. Restoring the farm-scoped trust serves the role again. Recorded behavior only (the trust evaluation is not in the Smithy model).
Emulator: the check polls AssumeQueueRoleForRead with backoff for the outcome and never gets it; the whole 60 s budget is consumed inside that loop and the suite reports "Check timed out after 60.0s", so neither the served-credentials phase nor the refusal phase produces an answer. Nothing in the run shows the operation reaching a terminal answer for this farm/queue.
Why: a client cannot observe either half of the queue-role contract — it can neither obtain read credentials for a correctly trusted queue role nor see the trust-policy refusal, and a caller that waits on this call hangs rather than failing.
Fix: deadline's AssumeQueueRoleForRead handler and the queue-role trust evaluation behind it (the STS assume path keyed on the farm source ARN); it must answer terminally — credentials when the trust admits the farm, AccessDeniedException with the trust-policy message when it does not.
Traces: deadline__sts.queue-read-credentials-refused-while-the-role-trust-names-another-farm

## Evidence
Replay verdict: [mismatch] deadline__sts.queue-read-credentials-refused-while-the-role-trust-names-another-farm — Error: Check timed out after 60.0s. The check's own helper polls AssumeQueueRoleForRead up to 10 times with 2 s→20 s backoff until it is 'served' (or 'refused') as wanted and raises "AssumeQueueRoleForRead never became served/refused; last answer ..."; the 60 s budget expires inside that loop, so no terminal answer was produced. CreateFarm/CreateQueue/GetQueue in the same check answered normally.

## Steps to Reproduce
1. CreateFarm; create a role whose trust allows sts:AssumeRole by credentials.deadline.amazonaws.com scoped to that farm (aws:SourceArn), then CreateQueue(farmId, roleArn).
2. Call AssumeQueueRoleForRead(farmId, queueId) repeatedly — expect credentials that GetCallerIdentity resolves to a session of the queue role.
3. UpdateAssumeRolePolicy to name a different farm id and poll again — expect AccessDeniedException with the "Could not sts:AssumeRole <role arn>. Please check its trust policy ..." message. Observe instead that the call never reaches either outcome inside the check budget.
