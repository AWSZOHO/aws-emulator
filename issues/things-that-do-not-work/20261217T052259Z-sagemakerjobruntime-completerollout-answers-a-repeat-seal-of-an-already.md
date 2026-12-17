Issue-Source: trace-sweep-divergence
Issue-Trace: sagemakerjobruntime-failed-rollout-seals-trajectory
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: sagemakerjobruntime-failed-rollout-seals-trajectory
Issue-Shape-Id: com.amazonaws.sagemakerjobruntime#AgenticRFTRuntimeService
Issue-Key: sagemakerjobruntime|CompleteRollout|4xx->2xx|$
Issue-Key: sagemakerjobruntime|CompleteRollout|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: sagemakerjobruntime|CompleteRollout|4xx->2xx|status
Issue-Finder-Service: com.amazonaws.sagemakerjobruntime#AgenticRFTRuntimeService
Issue-Trace-Services: com.amazonaws.sagemakerjobruntime#AgenticRFTRuntimeService
Issue-Commit: de63f59eb2c18d6c4a223a9b157e610593921705

# CompleteRollout answers a repeat seal of an already-sealed trajectory 200 instead of the 400 transition refusal

> _Note: this issue was identified against the code base at commit `de63f59eb2c18d6c4a223a9b157e610593921705`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CompleteRollout

