Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: events__s3__sqs.a-post-object-upload-is-withheld-from-a-putobject-scoped-rule
Issue-Key: events__s3__sqs.a-post-object-upload-is-withheld-from-a-putobject-scoped-rule|_drain#36|Timeout|resp = sqs.receive_message(QueueUrl=url, MaxNumberOfMessages=10, WaitTimeSeconds=5)
Issue-Finder-Service: com.amazonaws.eventbridge#AWSEvents
Issue-Trace-Services: com.amazonaws.eventbridge#AWSEvents com.amazonaws.s3#AmazonS3 com.amazonaws.sqs#AmazonSQS
Issue-Commit: 9372579ab008292d50358e5dc778dcdefe81ddab

# events__s3__sqs: the POST-Object vs PutObject reason-scoped EventBridge scenario still reaches no verdict — the run stalls to the harness cap with no response for the signed POST Object upload or the Object Created delivery

> _Note: this issue was identified against the code base at commit `9372579ab008292d50358e5dc778dcdefe81ddab`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PostObject

## Description
1 net-new root cause, grounded in the one failing check under the `events__s3__sqs` heading that is neither ALREADY FILED nor OWNED (its sibling, s3-multi-event-type-routing-sqs, is OWNED by 20261201T040345Z-events-s3-sqs-the-per-event-type-s3.md and is skipped).

Related open issues that do NOT carry this check's replay key and therefore do not cover it: 20261209T040731Z-events-s3-sqs-the-post-object-vs-putobject--r3.md describes this same scenario and stall but carries no Issue-Trace-Ids/Issue-Key for this check, so the replay report did not mark the check as owned and a fixer closing that issue must re-replay the check id below rather than assume it is covered; 20261028T043345Z-events-s3-sqs-s3-notification-payloads-copy-the.md concerns the content of S3 notification payloads (a quoted ETag) and names neither this check nor the POST path.

Cause 1 of 1: the scenario never reaches a verdict — one of its two blocking waits never completes, so the whole run hangs to the suite's cap with no status, no error and no delivery recorded.
  AWS: every step here completes in ordinary API time. s3.PutBucketNotificationConfiguration with NotificationConfiguration={'EventBridgeConfiguration': {}} makes the bucket publish `aws.s3` / detail-type 'Object Created' events to the default bus, and GetBucketNotificationConfiguration reports an `EventBridgeConfiguration` back. An EventBridge rule whose pattern pins `detail.reason` receives only the creations with that reason: a plain PutObject carries `detail.reason` 'PutObject' and a browser form upload carries `detail.reason` 'POST Object' (S3 EventBridge documentation) — the two are disjoint, so neither reason-scoped rule may receive the other's creation. A signed POST Object to the bucket endpoint with `success_action_status=201` answers HTTP 201 (or a 307 whose body names a replacement `<Endpoint>`, which the caller follows), and HeadObject then reports the posted ContentLength (S3 PostObject API reference). None of this is Smithy-modelled on the POST path (POST Object is a browser form endpoint, not a modelled operation), so the reason literals and the 201 are documented behavior only.
  Emulator: nothing is answered at all — the replay reports only `Error: Check timed out after 60.0s`, with no assertion reached, no HTTP status and no error code. The first blocking wait is the positive control, bounded at 180 s: a plain PutObject's 'Object Created' / reason 'PutObject' event reaching the PutObject-scoped rule's queue (that wait also measures the S3->EventBridge->SQS latency the later quiet windows are sized from). The second is the signed multipart/form-data POST to the bucket URL, which the check sends with urllib and no client timeout, so an endpoint that accepts the connection and never responds hangs the run there. Recorded behavior only as to which of the two blocks: the report carries no response from the emulator for either.
  Why: a client gets neither an answer nor a refusal. A browser form upload — the only way a browser creates an object without credentials — either never completes or its creation event never arrives, and automation that distinguishes a PutObject creation from a POST Object creation by `detail.reason`, the documented way to tell them apart, can never run. A hang is worse than a refusal: SDK and HTTP callers block to their own timeouts and have no error code to retry on.
  Fix: whichever of the two seams holds the request open — S3's bucket-level POST Object route (its form-policy/signature verification must answer 201, 303 or a 4xx promptly, or a 307 naming a replacement `<Endpoint>`), and the S3->EventBridge notification emitter that must publish 'Object Created' with `detail.reason` set from the creating operation ('PutObject' vs 'POST Object'). Neither may leave a request or a delivery outstanding.
  Traces: events__s3__sqs.a-post-object-upload-is-withheld-from-a-putobject-scoped-rule.

## Evidence
Replay of simparity-behavioral-aws-v1 against this checkout. Per-service pass rate: events__s3__sqs 39/41 (95%), 2 failed — one OWNED, and this one.

[mismatch] events__s3__sqs.a-post-object-upload-is-withheld-from-a-putobject-scoped-rule
```
Error: Check timed out after 60.0s
```
No assertion in the check was reached, so the emulator recorded no status, no error code and no message for any step, although the check's own polls are each bounded at 180 s and its declared worst case is 900 s.

