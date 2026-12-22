Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: events.put-events-endpoint-id-delivers-to-primary-and-replicates-to-secondary events.put-events-endpoint-id-with-unrelated-event-bus-name-rejected
Issue-Shape-Id: com.amazonaws.eventbridge#AWSEvents
Issue-Key: events|PutEvents|AccessDenied
Issue-Finder-Service: com.amazonaws.eventbridge#AWSEvents
Issue-Trace-Services: com.amazonaws.eventbridge#AWSEvents
Issue-Commit: 422e91b2118e3670e1e3a56b43deef2bdba6e1c0

# events: PutEvents through a global endpoint (EndpointId set) is refused 403 AccessDenied before any handler runs, so the whole global-endpoint surface is unreachable

> _Note: this issue was identified against the code base at commit `422e91b2118e3670e1e3a56b43deef2bdba6e1c0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutEvents

## Description
Cause 1 of 1: every PutEvents addressed through an EventBridge GLOBAL ENDPOINT is refused at the front door with 403 AccessDenied ("Sign the request with the emulator credentials"), whatever the request carries, because the request is signed with SigV4A and the emulator's request authentication recognises only SigV4 (AWS4-HMAC-SHA256). Failing checks: events.put-events-endpoint-id-delivers-to-primary-and-replicates-to-secondary, events.put-events-endpoint-id-with-unrelated-event-bus-name-rejected.

AWS: the EventBridge Smithy model binds PutEvents an optional EndpointId member (`PutEvents.EndpointId`, @length 1..50, @pattern ^[A-Za-z0-9\-]+[\.][A-Za-z0-9\-]+$), and the service's endpoint rule set selects a different auth scheme for that address: smithy_query(query="service_info") reports authSchemes ["sigv4"] for the regional endpoint but endpointResolution.authSchemes ["sigv4a"] — an AWS SDK switches to AWS4-ECDSA-P256-SHA256 (region-less credential scope) as soon as EndpointId is set and sends the call to the endpoint's own host. AWS AUTHENTICATES that request and then answers on its content: a publication naming one of the endpoint's own buses is accepted (FailedEntryCount 0) and delivered to the matching rule's target, with the primary copy carrying the ORIGIN region in `region` and the endpoint's own ARN in `resources`, and — with ReplicationConfig ENABLED — a second copy reaching the secondary bus's rule target; a publication naming an EventBusName that is neither of the endpoint's two configured buses fails exactly that entry with ErrorCode `InvalidArgument` and ErrorMessage `Parameter EventBusName is not valid. Reason: The endpoint is not associated with the event bus <event-bus>.` (fixed text; `<event-bus>` is the EventBusName/ARN taken verbatim from the request entry). Reference: https://docs.aws.amazon.com/eventbridge/latest/userguide/eb-global-endpoints.html. Nothing in the model or the recordings makes a global-endpoint publication an authentication failure.

Emulator: the call never reaches a handler. Both checks die on the FIRST PutEvents made with EndpointId, with botocore reporting `An error occurred (AccessDenied) when calling the PutEvents operation: Sign the request with the emulator credentials` — HTTP 403, error code `AccessDenied`, message `Sign the request with the emulator credentials` (an emulator-authored sentence, not AWS wording for any PutEvents outcome). So neither the accept-and-deliver path nor the per-entry `InvalidArgument` refusal path of a global endpoint can be observed at all; the endpoint is created and reports State ACTIVE, and then refuses every publication sent to it.

Why: a client that uses a global endpoint for its publications — the documented EventBridge pattern for Route 53-health-check failover and cross-Region replication — can publish nothing whatsoever against this emulator, and is told its CREDENTIALS are wrong rather than anything about its request. Both halves of the contract are lost: the positive one (primary delivery, replicated secondary copy, origin `region`, endpoint ARN in `resources`) never happens, and the negative one (per-entry InvalidArgument for a bus the endpoint is not associated with) is masked by a 403 that looks identical for every input, so a caller cannot distinguish a bad bus from a bad signature from an unhealthy endpoint.

Fix: the request-authentication layer the multi-service router consults — it must recognise and verify the SigV4A scheme (aws.auth#sigv4a / AWS4-ECDSA-P256-SHA256, whose credential scope carries no Region) beside SigV4, so that an EndpointId-addressed PutEvents is admitted and answered by the EventBridge PutEvents handler's own validation and delivery path (per-entry bus-association check, replication fan-out, envelope `region`/`resources` assembly). Related open issue, which carries the same root cause but only a WIRE replay key and not these behavioral checks: 20261211T090500Z-events-global-endpoint-publication-refused-by-the-sigv4-only-authenticator.md (it cites vendor/server/src/request_authentication.rs and vendor/smithy-server-runtime/src/multi_service_router.rs as the components); see also the open 20261109T171600Z-events-eventbridge-7-net-new-causes-global-endpoint-putevents.md and 20261029T235600Z-events-global-endpoints-skip-validation-and-existence-checks.md, neither of which covers these checks.

Traces: behavioral checks events.put-events-endpoint-id-delivers-to-primary-and-replicates-to-secondary and events.put-events-endpoint-id-with-unrelated-event-bus-name-rejected (both verdict: error).

## Evidence
Suite: simparity-behavioral-aws-v1, service heading `events`.

Check events.put-events-endpoint-id-delivers-to-primary-and-replicates-to-secondary [error]:
```
File "client.py", line 1100, in _make_api_call
    raise error_class(parsed_response, operation_name)
