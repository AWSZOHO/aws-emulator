Issue-Source: trace-sweep-divergence
Issue-Trace: sqs-attribute-refusal-precedence-in-both-key-orders
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: sqs-attribute-refusal-precedence-in-both-key-orders sqs-fifo-high-throughput-mode-attributes-and-pairing-rules sqs-fifo-multi-attribute-refusal-precedence sqs-fifo-refusal-precedence-malformed-values sqs-fifo-refusal-precedence-out-of-range-values sqs-fifo-set-queue-attributes-refusal-precedence-peel sqs-queue-policy-statement-condition-and-principal-limits sqs-set-queue-attributes-multi-attribute-refusal-precedence sqs-set-queue-attributes-refusal-precedence-malformed-values sqs-set-queue-attributes-refusal-precedence-out-of-range-values sqs-set-queue-attributes-refusal-precedence-peel sqs-create-queue-multi-attribute-refusal-precedence sqs-create-queue-refusal-precedence-malformed-values sqs-create-queue-refusal-precedence-out-of-range-values sqs-queue-attribute-refusal-precedence sqs-set-queue-attributes-refusal-order-and-policy-principal-forms
Issue-Shape-Id: com.amazonaws.sqs#AmazonSQS
Issue-Key: sqs|SetQueueAttributes|4xx->4xx|$.message
Issue-Key: sqs|CreateQueue|4xx->4xx|$.message
Issue-Key: sqs|SetQueueAttributes|4xx->4xx|$.__type
Issue-Key: sqs|SetQueueAttributes|4xx->4xx|$headers.x-amzn-query-error
Issue-Key: sqs|CreateQueue|4xx->4xx|$.__type
Issue-Key: sqs|CreateQueue|4xx->4xx|$headers.x-amzn-query-error
Issue-Key: sqs|ReceiveMessage|4xx->4xx|$.__type
Issue-Key: sqs|ReceiveMessage|4xx->4xx|$.message
Issue-Key: sqs|ReceiveMessage|4xx->4xx|$headers.x-amzn-query-error
Issue-Key: sqs|GetQueueAttributes|4xx->4xx|$.message
Issue-Related: 20261127T152653Z-sqs-dispatches-signed-requests-with-origin-or-padded.md
Issue-Finder-Service: com.amazonaws.sqs#AmazonSQS
Issue-Trace-Services: com.amazonaws.sqs#AmazonSQS
Issue-Commit: e4680371faf9cf08582b146c48ee5d1ccf5c9056

# sqs: queue-attribute refusals pick the wrong fault and drop the reason clause (6 causes)

> _Note: this issue was identified against the code base at commit `e4680371faf9cf08582b146c48ee5d1ccf5c9056`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SetQueueAttributes

## Description
Six independent root causes in how the emulator refuses queue attributes. Each must be closed before this issue is submitted. Model evidence cited from services/service-com-amazonaws-sqs-amazonsqs/smithy-model/com-amazonaws-sqs-amazonsqs.json. Together they account for 118 mismatched wire steps, the single largest divergence family in the corpus.

--- Cause 1 of 6: SetQueueAttributes drops the ". Reason: not a supported value." clause from the InvalidAttributeValue message ---
AWS: Smithy: SetQueueAttributes.Attributes is a required QueueAttributeMap keyed by QueueAttributeName, whose enum includes DeduplicationScope and FifoThroughputLimit; the refusal shape InvalidAttributeValue is a client error with httpError 400 and awsQueryError code InvalidAttributeValue (doc: "A queue attribute value is invalid."). Recorded response for an attribute value outside that attribute's permitted set: 400, __type com.amazonaws.sqs#InvalidAttributeValue, header x-amzn-query-error "InvalidAttributeValue;Sender", message "Invalid value for the parameter <AttributeName>. Reason: not a supported value." The fixed text is "Invalid value for the parameter " and ". Reason: not a supported value."; the only variable part is the attribute name copied from the request key. The reason clause is present for every out-of-enum value, not just this attribute.
Emulator: right status, right __type and right query-error header, but the message is truncated to "Invalid value for the parameter <AttributeName>." — the ". Reason: not a supported value." clause is never emitted.
Why: the reason clause is the only thing distinguishing an unsupported-enum-value fault from the other InvalidAttributeValue classes (malformed value, out-of-range value) that share the same code, status and leading sentence. A client or SDK test that branches on the refusal reason cannot tell them apart, and a retry loop that strips an unsupported value cannot confirm why it was rejected.
Fix: the SetQueueAttributes handler's attribute-value validation and its InvalidAttributeValue message formatter — append the reason clause for the not-a-supported-value class.
Traces: sqs-attribute-refusal-precedence-in-both-key-orders#task#3 (representative; 49 steps across sqs-attribute-refusal-precedence-in-both-key-orders, sqs-fifo-high-throughput-mode-attributes-and-pairing-rules, sqs-fifo-multi-attribute-refusal-precedence, sqs-fifo-refusal-precedence-malformed-values and sqs-fifo-refusal-precedence-out-of-range-values).

