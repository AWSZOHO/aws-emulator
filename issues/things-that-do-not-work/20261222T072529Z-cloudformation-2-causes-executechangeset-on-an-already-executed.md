Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation.changeset-not-found-and-invalid-status-errors cloudformation.execute-changeset-already-executed-error cloudformation.delete-executed-changeset-error cloudformation.execute-change-set-token-reused-on-another-change-set-rejected
Issue-Shape-Id: com.amazonaws.cloudformation#CloudFormation
Issue-Key: cloudformation.changeset-not-found-and-invalid-status-errors|run#29|AssertionError|assert code == "InvalidChangeSetStatus", code
Issue-Key: cloudformation.execute-changeset-already-executed-error|run#10|AssertionError|assert err["Code"] == "InvalidChangeSetStatus", f"expected InvalidChangeSetStatus, got {err['Code']}"
Issue-Key: cloudformation.delete-executed-changeset-error|run#15|AssertionError|assert executed == expected_exec, (
Issue-Key: cloudformation|ExecuteChangeSet|ChangeSetNotFound
Issue-Finder-Service: com.amazonaws.cloudformation#CloudFormation
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation
Issue-Commit: cced7b0f9e8dd4fd9c40478efb91229198d767df

# cloudformation: 2 causes — ExecuteChangeSet on an already-executed change set answers 404 ChangeSetNotFound instead of 400 InvalidChangeSetStatus, and the idempotent same-token replay of that execute is refused instead of accepted

> _Note: this issue was identified against the code base at commit `cced7b0f9e8dd4fd9c40478efb91229198d767df`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ExecuteChangeSet

## Description
Two net-new root causes in CloudFormation's change-set execution surface. Cause count: 2 — both must be closed before submitting.

Context a fixer needs: the resolved issue 20261125T114946Z-cloudformation-an-executed-change-set-is-still-resolvable.md asked for an executed change set to stop resolving BY NAME on DescribeChangeSet/ListChangeSets while staying resolvable by ARN. That retirement is now applied to the mutation path as well, which AWS does not do: ExecuteChangeSet still resolves the name and refuses it on STATUS. Both causes below are that over-reach. The open issue 20261127T225047Z-cloudformation-2-net-new-causes-a-retried-executechangeset.md recorded Cause 2's check back when the refusal was InvalidChangeSetStatus; the emulator's refusal has since changed code, the replay report marks this check neither OWNED nor ALREADY FILED, and that issue therefore does not cover it — it is named here so the two are fixed consistently.

Cause 1 of 2: ExecuteChangeSet of a change set already in ExecutionStatus EXECUTE_COMPLETE is refused as not-found instead of as a status conflict.
Failing checks: cloudformation.changeset-not-found-and-invalid-status-errors, cloudformation.execute-changeset-already-executed-error, cloudformation.delete-executed-changeset-error.
AWS: Smithy (services/service-com-amazonaws-cloudformation-cloudformation/smithy-model/com-amazonaws-cloudformation-cloudformation.json) — ExecuteChangeSet.ChangeSetName targets ChangeSetNameOrId (@required, @length 1..1600, pattern accepts either a bare name or an arn:…), and the operation models BOTH ChangeSetNotFoundException (httpError 404, awsQueryError code `ChangeSetNotFound`) and InvalidChangeSetStatusException (httpError 400, awsQueryError code `InvalidChangeSetStatus`). Which one applies is recorded behavior: after a change set has been executed and the stack has settled, name-based DescribeChangeSet is retired (404 `ChangeSetNotFound`, message `ChangeSet [<identifier as passed>] does not exist`) while name-based ExecuteChangeSet STILL resolves the underlying record and refuses it for its status — HTTP 400, error code `InvalidChangeSetStatus`, message `ChangeSet [<change-set ARN>] cannot be executed in its current execution status of [EXECUTE_COMPLETE]`. Message rule: the fixed text is `ChangeSet [` … `] cannot be executed in its current execution status of [` … `]`; the variable parts are the change set's ARN as the service minted it (NOT the name the caller passed) and the record's current ExecutionStatus. The same refusal is recorded after a DeleteChangeSet of that executed change set — AWS accepts that delete, DescribeChangeSet by name then answers `ChangeSetNotFound`, and ExecuteChangeSet still answers `InvalidChangeSetStatus` naming the ARN and EXECUTE_COMPLETE, because the executed record (and its status) is still tracked. The rejected re-execute must also be inert: the record stays EXECUTE_COMPLETE and the stack stays in its settled status.
Emulator: every one of those ExecuteChangeSet calls is refused HTTP 404, code `ChangeSetNotFound`, message `ChangeSet [<name>] does not exist` — the name-retirement lookup is applied to the mutation, so the status conflict is never reported and the ARN never appears in the message.
Why: a client cannot distinguish "this plan was already applied" (a safe, expected outcome it may ignore) from "this plan never existed" (a bug in its own bookkeeping). Code written against AWS catches InvalidChangeSetStatusException around a re-execute and proceeds; against the emulator it gets ChangeSetNotFoundException, a different modelled error class with a different HTTP status, and treats a completed deployment as a lost one.
Fix: the identifier-resolution step in ExecuteChangeSet's handler and the change-set records it reads (services/service-com-amazonaws-cloudformation-cloudformation/src/ops/execute_change_set.rs and the change-set store in crate::state) — the mutation must keep resolving an executed change set by (StackName, ChangeSetName) and refuse it with InvalidChangeSetStatus naming its ARN and current ExecutionStatus, while DescribeChangeSet/ListChangeSets keep the name retirement.

