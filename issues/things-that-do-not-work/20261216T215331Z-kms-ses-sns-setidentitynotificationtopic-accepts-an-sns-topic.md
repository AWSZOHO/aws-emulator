Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: kms__ses__sns.identity-notification-topic-on-a-cmk-needs-a-key-grant-for-ses
Issue-Key: kms__ses__sns.identity-notification-topic-on-a-cmk-needs-a-key-grant-for-ses|_refusal#17|AssertionError|raise AssertionError(f"the call was accepted, answering {answer!r}")
Issue-Finder-Service: com.amazonaws.sns#AmazonSimpleNotificationService
Issue-Trace-Services: com.amazonaws.kms#TrentService com.amazonaws.ses#SimpleEmailService com.amazonaws.sns#AmazonSimpleNotificationService
Issue-Commit: abafe1f8861317210adcb1f8c3ed1f1a5f690f85

# kms__ses__sns: SetIdentityNotificationTopic accepts an SNS topic encrypted with a customer key whose policy does not let SES use it

> _Note: this issue was identified against the code base at commit `abafe1f8861317210adcb1f8c3ed1f1a5f690f85`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SetIdentityNotificationTopic

## Description
Cause 1 of 1 — the KMS-key usability cross-check on the notification topic is missing.
AWS: SetIdentityNotificationTopic validates that SES can actually publish to the topic, including using its KMS key. A topic encrypted with a customer-managed key whose key policy does not grant ses.amazonaws.com kms:GenerateDataKey*/kms:Decrypt is refused with InvalidParameterValue and the message 'SNS topic <topic ARN> is invalid.' — the sentence is fixed text and the ARN comes from the request — and the identity keeps no topic for that notification type. The identical call succeeds once the key policy grants SES.
Emulator: the call returns HTTP 200 and stores the topic, so the before/after of granting the key is indistinguishable.
Why: a client that depends on this pre-flight to catch a mis-scoped key policy gets a configuration that silently drops every bounce/complaint notification in production, with no error at configuration time.
Fix: the topic/KMS-key validation in the SES SetIdentityNotificationTopic handler.
Traces: kms__ses__sns.identity-notification-topic-on-a-cmk-needs-a-key-grant-for-ses.

## Evidence
"the call was accepted, answering {'ResponseMetadata': {... 'HTTPStatusCode': 200 ...}}" — expected ('InvalidParameterValue', 'SNS topic <topic arn> is invalid.').

## Steps to Reproduce
1. Create a KMS customer-managed key whose policy does not grant ses.amazonaws.com, and an SNS topic encrypted with it (KmsMasterKeyId).
2. Verify an email identity and call SetIdentityNotificationTopic(Identity=<address>, NotificationType='Bounce', SnsTopic=<that topic>).
3. AWS refuses InvalidParameterValue 'SNS topic <arn> is invalid.'; the emulator accepts and stores it.
