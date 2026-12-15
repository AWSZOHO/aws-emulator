Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudfront__dynamodb__lambda.deep-cloudfront-3-cf-origin-edge-generates-viewer-country-and-forwarded-proto cloudfront__dynamodb__lambda.deep-cloudfront-3-cf-origin-viewer-spoofed-edge-headers-rejected-at-the-edge
Issue-Key: cloudfront__dynamodb__lambda.deep-cloudfront-3-cf-origin-edge-generates-viewer-country-and-forwarded-proto|_get#1|ConnectionError|r = session.get(_url, headers={**(h), **_route}, timeout=20, stream=True)
Issue-Key: cloudfront__dynamodb__lambda.deep-cloudfront-3-cf-origin-viewer-spoofed-edge-headers-rejected-at-the-edge|_get#1|ConnectionError|r = session.get(_url, headers={**(h), **_route}, timeout=20, stream=True)
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.cloudfront#Cloudfront2020_05_31 com.amazonaws.dynamodb#DynamoDB_20120810 com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 65ddd3b81b2316b1f6bcb0ff601bd45b69e46ae9

# cloudfront__dynamodb__lambda: the distribution's edge now serves HTTPS but refuses a plain-HTTP viewer with a TLS fatal alert, so CloudFront-Forwarded-Proto: http can never be produced

> _Note: this issue was identified against the code base at commit `65ddd3b81b2316b1f6bcb0ff601bd45b69e46ae9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDistribution (edge data plane)

## Description
Cause 1 of 1: the edge listener of a Deployed distribution speaks TLS only; a viewer request made over plain HTTP to the published edge domain is answered with a TLS alert record instead of an HTTP response.

AWS: recorded behavior only — a distribution whose cache behaviours use the default ViewerProtocolPolicy accepts viewer requests on both http and https. CloudFront serves the plain-http request and the origin receives the generated header CloudFront-Forwarded-Proto: http (and the same CloudFront-Viewer-Country as the https leg from the same viewer), so a viewer-supplied CloudFront-Forwarded-Proto: https on a plain-http request is overwritten with http.
Emulator: the https legs of both checks are served (the edge warm-up reached HTTP 200 and the https assertions passed), but the very first plain-http GET to the same edge domain aborts the connection with the bytes 15 03 03 00 02 02 32 — a TLS fatal alert (level fatal, description 50) — so the HTTP client fails with ConnectionError('Connection aborted.', BadStatusLine('\x15\x03\x03\x00\x02\x022')) and no HTTP status, headers or body are ever produced. This is not the earlier "edge serves nothing" defect filed as 20261105T111951Z-cloudfront-dynamodb-lambda-a-deployed-distribution-never-serves.md: the edge does now answer, but only over TLS.
Why: every viewer that reaches a distribution over http — HTTP→HTTPS redirect testing, health checkers, old clients, and any origin logic keyed on CloudFront-Forwarded-Proto — gets a transport-level failure rather than a response, and the http half of the forwarded-proto contract (including the rule that a spoofed CloudFront-Forwarded-Proto must be overwritten with the real viewer scheme) is unreachable.
Fix: the distribution edge listener in the CloudFront data-plane front door — accept cleartext HTTP on the published edge address in addition to TLS, and set CloudFront-Forwarded-Proto from the actual viewer scheme.
Traces: both checks fail on their plain-http leg with the identical TLS alert; see the check sources' `_get(ctx, session, f"http://{domain}/edge/plain")` and `_get(ctx, session, f"http://{domain}/edge/spoof-http", headers={"CloudFront-Forwarded-Proto": "https"})`.

## Evidence
Expected: the plain-http GET returns 200 and the echo origin reports headers cloudfront-forwarded-proto == 'http' and the same cloudfront-viewer-country as the https leg; for the spoof leg, a viewer-sent CloudFront-Forwarded-Proto: https over plain http must be overwritten with 'http'.
Actual (both checks, verdict [error]):
  File "sessions.py", line 784, in send / File "adapters.py", line 711, in send
  requests.exceptions.ConnectionError: ('Connection aborted.', BadStatusLine('\x15\x03\x03\x00\x02\x022'))
The response bytes 0x15 0x03 0x03 0x00 0x02 0x02 0x32 are a TLS alert record, not an HTTP status line. The preceding https requests in the same session succeeded (the country/forwarded-proto assertions on the https leg were not reached as failures).

## Steps to Reproduce
1. CreateDistribution with a custom origin (https-only) and a cache behaviour on /edge/* using an origin request policy that forwards all viewer headers; wait for Deployed.
2. GET https://<edge-domain>/edge/secure — served, origin sees CloudFront-Forwarded-Proto: https.
3. GET http://<edge-domain>/edge/plain (plain HTTP, same session) — the connection is aborted with a TLS fatal alert instead of an HTTP response.
4. Repeat step 3 sending the header CloudFront-Forwarded-Proto: https — AWS overwrites it with 'http' at the origin; the emulator never answers.