Cause 2 of 2: a replayed ExecuteChangeSet carrying the ClientRequestToken that already executed that very change set is refused instead of being accepted as a no-op.
Failing check: cloudformation.execute-change-set-token-reused-on-another-change-set-rejected.
AWS: Smithy ExecuteChangeSet.ClientRequestToken is @length 1..128, pattern ^[a-zA-Z0-9][-a-zA-Z0-9]*$, and TokenAlreadyExistsException (httpError 400, awsQueryError code `TokenAlreadyExistsException`) is modelled. Recorded behavior: re-issuing ExecuteChangeSet for the SAME change set with the SAME token is accepted (HTTP 200, empty body) and leaves the stack and its resource set untouched — that is what makes the value a client request token; only a DIFFERENT change set of that stack presented with an already-used token is refused, with code `TokenAlreadyExistsException` and the message `The client request token <token> has already been used for this stack. Retry the request with a different client request token` (fixed text; the only variable part is the token value from the request).
Emulator: the replay is refused HTTP 404 `ChangeSetNotFound` with `ChangeSet [<name>] does not exist`, so the check aborts there and the TokenAlreadyExistsException refusal (and the assertions that the refused change set stays AVAILABLE and the stack unchanged) is never graded.
Why: every AWS SDK and the CLI retry ExecuteChangeSet with the same client request token after a transport error. Against the emulator that retry turns an applied deployment into a hard 404, and the token-replay guard that protects a second change set from being executed under a spent token is unreachable.
Fix: the same handler — evaluate the client-request-token replay lookup before the record lookup/status guard, and return success for a replay of the token that executed this change set.

Traces: the four behavioral checks named above (three for Cause 1, one for Cause 2).

## Evidence
Cause 1, check cloudformation.changeset-not-found-and-invalid-status-errors [mismatch] — after CreateChangeSet(ChangeSetType=UPDATE) → ExecuteChangeSet → stack UPDATE_COMPLETE, and with DescribeChangeSet(ChangeSetName=<arn>) correctly reporting ExecutionStatus EXECUTE_COMPLETE:
  call: ExecuteChangeSet(StackName=<stack>, ChangeSetName=<name>)
  expected: code `InvalidChangeSetStatus`, message `ChangeSet [<change-set ARN>] cannot be executed in its current execution status of [EXECUTE_COMPLETE]`
  actual:   `AssertionError: ChangeSetNotFound` at `assert code == "InvalidChangeSetStatus", code` (check line 148)

Cause 1, check cloudformation.execute-changeset-already-executed-error [mismatch]:
  `AssertionError: expected InvalidChangeSetStatus, got ChangeSetNotFound` at `assert err["Code"] == "InvalidChangeSetStatus"` (check line 52), on the second ExecuteChangeSet of a CREATE change set whose stack already reached CREATE_COMPLETE.