## Description
Cause 1 of 1 (fixture sagemakerjobruntime-failed-rollout-seals-trajectory, step task#2): a second CompleteRollout against a trajectory that is already sealed is answered as a successful no-op instead of being refused as an inadmissible lifecycle transition.

AWS: CompleteRollout 'marks a rollout as complete, indicating that no further turns will be appended to the trajectory. After calling this operation, the trajectory is sealed' (Smithy: CompleteRollout doc), and the CompletionStatus value `failed` is documented as 'Trajectory failed; terminal state, no further processing' (Smithy: CompletionStatus.FAILED). The recorded service treats a repeat seal of a trajectory already in a terminal status as a transition the lifecycle does not admit and refuses it with HTTP 400 and the modelled ValidationException (Smithy: CompleteRollout errors include ValidationException, errorKind client, httpError 400; restJson1, so the refusal also carries the `x-amzn-errortype` header naming the error shape), whose required `Message` member (target FailureReason) reads "Cannot transition trajectory <TrajectoryId> to <target status> from current status: <current status>". In that sentence the fixed text is "Cannot transition trajectory ", " to " and " from current status: "; the variable parts are the request's own TrajectoryId, the status the call asks for (the wire value of the requested CompletionStatus, here `failed`) and the status the stored trajectory currently holds (here `failed`) — in the recorded step those values make the message "Cannot transition trajectory sim2real-probe-sjr-tr-62b08c35 to failed from current status: failed". The recording shows this refusal is NOT suppressed by the request repeating the same `ClientToken`: the recorded repeat is refused, so the idempotency token does not convert a second seal into a replay of the first answer. (Status, error class and message text: recorded response plus the model; the id in the message is a per-run value, not part of the requirement.)

Emulator: the replayed step returns HTTP 200 with an EMPTY JSON body ({}), no `Message`, and no `x-amzn-errortype` header at all — i.e. a CompleteRolloutResponse success. Replay detail: "status: expected 400, got 200 / $: empty_body (expected {'Message': 'Cannot transition trajectory sim2real-probe-sjr-tr-62b08c35 to failed from current status: failed'}, got {}) / $headers.x-amzn-errortype: missing". The cause is the seal-retry short circuit taken BEFORE the lifecycle predicate: services/service-com-amazonaws-sagemakerjobruntime-agenticrftruntimeservice/src/ops/complete_rollout.rs:339-341 returns `Ok(CompleteRolloutOutput {})` when `Trajectory::is_seal_retry(requested, client_token)` holds (src/state.rs:374-378 — same terminal status, same recorded completion status, same ClientToken via `is_retry_of`, src/state.rs:248-250), so the `TrajectoryStatus::admits` refusal at complete_rollout.rs:343-349 is never reached for a repeat carrying the recorded token.

Why: a client that re-sends CompleteRollout for a rollout that is already terminal is told the call succeeded. It cannot distinguish 'I just sealed this rollout' from 'this rollout was already sealed and my request changed nothing', so a caller that sequences work off that 200 (appending further turns, or re-driving a rollout the platform already failed) proceeds on a state the real service refuses, and the ValidationException/`Message` branch that real clients key error handling and retry classification off is never exercised.

Fix: the CompleteRollout handler's lifecycle gate — services/service-com-amazonaws-sagemakerjobruntime-agenticrftruntimeservice/src/ops/complete_rollout.rs (the `is_seal_retry` short circuit must not pre-empt the `admits` refusal) and the supporting predicate in src/state.rs (`Trajectory::is_seal_retry`). Note: the open issue 20261215T131520Z-sagemakerjobruntime-completerollout-parameter-ignored argues the OPPOSITE behaviour (that a same-token retry should answer 200) and does not carry this fixture's replay key; the recorded corpus shows the service refuses the repeat, so the two must be reconciled in favour of the recording.

Traces: sagemakerjobruntime-failed-rollout-seals-trajectory#task#2.

## Evidence
Fixture sagemakerjobruntime-failed-rollout-seals-trajectory, step task#2, operation CompleteRollout (POST /complete-rollout), verdict mismatch.

Expected (recorded AWS): HTTP 400; body {"Message": "Cannot transition trajectory sim2real-probe-sjr-tr-62b08c35 to failed from current status: failed"}; header x-amzn-errortype present naming the modelled error shape (ValidationException, httpError 400 per Smithy).

Actual (emulator): HTTP 200; body {} (empty CompleteRolloutResponse); header x-amzn-errortype absent (None).

Replay detail verbatim: "status: expected 400, got 200\n$: empty_body (expected {'Message': 'Cannot transition trajectory sim2real-probe-sjr-tr-62b08c35 to failed from current status: failed'}, got {})\n$headers.x-amzn-errortype: missing (expected '<shaped-not-asserted>', got None)".

Code: src/ops/complete_rollout.rs:339-341 (`if trajectory.is_seal_retry(requested, input.client_token.as_deref()) { return Ok(CompleteRolloutOutput {}); }`) returns success before the refusal at complete_rollout.rs:343-349 (`if !trajectory.status.admits(target) { return Err(validation(crate::state::seal_refusal_message(...))) }`); `TrajectoryStatus::admits` (src/state.rs:170-175) admits nothing out of a terminal status, and `seal_refusal_message` (src/state.rs:222-232) words the non-ready case with `transition_message` (src/state.rs:184-194), which already produces exactly the recorded sentence.

Model citations: smithy_query query="operation" operation="CompleteRollout" — errors include ValidationException (client, httpError 400); input members JobArn (header X-Amzn-SageMaker-Job-Arn, required), TrajectoryId (required), Status (CompletionStatus enum), ClientToken (@idempotencyToken); protocol restJson1. smithy_query query="shape" shape="ValidationException" — required Message, target FailureReason (length 0..1024). smithy_query query="shape" shape="CompletionStatus" — values ready|failed, FAILED doc 'Trajectory failed; terminal state, no further processing'.

## Steps to Reproduce
1. Boot the emulator from this checkout and register the job the fixture uses in the shared SageMaker job directory.
2. POST /complete-rollout with header X-Amzn-SageMaker-Job-Arn: <job arn> and body {"TrajectoryId":"<id>","Status":"failed","ClientToken":"<tok>"} — 200, the trajectory is sealed in the terminal `failed` status (this is step task#1 of the fixture, which passes).
3. POST /complete-rollout again with the byte-identical request (same TrajectoryId, Status=failed, same ClientToken) — the fixture's step task#2.
4. Expected (recorded): HTTP 400 with x-amzn-errortype naming ValidationException and body {"Message":"Cannot transition trajectory <TrajectoryId> to failed from current status: failed"}.
5. Actual: HTTP 200 with an empty body {} and no x-amzn-errortype header.
6. Re-replay with replay_wire_corpus(): fixture sagemakerjobruntime-failed-rollout-seals-trajectory, step task#2 must pass.