botocore.exceptions.ClientError: An error occurred (AccessDenied) when calling the PutEvents operation: Sign the request with the emulator credentials
```
Expected (AWS): PutEvents(EndpointId=<endpoint-id>, Entries=[{EventBusName=<primary bus arn>, Source=..., DetailType=..., Detail=...}]) returns 200 with FailedEntryCount 0; the primary bus's rule target receives the event with `region` == the origin Region and `resources` == [<the endpoint's own ARN>]; with ReplicationConfig State=ENABLED the secondary bus's rule target receives a second copy carrying the same origin Region.
Actual (emulator): HTTP 403, Code `AccessDenied`, Message `Sign the request with the emulator credentials`, answered before the operation runs.

Check events.put-events-endpoint-id-with-unrelated-event-bus-name-rejected [error]: identical 403/AccessDenied on the first EndpointId-addressed PutEvents.
Expected (AWS): the entry naming a bus outside the endpoint's two configured buses comes back with FailedEntryCount 1 and Entries[0].ErrorCode == `InvalidArgument`, Entries[0].ErrorMessage == `Parameter EventBusName is not valid. Reason: The endpoint is not associated with the event bus <event-bus>.` — the sentence is fixed text, `<event-bus>` is the EventBusName value from the request entry — and the SAME endpoint still accepts and delivers a following entry that names one of its own buses.
Actual (emulator): no per-entry verdict at all; the whole request is refused 403 AccessDenied.

Model citations: Smithy PutEvents.EndpointId @length 1..50, @pattern ^[A-Za-z0-9\-]+[\.][A-Za-z0-9\-]+$; service_info authSchemes ["sigv4"], endpointResolution.authSchemes ["sigv4a"]. PutEvents models no authentication error (only InternalException, 500).

## Steps to Reproduce
1. Boot the emulator with request authentication on (the default) and point an SDK at it.
2. CreateEndpoint with RoutingConfig.FailoverConfig {Primary.HealthCheck = a Route 53 health-check ARN, Secondary.Route = another Region}, EventBuses = [primary default bus ARN, secondary default bus ARN], and ReplicationConfig State ENABLED (plus RoleArn) or DISABLED; poll DescribeEndpoint until State == ACTIVE and take its EndpointId.
3. Create an SQS queue and a rule+target on the primary bus matching the source you are about to publish.
4. Call PutEvents(EndpointId=<that EndpointId>, Entries=[{EventBusName=<primary bus ARN>, Source=<source>, DetailType="x", Detail="{...}"}]). botocore signs this with SigV4A because EndpointId is set.
   Expected: 200, FailedEntryCount 0, the event delivered to the rule's target (with `region` = origin Region and `resources` = [endpoint ARN]); observe instead HTTP 403 `AccessDenied: Sign the request with the emulator credentials`.
5. Call the same PutEvents with EventBusName set to an ARN that is NOT one of the endpoint's two configured buses.
   Expected: 200 with FailedEntryCount 1 and ErrorCode `InvalidArgument`, ErrorMessage `Parameter EventBusName is not valid. Reason: The endpoint is not associated with the event bus <that ARN>.`; observe the same HTTP 403 `AccessDenied` instead.
