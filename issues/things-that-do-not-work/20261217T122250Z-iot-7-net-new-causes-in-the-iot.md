Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: iot.mqtt-connect-with-a-client-id-past-128-bytes-rejected iot.mqtt-publish-past-seven-topic-slashes-closes-the-connection-rejected iot.mqtt-publish-to-a-topic-past-256-utf8-bytes-closes-the-connection-rejected iot.mqtt-subscribe-to-a-filter-past-seven-slashes-rejected iot.mqtt-subscribe-with-nine-topic-filters-closes-the-connection-rejected iot.mqtt-subscribe-with-subscription-identifier-rejected iot.mqtt-shared-subscription-delivers-each-message-to-one-group-member iot.mqtt-shared-subscription-without-share-topicfilter-grant-rejected iot.mqtt-shared-subscription-share-name-with-wildcard-rejected iot.mqtt-shared-subscription-withholds-the-retained-message-a-plain-subscriber-gets
Issue-Shape-Id: com.amazonaws.iot#AWSIotService
Issue-Key: iot.mqtt-connect-with-a-client-id-past-128-bytes-rejected|run#31|AssertionError|assert (connack.is_failure, str(connack)) == (True, "Client identifier not valid"), (
Issue-Key: iot.mqtt-publish-past-seven-topic-slashes-closes-the-connection-rejected|run#36|AssertionError|assert (sender.closed, refused.mid in sender.acked) == (True, False), (
Issue-Key: iot.mqtt-publish-to-a-topic-past-256-utf8-bytes-closes-the-connection-rejected|run#36|AssertionError|assert (sender.closed, refused.mid in sender.acked) == (True, False), (
Issue-Key: iot.mqtt-subscribe-to-a-filter-past-seven-slashes-rejected|run#30|AssertionError|assert (granted, deep.closed) == ([], True), (
Issue-Key: iot.mqtt-subscribe-with-nine-topic-filters-closes-the-connection-rejected|run#21|AssertionError|assert (over.granted.get(mid), over.dropped) == (None, True), (
Issue-Key: iot.mqtt-subscribe-with-subscription-identifier-rejected|run#20|AssertionError|assert advertised == 0, f"CONNACK advertised SubscriptionIdentifierAvailable={advertised!r}, expected 0"
Issue-Key: iot.mqtt-shared-subscription-delivers-each-message-to-one-group-member|run#18|AssertionError|raise AssertionError(
Issue-Key: iot.mqtt-shared-subscription-without-share-topicfilter-grant-rejected|run#17|AssertionError|assert refused == [_NOT_AUTHORIZED], (
Issue-Key: iot.mqtt-shared-subscription-share-name-with-wildcard-rejected|_until#17|Timeout|time.sleep(0.5)
Issue-Key: iot.mqtt-shared-subscription-withholds-the-retained-message-a-plain-subscriber-gets|_until#29|Timeout|time.sleep(0.5)
Issue-Finder-Service: com.amazonaws.iot#AWSIotService
Issue-Trace-Services: com.amazonaws.iot#AWSIotService
Issue-Commit: 8d6f761c2c5f4ef419d0f48181a9990a8c596336

# iot: 7 net-new causes in the iot:Data-ATS MQTT broker — no protocol limit is enforced (client id, topic length, topic slashes, filter count), CONNACK omits SubscriptionIdentifierAvailable, and $share shared subscriptions neither deliver nor authorize

> _Note: this issue was identified against the code base at commit `8d6f761c2c5f4ef419d0f48181a9990a8c596336`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
Connect

## Description
Seven independent root causes in the MQTT broker the emulator serves at the published iot:Data-ATS address. Unlike the already-filed broker issues (20261122T200530Z-iot-the-iot-data-ats-mqtt-broker-never.md covers policy/certificate-status evaluation; 20261204T002006Z covers the thing policy variable), these are the broker's own AWS IoT Core protocol limits and its MQTT 5 shared-subscription support — none of which those issues carry. The broker DOES answer here (it CONNACKs, PUBACKs and SUBACKs), so these are fidelity divergences, not an unreachable endpoint. Each cause must be closed separately.

