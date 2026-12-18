Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudfront.op-contract-create-distribution cloudfront.op-contract-get-distribution cloudfront.distribution-create-deploy-lifecycle cloudfront.distribution-get-vs-get-config-shape-parity cloudfront.https-only-and-disallowed-method-rejected-at-edge cloudfront.deploy-distribution-cfn-serves-live-content cloudfront.e2e-distribution-invalidation-cache-refresh cloudfront.response-headers-policy-server-timing-edge-header
Issue-Shape-Id: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Key: cloudfront.op-contract-create-distribution|run#11|AssertionError|assert re.fullmatch(r"[A-Za-z0-9.-]+(:\d+)?", dist["DomainName"]), (
Issue-Key: cloudfront.op-contract-get-distribution|run#8|AssertionError|assert re.fullmatch(r"[A-Za-z0-9.-]+(:\d+)?", dist["DomainName"]), (
Issue-Key: cloudfront.distribution-create-deploy-lifecycle|run#6|AssertionError|assert re.fullmatch(r"[A-Za-z0-9.-]+(:\d+)?", dist.get("DomainName", "")), (
Issue-Key: cloudfront.distribution-get-vs-get-config-shape-parity|run#9|AssertionError|assert re.fullmatch(r"[A-Za-z0-9.-]+(:\d+)?", dist["DomainName"]), dist["DomainName"]
Issue-Key: cloudfront.https-only-and-disallowed-method-rejected-at-edge|run#31|AssertionError|assert isinstance(r, requests.Response), f"plain HTTP GET to {domain} failed to connect: {r!r}"
Issue-Key: cloudfront.deploy-distribution-cfn-serves-live-content|_poll_fetch#22|BadStatusLine|with urllib.request.urlopen(urllib.request.Request(_url, headers=_route), timeout=10, context=_https_context(ctx.http_verify)) as resp: # noqa: S310
Issue-Key: cloudfront.e2e-distribution-invalidation-cache-refresh|_fetch#26|BadStatusLine|with urllib.request.urlopen(urllib.request.Request(_url, headers=_route), timeout=10, context=_https_context(ctx.http_verify)) as resp: # noqa: S310
Issue-Key: cloudfront.response-headers-policy-server-timing-edge-header|_poll_server_timing#32|Timeout|time.sleep(3.0)
Issue-Finder-Service: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Trace-Services: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Commit: 4868b925efb4e0f59f262398da043d2618017df2

# cloudfront: 3 net-new causes — Distribution.DomainName is published as an authority PLUS a URL path, the edge refuses plain-HTTP viewers with a TLS fatal alert, and the Server-Timing response-headers policy never produces a verdict

