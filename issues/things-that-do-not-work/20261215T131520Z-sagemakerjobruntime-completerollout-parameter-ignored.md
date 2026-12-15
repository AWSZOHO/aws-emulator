Issue-Severity: MEDIUM
Issue-Gap-Class: parameter-ignored
Issue-Finder-Service: com.amazonaws.sagemakerjobruntime#AgenticRFTRuntimeService
Issue-Commit: d7c3b904e1cf7bba5f29feba7e4418b70f88625c

# CompleteRollout stores ClientToken but never reads it, so an identical retry is refused 400 instead of being idempotent

_Filed: 2026-12-15T13:15:20Z_
_Operation: CompleteRollout | Class: parameter-ignored_

> _Note: this issue was identified against the code base at commit `d7c3b904e1cf7bba5f29feba7e4418b70f88625c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`CompleteRollout` is `@idempotent` and binds a `@idempotencyToken` member `ClientToken` whose model documentation says it is provided "to ensure the idempotency of the request". The handler assigns the submitted token onto the stored trajectory and nothing in the crate ever reads it back: `grep -n 'complete_rollout_token' src/` finds exactly one writer (the handler) and one declaration (the state field), no reader. As a consequence the token has no effect at all — a RETRY of the very same request, carrying the very same `ClientToken` and the very same `Status`, is treated as a second lifecycle transition and refused `400 ValidationException` ("Cannot transition trajectory <id> to ready from current status: ready") instead of answering the original 200. A client (or an SDK retrying after a timeout or a 5xx) that does exactly what the member is documented for therefore gets a client error for a call that already succeeded, and the stored token field is dead state.

Note for the reviewer: the handler's own module doc asserts the opposite behaviour is what AWS does ("which `@idempotent` does NOT make succeed: the recorded service answers that repeat with the 400 `ValidationException` transition sentence"), but that claim is about a repeat of the TRANSITION; it is not reconcilable with the member doc quoted below, and under it the `ClientToken` member — and the `complete_rollout_token` field the state model keeps for it — can never influence any answer.

## Evidence

Model (smithy_query query="doc" shape="CompleteRolloutRequest" member="ClientToken"): "A unique, case-sensitive identifier that you provide to ensure the\nidempotency of the request." — and smithy_query query="operation" operation="CompleteRollout" reports `"idempotent": true`.

Handler writes it and nothing reads it: `services/service-com-amazonaws-sagemakerjobruntime-agenticrftruntimeservice/src/ops/complete_rollout.rs:334`: `trajectory.complete_rollout_token = input.client_token.clone();`; the only other mentions in `src/` are the declaration `services/.../src/state.rs:315`: `pub complete_rollout_token: Option<String>,` (doc: "The `ClientToken` of the `CompleteRollout` call that sealed it.") and its initialiser `state.rs:336`. No read site exists.

The refusal that a retry hits, which never consults the token: `src/ops/complete_rollout.rs:325-331`: `if !trajectory.status.admits(target) { return Err(validation(crate::state::seal_refusal_message(...))); }` over `TrajectoryStatus::admits` (`src/state.rs:163-168`), which admits nothing out of a terminal status.

Pinned by test: `tests/all/trajectory_lifecycle.rs:754-756`: `for (replay_case, token, target) in [ ("same token, same status", "tok-1", expected.as_str()), ...` asserting `(replay.status, replay.error_code().as_str()) == (400, "ValidationException")` (lines 761-769).

## Steps to Reproduce

1. Register a job in the shared directory as the SageMaker control plane's CreateJob does (e.g. `arn:aws:sagemaker:us-east-1:000000000000:job/AgentRFT/run-1`).
2. POST /sample with `X-Amzn-SageMaker-Job-Arn: <that arn>`, `X-Amzn-SageMaker-Trajectory-Id: traj-1` and a JSON payload — 200, one turn captured.
3. POST /complete-rollout with that job ARN header and body `{"TrajectoryId":"traj-1","Status":"ready","ClientToken":"tok-1"}` — 200, trajectory sealed and `complete_rollout_token = "tok-1"`.
4. Retry the byte-identical request (same `ClientToken: tok-1`, same `Status: ready`), as an SDK retry would.
5. Expected per the member doc ("provide to ensure the idempotency of the request"): the same 200 the first call got. Actual: 400 ValidationException "Cannot transition trajectory traj-1 to ready from current status: ready" — the stored `ClientToken` is never compared with the one submitted.
