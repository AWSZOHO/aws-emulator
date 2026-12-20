Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: events__xray.dead-lettered-event-carries-its-trace-header-as-the-sqs-system-attribute events__xray.invalid-trace-header-is-dropped-from-a-dead-letter-and-no-header-enters-the-event-body
Issue-Key: events__xray.dead-lettered-event-carries-its-trace-header-as-the-sqs-system-attribute|run#33|AssertionError|assert got_header == stale_header, (
Issue-Key: events__xray.invalid-trace-header-is-dropped-from-a-dead-letter-and-no-header-enters-the-event-body|run#22|AssertionError|assert kept == good_header, f"the valid header reached the dead letter as {kept!r}"
Issue-Finder-Service: com.amazonaws.eventbridge#AWSEvents
Issue-Trace-Services: com.amazonaws.eventbridge#AWSEvents com.amazonaws.xray#AWSXRay
Issue-Commit: cffae02eb28fd1f721e1982a3bb98266b014e477

# events__xray: dead-lettered events carry no AWSTraceHeader system attribute on the dead-letter queue message

> _Note: this issue was identified against the code base at commit `cffae02eb28fd1f721e1982a3bb98266b014e477`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutEvents

## Description
Cause 1 of 1: when EventBridge dead-letters an event, the message it writes to the dead-letter queue carries no AWSTraceHeader message-system-attribute.

AWS: recorded behavior only. An event put with an X-Ray trace header that is then dead-lettered arrives on the dead-letter queue with the message system attribute AWSTraceHeader set to the trace header the PutEvents call carried ('Root=1-<...>;Parent=<...>;Sampled=1'), so the dead letter can be correlated with the producer's trace. A trace header that is not valid is dropped — it appears neither as the system attribute nor inside the event body — while a valid one on the same path is preserved.

Emulator: the dead-letter message's AWSTraceHeader is absent (None) in both the valid-header case and the valid/invalid differential, so the correlation is lost and the 'invalid is dropped, valid is kept' contract cannot be observed.

Why: a consumer that stitches a dead letter back to the producing trace (the documented X-Ray/SQS correlation path) has nothing to join on, and tracing a failed delivery becomes impossible.

Fix: the EventBridge dead-letter writer — it must propagate the event's trace header onto the SQS message as the AWSTraceHeader system attribute (and drop an invalid one without placing it in the body).

Traces: the two failing checks below.

## Evidence
Expected: the dead letter's AWSTraceHeader equals the PutEvents trace header, e.g. 'Root=1-6b22f198-8094564be5cf42bb894c8b30;Parent=cdb5d10e286c4ef3;Sampled=1'.
Actual: AssertionError: the dead letter's AWSTraceHeader is None, expected the PutEvents header '...'; and AssertionError: the valid header reached the dead letter as None.

## Steps to Reproduce
1. Create a rule with a target that cannot be delivered to and a dead-letter queue configured on the target.
2. PutEvents with an X-Ray trace header (once valid, once malformed).
3. ReceiveMessage from the dead-letter queue with AttributeNames including AWSTraceHeader — the attribute is missing.
