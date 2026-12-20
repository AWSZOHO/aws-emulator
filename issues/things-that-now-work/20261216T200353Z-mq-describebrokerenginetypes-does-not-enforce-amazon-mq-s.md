Issue-Source: trace-sweep-divergence
Issue-Trace: describe-broker-engine-types-refuses-max-results-outside-5-to-100
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: describe-broker-engine-types-refuses-max-results-outside-5-to-100
Issue-Shape-Id: com.amazonaws.mq#mq
Issue-Key: mq|DescribeBrokerEngineTypes|4xx->4xx|$.message
Issue-Key: mq|DescribeBrokerEngineTypes|4xx->2xx|$.errorAttribute
Issue-Key: mq|DescribeBrokerEngineTypes|4xx->2xx|$.message
Issue-Key: mq|DescribeBrokerEngineTypes|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: mq|DescribeBrokerEngineTypes|4xx->2xx|status
Issue-Finder-Service: com.amazonaws.mq#mq
Issue-Trace-Services: com.amazonaws.mq#mq
Issue-Commit: 6d4c35c43d6f71f4dc2645834fc26d3fd9836e27

# mq DescribeBrokerEngineTypes does not enforce Amazon MQ's 5..100 maxResults window

> _Note: this issue was identified against the code base at commit `6d4c35c43d6f71f4dc2645834fc26d3fd9836e27`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeBrokerEngineTypes

## Description
TWO causes in DescribeBrokerEngineTypes' maxResults validation: the emulator enforces a 1..100 window with its own wording instead of Amazon MQ's 5..100 window and BadRequestException payload. Both are the same fault (one bounds check and one message template shared by the floor and the ceiling) and both must be fixed before closing. Model references are to services/service-com-amazonaws-mq-mq/smithy-model/com-amazonaws-mq-mq.json. Amazon MQ's BadRequestException is modelled with members message (jsonName "message") and errorAttribute (jsonName "errorAttribute") plus the x-amzn-errortype header naming the shape, so the text and the attribute are part of the contract, not cosmetic.

Cause 1 of 2: the maxResults-too-large refusal carries the emulator's own wording and advertises the wrong valid window (fixture describe-broker-engine-types-refuses-max-results-outside-5-to-100, step task#1).
AWS: Smithy models DescribeBrokerEngineTypes as GET /v1/broker-engine-types with MaxResults (httpQuery maxResults, @range min 1 max 100) and error BadRequestException (400); the output's own MaxResults targets __integerMin5Max100 (@range 5..100), i.e. the service's effective paging window is tighter than the input range. Recorded behavior for the text: 400 BadRequestException, errorAttribute "maxResults", message "Max results value [101] must be between [5] and [100]." Fixed text: "Max results value [" + <the rejected value from the request> + "] must be between [5] and [100]." — only the bracketed rejected value varies with the request; the bounds [5] and [100] are the service's constants.
Emulator: right status (400) and right errorAttribute, but message "maxResults must be between 1 and 100, got 101" — different wording, a different value/limit ordering, and it advertises a floor of 1 rather than 5.
Why: a client that surfaces or matches the service message gets text no AWS SDK or console would ever produce, and the advertised window is wrong — a client that retries with the advertised minimum (1) is then refused by AWS.
Fix: DescribeBrokerEngineTypes' validation error serializer — one shared message template for both bounds, emitting the AWS text above.

Cause 2 of 2: a maxResults BELOW the floor of 5 is ACCEPTED and answered 200 instead of being refused (fixture describe-broker-engine-types-refuses-max-results-outside-5-to-100, step task#2; cluster also covers task#3).
AWS: as Cause 1 — the recording shows Amazon MQ enforces the 5..100 window on the way in, so maxResults=4 is refused with 400 BadRequestException, errorAttribute "maxResults", message "Max results value [4] must be between [5] and [100]." (same template as Cause 1, with the request's value in the brackets), and the x-amzn-errortype header naming BadRequestException.
Emulator: answers 200 with an engine-type listing. Replay: status expected 400, got 200; $.message, $.errorAttribute and the x-amzn-errortype header all absent.
Why: a client probing the paging floor, or a test asserting the rejection, succeeds against the emulator and fails against AWS; pagination code calibrated on the emulator issues page sizes AWS will not serve, and a caller never learns the real floor.
Fix: DescribeBrokerEngineTypes' input validation — reject maxResults outside 5..100 before serving the catalog, emitting BadRequestException with the message/errorAttribute above.

Neither cluster is owned: the replay reported owned_by empty and stub_path empty for both. The open issue 20261103T045546Z-mq-refuses-invalid-requests-with-the-wrong-status.md carries the SAME fault for ListBrokers (whose recorded wording is a different template, "Invalid max results value [N]. Number of broker instances should be between [5] and [100].") and for CreateBroker/DescribeBroker/UpdateConfiguration/DescribeConfigurationRevision — it does not name DescribeBrokerEngineTypes and does not cover these two steps. 20261029T174752Z-mq-createconfiguration-stub.md and 20261125T201324Z-mq-describebroker-serves-brokerinstance-endpoints-that-do-not.md are unrelated operations.

## Evidence
Replay summary: trace_set simparity-wire-aws-v1, emulator_up true, 16 fixtures replayed, 82 steps, 62 passed, 20 mismatched, score 75.6%, 10 divergence clusters.

Cause 1 — describe-broker-engine-types-refuses-max-results-outside-5-to-100#task#1, DescribeBrokerEngineTypes, expected 400 / actual 400:
  $.message: value_mismatch (expected 'Max results value [101] must be between [5] and [100].', got 'maxResults must be between 1 and 100, got 101')
  Fixed text: 'Max results value [' ... '] must be between [5] and [100].'; the bracketed value is the maxResults the request sent (101 here), the bounds are service constants.

Cause 2 — describe-broker-engine-types-refuses-max-results-outside-5-to-100#task#2, DescribeBrokerEngineTypes, expected 400 / actual 200 (cluster of 2: task#2, task#3):
  status: expected 400, got 200
  $.message: missing (expected 'Max results value [4] must be between [5] and [100].', got None)
  $.errorAttribute: missing (expected 'maxResults', got None)
  $headers.x-amzn-errortype: missing (expected the BadRequestException shape name, got None)

Smithy (services/service-com-amazonaws-mq-mq/smithy-model/com-amazonaws-mq-mq.json): DescribeBrokerEngineTypes GET /v1/broker-engine-types; input MaxResults httpQuery maxResults @range 1..100; output MaxResults -> __integerMin5Max100 @range 5..100; errors BadRequestException (400), ForbiddenException (403), InternalServerErrorException (500).

## Steps to Reproduce
1. git clone the repo, boot the emulator built from that checkout, and replay the wire corpus (trace set simparity-wire-aws-v1).
2. Cause 1 — fixture describe-broker-engine-types-refuses-max-results-outside-5-to-100 step task#1: GET /v1/broker-engine-types?maxResults=101. The status (400) and errorAttribute (maxResults) are right; compare the message against 'Max results value [101] must be between [5] and [100].' — the emulator emits 'maxResults must be between 1 and 100, got 101'.
3. Cause 2 — same fixture step task#2 (and task#3): GET /v1/broker-engine-types?maxResults=4. Expect 400 BadRequestException with errorAttribute 'maxResults', message 'Max results value [4] must be between [5] and [100].' and the x-amzn-errortype header; the emulator returns 200 with an engine-type listing and no error payload.
4. Re-replay both steps of that fixture after the fix: the floor and the ceiling must both refuse with the one shared message template.
