Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: s3__sns__sqs.object-created-event-fans-out-to-every-topic-subscriber
Issue-Key: s3__sns__sqs.object-created-event-fans-out-to-every-topic-subscriber|run#27|KeyError|assert envelope["Subject"] == "Amazon S3 Notification", (
Issue-Finder-Service: com.amazonaws.sns#AmazonSimpleNotificationService
Issue-Trace-Services: com.amazonaws.s3#AmazonS3 com.amazonaws.sns#AmazonSimpleNotificationService com.amazonaws.sqs#AmazonSQS
Issue-Commit: abafe1f8861317210adcb1f8c3ed1f1a5f690f85

# s3__sns__sqs: the S3 event notification published to an SNS topic carries no Subject, so the fan-out envelope lacks 'Amazon S3 Notification'

> _Note: this issue was identified against the code base at commit `abafe1f8861317210adcb1f8c3ed1f1a5f690f85`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutBucketNotificationConfiguration

## Description
Cause 1 of 1 — the S3-to-SNS notification is published without a Subject.
AWS: S3 publishes its event notifications to an SNS topic with the Subject 'Amazon S3 Notification' (fixed text; it does not vary per event or per bucket), so every notification envelope SNS fans out to its subscribers carries a Subject member holding that string alongside Type, TopicArn and the event Message.
Emulator: the envelope delivered to the topic's subscribers has no Subject member at all — reading envelope['Subject'] raises KeyError.
Why: a subscriber that routes or filters on the notification Subject (the documented way to tell an S3 event envelope from any other publish on a shared topic, and what email subscribers display) sees no subject, so its routing silently falls through.
Fix: the Subject set on the Publish that the S3 event-notification dispatcher sends to an SNS topic destination.
Traces: s3__sns__sqs.object-created-event-fans-out-to-every-topic-subscriber.

## Evidence
KeyError: 'Subject' raised at `assert envelope["Subject"] == "Amazon S3 Notification"` — the delivered envelope has no Subject member.

## Steps to Reproduce
1. Create a bucket, a topic with a topic policy admitting s3.amazonaws.com, and subscribe one or more SQS queues.
2. PutBucketNotificationConfiguration with a TopicConfiguration for s3:ObjectCreated:*.
3. PutObject, then read the notification from a subscribed queue — the envelope carries Type/TopicArn/Message but no Subject.
