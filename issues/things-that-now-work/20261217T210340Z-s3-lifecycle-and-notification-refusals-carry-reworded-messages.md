Issue-Source: trace-sweep-divergence
Issue-Trace: s3-lifecycle-date-and-day-rules
Issue-Step: task#8
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: s3-lifecycle-date-and-day-rules s3-lifecycle-mixed-forms-against-other-rule-checks s3-lifecycle-transition-order s3-lifecycle-transition-order-2 s3-lifecycle-transition-pairs-and-filter-descriptions s3-lifecycle-mixed-date-and-days s3-lifecycle-newer-noncurrent-and-transition-date-elements s3-lifecycle-transition-order-days-and-dates s3-lifecycle-filters-1 s3-lifecycle-object-size-and-and-filter-bounds s3-lifecycle-object-size-filter-value-bounds s3-lifecycle-minimum-gap-between-storage-classes s3-notification-documents s3-notification-documents-2 s3-notification-ids-and-arn-patterns s3-notification-refusal-order s3-notification-documents-4
Issue-Shape-Id: com.amazonaws.s3#AmazonS3
Issue-Key: s3|PutBucketLifecycleConfiguration|2xx->4xx|$headers.x-amz-transition-default-minimum-object-size
Issue-Key: s3|PutBucketLifecycleConfiguration|2xx->4xx|status
Issue-Key: s3|GetBucketLifecycleConfiguration|2xx->2xx|$.LifecycleConfiguration.Rule.Transition[*].Date
Issue-Key: s3|GetBucketLifecycleConfiguration|2xx->2xx|$.LifecycleConfiguration.Rule.Transition[*].StorageClass
Issue-Key: s3|GetBucketLifecycleConfiguration|4xx->2xx|$.Error
Issue-Key: s3|GetBucketLifecycleConfiguration|4xx->2xx|status
Issue-Key: s3|PutBucketNotificationConfiguration|4xx->4xx|$.Error.Code
Issue-Key: s3|PutBucketNotificationConfiguration|4xx->4xx|$.Error.Message
Issue-Key: s3|PutBucketNotificationConfiguration|4xx->4xx|$.Error.ArgumentName
Issue-Key: s3|PutBucketNotificationConfiguration|4xx->4xx|$.Error.ArgumentValue
Issue-Related: 20261102T111455Z-s3-refusal-envelopes-omit-aws-contextual-error-members.md
Issue-Related: 20261217T210340Z-s3-schema-validation-preempts-the-semantic-refusal-aws.md
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.s3#AmazonS3
Issue-Commit: b91142594913d8e04ce2e8be24933c2f36e81eaf

# s3 lifecycle and notification refusals carry reworded messages and wrong check order

> _Note: this issue was identified against the code base at commit `b91142594913d8e04ce2e8be24933c2f36e81eaf`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutBucketLifecycleConfiguration

## Description
10 causes. The lifecycle and notification configuration validators are emulator-authored rather than AWS-worded: they emit their own sentences, omit the Error members AWS attaches, validate in a different order, and the stored documents are served back altered. An error message is a requirement, so every reworded sentence below is a defect. Related open issues '20261216T220230Z-s3-sqs-putbucketnotificationconfiguration-refuses-a-valid-queue-destination.md' and '20261217T061836Z-s3-sqs-putbucketnotificationconfiguration-refuses-an-unfiltered-rule-overlapping.md' cover different notification causes and do not carry these replay keys.

Cause 1 of 10 (lifecycle, two transitions naming one storage class). AWS: recorded behavior only — 400, Message "'StorageClass' must be different for 'Transition' actions in same 'Rule' with filter '(prefix=logs/)'". The quoted element names and the words are fixed; the filter description in parentheses is derived from the submitted rule's filter. Emulator: 'Rule 1: two transitions name storage class "GLACIER"' — an emulator-authored sentence keyed on rule index. Fix: the lifecycle rule validator's message construction. Traces: s3-lifecycle-date-and-day-rules#task#8.

Cause 2 of 10 (lifecycle, Expiration Date vs Transition Date). AWS: recorded behavior only — 400, Message "'Date' in the Expiration action for filter '(prefix=logs/)' must be later than 'Date' in the Transition action", plus ArgumentName 'Date' and ArgumentValue the submitted date rendered as epoch milliseconds. Emulator: emits the 'Days' variant of the sentence (it does not distinguish Date rules from Days rules) and omits both Argument members. Fix: the lifecycle validator must branch on which of Date/Days the rule used. Traces: s3-lifecycle-date-and-day-rules#task#9.

