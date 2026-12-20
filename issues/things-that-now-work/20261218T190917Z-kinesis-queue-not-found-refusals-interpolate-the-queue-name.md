Issue-Source: trace-sweep-divergence
Issue-Trace: acknowledge-dead-letter-queue-records-unknown-queue-not-found
Issue-Step: task#6
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: acknowledge-dead-letter-queue-records-unknown-queue-not-found kinesis-dead-letter-visibility-update-on-an-unknown-queue-not-found kinesis-dead-letter-visibility-update-queue-arn-with-invalid-name-refused kinesis-update-dead-letter-visibility-queue-arn-and-entry-count-edges kinesis-queue-visibility-and-attribute-updates-on-an-empty-queue kinesis-receive-queue-records-queue-arn-past-its-maximum-length-refused kinesis-receive-queue-records-queue-arn-pattern-refused kinesis-update-queue-records-visibility-on-a-queue-that-never-existed-not-found kinesis-update-queue-records-visibility-queue-arn-pattern-refused
Issue-Shape-Id: com.amazonaws.kinesis#Kinesis_20131202
Issue-Key: kinesis|AcknowledgeDeadLetterQueueRecords|4xx->4xx|$.message
Issue-Key: kinesis|UpdateDeadLetterQueueRecordsVisibility|4xx->4xx|$.message
Issue-Key: kinesis|ReceiveQueueRecords|4xx->4xx|$.message
Issue-Key: kinesis|UpdateQueueRecordsVisibility|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.kinesis#Kinesis_20131202
Issue-Trace-Services: com.amazonaws.kinesis#Kinesis_20131202
Issue-Commit: 3e83ecc48bf99f0c4e40a9ef9a07d3c33f51d801

# Queue not-found refusals interpolate the queue name and account id instead of AWS's fixed sentence

> _Note: this issue was identified against the code base at commit `3e83ecc48bf99f0c4e40a9ef9a07d3c33f51d801`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AcknowledgeDeadLetterQueueRecords

## Description
This issue bundles 4 net-new root causes, one per queue operation, that share a single fault: when the QueueARN names a queue that genuinely does not exist (never created, or deleted), the emulator answers the right error class and the right status but replaces AWS's fixed not-found sentence with its own stream-style prose, into which it interpolates the queue-name segment of the caller's ARN and the ambient account id.

Shared model evidence (smithy_query query=operation operation=AcknowledgeDeadLetterQueueRecords,UpdateDeadLetterQueueRecordsVisibility,ReceiveQueueRecords,UpdateQueueRecordsVisibility, model_path services/service-com-amazonaws-kinesis-kinesis-20131202/smithy-model/com-amazonaws-kinesis-kinesis-20131202.json): all four operations take a required QueueARN (@length 1..2048, @pattern ^arn:aws.*:kinesis:.*:\d{12}:queue/\S+$) and all four model ResourceNotFoundException (errorKind client, httpError 400 defaulted). smithy_query query=shape shape=ResourceNotFoundException gives only a `message` member targeting ErrorMessage, so the message text itself is recorded behavior only.

Shared AWS behavior: HTTP 400, __type "ResourceNotFoundException", message exactly "The specified queue does not exist." — the whole message is FIXED text with NO variable part: AWS deliberately echoes neither the queue name nor the account id back.

Shared emulator behavior: HTTP 400, __type "ResourceNotFoundException" (correct), message "Queue <queue-name-from-the-ARN> under account <account-id> not found." — the stream-style wording, with the ARN's trailing name segment and the emulator's ambient account id interpolated.

Why (common): the status and code are right, so a client branching on the code is fine, but a client or harness that matches AWS's sentence never matches, and anything that parses the message for a resource identifier reads a name/account pair AWS never emits. The leak also exposes the emulator's ambient account id on a path where AWS keeps the answer opaque.

