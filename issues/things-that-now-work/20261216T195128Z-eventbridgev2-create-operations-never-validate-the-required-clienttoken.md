Issue-Source: trace-sweep-divergence
Issue-Trace: eventbridgev2-create-event-bus-validation-errors
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: eventbridgev2-create-event-bus-validation-errors eventbridgev2-event-source-and-subscriber-reference-missing-bus
Issue-Shape-Id: com.amazonaws.eventbridgev2#AWSEventsV2
Issue-Key: eventbridgev2|CreateEventBus|4xx->2xx|$.Message
Issue-Key: eventbridgev2|CreateEventBus|4xx->2xx|$.__type
Issue-Key: eventbridgev2|CreateEventBus|4xx->2xx|status
Issue-Key: eventbridgev2|CreateEventSource|4xx->4xx|$.Message
Issue-Key: eventbridgev2|CreateEventSource|4xx->4xx|$.__type
Issue-Key: eventbridgev2|CreateEventSource|4xx->4xx|status
Issue-Key: eventbridgev2|CreateSubscriber|4xx->4xx|$.Message
Issue-Key: eventbridgev2|CreateSubscriber|4xx->4xx|$.__type
Issue-Key: eventbridgev2|CreateSubscriber|4xx->4xx|status
Issue-Finder-Service: com.amazonaws.eventbridgev2#AWSEventsV2
Issue-Trace-Services: com.amazonaws.eventbridgev2#AWSEventsV2
Issue-Commit: cffae02eb28fd1f721e1982a3bb98266b014e477

# eventbridgev2 create operations never validate the required ClientToken, so a missing token yields success or a bus lookup error instead of InvalidInputException

> _Note: this issue was identified against the code base at commit `cffae02eb28fd1f721e1982a3bb98266b014e477`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateEventBus

## Description
The EventBridge v2 resource-creation operations (CreateEventBus, CreateEventSource, CreateSubscriber) all share one defect: the emulator has NO request-level check for the ClientToken member at all. AWS rejects a wire request that omits ClientToken with a 400 InvalidInputException BEFORE it resolves or mutates any resource; the emulator instead either creates the resource and returns 200, or falls straight through to its event-bus lookup and reports a 404 ResourceNotFoundException. Three causes, one per operation, all of them the same absent validation step, differing only in what the emulator does in its place.

Cause 1 of 3: CreateEventBus accepts a request with no ClientToken and creates the bus.
  AWS:      Recorded behavior only for the requirement itself — Smithy models CreateEventBus.ClientToken as target ClientToken with @idempotencyToken, @length(min 1, max 64) and @pattern ^[\u0021-\u007E]+$, and does NOT mark it @required, so the model alone does not state the rule; the recording does. The recorded response is HTTP 400 with __type 'com.amazon.nexus.v20250515.exceptions#InvalidInputException' (an error CreateEventBus does model, httpError 400) and Message 'ClientToken is required'. That message is entirely fixed text for this error class — the only variable part of the class is the member name, 'ClientToken', which is taken from the request member that is absent; no request value, id, name or timestamp appears in it.
  Emulator: HTTP 200 with a normal CreateEventBusResponse body. Replay reports 'status: expected 400, got 200', '$.__type: missing (expected com.amazon.nexus.v20250515.exceptions#InvalidInputException, got None)', '$.Message: missing (expected ClientToken is required, got None)'.
  Why:      A client that omits the idempotency token gets a bus created rather than being told its request is malformed. Worse, the resource now exists under a name the client believes was rejected, so a retry hits ResourceAlreadyExistsException and the client cannot reconcile its state. Any client test asserting the 400/InvalidInputException contract passes against AWS and fails against the emulator.
  Fix:      CreateEventBus's input validation — add the missing-ClientToken check, and run it ahead of any state mutation in the handler.
  Traces:   eventbridgev2-create-event-bus-validation-errors#task#1.

Cause 2 of 3: CreateEventSource reports the event bus missing instead of refusing the absent ClientToken.
  AWS:      Recorded behavior only — Smithy models CreateEventSource.ClientToken identically (@idempotencyToken, @length 1..64, @pattern ^[\u0021-\u007E]+$, not @required) and binds both InvalidInputException (400) and ResourceNotFoundException (404). The recording shows AWS ordering input validation BEFORE resource resolution: with ClientToken absent AND the referenced event bus nonexistent, the response is HTTP 400, __type 'com.amazon.nexus.v20250515.exceptions#InvalidInputException', Message 'ClientToken is required' — the same fixed text, with the member name as its only variable part. The nonexistent bus is never reached and never reported.
  Emulator: HTTP 404, __type 'ResourceNotFoundException', Message 'Event bus not found: <bus name>' — the emulator skips validation entirely and answers from its bus lookup, interpolating the requested bus name from the request. Both the status and the error code are wrong, and the error names the wrong problem.
  Why:      A client with two faults in one request is told about the second-order one. It will go create the event bus, retry, and be refused again — this time for the token it was never told about — so error-driven remediation loops instead of converging. The error code also misclassifies a malformed request (InvalidInputException) as a missing resource (ResourceNotFoundException), which clients route to entirely different handling.
  Fix:      CreateEventSource's input validation, ordered ahead of the event-bus resolution in its handler.
  Traces:   eventbridgev2-event-source-and-subscriber-reference-missing-bus#task#2.

