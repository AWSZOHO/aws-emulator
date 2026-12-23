Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: iam.session-of-a-deleted-role-against-resource-policies
Issue-Shape-Id: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Key: iam.session-of-a-deleted-role-against-resource-policies|_send#37|Timeout|return client.send_message(QueueUrl=url, MessageBody="probe")
Issue-Finder-Service: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Trace-Services: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: c6a47c4a502acdc4291a1c4a1b696ddfd753f393

# REOPENS 20261212T162241Z-iam-a-session-credential-of-a-deleted-role.md: a deleted role's session credential is still honoured, so the deleted-role resource-policy check again hangs to the 60 s cap

> _Note: this issue was identified against the code base at commit `c6a47c4a502acdc4291a1c4a1b696ddfd753f393`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteRole

## Description
REOPENS 20261212T162241Z-iam-a-session-credential-of-a-deleted-role.md: the check that issue claimed to fix (iam.session-of-a-deleted-role-against-resource-policies) still ends 'Check timed out after 60.0s' with no phase comparison reached. This is not a new defect — it is the same cause, re-observed.

One root cause. Cause count: 1.

=== Cause 1 of 1: DeleteRole does not invalidate the temporary credentials of that role's existing sessions, so the bounded wait for the credential to be refused never converges ===
Failing check: iam.session-of-a-deleted-role-against-resource-policies.

AWS: once DeleteRole succeeds, every still-unexpired session credential minted from that role by sts:AssumeRole stops working: STS and the data-plane services alike refuse it with HTTP 403, error code 'InvalidClientTokenId' and message 'The security token included in the request is invalid.' — fixed text, no variable parts. That holds for sts:GetCallerIdentity, for sqs:SendMessage to a queue whose resource policy names the session ARN or the role ARN, and for sqs:GetQueueAttributes; and it keeps holding after a role of the SAME NAME is recreated, because the recreated role is a different principal with a new unique id and does not adopt the old sessions. A new session of the recreated role is then authorized only by its own grants: SendMessage to the queue whose policy named the OLD role ARN is refused with code 'AccessDenied' and message 'User: <caller session ARN> is not authorized to perform: sqs:<action> on resource: <queue ARN> because no identity-based policy allows the sqs:<action> action' — fixed text with the caller session ARN, the lowercase action name and the queue ARN taken from the request and from state — while GetQueueAttributes on the queue its inline grant names succeeds. The same reference fixes the companion effect: a resource policy whose Principal named a now-deleted role reads back REWRITTEN to the role's unique id — 'AROA...' for the role grant and 'AROA...:<session name>' for the session grant — never the ARN. Smithy (iam DeleteRole): input RoleName @required, @length 1-64, @pattern ^[\w+=,.@-]+$; modeled errors NoSuchEntityException (404), DeleteConflictException/ConcurrentModificationException/LimitExceededException (409), UnmodifiableEntityException (400), ServiceFailureException (500). The model says nothing about credential invalidation, so that part is recorded behavior only, documented at https://docs.aws.amazon.com/IAM/latest/UserGuide/reference_policies_elements_principal.html.

Emulator: the check is terminated with 'Error: Check timed out after 60.0s'. After DeleteRolePolicy + DeleteRole, and after GetRole answers NoSuchEntity on three consecutive polls (so the deletion IS visible on the control plane), the old session's credential keeps being accepted on the data plane. The only unbounded wait in the check is the poll that waits for the first 'InvalidClientTokenId' from GetQueueAttributes with the old credential; it backs off and re-probes until it has consumed the runner's remaining budget, after which the check's remaining paced work (the deleted-phase probes, the stored-Principal read-back, the role recreation and the new session's probes) cannot complete and the runner kills it at the 60 s cap. Hypothesis (the replay reports only the timeout): the poll never converging is what consumes the budget — the same signature the prior, now-'fixed' issue recorded for this check (its Issue-Key pins the timeout at `_send`).

Why: a client that revokes access by deleting a role believes the revocation takes effect the moment DeleteRole returns. Here the deleted role's outstanding session keeps calling data-plane APIs and keeps being authorized by resource policies that name it, so a privilege revocation silently does not revoke — the worst possible direction for an authorization divergence. A caller also cannot tell a live session from a dead one, because the refusal code and message that mark that boundary never appear.

Fix: the session/credential state shared by the IAM control plane and the STS token validator — DeleteRole must invalidate the sessions derived from that role so that token validation on every service answers InvalidClientTokenId, a recreated same-name role must receive a fresh unique id rather than inheriting the old role's sessions, and the resource-policy store must rewrite a Principal naming a deleted role to that role's unique id.

Traces: iam.session-of-a-deleted-role-against-resource-policies.

## Evidence
Failing check iam.session-of-a-deleted-role-against-resource-policies (verdict: mismatch). Replay detail: 'Error: Check timed out after 60.0s'.

Expected (AWS), per phase/caller/probe:
- live + old session: GetCallerIdentity, SendMessage on the session-named queue, SendMessage on the role-named queue and GetQueueAttributes all succeed.
- deleted + old session: all four refused with ('InvalidClientTokenId', 'The security token included in the request is invalid.').
- recreated (same role name) + old session: still refused with that same code/message pair.
- recreated + new session: SendMessage on the role-named queue refused ('AccessDenied', 'User: <new session ARN> is not authorized to perform: sqs:sendmessage on resource: <queue ARN> because no identity-based policy allows the sqs:sendmessage action'); GetQueueAttributes succeeds.
- stored queue-policy Principals read back as '<role-unique-id>:<old session name>' and '<role-unique-id>' (AROA... form), not as the ARNs.

Actual (emulator): after DeleteRole the old credential is never refused, so the bounded wait for InvalidClientTokenId re-probes until the budget is exhausted and the runner kills the check at 60 s; none of the deleted/recreated-phase comparisons or the stored-Principal read-back are reached. Identical symptom and replay key to 20261212T162241Z-iam-a-session-credential-of-a-deleted-role.md, which is marked fixed.

## Steps to Reproduce
1. sqs CreateQueue twice (Qsession and Qrole).
2. iam CreateRole R trusting arn:aws:iam::<account>:root for sts:AssumeRole; PutRolePolicy on R allowing sqs:GetQueueAttributes on Qsession only.
3. sts AssumeRole(R, RoleSessionName="sim2real-behav-old") -> old credentials.
4. sqs SetQueueAttributes(Policy) on Qsession allowing sqs:SendMessage to Principal = the assumed-role session ARN, and on Qrole allowing sqs:SendMessage to Principal = the role ARN. Confirm with the old credentials that GetCallerIdentity, both SendMessages and GetQueueAttributes succeed.
5. iam DeleteRolePolicy then DeleteRole on R; poll GetRole until it answers NoSuchEntity.
6. Re-issue GetQueueAttributes with the OLD credentials.
   Observed: it keeps succeeding indefinitely; the check polls to the runner cap and is killed at 60 s.
   Expected: HTTP 403 InvalidClientTokenId 'The security token included in the request is invalid.', and the same for GetCallerIdentity and both SendMessages.
7. GetQueueAttributes(AttributeNames=["Policy"]) on both queues and inspect Statement[0].Principal.AWS — expected the deleted role's unique id ('AROA...:sim2real-behav-old' and 'AROA...'), not the ARNs.
8. Recreate a role with the SAME name and policy, AssumeRole a new session, and re-probe with the old credential (still InvalidClientTokenId) and the new one (AccessDenied on Qrole, OK on Qsession).
