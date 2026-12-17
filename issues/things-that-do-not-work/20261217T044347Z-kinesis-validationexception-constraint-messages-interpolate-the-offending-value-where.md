Issue-Source: trace-sweep-divergence
Issue-Trace: create-queue-visibility-timeout-range-bounds
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: create-queue-visibility-timeout-range-bounds kinesis-create-queue-stream-configuration-list-takes-exactly-one-stream kinesis-delete-queue-arn-one-past-2048-characters-refused kinesis-delete-queue-arn-outside-its-pattern-refused kinesis-describe-queue-arn-one-past-2048-characters-refused kinesis-describe-queue-arn-outside-its-pattern-refused kinesis-list-channels-max-results-past-10000-refused kinesis-list-queues-max-results-past-its-maximum-refused list-queues-max-results-range-bounds kinesis-record-distribution-strategy-arn-pattern-edge update-record-distribution-strategy-stream-id-length-bounds kinesis-update-queue-arn-breaking-its-pattern-refused kinesis-update-queue-arn-past-its-maximum-length-refused
Issue-Shape-Id: com.amazonaws.kinesis#Kinesis_20131202
Issue-Key: kinesis|CreateQueue|4xx->4xx|$.message
Issue-Key: kinesis|DeleteQueue|4xx->4xx|$.message
Issue-Key: kinesis|DescribeQueue|4xx->4xx|$.message
Issue-Key: kinesis|ListChannels|4xx->4xx|$.message
Issue-Key: kinesis|ListQueues|4xx->4xx|$.message
Issue-Key: kinesis|UpdateStreamRecordDistributionStrategy|4xx->4xx|$.message
Issue-Key: kinesis|UpdateQueue|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.kinesis#Kinesis_20131202
Issue-Trace-Services: com.amazonaws.kinesis#Kinesis_20131202
Issue-Commit: 30130524703634cb56c1992e655db1ce8d01cd00

# ValidationException constraint messages interpolate the offending value where AWS omits it

> _Note: this issue was identified against the code base at commit `30130524703634cb56c1992e655db1ce8d01cd00`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeQueue

## Description
This issue bundles 7 net-new root causes, all in the ONE component that serialises Smithy constraint violations into a ValidationException message for Kinesis. In all seven the HTTP status (400) and the error code (ValidationException) are correct; what diverges is the message's leading clause. AWS renders it as
    1 validation error detected: Value at '<member-path>' failed to satisfy constraint: <constraint sentence>
while the emulator renders
    1 validation error detected: Value '<the offending value>' at '<member-path>' failed to satisfy constraint: <constraint sentence>
i.e. the emulator interpolates the rejected value into the message where AWS suppresses it.

AWS (common): recorded behavior only — the model declares no message text for ValidationException (smithy_query query=shape shape=ValidationException: a single `message` member, doc "The request failed validation...The error message describes the specific reason."). Across all seven recordings the fixed text is "1 validation error detected: Value at '" + <member-path> + "' failed to satisfy constraint: " + <constraint sentence>, with the member path and the constraint sentence as the only variable parts, and the constraint sentence itself derived from the model's own trait ("Member must have length less than or equal to <max>", "Member must have value less than or equal to <max>", "Member must satisfy regular expression pattern: <pattern>"). The suppression is uniform: it holds for a 2049-character ARN, for an out-of-range small integer, and for a short off-pattern string alike, so it is not a length cut-off.

Emulator (common): the same status, the same code, the same member path and the same constraint sentence, but with "Value '<value>' at" in place of "Value at" — the rejected value is echoed verbatim.

Why (common): the message is part of the error contract. A client or harness that matches AWS's refusal text never matches the emulator's, and for a member such as queueARN the emulator echoes a 2 KiB caller-supplied blob into user-visible error text (and into any log that records it) that AWS deliberately keeps out, which both bloats the response and re-surfaces caller input the service chose not to reflect.

Fix (common): the constraint-violation message builder in the Kinesis request-validation layer — it must emit the "Value at '<path>'" prefix and must not interpolate the member's value. This is one shared serializer; each cause below is a distinct operation/member reaching it, and each is listed separately so that all seven are re-replayed after the fix.

