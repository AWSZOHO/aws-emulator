Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: route53__servicediscovery.custom-health-unhealthy-relay-drops-the-instance-from-the-route53-answer-until-relayed-healthy route53__servicediscovery.dns-service-name-differing-only-by-case-rejected route53__servicediscovery.record-change-in-a-cloud-map-linked-zone-rejected route53__servicediscovery.register-instance-in-srv-service-without-port-rejected-and-writes-no-route53-record route53__servicediscovery.srv-record-target-is-instance-service-namespace-hostname-backed-by-an-a-record route53__servicediscovery.weighted-srv-service-publishes-an-srv-record-set-and-its-target-a-record-in-route53
Issue-Key: route53__servicediscovery.custom-health-unhealthy-relay-drops-the-instance-from-the-route53-answer-until-relayed-healthy|run#20|AssertionError|assert all(checks.values()) and len(set(checks.values())) == len(checks), (
Issue-Key: route53__servicediscovery.dns-service-name-differing-only-by-case-rejected|_refusal#5|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {got!r}")
Issue-Key: route53__servicediscovery.record-change-in-a-cloud-map-linked-zone-rejected|_refusal#27|AssertionError|raise AssertionError(f"the change was expected to be refused but was accepted: {result!r}")
Issue-Key: route53__servicediscovery.register-instance-in-srv-service-without-port-rejected-and-writes-no-route53-record|_await_sets#21|Timeout|got = _sets_for(r53, zone_id, set_id)
Issue-Key: route53__servicediscovery.srv-record-target-is-instance-service-namespace-hostname-backed-by-an-a-record|_converge#17|Timeout|got = _zone_records(r53, zone_id)
Issue-Key: route53__servicediscovery.weighted-srv-service-publishes-an-srv-record-set-and-its-target-a-record-in-route53|_until#20|Timeout|seen = read()
Issue-Finder-Service: com.amazonaws.route53#AWSDnsV20130401
Issue-Trace-Services: com.amazonaws.route53#AWSDnsV20130401 com.amazonaws.servicediscovery#Route53AutoNaming_v20170314
Issue-Commit: 8e81846a28a05691222aa1525cff8231fe278632

# route53__servicediscovery: 4 net-new causes — Cloud Map record sets carry no health check id, case-colliding DNS service names and record changes in a linked zone are accepted, and the SRV scenarios never reach a verdict

> _Note: this issue was identified against the code base at commit `8e81846a28a05691222aa1525cff8231fe278632`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RegisterInstance

## Description
Four net-new root causes under the route53__servicediscovery heading. Each cause is numbered with its own failing check ids; all four must be closed before submitting.

Cause 1 of 4: the Route 53 record sets Cloud Map writes for a custom-health-check service carry no health check id, so a relayed UNHEALTHY status cannot take an instance out of the answer.
AWS: per the services-health-checks documentation, a service with a custom health check gets one Route 53 health check per registered instance and each instance's record set carries its own HealthCheckId; relaying UNHEALTHY through UpdateInstanceCustomHealthStatus takes that instance's address out of the answer for the service name while its sibling stays answered, and relaying HEALTHY brings it back.
Emulator: each instance's record set carries no health check id at all — the per-instance ids read {'node-a': None, 'node-b': None}.
Why: custom health status has no effect on resolution: both instances are answered forever, so a client that drains an instance by reporting it unhealthy keeps receiving its address — the core promise of Cloud Map custom health checking.
Fix: the Cloud Map RegisterInstance path — a health check must be created per instance for a service with HealthCheckCustomConfig and its id set on the record set written to Route 53, with the custom status driving that health check's state.
Traces: route53__servicediscovery.custom-health-unhealthy-relay-drops-the-instance-from-the-route53-answer-until-relayed-healthy.

Cause 2 of 4: CreateService accepts a DNS-namespace service name that differs from an existing one only by case.
AWS: per the creating-services documentation, in a DNS namespace a service whose name differs from an existing service's only by case is refused, because Route 53 would give both the same DNS name; an API-only (HTTP) namespace accepts the same pair.
Emulator: the colliding CreateService succeeds and returns the full Service ({'Id': 'srv-...', 'Name': 'Billing', 'NamespaceId': 'ns-...', 'DnsConfig': {...}, 'Type': 'DNS_HTTP', ...}).
Why: two services then map to one DNS name — whichever registers last wins, silently stealing the other's record set — and the refusal a client depends on to catch the collision at create time never happens.
Fix: the CreateService handler's name-uniqueness check for DNS namespaces, which must compare case-insensitively (and stay case-sensitive for API-only namespaces).
Traces: route53__servicediscovery.dns-service-name-differing-only-by-case-rejected.

Cause 3 of 4: Route 53 accepts a direct record change in the hosted zone Cloud Map created for a DNS namespace.
AWS: per the LinkedService reference, a hosted zone created by Cloud Map is owned by that service: ChangeResourceRecordSets against it is refused and the zone keeps exactly Cloud Map's records, while the same change in an ordinary zone is applied.
Emulator: the change is accepted — 200 with a PENDING ChangeInfo ({'ChangeInfo': {'Id': '/change/CYRD62Y9WLY3779', 'Status': 'PENDING', ...}}).
Why: a caller can hand-edit (or delete) records Cloud Map owns, so the namespace's view of its instances and the zone's contents diverge with no error; the ownership boundary that keeps Cloud Map authoritative is absent.
Fix: the ChangeResourceRecordSets handler's ownership gate — a zone whose LinkedService names Cloud Map must refuse direct record changes.
Traces: route53__servicediscovery.record-change-in-a-cloud-map-linked-zone-rejected.

