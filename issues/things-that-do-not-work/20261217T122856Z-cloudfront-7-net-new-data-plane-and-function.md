Issue-Severity: CRITICAL
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudfront.viewer-mtls-required-refuses-viewer-without-trusted-client-certificate cloudfront.viewer-request-function-adding-a-disallowed-header-rejected-with-502 cloudfront.viewer-request-function-reads-the-distribution-domain-as-the-host-header cloudfront.dns-aaaa-query-for-ipv6-enabled-distribution-domain-answers-ipv6-addresses cloudfront.managed-cors-with-preflight-policy-answers-options-preflight cloudfront.managed-simple-cors-policy-answers-cross-origin-get-with-wildcard cloudfront.test-function-network-call-throws-type-error cloudfront.update-function-kvs-association-opens-the-store-to-the-function cloudfront.update-function-omitting-kvs-associations-releases-the-store
Issue-Shape-Id: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Key: cloudfront.viewer-mtls-required-refuses-viewer-without-trusted-client-certificate|run#25|AssertionError|assert bare == "closed-without-response", f"a viewer with no client certificate got {bare!r}"
Issue-Key: cloudfront.viewer-request-function-adding-a-disallowed-header-rejected-with-502|run#8|AssertionError|assert got.status_code == 502, f"the disallowed header answered {got.status_code}: {got.text[:400]!r}"
Issue-Key: cloudfront.viewer-request-function-reads-the-distribution-domain-as-the-host-header|run#5|AssertionError|assert got.headers["x-seen-host"] == domain, (
Issue-Key: cloudfront.dns-aaaa-query-for-ipv6-enabled-distribution-domain-answers-ipv6-addresses|_poll#11|AssertionError|raise AssertionError(f"{what} not reached within {limit:.0f}s; last value {value!r}")
Issue-Key: cloudfront.managed-cors-with-preflight-policy-answers-options-preflight|run#27|AssertionError|assert "access-control-allow-headers" not in got and not allow_headers, (
Issue-Key: cloudfront.managed-simple-cors-policy-answers-cross-origin-get-with-wildcard|run#19|AssertionError|assert _cors_headers(cross) == simple, (
Issue-Key: cloudfront.test-function-network-call-throws-type-error|run#11|AssertionError|assert outcome == {"value": expected_error}, (
Issue-Key: cloudfront.update-function-kvs-association-opens-the-store-to-the-function|run#13|AssertionError|assert unbound == _UNCONFIGURED, (
Issue-Key: cloudfront.update-function-omitting-kvs-associations-releases-the-store|run#21|AssertionError|assert detached == _DETACHED, (
Issue-Finder-Service: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Trace-Services: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Commit: bc483ce7861669408562360f07004edd83f75a05

# cloudfront: 7 net-new data-plane and function-runtime causes — mTLS is not enforced, a disallowed function header is served 200, the function event's Host is hard-coded, no AAAA answer for an IPv6 distribution, CORS policies emit empty headers, and two runtime error texts diverge

> _Note: this issue was identified against the code base at commit `bc483ce7861669408562360f07004edd83f75a05`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDistribution

## Description
Seven independent causes in the edge data plane, its DNS surface and the CloudFront Functions runtime. The edge DOES serve here (these checks got real responses), so these are fidelity defects, not the "edge serves nothing" family already filed.

Cause 1 of 7: a viewer with no trusted client certificate is served the protected content.
AWS: recorded behavior only. A distribution/tenant configured to REQUIRE mutual TLS admits only viewers presenting a certificate from the configured trust store; a viewer that offers no client certificate gets no HTTP response at all — the TLS handshake is terminated (connection closed without a response).
Emulator: the same bare viewer is answered 200 with the protected body.
Why: this is an authentication bypass — content gated on client-certificate possession is served to anyone, so any client/test that relies on mTLS as an access control is validated against an emulator that enforces nothing.
Fix: the edge TLS listener / viewer-mTLS enforcement for distributions (and tenants) that declare a client-certificate requirement — require and verify the client certificate against the configured trust store during the handshake.
Traces: cloudfront.viewer-mtls-required-refuses-viewer-without-trusted-client-certificate

