Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: s3__sqs.notification-unfiltered-rule-overlapping-prefixed-rule-rejected
Issue-Key: s3__sqs.notification-unfiltered-rule-overlapping-prefixed-rule-rejected|run#15|AssertionError|assert (err["Code"], err.get("Message")) == ("InvalidArgument", _OVERLAP_MESSAGE), (
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.s3#AmazonS3 com.amazonaws.sqs#AmazonSQS
Issue-Commit: 2a950cab0060a1eea6fbc7aea4eb7c6fe24ae9a7

# s3__sqs: PutBucketNotificationConfiguration refuses an unfiltered rule overlapping a prefix-filtered rule with the wrong InvalidArgument sentence

> _Note: this issue was identified against the code base at commit `2a950cab0060a1eea6fbc7aea4eb7c6fe24ae9a7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutBucketNotificationConfiguration

## Description
One net-new root cause in the S3 bucket-notification overlap validator.

Cause 1 of 1: the ambiguous-configuration refusal carries the wrong message (and extra ArgumentName/ArgumentValue members).

AWS: PutBucketNotificationConfiguration refuses a configuration in which two key-filter scopes overlap for the same event type. The documented rule (https://docs.aws.amazon.com/AmazonS3/latest/userguide/notification-how-to-filtering.html) is that a rule with NO key filter matches every key, so it overlaps any prefix-filtered rule for the same event type. The refusal is HTTP 400 InvalidArgument with the fixed sentence 'Configuration is ambiguously defined. Cannot have overlapping suffixes in two rules if the prefixes are overlapping for the same event type.' — the whole sentence is fixed text, it carries no request- or state-derived values. Smithy: PutBucketNotificationConfiguration (PUT /{Bucket}?notification, input NotificationConfiguration @httpPayload, required) declares no operation-specific errors, so S3's generic REST-XML error envelope carries the code and message; the message text is recorded behavior only, the model does not state it.

The companion branch AWS keeps distinct: the DIFFERENT sentence 'Configurations overlap. Configurations on the same bucket cannot share a common event type.' is what AWS answers for a different, non-filter overlap class. Using it for a filter-overlap refusal collapses two distinct AWS refusal messages into one.

Emulator: the same request is refused 400 InvalidArgument but with 'Configurations overlap. Configurations on the same bucket cannot share a common event type.', and the Error block additionally carries ArgumentName 'Event' and ArgumentValue 's3:ObjectCreated:*, s3:ObjectCreated:*' (the duplicated event-type string), which AWS does not send for this refusal class.

Why: a client that branches on the refusal text — or a test/IaC tool that asserts AWS's documented ambiguity sentence — cannot tell a filter-ambiguity rejection from a shared-event-type rejection, and sees an ArgumentName/ArgumentValue pair AWS never returns. Operators debugging a bucket's notification layout are pointed at the event type rather than at the overlapping prefix/suffix filters that actually caused the refusal.

Fix: the overlap test and its message in the PutBucketNotificationConfiguration handler — the branch that compares key-filter scopes must emit AWS's 'Configuration is ambiguously defined...' sentence and omit ArgumentName/ArgumentValue, while the shared-event-type branch keeps 'Configurations overlap...'. Note that resolved issue 20261129T083755Z-s3-tagging-bucket-abac-notification-overlap-metadata-configuration.md Cause 4 named exactly this message and is marked fixed, yet the old sentence is still served on this path; the overlap branch taken when one rule has no Filter at all was evidently not reached by that fix. Open issue 20261216T220230Z-s3-sqs-putbucketnotificationconfiguration-refuses-a-valid-queue-destination.md and open issue 20261217T035410Z-s3-9-net-new-causes-unvalidated-bucket-policy.md touch neighbouring PutBucketNotificationConfiguration validation but neither covers this message.

Traces: s3__sqs.notification-unfiltered-rule-overlapping-prefixed-rule-rejected.

## Evidence
Check s3__sqs.notification-unfiltered-rule-overlapping-prefixed-rule-rejected (service heading `s3__sqs`).

Request: a bucket already carrying QueueConfiguration Id='invoices-created', Events=['s3:ObjectCreated:*'], Filter.Key.FilterRules=[{Name:'prefix', Value:'invoices/'}] is re-put with that rule PLUS Id='any-key', Events=['s3:ObjectCreated:*'] and no Filter.

Expected (AWS): Code='InvalidArgument', Message='Configuration is ambiguously defined. Cannot have overlapping suffixes in two rules if the prefixes are overlapping for the same event type.' (no ArgumentName/ArgumentValue).

Actual (emulator): {'Code': 'InvalidArgument', 'Message': 'Configurations overlap. Configurations on the same bucket cannot share a common event type.', 'ArgumentName': 'Event', 'ArgumentValue': 's3:ObjectCreated:*, s3:ObjectCreated:*'}

Assertion raised at check line 187:
AssertionError: an unfiltered s3:ObjectCreated:* rule beside a prefix invoices/ rule answered {'Code': 'InvalidArgument', 'Message': 'Configurations overlap. Configurations on the same bucket cannot share a common event type.', 'ArgumentName': 'Event', 'ArgumentValue': 's3:ObjectCreated:*, s3:ObjectCreated:*'}, expected InvalidArgument with 'Configuration is ambiguously defined. Cannot have overlapping suffixes in two rules if the prefixes are overlapping for the same event type.'

Fixed text vs variable parts: the whole expected sentence is fixed text for this refusal class — none of it is drawn from the request or from emulator state. The bucket name, queue ARN, rule Ids and prefix value in the request never appear in AWS's message.

## Steps to Reproduce
1. Create a bucket and an SQS queue whose policy admits only that bucket.
2. PutBucketNotificationConfiguration with one QueueConfiguration: Id 'invoices-created', QueueArn the queue, Events ['s3:ObjectCreated:*'], Filter.Key.FilterRules [{Name: 'prefix', Value: 'invoices/'}].
3. PutBucketNotificationConfiguration again with that same rule plus a second QueueConfiguration: Id 'any-key', the same QueueArn, Events ['s3:ObjectCreated:*'], and NO Filter.
4. Observe the Error block: the emulator answers InvalidArgument 'Configurations overlap. Configurations on the same bucket cannot share a common event type.' with ArgumentName='Event'/ArgumentValue='s3:ObjectCreated:*, s3:ObjectCreated:*'; AWS answers InvalidArgument 'Configuration is ambiguously defined. Cannot have overlapping suffixes in two rules if the prefixes are overlapping for the same event type.' with no ArgumentName/ArgumentValue.
5. (Control, which the emulator does pass once the refusal is corrected) re-put the prefixed rule beside an unfiltered rule on 's3:ObjectRemoved:*': this is NOT ambiguous and must be stored.
