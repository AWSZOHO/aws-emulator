Issue-Severity: MEDIUM
Issue-Gap-Class: parameter-ignored
Issue-Finder-Service: com.amazonaws.sagemakerjobruntime#AgenticRFTRuntimeService
Issue-Commit: d7c3b904e1cf7bba5f29feba7e4418b70f88625c

# UpdateReward stores ClientToken but never reads it, so a retry of the identical reward submission is refused 400

_Filed: 2026-12-15T13:15:20Z_
_Operation: UpdateReward | Class: parameter-ignored_

> _Note: this issue was identified against the code base at commit `d7c3b904e1cf7bba5f29feba7e4418b70f88625c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`UpdateReward` is `@idempotent` and binds a `@idempotencyToken` member `ClientToken` documented as provided "to ensure the idempotency of the request". The handler assigns it onto the stored trajectory (`update_reward_token`) and no code in the crate ever reads that field: `grep -n 'update_reward_token' src/` returns one writer (the handler) plus the declaration and initialiser in `state.rs`, and nothing else. The token therefore changes no answer: replaying the identical submission — same `ClientToken`, same `Rewards` — is treated as a second `reward_received` transition and refused `400 ValidationException` ("Cannot transition trajectory <id> to reward_received from current status: reward_received") rather than answering the 200 the first call answered. A retry after a timeout or a retried 500 thus surfaces a client error for a submission that already landed, and the token field the state model keeps is dead state.

Note for the reviewer: the handler's module doc claims this is the recorded behaviour ("That holds for a REPLAY of the scores already recorded too, which `@idempotent` does not make succeed ... the `ClientToken` of the call that took it is recorded instead"), but under it the modelled `ClientToken` member can never influence any answer, which the quoted member documentation contradicts.

## Evidence

Model (smithy_query query="doc" shape="UpdateRewardRequest" member="ClientToken"): "A unique, case-sensitive identifier that you provide to ensure the\nidempotency of the request." — and smithy_query query="operation" operation="UpdateReward" reports `"idempotent": true`.

Write-only field: `services/service-com-amazonaws-sagemakerjobruntime-agenticrftruntimeservice/src/ops/update_reward.rs:295`: `trajectory.update_reward_token = input.client_token.clone();`; declaration `src/state.rs:317`: `pub update_reward_token: Option<String>,` ("The `ClientToken` of the `UpdateReward` call that rewarded it."), initialiser `state.rs:337`. No reader anywhere in `src/`.

The refusal a retry hits, taken without consulting the token: `src/ops/update_reward.rs:272-279`: `let target = crate::state::TrajectoryStatus::RewardReceived; if !trajectory.status.admits(target) { return Err(validation(crate::state::transition_message(...))); }` over `admits` (`src/state.rs:163-168`).

Pinned by test: `tests/all/reward_resolution_precedes_its_own_checks.rs:286-306` — row "a replay of the scores already recorded" seeds with `prior_rewards: Some(vec![0.1, -0.2, 7.5])` and probes with the identical `rewards: vec![0.1, -0.2, 7.5]`, both calls carrying `REWARD_TOKEN` (`const REWARD_TOKEN: &str = "tok-reward";`, line 52), expecting `Expect::refused(400, "ValidationException", transition_sentence(...))`.

## Steps to Reproduce

1. Register a job in the shared directory and POST /sample once for `traj-1` under it — 200, one turn captured.
2. POST /complete-rollout with `{"TrajectoryId":"traj-1","Status":"ready","ClientToken":"tok-1"}` — 200, trajectory sealed ready.
3. POST /update-reward with `{"TrajectoryId":"traj-1","Rewards":[0.5],"ClientToken":"tok-2"}` — 200, rewards recorded and `update_reward_token = "tok-2"`.
4. Retry the byte-identical request (same `ClientToken: tok-2`, same `Rewards: [0.5]`).
5. Expected per the member doc: the same 200 (the retry is the case the identifier exists for). Actual: 400 ValidationException "Cannot transition trajectory traj-1 to reward_received from current status: reward_received" — the recorded token is never compared with the submitted one.
