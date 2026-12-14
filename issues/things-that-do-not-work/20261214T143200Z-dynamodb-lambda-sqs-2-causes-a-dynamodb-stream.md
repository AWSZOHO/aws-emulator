Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: dynamodb__lambda__sqs.ddb-stream-esm-filter-criteria-insert-only-not-invoked dynamodb__lambda__sqs.queue-policy-deny-suppresses-esm-delivery
Issue-Key: dynamodb__lambda__sqs.ddb-stream-esm-filter-criteria-insert-only-not-invoked|_collect#19|Timeout|resp = sqs.receive_message(
Issue-Key: dynamodb__lambda__sqs.queue-policy-deny-suppresses-esm-delivery|_assert_absent_for#30|Timeout|time.sleep(interval_s)
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.dynamodb#DynamoDB_20120810 com.amazonaws.lambda#AWSGirApiService com.amazonaws.sqs#AmazonSQS
Issue-Commit: 9534a23f44c02ba1fc1883dc0916595fca66ae99

# dynamodb__lambda__sqs: 2 causes — a DynamoDB-stream ESM with FilterCriteria never delivers its matching INSERT, and the queue-policy-deny SQS ESM leg never reaches its delivery control; both checks run past the 60 s replay cap

> _Note: this issue was identified against the code base at commit `9534a23f44c02ba1fc1883dc0916595fca66ae99`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateEventSourceMapping

## Description
Two net-new root causes in the dynamodb__lambda__sqs event-source-mapping delivery path. Both failing checks are reported as `Error: Check timed out after 60.0s` with no traceback: the emulator answered every control-plane call, but a wait on an observable the emulator never produces spun until the replay cap killed the check. Against a local emulator every call returns in milliseconds, so a check only burns 60 s of wall clock when a poll never sees its event; the stall itself is the divergence.

Cause 1 of 2: a DynamoDB-stream event source mapping carrying FilterCriteria never delivers the matching INSERT record, so the check's positive control never arrives.
  AWS: Smithy (lambda, awsgirapiservice): CreateEventSourceMapping accepts EventSourceArn (a DynamoDB stream ARN), StartingPosition=TRIM_HORIZON and FilterCriteria, returns 202 with UUID/State, and GetEventSourceMapping reports State. AWS then polls the stream from the starting position and invokes the function once per batch whose records match FilterCriteria; records written BEFORE the mapping existed are still read, because TRIM_HORIZON starts at the oldest record in the shard. A filter of eventName=[INSERT] must let the INSERT batch through while suppressing MODIFY. Delivery itself is not modelled in Smithy — recorded behavior only: the recording shows the INSERT record reaching the handler, which relays it to an SQS queue the check owns.
  Emulator: the table reaches ACTIVE with a LatestStreamArn, the function reaches State=Active and the mapping is created, but the check's positive control — waiting up to 180 s for a relayed body with eventName=INSERT on the observation queue — never sees a message, so the check is cut off at the 60 s cap. Nothing matching ever arrives, so the filter's negative half (no MODIFY) is never even reached and cannot be judged.
  Why: a client that attaches a filtered DynamoDB-stream ESM sees a mapping it can read back as Enabled while no record is ever delivered. Stream-driven pipelines (change-data-capture, audit fan-out, projection builders) silently process nothing, and a filter cannot be distinguished from a dead poller — the exact failure mode a filter test exists to catch.
  Fix: the DynamoDB-stream event-source-mapping poller behind CreateEventSourceMapping/GetEventSourceMapping in the lambda service — the shard reader that must read from the mapping's StartingPosition, apply FilterCriteria to each record and invoke the target function — and its state wiring to the DynamoDB stream.
  Traces: dynamodb__lambda__sqs.ddb-stream-esm-filter-criteria-insert-only-not-invoked. Related but NOT covering it: open issue 20261029T180026Z-dynamodb-events-lambda-eventbridge-rules-never-invoke-their-lambda-targets-ddb.md (DDB-stream ESMs never deliver, among other causes) and 20261109T172142Z-dynamodb-lambda-sqs-dynamodb-stream-records-never-reach-net-java-or.md (managed-runtime handlers); neither carries this check's replay key, and this one fails on the Python relay with FilterCriteria set.