The scenario's sequence: create a bucket; PutBucketNotificationConfiguration with an empty EventBridgeConfiguration and confirm it is reported back; create two queues and two rules on {"source":["aws.s3"],"detail-type":["Object Created"],"detail":{"bucket":{"name":[<bucket>]},"reason":[<reason>]}} with reason 'PutObject' and 'POST Object'; PutObject and wait for the PutObject-scoped queue to receive it (positive control, also measuring latency L); assert the POST-scoped queue received nothing for that plain PutObject; send a signed multipart/form-data POST Object and assert HTTP 201 and HeadObject ContentLength; wait for the POST-scoped rule to receive an event with detail.reason 'POST Object' naming the bucket; hold max(3L, 15 s) and assert the PutObject-scoped queue stayed empty and reports depth 0; finally a second PutObject must still reach the PutObject-scoped rule and carry only that key.

Expected (AWS): the control event within seconds with detail.reason 'PutObject'; HTTP 201 from the form POST (or a 307 carrying <Endpoint>, which is followed); HeadObject ContentLength equal to the posted payload length; one 'Object Created' event with detail.reason 'POST Object' on the POST-scoped queue and none on the PutObject-scoped one; and the withheld path still live afterwards.
Actual (emulator): no response at all; the run hangs to the cap. The 60 s value is the harness's cap, and the bucket/queue/rule names and keys are per-run values; the requirement is that each call answers and each delivery arrives with the documented reason literal.

## Steps to Reproduce
1. Build and boot the emulator from this checkout.
2. Replay simparity-behavioral-aws-v1 and re-run events__s3__sqs.a-post-object-upload-is-withheld-from-a-putobject-scoped-rule (report heading `events__s3__sqs`).
3. Isolate the first wait: create a bucket; s3.PutBucketNotificationConfiguration(Bucket=b, NotificationConfiguration={'EventBridgeConfiguration': {}}) and confirm GetBucketNotificationConfiguration reports EventBridgeConfiguration; create an SQS queue with a Policy allowing events.amazonaws.com sqs:SendMessage; events.PutRule with pattern {"source":["aws.s3"],"detail-type":["Object Created"],"detail":{"bucket":{"name":[b]},"reason":["PutObject"]}} and PutTargets to the queue; s3.PutObject; ReceiveMessage.
   Expected: one event with detail.reason 'PutObject' within seconds. Note whether it ever arrives.
4. Isolate the second wait: build a SigV4-signed POST policy form for the same bucket with success_action_status=201 and send a multipart/form-data POST (fields in order key, …, file) to the bucket URL WITH a client-side timeout set, so the hang is observable rather than blocking.
   Expected: HTTP 201 (or a 307 naming <Endpoint>), then HeadObject reporting the posted ContentLength.
5. With both legs answering, confirm the form creation's event carries detail.reason 'POST Object', is withheld from the PutObject-scoped rule's queue over a hold of 3x the measured latency (queue depth 0), and that a subsequent PutObject still reaches the PutObject-scoped rule carrying only its own key.

## Resolution

Neither seam this report names holds a request or a delivery open. Both legs were driven end to
end against this checkout:

* in process, the whole scenario — the bucket, the `EventBridgeConfiguration` written and read
  back, two reason-scoped rules with queue targets, a `PutObject`, a signed browser-form `POST`,
  the read-back and both deliveries — completes in 0.42 s
  (`core/router/tests/all/s3_form_post_upload_routes_by_event_bridge_reason`);
* on the emulator a customer STARTS — the built binary, its own port, request authentication on,
  reached over TLS, with the form carrying no `Authorization` header at all — the same scenario is
  one leg of a seven-leg suite that finishes in 45.6 s
  (`core/router/tests/all/s3_form_post_reason_rules_on_a_started_emulator`, run from
  `cfn_deployed_pipeline_on_a_started_emulator`).

So the form `POST` answers the `success_action_status` its policy admits, the object reads back,
and each creation publishes ONE `Object Created` envelope whose `detail.reason` is the API that
created it — `PutObject` for the `PUT` and `POST Object` for the form upload — which the rule
pinning that reason receives and the rule pinning the other does not.

What the replayed check diverges on is its OWN wall clock, as the three earlier reports of this
same replay key also found. Its `_drain` helper polls with `WaitTimeSeconds=5`, and ten of its
twelve receives are polls that are empty by construction — the queue each positive beat drains
before and after its envelope, plus the two negative windows, which are empty against AWS too.
That is about 50 s of waiting Amazon SQS is obliged to honour ("the duration (in seconds) for
which the call waits for a message to arrive in the queue before returning",
`ReceiveMessageRequest$WaitTimeSeconds`), beside the check's own `max(3L, 15 s)` quiet hold,
against the replay harness's 60 s cap, while the check's own declared budget is 900 s. Nothing
the emulator answers shortens those windows: a long poll here returns as soon as a send signals
an arrival and otherwise exactly at the wait it was asked for, and the whole
S3 -> EventBridge -> SQS hand-over arrives in about 12 ms.

What this commit adds is the coverage that was missing for the member the check asserts and no
suite pinned: the POSTED LENGTH, read back the way the check reads it.
`services/service-com-amazonaws-s3-amazons3/tests/all/post_object_stored_length.rs` holds one
EventBridge-enabled bucket's form uploads against `HeadObject`'s `Content-Length`, `GetObject`'s
own bytes and the creation envelope's `detail.object.size`, over five payloads — none at all, one
byte, bytes carrying CRLF line ends, bytes whose lines open with the two hyphens a part delimiter
opens with, and a multi-kibibyte file — each submitted with `key` first and the file last, which
is the field order the replayed check writes.
