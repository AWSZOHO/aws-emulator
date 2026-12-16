Issue-Severity: MEDIUM
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.sagemakerjobruntime#AgenticRFTRuntimeService
Issue-Commit: 30650bccb070193c840f1bfb96405a4dfa8a1798

# Sampling answers an unknown JobArn with 400 ValidationException instead of the modelled 404 ResourceNotFoundException

_Filed: 2026-12-13T07:40:58Z_
_Operation: Sample | Class: error-response_

> _Note: this issue was identified against the code base at commit `30650bccb070193c840f1bfb96405a4dfa8a1798`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`Sample` and `SampleWithResponseStream` resolve the `JobArn` against the shared job directory and, when no job was ever minted for it, refuse the call as the operation's `ValidationException` (HTTP 400) with the sentence "Could not find job with jobArn <arn>". Both operations declare `ResourceNotFoundException` (HTTP 404, "The specified resource was not found.") and neither handler ever constructs it — the modelled 404 is unreachable on both — while `ValidationException`, whose model doc is "The request is not valid. Check the request syntax and parameters", is used for a request whose syntax and parameters are entirely valid (the ARN satisfied `@length` 1..256 and the `@pattern` before the handler ran; only the resource it names is absent).

The same crate maps the same class of condition the other way on its two sibling operations: `CompleteRollout` and `UpdateReward` report the resource their request names but the store does not hold (the trajectory) through `RolloutRefusal::not_found` -> each operation's `ResourceNotFoundException` (404). So "the resource this request names does not exist" is answered 404 on two operations of this service and 400 on the other two, with no comment in the crate stating why the sampling pair diverges.

A client branching on `x-amzn-errortype: ResourceNotFoundException` / HTTP 404 to detect a job that was never created (or was torn down) sees a 400 `ValidationException` instead, and the error the model declares for exactly that condition can never be observed.

## Evidence

Model (smithy_query query="operation" operation="Sample"): errors include `{"shape": "ResourceNotFoundException", "errorKind": "client", "httpError": 404}`; its doc, as the handler header itself quotes it, is `services/.../src/ops/sample.rs:69-70`: "//! * `ResourceNotFoundException` (HTTP 404) — The specified resource was not found." and `sample.rs:74-75`: "//! * `ValidationException` (HTTP 400) — The request is not valid. Check the request syntax and parameters". The resource the request names is modelled as `JobArn` — "The job ARN that identifies which model session to route the inference request to." (`sample.rs:52-54`).

Actual code, `services/service-com-amazonaws-sagemakerjobruntime-agenticrftruntimeservice/src/state.rs:1358-1362`:
```rust
    if !job_exists(engine, request.job_arn) {
        return Err(SamplingRefusal::invalid(job_not_found_message(
            request.job_arn,
        )));
    }
```
with `state.rs:916-919`:
```rust
pub fn job_not_found_message(job_arn: &str) -> String {
    format!("Could not find job with jobArn {job_arn}")
}
```
`SamplingRefusalKind::Invalid` is routed to the operation's `invalid` constructor (`state.rs:1290-1294`: `SamplingRefusalKind::Invalid => invalid(self.message),`), and `sample.rs:222-224` passes its `ValidationException` constructor there:
```rust
        .map_err(|refusal| {
            refusal.into_modelled_error(quota_exceeded, validation, internal_service_error)
        })?;
```
`sample.rs:117-120`: `fn validation(message: String) -> SampleError { SampleErrorModeled::ValidationException(ValidationException { message }).into() }`. `sample.rs:96` declares `ResourceNotFoundException(ResourceNotFoundException),` in `SampleErrorModeled` and no function in `sample.rs` or `sample_with_response_stream.rs` ever constructs it.

Both repo sides of the internal inconsistency: `state.rs:1152-1158` (the rollout path)
```rust
        MissingTrajectory::Refuse => {
            let Some(trajectory) = guard.trajectory_mut(job_arn, trajectory_id) else {
                return Err(RolloutRefusal::not_found(trajectory_not_found_message(
                    trajectory_id,
                )));
```
and `complete_rollout.rs:235-238`:
```rust
fn not_found(message: String) -> CompleteRolloutError {
    CompleteRolloutErrorModeled::ResourceNotFoundException(ResourceNotFoundException { message })
        .into()
}
```
(identically `update_reward.rs:161-164`).

Test coverage of the current answer: `tests/all/rollout_operations_resolve_the_job.rs:19-22` — "`Sample` and `SampleWithResponseStream` route a turn to the job's model session, so a `JobArn` the SageMaker control plane never minted is refused `400 ValidationException` naming the ARN" — states the rule but gives no reason for choosing 400 over the 404 the same operations model.

## Steps to Reproduce

1. Mount the service on an engine whose shared `service_common::agentic_rft_jobs::JobDirectory` holds no job (see `tests/all/harness.rs::mounted_service`).
2. POST /sample with headers `X-Amzn-SageMaker-Job-Arn: arn:aws:sagemaker:us-east-1:123456789012:job/rollout/never-created`, `X-Amzn-SageMaker-Trajectory-Id: traj-1`, `content-type: application/json` and a JSON payload body.
3. Observe HTTP 400 with `x-amzn-errortype: ValidationException` and `Message` = "Could not find job with jobArn arn:aws:sagemaker:us-east-1:123456789012:job/rollout/never-created".
4. Expected per the operation's own error set: HTTP 404 `ResourceNotFoundException` ("The specified resource was not found."), the same class `CompleteRollout`/`UpdateReward` use for a resource the request names and the store does not hold.
5. Repeat against POST /sample-with-response-stream for the identical result (both operations share `crate::state::serve_sampling_turn`).
