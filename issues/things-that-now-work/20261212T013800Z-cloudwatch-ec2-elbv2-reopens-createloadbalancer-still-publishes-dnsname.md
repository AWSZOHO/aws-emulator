Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudwatch__ec2__elbv2.metrics-elbv2-apigw-alb-empty-target-group-503-counted-as-elb-5xx-not-target-5xx cloudwatch__ec2__elbv2.metrics-elbv2-apigw-alb-failing-health-endpoint-flips-healthy-and-unhealthy-host-count cloudwatch__ec2__elbv2.metrics-elbv2-apigw-alb-request-metrics-exact-counts-code-split-and-literal-dimensions cloudwatch__ec2__elbv2.obs-elbv2-1-alb-rejects-malformed-requests-elb-504-and-keepalive-connection-metrics
Issue-Key: cloudwatch__ec2__elbv2.metrics-elbv2-apigw-alb-empty-target-group-503-counted-as-elb-5xx-not-target-5xx|_http#1|PublishedUrlRejected|_url, _route = ctx.endpoint_route(url)
Issue-Key: cloudwatch__ec2__elbv2.metrics-elbv2-apigw-alb-failing-health-endpoint-flips-healthy-and-unhealthy-host-count|_http#1|PublishedUrlRejected|_url, _route = ctx.endpoint_route(url)
Issue-Key: cloudwatch__ec2__elbv2.metrics-elbv2-apigw-alb-request-metrics-exact-counts-code-split-and-literal-dimensions|_http#1|PublishedUrlRejected|_url, _route = ctx.endpoint_route(url)
Issue-Key: cloudwatch__ec2__elbv2.obs-elbv2-1-alb-rejects-malformed-requests-elb-504-and-keepalive-connection-metrics|_http#1|PublishedUrlRejected|_url, _route = ctx.endpoint_route(url)
Issue-Finder-Service: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Trace-Services: com.amazonaws.cloudwatch#GraniteServiceVersion20100801 com.amazonaws.ec2#AmazonEC2 com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Commit: 6c89bbfd8fa874435011185b95de2d8a5e5db661

# cloudwatch__ec2__elbv2: REOPENS — CreateLoadBalancer still publishes DNSName as an unserved "<name>-<id>.<region>.elb.localhost:<port>" authority, so no AWS/ApplicationELB request metric can be driven

> _Note: this issue was identified against the code base at commit `6c89bbfd8fa874435011185b95de2d8a5e5db661`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Resolution

Cause 1 of 1 is SERVED in the current code base, and the published value is no longer the host
name with a port glued on that this report was filed against.

`CreateLoadBalancer` publishes, as `DNSName`, the `host:port` of the socket this emulator opened
for that load balancer — the address the core says that socket is dialable at, or the address the
provisioning caller reached this emulator at on that socket's own port where the bind named every
address of the machine
(`src/state/load_balancer_minting.rs`, `src/state/load_balancer_endpoint.rs`, over
`service_common::data_plane_addressing::published_listener_authority_reached_at`). The NAME Elastic
Load Balancing's own form gives the load balancer is kept BESIDE that address, where every
resolver of this emulator answers it with the load balancer's nodes and where a request carrying it
as its `Host` is claimed by the load balancer's listeners; it is not the value a client is handed
to dial, because a name minted under the zone a resolver answers with the loopback interface
resolves nowhere on the machine a client outside this process runs on.

So a client that reads the member and connects to it reaches this load balancer's listener: a
request dialled to the published value is answered by the listener's own actions, by the rule the
request matches, and by the statuses the load balancer generates itself, each counted into the
`AWS/ApplicationELB` series under the `app/<name>/<id>` dimension value of its ARN. A replay of
this report's four checks gets past the `PublishedUrlRejected` step every one of its
`Issue-Key` lines names and now ends in the data-plane `502` that
`issues/things-that-do-not-work/20261110T192713Z-cloudwatch-ec2-elbv2-an-alb-answers-http-502.md`
owns — that report carries those four checks' `_poll_until` keys — so the published address is not
what stops them any more.

Pinned by the crate's own suites, which this change widens with the ROUTING SHAPE three of the
four checks use: `tests/all/published_address_serves_its_own_statuses.rs` now dials the published
address with the header field a listener rule matches on and reads the load balancer's own `503`
for the empty group that rule forwards to, beside the default action's answer and the framing it
refuses. `tests/all/published_dns_name_is_a_host_name.rs` and
`tests/all/published_dns_name_is_dialled_as_it_stands.rs` hold the published value to an address
this emulator answers on — the name nowhere inside it — for every family, scheme and Region.

The sections below are the report as it was filed, kept for the record.

## Operation
CreateLoadBalancer

## Description
REOPENS 20261206T173848Z-cloudwatch-ec2-elbv2-createloadbalancer-publishes-dnsname-as-an.md: its fix left the call refused.

