Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: s3.get-object-response-names-amazons3-as-its-server s3.head-object-response-names-amazons3-as-its-server s3.get-object-of-a-missing-key-rejected-with-server-amazons3 s3.head-bucket-and-get-object-scoped-to-another-region-rejected s3.slash-only-object-keys-round-trip-in-path-style-without-touching-bucket s3.delete-object-on-slash-key-beside-folder-object-leaves-bucket-and-folder s3.s3-website-hosting-bare-folder-path-redirects-to-trailing-slash s3.s3-website-hosting-missing-key-with-no-error-document-is-rejected-with-the-default-error-page s3.s3-website-hosting-redirect-all-requests-to-answers-301-to-the-target-host s3.presigned-url-signed-for-host-only-refuses-unsigned-x-amz-headers s3.presigned-urls-ignore-unsigned-browser-headers-tampered-signature-rejected s3.raw-plus-in-hand-signed-put-path-is-signed-and-stored-as-a-space s3.post-object-form-field-missing-from-the-policy-rejected s3.restore-status-in-listings-follows-the-restored-version
Issue-Shape-Id: com.amazonaws.s3#AmazonS3
Issue-Key: s3.get-object-response-names-amazons3-as-its-server|run#12|AssertionError|assert headers.get("server") == "AmazonS3", (
Issue-Key: s3.head-object-response-names-amazons3-as-its-server|run#11|AssertionError|assert headers.get("server") == "AmazonS3", (
Issue-Key: s3.get-object-of-a-missing-key-rejected-with-server-amazons3|run#10|AssertionError|assert control_server == "AmazonS3", f"the 200 answer named Server {control_server!r}"
Issue-Key: s3.head-bucket-and-get-object-scoped-to-another-region-rejected|run#20|AssertionError|assert head_bad.status_code == 400, (
Issue-Key: s3.slash-only-object-keys-round-trip-in-path-style-without-touching-bucket|_refusal#10|AssertionError|raise AssertionError(f"expected the call to be refused, but it succeeded: {result!r}")
Issue-Key: s3|DeleteObject|BucketNotEmpty
Issue-Key: s3.s3-website-hosting-bare-folder-path-redirects-to-trailing-slash|_website_base_url#7|CapabilityNotOffered|candidates = ctx.s3_website_urls([f"http://{bucket}.s3-website-{ctx.region}.amazonaws.com",
Issue-Key: s3.s3-website-hosting-missing-key-with-no-error-document-is-rejected-with-the-default-error-page|_website_base_url#9|CapabilityNotOffered|candidates = ctx.s3_website_urls([f"http://{bucket}.s3-website-{ctx.region}.amazonaws.com",
Issue-Key: s3.s3-website-hosting-redirect-all-requests-to-answers-301-to-the-target-host|_website_base_url#9|CapabilityNotOffered|candidates = ctx.s3_website_urls([f"http://{bucket}.s3-website-{ctx.region}.amazonaws.com",
Issue-Key: s3.presigned-url-signed-for-host-only-refuses-unsigned-x-amz-headers|run#12|AssertionError|assert got == (403, "AccessDenied", _NOT_SIGNED, name), (
Issue-Key: s3.presigned-urls-ignore-unsigned-browser-headers-tampered-signature-rejected|run#17|AssertionError|assert status == 200, f"presigned PUT with browser headers and Origin answered {status}: {raw!r}"
Issue-Key: s3.raw-plus-in-hand-signed-put-path-is-signed-and-stored-as-a-space|_exercise#6|AssertionError|assert status == 403, (
Issue-Key: s3.post-object-form-field-missing-from-the-policy-rejected|_refusal#15|AssertionError|raise AssertionError(f"the upload was expected to be refused but answered {status}: {body!r}")
Issue-Key: s3|ListObjectVersions|NotImplemented
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.s3#AmazonS3
Issue-Commit: 52bd24759de4ffb5143a7c74fcd8724d6d6a62e2

# s3: 9 net-new causes in response headers, request routing, signing and the website/listing surfaces

