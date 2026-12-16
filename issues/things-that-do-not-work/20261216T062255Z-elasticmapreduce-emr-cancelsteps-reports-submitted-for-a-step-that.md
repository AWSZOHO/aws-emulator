Issue-Source: trace-sweep-divergence
Issue-Trace: cancel-pending-step-behind-running-step
Issue-Step: task#23
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cancel-pending-step-behind-running-step
Issue-Shape-Id: com.amazonaws.emr#ElasticMapReduce
Issue-Key: elasticmapreduce|CancelSteps|2xx->2xx|$.CancelStepsInfoList[*].Reason
Issue-Key: elasticmapreduce|CancelSteps|2xx->2xx|$.CancelStepsInfoList[*].Status
Issue-Finder-Service: com.amazonaws.emr#ElasticMapReduce
Issue-Trace-Services: com.amazonaws.emr#ElasticMapReduce
Issue-Commit: 9119791245076c1fff22c6719f34e0115e893127

# EMR CancelSteps reports SUBMITTED for a step that is no longer cancellable

> _Note: this issue was identified against the code base at commit `9119791245076c1fff22c6719f34e0115e893127`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CancelSteps

## Description
Cause 1 of 1: EMR CancelSteps always reports a per-step outcome of SUBMITTED and never fills in Reason, even when the named step has already reached a terminal state and therefore cannot be cancelled. Fixture cancel-pending-step-behind-running-step, step task#23.

AWS: CancelSteps is a best-effort request whose per-step outcome is reported inside the 200 response, not as an error. Smithy (com.amazonaws.emr): CancelSteps -> CancelStepsOutput.CancelStepsInfoList : list<CancelStepsInfo>; CancelStepsInfo = { StepId, Status: CancelStepsRequestStatus, Reason: String }. CancelStepsRequestStatus is an enum whose values are exactly [SUBMITTED, FAILED], documented as "The status of a CancelSteps Request. The value may be SUBMITTED or FAILED.", and Reason is documented as "The reason for the failure if the CancelSteps request fails." So AWS decides per step: a step that is still cancellable (PENDING, or RUNNING with the appropriate cancellation option) gets Status=SUBMITTED and no Reason; a step that has already reached a terminal state gets Status=FAILED together with a Reason explaining why. The recording shows the terminal-state refusal wording for this class: fixed text "Cannot cancel the step. It is already " followed by the step's current state, then "." — in this recording the state is COMPLETED, giving "Cannot cancel the step. It is already COMPLETED.". The state name is the variable part, taken from the emulator's own step state (COMPLETED / FAILED / CANCELLED / INTERRUPTED); the rest of the sentence is fixed text. The enclosing HTTP status stays 200 and no error code is emitted — the outcome is carried entirely in CancelStepsInfoList.

Emulator: the operation answers 200 but returns $.CancelStepsInfoList[0].Status = 'SUBMITTED' where AWS returns 'FAILED', and omits $.CancelStepsInfoList[0].Reason entirely (null) where AWS returns the sentence above. The step in question had already completed earlier in the same fixture, so the emulator is accepting a cancellation of an uncancellable step and reporting success for it.

Why: a client that submits CancelSteps and inspects CancelStepsInfoList — the only place AWS reports this outcome, since the call itself still succeeds — sees SUBMITTED and concludes the cancellation was accepted. It will then wait for the step to move to CANCELLED, or report to its user that the step was cancelled, when in fact nothing was cancelled and the step's recorded terminal state is unchanged. Because Reason is also absent, the client has no way to discover that the request was refused or why. Retry/alerting logic keyed on Status=='FAILED' never fires.

Fix: the CancelSteps handler in the elasticmapreduce service crate. It must look each requested StepId up in step state and branch on the step's current state instead of unconditionally emitting SUBMITTED: cancellable states yield Status=SUBMITTED with no Reason, terminal states yield Status=FAILED with Reason set to the fixed sentence above interpolating that step's state. The Reason member also needs to be populated by the response serializer rather than always serialized as absent.

Traces: cancel-pending-step-behind-running-step#task#23 (CancelSteps, expected $.CancelStepsInfoList[0].Status 'FAILED' / Reason "Cannot cancel the step. It is already COMPLETED.", got 'SUBMITTED' / absent). No open issue covers this: the eight open elasticmapreduce issues cover DescribeCluster field fidelity, identifier-refusal error shape, 400-refusal message wording, inputs accepted that AWS refuses, the DescribeReleaseLabel catalog, ListInstanceFleets resize specification, ListInstances PublicDnsName and session ServerUrl — none of them touch CancelSteps per-step outcome reporting.

## Evidence
Fixture cancel-pending-step-behind-running-step, step task#23, operation CancelSteps, service elasticmapreduce. HTTP status matched (expected 200, got 200); the response body diverged:

  $.CancelStepsInfoList[0].Status: value_mismatch (expected 'FAILED', got 'SUBMITTED')
  $.CancelStepsInfoList[0].Reason: missing (expected 'Cannot cancel the step. It is already COMPLETED.', got None)

Expected per AWS: Status='FAILED' and Reason="Cannot cancel the step. It is already <STATE>." where <STATE> is the step's current terminal state from service state (COMPLETED in this recording). Actual: Status='SUBMITTED', Reason absent.

Model evidence: Smithy com.amazonaws.emr#CancelStepsInfo.Status -> CancelStepsRequestStatus enum values [SUBMITTED, FAILED]; CancelStepsInfo.Reason doc "The reason for the failure if the CancelSteps request fails." CancelSteps errors are only InternalServerError (500) and InvalidRequestException (400), confirming a non-cancellable step is reported in-band at 200 rather than as an error.

## Steps to Reproduce
1. Replay wire fixture cancel-pending-step-behind-running-step against the emulator (replay_wire_corpus).
2. The fixture runs a cluster to the point where a step has reached a terminal COMPLETED state, then at step task#23 issues CancelSteps for that step id.
3. Inspect the 200 response body's CancelStepsInfoList[0]: the emulator reports Status='SUBMITTED' with no Reason, while AWS reports Status='FAILED' with Reason "Cannot cancel the step. It is already COMPLETED.".