--- Cause 2 of 6: CreateQueue drops the same reason clause ---
AWS: Smithy: CreateQueue.Attributes is the same QueueAttributeMap and CreateQueue binds the same InvalidAttributeValue error (400, awsQueryError InvalidAttributeValue). Recorded response for an out-of-enum attribute value supplied at creation time is the same template as Cause 1: "Invalid value for the parameter <AttributeName>. Reason: not a supported value."
Emulator: emits "Invalid value for the parameter <AttributeName>." with the reason clause omitted, exactly as in Cause 1 but on the creation path.
Why: same as Cause 1, on the operation most clients hit first — a queue that fails to create gives no machine-readable reason for which class of value fault occurred.
Fix: the CreateQueue handler's attribute validation (or the shared attribute validator both handlers call, if the formatter is shared).
Traces: sqs-attribute-refusal-precedence-in-both-key-orders#task#17 (15 steps, also in sqs-create-queue-multi-attribute-refusal-precedence, sqs-create-queue-refusal-precedence-malformed-values, sqs-create-queue-refusal-precedence-out-of-range-values, sqs-queue-attribute-refusal-precedence, sqs-set-queue-attributes-refusal-order-and-policy-principal-forms).

--- Cause 3 of 6: SetQueueAttributes reports the unknown attribute name when AWS reports the bad attribute value ---
AWS: Smithy binds BOTH InvalidAttributeName (doc "The specified attribute doesn't exist.", 400) and InvalidAttributeValue (400) to SetQueueAttributes. Recorded behavior when ONE request carries both an unknown attribute key and a known attribute with an illegal value: the refusal is the VALUE fault — 400, __type com.amazonaws.sqs#InvalidAttributeValue, x-amzn-query-error "InvalidAttributeValue;Sender", message "Invalid value for the parameter <AttributeName>." naming the known attribute (e.g. ReceiveMessageWaitTimeSeconds). The fixture supplies the two faulty keys in BOTH orders and the recording refuses with the same value fault either way, so AWS's choice is NOT the request's key order.
Emulator: refuses with the NAME fault instead — __type com.amazonaws.sqs#InvalidAttributeName, x-amzn-query-error "InvalidAttributeName;Sender", message "Unknown Attribute <Name>." (fixed text "Unknown Attribute " + the unknown key + ".").
Why: the __type and the query-error code are what a client keys on to decide whether to drop an unsupported attribute (name fault) or fix a value (value fault); being told the wrong class sends the caller to the wrong remediation, and no amount of reordering the request makes the emulator agree with AWS.
Fix: the SetQueueAttributes handler's validation ordering — for this operation the value check on recognised attributes must be evaluated before the unknown-name rejection, independent of map iteration order.
Traces: sqs-attribute-refusal-precedence-in-both-key-orders#task#14 (44 steps, also in sqs-fifo-multi-attribute-refusal-precedence, sqs-fifo-refusal-precedence-malformed-values, sqs-fifo-refusal-precedence-out-of-range-values, sqs-fifo-set-queue-attributes-refusal-precedence-peel, sqs-queue-attribute-refusal-precedence, sqs-set-queue-attributes-multi-attribute-refusal-precedence, sqs-set-queue-attributes-refusal-order-and-policy-principal-forms).