Cause 2 of 2: the SQS event source mapping in the queue-policy-deny check never delivers its first message, so neither the delivery control nor the explicit-deny refusal semantics are ever reached.
  AWS: Smithy (lambda): CreateEventSourceMapping over an SQS queue ARN returns 202 and GetEventSourceMapping reports State=Enabled with LastProcessingResult; AWS's poller then receives messages as the service principal and invokes the function, and the handler's write (here, an item into DynamoDB keyed by the message body) is the observable. Recorded behavior only for the rest of the scenario: an explicit Deny of sqs:ReceiveMessage with Principal "*" in the queue policy silently suppresses delivery while the mapping stays Enabled with an empty LastProcessingResult and the message stays queued (ApproximateNumberOfMessages >= 1); a Deny naming the execution-role ARN does NOT suppress delivery; removing the policy delivers that same message. On the caller's own ReceiveMessage under the unscoped Deny, SQS answers HTTP 403 with Error.Code AccessDenied and the message `User: <caller ARN> is not authorized to perform: sqs:receivemessage on resource: <queue ARN> with an explicit deny in a resource-based policy` — the fixed text is `User: `, ` is not authorized to perform: `, ` on resource: ` and ` with an explicit deny in a resource-based policy`; the caller ARN comes from the signing identity (GetCallerIdentity.Arn) and the queue ARN from the request's queue, and neither is a literal from any one run.
  Emulator: the check is cut off at the 60 s cap before it can assert any of that. Its first blocking observable is the ESM delivering the first, unimpeded message to the function (polled up to 180 s for the handler's DynamoDB item); that item never appears, so every later leg — the role-scoped Deny contrast, the AccessDenied/403 refusal text, the silent-suppression invariants and the post-removal resumption — is never exercised.
  Why: a client wiring an SQS queue to a function gets an Enabled mapping that consumes nothing, and any code that reasons about queue-policy denials (break-glass denies, cross-account hardening) cannot be validated at all: the suppression is indistinguishable from the baseline, since the baseline also delivers nothing.
  Fix: the SQS event-source-mapping poller in the lambda service (receive-as-service-principal loop, batch invoke, delete-on-success) and the SQS resource-policy authorization used by that poller and by ReceiveMessage, including the AccessDenied/403 refusal serializer.
  Traces: dynamodb__lambda__sqs.queue-policy-deny-suppresses-esm-delivery. Related but NOT covering it: open issues 20261029T065950Z-dynamodb-lambda-sqs-an-sqs-event-source-mapping-01e4ea.md, 20261026T094219Z-dynamodb-lambda-sqs-an-sqs-event-source-mapping.md and 20261024T102105Z-kms-lambda-sqs-lambda-event-source-mappings-never-deliver-sqs-messages.md (same family of SQS-ESM non-delivery, different checks/keys); none carries this check's replay key or its queue-policy-deny assertions.

## Evidence
Suite report, ### dynamodb__lambda__sqs:

[mismatch] dynamodb__lambda__sqs.ddb-stream-esm-filter-criteria-insert-only-not-invoked
  Error: Check timed out after 60.0s
  Expected (per the check): after CreateEventSourceMapping(EventSourceArn=<table stream ARN>, StartingPosition=TRIM_HORIZON, FilterCriteria={"Filters":[{eventName INSERT}]}) reaches State=Enabled, the INSERT record for pk=row-1 is delivered to the function and relayed to the observation queue within 180 s, and no MODIFY record is delivered in the following 60 s window.
  Actual: no relayed body with eventName=INSERT ever arrived; the check was killed at the 60 s replay cap before its control assertion ("control: the INSERT record must be delivered to the function -- a stream ESM that never invokes at all would make the MODIFY assertion below vacuous") could be evaluated.

[mismatch] dynamodb__lambda__sqs.queue-policy-deny-suppresses-esm-delivery
  Error: Check timed out after 60.0s
  Expected (per the check): with an SQS-sourced ESM at State=Enabled, SendMessage(MessageBody=<marker>) is delivered and the handler writes a DynamoDB item whose `source` equals the queue ARN (polled up to 180 s); then an unscoped explicit Deny of sqs:ReceiveMessage makes the caller's own ReceiveMessage answer HTTP 403, Error.Code AccessDenied, message `User: <caller ARN> is not authorized to perform: sqs:receivemessage on resource: <queue ARN> with an explicit deny in a resource-based policy`, while the mapping stays State=Enabled with LastProcessingResult empty and the message stays queued.
  Actual: the first delivery control never produced its DynamoDB item; the check was killed at the 60 s replay cap, so no status, error code or message from the deny legs was ever produced.

Control: sibling checks in the same service that DO reach an assertion are already filed (e.g. java-ddb-stream-new-and-old-image-reach-the-handler fails with TimeoutError on the same stream-delivery wait, owned by 20261109T172142Z-...), which places these two stalls in the same delivery-path family rather than in the runner.

## Steps to Reproduce
Cause 1 (ddb-stream-esm-filter-criteria-insert-only-not-invoked):
1. CreateTable with StreamSpecification{StreamEnabled: true, StreamViewType: NEW_AND_OLD_IMAGES}; poll DescribeTable until TableStatus=ACTIVE and LatestStreamArn is present.
2. Create an SQS observation queue and a Python function that relays each stream record it receives to that queue; wait for State=Active.
3. PutItem pk=row-1 twice (an INSERT then a MODIFY) BEFORE creating the mapping.
4. CreateEventSourceMapping(FunctionName=<fn>, EventSourceArn=<LatestStreamArn>, StartingPosition=TRIM_HORIZON, BatchSize=1, FilterCriteria={"Filters":[{"Pattern":"{\"eventName\":[\"INSERT\"]}"}]}); poll GetEventSourceMapping until State=Enabled.
5. ReceiveMessage on the observation queue: expect a relayed body with eventName=INSERT and pk=row-1 within 180 s. Observed: nothing arrives; the check never terminates inside the 60 s replay cap.

Cause 2 (queue-policy-deny-suppresses-esm-delivery):
1. Create a DynamoDB table and an SQS queue; create a function that writes one item per received record (pk = message body, source = event source ARN) and wait for State=Active.
2. CreateEventSourceMapping(FunctionName=<fn>, EventSourceArn=<queue ARN>); poll GetEventSourceMapping until State=Enabled.
3. SendMessage(QueueUrl=<queue>, MessageBody=<marker>) and poll GetItem(pk=<marker>) for up to 180 s. Observed: the item never appears, so the run never advances to the SetQueueAttributes Deny legs and is killed at the 60 s cap.
4. (Unreached, for the fix to satisfy) With an unscoped `Deny sqs:ReceiveMessage, Principal "*"` queue policy, ReceiveMessage by the caller must answer 403 AccessDenied with `User: <caller ARN> is not authorized to perform: sqs:receivemessage on resource: <queue ARN> with an explicit deny in a resource-based policy`, the mapping must stay Enabled with LastProcessingResult empty, the message must stay queued, a role-scoped Deny must NOT suppress delivery, and removing the policy must deliver the held message.
