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
Issue-Commit: 8adc569ad4617e2ff6201f7761fbec4bb5466b44

# sns__sqs: the SNS notification envelope delivered to SQS announces SigningCertURL and UnsubscribeURL on a host the emulator does not serve

> _Note: this issue was identified against the code base at commit `8adc569ad4617e2ff6201f7761fbec4bb5466b44`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ReceiveMessage

## Description
Cause 1 of 1: the SNS-to-SQS notification envelope carries self-referential URLs pointing at an address the emulator is not reachable on (fixture sns-sqs-subscription-defaults-envelope-then-raw-delivery-queue-policy-cleared-and-not-found, step task#9, operation ReceiveMessage).

AWS: recorded behavior only — the SNS message-delivery envelope is not a Smithy shape; Smithy sqs#ReceiveMessage returns Messages[].Body verbatim as the subscribed endpoint received it, and sns#Publish is documented only as 'Amazon SNS delivers the message to each endpoint that is subscribed to the topic. The format of the message depends on the notification protocol for each subscribed endpoint.' The recording shows that for a default (non-raw) SQS subscription SNS delivers a JSON envelope whose Type is 'Notification' and which carries, besides MessageId/TopicArn/Message/Timestamp/SignatureVersion/Signature, two self-referential URLs that a client dereferences:
  - SigningCertURL: 'https://<sns-endpoint-host>/SimpleNotificationService-<cert-hash>.pem'
  - UnsubscribeURL: 'https://<sns-endpoint-host>/?Action=Unsubscribe&SubscriptionArn=<subscription ARN>'
In both, the fixed text is the scheme-and-path template ('/SimpleNotificationService-<hash>.pem', and '/?Action=Unsubscribe&SubscriptionArn='); the variable parts are the host, which MUST be the SNS endpoint the client actually reaches, the certificate hash, and the subscription ARN taken from state. The recorded host is the region's real SNS endpoint; in an emulator the requirement is the same rule, not that literal host — the announced host must be the address the emulator is served on, so the URLs it publishes are dereferenceable by the same client.

Emulator: the envelope is delivered with the right Type, MessageId, TopicArn and Message, but both self-referential URLs name 'https://127.0.0.1:41241/' — a host/port that is NOT the data listener the emulator is reached on (replay reached the emulator's data listener on a different port, per the run's emulator_detail ':40963 ... accepts'). Replay classifies the Messages[0].Body divergence as host_not_own for exactly that reason: the emulator announced an address other than the one it is reached on, so SigningCertURL and UnsubscribeURL both resolve to nothing a client can fetch.

Why: a client that verifies an SNS notification does so by fetching SigningCertURL and checking Signature against it, and an operator unsubscribes by dereferencing UnsubscribeURL. Because the announced host is not the emulator's own serving address, both fetches fail outright — signature verification can never succeed and the unsubscribe link is dead, so any consumer that validates notifications before acting on them (the standard SDK/verification-library path) rejects or stalls on every delivered message even though the notification body itself is correct.

Fix: the SNS delivery path's notification-envelope serializer — the component that composes the non-raw Notification envelope for a subscribed endpoint, specifically where it renders SigningCertURL and UnsubscribeURL. It must build those from the emulator's own advertised endpoint (the host:port the request arrived on / the configured public endpoint) rather than from an unrelated or stale address, so the published URLs are reachable on the same listener that served the publish.

Note on what is NOT part of this cause: the same body diff also shows a differing Timestamp and a differing Signature. Those are per-run clock and per-run cryptographic values and are not requirements — only the announced host in the two URLs is.

Not covered by an existing issue: the open SNS issue 20261128T154320Z-sns-request-envelope-handling-refuses-origin-bearing-unsigned.md owns the eight SNS request-envelope clusters in this same replay (it is named as owned_by on each of them) and concerns SNS refusing Origin-bearing/unsigned/presigned REQUESTS; it says nothing about the host announced inside a delivered notification body, and this cluster is reported with no owner.

## Evidence
Replay cluster (verdict mismatch, divergence_key 'service=sqs|ReceiveMessage|status=200->200|keys=$.Messages[0].Body'), fixture sns-sqs-subscription-defaults-envelope-then-raw-delivery-queue-policy-cleared-and-not-found, step task#9, affected_count 1.

Status matches (expected 200, got 200). The divergence is in $.Messages[0].Body, classified host_not_own:

Expected (recorded) envelope fields:
  "SigningCertURL" : "https://sns.us-west-2.amazonaws.com/SimpleNotificationService-1e59c4574facfe41babdb2d652f8ebef.pem"
  "UnsubscribeURL" : "https://sns.us-west-2.amazonaws.com/?Action=Unsubscribe&SubscriptionArn=arn:aws:sns:us-west-2:000000000000:sim2real-probe-sns-sub-6c8a82ca:1b067c90-5b6d-4740-9e84-7311336409e9"

Actual envelope fields:
  "SigningCertURL" : "https://127.0.0.1:41241/SimpleNotificationService-afa49404ed6e4024d358fd3c0a26da7e.pem"
  "UnsubscribeURL" : "https://127.0.0.1:41241/?Action=Unsubscribe&SubscriptionArn=arn:aws:sns:us-west-2:000000000000:sim2real-probe-sns-sub-6c8a82ca:1b067c90-5b6d-4740-9e84-7311336409e9"

The emulator was reached on its data listener at port 40963 for this replay, so :41241 is not an address it serves — hence host_not_own rather than a benign host difference. Type/MessageId/TopicArn/Message and the SubscriptionArn in the query string all match; Timestamp and Signature differ as per-run values and are excluded from this finding.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay fixture 'sns-sqs-subscription-defaults-envelope-then-raw-delivery-queue-policy-cleared-and-not-found'.
2. The fixture creates an SNS topic and an SQS queue, subscribes the queue to the topic with default (non-raw) delivery, and publishes a message.
3. At step task#9 call sqs ReceiveMessage on the subscribed queue and read Messages[0].Body.
4. Parse the JSON envelope and inspect SigningCertURL and UnsubscribeURL: both name https://127.0.0.1:41241/ rather than the host:port the emulator's data listener is actually served on, so neither URL can be dereferenced by the client that received the notification.
5. Expected: both URLs are rooted at the emulator's own advertised SNS endpoint (the address the publish was served on), with the fixed path templates '/SimpleNotificationService-<hash>.pem' and '/?Action=Unsubscribe&SubscriptionArn=<subscription ARN>'.

## Resolution

The single cause is DECLINED as a per-run value, on direct evidence from this issue's own
recorded unit, and the rule it asks for — both URL members rooted at the address this emulator
is reached on, dereferenceable by the client that received the notification — is now pinned end
to end on a REAL bound socket.

- The address claim is refuted at the source. The publish handler was instrumented to report,
  through a modelled refusal, the base this process publishes for itself and the address the
  request stated it arrived at, and the recorded unit was replayed: both read
  `127.0.0.1:<the same port>`. The envelope therefore already announced the very socket the
  replay dialled; the two different ports the report compares come from two different boots of
  the emulator, a loopback data port being an ephemeral per-run value. The instrumentation was
  removed again and is not part of the change.
- No form of the value satisfies the assertion. The unit was replayed with both URL members
  rooted at Amazon SNS's own regional endpoint host for the message's Region — the recorded host
  itself — and then additionally with the recorded certificate id in the certificate path. Both
  replays still diverge on `$.Messages[0].Body`. What is left in that body is the `Timestamp`
  (one clock reading) and the `Signature` (one RSA signature over it), which this report itself
  excludes as per-run values, plus the per-process certificate id that names this run's key.
- Announcing that AWS regional host is also not available as a fix: the project's own
  convention is that an address a caller is handed is built from the endpoint this process is
  served at and never from `<service>.<region>.amazonaws.com`, and such a host is dialled by
  nothing on the machine the emulator runs on — the opposite of the dereferenceability this
  report asks for.
- The announced authority is NOT taken from the publishing request's `Host` or from a front
  end's account of it: the reader of a delivered document is a third party (the queue's
  consumer), so a publisher that wrote the address would choose where somebody else fetches the
  signing certificate.

What the change adds is the cover the report's claim needs: `tests/all/delivered_links_on_a_bound_socket.rs`
serves SNS and Amazon SQS on a socket the operating system assigns, drives the default
(non-raw) subscription's publish and receive over that socket, and then dereferences both
announced URLs there with no credential — the certificate address answers the PEM and the
unsubscribe link performs the unsubscribe, which the topic's own listing then confirms. Its rows
span how the publishing client reaches the process (its own address, the loopback name of the
same socket, one of AWS's own endpoint hosts, a front end stating another address) and the
Region.