--- Cause 4 of 6: CreateQueue reports the bad attribute value when AWS reports the unknown attribute name ---
AWS: same two errors are bound to CreateQueue. Recorded behavior for a create carrying both an unknown attribute key and a known attribute with an illegal value is the opposite of Cause 3: the NAME fault wins — 400, __type com.amazonaws.sqs#InvalidAttributeName, x-amzn-query-error "InvalidAttributeName;Sender", message "Unknown Attribute <Name>." (fixed text "Unknown Attribute " + the unknown key from the request + ".").
Emulator: refuses with the value fault — __type com.amazonaws.sqs#InvalidAttributeValue, x-amzn-query-error "InvalidAttributeValue;Sender", message "Invalid value for the parameter <AttributeName>." naming the known attribute (e.g. MessageRetentionPeriod).
Why: taken with Cause 3 this shows the emulator applies ONE precedence rule to both operations while AWS applies opposite ones — CreateQueue rejects an unrecognised attribute before validating any value, SetQueueAttributes validates recognised values first (Hypothesis: creation validates the attribute set against the queue type it is about to build, while a set-on-existing-queue validates the values it is about to store). Whichever side of the pair a client is on, it receives the wrong error class.
Fix: the CreateQueue handler's attribute validation ordering — reject unknown attribute names before any value check, and keep that order distinct from SetQueueAttributes' (Cause 3).
Traces: sqs-create-queue-multi-attribute-refusal-precedence#task#5 (9 steps, also in sqs-create-queue-refusal-precedence-malformed-values, sqs-create-queue-refusal-precedence-out-of-range-values, sqs-queue-attribute-refusal-precedence, sqs-set-queue-attributes-refusal-order-and-policy-principal-forms).

--- Cause 5 of 6: ReceiveMessage validates MaxNumberOfMessages before it checks that the queue exists ---
AWS: Smithy: ReceiveMessage.MaxNumberOfMessages is a NullableInteger and QueueDoesNotExist (httpError 400, awsQueryError AWS.SimpleQueueService.NonExistentQueue) is bound to the operation. Recorded behavior for a receive against a queue URL that names no queue AND an out-of-range MaxNumberOfMessages: the queue-existence refusal wins — 400, __type com.amazonaws.sqs#QueueDoesNotExist, x-amzn-query-error "AWS.SimpleQueueService.NonExistentQueue;Sender", message "The specified queue does not exist." (entirely fixed text).
Emulator: answers the parameter refusal instead — __type com.amazon.coral.service#InvalidParameterValueException, x-amzn-query-error "InvalidParameterValue;Sender", message "Value <n> for parameter MaxNumberOfMessages is invalid. Reason: Must be between 1 and 10, if provided."
Why: a caller polling a deleted queue with a stale batch size is told to fix the batch size; it retries with a legal size and only then learns the queue is gone, so a client's queue-recreation path is reached one round trip late, and monitoring that keys on NonExistentQueue never fires.
Fix: the ReceiveMessage handler — resolve and existence-check the queue before validating request parameters.
Traces: sqs-queue-attribute-refusal-precedence#task#14.

--- Cause 6 of 6: GetQueueAttributes validates attribute names before it checks that the queue exists ---
AWS: Smithy binds both InvalidAttributeName (400) and QueueDoesNotExist (400, awsQueryError AWS.SimpleQueueService.NonExistentQueue) to GetQueueAttributes. Recorded behavior for a get against a queue URL that names no queue AND an unknown AttributeNames entry: the existence refusal wins — 400, __type com.amazonaws.sqs#QueueDoesNotExist, x-amzn-query-error "AWS.SimpleQueueService.NonExistentQueue;Sender", message "The specified queue does not exist."
Emulator: answers __type com.amazonaws.sqs#InvalidAttributeName, x-amzn-query-error "InvalidAttributeName;Sender", message "Unknown Attribute <Name>."
Why: same inversion as Cause 5 on the read path — the caller is pointed at its attribute list instead of at the missing queue.
Fix: the GetQueueAttributes handler — existence-check the queue before validating the requested attribute names.
Traces: sqs-queue-attribute-refusal-precedence#task#16.

## Evidence
Wire corpus replay (simparity-wire-aws-v1): 969/1129 steps passed, 159 mismatched, score 85.8%, emulator_up true, bootstrap_signal false. None of the six clusters below carries a stub_path or an owned_by, i.e. none is already filed.