Fix (common): the not-found refusal in the shared queue-lookup helper the queue handlers call before touching state — it must emit the fixed sentence rather than formatting the parsed name and account into the stream not-found template. The four handlers below all route through it.

Note on existing issues: 20261217T031006Z-kinesis-queues-7-causes-in-the-queue-dead.md (behavioral corpus) names this same wording under its Cause 2, but only for AcknowledgeQueueRecords, and it carries NO wire fixture/step binding, so none of the four clusters below is covered or replayable from it. 20261217T044347Z-kinesis-malformed-queue-arns-that-satisfy-their-constraints-are.md covers the opposite case — a well-formed-looking ARN that is NOT a valid queue ARN and must be refused on its form before any lookup — not a lookup that correctly misses.

Cause 1 of 4: AcknowledgeDeadLetterQueueRecords against a queue that does not exist.
  AWS:      400, __type 'ResourceNotFoundException', message 'The specified queue does not exist.' (entirely fixed text).
  Emulator: 400, __type 'ResourceNotFoundException', message 'Queue <name> under account <account-id> not found.'
  Why:      as above — the code matches, the sentence does not.
  Fix:      the queue-lookup miss branch reached from the AcknowledgeDeadLetterQueueRecords handler.
  Traces:   acknowledge-dead-letter-queue-records-unknown-queue-not-found#task#6.

Cause 2 of 4: UpdateDeadLetterQueueRecordsVisibility against a queue that does not exist.
  AWS:      400, 'ResourceNotFoundException', 'The specified queue does not exist.'
  Emulator: 400, 'ResourceNotFoundException', 'Queue <name> under account <account-id> not found.'
  Why:      same; this is the pre-batch queue check, so it precedes any per-entry reporting.
  Fix:      the same shared lookup helper, as called by the UpdateDeadLetterQueueRecordsVisibility handler.
  Traces:   kinesis-dead-letter-visibility-update-on-an-unknown-queue-not-found#task#6 (cluster of 3: also kinesis-dead-letter-visibility-update-queue-arn-with-invalid-name-refused#task#6, kinesis-update-dead-letter-visibility-queue-arn-and-entry-count-edges#task#8).

Cause 3 of 4: ReceiveQueueRecords against a queue that does not exist.
  AWS:      400, 'ResourceNotFoundException', 'The specified queue does not exist.'
  Emulator: 400, 'ResourceNotFoundException', 'Queue <name> under account <account-id> not found.'
  Why:      same; a polling consumer logs an identifier-bearing sentence AWS does not produce.
  Fix:      the same shared lookup helper, as called by the ReceiveQueueRecords handler.
  Traces:   kinesis-queue-visibility-and-attribute-updates-on-an-empty-queue#task#14 (cluster of 4: also kinesis-receive-queue-records-queue-arn-past-its-maximum-length-refused#task#5 and #task#6, kinesis-receive-queue-records-queue-arn-pattern-refused#task#6).

Cause 4 of 4: UpdateQueueRecordsVisibility against a queue that never existed.
  AWS:      400, 'ResourceNotFoundException', 'The specified queue does not exist.'
  Emulator: 400, 'ResourceNotFoundException', 'Queue <name> under account <account-id> not found.'
  Why:      same.
  Fix:      the same shared lookup helper, as called by the UpdateQueueRecordsVisibility handler.
  Traces:   kinesis-update-queue-records-visibility-on-a-queue-that-never-existed-not-found#task#1 (cluster of 2: also kinesis-update-queue-records-visibility-queue-arn-pattern-refused#task#6).

## Evidence
Replay of trace set simparity-wire-aws-v1 (134 fixtures, 1061 steps, 965 passed, 96 mismatched, score 91.0%). All four clusters: verdict mismatch, expected_status 400, actual_status 400 — only $.message diverges, so the HTTP status and the __type are already correct and the message is the whole finding.