> _Note: this issue was identified against the code base at commit `52bd24759de4ffb5143a7c74fcd8724d6d6a62e2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetObject

## Description
Nine independent defects in S3's edge behaviour — response headers, host/region scoping, key routing, signing and the website endpoint.

Cause 1 of 9: no S3 response carries the `Server: AmazonS3` header.
AWS: recorded behavior only — every REST answer from S3, success or refusal, carries `Server: AmazonS3` (the value is the fixed string `AmazonS3`).
Emulator: GetObject 200, GetObject 404 and HeadObject 200 all answer with no `Server` header (the header list is `accept-ranges, content-length, content-type, date, etag, last-modified, x-amz-checksum-*, x-amz-id-2, x-amz-request-id, x-amz-server-side-encryption`).
Why: clients, proxies and log pipelines that identify an S3 answer by its `Server` header cannot. (The CloudFront-origin manifestation is filed separately under `cloudfront__s3`.)
Fix: the S3 REST response serializer — emit `Server: AmazonS3` on every response.
Traces: s3.get-object-response-names-amazons3-as-its-server, s3.head-object-response-names-amazons3-as-its-server, s3.get-object-of-a-missing-key-rejected-with-server-amazons3.

Cause 2 of 9: a request whose credential scope names another region is served instead of refused.
AWS: recorded behavior only — HeadBucket (and GetObject) signed for `us-east-1` but sent to the `us-west-2` endpoint is refused with HTTP 400; the same request signed for the endpoint's own region is served.
Emulator: answers HTTP 200 for the mis-scoped request.
Why: region-scoping is not enforced, so a misconfigured client silently reads from the wrong regional endpoint and never learns its signing region is wrong.
Fix: the SigV4 credential-scope check in the S3 request router.
Traces: s3.head-bucket-and-get-object-scoped-to-another-region-rejected.

Cause 3 of 9: object keys consisting only of slashes are routed to bucket-level operations.
AWS: recorded behavior only — in path style, `PUT/HEAD/DELETE /<bucket>//` and similar slash-only keys address an OBJECT whose key is the slashes: the object round-trips and the bucket itself is untouched; a HeadObject on an absent slash-only key is refused as a missing key, and DeleteObject on one deletes the object (never the bucket).
Emulator: HeadObject on a slash-only key returns 200 with BUCKET metadata (`x-amz-bucket-arn`, `x-amz-bucket-region`, `x-amz-access-point-alias`) instead of refusing, and DeleteObject on a slash-only key answers `BucketNotEmpty` / `The bucket you tried to delete is not empty` — i.e. the request was dispatched to DeleteBucket.
Why: slash-prefixed and slash-only keys (common in generated layouts) are unaddressable and, worse, object deletes are interpreted as bucket deletes.
Fix: the S3 request router's bucket-vs-object URI split for keys made only of `/`.
Traces: s3.slash-only-object-keys-round-trip-in-path-style-without-touching-bucket, s3.delete-object-on-slash-key-beside-folder-object-leaves-bucket-and-folder.

Cause 4 of 9: the emulator serves no S3 static-website endpoint.
AWS: recorded behavior only — a bucket with a WebsiteConfiguration answers at `<bucket>.s3-website-<region>.amazonaws.com`: a bare folder path redirects with a 3xx to the trailing-slash form; a missing key with no error document is refused with S3's default error page; and `RedirectAllRequestsTo` answers 301 to the configured host.
Emulator: the run names no website endpoint — `CapabilityNotOffered: the emulator offers no S3 website endpoint`, so none of the three behaviours can be exercised.
Why: static-website hosting is entirely absent. The open issue 20261126T115748Z-s3-the-static-website-data-plane-is-unreachable.md carries other website checks but not these three replay keys.
Fix: the S3 website data plane — advertise and serve a website endpoint host, then implement folder redirects, the default error page and redirect-all-requests.
Traces: s3.s3-website-hosting-bare-folder-path-redirects-to-trailing-slash, s3.s3-website-hosting-missing-key-with-no-error-document-is-rejected-with-the-default-error-page, s3.s3-website-hosting-redirect-all-requests-to-answers-301-to-the-target-host.

Cause 5 of 9: the refusal of an unsigned `x-amz-*` header on a host-only presigned URL uses the wrong sentence.
AWS: recorded behavior only — a presigned PUT signed for host only, sent with an additional unsigned `x-amz-meta-*` header, is refused 403 `AccessDenied` whose message names the offending header, and the response identifies that header name; the fixed text is AWS's `There were headers present in the request which were not signed` form followed by the header name it rejected.
Emulator: answers 403 `AccessDenied` with `There were headers present in the request which were not signed` and no header name at all (the name field is None).
Why: a caller cannot tell which header broke the signature.
Fix: the SigV4 presigned-request validator's refusal message — include the unsigned header's name.
Traces: s3.presigned-url-signed-for-host-only-refuses-unsigned-x-amz-headers.

Cause 6 of 9: a presigned PUT carrying ordinary browser headers is refused with InvalidAccessKeyId.
AWS: recorded behavior only — a presigned PUT whose request adds browser-supplied headers (Origin, Referer, User-Agent, Accept…) that are not part of the signature is SERVED (HTTP 200): those headers are ignored by the signature. Only a tampered signature is refused.
Emulator: answers 403 with `<Code>InvalidAccessKeyId</Code><Message>The AWS Access Key Id you provided does not exist in our records.</Message>`.
Why: every browser upload through a presigned URL fails, and the error blames the access key rather than anything in the request.
Fix: the presigned-URL signature verification — the canonical-request header set must ignore unsigned browser headers, and an unmatched signature must not be reported as an unknown access key.
Traces: s3.presigned-urls-ignore-unsigned-browser-headers-tampered-signature-rejected.