Cause 2 of 7: a viewer-request function that adds a disallowed header is served 200.
AWS: recorded behavior only. When a viewer-request CloudFront Function adds a header CloudFront does not permit a function to set (a read-only/blacklisted header), the edge discards the response from the function and answers the viewer 502; the origin's body is never returned.
Emulator: the request reaches the origin and the viewer is answered 200 with the origin body.
Why: the function-result validation step is absent, so a function that would be rejected in production appears to work, and the 502 failure mode (which clients must handle and often alarm on) is unreachable.
Fix: the function-at-edge result validation in the viewer-request stage — reject disallowed response/header mutations and answer 502.
Traces: cloudfront.viewer-request-function-adding-a-disallowed-header-rejected-with-502

Cause 3 of 7: the function event's Host header is a fixed service host.
AWS: recorded behavior only. In a viewer-request function, event.request.headers.host carries the host the VIEWER addressed — the distribution's own domain (the alternate domain name or the distribution domain) — so a function can branch on it.
Emulator: the function reads Host "cloudfront.amazonaws.com" — the control-plane service host — instead of the distribution domain the request was sent to.
Why: every function that routes/branches on the request host (multi-tenant routing, origin selection, redirects) sees a constant that no viewer ever sent; such functions behave identically for all hosts.
Fix: the edge's function-event builder — populate request.headers.host from the inbound viewer request's Host, not from a service constant.
Traces: cloudfront.viewer-request-function-reads-the-distribution-domain-as-the-host-header

Cause 4 of 7: no AAAA answer for the domain of an IPv6-enabled distribution.
AWS: recorded behavior only (documented at distribution-web-values-specify: IsIPV6Enabled). With IsIPV6Enabled true, a resolver query for the distribution's domain name answers rcode 0 with IPv4 addresses for an A query AND IPv6 addresses (AAAA, possibly via CNAME) for an AAAA query, echoing the question.
Emulator: the A query is answered, but the AAAA query for the same name returns rcode 0 with an EMPTY answer section for the whole polling window, so no IPv6 address is ever published for an IPv6-enabled distribution.
Why: dual-stack clients (IPv6-only networks especially) cannot resolve the distribution at all, and IsIPV6Enabled has no observable effect even though it reads back true.
Fix: the DNS surface that answers for distribution domains — serve AAAA records for a distribution whose IsIPV6Enabled is true.
Traces: cloudfront.dns-aaaa-query-for-ipv6-enabled-distribution-domain-answers-ipv6-addresses

Cause 5 of 7: CORS response-headers policies emit empty-valued headers for empty lists.
AWS: Smithy ResponseHeadersPolicyCorsConfig: AccessControlAllowHeaders is a list, AccessControlExposeHeaders is an optional list. CloudFront adds a CORS response header only when the policy's corresponding list is non-empty — with an empty AccessControlAllowHeaders the preflight answer carries NO access-control-allow-headers header, and with no AccessControlExposeHeaders a cross-origin GET carries NO access-control-expose-headers header.
Emulator: both are emitted with an empty value: the OPTIONS preflight answers access-control-allow-headers: "" alongside allow-origin/allow-methods/max-age, and the cross-origin GET answers access-control-expose-headers: "".
Why: an empty-valued CORS header is not the same as an absent one to browsers and CORS libraries — an empty Access-Control-Allow-Headers denies all requested headers explicitly rather than falling through, so preflights that AWS allows are refused by the viewer.
Fix: the response-headers-policy serializer at the edge — omit a CORS header whose configured list is empty instead of writing an empty value.
Traces: cloudfront.managed-cors-with-preflight-policy-answers-options-preflight, cloudfront.managed-simple-cors-policy-answers-cross-origin-get-with-wildcard

