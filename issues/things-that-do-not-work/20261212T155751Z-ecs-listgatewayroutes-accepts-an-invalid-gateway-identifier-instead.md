Issue-Source: trace-sweep-divergence
Issue-Trace: ecs-gateway-route-listing-refusals
Issue-Step: task#11
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ecs-gateway-route-listing-refusals
Issue-Shape-Id: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Key: ecs|ListGatewayRoutes|4xx->2xx|$.__type
Issue-Key: ecs|ListGatewayRoutes|4xx->2xx|$.message
Issue-Key: ecs|ListGatewayRoutes|4xx->2xx|status
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: 3b7c711ea3c84de7eb8a63cbf62a2cbd7de6a0aa

# ECS ListGatewayRoutes accepts an invalid gateway identifier instead of refusing it

> _Note: this issue was identified against the code base at commit `3b7c711ea3c84de7eb8a63cbf62a2cbd7de6a0aa`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListGatewayRoutes

## Description
One net-new ECS cause found by the wire replay of this checkout: ListGatewayRoutes does not validate its `gateway` filter and serves a listing for an identifier AWS refuses.

Cause 1 of 1: ListGatewayRoutes accepts a malformed/unresolvable gateway identifier.
AWS: Smithy com.amazonaws.ecs#ListGatewayRoutes input member `gateway` is a String documented as "The name or Amazon Resource Name (ARN) of a gateway to filter the results by", and the operation models InvalidParameterException (HTTP 400, httpError defaulted) alongside GatewayNotFoundException, ClientException and AccessDeniedException. An identifier that is not a well-formed gateway name or gateway ARN is rejected before any listing is attempted: HTTP 400 with `__type` 'InvalidParameterException' and `message` 'The gateway identifier is invalid'. The message is entirely fixed text for this error class - it carries no value from the request or from state.
Emulator: answers HTTP 200 with a normal ListGatewayRoutes body and no `__type`/`message` members at all, i.e. the `gateway` filter value is never parsed or validated; the malformed identifier is treated as "no matching gateway" and an (empty) listing is returned as a success.
Why: a client that passes a wrong, truncated or wrongly-typed gateway identifier (a cluster ARN, a service name, a typo'd ARN) is told the call succeeded and that the gateway simply has no routes. It cannot distinguish "this gateway has no routes" from "you asked about something that is not a gateway", so route-reconciliation logic deletes or re-creates routes on the strength of an answer AWS would never have given, and the real misconfiguration stays invisible.
Fix: the ListGatewayRoutes handler's input validation in the ecs crate - parse/resolve `gateway` (name or ARN form) before listing and refuse an invalid identifier with 400 InvalidParameterException and AWS's fixed message, the same validation layer as the already-open issue 'ECS accepts invalid pagination, filter and lifecycle requests that AWS refuses with 400' (20261210T053416Z-ecs-accepts-invalid-pagination-filter-and-lifecycle-requests.md), which owns other missing-refusal clusters but NOT this one.
Traces: ecs-gateway-route-listing-refusals#task#11 (and #task#12, same cluster).

## Evidence
Wire corpus simparity-wire-aws-v1 replayed against the emulator built from this checkout (1826/1920 steps passed, 41 divergence clusters, score 95.1%). This cluster is not blocked by an unimplemented-operation stub and is not owned by any open issue's replay key (owned_by: []).

Cluster service=ecs|ListGatewayRoutes|status=400->200|keys=$.__type,$.message,status
  Representative: ecs-gateway-route-listing-refusals#task#11; also affected: ecs-gateway-route-listing-refusals#task#12.
  Expected (recorded AWS): status 400, $.__type 'InvalidParameterException', $.message 'The gateway identifier is invalid'.
  Actual (emulator): status 200, $.__type missing, $.message missing.

Smithy evidence: ListGatewayRoutes.gateway = String ("The name or Amazon Resource Name (ARN) of a gateway to filter the results by"); operation errors include InvalidParameterException (client, httpError 400).

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay the wire corpus simparity-wire-aws-v1.
2. Call ecs ListGatewayRoutes with a `gateway` value that is not a valid gateway name or gateway ARN (as fixture ecs-gateway-route-listing-refusals does at task#11 and task#12).
3. Observe the emulator answers HTTP 200 with a gatewayRoutes listing and no error members; AWS answers HTTP 400 with __type 'InvalidParameterException' and message 'The gateway identifier is invalid'.
4. Re-replay ecs-gateway-route-listing-refusals#task#11 and #task#12 to confirm the fix.
