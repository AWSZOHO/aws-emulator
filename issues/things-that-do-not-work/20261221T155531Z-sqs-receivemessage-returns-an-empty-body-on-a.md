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
Issue-Commit: 59a114c767d0079d9a703d7cfc457ccf9959bb16

# sqs ReceiveMessage returns an empty body on a queue subscribed to a sesv2 configuration-set delivery-event SNS topic

> _Note: this issue was identified against the code base at commit `59a114c767d0079d9a703d7cfc457ccf9959bb16`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ReceiveMessage

## Description
ONE cause on service token sqs (fixture sesv2-configuration-set-publishes-delivery-event-to-sns, step task#10, operation ReceiveMessage).

Cause 1 of 1: ReceiveMessage against a queue that is subscribed to the SNS topic a sesv2 configuration set publishes its send/delivery events to answers HTTP 200 with a completely empty body, where the recording returns a Messages list holding the fanned-out notification. The queue never yields the notification SNS should have delivered to it.

AWS: Smithy (services/service-com-amazonaws-sqs-amazonsqs/smithy-model/com-amazonaws-sqs-amazonsqs.json, com.amazonaws.sqs#ReceiveMessage): input { QueueUrl: String @required, AttributeNames (AttributeNameList, xmlName AttributeName, flattened, deprecated in favour of MessageSystemAttributeNames), MessageSystemAttributeNames (MessageSystemAttributeList), MessageAttributeNames (MessageAttributeNameList), MaxNumberOfMessages, VisibilityTimeout, WaitTimeSeconds (NullableInteger), ReceiveRequestAttemptId }; output ReceiveMessageResult with the single member Messages (MessageList, xmlName Message, flattened), each Message carrying MessageId, ReceiptHandle, MD5OfBody and Body. The modeled refusals are InvalidAddress (404), InvalidSecurity (403), KmsAccessDenied/KmsDisabled/KmsInvalidKeyUsage/KmsInvalidState/KmsNotFound/KmsThrottled (400), KmsOptInRequired (403), OverLimit (403), QueueDoesNotExist (400, awsQueryError AWS.SimpleQueueService.NonExistentQueue), RequestThrottled (403) and UnsupportedOperation (400, awsQueryError AWS.SimpleQueueService.UnsupportedOperation). None of them covers 'a message was delivered to the queue but cannot be received', so the only correct answer for a queue holding one available message is HTTP 200 whose Messages list contains that message, with its MD5OfBody computed over the delivered body. The cross-service leg (sesv2 SendEmail through a configuration set -> that configuration set's enabled SnsDestination -> the subscribed queue) is recorded behavior only: the recording shows the delivery-event notification enqueued and then received. The requirement is that a notification SNS has fanned out to a subscribed queue is stored as an available message and is returned by the next ReceiveMessage on that queue; the particular MD5 digest and the generated MessageId/ReceiptHandle in this one recording fill the template and are not themselves the requirement.

Emulator: answers HTTP 200 with an empty body. Replay reports "$: empty_body (expected {'Messages': [{'Body': '<shaped-not-asserted>', 'MD5OfBody': '0af1f8afaff0628470385feaf85d34d0', 'MessageId': '<shaped-not-asserted>', 'ReceiptHandle': '<shaped-not-asserted>'}]}, got {})" — no Messages member at all, not even an empty list. The sibling GetQueueAttributes in the same fixture (task#9) likewise reports ApproximateNumberOfMessages '0' across its whole poll window.

Why: a client consuming SES delivery/bounce/complaint events from an SQS queue subscribed to the configuration set's SNS destination gets a successful 200 with nothing in it and no error, so it cannot distinguish 'the event has not arrived yet' from 'the notification was dropped'. Every drain loop, poller and event-driven consumer built on that queue blocks forever while the service reports success, and the whole SES event stream appears to produce nothing.

Fix: the SNS-to-SQS fan-out delivery path that must enqueue a published notification onto every subscribed queue, and the SQS queue message state plus the ReceiveMessage handler and serializer in the sqs service crate that reads available messages out of that stored set — ReceiveMessage must read the same stored message set GetQueueAttributes derives ApproximateNumberOfMessages from.

Hypothesis (neither the model nor the recording states it): this may be downstream of the sesv2 leg of the same fixture — step task#8 (sesv2 SendEmail through the configuration set) is refused HTTP 400 by the emulator and replay reports it owned by open issue 20261121T085411Z-sesv2-sendemail-through-a-configuration-set-with-an-sns.md — so the publish that should feed this queue may never run. Replay nonetheless reports THIS cluster as unowned (owned_by empty, stub_path empty): no open issue carries its replay key. After the sesv2 refusal is fixed this step must be re-replayed in its own right, and if ReceiveMessage still answers an empty body the fault is in the SNS->SQS delivery and in the receive path.

Related open issues, named because they look similar and do NOT carry this step's replay key, so none of them closes it: 20261207T010255Z-sqs-getqueueattributes-reports-approximatenumberofmessages-0-on-a-queue--r2.md (the sibling GetQueueAttributes step task#9 of this same fixture, which replay reports as owned by it and which is therefore not re-filed here) and 20261121T085411Z-sesv2-sendemail-through-a-configuration-set-with-an-sns.md (the upstream sesv2 send, also already owned). An earlier issue that a previous replay named as owning THIS step (20261205T034301Z-sqs-receivemessage-returns-an-empty-body-on-a.md) is no longer present in the issue listing at all, and replay now reports task#10 unowned, which is why it is filed here; the resolved 20261130T024720Z-sqs-receivemessage-returns-an-empty-result-for-a.md does not cover it either.

Traces: sesv2-configuration-set-publishes-delivery-event-to-sns#task#10.

## Evidence
Replay of wire corpus simparity-wire-aws-v1 against the emulator built from this checkout (emulator_up=true, "/__admin/health answered 200 and the :43245 data listener accepts"): 81 fixtures replayed, 495 steps — 416 passed, 79 mismatched, 0 errored, 0 blocked, score 84.0%, bootstrap_signal=false, 29 divergence clusters. This is the ONLY cluster in the whole run with an empty owned_by and an empty stub_path.

[mismatch] service=sqs, operation=ReceiveMessage, fixture sesv2-configuration-set-publishes-delivery-event-to-sns, step task#10, cluster of 1 (affected: sesv2-configuration-set-publishes-delivery-event-to-sns#task#10), stub_path empty, owned_by empty:
  divergence_key: service=sqs|ReceiveMessage|status=200->200|keys=$
  expected_status 200, actual_status 200
  $: empty_body (expected {'Messages': [{'Body': '<shaped-not-asserted>', 'MD5OfBody': '0af1f8afaff0628470385feaf85d34d0', 'MessageId': '<shaped-not-asserted>', 'ReceiptHandle': '<shaped-not-asserted>'}]}, got {})

Expected (AWS, recorded): HTTP 200 whose body carries a Messages list with one Message — the delivery-event notification SNS fanned out from the configuration set's event destination — each entry bearing MessageId, ReceiptHandle, Body and MD5OfBody computed over that body.
Actual (emulator): HTTP 200 with an entirely empty body; no Messages member is serialized.

Context in the same fixture: the setup (sns CreateTopic, sqs CreateQueue, GetQueueAttributes(QueueArn), SetQueueAttributes with the sns.amazonaws.com SendMessage policy, Subscribe with Protocol='sqs', sesv2 CreateConfigurationSet and CreateConfigurationSetEventDestination with an enabled SnsDestination) replays as passing. Step task#8 (sesv2 SendEmail through the configuration set) is refused 400 and is reported owned_by 20261121T085411Z-sesv2-sendemail-through-a-configuration-set-with-an-sns.md; step task#9 (sqs GetQueueAttributes, ApproximateNumberOfMessages '0' after 40 attempts) is reported owned_by 20261207T010255Z-sqs-getqueueattributes-reports-approximatenumberofmessages-0-on-a-queue--r2.md. Neither is re-filed here and neither carries this ReceiveMessage cluster's replay key.

Model evidence (smithy_query, services/service-com-amazonaws-sqs-amazonsqs/smithy-model/com-amazonaws-sqs-amazonsqs.json): ReceiveMessage input { QueueUrl @required, AttributeNames (deprecated, xmlName AttributeName, flattened), MessageSystemAttributeNames, MessageAttributeNames, MaxNumberOfMessages, VisibilityTimeout, WaitTimeSeconds, ReceiveRequestAttemptId }; output ReceiveMessageResult { Messages: MessageList, xmlName Message, flattened }; errors InvalidAddress/404, InvalidSecurity/403, Kms*/400-403, OverLimit/403, QueueDoesNotExist/400 (AWS.SimpleQueueService.NonExistentQueue), RequestThrottled/403, UnsupportedOperation/400 (AWS.SimpleQueueService.UnsupportedOperation). No modeled error covers a delivered-but-unreceivable message, so the divergence is purely in the returned message set.

## Steps to Reproduce
1. git_clone this repository, then call replay_wire_corpus (trace set simparity-wire-aws-v1), which builds and boots the emulator from the checkout.
2. Replay fixture sesv2-configuration-set-publishes-delivery-event-to-sns and let its setup run: sns CreateTopic; sqs CreateQueue; GetQueueAttributes for the QueueArn; SetQueueAttributes with a policy allowing sns.amazonaws.com to sqs:SendMessage from that topic; Subscribe(Protocol='sqs', Endpoint=<queue arn>); sesv2 CreateConfigurationSet and CreateConfigurationSetEventDestination with an enabled SnsDestination on that topic. All of these answer as recorded.
3. Step task#8: sesv2 SendEmail through that configuration set (currently refused 400 — owned by 20261121T085411Z-sesv2-sendemail-through-a-configuration-set-with-an-sns.md).
4. Step task#10: call sqs ReceiveMessage on that queue as the fixture does. Observe HTTP 200 with an empty body where the recording returns a Messages list containing the delivered delivery-event notification.
5. While fixing, first make the upstream leg work (SendEmail through a configuration set must be accepted and must publish the event to the configuration set's SNS destination, and SNS must fan the notification out to every subscribed queue), then confirm the delivery actually stores a message on the target queue.
6. Confirm the receive path reads stored messages rather than always serializing nothing: SendMessage directly to the same queue, then ReceiveMessage and check the message comes back with MessageId, ReceiptHandle, Body and an MD5OfBody computed over that body; DeleteMessage with the returned handle and check the next ReceiveMessage is empty again.
7. Re-replay sesv2-configuration-set-publishes-delivery-event-to-sns#task#10 and confirm the fanned-out delivery-event notification is returned in Messages.
