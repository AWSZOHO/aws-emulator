Issue-Source: trace-sweep-divergence
Issue-Trace: deadline-search-workers-request-bounds
Issue-Step: task#11
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: deadline-search-workers-request-bounds
Issue-Shape-Id: com.amazonaws.deadline#Deadline
Issue-Key: deadline|SearchWorkers|4xx->4xx|$.message
Issue-Key: deadline|SearchWorkers|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: deadline|SearchWorkers|4xx->4xx|status
Issue-Finder-Service: com.amazonaws.deadline#Deadline
Issue-Trace-Services: com.amazonaws.deadline#Deadline
Issue-Commit: 9d06a31be0bdad47774bfc20060b596668a64297

# deadline SearchWorkers validates the request body before the authorization gate, answering 400 ValidationException where AWS answers 401 Unauthorized

> _Note: this issue was identified against the code base at commit `9d06a31be0bdad47774bfc20060b596668a64297`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SearchWorkers

## Description
Cause 1 of 1: an unauthorized SearchWorkers call is answered with a request-validation error instead of an authorization refusal, because the emulator runs input validation ahead of the authorization gate (and appears never to produce a 401 at all).

AWS: recorded behavior only. The Smithy model for deadline SearchWorkers (POST /2023-10-12/farms/{farmId}/search/workers, hostPrefix "management.") models only AccessDeniedException(403), ValidationException(400), ResourceNotFoundException(404), ThrottlingException(429) and InternalServerErrorException(500) -- there is no modeled 401 shape, so this status comes from the service front door ahead of the modeled operation. The recorded response for this step is HTTP 401 with body member `message` = `Unauthorized`. The whole message is fixed text for this error class: it has no variable parts drawn from the request or from service state (no member name, id, limit or value is interpolated). The recording asserts the presence of a response, not a particular `x-amzn-ErrorType` value. The ordering this shows is the requirement: for a request whose credentials are not accepted, AWS refuses it at the authorization gate and never reaches the request-shape checks on `fleetIds` / `sortExpressions`, so the caller sees the 401 even though the body is also malformed.

Emulator: the step is answered HTTP 400 with `x-amzn-errortype: ValidationException` and body member `message` = `[array is too short: must have at least 1 elements but instance has 0 elements]`, i.e. the emulator skipped straight to the shape check on the empty list member (SearchWorkersRequest.fleetIds @length min 1, SearchWorkersRequest.sortExpressions @length min 1) and reported that instead. No 401 and no `Unauthorized` message is produced for this request.

Why: a client cannot distinguish "your credentials were rejected" from "your request body is wrong". A 401 is the signal an SDK/credential provider uses to re-sign, refresh an expired token, or surface an authentication failure to the operator; a 400 ValidationException is a non-retryable client error, so the client reports a bogus argument problem and never retries or refreshes. Any test that exercises auth-failure handling against the emulator sees the wrong status class, the wrong error code and the wrong message.

Fix: the deadline request pipeline's ordering -- the authorization/credential gate for the service must be evaluated and allowed to short-circuit with 401 `{"message":"Unauthorized"}` BEFORE SearchWorkers' input validation (the handler's request-shape checks on the SearchWorkersRequest list members) runs. The validation itself is not wrong, it is merely running first.

Traces: deadline-search-workers-request-bounds#task#11 (expected 401 / `Unauthorized`, got 400 / ValidationException / `[array is too short: must have at least 1 elements but instance has 0 elements]`). No open issue covers this: the closest deadline request-checking issues, 20261213T052602Z-deadline-queue-membership-and-storage-profile-checks-accept.md and 20261213T220643Z-deadline-updatequeue-accepts-an-allowed-storage-profile-that.md, are about checks the emulator fails to perform at all, not about the order of the authorization gate relative to validation.

## Evidence
Replay step deadline-search-workers-request-bounds#task#11, operation SearchWorkers, verdict mismatch.
- status: expected 401, got 400
- $.message: expected 'Unauthorized', got '[array is too short: must have at least 1 elements but instance has 0 elements]'
- $headers.x-amzn-errortype: expected <shaped-not-asserted> (no modeled 401 error type), got 'ValidationException'
Smithy (services/service-com-amazonaws-deadline-deadline/smithy-model/com-amazonaws-deadline-deadline.json): SearchWorkers http POST /2023-10-12/farms/{farmId}/search/workers, code 200; errors AccessDeniedException(403), InternalServerErrorException(500), ResourceNotFoundException(404), ThrottlingException(429), ValidationException(400) -- no 401 is modeled, confirming the recorded 401 is a pre-dispatch authorization refusal; SearchWorkersRequest.fleetIds @length min 1 max 10 (required), sortExpressions @length min 1 max 5 -- the constraint the emulator reported instead.

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. Replay fixture deadline-search-workers-request-bounds and stop at step task#11: a SearchWorkers POST to /2023-10-12/farms/{farmId}/search/workers whose credentials are not accepted and whose body also carries an empty required list member.
3. Observe the response is HTTP 400 with x-amzn-errortype: ValidationException and message '[array is too short: must have at least 1 elements but instance has 0 elements]'.
4. Expected: HTTP 401 with body {"message": "Unauthorized"} -- the authorization gate refuses the call before any SearchWorkersRequest shape check runs.