Cause 1 — [mismatch] sqs-attribute-refusal-precedence-in-both-key-orders#task#3, SetQueueAttributes, status 400 -> 400, 49 affected steps:
  $.message: expected 'Invalid value for the parameter DeduplicationScope. Reason: not a supported value.'
                  got 'Invalid value for the parameter DeduplicationScope.'
  (DeduplicationScope is this fixture's attribute; the requirement is the template, with the attribute name taken from the request.)

Cause 2 — [mismatch] sqs-attribute-refusal-precedence-in-both-key-orders#task#17, CreateQueue, status 400 -> 400, 15 affected steps: identical message divergence on the creation path.

Cause 3 — [mismatch] sqs-attribute-refusal-precedence-in-both-key-orders#task#14, SetQueueAttributes, status 400 -> 400, 44 affected steps:
  $.__type: expected 'com.amazonaws.sqs#InvalidAttributeValue', got 'com.amazonaws.sqs#InvalidAttributeName'
  $.message: expected 'Invalid value for the parameter ReceiveMessageWaitTimeSeconds.', got 'Unknown Attribute Bogus.'
  $headers.x-amzn-query-error: expected 'InvalidAttributeValue;Sender', got 'InvalidAttributeName;Sender'
  (The fixture is named "...in-both-key-orders" and both orders recorded the same expected refusal.)

Cause 4 — [mismatch] sqs-create-queue-multi-attribute-refusal-precedence#task#5, CreateQueue, status 400 -> 400, 9 affected steps:
  $.__type: expected 'com.amazonaws.sqs#InvalidAttributeName', got 'com.amazonaws.sqs#InvalidAttributeValue'
  $.message: expected 'Unknown Attribute Quota.', got 'Invalid value for the parameter MessageRetentionPeriod.'
  $headers.x-amzn-query-error: expected 'InvalidAttributeName;Sender', got 'InvalidAttributeValue;Sender'

Cause 5 — [mismatch] sqs-queue-attribute-refusal-precedence#task#14, ReceiveMessage, status 400 -> 400:
  $.__type: expected 'com.amazonaws.sqs#QueueDoesNotExist', got 'com.amazon.coral.service#InvalidParameterValueException'
  $.message: expected 'The specified queue does not exist.', got 'Value 11 for parameter MaxNumberOfMessages is invalid. Reason: Must be between 1 and 10, if provided.'
  $headers.x-amzn-query-error: expected 'AWS.SimpleQueueService.NonExistentQueue;Sender', got 'InvalidParameterValue;Sender'

Cause 6 — [mismatch] sqs-queue-attribute-refusal-precedence#task#16, GetQueueAttributes, status 400 -> 400:
  $.__type: expected 'com.amazonaws.sqs#QueueDoesNotExist', got 'com.amazonaws.sqs#InvalidAttributeName'
  $.message: expected 'The specified queue does not exist.', got 'Unknown Attribute Bogus.'
  $headers.x-amzn-query-error: expected 'AWS.SimpleQueueService.NonExistentQueue;Sender', got 'InvalidAttributeName;Sender'

Attribute names, queue names and the numeric 11 above are this corpus's values; the requirements are the status, __type, x-amzn-query-error code and the message templates with the request's own values interpolated.

## Steps to Reproduce
1. git clone the repo and let the wire harness build and boot the emulator.
2. Replay the wire corpus simparity-wire-aws-v1.
3. Cause 1 — re-replay sqs-attribute-refusal-precedence-in-both-key-orders#task#3: SetQueueAttributes with an out-of-enum value for a recognised attribute (e.g. DeduplicationScope). Expect 400 / com.amazonaws.sqs#InvalidAttributeValue / x-amzn-query-error 'InvalidAttributeValue;Sender' / message 'Invalid value for the parameter <AttributeName>. Reason: not a supported value.'
4. Cause 2 — re-replay sqs-attribute-refusal-precedence-in-both-key-orders#task#17: the same out-of-enum value supplied to CreateQueue; expect the same message template including the reason clause.
5. Cause 3 — re-replay sqs-attribute-refusal-precedence-in-both-key-orders#task#14: SetQueueAttributes with BOTH an unknown attribute key and a recognised attribute carrying an illegal value, in either key order; expect the InvalidAttributeValue refusal naming the recognised attribute in both orders.
6. Cause 4 — re-replay sqs-create-queue-multi-attribute-refusal-precedence#task#5: CreateQueue with the same pair of faults; expect InvalidAttributeName 'Unknown Attribute <Name>.'
7. Cause 5 — re-replay sqs-queue-attribute-refusal-precedence#task#14: ReceiveMessage on a queue URL naming no queue with MaxNumberOfMessages=11; expect QueueDoesNotExist 'The specified queue does not exist.'
8. Cause 6 — re-replay sqs-queue-attribute-refusal-precedence#task#16: GetQueueAttributes on a queue URL naming no queue with an unknown AttributeNames entry; expect QueueDoesNotExist 'The specified queue does not exist.'
