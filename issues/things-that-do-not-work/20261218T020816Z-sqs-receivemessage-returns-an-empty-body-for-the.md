Issue-Source: trace-sweep-divergence
Issue-Trace: sesv2-configuration-set-publishes-delivery-event-to-sns
Issue-Step: task#10
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: sesv2-configuration-set-publishes-delivery-event-to-sns
Issue-Shape-Id: com.amazonaws.sesv2#SimpleEmailService_v2
Issue-Key: sqs|ReceiveMessage|2xx->2xx|$
Issue-Finder-Service: com.amazonaws.sesv2#SimpleEmailService_v2
Issue-Trace-Services: com.amazonaws.sesv2#SimpleEmailService_v2
Issue-Commit: 3321d0783e287e3bf1f6186d7da3ebc354f9b1fb

# sqs ReceiveMessage returns an empty body for the SES configuration-set delivery-event notification fanned out to a subscribed queue

> _Note: this issue was identified against the code base at commit `3321d0783e287e3bf1f6186d7da3ebc354f9b1fb`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ReceiveMessage

## Description
ONE cause on service token sqs (fixture sesv2-configuration-set-publishes-delivery-event-to-sns, step task#10, operation ReceiveMessage).

Cause 1 of 1: a ReceiveMessage on an SQS queue that is subscribed to the SNS topic a sesv2 configuration set publishes its delivery events to answers HTTP 200 with a completely empty body (no Messages member at all), where the recording returns a 200 carrying one Message for the notification SNS fanned out to that queue. The notification that should be held by the queue is never returned to a receiver.

AWS: Smithy (services/service-com-amazonaws-sqs-amazonsqs/smithy-model/com-amazonaws-sqs-amazonsqs.json, com.amazonaws.sqs#ReceiveMessage): input { QueueUrl (String, @required), AttributeNames (AttributeNameList, xmlName AttributeName, flattened, deprecated in favour of MessageSystemAttributeNames), MessageSystemAttributeNames, MessageAttributeNames, MaxNumberOfMessages, VisibilityTimeout, WaitTimeSeconds, ReceiveRequestAttemptId }; output ReceiveMessageResult with the single member Messages (MessageList, xmlName Message, flattened), each Message carrying MessageId, ReceiptHandle, MD5OfBody and Body. Modeled refusals are InvalidAddress (404), InvalidSecurity (403), the KMS family (KmsAccessDenied/KmsDisabled/KmsInvalidKeyUsage/KmsInvalidState/KmsNotFound/KmsThrottled, 400; KmsOptInRequired 403), OverLimit (403), QueueDoesNotExist (400, awsQueryError AWS.SimpleQueueService.NonExistentQueue), RequestThrottled (403) and UnsupportedOperation (400, awsQueryError AWS.SimpleQueueService.UnsupportedOperation) — none of them covers 'a message is held by the queue but is not returned', so for a queue holding one available message the only correct answer is a 200 whose Messages list contains that message with its MessageId, ReceiptHandle, Body and the MD5 of that body. The cross-service leg (sesv2 SendEmail through a configuration set -> that configuration set's enabled SnsDestination event destination -> SNS fan-out to the subscribed queue) is recorded behavior only: the recording shows the delivery-event notification enqueued and then received. The requirement is that a notification SNS has fanned out to a subscribed queue is stored as an available message and is returned by the next ReceiveMessage with a receipt handle and a body whose MD5OfBody matches it; the MessageId, ReceiptHandle and Body of this one recording are per-run values (the recording shape-asserts MessageId/ReceiptHandle/Body as '<shaped-not-asserted>') and the literal MD5 '0af1f8afaff0628470385feaf85d34d0' is simply the MD5 of that run's notification body, not part of the requirement.

Emulator: answers HTTP 200 with an entirely empty body — replay reports "$: empty_body (expected {'Messages': [{'Body': '<shaped-not-asserted>', 'MD5OfBody': '0af1f8afaff0628470385feaf85d34d0', 'MessageId': '<shaped-not-asserted>', 'ReceiptHandle': '<shaped-not-asserted>'}]}, got {})". No Messages member, no error, no indication the queue was ever fed. The sibling GetQueueAttributes in the same fixture (task#9) likewise reports ApproximateNumberOfMessages '0' for its whole 40-attempt polling window.

Why: a client that consumes SES delivery/bounce/complaint events by receiving them from an SQS queue subscribed to the configuration set's SNS destination gets a successful but empty receive forever. Because the response is a 200 rather than a refusal, the consumer cannot distinguish 'no event yet' from 'the notification was dropped': long-poll loops spin, idempotent event processors never see a single event, and any workflow gated on the arrival of an SES event stalls silently with no error to surface.

Fix: the SNS-to-SQS fan-out delivery path that must enqueue a published notification as an available message on every subscribed queue, plus the SQS queue message state and the ReceiveMessage handler in the sqs service crate that reads it — ReceiveMessage must return the same stored message set that GetQueueAttributes counts, each message with a minted MessageId, a ReceiptHandle, the notification Body and MD5OfBody computed over that body.

Hypothesis (neither the model nor the recording states it): this may be downstream of the sesv2 leg of the same fixture — step task#8 (sesv2 SendEmail through the configuration set) is refused HTTP 400 by the emulator and replay reports it owned by open issue 20261121T085411Z-sesv2-sendemail-through-a-configuration-set-with-an-sns.md — so the publish that should feed this queue may never run. Replay nonetheless reports THIS cluster as unowned (owned_by empty, stub_path empty): no open issue carries its replay key. Once the sesv2 refusal is fixed this step must be re-replayed in its own right, and if the receive is still empty the fault is in the SNS->SQS delivery and in the ReceiveMessage read path.

Related open issues, named because they look similar and do NOT carry this step's replay key, so none of them closes it: 20261207T010255Z-sqs-getqueueattributes-reports-approximatenumberofmessages-0-on-a-queue--r2.md (the sibling GetQueueAttributes step task#9 of this same fixture, which replay reports as owned by it and which is therefore not re-filed here) and 20261121T085411Z-sesv2-sendemail-through-a-configuration-set-with-an-sns.md (the upstream sesv2 send, also already owned). An earlier issue that a previous replay named as owning THIS step (20261205T034301Z-sqs-receivemessage-returns-an-empty-body-on-a.md) is in neither the open nor the resolved listing, and replay now reports task#10 unowned, which is why it is filed here. The resolved issue 20261130T024720Z-sqs-receivemessage-returns-an-empty-result-for-a.md does not cover it either: a resolved issue never covers a failure.

Traces: sesv2-configuration-set-publishes-delivery-event-to-sns#task#10.

## Evidence
Replay of wire corpus simparity-wire-aws-v1 against the emulator built from this checkout (emulator_up=true, "/__admin/health answered 200 and the :43927 data listener accepts"): 81 fixtures replayed, 495 steps — 418 passed, 77 mismatched, 0 errored, 0 blocked, score 84.4%, bootstrap_signal=false, 26 divergence clusters.

[mismatch] service=sqs, operation=ReceiveMessage, fixture sesv2-configuration-set-publishes-delivery-event-to-sns, step task#10, cluster of 1 (affected: sesv2-configuration-set-publishes-delivery-event-to-sns#task#10), stub_path empty, owned_by empty:
  divergence_key: service=sqs|ReceiveMessage|status=200->200|keys=$
  expected_status 200, actual_status 200
  $: empty_body (expected {'Messages': [{'Body': '<shaped-not-asserted>', 'MD5OfBody': '0af1f8afaff0628470385feaf85d34d0', 'MessageId': '<shaped-not-asserted>', 'ReceiptHandle': '<shaped-not-asserted>'}]}, got {})

Expected (AWS, recorded): HTTP 200 whose Messages list holds the one available message on the queue — the SES delivery-event notification SNS fanned out from the configuration set's event destination — with MessageId, ReceiptHandle and Body (per-run, shape-asserted only) and MD5OfBody computed over that body.
Actual (emulator): HTTP 200 with an empty body; no Messages member is serialized at all.

Context in the same fixture: the setup (sns CreateTopic, sqs CreateQueue, GetQueueAttributes for QueueArn, SetQueueAttributes with the sns.amazonaws.com sqs:SendMessage policy, Subscribe with Protocol='sqs', sesv2 CreateConfigurationSet and CreateConfigurationSetEventDestination with an enabled SnsDestination) replays as passing. Step task#8 (sesv2 SendEmail through the configuration set) is refused 400 and is reported owned_by 20261121T085411Z-sesv2-sendemail-through-a-configuration-set-with-an-sns.md; step task#9 (sqs GetQueueAttributes, ApproximateNumberOfMessages '0' for 40 polls) is reported owned_by 20261207T010255Z-sqs-getqueueattributes-reports-approximatenumberofmessages-0-on-a-queue--r2.md. Neither is re-filed here and neither carries this ReceiveMessage cluster's replay key.

Model evidence (smithy_query, services/service-com-amazonaws-sqs-amazonsqs/smithy-model/com-amazonaws-sqs-amazonsqs.json): ReceiveMessage input { QueueUrl @required, AttributeNames (deprecated, replaced by MessageSystemAttributeNames), MessageSystemAttributeNames, MessageAttributeNames, MaxNumberOfMessages, VisibilityTimeout, WaitTimeSeconds, ReceiveRequestAttemptId }; output ReceiveMessageResult { Messages: MessageList, xmlName Message, flattened }; errors InvalidAddress/404, InvalidSecurity/403, Kms*/400 (KmsOptInRequired/403), OverLimit/403, QueueDoesNotExist/400 (AWS.SimpleQueueService.NonExistentQueue), RequestThrottled/403, UnsupportedOperation/400 (AWS.SimpleQueueService.UnsupportedOperation). No modeled error covers a stored-but-unreturned message, so the divergence is purely in the absence of the Messages payload.

## Steps to Reproduce
1. git_clone this repository, then call replay_wire_corpus (trace set simparity-wire-aws-v1), which builds and boots the emulator from the checkout.
2. Replay fixture sesv2-configuration-set-publishes-delivery-event-to-sns and let its setup run: sns CreateTopic; sqs CreateQueue; GetQueueAttributes for the QueueArn; SetQueueAttributes with a policy allowing sns.amazonaws.com to sqs:SendMessage from that topic; Subscribe(Protocol='sqs', Endpoint=<queue arn>); sesv2 CreateConfigurationSet and CreateConfigurationSetEventDestination with an enabled SnsDestination on that topic. All of these answer as recorded.
3. Step task#8: sesv2 SendEmail through that configuration set (currently refused 400 — owned by 20261121T085411Z-sesv2-sendemail-through-a-configuration-set-with-an-sns.md), which is what should publish the delivery event to the topic.
4. Step task#10: call sqs ReceiveMessage on that queue as the fixture does. Observe HTTP 200 with an entirely empty body where the recording returns one Message (MessageId, ReceiptHandle, Body, MD5OfBody) holding the SES delivery-event notification.
5. While fixing, first make the upstream leg work (SendEmail through a configuration set must be accepted and must publish the delivery event to the configuration set's SNS destination, and SNS must fan the notification out to every subscribed queue), then confirm the delivery actually stores an available message on the target queue.
6. Confirm ReceiveMessage reads stored messages rather than always serializing nothing: SendMessage directly to the same queue, then ReceiveMessage and check a Message comes back with a non-empty Body, a ReceiptHandle and MD5OfBody equal to the MD5 of the body; DeleteMessage with that handle and check the next ReceiveMessage is empty again. Cross-check that GetQueueAttributes' ApproximateNumberOfMessages and ReceiveMessage agree on the same stored set.
7. Re-replay sesv2-configuration-set-publishes-delivery-event-to-sns#task#10 and confirm the fanned-out delivery-event notification is returned by ReceiveMessage.