Cause 3 of 10 (lifecycle, ObjectSizeGreaterThan out of bounds). AWS: recorded behavior only — 400 Code 'InvalidRequest', Message "'ObjectSizeGreaterThan' should be between 0 and 1099511627776000." (element name plus the two bounds are fixed text). Emulator: Code 'InvalidArgument' with 'Rule 1: ObjectSizeGreaterThan is an object size in bytes and cannot be negative, got -1'. Both the code and the sentence diverge. Fix: the lifecycle filter bounds check. Traces: s3-lifecycle-filters-1#task#10.

Cause 4 of 10 (lifecycle, valid minimum-gap configuration refused). AWS: recorded behavior only — 200 with response header x-amz-transition-default-minimum-object-size: all_storage_classes_128K. Emulator: 400 and no such header. Why: a configuration AWS accepts cannot be set, and the header that tells the client which minimum-object-size policy applies is never sent. Fix: the transition minimum-gap rule and the PutBucketLifecycleConfiguration response serializer. Traces: s3-lifecycle-minimum-gap-between-storage-classes#task#22.

Cause 5 of 10 (GetBucketLifecycleConfiguration serves an altered document). AWS: recorded behavior only — the stored rule's Transition entries come back with the Date they were written with and the storage classes they named. Emulator: the Date elements are dropped and the storage classes are shifted by one position (the first transition reports the second's class). Why: read-back does not round-trip, so a client reconciling its configuration sees rules it never wrote. Fix: the lifecycle state store / GetBucketLifecycleConfiguration serializer. Traces: s3-lifecycle-minimum-gap-between-storage-classes#task#24.

Cause 6 of 10 (GetBucketLifecycleConfiguration on an unconfigured bucket). AWS: recorded behavior only — 404 Code 'NoSuchLifecycleConfiguration', Message 'The lifecycle configuration does not exist' (fixed text) with Error.BucketName set to the requested bucket. Emulator: 200. Why: the client reads an empty configuration as a real one. Fix: GetBucketLifecycleConfiguration's not-found path. Traces: s3-lifecycle-object-size-filter-value-bounds#task#6.

Cause 7 of 10 (PutBucketNotificationConfiguration, schema-invalid document). AWS: recorded behavior only — 400 MalformedXML 'The XML you provided was not well-formed or did not validate against our published schema'. Emulator: 400 InvalidArgument 'Unable to validate the following destination configurations'. Fix: the notification document parser — a schema violation must not be reported as a destination-validation failure. Traces: s3-notification-documents#task#12.

Cause 8 of 10 (notification, Id length check must precede event validation). AWS: recorded behavior only — when a rule carries both an over-long Id and an unsupported event, AWS reports the Id: 400 with Message 'ID length exceeded allowed limit of 255' (the limit is fixed), ArgumentName 'Id' and ArgumentValue the submitted Id. Emulator: reports the event instead — ArgumentName 'Event', ArgumentValue the event token, Message 'The event is not supported for notifications'. Fix: the notification validator's check order. Traces: s3-notification-documents-4#task#13.

Cause 9 of 10 (notification, destination ARN pattern). AWS: recorded behavior only — 400 whose Message is the constraint text 'The ARN failed to satisfy constraint: Member must satisfy regular expression pattern: ^arn:aws[\\p{Alpha}\\-]*:sqs:[\\p{Alnum}\\-]+:[\\p{Digit}]{12}:[\\p{Alnum}\\-_]{1,80}$'. Emulator: 'The ARN could not be parsed'. Fix: the destination ARN validator must emit the pattern constraint sentence. Traces: s3-notification-ids-and-arn-patterns#task#17.

Cause 10 of 10 (notification, duplicate prefix filter rule). AWS: recorded behavior only — 400 Message 'Cannot specify more than one prefix rule in a filter.' with ArgumentName 'FilterRule.Name'. Emulator: reports the unrelated event check instead ('The event is not supported for notifications', ArgumentName 'Event'). Fix: the notification filter validator and its ordering relative to the event check. Traces: s3-notification-refusal-order#task#16.

## Evidence
Representative: PutBucketLifecycleConfiguration with two transitions naming GLACIER — expected 400 with Message "'StorageClass' must be different for 'Transition' actions in same 'Rule' with filter '(prefix=logs/)'"; got 'Rule 1: two transitions name storage class "GLACIER"'. The remaining nine show reworded messages, a wrong Error.Code (InvalidArgument for InvalidRequest), missing ArgumentName/ArgumentValue, an accepted-then-altered lifecycle document, a 200 where 404 NoSuchLifecycleConfiguration is recorded, and two notification refusals that name the wrong member because the checks run in the wrong order.

## Steps to Reproduce
1. Boot the emulator from this checkout. 2. Replay the wire corpus. 3. Re-run s3-lifecycle-date-and-day-rules#task#8 and the nine fixture#step pairs in trace_ids, comparing $.Error.Code, $.Error.Message, $.Error.ArgumentName/$.Error.ArgumentValue, the PutBucketLifecycleConfiguration response headers and the GetBucketLifecycleConfiguration read-back document against the recordings.
