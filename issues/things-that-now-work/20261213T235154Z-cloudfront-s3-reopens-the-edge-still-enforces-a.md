Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudfront__s3.response-headers-policy-cors-get-granted-disallowed-method-refused
Issue-Key: cloudfront__s3.response-headers-policy-cors-get-granted-disallowed-method-refused|_poll#11|AssertionError|raise AssertionError(f"{description} not answered {want} within {timeout_s}s; last {detail!r}")
Issue-Finder-Service: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Trace-Services: com.amazonaws.cloudfront#Cloudfront2020_05_31 com.amazonaws.s3#AmazonS3
Issue-Commit: 4868b925efb4e0f59f262398da043d2618017df2

# cloudfront__s3 REOPENS: the edge still enforces a CORS response-headers policy as an access gate — a GET carrying an ALLOWED Origin is refused 403 AccessDenied with a control-plane XML error body

> _Note: this issue was identified against the code base at commit `4868b925efb4e0f59f262398da043d2618017df2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetObject (CloudFront edge data plane, ResponseHeadersPolicy CorsConfig)

## Description
REOPENS 20261114T135924Z-cloudfront-s3-the-edge-enforces-a-cors-response-headers-policy.md: its fix left the call refused. That issue recorded the edge refusing a GET whose Origin was NOT on the policy's allow-list with 403 'cross-site origin'; after the fix the edge still refuses — now it refuses a GET whose Origin IS on the allow-list, with 403 AccessDenied. This is not a new defect, it is the same server-side enforcement of a header-only policy surviving in a different direction.

Cause 1 of 1: a CloudFront response-headers policy's CorsConfig is applied as a server-side authorization gate on non-preflight requests, and the refusal is served as the CloudFront control-plane XML ErrorResponse envelope.
AWS: recorded behavior only for the data plane. A `ResponseHeadersPolicy`'s `CorsConfig` only ADDS CORS response headers; it never decides whether a request is served. A plain (non-preflight) GET of an existing object through a distribution whose behavior carries that policy is served 200 with the object body regardless of the Origin header, and when the Origin is on `AccessControlAllowOrigins` the response additionally carries `Access-Control-Allow-Origin: <that origin>` (CORS enforcement is the browser's job, performed on the response, not the edge's). Only the preflight OPTIONS is answered by the policy, and a method outside `AccessControlAllowMethods` is signalled by omitting it from `Access-Control-Allow-Methods` — not by refusing the GET. Separately, when CloudFront's edge does refuse a viewer request it returns its own HTML error page, never the control-plane's `<ErrorResponse xmlns="http://cloudfront.amazonaws.com/doc/2020-05-31/">` envelope, which is a control-plane API serialization.
Emulator: the GET of the object with `Origin` set to an origin the policy explicitly allows is answered `403` with body `<?xml version="1.0"?><ErrorResponse xmlns="http://cloudfront.amazonaws.com/doc/2020-05-31/"><Error><Type>Sender</Type><Code>AccessDenied</Code><Message>Requests a browser sends from another site are r...</Message></Error></ErrorResponse>`, repeatedly, until the check's poll deadline. Two requirements diverge: the status/code (expected 200 with the object body and an Access-Control-Allow-Origin header; got 403 AccessDenied), and the error representation (the control-plane XML ErrorResponse envelope served on the viewer data plane). The message text 'Requests a browser sends from another site are r…' is entirely emulator-authored — AWS has no such sentence for this class; its fixed text should be CloudFront's own edge error-page wording and its variable parts (the request's URI and the edge request id) come from the request, not from a CORS allow-list decision.
Why: every browser fetch through a distribution carrying a CORS response-headers policy is refused at the edge even when the policy grants that exact origin, so the policy makes an application LESS reachable than no policy at all — the opposite of its effect on AWS. A client cannot distinguish a real authorization failure from the edge mis-applying a header-only policy, and a client parsing the 403 body gets a control-plane API envelope that the data plane never emits on AWS.
Fix: the response-headers-policy application in the CloudFront edge data plane — apply CorsConfig only as response headers on non-preflight requests (and only to the preflight OPTIONS as a policy decision), and emit CloudFront's own edge error page rather than the control-plane ErrorResponse serializer when the edge does refuse.
Traces: cloudfront__s3.response-headers-policy-cors-get-granted-disallowed-method-refused.

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator built from this checkout (cloudfront__s3 27/33, 6 failed). This check carries no ALREADY FILED and no OWNED marker.

  [mismatch] cloudfront__s3.response-headers-policy-cors-get-granted-disallowed-method-refused
    check_cloudfront__s3_response_headers_policy_cors_get_granted_disallowed_method_refused.py:66
      resp = _poll(ctx, lambda: _get(ctx, url, {**route, "Origin": ALLOWED}), 200, ...)
    check_...py:127 raise AssertionError(f"{description} not answered {want} within {timeout_s}s; last {detail!r}")
    AssertionError: GET https://<edge>/app/config.json from https://app.example.com not answered 200 within 34.75s;
      last (403, '<?xml version="1.0"?><ErrorResponse xmlns="http://cloudfront.amazonaws.com/doc/2020-05-31/">
                  <Error><Type>Sender</Type><Code>AccessDenied</Code>
                  <Message>Requests a browser sends from another site are r')

  The distribution under test (see the check source) is built with ViewerProtocolPolicy redirect-to-https, the managed CachingDisabled cache policy and the CORS ResponseHeadersPolicy whose AccessControlAllowOrigins includes the exact Origin sent.
  Expected: 200 with the object body and Access-Control-Allow-Origin: https://app.example.com (a non-preflight GET is never gated on Origin), and any edge refusal rendered as CloudFront's HTML error page.
  Actual: 403 / Type Sender / Code AccessDenied / an emulator-authored 'Requests a browser sends from another site are r…' message, inside the control-plane ErrorResponse XML envelope, on every poll until the deadline.
  Prior resolved issue: 20261114T135924Z-cloudfront-s3-the-edge-enforces-a-cors-response-headers-policy.md — same edge, same policy, same 403 refusal, previously observed for a non-allowlisted Origin.

## Steps to Reproduce
1. Clone the repo and boot the emulator built from this checkout; replay the behavioral suite (simparity-behavioral-aws-v1).
2. Create a private bucket (all four public-access blocks on) with an object at app/config.json, and an OAC for it.
3. CreateResponseHeadersPolicy with a CorsConfig whose AccessControlAllowOrigins contains https://app.example.com and whose AccessControlAllowMethods contains GET (but not, say, PUT).
4. CreateDistribution with the bucket as an OAC S3 origin and a default cache behavior using ViewerProtocolPolicy redirect-to-https, the managed CachingDisabled cache policy (4135ea2d-6df8-44a3-9df3-4b5a84be39ad) and that ResponseHeadersPolicyId; wait for Deployed.
5. GET https://<edge-domain>/app/config.json with header Origin: https://app.example.com — AWS serves 200 with the body plus Access-Control-Allow-Origin; the emulator answers 403 AccessDenied in a control-plane ErrorResponse XML envelope.
6. Re-run cloudfront__s3.response-headers-policy-cors-get-granted-disallowed-method-refused.
