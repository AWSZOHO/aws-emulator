Issue-Source: trace-sweep-divergence
Issue-Trace: sns-sqs-subscription-defaults-envelope-then-raw-delivery-queue-policy-cleared-and-not-found
Issue-Step: task#9
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: sns-sqs-subscription-defaults-envelope-then-raw-delivery-queue-policy-cleared-and-not-found
Issue-Shape-Id: com.amazonaws.sns#AmazonSimpleNotificationService
Issue-Key: sqs|ReceiveMessage|2xx->2xx|$.Messages[*].Body
Issue-Finder-Service: com.amazonaws.sns#AmazonSimpleNotificationService
Issue-Trace-Services: com.amazonaws.sns#AmazonSimpleNotificationService
Issue-Commit: e4680371faf9cf08582b146c48ee5d1ccf5c9056

# SNS notification envelope delivered to SQS announces a foreign host in SigningCertURL and UnsubscribeURL

> _Note: this issue was identified against the code base at commit `e4680371faf9cf08582b146c48ee5d1ccf5c9056`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ReceiveMessage

## Description
Cause 1 of 1: the SNS-to-SQS notification envelope the emulator writes into the subscriber queue carries SigningCertURL and UnsubscribeURL whose authority is neither the SNS service endpoint nor the address the emulator is actually reached on.

AWS: recorded behavior only — the SNS notification envelope delivered to an SQS subscriber is not described by the Smithy model (it is a message body, not a modeled output shape), so the requirement is taken from the recorded response. The recording shows the envelope's `SigningCertURL` as an https URL on the SNS endpoint host for the topic's region, path `/SimpleNotificationService-<32-hex-fingerprint>.pem`, and `UnsubscribeURL` as an https URL on that same host with query `Action=Unsubscribe&SubscriptionArn=<subscription ARN>`. The fixed text is the scheme, the `/SimpleNotificationService-<...>.pem` path shape, the `?Action=Unsubscribe&SubscriptionArn=` query, and the requirement that the authority be the endpoint host that serves SNS for the topic's region; the variable parts are the certificate fingerprint and the SubscriptionArn, both taken from the emulator's own state. The recorded values `sns.us-west-2.amazonaws.com` and the specific fingerprint are one recording's fill-ins, not the requirement.

Emulator: replay of fixture `sns-sqs-subscription-defaults-envelope-then-raw-delivery-queue-policy-cleared-and-not-found` step `task#9` reports the body key `$.Messages[0].Body` as `host_not_own`. Both URLs are emitted on the authority `127.0.0.1:34197`, i.e. `https://127.0.0.1:34197/SimpleNotificationService-<fingerprint>.pem` and `https://127.0.0.1:34197/?Action=Unsubscribe&SubscriptionArn=...`. That authority is not the one the emulator serves on — the replay summary records the data listener accepting on port 42391 — so the envelope announces an address other than the address it is reachable at. Status is 200 and every other envelope member (Type, MessageId, TopicArn, Message, SignatureVersion) matches; only the two URL authorities and the per-run Timestamp/Signature differ, and the latter two are per-run values that are not part of this finding.

Why: a client that trusts the envelope follows these URLs. A subscriber verifying the notification signature fetches SigningCertURL and gets a connection to an address nothing is listening on, so signature verification fails outright instead of succeeding; a subscriber that implements one-click unsubscribe by GETting UnsubscribeURL cannot unsubscribe at all. Because the announced authority is not even the emulator's own listener, no amount of client-side endpoint rewriting recovers it — the value is simply wrong wherever it is read.

Fix: the SNS notification-envelope composer in the SNS delivery path — the component that renders the Notification JSON for a subscription delivery and formats SigningCertURL/UnsubscribeURL. It must derive the URL authority from the endpoint the emulator is serving the request on (the same authority its data listener accepts), not from a captured or configured address that can go stale, and keep the path and query shape the recording shows.

Traces: sns-sqs-subscription-defaults-envelope-then-raw-delivery-queue-policy-cleared-and-not-found#task#9 (ReceiveMessage, $.Messages[0].Body, host_not_own).

## Evidence
Fixture sns-sqs-subscription-defaults-envelope-then-raw-delivery-queue-policy-cleared-and-not-found, step task#9, operation ReceiveMessage (service sqs), verdict mismatch, expected status 200 / actual status 200.

Diverging key: $.Messages[0].Body — host_not_own.

Expected (recorded) envelope fragment:
  "SigningCertURL" : "https://sns.us-west-2.amazonaws.com/SimpleNotificationService-1e59c4574facfe41babdb2d652f8ebef.pem",
  "UnsubscribeURL" : "https://sns.us-west-2.amazonaws.com/?Action=Unsubscribe&SubscriptionArn=arn:aws:sns:us-west-2:000000000000:sim2real-probe-sns-sub-fdc21d86:c275b2bd-07dd-4038-8be2-0e9ea67cc640"

Actual envelope fragment:
  "SigningCertURL" : "https://127.0.0.1:34197/SimpleNotificationService-d9fbbf80620ea991326faaf1c43d063d.pem",
  "UnsubscribeURL" : "https://127.0.0.1:34197/?Action=Unsubscribe&SubscriptionArn=arn:aws:sns:us-west-2:000000000000:sim2real-probe-sns-sub-fdc21d86:c275b2bd-07dd-4038-8be2-0e9ea67cc640"

The emulator's own data listener accepts on port 42391 (replay summary: "/__admin/health answered 200 and the :42391 data listener accepts"), so 127.0.0.1:34197 is not the address the emulator is reached on. Type, MessageId, TopicArn, Message and SignatureVersion all match the recording; Timestamp and Signature differ per run and are excluded from this finding.

## Steps to Reproduce
1. Clone the repo and boot the emulator built from it.
2. Replay the wire corpus (trace set simparity-wire-aws-v1).
3. Replay fixture `sns-sqs-subscription-defaults-envelope-then-raw-delivery-queue-policy-cleared-and-not-found` up to step `task#9`: the fixture creates an SNS topic, subscribes an SQS queue with default (envelope) delivery, publishes a message, then calls SQS ReceiveMessage.
4. Inspect `$.Messages[0].Body` of the ReceiveMessage response and parse the Notification JSON.
5. Observe that `SigningCertURL` and `UnsubscribeURL` are rendered on the authority `127.0.0.1:34197` instead of the SNS endpoint authority the emulator serves on (its data listener accepts on :42391), so neither URL is fetchable by the subscriber.
