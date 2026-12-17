Issue-Source: trace-sweep-divergence
Issue-Trace: s3-cors-documents-and-origin-reads
Issue-Step: task#8
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: s3-cors-documents-and-origin-reads
Issue-Shape-Id: com.amazonaws.s3#AmazonS3
Issue-Key: s3|GetObject|2xx->4xx|$headers.access-control-allow-credentials
Issue-Key: s3|GetObject|2xx->4xx|$headers.access-control-allow-methods
Issue-Key: s3|GetObject|2xx->4xx|$headers.access-control-allow-origin
Issue-Key: s3|GetObject|2xx->4xx|$headers.access-control-expose-headers
Issue-Key: s3|GetObject|2xx->4xx|$headers.access-control-max-age
Issue-Key: s3|GetObject|2xx->4xx|$headers.vary
Issue-Key: s3|HeadObject|2xx->4xx|$headers.access-control-allow-credentials
Issue-Key: s3|HeadObject|2xx->4xx|$headers.access-control-allow-headers
Issue-Key: s3|HeadObject|2xx->4xx|$headers.access-control-allow-methods
Issue-Key: s3|HeadObject|2xx->4xx|$headers.access-control-allow-origin
Issue-Key: s3|HeadObject|2xx->4xx|$headers.access-control-expose-headers
Issue-Key: s3|HeadObject|2xx->4xx|$headers.access-control-max-age
Issue-Key: s3|HeadObject|2xx->4xx|$headers.vary
Issue-Key: s3|GetObject|2xx->4xx|$headers.access-control-allow-headers
Issue-Key: s3|HeadObject|2xx->4xx|$headers.x-amz-checksum-crc32
Issue-Key: s3|HeadObject|2xx->4xx|$headers.x-amz-checksum-type
Issue-Related: 20261128T022809Z-s3-rejects-every-signed-request-that-carries-an.md
Issue-Related: 20261128T022809Z-s3-rejects-signed-requests-whose-header-values-carry.md
Issue-Related: 20261217T091649Z-s3-loses-object-state-after-a-write-reads.md
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.s3#AmazonS3
Issue-Commit: 7335d759b0cd7c46e60a488b9da5cbefdc40143e

# s3 object reads carrying an Origin header are refused and omit CORS response headers

> _Note: this issue was identified against the code base at commit `7335d759b0cd7c46e60a488b9da5cbefdc40143e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetObject

## Description
Six net-new causes with one root: a signed object read that also carries an Origin header is refused 403, and no CORS response headers are emitted even on the reads that do succeed. S3 models no errors, so the AWS sides are recorded behavior only. AWS: a signed GET/HEAD with an Origin that matches a rule of the bucket's CORS configuration answers 200 (or 206 for a Range read) with the object body and, in addition to the object's own headers (last-modified, etag, x-amz-checksum-crc32, x-amz-checksum-type, x-amz-server-side-encryption, accept-ranges, content-type, cache-control, content-range), the CORS headers derived from the matched rule: access-control-allow-origin echoing the request's Origin, access-control-allow-methods from the rule's AllowedMethods, access-control-allow-headers from AllowedHeaders, access-control-expose-headers from ExposeHeaders, access-control-max-age from MaxAgeSeconds, access-control-allow-credentials 'true', and vary (Smithy: CORSRule members AllowedMethods/AllowedOrigins required, AllowedHeaders/ExposeHeaders/MaxAgeSeconds optional). Emulator: 403 'InvalidAccessKeyId', 'The AWS Access Key Id you provided does not exist in our records.' with an application/xml body, i.e. the Origin header is swept into the signature/credential path and the request is never authorised, and in the cases where only headers are asserted none of the CORS headers is present. Two open issues report the same signing-side symptom for other steps — 20261128T022809Z-s3-rejects-every-signed-request-that-carries-an.md and 20261128T022809Z-s3-rejects-signed-requests-whose-header-values-carry.md — and the replay marks a sibling step (s3-cors-documents-and-origin-reads#task#10) as owned by them; the six steps below are NOT owned by either and are filed here.

Cause 1 of 6: GetObject with a matching Origin. AWS 200 + body + access-control-* + vary; emulator 403 InvalidAccessKeyId. Fix: the signature/credential path must ignore Origin, and the GetObject response builder must add the CORS headers from the matched rule. Traces: s3-cors-documents-and-origin-reads#task#8 (+1 step).

Cause 2 of 6: HeadObject with a matching Origin (subdomain origin). AWS 200 + access-control-allow-origin 'https://a.b.example.com' + allow-methods/allow-headers/expose-headers/max-age/allow-credentials/vary; emulator 403, headers absent. Fix: HeadObject response builder + signing path. Traces: ...#task#9.

Cause 3 of 6: GetObject whose matched rule has no ExposeHeaders/MaxAgeSeconds. AWS 200 + the rule's subset of CORS headers; emulator 403. Fix: as cause 1 — the header set must follow the matched rule, not a fixed list. Traces: ...#task#11.

Cause 4 of 6: HeadObject with a wildcard-matched Origin. AWS 200 + CORS headers; emulator 403. Traces: ...#task#16.

Cause 5 of 6: GetObject with Range and an Origin. AWS 206 + content-range 'bytes <first>-<last>/<size>' + cache-control + CORS headers; emulator 403. Traces: ...#task#17.

Cause 6 of 6: GetObject with an Origin matched by a later rule in the configuration. AWS 200 + access-control-allow-origin echoing that Origin; emulator 403. Fix: rule matching must scan all rules. Traces: ...#task#27.

Why: this is the whole browser path. A web client reading an object from S3 is refused with a credential error for a request whose credentials are valid, and even when a read succeeds the browser blocks the response because access-control-allow-origin is absent — so no browser-based upload or download works against the emulator.

## Evidence
Six mismatch clusters (expected -> actual):
1. s3-cors-documents-and-origin-reads#task#8 GetObject: 200 'hello' + access-control-allow-origin 'https://www.example.com', access-control-allow-methods, access-control-expose-headers, access-control-max-age '600', access-control-allow-credentials 'true', vary -> 403 InvalidAccessKeyId, all absent (2 steps).
2. ...#task#9 HeadObject: 200 + access-control-allow-origin 'https://a.b.example.com' (+ allow-headers) -> 403.
3. ...#task#11 GetObject: 200 + allow-origin 'https://up.example.com', allow-methods, allow-headers, allow-credentials, vary -> 403.
4. ...#task#16 HeadObject: 200 + allow-origin 'https://www.example.com' + max-age '600' -> 403.
5. ...#task#17 GetObject: 206 'el' + content-range 'bytes 1-2/5' + cache-control 'no-cache' + CORS headers -> 403.
6. ...#task#27 GetObject: 200 + allow-origin 'https://o99.example.com' -> 403.

## Steps to Reproduce
Replay the listed fixture steps. Equivalently: PUT a CORS configuration allowing an origin, PUT an object, then issue a SigV4-signed GET for that object with an Origin header matching the rule — AWS answers 200 with access-control-* headers, the emulator answers 403 InvalidAccessKeyId.