Cause 6 of 7: TestFunction's network-call TypeError carries the wrong message.
AWS: recorded behavior only. Calling cloudfront.fetch inside a TestFunction invocation throws a TypeError whose message is '"cloudfront.fetch" is not available in test invocations' (fixed text naming the member).
Emulator: the function observes TypeError with message "not a function" — i.e. the module member is simply absent from the test runtime rather than present-and-refused.
Why: a developer testing a function cannot tell "network calls are disabled in test invocations" from "I misspelled the API"; the diagnostic AWS gives is lost.
Fix: the TestFunction runtime's cloudfront module — define fetch and have it throw AWS's TypeError message in test invocations.
Traces: cloudfront.test-function-network-call-throws-type-error

Cause 7 of 7: a function with no key-value-store association throws the wrong runtime error.
AWS: recorded behavior only. When a function is associated with NO key value store (never associated, or detached by an UpdateFunction that omits KeyValueStoreAssociations), a cloudfront.kvs lookup throws InternalError with message '"cloudfront.kvs" module is not configured' (fixed text naming the module).
Emulator: it throws Error with "this function is associated with no key value store, so there is none to read" — wrong error class (Error, not InternalError) and emulator-authored prose.
Why: function code that branches on the error class/message to fall back when no store is bound takes the wrong branch, and the detach path cannot be verified by its observable error.
Fix: the function runtime's cloudfront.kvs module binding — raise AWS's InternalError and message when no store is associated.
Traces: cloudfront.update-function-kvs-association-opens-the-store-to-the-function, cloudfront.update-function-omitting-kvs-associations-releases-the-store

## Evidence
Replay output, one line per cause:
1. viewer-mtls-required-refuses-viewer-without-trusted-client-certificate: "a viewer with no client certificate got (200, b'served only to viewers holding a trusted client certificate\n')"; expected 'closed-without-response'.
2. viewer-request-function-adding-a-disallowed-header-rejected-with-502: "the disallowed header answered 200: 'origin-<token>'"; expected status 502.
3. viewer-request-function-reads-the-distribution-domain-as-the-host-header: "the function read Host 'cloudfront.amazonaws.com', expected the distribution domain".
4. dns-aaaa-query-for-ipv6-enabled-distribution-domain-answers-ipv6-addresses: "an AAAA answer for the distribution's domain name not reached within 52s; last value {'rcode': 0, 'aa': False, 'questions': [(<domain>., 28)], 'answers': [], 'authority': []}" (the A query for the same name had already answered).
5. managed-cors-with-preflight-policy-answers-options-preflight: "the policy allows headers []; the preflight answered {'access-control-allow-origin': '*', 'access-control-allow-headers': '', 'access-control-allow-methods': 'GET, HEAD, PUT, POST, PATCH, DELETE, OPTIONS', 'access-control-max-age': '600'}". managed-simple-cors-policy-answers-cross-origin-get-with-wildcard: "cross-origin GET must carry {'access-control-allow-origin': '*'}, got {'access-control-allow-origin': '*', 'access-control-expose-headers': ''}".
6. test-function-network-call-throws-type-error: "header x-network-outcome reads {'value': 'TypeError|not a function'}, expected the TypeError 'TypeError|\"cloudfront.fetch\" is not available in test invocations'".
7. update-function-kvs-association-opens-the-store-to-the-function: "with no store associated the lookup answered 'error:Error|this function is associated with no key value store, so there is none to read', expected 'error:InternalError|\"cloudfront.kvs\" module is not configured'"; update-function-omitting-kvs-associations-releases-the-store reports the same pair with the 'raised:' prefix after the detaching update.

## Steps to Reproduce
Replay the checks in trace_ids. Per cause: (1) configure a distribution/tenant that requires mutual TLS and connect a viewer presenting no client certificate. (2) Associate a viewer-request function that sets a header CloudFront forbids functions to set and request through the edge. (3) Have a viewer-request function echo event.request.headers.host into a response header and request the distribution domain. (4) CreateDistribution with IsIPV6Enabled true and query its domain name for AAAA (and A) from a resolver. (5) Attach the managed CORS-with-preflight policy and send an OPTIONS preflight; attach the managed SimpleCORS policy and send a cross-origin GET. (6) TestFunction a function body that calls cloudfront.fetch and reports the thrown error. (7) UpdateFunction a function with no KeyValueStoreAssociations and call cloudfront.kvs from it.