> _Note: this issue was identified against the code base at commit `4868b925efb4e0f59f262398da043d2618017df2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDistribution

## Description
Three distinct root causes in the CloudFront distribution surface, all grounded in failing behavioral checks of the `cloudfront` service. None of them is marked ALREADY FILED or OWNED by the replay report.

Cause 1 of 3: Distribution.DomainName is published as an authority with a URL PATH appended, not as a DNS host name.
AWS: Smithy — `Distribution.DomainName` (required) is documented as "The distribution's CloudFront domain name. For example: d111111abcdef8.cloudfront.net". It is a bare DNS host name: labels only, no scheme, no port and above all no path component. GetDistribution, GetDistributionConfig's companion read and ListDistributions must all republish that same host name.
Emulator: CreateDistribution and GetDistribution return a DomainName of the form `<host>:<port>/_aws/cloudfront/<DistributionId>` — an authority with a URL path glued onto it. The checks assert only the general form (`[A-Za-z0-9.-]+(:\d+)?`, i.e. a host optionally with a port, which deliberately tolerates an emulator-local authority) and fail on the `/_aws/cloudfront/<Id>` path suffix. The host, port and distribution id in the recorded values are per-run and are NOT the requirement; the requirement is that the member contains an authority only.
Why: DomainName is the value a client puts in a Host header, in a TLS SNI name, in a CNAME or in a Route 53 alias target's DNSName (see the companion cloudfront__route53 finding, where the same value is stored as an alias target and fails DNS-name validation). None of those positions accepts a path, so a client that creates a distribution and then addresses it, or that validates the member against the domain-name form, breaks on every distribution. This is adjacent to, but not covered by, the open wire issue 20261114T142904Z-cloudfront-reopens-generated-identifiers-and-published-domain-names.md, which recorded DomainName as a bare `127.0.0.1:<port>` with NO path and carries only wire replay keys; the path suffix seen here is a new form and no behavioral check id is on that issue.
Fix: the distribution domain-name derivation in the CloudFront state/resource model plus the response construction of CreateDistribution, CreateDistributionWithTags, GetDistribution, GetDistributionConfig and ListDistributions — mint a host-only name and serve the edge on that authority, rather than encoding the route into the published member.
Traces: cloudfront.op-contract-create-distribution, cloudfront.op-contract-get-distribution, cloudfront.distribution-create-deploy-lifecycle, cloudfront.distribution-get-vs-get-config-shape-parity.

Cause 2 of 3: the edge data plane speaks TLS only and aborts a plain-HTTP viewer request with a TLS fatal alert instead of answering it.
AWS: recorded behavior only for the transport; the modeled rule is `ViewerProtocolPolicy` (enum values `allow-all`, `https-only`, `redirect-to-https`) on a cache behavior. A distribution's edge accepts viewer requests over cleartext HTTP on port 80 and then applies that policy: `allow-all` serves the request over HTTP, `redirect-to-https` answers it with a 301/302 whose Location is the same request re-schemed to https, and `https-only` answers it with CloudFront's 403 error page. In every one of those cases the viewer receives an HTTP response.
Emulator: the first plain-HTTP GET to the published edge address aborts the connection with the bytes `15 03 03 00 02 02 32` — a TLS alert record (level fatal, description 50) — so the HTTP client never reads a status line at all. The replay surfaces this as `http.client.BadStatusLine: 2` (the printable tail of those bytes) and, where `requests` is used, as `ConnectionError(ProtocolError('Connection aborted.', BadStatusLine('\x15\x03\x03\x00\x02\x022')))`. No status, no headers, no body are ever produced, so neither the redirect nor the 403 branch of ViewerProtocolPolicy can be observed.
Why: every viewer that reaches a distribution over cleartext HTTP — HTTP-to-HTTPS redirect testing, health checkers, older clients, and anything asserting the https-only refusal — gets a transport-level failure rather than the HTTP response AWS returns. The scheme-dependent half of the ViewerProtocolPolicy contract is unreachable.
The same transport fault was filed for a different service's checks as 20261213T223504Z-cloudfront-dynamodb-lambda-the-distribution-s-edge-now.md; that issue carries only the two cloudfront__dynamodb__lambda check ids, so it does not own these three `cloudfront` checks.
Fix: the CloudFront edge data-plane front door / distribution edge listener — accept cleartext HTTP on the published edge address in addition to TLS, then dispatch on the cache behavior's ViewerProtocolPolicy.
Traces: cloudfront.https-only-and-disallowed-method-rejected-at-edge, cloudfront.deploy-distribution-cfn-serves-live-content, cloudfront.e2e-distribution-invalidation-cache-refresh.

Cause 3 of 3: a distribution carrying a Server-Timing response-headers policy never reaches a verdict — the check consumes its entire per-check budget.
AWS: recorded behavior only. With `ResponseHeadersPolicyConfig.ServerTimingHeadersConfig` enabled at SamplingRate 100 and the managed CachingDisabled cache policy (`4135ea2d-6df8-44a3-9df3-4b5a84be39ad`), every viewer response carries a `Server-Timing` header whose metrics are drawn from the documented set (`cdn-cache-hit`, `cdn-cache-refresh`, `cdn-cache-miss`, `cdn-pop`, `cdn-rid`, and the rest), so a single GET through the edge both succeeds and exposes the header.
Emulator: the check is killed at the 60.0 s per-check cap having reached no assertion, i.e. the edge never returns a response the check can inspect for the header.
Why: a client enabling Server-Timing to measure cache behaviour at the edge gets no header and no response at all, so the entire Server-Timing feature is unobservable.
Fix: the response-headers-policy application in the CloudFront edge data plane (Server-Timing emission) and whatever keeps that edge GET from completing.
Traces: cloudfront.response-headers-policy-server-timing-edge-header.

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator built from this checkout (666/722 passed; cloudfront 457/482, 25 failed). The eight failures below carry no ALREADY FILED and no OWNED by marker.

Cause 1 — DomainName carries a URL path:
  [mismatch] cloudfront.op-contract-create-distribution
    check_cloudfront_op_contract_create_distribution.py:33
    assert re.fullmatch(r"[A-Za-z0-9.-]+(:\d+)?", dist["DomainName"])
    AssertionError: expected a hostname DomainName, got '127.0.0.1:39755/_aws/cloudfront/E7IYCGPKTANSF3'
  [mismatch] cloudfront.op-contract-get-distribution
    AssertionError: expected a hostname DomainName, got '127.0.0.1:36711/_aws/cloudfront/E7IYCGPKTANSF3'
  [mismatch] cloudfront.distribution-create-deploy-lifecycle
    AssertionError: expected a hostname DomainName to be assigned at creation, got '127.0.0.1:34067/_aws/cloudfront/E7IYCGPKTANSF3'
  [mismatch] cloudfront.distribution-get-vs-get-config-shape-parity
    AssertionError: 127.0.0.1:38349/_aws/cloudfront/E7IYCGPKTANSF3
  Expected: a DomainName matching the documented CloudFront domain-name form (host labels, optionally with a port for an emulator-local authority) — no path segment.
  Actual: an authority followed by '/_aws/cloudfront/<Id>'. The hosts, ports and ids differ per run and are not themselves the requirement.

Cause 2 — plain HTTP answered with a TLS fatal alert:
  [mismatch] cloudfront.https-only-and-disallowed-method-rejected-at-edge
    check_cloudfront_https_only_and_disallowed_method_rejected_at_edge.py:147
    AssertionError: plain HTTP GET to 127.0.0.1:37941/_aws/cloudfront/EJZ50Z92T9DP30 failed to connect:
      ConnectionError(ProtocolError('Connection aborted.', BadStatusLine('\x15\x03\x03\x00\x02\x022')))
  [error] cloudfront.deploy-distribution-cfn-serves-live-content
    File "client.py", line 325, in _read_status / raise BadStatusLine(line)
    http.client.BadStatusLine:  2
  [error] cloudfront.e2e-distribution-invalidation-cache-refresh
    http.client.BadStatusLine:  2
  Expected: an HTTP response — 200/the object for allow-all, a 301/302 with an https Location for redirect-to-https, CloudFront's 403 error page for https-only.
  Actual: no HTTP response; the connection is aborted after the 7 bytes 0x15 0x03 0x03 0x00 0x02 0x02 0x32 (TLS alert, fatal, description 50).

Cause 3 — Server-Timing never observed:
  [mismatch] cloudfront.response-headers-policy-server-timing-edge-header
    Error: Check timed out after 60.0s
  Expected: a viewer GET through the edge returns 200 with a Server-Timing header carrying metrics from the documented name set.
  Actual: the check never reaches an assertion inside its whole per-check budget.

## Steps to Reproduce
1. Clone the repo and boot the emulator built from this checkout; replay the behavioral suite (simparity-behavioral-aws-v1).

Cause 1:
2. cloudfront.CreateDistribution with any valid DistributionConfig, then read Distribution.DomainName; repeat with GetDistribution on the returned Id. The member is '<host>:<port>/_aws/cloudfront/<Id>'; match it against the CloudFront domain-name form (host labels, optional port, no path) and it fails. Re-run cloudfront.op-contract-create-distribution, cloudfront.op-contract-get-distribution, cloudfront.distribution-create-deploy-lifecycle and cloudfront.distribution-get-vs-get-config-shape-parity.

Cause 2:
3. Create a distribution whose default cache behavior sets ViewerProtocolPolicy (allow-all, redirect-to-https or https-only) and wait for Status Deployed.
4. GET the published edge address over HTTPS — it is served.
5. GET the SAME address over cleartext http:// — the connection is aborted with a TLS fatal alert instead of an HTTP response. Re-run cloudfront.https-only-and-disallowed-method-rejected-at-edge, cloudfront.deploy-distribution-cfn-serves-live-content and cloudfront.e2e-distribution-invalidation-cache-refresh.

Cause 3:
6. CreateResponseHeadersPolicy with ServerTimingHeadersConfig enabled at SamplingRate 100, attach it to a distribution's default cache behavior together with the managed CachingDisabled cache policy, wait for Deployed, then GET an object through the edge and inspect the Server-Timing response header. Re-run cloudfront.response-headers-policy-server-timing-edge-header.