Cause 1 of 1: the ALB's published endpoint names a host the emulator does not serve and carries a port inside the authority, so no traffic can be sent through the listener and none of the AWS/ApplicationELB metric behaviours (ELB-vs-target 5xx split, healthy/unhealthy host count, exact request counts and dimensions, 504/keep-alive connection metrics) is observable. Failing checks: the four cloudwatch__ec2__elbv2 metrics checks listed under Traces.

AWS: Smithy com.amazonaws.elasticloadbalancingv2#LoadBalancer member DNSName — "The public DNS name of the load balancer." A port-less DNS host name resolving to the node addresses, with the listener answering on that host at the listener's Port; driving requests through it is what causes AWS/ApplicationELB RequestCount, HTTPCode_ELB_5XX_Count, HTTPCode_Target_*_Count, HealthyHostCount/UnHealthyHostCount and the connection metrics to be published. In an emulator the published authority must be one the emulator is actually reached on.
Emulator: DNSName is published as <lb-name>-<id>.<region>.elb.localhost:<port> and the warm-up request is refused before it is sent: `simparity.published.PublishedUrlRejected: endpoint_url was given http://<name>-<id>.us-west-2.elb.localhost:<port>/warm/ok (published by the emulator or built by the check): its host is not one of the emulator's own hosts; a customer of the emulator needs http(s)://127.0.0.1:<emulator port>/<resource path>, or http(s)://<own host>:<port>/<path> on a per-resource listener`. The refusal sentence is fixed text; names, ids and ports are per-run values.
Why: a client cannot generate any load-balancer traffic, so every ALB observability workflow — counting 5xx by origin, watching host counts flip on a failing health endpoint, asserting request counts per status class and per dimension — is impossible even though PutMetricData/GetMetricStatistics themselves work.
Fix: the DNSName synthesis in the CreateLoadBalancer handler and the elbv2 data-plane listener binding that must serve that name, so requests reach the listener and the ALB metric emission path runs.
Traces: cloudwatch__ec2__elbv2.metrics-elbv2-apigw-alb-empty-target-group-503-counted-as-elb-5xx-not-target-5xx, cloudwatch__ec2__elbv2.metrics-elbv2-apigw-alb-failing-health-endpoint-flips-healthy-and-unhealthy-host-count, cloudwatch__ec2__elbv2.metrics-elbv2-apigw-alb-request-metrics-exact-counts-code-split-and-literal-dimensions, cloudwatch__ec2__elbv2.obs-elbv2-1-alb-rejects-malformed-requests-elb-504-and-keepalive-connection-metrics.

## Evidence
All four checks fail identically on the published endpoint, e.g.
[mismatch] cloudwatch__ec2__elbv2.metrics-elbv2-apigw-alb-empty-target-group-503-counted-as-elb-5xx-not-target-5xx
Actual: simparity.published.PublishedUrlRejected: endpoint_url was given http://sim2real-mlb-18a0d69cc391-4153224322.us-west-2.elb.localhost:34423/warm/ok (published by the emulator or built by the check): its host is not one of the emulator's own hosts; a customer of the emulator needs http(s)://127.0.0.1:43307/<resource path>, or http(s)://<own host>:<port>/<path> on a per-resource listener
Other instances: http://sim2real-mlb-b822351bc18e-9916808133.us-west-2.elb.localhost:39759/warm/ok, http://sim2real-mlb-762b2a2e4771-4378573583.us-west-2.elb.localhost:42889/warm/ok, http://sim2real-olb-7c494d590ac2-5846943096.us-west-2.elb.localhost:41247/warm/ok.
Expected (AWS): the GET reaches the listener (200 from the target, or the ALB's own 503/504), after which AWS/ApplicationELB datapoints for that load balancer are retrievable.
Host labels, ids and ports are per-run values; the requirement is a port-less host the emulator serves.

## Steps to Reproduce
1. elbv2.CreateLoadBalancer(Type=application, Scheme=internet-facing, Subnets=<two subnets>), CreateTargetGroup, CreateListener(Protocol=HTTP, Port=80).
2. Read LoadBalancer.DNSName and send GET http://<DNSName>/warm/ok. Observed: the published value is <name>-<id>.<region>.elb.localhost:<port>, a host:port authority the emulator is not reached on, so the warm-up request cannot be made and the check stops here.
3. Intended continuation: with an empty target group expect a 503 counted in HTTPCode_ELB_5XX_Count (not Target_5XX); with a failing health endpoint expect HealthyHostCount/UnHealthyHostCount to flip; with a mix of statuses expect exact RequestCount and per-code splits on the literal LoadBalancer/TargetGroup dimensions; with malformed/keep-alive traffic expect the ELB 504 and connection metrics.
