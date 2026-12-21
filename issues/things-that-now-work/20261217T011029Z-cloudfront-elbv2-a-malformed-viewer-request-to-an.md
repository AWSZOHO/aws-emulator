Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudfront__elbv2.malformed-viewer-request-to-an-alb-origin-refused-with-400
Issue-Key: cloudfront__elbv2.malformed-viewer-request-to-an-alb-origin-refused-with-400|run#7|AssertionError|assert bad_headers.get("server") == "CloudFront", (
Issue-Finder-Service: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Trace-Services: com.amazonaws.cloudfront#Cloudfront2020_05_31 com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Commit: cc9472d8da91af39517e21ef776dc6fd2e6ca342

# cloudfront__elbv2: a malformed viewer request to an ALB origin is answered with a 400 that carries no edge Server header

> _Note: this issue was identified against the code base at commit `cc9472d8da91af39517e21ef776dc6fd2e6ca342`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetDistribution

## Description
Cause 1 of 1: the 400 for a malformed viewer request is not attributable to the edge.
  AWS:      recorded behavior only. CloudFront rejects a malformed viewer request at the edge, before the ALB origin is contacted, and that refusal carries CloudFront's own 'Server' response header (the edge identifies itself) — which is how a client tells an edge rejection from an origin rejection.
  Emulator: the 400 comes back with no Server header at all (the check reads 'server header None'), so the refusal cannot be attributed to the edge.
  Why:      a client (or an operator debugging a 400) cannot tell whether CloudFront or the ALB refused the request; the header is part of the documented edge answer and distinguishes the two layers.
  Fix:      the CloudFront edge data-plane's malformed-request refusal — emit the edge Server response header on its own error responses.
  Traces:   cloudfront__elbv2.malformed-viewer-request-to-an-alb-origin-refused-with-400

## Evidence
AssertionError: the 400 must come from the edge, got server header None. The status (400) is correct; the response omits the Server header that identifies the refusal as the edge's own.

## Steps to Reproduce
Create a CloudFront distribution with an ALB origin, send a malformed request to the edge (e.g. an invalid request line/header framing), and read the response status together with its Server header.
