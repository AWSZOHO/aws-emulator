Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudfront__s3.e2e-invalidate-cloudfront-cache-lifecycle cloudfront__s3.invalidation-refreshes-once-and-the-edge-re-caches-the-updated-object cloudfront__s3.cache-tag-invalidation-refreshes-the-tagged-object-and-spares-the-untagged-one cloudfront__s3.cache-tag-invalidation-of-an-unmatched-tag-evicts-nothing
Issue-Key: cloudfront__s3.e2e-invalidate-cloudfront-cache-lifecycle|phase#8|_PhaseError|raise _PhaseError(
Issue-Key: cloudfront__s3.invalidation-refreshes-once-and-the-edge-re-caches-the-updated-object|_get_until#21|Timeout|time.sleep(5)
Issue-Key: cloudfront__s3.cache-tag-invalidation-refreshes-the-tagged-object-and-spares-the-untagged-one|_get_until#13|Timeout|raise AssertionError(f"{description} not observed within {max_attempts} attempts; last {last!r}")
Issue-Key: cloudfront__s3.cache-tag-invalidation-of-an-unmatched-tag-evicts-nothing|_get_until#13|Timeout|raise AssertionError(f"{description} not observed within {max_attempts} attempts; last {last!r}")
Issue-Finder-Service: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Trace-Services: com.amazonaws.cloudfront#Cloudfront2020_05_31 com.amazonaws.s3#AmazonS3
Issue-Commit: 4868b925efb4e0f59f262398da043d2618017df2

# cloudfront__s3: 3 net-new causes — the e2e invalidation lifecycle aborts in its deploy phase on a TLS alert, and neither path invalidation nor cache-tag invalidation ever settles at the edge