=== Cause 1 of 7: a client identifier longer than 128 bytes is accepted ===
AWS: recorded behavior only — AWS IoT Core limits the MQTT client identifier to 128 bytes. A CONNECT carrying a 129-byte client id is refused at the handshake; the recording shows the refusal reason 'Client identifier not valid' (MQTT 5 CONNACK reason code 0x85, Client Identifier not valid).
Emulator: answers the 129-byte CONNECT with CONNACK reason 'Success'.
Why: a device whose id AWS would never accept connects happily against the emulator, so the client-id length bug is discovered only in production.
Fix: the broker's CONNECT handling — enforce the 128-byte client-id limit and answer CONNACK 0x85.
Traces: iot.mqtt-connect-with-a-client-id-past-128-bytes-rejected.

=== Cause 2 of 7: a PUBLISH to a topic with more than 7 forward slashes is accepted ===
AWS: recorded behavior only — an AWS IoT Core topic may contain at most 7 forward slashes. A PUBLISH to an 8-slash topic is not acknowledged: the broker closes the connection and sends no PUBACK.
Emulator: PUBACKs the 8-slash PUBLISH and leaves the connection open.
Why: a device publishing to an over-segmented topic succeeds against the emulator and is silently disconnected by real AWS.
Fix: the broker's PUBLISH path — validate the topic's slash count and close the connection without acknowledging.
Traces: iot.mqtt-publish-past-seven-topic-slashes-closes-the-connection-rejected.

=== Cause 3 of 7: a PUBLISH to a topic longer than 256 UTF-8 bytes is accepted ===
AWS: recorded behavior only — an AWS IoT Core topic name is limited to 256 UTF-8 bytes. A PUBLISH to a 257-byte topic gets no PUBACK and the connection is closed.
Emulator: PUBACKs the 257-byte PUBLISH and leaves the connection open.
Why: same as cause 2 — an over-long topic passes locally and fails in production.
Fix: the broker's PUBLISH path — validate the topic's UTF-8 byte length.
Traces: iot.mqtt-publish-to-a-topic-past-256-utf8-bytes-closes-the-connection-rejected.

=== Cause 4 of 7: a SUBSCRIBE to a filter with more than 7 slashes is accepted ===
AWS: recorded behavior only — the same 7-slash limit applies to a subscription topic filter. A SUBSCRIBE to an 8-slash filter gets no SUBACK and the connection is closed.
Emulator: answers SUBACK with granted QoS [1] and keeps the connection open.
Why: a subscriber believes it is subscribed to a filter AWS would reject.
Fix: the broker's SUBSCRIBE path — validate each filter's slash count.
Traces: iot.mqtt-subscribe-to-a-filter-past-seven-slashes-rejected.

=== Cause 5 of 7: a SUBSCRIBE carrying 9 topic filters is accepted ===
AWS: recorded behavior only — AWS IoT Core allows at most 8 topic filters in one SUBSCRIBE packet. A SUBSCRIBE with 9 filters gets no SUBACK and the connection is closed.
Emulator: grants all nine, answering SUBACK [1,1,1,1,1,1,1,1,1], connection not dropped.
Why: a client batching subscriptions past the per-packet limit works locally and is disconnected against AWS.
Fix: the broker's SUBSCRIBE path — enforce the 8-filter-per-packet limit.
Traces: iot.mqtt-subscribe-with-nine-topic-filters-closes-the-connection-rejected.

=== Cause 6 of 7: CONNACK omits SubscriptionIdentifierAvailable=0 ===
AWS: recorded behavior only — AWS IoT Core does not support MQTT 5 subscription identifiers and advertises this by sending the CONNACK property Subscription Identifier Available with value 0; a SUBSCRIBE carrying a subscription identifier is then refused.
Emulator: the CONNACK carries no Subscription Identifier Available property at all (reads as None), so the client is told nothing.
Why: an MQTT 5 client that reads the property to decide whether to use subscription identifiers is given no answer and will try to use a feature the broker does not support.
Fix: the broker's CONNACK serializer — always send Subscription Identifier Available = 0 (and refuse a SUBSCRIBE that carries one).
Traces: iot.mqtt-subscribe-with-subscription-identifier-rejected.