Cause 1 of 7: CreateQueue, QueueAttributes.visibilityTimeoutSeconds past its @range maximum.
  AWS:      400 ValidationException, "1 validation error detected: Value at 'queueAttributes.visibilityTimeoutSeconds' failed to satisfy constraint: Member must have value less than or equal to 43200" (43200 from VisibilityTimeoutSeconds' @range max).
  Emulator: "...Value '43201' at 'queueAttributes.visibilityTimeoutSeconds'..." — 43201 is this recording's request value.
  Traces:   create-queue-visibility-timeout-range-bounds#task#3 (cluster of 4).

Cause 2 of 7: DeleteQueue, queueARN one character past its @length maximum.
  AWS:      "1 validation error detected: Value at 'queueARN' failed to satisfy constraint: Member must have length less than or equal to 2048" (2048 from QueueARN's @length max).
  Emulator: the same sentence with the full 2049-character ARN interpolated after "Value ".
  Traces:   kinesis-delete-queue-arn-one-past-2048-characters-refused#task#1 (cluster of 7).

Cause 3 of 7: DescribeQueue, queueARN one character past its @length maximum.
  AWS:      "1 validation error detected: Value at 'queueARN' failed to satisfy constraint: Member must have length less than or equal to 2048".
  Emulator: same, with the oversized ARN interpolated.
  Traces:   kinesis-describe-queue-arn-one-past-2048-characters-refused#task#1 (cluster of 7).

Cause 4 of 7: ListChannels, maxResults past its @range maximum.
  AWS:      "1 validation error detected: Value at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 10000".
  Emulator: "...Value '10001' at 'maxResults'...".
  Traces:   kinesis-list-channels-max-results-past-10000-refused#task#4 (cluster of 1).

Cause 5 of 7: ListQueues, MaxResults past its @range maximum (ListQueuesInputLimit, @range 1..10000).
  AWS:      "1 validation error detected: Value at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 10000".
  Emulator: "...Value '10001' at 'maxResults'...".
  Traces:   kinesis-list-queues-max-results-past-its-maximum-refused#task#5 (cluster of 3).

Cause 6 of 7: UpdateStreamRecordDistributionStrategy, streamARN off its @pattern.
  AWS:      "1 validation error detected: Value at 'streamARN' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:aws.*:kinesis:.*:\\d{12}:stream/\\S+" (the pattern is StreamARN's own).
  Emulator: the same sentence with the off-pattern ARN interpolated after "Value ".
  Traces:   kinesis-record-distribution-strategy-arn-pattern-edge#task#3 (cluster of 2).

Cause 7 of 7: UpdateQueue, queueARN off its @pattern.
  AWS:      "1 validation error detected: Value at 'queueARN' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:aws.*:kinesis:.*:\\d{12}:queue/\\S+".
  Emulator: the same with the off-pattern queue ARN interpolated.
  Traces:   kinesis-update-queue-arn-breaking-its-pattern-refused#task#5 (cluster of 2).

No open issue carries these replay keys. The nearest open kinesis issues (20261103T071946Z-kinesis-4-net-new-root-causes-listchannels-misclassifies.md, 20261204T054031Z-kinesis-2-net-new-causes-the-over-50.md) concern operation-level error classification, not the shared constraint-message prefix.

## Evidence
Replay of trace set simparity-wire-aws-v1 (134 fixtures, 1061 steps, 937 passed, 124 mismatched, 88.3%). All seven clusters: verdict mismatch, expected_status 400 / actual_status 400, sole diverging key $.message.

Cause 1 — create-queue-visibility-timeout-range-bounds#task#3, key service=kinesis|CreateQueue|status=400->400|keys=$.message:
  expected "1 validation error detected: Value at 'queueAttributes.visibilityTimeoutSeconds' failed to satisfy constraint: Member must have value less than or equal to 43200"
  got      "1 validation error detected: Value '43201' at 'queueAttributes.visibilityTimeoutSeconds' failed to satisfy constraint: Member must have value less than or equal to 43200"
  3 further members: create-queue-visibility-timeout-range-bounds#task#4, kinesis-create-queue-stream-configuration-list-takes-exactly-one-stream#task#5, #task#6.

Cause 2 — kinesis-delete-queue-arn-one-past-2048-characters-refused#task#1, key service=kinesis|DeleteQueue|status=400->400|keys=$.message:
  expected "1 validation error detected: Value at 'queueARN' failed to satisfy constraint: Member must have length less than or equal to 2048"
  got      "1 validation error detected: Value 'arn:aws:kinesis:us-east-1:000000000000:queue/nnnn...<2049 chars>' at 'queueARN' failed to satisfy constraint: Member must have length less than or equal to 2048"
  6 further members (kinesis-delete-queue-arn-outside-its-pattern-refused#task#5..#task#10).

Cause 3 — kinesis-describe-queue-arn-one-past-2048-characters-refused#task#1, key service=kinesis|DescribeQueue|status=400->400|keys=$.message: identical expected/actual shape on queueARN; 6 further members (kinesis-describe-queue-arn-outside-its-pattern-refused#task#5..#task#10).

Cause 4 — kinesis-list-channels-max-results-past-10000-refused#task#4, key service=kinesis|ListChannels|status=400->400|keys=$.message:
  expected "1 validation error detected: Value at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 10000"
  got      "1 validation error detected: Value '10001' at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 10000"

Cause 5 — kinesis-list-queues-max-results-past-its-maximum-refused#task#5, key service=kinesis|ListQueues|status=400->400|keys=$.message: the same expected/actual pair; 2 further members (list-queues-max-results-range-bounds#task#7, #task#8).

Cause 6 — kinesis-record-distribution-strategy-arn-pattern-edge#task#3, key service=kinesis|UpdateStreamRecordDistributionStrategy|status=400->400|keys=$.message:
  expected "1 validation error detected: Value at 'streamARN' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:aws.*:kinesis:.*:\\d{12}:stream/\\S+"
  got      "1 validation error detected: Value 'arn:aws:kinesis:us-west-2:000000000000:stream/sim2real-probe-kin-rds-b60993d0 x' at 'streamARN' failed to satisfy ... (same pattern)"
  1 further member (update-record-distribution-strategy-stream-id-length-bounds#task#1).

Cause 7 — kinesis-update-queue-arn-breaking-its-pattern-refused#task#5, key service=kinesis|UpdateQueue|status=400->400|keys=$.message:
  expected "1 validation error detected: Value at 'queueARN' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:aws.*:kinesis:.*:\\d{12}:queue/\\S+"
  got      "1 validation error detected: Value 'arn:aws:kinesis:us-west-2:000000000000:queue/7ce5369c3ca3f91b4a3f107107a86f7b renamed' at 'queueARN' failed to satisfy ... (same pattern)"
  1 further member (kinesis-update-queue-arn-past-its-maximum-length-refused#task#5).

The concrete values ('43201', '10001', the generated ARNs and their trailing-space variants) are this corpus's request values and are NOT part of the requirement; the requirement is that AWS omits them and emits "Value at '<path>'".

Model evidence: smithy_query query=operation operation=CreateQueue,DeleteQueue,ListQueues,ListShards — QueueARN @length 1..2048, pattern ^arn:aws.*:kinesis:.*:\\d{12}:queue/\\S+$; ListQueues.MaxResults targets ListQueuesInputLimit @range 1..10000; ValidationException is a modelled client error (httpError 400, defaulted) of CreateQueue/DeleteQueue/ListQueues. smithy_query query=shape shape=ValidationException — single `message` member, no modelled text.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (trace set simparity-wire-aws-v1).
2. Cause 1: CreateQueue with QueueAttributes.VisibilityTimeoutSeconds = 43201. Expect "1 validation error detected: Value at 'queueAttributes.visibilityTimeoutSeconds' failed to satisfy constraint: Member must have value less than or equal to 43200"; observe the same with "Value '43201' at".
3. Causes 2-3: DeleteQueue and DescribeQueue with a QueueARN 2049 characters long. Expect "Value at 'queueARN' ... length less than or equal to 2048"; observe the whole ARN echoed into the message.
4. Causes 4-5: ListChannels and ListQueues with MaxResults = 10001. Expect "Value at 'maxResults' ... value less than or equal to 10000".
5. Causes 6-7: UpdateStreamRecordDistributionStrategy with a StreamARN containing a space, and UpdateQueue with a QueueARN containing a space. Expect "Value at 'streamARN'/'queueARN' ... must satisfy regular expression pattern: ..." with no value echoed.
6. Equivalently replay fixtures create-queue-visibility-timeout-range-bounds (task#3), kinesis-delete-queue-arn-one-past-2048-characters-refused (task#1), kinesis-describe-queue-arn-one-past-2048-characters-refused (task#1), kinesis-list-channels-max-results-past-10000-refused (task#4), kinesis-list-queues-max-results-past-its-maximum-refused (task#5), kinesis-record-distribution-strategy-arn-pattern-edge (task#3) and kinesis-update-queue-arn-breaking-its-pattern-refused (task#5).