Cause 1 — acknowledge-dead-letter-queue-records-unknown-queue-not-found#task#6, divergence_key service=kinesis|AcknowledgeDeadLetterQueueRecords|status=400->400|keys=$.message:
  $.message expected 'The specified queue does not exist.'
            got      'Queue qf5620afa13faf6e5c02e under account 000000000000 not found.'

Cause 2 — kinesis-dead-letter-visibility-update-on-an-unknown-queue-not-found#task#6, divergence_key service=kinesis|UpdateDeadLetterQueueRecordsVisibility|status=400->400|keys=$.message:
  $.message expected 'The specified queue does not exist.'
            got      'Queue q01e9662076b0c686486535d89 under account 000000000000 not found.'
  2 further members: kinesis-dead-letter-visibility-update-queue-arn-with-invalid-name-refused#task#6, kinesis-update-dead-letter-visibility-queue-arn-and-entry-count-edges#task#8.

Cause 3 — kinesis-queue-visibility-and-attribute-updates-on-an-empty-queue#task#14, divergence_key service=kinesis|ReceiveQueueRecords|status=400->400|keys=$.message:
  $.message expected 'The specified queue does not exist.'
            got      'Queue 031308b91aed4e95d48c7f8128f8e3e0 under account 000000000000 not found.'
  3 further members: kinesis-receive-queue-records-queue-arn-past-its-maximum-length-refused#task#5, #task#6, kinesis-receive-queue-records-queue-arn-pattern-refused#task#6.

Cause 4 — kinesis-update-queue-records-visibility-on-a-queue-that-never-existed-not-found#task#1, divergence_key service=kinesis|UpdateQueueRecordsVisibility|status=400->400|keys=$.message:
  $.message expected 'The specified queue does not exist.'
            got      'Queue sim2realabsent8931073e under account 000000000000 not found.'
  1 further member: kinesis-update-queue-records-visibility-queue-arn-pattern-refused#task#6.

The interpolated names ('qf5620afa13faf6e5c02e', 'q01e9662076b0c686486535d89', '031308b91aed4e95d48c7f8128f8e3e0', 'sim2realabsent8931073e') and the account id 000000000000 are this environment's per-run values and are NOT the requirement; the requirement is that AWS emits none of them and answers the fixed sentence 'The specified queue does not exist.'

Model evidence: smithy_query query=operation operation=AcknowledgeDeadLetterQueueRecords,UpdateDeadLetterQueueRecordsVisibility,ReceiveQueueRecords,UpdateQueueRecordsVisibility (model_path services/service-com-amazonaws-kinesis-kinesis-20131202/smithy-model/com-amazonaws-kinesis-kinesis-20131202.json) — required QueueARN @length 1..2048 @pattern ^arn:aws.*:kinesis:.*:\d{12}:queue/\S+$ on all four; ResourceNotFoundException modelled on all four with httpError 400 (defaulted). smithy_query query=shape shape=ResourceNotFoundException — doc 'The requested resource could not be found. The stream might not be specified correctly.', single `message` member.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (trace set simparity-wire-aws-v1).
2. Cause 1: call AcknowledgeDeadLetterQueueRecords with a well-formed QueueARN for a queue that was never created (or was deleted). Expect HTTP 400, __type 'ResourceNotFoundException', message exactly 'The specified queue does not exist.'; observe the same status/code with 'Queue <name> under account <account-id> not found.'
3. Cause 2: same with UpdateDeadLetterQueueRecordsVisibility (one entry, any receipt handle).
4. Cause 3: same with ReceiveQueueRecords.
5. Cause 4: same with UpdateQueueRecordsVisibility.
6. Equivalently replay fixtures acknowledge-dead-letter-queue-records-unknown-queue-not-found (task#6), kinesis-dead-letter-visibility-update-on-an-unknown-queue-not-found (task#6), kinesis-queue-visibility-and-attribute-updates-on-an-empty-queue (task#14) and kinesis-update-queue-records-visibility-on-a-queue-that-never-existed-not-found (task#1), and assert $.message equals 'The specified queue does not exist.' in each.
