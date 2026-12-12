Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: iam.session-of-a-deleted-role-against-resource-policies
Issue-Shape-Id: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Key: iam.session-of-a-deleted-role-against-resource-policies|_send#37|Timeout|return client.send_message(QueueUrl=url, MessageBody="probe")
Issue-Finder-Service: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Trace-Services: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: 40e26d195716d73fcf0334a0692b66bbe429b1bc

# iam: a session credential of a deleted role is still honoured, so the deleted-role resource-policy check hangs to the 60 s cap (1 cause)

> _Note: this issue was identified against the code base at commit `40e26d195716d73fcf0334a0692b66bbe429b1bc`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteRole

## Description
One root cause. Cause count: 1.

=== Cause 1 of 1: deleting a role does not invalidate the temporary credentials of its existing sessions, so the bounded wait for the credential to be refused never converges ===
AWS: once DeleteRole succeeds for a role, every still-unexpired session credential minted from that role (sts AssumeRole) stops working: STS and the data-plane services alike refuse it with HTTP 403, error code 'InvalidClientTokenId' and message 'The security token included in the request is invalid.' — fixed text with no variable parts. This holds for GetCallerIdentity, for sqs SendMessage to a queue whose resource policy names the session ARN or the role ARN, and for sqs GetQueueAttributes, and it keeps holding after a role of the SAME NAME is recreated (the recreated role is a different principal with a new unique id, so the old session is not resurrected). A new session of the recreated role is then authorized only by its own grants: SendMessage to the queue whose policy names the OLD role ARN is refused with code 'AccessDenied' and message 'User: <caller session ARN> is not authorized to perform: sqs:<action> on resource: <queue ARN> because no identity-based policy allows the sqs:<action> action' — fixed text with the caller ARN, the lowercase action name and the queue ARN taken from the request and state — while GetQueueAttributes on the queue its inline grant names succeeds. Smithy (iam DeleteRole): input RoleName (required, 1-64, ^[\w+=,.@-]+$); modeled errors ConcurrentModificationException/DeleteConflictException/LimitExceededException (409), NoSuchEntityException (404), UnmodifiableEntityException (400), ServiceFailureException (500) — the model says nothing about credential invalidation, so that part is recorded behavior only, documented at https://docs.aws.amazon.com/IAM/latest/UserGuide/reference_policies_elements_principal.html. The same reference also fixes the companion effect: a resource policy whose Principal named a now-deleted role reads back REWRITTEN to the role's unique id, i.e. 'AROA...' for the role grant and 'AROA...:<session name>' for the session grant, never the ARN.
Emulator: the check is terminated with 'Error: Check timed out after 60.0s'. After DeleteRole (and after GetRole answers NoSuchEntity for three consecutive polls), the old session's credential keeps being accepted, so the bounded poll that waits for the first 'InvalidClientTokenId' from GetQueueAttributes keeps backing off and re-probing until it has consumed the runner budget, and the check is killed before it can compare the deleted/recreated-phase outcomes or read the stored Principal back.
Why: a client that revokes access by deleting a role believes the revocation is effective the moment DeleteRole returns. Here the deleted role's outstanding session keeps calling data-plane APIs and keeps being authorized by resource policies that name it, so a privilege revocation silently does not revoke — the worst possible direction for an authorization divergence. A caller also cannot tell a live session from a dead one, because the refusal code and message that mark the boundary never appear.
Fix: the credential/session state shared by the IAM control plane and the STS session validator — DeleteRole must invalidate the sessions derived from that role so that signature/token validation on every service answers InvalidClientTokenId, and the recreated same-name role must get a fresh unique id rather than adopting the old sessions; and the resource-policy store must rewrite a Principal naming a deleted role to its unique id.
Traces: iam.session-of-a-deleted-role-against-resource-policies.

## Evidence
Failing check iam.session-of-a-deleted-role-against-resource-policies (verdict: mismatch). Replay detail: 'Error: Check timed out after 60.0s'.
Expected (AWS), per phase/caller/probe: live + old session -> every probe OK (GetCallerIdentity, SendMessage on the session-named queue, SendMessage on the role-named queue, GetQueueAttributes); deleted + old session -> all four refused with ('InvalidClientTokenId', 'The security token included in the request is invalid.'); recreated (same role name) + old session -> still all refused with that same pair; recreated + new session -> SendMessage on the role-named queue refused with ('AccessDenied', 'User: <new session ARN> is not authorized to perform: sqs:sendmessage on resource: <queue ARN> because no identity-based policy allows the sqs:sendmessage action'), GetQueueAttributes OK. Stored Principals read back as '<role-id>:<old session name>' and '<role-id>' (an AROA... unique id), not the ARNs.
Actual: the old session's credential is never refused after DeleteRole, so the bounded wait for InvalidClientTokenId re-probes until the budget is gone and the runner kills the check at the 60 s cap; none of the deleted/recreated-phase comparisons or the stored-Principal read-back are reached.

## Steps to Reproduce
1. sqs CreateQueue twice (call them Qsession and Qrole).
2. iam CreateRole R trusting arn:aws:iam::<account>:root for sts:AssumeRole; PutRolePolicy on R allowing sqs:GetQueueAttributes on Qsession only.
3. sts AssumeRole(R, RoleSessionName="sim2real-behav-old") -> old credentials.
4. sqs SetQueueAttributes(Policy) on Qsession allowing sqs:SendMessage to Principal = the assumed-role session ARN, and on Qrole allowing sqs:SendMessage to Principal = the role ARN. Confirm with the old credentials that GetCallerIdentity, both SendMessages and GetQueueAttributes all succeed.
5. iam DeleteRolePolicy then DeleteRole on R; poll GetRole until it answers NoSuchEntity.
6. Re-issue GetQueueAttributes with the OLD credentials.
   Observed: it keeps succeeding indefinitely; the check polls to the runner cap and is killed at 60 s.
   Expected: HTTP 403 InvalidClientTokenId 'The security token included in the request is invalid.', and the same for GetCallerIdentity and both SendMessages.
7. GetQueueAttributes(AttributeNames=["Policy"]) on both queues and inspect Statement[0].Principal.AWS.
   Expected: 'AROA...:sim2real-behav-old' and 'AROA...' (the deleted role's unique id), not the ARNs.
8. Recreate a role with the SAME name and policy, AssumeRole a new session, and re-probe with the old credentials (still InvalidClientTokenId) and the new one (AccessDenied on Qrole, OK on Qsession).
