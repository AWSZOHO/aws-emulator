Issue-Source: trace-sweep-divergence
Issue-Trace: cognito-idp-point-in-time-recovery-cancel-then-restore
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cognito-idp-point-in-time-recovery-cancel-then-restore
Issue-Shape-Id: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Key: cognito-idp|InitiatePointInTimeRecovery|0->None|$
Issue-Key: cognito-idp|InitiatePointInTimeRecovery|0->None|status
Issue-Finder-Service: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Trace-Services: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Commit: e4e92c17c13a9c059c4a381fafac9423cd4439db

# cognito-idp InitiatePointInTimeRecovery never answers - the request hangs until the fixture budget is spent

> _Note: this issue was identified against the code base at commit `e4e92c17c13a9c059c4a381fafac9423cd4439db`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
InitiatePointInTimeRecovery

## Description
One net-new cause on cognito-idp, found by replaying the wire corpus simparity-wire-aws-v1 (emulator up, score 94.7%, 151 mismatched steps). It is the only divergence cluster in the whole replay the report leaves unowned (owned_by []).

Cause 1 of 1: InitiatePointInTimeRecovery never produces an HTTP response at all; the single call consumes the fixture's entire time budget.

AWS: Smithy InitiatePointInTimeRecovery - input InitiatePointInTimeRecoveryRequest { UserPoolId (UserPoolIdType, @required, @length 1..55, @pattern ^[\w-]+_[0-9a-zA-Z]+$), RestoreTimestamp (DateType, @required, timestamp) }; output InitiatePointInTimeRecoveryResponse { Restoration: RestorationType }; modelled errors ConcurrentModificationException (400), InvalidParameterException (400), LimitExceededException (400), OperationNotEnabledException (400), FeatureUnavailableInTierException (403), NotAuthorizedException (403), ResourceNotFoundException (404), TooManyRequestsException (429), InternalErrorException (500). Nothing in the model marks this operation streaming, long-polling or event-driven: it is an ordinary synchronous AWS JSON 1.1 call, so every accepted request is answered with exactly one HTTP response - either 200 carrying Restoration, or one of the modelled errors carrying that error class's __type, its x-amzn-errortype header and that error class's message (for a pool that does not exist, ResourceNotFoundException with AWS's fixed text 'User pool <poolId> does not exist.' where <poolId> is the UserPoolId taken from the request; for a pool whose tier/feature does not permit recovery, OperationNotEnabledException / FeatureUnavailableInTierException). Recorded behavior: the recorded step for this request completes and carries a response, and the fixture goes on to cancel and then restore - so AWS answers promptly.

Emulator: the request is accepted and then never answered. The replay records no status whatsoever for the step (actual_status null, 'status: expected , got None') and reports '$: fixture budget 600s spent' - this one call burned the fixture's whole 600 s budget, so every later step of the cancel-then-restore fixture never ran.

Why: a client calling InitiatePointInTimeRecovery blocks until its own socket or SDK timeout instead of receiving either a Restoration or a modelled refusal. There is no status and no __type for the SDK to switch on, so no error branch is reachable, retry/backoff logic sits on an open request, and any workflow that initiates a point-in-time recovery and then cancels or restores stalls permanently instead of failing fast. Because the hang drains the whole budget, it also hides the behaviour of every operation sequenced after it.

Fix: the InitiatePointInTimeRecovery handler in the cognito-idp service crate. The handler must always complete and emit one response - 200 with Restoration when the pool supports recovery, or the applicable modelled error (ResourceNotFoundException for an absent pool, OperationNotEnabledException / FeatureUnavailableInTierException when recovery is not enabled for the pool's tier) - rather than awaiting something that never resolves.

Related: open issue 20261216T205159Z-cognito-idp-initiatepointintimerecovery-hangs-and-listuserpoolclients-leaks-refused.md describes the same hang, but the replay still reports this cluster as unowned (owned_by []) - its replay keys do not bind this cluster's key ('service=cognito-idp|InitiatePointInTimeRecovery|status=0->None|keys=$,status'), so the step is not gated by it and has to be filed with its own replay key.

Traces: cognito-idp-point-in-time-recovery-cancel-then-restore#task#4.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout (emulator_up true, /__admin/health 200; steps_total 3982, steps_passed 3771, steps_mismatched 151, divergence_count 44, score_pct 94.7).

Divergence cluster (the only one with owned_by [] and stub_path ""):
- fixture_id 'cognito-idp-point-in-time-recovery-cancel-then-restore', step_key 'task#4', service 'cognito-idp', operation 'InitiatePointInTimeRecovery', verdict 'mismatch', divergence_key 'service=cognito-idp|InitiatePointInTimeRecovery|status=0->None|keys=$,status'.
- Expected: one HTTP response (recorded step completes; the fixture then cancels and restores). Actual: actual_status null - 'status: expected , got None' and '$: fixture budget 600s spent (expected None, got None)'. affected_count 1.

Smithy (services/service-com-amazonaws-cognitoidentityprovider-awscognitoidentityproviderservice/smithy-model/...json): InitiatePointInTimeRecovery -> InitiatePointInTimeRecoveryResponse{Restoration: RestorationType}; errors ConcurrentModificationException/InvalidParameterException/LimitExceededException/OperationNotEnabledException (400), FeatureUnavailableInTierException/NotAuthorizedException (403), ResourceNotFoundException (404), TooManyRequestsException (429), InternalErrorException (500) - all of which are HTTP responses, none of which the emulator produced. UserPoolId is @required with @length 1..55 and @pattern ^[\w-]+_[0-9a-zA-Z]+$; RestoreTimestamp is @required.

## Steps to Reproduce
1. Clone the repository and boot the emulator built from that checkout.
2. Replay the wire corpus simparity-wire-aws-v1.
3. Watch fixture 'cognito-idp-point-in-time-recovery-cancel-then-restore', step 'task#4': InitiatePointInTimeRecovery is issued against the user pool created earlier in the same fixture, with a RestoreTimestamp.
4. Observe that the call never returns: no HTTP status is ever recorded for the step and the fixture's full 600 s budget is consumed, so the subsequent CancelPointInTimeRecovery / restore steps never execute.
5. Expected: exactly one HTTP response - 200 with a Restoration member, or one of the operation's modelled errors (e.g. 404 ResourceNotFoundException with __type 'ResourceNotFoundException', header x-amzn-errortype 'ResourceNotFoundException' and message 'User pool <poolId> does not exist.' where <poolId> is the request's UserPoolId; or 400 OperationNotEnabledException when point-in-time recovery is not enabled for the pool).