=== Cause 7 of 7: $share shared subscriptions neither deliver to group members nor are authorized against the policy ===
AWS: recorded behavior only — AWS IoT Core supports MQTT 5 shared subscriptions on $share/<group>/<filter>: each matching message is delivered to exactly one member of the share group (while a plain subscriber on the same filter receives every message); a $share SUBSCRIBE whose topicfilter ARN the attached IoT policy does not name is refused with SUBACK reason code 135 (0x87, Not authorized); a share name containing a wildcard is refused; and a shared subscription does not receive the retained message that a plain subscriber gets on subscribe.
Emulator: a plain watcher on the filter receives all ten probe publishes while both share-group members receive nothing ([[], []]), so nothing is delivered to the share group at all; a $share SUBSCRIBE the policy does not name is granted with SUBACK [1] instead of 135 and no disconnect; and the share-name-wildcard and retained-message checks reach no verdict within their budget.
Why: a fan-out consumer group built on $share silently receives no messages, and an unauthorized shared subscription is granted — an authorization bypass on the shared-subscription path.
Fix: the broker's subscription routing and authorization — recognise the $share/<group>/<filter> form, authorize the underlying topicfilter ARN against the attached policy (SUBACK 0x87 when not granted), reject a wildcard share name, deliver each message to exactly one group member, and withhold retained messages from shared subscriptions.
Traces: iot.mqtt-shared-subscription-delivers-each-message-to-one-group-member, iot.mqtt-shared-subscription-without-share-topicfilter-grant-rejected, iot.mqtt-shared-subscription-share-name-with-wildcard-rejected, iot.mqtt-shared-subscription-withholds-the-retained-message-a-plain-subscriber-gets.

## Evidence
Cause 1 — 'the 129-byte CONNECT was answered ReasonCode(Connack, \'Success\'), expected the refusal \'Client identifier not valid\''.

Cause 2 — 'after the 8-slash PUBLISH: connection closed False, PUBACK True; expected a closed connection and no PUBACK'.

Cause 3 — 'after the 257-byte PUBLISH: connection closed False, PUBACK True; expected a closed connection and no PUBACK'.

Cause 4 — 'the 8-slash SUBSCRIBE: SUBACK [1], connection closed False; expected no SUBACK and a closed connection'.

Cause 5 — 'the 9-filter SUBSCRIBE: granted [1, 1, 1, 1, 1, 1, 1, 1, 1], connection dropped False; expected no SUBACK and a closed connection'.

Cause 6 — 'CONNACK advertised SubscriptionIdentifierAvailable=None, expected 0'.

Cause 7 — 'no probe reached both the plain and the shared subscription; watcher saw [b\'probe-0\' ... b\'probe-9\'], members saw [[], []]'; 'a $share SUBSCRIBE the policy does not name was answered SUBACK [1] with disconnects [], expected [135]'; the share-name-wildcard and retained-message shared-subscription checks each ended 'Check timed out after 60.0s' with no verdict.

## Steps to Reproduce
1. Boot the emulator, create a thing, certificate and permissive IoT policy, and resolve the broker host with DescribeEndpoint(endpointType='iot:Data-ATS').
2. Cause 1: open an mTLS MQTT 5 connection with a 129-byte client identifier; inspect the CONNACK reason code.
3. Causes 2 and 3: CONNECT normally, then PUBLISH (QoS 1) to a topic with 8 forward slashes, and to a topic of 257 UTF-8 bytes; observe whether a PUBACK arrives and whether the connection closes.
4. Causes 4 and 5: SUBSCRIBE to a filter with 8 slashes, and SUBSCRIBE with 9 topic filters in one packet; observe SUBACK and the connection.
5. Cause 6: read the CONNACK properties for Subscription Identifier Available; then SUBSCRIBE with a subscription identifier set.
6. Cause 7: with two members subscribed to $share/<group>/<filter> and a third plain subscriber on <filter>, publish ten messages and count what each receives; attach a policy that grants iot:Subscribe only for a different topicfilter ARN and SUBSCRIBE to $share/<group>/<filter>; SUBSCRIBE with a wildcard in the share name; publish a retained message and then subscribe both plainly and via $share.