> _Note: this issue was identified against the code base at commit `4868b925efb4e0f59f262398da043d2618017df2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateInvalidation

## Description
Three distinct root causes in the S3-origin invalidation surface. None is marked ALREADY FILED or OWNED (the fifth cloudfront__s3 failure, obs-cloudfront-3-standard-log-fields..., is OWNED and excluded; the CORS failure is filed separately because it reopens a resolved issue).

Cause 1 of 3: the deploy phase of the invalidation lifecycle aborts because the edge answers a cleartext HTTP viewer request with a TLS fatal alert instead of an HTTP response.
AWS: recorded behavior only for the transport; the modeled rule is `ViewerProtocolPolicy` (enum: allow-all, https-only, redirect-to-https). A Deployed distribution's edge accepts viewer requests over cleartext HTTP and answers them per that policy — served for allow-all, 301/302 to https for redirect-to-https, CloudFront's 403 error page for https-only. The viewer always gets an HTTP response, so the lifecycle's phase-1 warm-up fetch of the origin object succeeds.
Emulator: phase 1 of 7 (deploy) fails with `BadStatusLine:  2` — the connection is aborted after the bytes `15 03 03 00 02 02 32`, a TLS alert record (level fatal, description 50) whose printable tail ' 2' is what http.client tried to parse as a status line. No status, headers or body are produced and the remaining six phases never run. The identical byte sequence is shown in full by cloudfront.https-only-and-disallowed-method-rejected-at-edge. The same transport fault is filed for another service's checks as 20261213T223504Z-cloudfront-dynamodb-lambda-the-distribution-s-edge-now.md, which carries only those two check ids and so does not own this one.
Why: the whole deploy-to-destroy invalidation lifecycle is unobservable, and any viewer arriving at the edge over HTTP gets a transport failure rather than the response AWS returns.
Fix: the CloudFront edge data-plane front door / distribution edge listener — accept cleartext HTTP on the published edge address in addition to TLS, and dispatch on the cache behavior's ViewerProtocolPolicy.
Traces: cloudfront__s3.e2e-invalidate-cloudfront-cache-lifecycle.

Cause 2 of 3: path invalidation never refreshes the edge — the check consumes its entire per-check budget.
AWS: recorded behavior only. With an S3 origin and a cache policy that gives a real TTL floor, a GET through the edge is served from cache after the origin object changes; `CreateInvalidation` with the object's path makes the next GET revalidate exactly once, returning the updated body, and the edge then re-caches that body so subsequent GETs are served as cache hits. The invalidation itself goes InProgress then Completed.
Emulator: the check is killed at the 60.0 s per-check cap having reached no assertion — the refresh after the invalidation never becomes observable.
Why: invalidation is how every CloudFront user publishes a change. A client that invalidates and then polls the edge for the new body never sees it, so cache-refresh correctness cannot be relied on or tested.
Fix: the invalidation completion path in CloudFront state plus cache-entry eviction and re-population in the CloudFront edge data plane for an S3 origin.
Traces: cloudfront__s3.invalidation-refreshes-once-and-the-edge-re-caches-the-updated-object.

Cause 3 of 3: cache-tag invalidation never settles at the edge, in either the matched or the unmatched direction.
AWS: recorded behavior only. With a distribution's CacheTagConfig naming the tag header (matching S3's user-metadata echo for a `cache-tag` key, i.e. `x-amz-meta-cache-tag`), an invalidation submitted for a tag evicts exactly the cached objects carrying that tag — the tagged object's next GET revalidates and returns its updated body, while an object carrying a different tag keeps being served from cache. An invalidation for a tag no cached object carries evicts nothing, so every cached object continues to be served unchanged.
Emulator: both checks are killed at the 60.0 s per-check cap having reached no assertion, so neither the positive eviction nor the negative no-op can be observed.
Why: tag-based invalidation is the selective alternative to path invalidation; with no observable effect in either direction a client cannot tell whether a tag invalidation evicted the right objects or over-evicted.
Fix: cache-tag matching and eviction in the CloudFront edge data plane's cache, together with the CacheTagConfig handling in the distribution's state and the invalidation completion path.
Traces: cloudfront__s3.cache-tag-invalidation-refreshes-the-tagged-object-and-spares-the-untagged-one, cloudfront__s3.cache-tag-invalidation-of-an-unmatched-tag-evicts-nothing.

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator built from this checkout (cloudfront__s3 27/33, 6 failed).

Cause 1:
  [error] cloudfront__s3.e2e-invalidate-cloudfront-cache-lifecycle
    File "check_cloudfront__s3_e2e_invalidate_cloudfront_cache_lifecycle.py", line 279, in phase / raise _PhaseError(
    _PhaseError: [phase 1/7 deploy] BadStatusLine:  2
  Expected: the phase-1 warm-up GET through the Deployed distribution's edge returns an HTTP response (status, headers, body), so phases 2–7 can run.
  Actual: the connection is aborted after the TLS alert bytes 0x15 0x03 0x03 0x00 0x02 0x02 0x32 (fatal, description 50); ' 2' is the printable tail http.client reports as the status line. Corroborated byte-for-byte by cloudfront.https-only-and-disallowed-method-rejected-at-edge: BadStatusLine('\x15\x03\x03\x00\x02\x022').

Cause 2:
  [mismatch] cloudfront__s3.invalidation-refreshes-once-and-the-edge-re-caches-the-updated-object
    Error: Check timed out after 60.0s   (GROUP="invalidation-edge")
  Expected: after CreateInvalidation of the object's path, the next edge GET revalidates once and returns the updated body, and the following GETs are cache hits of that body.
  Actual: no assertion reached inside the whole per-check budget.

Cause 3:
  [mismatch] cloudfront__s3.cache-tag-invalidation-refreshes-the-tagged-object-and-spares-the-untagged-one
    Error: Check timed out after 60.0s   (GROUP="cache-tag-invalidation", _CACHE_TAG_HEADER = "x-amz-meta-cache-tag")
  [mismatch] cloudfront__s3.cache-tag-invalidation-of-an-unmatched-tag-evicts-nothing
    Error: Check timed out after 60.0s   (same group and tag header)
  Expected: a tag invalidation evicts only the objects carrying that tag (the tagged object's next GET returns its updated body, the differently-tagged object stays a cache hit); an invalidation for an unmatched tag evicts nothing.
  Actual: neither check reaches an assertion inside its whole per-check budget.

## Steps to Reproduce
1. Clone the repo and boot the emulator built from this checkout; replay the behavioral suite (simparity-behavioral-aws-v1).

Cause 1:
2. Create a private bucket with an object, front it with a distribution (OAC S3 origin), wait for Deployed, and make the first viewer GET of that object through the published edge address over cleartext http:// — the connection is aborted with a TLS fatal alert instead of returning an HTTP response. Re-run cloudfront__s3.e2e-invalidate-cloudfront-cache-lifecycle.

Cause 2:
3. With the same distribution and a cache policy giving a real TTL floor, GET the object through the edge (warm the cache), overwrite the object in S3, confirm the edge still serves the stale body, then CreateInvalidation for that path and poll the edge for the updated body and for a subsequent cache hit on it. Re-run cloudfront__s3.invalidation-refreshes-once-and-the-edge-re-caches-the-updated-object.

Cause 3:
4. Put two objects carrying different values of the x-amz-meta-cache-tag user metadata, set the distribution's CacheTagConfig to that header, warm both at the edge, update both in S3, then submit a tag invalidation for one tag and poll: the tagged object must refresh and the untagged one must stay a hit. Repeat with a tag no cached object carries and confirm nothing is evicted. Re-run cloudfront__s3.cache-tag-invalidation-refreshes-the-tagged-object-and-spares-the-untagged-one and cloudfront__s3.cache-tag-invalidation-of-an-unmatched-tag-evicts-nothing.
