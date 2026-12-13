Issue-Severity: MEDIUM
Issue-Gap-Class: validation
Issue-Finder-Service: com.amazonaws.kinesisvideomedia#AWSAcuityInletService
Issue-Commit: 85c03d6f2a39fd0a265ce2b35bccfc9c30f2e333

# GetMedia refuses a NOW/EARLIEST/FRAGMENT_NUMBER/CONTINUATION_TOKEN read over the value of StartTimestamp, a member that selector type never reads

_Filed: 2026-12-13T17:00:01Z_
_Operation: GetMedia | Class: validation_

> _Note: this issue was identified against the code base at commit `85c03d6f2a39fd0a265ce2b35bccfc9c30f2e333`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The handler converts `StartSelector$StartTimestamp` to epoch milliseconds UNCONDITIONALLY — for every `StartSelectorType` — and refuses the whole call with `InvalidArgumentException` (400) when the conversion does not fit, even though only the `PRODUCER_TIMESTAMP` / `SERVER_TIMESTAMP` arm ever reads the converted value.

So a read whose selector type is `EARLIEST` (or `NOW`, `FRAGMENT_NUMBER`, `CONTINUATION_TOKEN`) and which also carries a `StartTimestamp` the millisecond space cannot hold is answered 400 "StartSelector.StartTimestamp is out of range." instead of the chunks the selector names, although nothing in the request's cursor resolution depends on that member.

The same handler treats the OTHER unread companion member the opposite way: a `ContinuationToken` on an `EARLIEST` read is never decoded, never checked for expiry and never refused — the only reader of it is the `CONTINUATION_TOKEN` arm — so within one handler one unread companion is ignored and the other is fatal. The handler's own comment above the selector match states the rule it breaks: "NOW / EARLIEST take nothing further."

The conversion is placed where it is for a stated reason (avoid unchecked arithmetic inside the state guard), and that reason is satisfied just as well with the conversion performed in the arm that consumes it — which is also the only arm whose refusal the test suite pins.

## Evidence

The handler's own statement of which member each selector type reads — services/service-com-amazonaws-kinesisvideomedia-awsacuityinletservice/src/ops/get_media.rs:1166-1170:
        // Each selector type carries its own companion member, per
        // `StartSelector$StartSelectorType`: FRAGMENT_NUMBER needs
        // `AfterFragmentNumber`, PRODUCER_TIMESTAMP / SERVER_TIMESTAMP need
        // `StartTimestamp`, CONTINUATION_TOKEN needs `ContinuationToken`, and NOW /
        // EARLIEST take nothing further.

The unconditional refusal, run for EVERY selector type — src/ops/get_media.rs:1203-1213:
        // The caller's `StartTimestamp` in epoch milliseconds — computed BEFORE any
        // state is locked, and refused when it does not fit. The member carries no
        // modelled range, so a client may send any JSON number, and unchecked
        // arithmetic on it would either panic on the request path (inside the state
        // guard, had it been taken) or silently wrap into a different cursor.
        let start_timestamp_millis = match selector.start_timestamp.as_ref() {
            Some(timestamp) => Some(wire_timestamp_millis(timestamp).ok_or_else(|| {
                invalid_argument("StartSelector.StartTimestamp is out of range.")
            })?),
            None => None,
        };

The ONLY reader of that value — src/ops/get_media.rs:1323-1331:
                "PRODUCER_TIMESTAMP" | "SERVER_TIMESTAMP" => {
                    let wanted = start_timestamp_millis.unwrap_or_default();

The other unread companion, which the same handler silently ignores for every type but one — src/ops/get_media.rs:1340-1341:
                "CONTINUATION_TOKEN" => {
                    let token = selector.continuation_token.as_deref().unwrap_or_default();
(no path outside this arm reads `selector.continuation_token`, so `{"StartSelectorType":"EARLIEST","ContinuationToken":"garbage"}` is served 200.)

The model says the member belongs to the two timestamp types — smithy_query(query="doc", shape="StartSelector", member="StartTimestamp"):
    "A timestamp value. This value is required if you choose the PRODUCER_TIMESTAMP or the SERVER_TIMESTAMP as the startSelectorType. The GetMedia API then starts with the chunk containing the fragment that has the specified timestamp."
and smithy_query(query="doc", shape="StartSelector", member="StartSelectorType"):
    "If you choose the NOW, EARLIEST, or CONTINUATION_TOKEN as the startSelectorType, you don't provide any additional information in the startSelector."

Test coverage: the end-to-end refusal table pins the out-of-range refusal for the two types that READ the member and for no other — tests/all/get_media.rs:1071-1094 rows "a StartTimestamp too large to be an epoch millisecond" (StartSelectorType PRODUCER_TIMESTAMP, StartTimestamp 1.0e16) and "a StartTimestamp too far before the epoch to be an epoch millisecond" (SERVER_TIMESTAMP, -1.0e16). No row sends a StartTimestamp with EARLIEST/NOW/FRAGMENT_NUMBER/CONTINUATION_TOKEN, so moving the conversion into the arm that consumes it leaves every pinned response unchanged.

## Steps to Reproduce

1. CreateStream(StreamName="probe", DataRetentionInHours=1) on the Kinesis Video control plane, then GetDataEndpoint(APIName=PUT_MEDIA) and GetDataEndpoint(APIName=GET_MEDIA) for it.
2. POST /putMedia at the announced write address with a container carrying one Cluster, so the stream's media log holds fragment number 1.
3. POST /getMedia at the announced read address with {"StreamName":"probe","StartSelector":{"StartSelectorType":"EARLIEST","StartTimestamp":1.0e16}}. Observe 400 InvalidArgumentException "StartSelector.StartTimestamp is out of range." — expected 200 with the earliest chunk, because an EARLIEST read resolves its cursor from no timestamp at all (src/ops/get_media.rs:1278).
4. Contrast with the other unread companion: POST /getMedia with {"StreamName":"probe","StartSelector":{"StartSelectorType":"EARLIEST","ContinuationToken":"not-a-token-we-minted"}}. Observe 200 with the stream's chunks — the member the selector type does not read is ignored, which is what the handler's "NOW / EARLIEST take nothing further" comment states for both.