Cause 4 of 4: the SRV-service scenarios never reach a verdict — all three consume their entire budget.
AWS: in an SRV service each instance's Route 53 SRV value is "1 1 <port> <instance>.<service>.<namespace>." with an A record at that hostname carrying its address, so the SRV target resolves inside the zone; deregistering one instance removes all of its record sets and leaves the other's; a WEIGHTED SRV service publishes an SRV record set and its target A record; and RegisterInstance into an SRV service without AWS_INSTANCE_PORT is refused with InvalidInput, Route 53 getting no record set for that instance, while a sibling with a port gets its SRV and A sets.
Emulator: recorded behavior only — each of the three checks is killed by the 60 s budget ("Check timed out after 60.0s") while polling Route 53 for the record sets Cloud Map should have written, so neither the SRV/A publication nor the missing-port refusal is ever observed.
Why: SRV service discovery cannot be used or verified at all: a client registering an instance never sees the SRV and A sets it must resolve, and the missing-port refusal it relies on to catch a bad registration cannot be exercised.
Fix: the Cloud Map RegisterInstance/DeregisterInstance path for SRV services — the SRV record set (priority/weight/port/target) and the target A record must be written to and removed from the linked zone, and AWS_INSTANCE_PORT must be required before anything is written; whatever in that path does not settle inside the budget must be found with it.
Traces: route53__servicediscovery.register-instance-in-srv-service-without-port-rejected-and-writes-no-route53-record, route53__servicediscovery.srv-record-target-is-instance-service-namespace-hostname-backed-by-an-a-record, route53__servicediscovery.weighted-srv-service-publishes-an-srv-record-set-and-its-target-a-record-in-route53.

## Evidence
Behavioral suite simparity-behavioral-aws-v1 replayed against the emulator built from this checkout (242/352 passed, bootstrap_signal=false). Heading route53__servicediscovery: 4/10 passed, 6 failing checks, all net-new (no ALREADY FILED / OWNED marker); they cluster into the four causes above.

Cause 1 — "AssertionError: each instance's record set should carry its own health check id, got {'node-a': None, 'node-b': None}".
Cause 2 — "AssertionError: expected a refusal, but the call succeeded: {'Service': {'Id': 'srv-fa8idop2ufxhy54i', 'Arn': 'arn:aws:servicediscovery:us-west-2:000000000000:service/srv-fa8idop2ufxhy54i', 'Name': 'Billing', 'NamespaceId': 'ns-og31zxbpfgxsq04l', 'InstanceCount': 0, 'DnsConfig': {'NamespaceId': 'ns-og31zxbpfgxsq04l', 'RoutingPolicy': 'MULTIVALUE', 'DnsRecords': [{'Type': 'A', 'TTL': 60}]}, 'Type': 'DNS_HTTP', ...}, 'ResponseMetadata': {'HTTPStatusCode': 200 ...}}" — the service already exists under a name differing only by case.
Cause 3 — "AssertionError: the change was expected to be refused but was accepted: {'ResponseMetadata': {'HTTPStatusCode': 200, 'HTTPHeaders': {'content-type': 'text/xml', 'content-length': '255'...}}, 'ChangeInfo': {'Id': '/change/CYRD62Y9WLY3779', 'Status': 'PENDING', ...}}".
Cause 4 — three checks, each "Error: Check timed out after 60.0s" with no response recorded; all three poll ListResourceRecordSets for the SRV and A sets Cloud Map must write (the register-without-port check additionally grades the InvalidInput refusal).

## Steps to Reproduce
1. git clone the project repository and boot the emulator built from that checkout.
2. Replay behavioral suite simparity-behavioral-aws-v1 and look under '### route53__servicediscovery'.
3. Cause 1: create a DNS namespace and a service with HealthCheckCustomConfig, register two instances, and read the zone's record sets — each instance's set must carry its own HealthCheckId; relay UNHEALTHY for one instance and confirm its address leaves the answer for the service name while its sibling stays, then relay HEALTHY and confirm it returns.
4. Cause 2: in a DNS namespace create service 'Billing', then create 'billing' — the second must be refused; the same pair must be accepted in an API-only namespace.
5. Cause 3: create a private/public DNS namespace, find the hosted zone Cloud Map created for it, and call ChangeResourceRecordSets against that zone — it must be refused and the zone must keep only Cloud Map's records; the same change in an ordinary zone must be applied.
6. Cause 4: create an SRV (and a WEIGHTED SRV) service, RegisterInstance without AWS_INSTANCE_PORT (must be InvalidInput with no record set written) and with a port (must publish 'SRV 1 1 <port> <instance>.<service>.<namespace>.' plus the target A record); deregister one instance and confirm only its record sets are removed — all well inside the check budget.