Cause 3 of 3: CreateSubscriber reports the event bus missing instead of refusing the absent ClientToken.
  AWS:      Recorded behavior only — Smithy models CreateSubscriber.ClientToken the same way (@idempotencyToken, @length 1..64, @pattern ^[\u0021-\u007E]+$, not @required) and binds InvalidInputException (400) and ResourceNotFoundException (404). Recorded response for a request missing ClientToken that also names a nonexistent EventBusArn: HTTP 400, __type 'com.amazon.nexus.v20250515.exceptions#InvalidInputException', Message 'ClientToken is required' — fixed text, member name as the only variable part. Validation precedes resource resolution here too.
  Emulator: HTTP 404, __type 'ResourceNotFoundException', Message 'Event bus not found: <bus name>' — again the unvalidated request reaches the bus lookup and is answered by it.
  Why:      Same consequence as Cause 2: the wrong status, the wrong error code and an error describing a problem the client did not ask about, so a client's retry-after-remediation path never terminates.
  Fix:      CreateSubscriber's input validation, ordered ahead of the event-bus resolution in its handler.
  Traces:   eventbridgev2-event-source-and-subscriber-reference-missing-bus#task#3.

Not covered by any open issue: the three open eventbridgev2 issues concern SNS-target subscriber delivery, PutRawEvents per-entry refusal wording, and GetResourcePolicy's ResourceNotFoundException message; none touch ClientToken validation on the create operations. All three divergences were reported with an empty owned_by and no stub_path.

## Evidence
Replay of trace set simparity-wire-aws-v1 (19 fixtures, 212 steps, 209 passed, 3 mismatched) produced exactly three divergences, all eventbridgev2, all with empty stub_path and empty owned_by:

1) fixture eventbridgev2-create-event-bus-validation-errors, step task#1, operation CreateEventBus, verdict mismatch.
   Expected: HTTP 400, $.__type = 'com.amazon.nexus.v20250515.exceptions#InvalidInputException', $.Message = 'ClientToken is required'.
   Actual:   HTTP 200, no $.__type, no $.Message (success response body).
   detail: "status: expected 400, got 200 | $.__type: missing (expected 'com.amazon.nexus.v20250515.exceptions#InvalidInputException', got None) | $.Message: missing (expected 'ClientToken is required', got None)"

2) fixture eventbridgev2-event-source-and-subscriber-reference-missing-bus, step task#2, operation CreateEventSource, verdict mismatch.
   Expected: HTTP 400, $.__type = 'com.amazon.nexus.v20250515.exceptions#InvalidInputException', $.Message = 'ClientToken is required'.
   Actual:   HTTP 404, $.__type = 'ResourceNotFoundException', $.Message = 'Event bus not found: <requested bus name>'.

3) fixture eventbridgev2-event-source-and-subscriber-reference-missing-bus, step task#3, operation CreateSubscriber, verdict mismatch.
   Expected: HTTP 400, $.__type = 'com.amazon.nexus.v20250515.exceptions#InvalidInputException', $.Message = 'ClientToken is required'.
   Actual:   HTTP 404, $.__type = 'ResourceNotFoundException', $.Message = 'Event bus not found: <requested bus name>'.

Model evidence (Smithy, com-amazonaws-eventbridgev2-awseventsv2): CreateEventBus / CreateEventSource / CreateSubscriber each declare member ClientToken -> shape ClientToken with @idempotencyToken, @length(min 1, max 64), @pattern ^[\u0021-\u007E]+$; each binds InvalidInputException with httpError 400; CreateEventSource and CreateSubscriber additionally bind ResourceNotFoundException with httpError 404. The requirement that ClientToken be present on the wire is recorded behavior, not a modeled @required trait.

Expected error shape in all three cases is the service's exceptions namespace form ('com.amazon.nexus.v20250515.exceptions#InvalidInputException'); note that on causes 2 and 3 the emulator also emits its __type unqualified ('ResourceNotFoundException'), so the namespace qualification of error __type values should be checked alongside the fix.

## Steps to Reproduce
Boot the emulator from this checkout and replay the wire corpus (replay_wire_corpus against trace set simparity-wire-aws-v1), or drive the three steps directly:

Cause 1 — CreateEventBus (fixture eventbridgev2-create-event-bus-validation-errors, step task#1):
  1. Send a CreateEventBus request to the eventbridgev2 endpoint with a valid Name and NO ClientToken member in the JSON body.
  2. Observe HTTP 200 and a CreateEventBusResponse. AWS returns HTTP 400 with __type 'com.amazon.nexus.v20250515.exceptions#InvalidInputException' and Message 'ClientToken is required', and does not create the bus.

Cause 2 — CreateEventSource (fixture eventbridgev2-event-source-and-subscriber-reference-missing-bus, step task#2):
  1. Do NOT create the event bus the next request references.
  2. Send CreateEventSource with a valid Name and Configuration, an EventBusArn naming that nonexistent bus, and NO ClientToken member.
  3. Observe HTTP 404 / __type 'ResourceNotFoundException' / Message 'Event bus not found: <bus name>'. AWS returns HTTP 400 / 'com.amazon.nexus.v20250515.exceptions#InvalidInputException' / 'ClientToken is required', because it validates input before resolving the bus.

Cause 3 — CreateSubscriber (same fixture, step task#3):
  1. With the same nonexistent event bus, send CreateSubscriber with a valid Name, InvokeConfiguration and that EventBusArn, and NO ClientToken member.
  2. Observe HTTP 404 / 'ResourceNotFoundException' / 'Event bus not found: <bus name>' instead of HTTP 400 / 'com.amazon.nexus.v20250515.exceptions#InvalidInputException' / 'ClientToken is required'.

To confirm a fix, re-replay eventbridgev2-create-event-bus-validation-errors#task#1 plus eventbridgev2-event-source-and-subscriber-reference-missing-bus#task#2 and #task#3; all three must pass.