Cause 1, check cloudformation.delete-executed-changeset-error [mismatch] — DeleteChangeSet of the executed change set succeeds and DescribeChangeSet by name then correctly answers ChangeSetNotFound; the next step diverges:
  `AssertionError: ExecuteChangeSet on the deleted change set: expected ('InvalidChangeSetStatus', 'ChangeSet [arn:aws:cloudformation:<region>:<account>:changeSet/<name>/<uuid>] cannot be executed in its current execution status of [EXECUTE_COMPLETE]'), got ('ChangeSetNotFound', 'ChangeSet [<name>] does not exist')`

Cause 2, check cloudformation.execute-change-set-token-reused-on-another-change-set-rejected [error] — the first ExecuteChangeSet(ChangeSetName='initial', ClientRequestToken=T) drives the stack to CREATE_COMPLETE, then the identical retry:
  expected: HTTP 200, no-op, ListStackResources unchanged ([Marker0])
  actual:   `botocore.errorfactory.ChangeSetNotFoundException: An error occurred (ChangeSetNotFound) when calling the ExecuteChangeSet operation: ChangeSet [initial] does not exist`

Stack names, change-set names/ARNs, request tokens and uuids in these runs are per-run generated values filling the message templates; the requirements are the HTTP status (400, not 404), the awsQuery code `InvalidChangeSetStatus`, the message template quoted above with the ARN and the ExecutionStatus substituted, and the 200 no-op for a same-token replay.

## Steps to Reproduce
Cause 1:
1. CreateStack (or CreateChangeSet(ChangeSetType=CREATE) + ExecuteChangeSet) so a stack is settled, then CreateChangeSet(StackName=<stack>, ChangeSetName=<name>, ChangeSetType=UPDATE, TemplateBody=<a differing template>) and wait for Status CREATE_COMPLETE.
2. ExecuteChangeSet(StackName=<stack>, ChangeSetName=<name>); wait for the stack to settle (UPDATE_COMPLETE / CREATE_COMPLETE).
3. DescribeChangeSet(ChangeSetName=<the change set's ARN>) — ExecutionStatus is EXECUTE_COMPLETE (the emulator already matches).
4. ExecuteChangeSet(StackName=<stack>, ChangeSetName=<name>) again — AWS refuses HTTP 400 `InvalidChangeSetStatus` with `ChangeSet [<ARN>] cannot be executed in its current execution status of [EXECUTE_COMPLETE]`; the emulator refuses HTTP 404 `ChangeSetNotFound` with `ChangeSet [<name>] does not exist`. This is the divergence.
5. Repeat step 4 after DeleteChangeSet(StackName=<stack>, ChangeSetName=<name>) — the refusal must still be `InvalidChangeSetStatus` naming the ARN, and DescribeChangeSet by name must still answer `ChangeSetNotFound`.
6. Confirm the rejected re-execute is inert: DescribeChangeSet by ARN still reports EXECUTE_COMPLETE and DescribeStacks still reports the settled status.

Cause 2:
1. CreateChangeSet(StackName=<stack>, ChangeSetName='initial', ChangeSetType=CREATE, TemplateBody=<one WaitConditionHandle>); wait for CREATE_COMPLETE.
2. ExecuteChangeSet(StackName=<stack>, ChangeSetName='initial', ClientRequestToken=T); wait for CREATE_COMPLETE.
3. ExecuteChangeSet(StackName=<stack>, ChangeSetName='initial', ClientRequestToken=T) again — expect HTTP 200 and an unchanged stack; the emulator raises ChangeSetNotFound.
4. CreateChangeSet(ChangeSetName='second', ChangeSetType=UPDATE) and ExecuteChangeSet(ChangeSetName='second', ClientRequestToken=T) — expect `TokenAlreadyExistsException` with `The client request token <T> has already been used for this stack. Retry the request with a different client request token`, the change set left ExecutionStatus AVAILABLE and the stack unchanged; then execute it with a fresh token and expect UPDATE_COMPLETE.

Replay: the four behavioral checks in trace_ids.
