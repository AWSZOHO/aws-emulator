Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: kms__sesv2.sns-destination-on-a-cmk-topic-rejected-until-the-key-policy-admits-ses kms__sesv2.sns-destination-key-admitting-ses-for-decrypt-only-rejected kms__sesv2.sns-destination-key-admitting-ses-for-another-source-account-rejected kms__sesv2.sns-destination-on-a-topic-under-the-aws-managed-sns-key-rejected kms__sesv2.update-destination-onto-a-cmk-topic-not-admitting-ses-rejected
Issue-Key: kms__sesv2.sns-destination-on-a-cmk-topic-rejected-until-the-key-policy-admits-ses|_refusal#26|AssertionError|raise AssertionError(
Issue-Key: kms__sesv2.sns-destination-key-admitting-ses-for-decrypt-only-rejected|_refusal#10|AssertionError|raise AssertionError(
Issue-Key: kms__sesv2.sns-destination-key-admitting-ses-for-another-source-account-rejected|_refusal#11|AssertionError|raise AssertionError(
Issue-Key: kms__sesv2.sns-destination-on-a-topic-under-the-aws-managed-sns-key-rejected|_refusal#10|AssertionError|raise AssertionError(
Issue-Key: kms__sesv2.update-destination-onto-a-cmk-topic-not-admitting-ses-rejected|_setup_notifications#9|AssertionError|assert seen, f"no SES setup notification reached the queue subscribed to {topic_arn}"
Issue-Finder-Service: com.amazonaws.kms#TrentService
Issue-Trace-Services: com.amazonaws.kms#TrentService com.amazonaws.sesv2#SimpleEmailService_v2
Issue-Commit: 7555e8e8d74db4ce09ac6ebbdc10e94411ce8d0e

# kms__sesv2: SES never checks the SNS destination topic's KMS key policy, and creating an SNS event destination publishes no setup notification (2 causes)

> _Note: this issue was identified against the code base at commit `7555e8e8d74db4ce09ac6ebbdc10e94411ce8d0e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateConfigurationSetEventDestination

## Description
Two causes in SES v2's SNS event destination path.

Cause 1 of 2: an SNS destination whose topic key does not let SES generate a data key is accepted.
AWS: Smithy (sesv2): CreateConfigurationSetEventDestination and UpdateConfigurationSetEventDestination model BadRequestException (client, 400). SES validates that it can publish to the named topic, which for a topic encrypted with a customer managed key means the key policy must allow ses.amazonaws.com both kms:GenerateDataKey and kms:Decrypt. When it may not — a key policy that admits SES for Decrypt only, one scoped to another source account, one that does not mention SES at all, or a topic under the AWS managed SNS key (aws/sns, whose policy cannot be edited to admit SES) — the call is refused 400 BadRequestException with the message 'Access denied to KMS key for SNS topic <topic-arn>. Verify the KMS key policy grants Amazon SES the kms:GenerateDataKey and kms:Decrypt permissions.' (fixed text apart from <topic-arn>, taken from the request's SnsDestination.TopicArn), and GetConfigurationSetEventDestinations does not list the destination. Once the key policy admits SES, the identical call succeeds.
Emulator: accepts every one of these destinations and stores them — SES never asks KMS or inspects the topic's key policy.
Why: a client is told its event destination is live when no event can ever be published to it: SES would fail every publish, and the BadRequestException that AWS uses to surface the key-policy gap at configuration time never arrives.
Fix: the Create/UpdateConfigurationSetEventDestination handlers' validation — resolve the topic's KMS key and authorize ses.amazonaws.com for kms:GenerateDataKey and kms:Decrypt before storing the destination.
Traces: kms__sesv2.sns-destination-on-a-cmk-topic-rejected-until-the-key-policy-admits-ses, kms__sesv2.sns-destination-key-admitting-ses-for-decrypt-only-rejected, kms__sesv2.sns-destination-key-admitting-ses-for-another-source-account-rejected, kms__sesv2.sns-destination-on-a-topic-under-the-aws-managed-sns-key-rejected

Cause 2 of 2: no setup notification is published to a newly configured SNS destination topic.
AWS: recorded behavior only — when an SNS event destination is created (or moved onto a new topic), SES publishes exactly one validation notification to that topic, so a queue subscribed to it receives one message whose TopicArn is the destination topic and whose Message is 'Successfully validated SNS topic for Amazon SES event publishing.'
Emulator: nothing is ever delivered — a queue subscribed to the topic stays empty for the whole wait ('no SES setup notification reached the queue subscribed to <topic-arn>').
Why: that notification is how a client confirms SES can actually publish to the topic; without it, any workflow that waits for it blocks, and there is no evidence the destination works.
Fix: the configuration-set event-destination handler — publish the validation notification to the SNS topic when an SnsDestination is created or re-pointed.
Traces: kms__sesv2.update-destination-onto-a-cmk-topic-not-admitting-ses-rejected

## Evidence
Cause 1: four checks fail with 'SES accepted an SNS event destination whose topic key does not let ses.amazonaws.com generate a data key; SES must refuse a topic it cannot publish to' / 'CreateConfigurationSetEventDestination was accepted for a topic whose KMS key does not let ses.amazonaws.com generate a data key'. Expected refusal: ('BadRequestException', 'Access denied to KMS key for SNS topic <arn:aws:sns:...>. Verify the KMS key policy grants Amazon SES the kms:GenerateDataKey and kms:Decrypt permissions.') with the destination absent from GetConfigurationSetEventDestinations.
Cause 2: 'no SES setup notification reached the queue subscribed to arn:aws:sns:us-west-2:000000000000:sim2real-xsvc-sesenc-4a372c6eadf7' — expected one message with TopicArn = that topic and Message = 'Successfully validated SNS topic for Amazon SES event publishing.'

## Steps to Reproduce
1. Create an SNS topic encrypted with a customer managed key whose policy does NOT grant ses.amazonaws.com kms:GenerateDataKey (omit SES entirely, grant Decrypt only, or scope the grant to another source account), or use a topic under the AWS managed aws/sns key.
2. sesv2:CreateConfigurationSetEventDestination(ConfigurationSetName=<cs>, EventDestinationName=<name>, EventDestination={'Enabled': True, 'MatchingEventTypes': [...], 'SnsDestination': {'TopicArn': <topic>}}) -> the emulator stores it; AWS answers 400 BadRequestException 'Access denied to KMS key for SNS topic <topic-arn>. ...'.
3. Subscribe an SQS queue to a topic SES may publish to and create/update the event destination onto it, then ReceiveMessage -> the emulator delivers nothing; AWS delivers one 'Successfully validated SNS topic for Amazon SES event publishing.' notification.
