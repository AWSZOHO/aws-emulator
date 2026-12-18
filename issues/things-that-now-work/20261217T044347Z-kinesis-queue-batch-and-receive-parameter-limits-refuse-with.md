Issue-Source: trace-sweep-divergence
Issue-Trace: acknowledge-dead-letter-queue-records-entry-bounds-refused
Issue-Step: task#6
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: acknowledge-dead-letter-queue-records-entry-bounds-refused acknowledge-dead-letter-queue-records-entry-count-bound acknowledge-dead-letter-records-entry-count-bounds acknowledge-dead-letter-records-receipt-handle-length-bounds acknowledge-queue-records-entry-count-outside-one-to-ten-refused dead-letter-visibility-entry-count-bounds kinesis-dead-letter-visibility-queue-arn-off-pattern-refused kinesis-dead-letter-visibility-update-queue-arn-with-invalid-name-refused kinesis-update-dead-letter-visibility-queue-arn-and-entry-count-edges kinesis-update-queue-records-visibility-entry-count-above-ten-refused kinesis-update-queue-records-visibility-entry-count-outside-one-to-ten-refused kinesis-update-queue-records-visibility-queue-arn-pattern-refused kinesis-receive-queue-records-arguments-past-their-maximum-refused kinesis-receive-queue-records-queue-arn-past-its-maximum-length-refused kinesis-receive-queue-records-queue-arn-pattern-refused
Issue-Shape-Id: com.amazonaws.kinesis#Kinesis_20131202
Issue-Key: kinesis|AcknowledgeDeadLetterQueueRecords|4xx->4xx|$.__type
Issue-Key: kinesis|AcknowledgeDeadLetterQueueRecords|4xx->4xx|$.message
Issue-Key: kinesis|AcknowledgeQueueRecords|4xx->4xx|$.__type
Issue-Key: kinesis|AcknowledgeQueueRecords|4xx->4xx|$.message
Issue-Key: kinesis|UpdateDeadLetterQueueRecordsVisibility|4xx->4xx|$.__type
Issue-Key: kinesis|UpdateDeadLetterQueueRecordsVisibility|4xx->4xx|$.message
Issue-Key: kinesis|UpdateQueueRecordsVisibility|4xx->4xx|$.__type
Issue-Key: kinesis|UpdateQueueRecordsVisibility|4xx->4xx|$.message
Issue-Key: kinesis|ReceiveQueueRecords|4xx->4xx|$.__type
Issue-Key: kinesis|ReceiveQueueRecords|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.kinesis#Kinesis_20131202
Issue-Trace-Services: com.amazonaws.kinesis#Kinesis_20131202
Issue-Commit: 30130524703634cb56c1992e655db1ce8d01cd00

# Queue batch and receive parameter limits refuse with ValidationException instead of the modelled InvalidArgumentException

> _Note: this issue was identified against the code base at commit `30130524703634cb56c1992e655db1ce8d01cd00`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AcknowledgeDeadLetterQueueRecords

## Description
This issue bundles 5 net-new root causes, all in the input validation of the Kinesis queue APIs. Each of them refuses an over-limit request with the generic Smithy constraint error (__type "ValidationException" plus a "1 validation error detected: Value '<the whole value>' at '<path>' failed to satisfy constraint: ..." message) where AWS refuses with the operation's own modelled error, __type "InvalidArgumentException", and a short human sentence. The status (400) is right in all five; the error CODE and the MESSAGE are both wrong.

Decisive model evidence (smithy_query, model_path services/service-com-amazonaws-kinesis-kinesis-20131202/smithy-model/com-amazonaws-kinesis-kinesis-20131202.json): the four batch operations (AcknowledgeQueueRecords, AcknowledgeDeadLetterQueueRecords, UpdateQueueRecordsVisibility, UpdateDeadLetterQueueRecordsVisibility) and ReceiveQueueRecords do NOT model ValidationException at all — their error lists are AccessDeniedException, InternalFailureException, InvalidArgumentException, ResourceNotFoundException, ThrottlingException (ReceiveQueueRecords adds the KMS* family). ValidationException exists in the model but is bound only to other operations (e.g. DeleteQueue, ListQueues, CreateQueue). So the emulator is serving an error shape that is not in these operations' error set — an SDK modelling these operations cannot even deserialize it into a typed exception. InvalidArgumentException's own doc: "A specified parameter exceeds its restrictions, is not supported, or can't be used. For more information, see the returned message." The constraints themselves ARE modelled (Entries @length 1..10; ReceiveQueueRecords.Limit @range 1..10), but AWS surfaces their violation through InvalidArgumentException, not through a Smithy constraint report. The message texts are recorded behavior only.

