Issue-Severity: MEDIUM
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.sagemakerjobruntime#AgenticRFTRuntimeService
Issue-Commit: 13c2401b214af345850673f5aff6c95fe05295cb

# UpdateReward answers its own unmodelled empty-Rewards refusal ahead of the JobArn scope refusal, breaking the crate's pinned ordering rule

_Filed: 2026-12-16T19:13:48Z_
_Operation: UpdateReward | Class: error-response_

> _Note: this issue was identified against the code base at commit `13c2401b214af345850673f5aff6c95fe05295cb`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`UpdateReward`'s handler refuses an empty `Rewards` list — a check this crate's own documentation states is NOT a modelled constraint — BEFORE it enters the shared rollout resolution that applies the `JobArn` scope rules (partition, Region, job category). Every other operation of this service answers the scope sentence for a request that is inside every modelled constraint, and the crate states that ordering as a rule and pins it with a test.

The crate's rule is that a request breaking what the MODEL requires of its own values is answered about those values ahead of the scope decision, and conversely that "a request inside every modelled constraint owes no refusal about its own values, so the scope of the `JobArn` it carries IS the answer — on every operation". An empty `Rewards` list breaks nothing the model requires (the handler's own doc says so), so by that rule a call carrying `Rewards: []` together with an out-of-scope `JobArn` should be answered the scope sentence. It is answered "Rewards list cannot be empty" instead, so a caller that addressed the wrong Region (or an unserved partition, or a job category no job is created under) is told about its reward list rather than about the ARN it addressed — the one thing the scope rules exist to tell it, and the one thing the other three operations do tell it for the same ARN.

The existing test only misses this because the row it drives for `/update-reward` sends a non-empty list (`"Rewards": [1.0]`), so the empty-list combination is never exercised against an out-of-scope ARN.

The two checks differ only in sentence (both are 400 `ValidationException`), so the defect is which refusal is answered, not the status.

## Evidence

The unmodelled check, placed ahead of the shared resolution — `services/service-com-amazonaws-sagemakerjobruntime-agenticrftruntimeservice/src/ops/update_reward.rs:244-249`:
```rust
        // Request validation comes before the trajectory is looked up, so a call that
        // carries no reward at all is refused as invalid whether or not the trajectory
        // it names exists.
        if input.rewards.is_empty() {
            return Err(validation(EMPTY_REWARDS_MESSAGE.to_string()));
        }
```
That the check is NOT a modelled requirement, stated by the handler itself — `update_reward.rs:168-170`:
> "`Rewards` is `@required` targeting `DoubleList`, which declares no `@length` minimum, so an empty list satisfies every modelled constraint and reaches the handler; the service refuses it anyway"

The scope refusal it pre-empts, which the shared resolution applies as its very first act — `src/state.rs:1157-1159`:
```rust
    if let Some(message) = unservable_job_arn_message(job_arn, region) {
        return Err(RolloutRefusal::invalid(message));
    }
```
reached only AFTER the empty-rewards return, because `serve_rollout_trajectory` is called at `update_reward.rs:259`.

The rule the crate states and the code breaks — `src/service/refusal_order.rs:5-9`:
> "RULE: a request that breaks what the MODEL requires of its own values is refused about those values — one `400 ValidationException` stating a clause per broken constraint — before the service decides whether the resource the request ADDRESSES is one this endpoint answers for"

and its control, `src/service/refusal_order.rs:397-399`:
> "RULE (the control): a request inside every modelled constraint owes no refusal about its own values, so the scope of the `JobArn` it carries IS the answer — on every operation, and with the sentence that names the fact about the ARN."

The handler's own module doc makes the same claim for this operation — `update_reward.rs:97-100`:
> "How the call ADDRESSES the job is settled before any of that, by the one reading of an input ARN this data plane performs ... an ARN addressed to another Region, or naming a job category no job is created under, is refused 400 `ValidationException`."

Why no test catches it: the `/update-reward` row of that very suite sends a non-empty list — `src/service/refusal_order.rs:302-307`:
```rust
        "/update-reward" => {
            let body = json!({
                "TrajectoryId": trajectory_id,
                "Rewards": [1.0],
```
and the empty-list row of `tests/all/reward_resolution_precedes_its_own_checks.rs:416-435` uses an in-scope ARN (`job_arn("aws", "us-east-1", ACCOUNT, ROLLOUT_CATEGORY, "scoreless-run")`), so the two conditions never meet.

## Steps to Reproduce

1. Mount the service on a shared engine the way `tests/all/harness.rs::mounted_service` does, and register a job so no refusal can be the unresolved-job one.
2. POST /update-reward with header `X-Amzn-SageMaker-Job-Arn: arn:aws:sagemaker:us-west-2:000000000000:job/AgentRFT/run-2` (a Region other than the `us-east-1` the call is served in; the value satisfies `JobArn`'s `@length` 1..256 and its `@pattern`, so it reaches the handler) and body `{"TrajectoryId":"traj-1","Rewards":[],"ClientToken":"tok-reward"}`.
3. Observe 400 `ValidationException` with `Message` = "Rewards list cannot be empty".
4. Repeat the identical request with `"Rewards":[1.0]` and observe 400 `ValidationException` with `Message` = "Input arn arn:aws:sagemaker:us-west-2:000000000000:job/AgentRFT/run-2 does not match the current region us-east-1" — the scope sentence `src/service/refusal_order.rs:400-423` pins for every operation on an in-constraint request.
5. Repeat step 2 against /complete-rollout, /sample and /sample-with-response-stream with request bodies inside every modelled constraint: all three answer the scope sentence, so only `UpdateReward` answers its own unmodelled check first.