Cause 7 of 9: a raw `+` in a hand-signed path-style PUT path is accepted when it was signed as `%2B`.
AWS: recorded behavior only — when the canonical request signed `a%2Bb` but the wire path carries the raw `a+b`, S3 refuses the request with HTTP 403 (the signature does not cover the sent path); the key `a+b` is stored only when the path is signed as sent, and `+` is never decoded to a space in the object key.
Emulator: answers HTTP 200 for the path-style request whose raw `a+b` was signed over `a%2Bb`.
Why: the signature does not actually bind the request path, so a path can be altered in flight without invalidating the signature.
Fix: the SigV4 canonical-URI construction/verification for the path-style object key.
Traces: s3.raw-plus-in-hand-signed-put-path-is-signed-and-stored-as-a-space.

Cause 8 of 9: POST Object accepts a form field that the policy does not cover.
AWS: recorded behavior only — a browser form POST whose form carries a field absent from the signed policy document is refused with 403 and no object is stored (a following HeadObject on that key answers 404).
Emulator: answers HTTP 204 with an empty body and stores the object.
Why: the policy's field allow-list is unenforced, so a browser can add arbitrary fields (including metadata and ACL fields) to a presigned POST.
Fix: the POST Object handler's policy-conditions check over the submitted form fields.
Traces: s3.post-object-form-field-missing-from-the-policy-rejected.

Cause 9 of 9: ListObjectVersions refuses any request carrying `x-amz-optional-object-attributes`.
AWS: Smithy — ListObjectVersions models `OptionalObjectAttributes` on header `x-amz-optional-object-attributes`; with `RestoreStatus` requested, each listed version carries its `RestoreStatus`, which follows the version that was restored.
Emulator: answers `NotImplemented` / `operation ListObjectVersions with x-amz-optional-object-attributes is scaffolded but not implemented in this emulator`.
Why: there is no way to read restore status from a listing, which is the only bulk way to find restored archival versions.
Fix: ListObjectVersions' handler — honour the OptionalObjectAttributes header and serialize RestoreStatus per version.
Traces: s3.restore-status-in-listings-follows-the-restored-version.

## Evidence
Cause 1 — `AssertionError: GetObject answered with Server None, expected 'AmazonS3'`, `HeadObject answered with Server None`, `the 200 answer named Server None`.
Cause 2 — `AssertionError: HeadBucket scoped to 'us-east-1' at the 'us-west-2' endpoint answered 200, expected 400`.
Cause 3 — `AssertionError: expected the call to be refused, but it succeeded: {... 'x-amz-bucket-arn': 'arn:aws:s3:::<bucket>', 'x-amz-bucket-region': 'us-west-2', 'x-amz-access-point-alias': 'false' ...}` and `ClientError: An error occurred (BucketNotEmpty) when calling the DeleteObject operation: The bucket you tried to delete is not empty`.
Cause 4 — `CapabilityNotOffered: the emulator offers no S3 website endpoint (the run names no website endpoint template: s3_website_url=, SIMPARITY_S3_WEBSITE_URL)` in three checks.
Cause 5 — got `(403, 'AccessDenied', 'There were headers present in the request which were not signed', None)`, expected the same code with the offending header named.
Cause 6 — `AssertionError: presigned PUT with browser headers and Origin answered 403: b'<Error><Code>InvalidAccessKeyId</Code><Message>The AWS Access Key Id you provided does not exist in our records.</Message>...'`, expected 200.
Cause 7 — `AssertionError: path-style: a raw a+b signed over 'a%2Bb' answered 200, expected 403`.
Cause 8 — `AssertionError: the upload was expected to be refused but answered 204: b''`.
Cause 9 — `ClientError: An error occurred (NotImplemented) when calling the ListObjectVersions operation: operation ListObjectVersions with x-amz-optional-object-attributes is scaffolded but not implemented in this emulator`.

## Steps to Reproduce
1. PutObject then GetObject/HeadObject and inspect the response headers; GetObject a missing key — no `Server` header (cause 1).
2. Send a HeadBucket signed with credential scope `us-east-1` to the `us-west-2` endpoint (cause 2).
3. Path-style PUT/HEAD/DELETE an object whose key is only slashes, beside a `folder/` object (cause 3).
4. PutBucketWebsite and fetch the bucket's website endpoint (cause 4).
5. Presign a PUT for host only and send it with an extra `x-amz-meta-note` header (cause 5); presign a PUT and send it with Origin/Referer/User-Agent (cause 6).
6. Hand-sign a path-style PUT whose canonical URI encodes `a%2Bb` and send the raw `a+b` path (cause 7).
7. POST Object with a form field absent from the signed policy (cause 8).
8. ListObjectVersions with OptionalObjectAttributes=['RestoreStatus'] (cause 9).