Why (common): the emulator answers a type the client's model does not contain, so a caller that catches InvalidArgumentException (the only parameter-error type these operations declare) falls through to a generic/unknown-error branch and cannot distinguish an over-limit batch from a throttle or an outage; retry policies keyed on the modelled error set misfire. The message divergence is worse than cosmetic: the emulator's message serialises the ENTIRE request entry list, including every receipt handle, into user-visible error text, where AWS emits a short count sentence.

Fix (common): the request-validation stage for these queue operations — the Entries length check and ReceiveQueueRecords' Limit range check must be moved out of the generic Smithy constraint pass and raised as InvalidArgumentException with AWS's sentence, instead of being reported by the shared constraint-violation serializer.

Cause 1 of 5: AcknowledgeDeadLetterQueueRecords with more than 10 entries.
  AWS:      400, __type "InvalidArgumentException", message "Maximum number of entries per request are 10. You have sent 11." — fixed text "Maximum number of entries per request are " / ". You have sent " / ".", with the limit (10, from the model's Entries @length max) and the count of entries actually sent as the two variable parts.
  Emulator: 400, __type "ValidationException", message "1 validation error detected: Value '[AcknowledgeDeadLetterQueueRecordsRequestEntry(receiptHandle=...), ...]' at 'entries' failed to satisfy constraint: Member must have length less than or equal to 10" — the whole entry list is rendered into the message using Java-style struct toString output.
  Traces:   acknowledge-dead-letter-queue-records-entry-bounds-refused#task#6 (cluster of 8).

Cause 2 of 5: AcknowledgeQueueRecords with more than 10 entries.
  AWS:      400, InvalidArgumentException, "Maximum number of entries per request are 10. You have sent 11."
  Emulator: 400, ValidationException with the same constraint prose, listing every AcknowledgeQueueRecordsRequestEntry.
  Traces:   acknowledge-queue-records-entry-count-outside-one-to-ten-refused#task#6 (cluster of 2).

Cause 3 of 5: UpdateDeadLetterQueueRecordsVisibility with more than 10 entries.
  AWS:      400, InvalidArgumentException, "Maximum number of entries per request are 10. You have sent 11."
  Emulator: 400, ValidationException listing every UpdateDeadLetterQueueRecordsVisibilityRequestEntry with its receiptHandle and visibilityTimeoutSeconds.
  Traces:   dead-letter-visibility-entry-count-bounds#task#5 (cluster of 7).

Cause 4 of 5: UpdateQueueRecordsVisibility with more than 10 entries.
  AWS:      400, InvalidArgumentException, "Maximum number of entries per request are 10. You have sent 11."
  Emulator: 400, ValidationException listing every UpdateQueueRecordsVisibilityRequestEntry.
  Traces:   kinesis-update-queue-records-visibility-entry-count-above-ten-refused#task#6 (cluster of 5).

Cause 5 of 5: ReceiveQueueRecords with Limit above its maximum — a scalar member, so a distinct AWS sentence template.
  AWS:      400, __type "InvalidArgumentException", message "Value 11 for parameter Limit is invalid. Reason: Must be between 1 and 10, if provided." — fixed text "Value " / " for parameter Limit is invalid. Reason: Must be between " / " and " / ", if provided.", with the value sent and the two range bounds (1 and 10, from Limit's @range) as the variable parts. Note the member is named with its API casing (Limit), not the wire key.
  Emulator: 400, __type "ValidationException", message "1 validation error detected: Value '11' at 'limit' failed to satisfy constraint: Member must have value less than or equal to 10" — wrong type, Smithy constraint prose, and the member rendered in lowerCamel wire casing.
  Traces:   kinesis-receive-queue-records-arguments-past-their-maximum-refused#task#5 (cluster of 7).

Related but not covering: 20261217T031006Z-kinesis-queues-7-causes-in-the-queue-dead.md (behavioral corpus) records the same ValidationException-instead-of-per-entry fault for an out-of-range VisibilityTimeoutSeconds, but it carries no wire fixture/step binding and does not cover the Entries-count or ReceiveQueueRecords.Limit refusals; no open issue carries these replay keys.

## Evidence
Replay of trace set simparity-wire-aws-v1 (134 fixtures, 1061 steps, 937 passed, 124 mismatched, 88.3%). All five clusters: verdict mismatch, expected_status 400 / actual_status 400, diverging keys $.__type and $.message.

Cause 1 — acknowledge-dead-letter-queue-records-entry-bounds-refused#task#6, key service=kinesis|AcknowledgeDeadLetterQueueRecords|status=400->400|keys=$.__type,$.message:
  $.__type  expected 'InvalidArgumentException', got 'ValidationException'
  $.message expected 'Maximum number of entries per request are 10. You have sent 11.'
            got "1 validation error detected: Value '[AcknowledgeDeadLetterQueueRecordsRequestEntry(receiptHandle=dead-letter-receipt-a), ... (receiptHandle=dead-letter-receipt-k)]' at 'entries' failed to satisfy constraint: Member must have length less than or equal to 10"
  7 further cluster members: acknowledge-dead-letter-queue-records-entry-bounds-refused#task#7, #task#9, acknowledge-dead-letter-queue-records-entry-count-bound#task#6, acknowledge-dead-letter-records-entry-count-bounds#task#6, #task#7, acknowledge-dead-letter-records-receipt-handle-length-bounds#task#6, #task#7.

Cause 2 — acknowledge-queue-records-entry-count-outside-one-to-ten-refused#task#6, key service=kinesis|AcknowledgeQueueRecords|status=400->400|keys=$.__type,$.message: same expected pair; actual ValidationException with the eleven AcknowledgeQueueRecordsRequestEntry(receiptHandle=ack-handle-00..10) rendered into the message. 1 further member (#task#7).

Cause 3 — dead-letter-visibility-entry-count-bounds#task#5, key service=kinesis|UpdateDeadLetterQueueRecordsVisibility|status=400->400|keys=$.__type,$.message: expected InvalidArgumentException / 'Maximum number of entries per request are 10. You have sent 11.'; got ValidationException with the eleven UpdateDeadLetterQueueRecordsVisibilityRequestEntry(receiptHandle=never-issued-handle-01..11, visibilityTimeoutSeconds=15) in the message. 6 further members.

Cause 4 — kinesis-update-queue-records-visibility-entry-count-above-ten-refused#task#6, key service=kinesis|UpdateQueueRecordsVisibility|status=400->400|keys=$.__type,$.message: expected the same pair; got ValidationException listing UpdateQueueRecordsVisibilityRequestEntry(receiptHandle=unissued-receipt-01..11, visibilityTimeoutSeconds=5). 4 further members.

Cause 5 — kinesis-receive-queue-records-arguments-past-their-maximum-refused#task#5, key service=kinesis|ReceiveQueueRecords|status=400->400|keys=$.__type,$.message:
  $.__type  expected 'InvalidArgumentException', got 'ValidationException'
  $.message expected 'Value 11 for parameter Limit is invalid. Reason: Must be between 1 and 10, if provided.'
            got "1 validation error detected: Value '11' at 'limit' failed to satisfy constraint: Member must have value less than or equal to 10"
  6 further members (kinesis-receive-queue-records-arguments-past-their-maximum-refused#task#6, #task#7, kinesis-receive-queue-records-queue-arn-past-its-maximum-length-refused#task#5, #task#6, kinesis-receive-queue-records-queue-arn-pattern-refused#task#6, #task#7).

The counts (11), the limits (10, 1..10) and the member names (entries/Limit) are the requirement; the receipt-handle strings rendered into the emulator's messages are this corpus's request values.

Model evidence: smithy_query query=operation operation=AcknowledgeQueueRecords,UpdateQueueRecordsVisibility,ReceiveQueueRecords,RestoreDeadLetterQueueRecords,ReceiveDeadLetterQueueRecords — none of these five lists ValidationException among its errors; all list InvalidArgumentException (errorKind client, httpError 400 defaulted). Entries carries @length min 1 max 10; ReceiveQueueRecords.Limit targets ReceiveQueueRecordsInputLimit with @range min 1 max 10.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (trace set simparity-wire-aws-v1).
2. Create a stream and a queue on it, wait ACTIVE.
3. Causes 1-4: call AcknowledgeDeadLetterQueueRecords, AcknowledgeQueueRecords, UpdateDeadLetterQueueRecordsVisibility and UpdateQueueRecordsVisibility each with 11 entries. Expect HTTP 400 __type 'InvalidArgumentException' with message 'Maximum number of entries per request are 10. You have sent 11.'; observe __type 'ValidationException' with the '1 validation error detected: Value '[...]' at 'entries' ...' constraint prose that embeds every entry.
4. Cause 5: call ReceiveQueueRecords with Limit=11. Expect 400 __type 'InvalidArgumentException' with "Value 11 for parameter Limit is invalid. Reason: Must be between 1 and 10, if provided."; observe __type 'ValidationException' with "1 validation error detected: Value '11' at 'limit' failed to satisfy constraint: Member must have value less than or equal to 10".
5. Equivalently replay fixtures acknowledge-dead-letter-queue-records-entry-bounds-refused (task#6), acknowledge-queue-records-entry-count-outside-one-to-ten-refused (task#6), dead-letter-visibility-entry-count-bounds (task#5), kinesis-update-queue-records-visibility-entry-count-above-ten-refused (task#6) and kinesis-receive-queue-records-arguments-past-their-maximum-refused (task#5).
