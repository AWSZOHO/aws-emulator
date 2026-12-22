Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudwatch__events__route53__sqs.cloudwatch-alarm-breach-fails-the-global-endpoint-over-to-secondary
Issue-Key: cloudwatch__events__route53__sqs|PutEvents|AccessDenied
Issue-Finder-Service: com.amazonaws.sqs#AmazonSQS
Issue-Trace-Services: com.amazonaws.cloudwatch#GraniteServiceVersion20100801 com.amazonaws.eventbridge#AWSEvents com.amazonaws.route53#AWSDnsV20130401 com.amazonaws.sqs#AmazonSQS
Issue-Commit: c99a7fac7ae9a29a13a8120f2abae230d2707e05

# cloudwatch__events__route53__sqs: PutEvents through an EventBridge global endpoint is refused 403 AccessDenied, so Route 53 health-check failover is unreachable

> _Note: this issue was identified against the code base at commit `c99a7fac7ae9a29a13a8120f2abae230d2707e05`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutEvents

## Description
One net-new root cause of service `cloudwatch__events__route53__sqs`, grounded in one failing behavioral check.

Cause 1 of 1: a PutEvents addressed through an EventBridge GLOBAL ENDPOINT (EndpointId set) is refused by the emulator's front door before any handler runs, so no publication through a global endpoint can be served and the whole alarm -> Route 53 health check -> endpoint failover path cannot be exercised. Failing check: cloudwatch__events__route53__sqs.cloudwatch-alarm-breach-fails-the-global-endpoint-over-to-secondary.

AWS: Smithy (eventbridge) PutEvents carries the optional input member `EndpointId` (@length 1-50, @pattern ^[A-Za-z0-9\-]+[\.][A-Za-z0-9\-]+$); the service's endpoint rule set resolves global-endpoint requests to `<endpointId>.endpoint.events.<region>.amazonaws.com` with authSchemes ["sigv4a"], and every AWS SDK switches to SigV4A (`AWS4-ECDSA-P256-SHA256`) as soon as EndpointId is set. A well-formed call is AUTHENTICATED and then answered on its merits: PutEvents returns 200 with FailedEntryCount 0 and the entry is routed to the endpoint's currently healthy Region (the primary bus while the endpoint's Route 53 health check is healthy, the secondary Region's bus after it goes unhealthy). PutEvents models only InternalException (500) — an authentication refusal of a correctly signed request is not one of its outcomes.

Emulator: HTTP 403 `AccessDenied` with the message `Sign the request with the emulator credentials`, raised on the very first PutEvents the check makes through the endpoint (the positive control, before any failover). In that message every word is fixed text; it carries no value from the request. Because the call never reaches the events handler, the endpoint's DNS name, the entry, the primary/secondary routing and the failover itself are all unobservable.

Why: a client that configures a global endpoint for Region failover — the documented EventBridge high-availability pattern — is told its credentials are wrong on every publication, whatever its request contains. Nothing published through the endpoint ever reaches either bus's rule targets, and a correctly signed SigV4A request is indistinguishable from a genuinely unauthenticated one.

Fix: the request-authentication layer the multi-service front door registers — it must recognise and admit the `aws.auth#sigv4a` scheme (`AWS4-ECDSA-P256-SHA256`, whose credential scope carries no Region) beside plain `AWS4-HMAC-SHA256`, so the events service's own PutEvents handler and global-endpoint routing get to answer the request. Related OPEN issue 20261211T090500Z-events-global-endpoint-publication-refused-by-the-sigv4-only-authenticator.md reports the same refusal from the WIRE corpus (fixture events-put-events-endpoint-id-needs-one-dot-between-labels) and names the core files involved; it does not carry this behavioral check's replay key, so this check's divergence is reported here and should be re-replayed with it. Related open issues 20261109T171600Z-cloudwatch-eventbridge-global-endpoint-putevents-with-an-endpointid-is.md and 20261029T235600Z-events-global-endpoints-skip-validation-and-existence-checks.md cover the earlier routing and CreateEndpoint-validation halves.

Traces: cloudwatch__events__route53__sqs.cloudwatch-alarm-breach-fails-the-global-endpoint-over-to-secondary.

## Evidence
Failing check cloudwatch__events__route53__sqs.cloudwatch-alarm-breach-fails-the-global-endpoint-over-to-secondary ([error]):

  File "context.py", line 123, in wrapper
    return func(*args, **kwargs)
  File "client.py", line 1100, in _make_api_call
    raise error_class(parsed_response, operation_name)
  botocore.exceptions.ClientError: An error occurred (AccessDenied) when calling the PutEvents operation: Sign the request with the emulator credentials

The failing call is the check's positive control (check body, `put_via_endpoint(before_marker, ...)`):

  events.put_events(EndpointId=<endpoint id from DescribeEndpoint>, Entries=[{
      "EventBusName": "arn:aws:events:<home region>:<account>:event-bus/default",
      "Source": <unique source>, "DetailType": "sim2real-global-endpoint-failover",
      "Detail": "{\"marker\": \"<marker>\"}"}])

Expected: HTTP 200, FailedEntryCount 0, and the entry delivered to the primary Region's rule target (the check then breaches the CloudWatch alarm behind the endpoint's Route 53 CLOUDWATCH_METRIC health check and expects the same call to reach only the secondary Region's target).
Actual:   HTTP 403, Error Code `AccessDenied`, Error Message `Sign the request with the emulator credentials` (all fixed text) — answered before the events handler runs, because the request is signed with SigV4A rather than SigV4.

Everything the check does before that call succeeded against the emulator: PutMetricAlarm/DescribeAlarms, Route 53 CreateHealthCheck + ChangeTagsForResource, CreateEndpoint and DescribeEndpoint polling to State ACTIVE, and PutRule/PutTargets plus the SQS queue policies in both Regions.

Smithy (eventbridge) PutEvents: input member EndpointId @length min 1 max 50, @pattern ^[A-Za-z0-9\-]+[\.][A-Za-z0-9\-]+$; errors: InternalException (500) only. A 403 AccessDenied is not a modelled outcome of PutEvents.

## Steps to Reproduce
1. Build and boot the emulator from this checkout with request authentication on (the default).
2. PutMetricAlarm on a custom metric with TreatMissingData=missing, then Route 53 CreateHealthCheck of Type CLOUDWATCH_METRIC naming that alarm.
3. events.CreateEndpoint with RoutingConfig.FailoverConfig.Primary.HealthCheck = that health check ARN, Secondary.Route = another Region, EventBuses = [primary default bus ARN, secondary default bus ARN], ReplicationConfig DISABLED; poll DescribeEndpoint until State is ACTIVE and read EndpointId.
4. In both Regions, create an SQS queue, grant events.amazonaws.com sqs:SendMessage for the rule ARN, and PutRule/PutTargets on the default bus for the test source.
5. Call PutEvents with EndpointId = the endpoint id and one entry (an SDK signs this with SigV4A).
   Expected: HTTP 200, FailedEntryCount 0, and the event delivered to the primary Region's queue.
   Observed: HTTP 403 AccessDenied "Sign the request with the emulator credentials".
6. Put a breaching datapoint on the alarm's metric, wait for the health check's observations to read Failure:, and repeat step 5 — expect the event to reach only the secondary Region's queue and never the primary's.
7. Replay the check in trace_ids.
