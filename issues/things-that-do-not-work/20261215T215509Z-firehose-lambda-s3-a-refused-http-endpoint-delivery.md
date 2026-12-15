Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: firehose__lambda__s3.firehose-http-endpoint-rejected-batch-is-retried-then-persisted-with-the-endpoint-error-message
Issue-Key: firehose__lambda__s3.firehose-http-endpoint-rejected-batch-is-retried-then-persisted-with-the-endpoint-error-message|run#27|AssertionError|assert received[-1] - received[0] >= 1000, (
Issue-Finder-Service: com.amazonaws.firehose#Firehose_20150804
Issue-Trace-Services: com.amazonaws.firehose#Firehose_20150804 com.amazonaws.lambda#AWSGirApiService com.amazonaws.s3#AmazonS3
Issue-Commit: 879dd4a39f5fe31afa424a2f4f13775a7b544b4b

# firehose__lambda__s3: a refused HTTP-endpoint delivery is reattempted every 500 ms, below the documented 1 s minimum retry backoff

> _Note: this issue was identified against the code base at commit `879dd4a39f5fe31afa424a2f4f13775a7b544b4b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutRecordBatch

## Description
One root cause. Cause count: 1.

=== Cause 1 of 1: the delivery retry span for a buffer an HTTP endpoint refused is half a second, so successive attempts of the same batch are not spaced by the documented backoff ===

AWS: a delivery stream with an `HttpEndpointDestinationConfiguration` POSTs a due buffer to `EndpointConfiguration.Url`; a 5XX answer is RETRIABLE per the HTTP Endpoint Delivery Request and Response Specifications (only 413 is permanent), and Firehose reattempts the SAME batch for as long as `RetryOptions.DurationInSeconds` allows (Smithy: HttpEndpointRetryOptions.DurationInSeconds, HttpEndpointRetryDurationInSeconds @range min 0 max 7200, doc "The total amount of time that Firehose spends on retries. This duration starts after the initial attempt to send data to the custom destination via HTTPS endpoint fails"), then parks the records in the destination's S3 backup / error output with the endpoint's own errorMessage. The model declares no inter-attempt interval; AWS's HTTP-endpoint delivery documentation states the reattempts are backed off, starting at 1 second, so two consecutive attempts of one batch are separated by roughly a second or more and a 60 s retry window produces a handful of attempts, not a burst. Recorded behavior confirms this: the check grades only the weak form — the spread between the first and last refused attempt must be at least 1000 ms.

Emulator: the endpoint DOES receive the batch and DOES see several attempts, but they arrive in a tight burst. The replay recorded three refused attempts at epoch-ms 1797370851366, 1797370851865, 1797370852365 — 499 ms and 500 ms apart, 999 ms end to end — and the check fails with `AssertionError: all 3 refused attempts arrived within 999ms of each other; the documented backoff starts at 1 s, so successive attempts must be at least ~1 s apart`. The spacing is a fixed constant, not a backoff: the crate defines the wait as a flat 500 ms and never grows it between attempts, so with a 60 s retry window a refused batch is hammered at ~2 requests/second for the whole window instead of being backed off.

Why: a client whose HTTP endpoint answers 500 (throttling, a cold receiver, a transient dependency) sees its receiver hit at a rate an order of magnitude above what AWS produces, with no growth in the gap — exactly the load pattern backoff exists to prevent, so a receiver that would recover on AWS stays overwhelmed here. A client measuring attempt timestamps (the standard way to prove retry behaviour, since Firehose exposes no per-attempt API) also reads the wrong cadence, and the number of attempts a given `RetryOptions.DurationInSeconds` yields is far higher than on AWS, so capacity and idempotency assumptions built against AWS are invalid.

Fix: the Firehose delivery clock's retry scheduling — the constant that holds a re-owed buffer off and the place it is applied when a destination refuses a buffer. It must be a per-buffer backoff that starts at ~1 s (and grows with successive failed attempts) rather than one flat sub-second span shared by every re-owed delivery, while still being bounded by the destination's `RetryOptions.DurationInSeconds` window before the records are parked in the backup/error output.

Traces: firehose__lambda__s3.firehose-http-endpoint-rejected-batch-is-retried-then-persisted-with-the-endpoint-error-message. Code citations: services/service-com-amazonaws-firehose-firehose-20150804/src/state/delivery.rs:308 (`pub const DELIVERY_RETRY_SPAN: Duration = Duration::from_millis(500);`, documented as "A CHOSEN span"), delivery.rs:1808 (`stream.delivery_retry_at = Some(now + DELIVERY_RETRY_SPAN);` in the re-owe path), delivery.rs:1572-1575 (`delivery_retry_at` overriding the buffer's due instant), delivery.rs:1838-1846 (the HTTP-endpoint attempt and the `retries_spent` gate). Note: the open issue 20261028T050836Z-firehose-lambda-s3-an-httpendpointdestination-delivery-stream-produces.md covers a stream whose endpoint is never called at all; it does not cover the spacing of attempts once the POST does happen, so it does not cover this.

## Evidence
firehose__lambda__s3.firehose-http-endpoint-rejected-batch-is-retried-then-persisted-with-the-endpoint-error-message [mismatch]:
`AssertionError: all 3 refused attempts arrived within 999ms of each other; the documented backoff starts at 1 s, so successive attempts must be at least ~1 s apart. Timestamps: [1797370851366, 1797370851865, 1797370852365]`
(check file line 189, `assert received[-1] - received[0] >= 1000`).

Progress before the failure: GetCallerIdentity returned a numeric account; CreateBucket; a capture Lambda behind a function URL that records every request it receives into s3://<bucket>/capture/{ok,bad}/ with a `receivedAtMs` stamp and answers 200 for the good access key and 500 (with `errorMessage`) for the bad one; a Firehose delivery role; two HttpEndpointDestination streams differing ONLY in `AccessKey` (good = control leg, bad = treated leg), BufferingHints {SizeInMBs: 1, IntervalInSeconds: 60}, RetryOptions {DurationInSeconds: 60}; both ACTIVE; PutRecordBatch of 2 records on each leg with FailedPutCount 0. The control leg's records reached the endpoint and were `accepted: true`. The treated leg's batch WAS refused and WAS reattempted — at least 2 attempts arrived, all `accepted: false`, all carrying exactly the 2 records that were put, so the retry itself works.

Expected (AWS): the refused attempts of one batch are spread by the documented backoff, which starts at 1 s — so `max(receivedAtMs) - min(receivedAtMs) >= 1000` across the attempts the 60 s retry window produces, and consecutive attempts are ~1 s or more apart.
Actual (emulator): the three refused attempts were 499 ms and 500 ms apart (total spread 999 ms), i.e. a flat 500 ms cadence with no growth. The delta values themselves are per-run, but the 500 ms spacing is the fixed `DELIVERY_RETRY_SPAN` constant, not a run artefact.

## Steps to Reproduce
1. s3.create_bucket(Bucket=b).
2. Deploy a Lambda function with a function URL that, for every request, writes {headers, body, accepted, receivedAtMs} to s3://b/capture/ok/<uuid>.json when the `x-amz-firehose-access-key` header equals GOOD_KEY and to s3://b/capture/bad/<uuid>.json when it equals BAD_KEY; it answers 200 {requestId, timestamp} for GOOD_KEY and 500 {requestId, timestamp, errorMessage: '<nonce>'} for BAD_KEY.
3. Create an IAM role Firehose can assume for that bucket.
4. firehose.create_delivery_stream twice (DeliveryStreamType='DirectPut') with HttpEndpointDestinationConfiguration={'EndpointConfiguration': {'Url': <function url>, 'AccessKey': <GOOD_KEY on one stream, BAD_KEY on the other>}, 'BufferingHints': {'SizeInMBs': 1, 'IntervalInSeconds': 60}, 'RetryOptions': {'DurationInSeconds': 60}, 'RoleARN': <role>, 'S3BackupMode': 'FailedDataOnly', 'S3Configuration': {...'Prefix': 'backup/', 'ErrorOutputPrefix': 'err/!{firehose:error-output-type}/'}}; wait for both to report ACTIVE.
5. firehose.put_record_batch on each stream with the same 2 records -> FailedPutCount 0 on both.
6. Poll s3.list_objects_v2(Bucket=b, Prefix='capture/bad/') until at least 2 captures exist, read each capture's `receivedAtMs`, sort them.
7. Compare the timestamps: on the emulator consecutive attempts are ~500 ms apart (total spread under 1000 ms for three attempts); on AWS the attempts are backed off starting at ~1 s, so the spread across the attempts is >= 1000 ms.
