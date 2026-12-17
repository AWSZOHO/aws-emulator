Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.kinesisvideomedia#AWSAcuityInletService
Issue-Commit: 541d187866c059d1bbbf6ed5618162e05345f06c

# NOW start selector delivers every chunk that shares the newest server timestamp, so it collapses into EARLIEST for a stream written by one PutMedia session

_Filed: 2026-12-17T20:14:26Z_
_Operation: GetMedia | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `541d187866c059d1bbbf6ed5618162e05345f06c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`StartSelectorType=NOW` is modelled as "Start with the latest chunk on the stream" — one chunk, the newest — and the model lists it beside `EARLIEST` ("Start with earliest available chunk on the stream") as a distinct starting point.

The handler resolves NOW by taking the greatest SERVER timestamp the log holds and then starting the session at the LOWEST index of every fragment carrying that stamp (`cursor_from_stamp`). That is not the latest chunk whenever more than one fragment shares the newest server-millisecond — and this crate's own ingest plane guarantees exactly that for every producer session: `POST /putMedia` reads one `received_at` and writes it as the `server_timestamp` of every fragment the request takes.

Consequence: for a stream a producer filled with a single `/putMedia` request (the ordinary producer path, up to `MAX_CLUSTERS_PER_REQUEST` = 1024 fragments), every fragment carries the same server stamp, the NOW cursor lands on index 0, and NOW answers the WHOLE log — byte-for-byte the same payload an `EARLIEST` read answers. A client asking for the live edge of the stream is handed the entire retained backlog (bounded only by the session's 25 MB) instead of the newest chunk. More generally, after N ingest requests, NOW starts at the FIRST fragment of the last request rather than at its newest one.

The crate does hold a finer receive ordering than the shared server stamp: a fragment number is minted in receive order (`MediaStream::next_fragment_number`), and `get_media` already orders delivery by it (`fragment_number_order`), so the handler has the information to tell which of the fragments sharing one server-millisecond is the latest and resolves the cursor from the coarser proxy instead.

Note: `tests/all/get_media_now_selector.rs` pins the current behaviour in one row, and that row's own case name states the triggering condition ("as one ingest session stamps them"); its stated reason is an interpretation of the same model sentence, which says "the latest chunk", singular.

## Evidence

Smithy, `StartSelector$StartSelectorType` (smithy_query doc): "NOW - Start with the latest chunk on the stream." and, beside it, "EARLIEST - Start with earliest available chunk on the stream."

Handler — services/service-com-amazonaws-kinesisvideomedia-awsacuityinletservice/src/ops/get_media.rs:1304-1308:
```
                "NOW" => SessionStart::At(cursor_from_stamp(
                    fragments,
                    server_millis_of,
                    newest_server_millis,
                )),
```
and the rule that cursor applies, get_media.rs:598-602: "The chunks that CONTAIN the instant `wanted` are the ones carrying the newest stamp that is not after it, and the session delivers them and everything stamped later, so a run of fragments sharing one instant is delivered whole rather than reduced to its newest member." — implemented at get_media.rs:608-619, which returns `cursor_delivering(fragments, |f| stamp(f) >= covering)`, i.e. the LOWEST index carrying the newest stamp.

The crate's own ingest guarantees that shared stamp — src/service/put_media.rs:309-311:
```
        // ONE instant dates everything this session persists: the server timestamp of
        // every fragment it takes.
        let received_at = SystemTime::now();
```
and src/service/put_media.rs:470-474, once per Cluster of the request:
```
                state::ProducedFragment {
                    chunk: cluster.document,
                    producer_timestamp: producer_instant,
                    server_timestamp: received_at,
```

The receive ordering the handler does not use — src/state.rs:119-121: "the other stamp a fragment carries — the instant this service RECEIVED it — does not run with the index, and neither does the fragment NUMBER, which is minted in that same receive order".

Test coverage: tests/all/get_media_now_selector.rs:210-214 pins the symptom and names its cause:
```
        Row {
            case: "two chunks share the newest receive instant, as one ingest session stamps them",
            received: &[(10_000, 10_000), (30_000, 20_000), (20_000, 20_000)],
            delivered: &[2, 3],
        },
```
The main suite does not catch it: tests/all/get_media.rs:137-139 seeds each fragment with a DISTINCT server stamp (`server_millis(index) = producer_millis(index) + SERVER_LAG_MILLIS`) through `put_fragment`, so its NOW row never meets the shared-stamp case the real ingest plane always produces.

## Steps to Reproduce

1. Create a stream through the Kinesis Video control plane: POST /createStream {"StreamName":"probe"} and note the StreamARN.
2. Produce three fragments in ONE ingest session: POST /putMedia at the announced PUT_MEDIA address with headers x-amzn-stream-name: probe, x-amzn-fragment-timecode-type: RELATIVE, x-amzn-producer-start-timestamp: <epoch seconds>, x-amz-content-sha256: UNSIGNED-PAYLOAD and a Matroska body carrying three Clusters (timecodes 10000, 20000, 30000). All three fragments are stored with the same server_timestamp (`received_at`).
3. POST /getMedia {"StreamName":"probe","StartSelector":{"StartSelectorType":"NOW"}} and read the AWS_KINESISVIDEO_FRAGMENT_NUMBER tags of the payload.
4. Expected per the model ("NOW - Start with the latest chunk on the stream"): the payload starts with the latest chunk, fragment 3. Actual: the payload carries fragments 1, 2 and 3.
5. POST /getMedia {"StreamName":"probe","StartSelector":{"StartSelectorType":"EARLIEST"}} and compare: the two payloads are identical, so NOW and EARLIEST name the same starting chunk for this stream.
