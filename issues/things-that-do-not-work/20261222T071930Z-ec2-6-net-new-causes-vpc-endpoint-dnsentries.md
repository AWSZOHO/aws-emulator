Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2.asvpce-streaming-vpce-round-trips-interface-shape ec2.run-instances-placement-zone-id-outside-subnet-zone-rejected ec2.launch-template-zone-id-with-subnet-in-other-zone-rejected ec2.m8id-32xlarge-ena-queue-counts-over-the-published-maxima-rejected ec2.ena-queue-count-above-the-m8i-flex-2xlarge-interface-maximum-rejected ec2.ena-queue-count-over-the-m8gb-large-interface-maximum-rejected ec2.nfwr-workload-instance-default-route-resolves-dmz-attachment ec2.run-instances-ena-queue-count-above-eight-on-m8a-2xlarge-rejected ec2.run-instances-enclave-options-rejected-on-unsupported-type ec2.tgwc-attachment-second-route-table-association-rejected ec2.tgwc-attachments-associate-propagate-and-route-both-vpcs ec2.tgwc-unpropagated-route-table-blocked-from-return-route ec2.transit-gateway-connect-fifth-peer-rejected ec2.dpeer-bidirectional-traffic-needs-the-peer-route-on-both-sides ec2.spotint-cancelling-a-fulfilled-spot-request-leaves-the-guest-running-with-no-notice ec2.spotint-spot-price-below-market-is-never-fulfilled-and-launches-no-instance
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2.asvpce-streaming-vpce-round-trips-interface-shape|run#25|AssertionError|assert sorted(set(dns) & set(private_names)) == sorted(private_names), (
Issue-Key: ec2.run-instances-placement-zone-id-outside-subnet-zone-rejected|run#17|AssertionError|assert message.startswith(head) and message.endswith(tail), (
Issue-Key: ec2.launch-template-zone-id-with-subnet-in-other-zone-rejected|run#19|AssertionError|assert message.startswith(head) and message.endswith(tail), (
Issue-Key: ec2.m8id-32xlarge-ena-queue-counts-over-the-published-maxima-rejected|run#29|AssertionError|assert over == ("InvalidParameterValue",
Issue-Key: ec2.dpeer-bidirectional-traffic-needs-the-peer-route-on-both-sides|<lambda>#5|Timeout|sent = _call_with_retry(lambda: ssm.send_command(
Issue-Key: ec2.spotint-cancelling-a-fulfilled-spot-request-leaves-the-guest-running-with-no-notice|_poll#38|Timeout|time.sleep(interval_s)
Issue-Key: ec2.spotint-spot-price-below-market-is-never-fulfilled-and-launches-no-instance|run#21|Timeout|time.sleep(2)
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: 4c8bd76a8aae71cb9993e997b70c7f7eb3b90815

# ec2: 6 net-new causes — VPC endpoint DnsEntries serve loopback IPs, zone-ID/subnet-zone refusal message names zone IDs and the wrong parameter, m8id.32xlarge ENA queue maxima unvalidated, and three flows that never settle in budget

> _Note: this issue was identified against the code base at commit `4c8bd76a8aae71cb9993e997b70c7f7eb3b90815`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RunInstances

## Description
Six distinct net-new root causes found in the behavioral replay of the `ec2` service. Each is numbered below with its own failing check ids; all six must be closed before this issue is submitted.

=== Cause 1 of 6: interface VPC endpoint DnsEntries publish a bare loopback IP instead of the endpoint's DNS names ===
AWS: Smithy (com.amazonaws.ec2) DnsEntry has members DnsName ("The DNS name.") and HostedZoneId ("The ID of the private hosted zone."). For an interface VPC endpoint whose service advertises private DNS names, CreateVpcEndpoint/DescribeVpcEndpoints return one DnsEntry per advertised private DNS name plus the per-endpoint regional and zonal vpce names; every DnsName is a DNS hostname, never an IP literal. For the AppStream streaming service the advertised private names are of the form `streaming.appstream.<region>.amazonaws.com` and `streaming.appstream.<region>.api.aws` (the region comes from the request's endpoint, not from any recording).
Emulator: every DnsEntry.DnsName is the literal `127.0.0.1`, so none of the advertised private names appears. Replay: "AssertionError: every advertised private name ['streaming.appstream.us-west-2.amazonaws.com', 'streaming.appstream.us-west-2.api.aws'] must be among the DnsEntries ['127.0.0.1', '127.0.0.1', '127.0.0.1', '127.0.0.1']".
Why: a client that reads DnsEntries to learn which name to dial, or to pin a zonal endpoint name, gets an address literal it cannot use as a hostname and can never find the service's private DNS name; name-based routing through the endpoint is impossible.
Fix: the VpcEndpoint serializer/state that populates DnsEntries for interface endpoints (it must mint DNS names, and may not substitute the host address the emulator happens to be reached on). Open issues 20261202T125843Z-ec2-interface-vpc-endpoint-dnsentries-on-the-create-read.md, 20261202T101941Z-ec2-lambda-s3-sqs-interface-vpc-endpoint-dnsentries-publish-the-loopback-ip.md and 20261217T025809Z-ec2-scheduler-describevpcendpoints-publishes-dnsentries-0-dnsname-as.md describe the same shape of defect but do not carry this check's replay key.
Traces: ec2.asvpce-streaming-vpce-round-trips-interface-shape

=== Cause 2 of 6: the zone-ID / subnet-zone conflict refusal names zone IDs and the parameter `availabilityZoneId` ===
AWS: Smithy Placement.AvailabilityZoneId documents "On input, you can specify AvailabilityZone or AvailabilityZoneId, but not both". When RunInstances is given a Placement zone (directly or inherited from a launch template version) that is not the zone of the requested SubnetId, AWS answers HTTP 400 InvalidParameterValue with the message `Value (<requested-zone-name>) for parameter availabilityZone is invalid. Subnet '<subnet-id>' is in the availability zone <subnet-zone-name>`. Fixed text: "Value (", ") for parameter availabilityZone is invalid. Subnet '", "' is in the availability zone ". Variable parts taken from the request and state: the requested zone, the subnet id, and the subnet's zone — and AWS resolves a zone **ID** on input to that zone's **name** in the message, and names the parameter `availabilityZone`, not `availabilityZoneId`.
Emulator: the code InvalidParameterValue is right, the message is not: it echoes zone IDs and the input member name, e.g. "Value (usw2-az1) for parameter availabilityZoneId is invalid. Subnet 'subnet-00000000000000098' is in the availability zone usw2-az2" and "Value (usw2-az2) for parameter availabilityZoneId is invalid. Subnet 'subnet-0000000000000009a' is in the availability zone usw2-az1" (the ids/zones shown are this run's values; the defect is the two substitutions, not the values). Both the direct Placement.AvailabilityZoneId path and the launch-template-inherited path are affected, on DryRun and on the real launch.
Why: a client that parses the refusal to tell the operator which zone to use is handed opaque zone IDs and a parameter name that does not exist in its request, so error handling keyed on AWS's wording breaks.
Fix: the RunInstances placement validation that composes this InvalidParameterValue message — it must translate the zone id to the zone name and report the canonical parameter name `availabilityZone`.
Traces: ec2.run-instances-placement-zone-id-outside-subnet-zone-rejected, ec2.launch-template-zone-id-with-subnet-in-other-zone-rejected

=== Cause 3 of 6: m8id.32xlarge accepts an ENA queue count above the published per-interface maximum ===
AWS: Smithy InstanceNetworkInterfaceSpecification.EnaQueueCount ("The number of ENA queues to be created with the instance."). The same instance type's DescribeInstanceTypes publishes NetworkInfo.NetworkCards[].MaximumEnaQueueCountPerInterface (128 for m8id.32xlarge, which the check reads back from the emulator and matches). A request whose per-interface queue count exceeds that maximum is refused with InvalidParameterValue and the message `The ENA queue count for an interface on network card 0 exceeds the maximum allowed value of <MaximumEnaQueueCountPerInterface>` — fixed text with the published maximum substituted — and a DryRun of it is refused the same way rather than reported as a would-be success.
Emulator: a RunInstances DryRun asking for twice the published maximum (256 queues on one interface) answers DryRunOperation "Request would have succeeded, but DryRun flag is set." — no validation at all. Replay: "AssertionError: 256 queues on one interface gave ('DryRunOperation', 'Request would have succeeded, but DryRun flag is set.')".
Why: a client validating a launch shape against DryRun is told an impossible interface shape is acceptable, and a real launch will either be accepted wrongly or fail later with a different error.
Fix: the RunInstances network-interface validation (EnaQueueCount against the instance type's per-interface and per-card maxima), which must run before the DryRun short-circuit.
Traces: ec2.m8id-32xlarge-ena-queue-counts-over-the-published-maxima-rejected

=== Cause 4 of 6: the m8i-flex.2xlarge ENA queue flow never completes inside the check budget ===
AWS: recorded behavior only. The recording runs: DescribeInstanceTypes for m8i-flex.2xlarge (per-interface ENA queue maximum 4), a refused RunInstances one queue above that maximum, then a RunInstances at the maximum whose instance becomes readable through DescribeInstances (its primary attachment reporting EnaQueueCount = 4) and is then terminated. Every one of those calls answers promptly on AWS.
Emulator: the check's process outlived its 60 s budget and was killed before reaching any assertion — "Error: the check timed out: its process outlived its 60s budget and was killed". Hypothesis: the launch at the maximum never becomes readable (the check polls DescribeInstances for the primary attachment) or the termination never reaches a terminal state, so the poll loop runs to the budget.
Why: a client cannot complete the ordinary launch/read-back/terminate cycle for this instance type at all; the operation never settles rather than answering.
Fix: the RunInstances/DescribeInstances/TerminateInstances state transition for this instance type — the instance must become readable with its attachment's EnaQueueCount and must reach `terminated`.
Traces: ec2.ena-queue-count-above-the-m8i-flex-2xlarge-interface-maximum-rejected

=== Cause 5 of 6: bidirectional traffic across an accepted VPC peering never settles ===
AWS: recorded behavior only. The recording brings up two VPCs, an accepted VPC peering connection (DescribeVpcPeeringConnections reports `active`), a peer route in each VPC's route table, and then has a guest in each VPC fetch the other's HTTP nonce in both directions; with a route on only one side both directions time out at the client, and with routes on both sides each side answers 200 with the peer's nonce and the peer's hit counter advances.
Emulator: the check never reached an assertion inside its 60 s budget — "Error: Check timed out after 60.0s". Hypothesis: a step of that sequence (the peering reaching `active`, the route being installed, or the guest-to-guest path across the peering) never settles.
Why: a client that provisions a peering and then depends on cross-VPC reachability is left waiting on a state the emulator never reaches, so no cross-VPC traffic can be exercised.
Fix: the VPC peering state machine and the peering leg of the guest data plane (route installation and packet forwarding between peered VPCs). Sibling peering checks are owned by 20261207T230701Z-ec2-the-pending-acceptance-vpc-peering-blackhole-check.md and 20261219T061229Z-ec2-3-causes-deletevpcpeeringconnection-refuses-an-already-deleted.md, neither of which carries this check's replay key.
Traces: ec2.dpeer-bidirectional-traffic-needs-the-peer-route-on-both-sides

=== Cause 6 of 6: spot instance request lifecycle never settles ===
AWS: recorded behavior only. The recordings exercise RequestSpotInstances/RunInstances-backed spot instances end to end: a fulfilled request reports Status.Code `fulfilled` with its InstanceId, its instance reports InstanceLifecycle `spot`, CancelSpotInstanceRequests moves it to `request-canceled-and-instance-running` while the instance stays `running` (and IMDS still answers 404 on both interruption-notice paths), and terminating the instance leaves the request `instance-terminated-by-user`/`cancelled`; a spot price below the market price is never fulfilled and launches no instance.
Emulator: both checks ran out their 60 s budget without reaching an assertion — "Error: Check timed out after 60.0s". Hypothesis: the spot request never reaches a terminal/fulfilled status, or the spot-backed guest never becomes reachable, so the polling loops never finish.
Why: a client cannot observe any spot request outcome — neither fulfilment nor the never-fulfilled case — so spot capacity is unusable and nothing distinguishes a cancelled request from a live instance.
Fix: the spot instance request state machine (fulfilment, price evaluation, cancel/terminate status codes) and the spot-backed instance's path to running.
Traces: ec2.spotint-cancelling-a-fulfilled-spot-request-leaves-the-guest-running-with-no-notice, ec2.spotint-spot-price-below-market-is-never-fulfilled-and-launches-no-instance

## Evidence
Cause 1 — ec2.asvpce-streaming-vpce-round-trips-interface-shape:
  expected: every advertised private name of the endpoint service is present among DnsEntries[].DnsName
  actual:   AssertionError: every advertised private name ['streaming.appstream.us-west-2.amazonaws.com', 'streaming.appstream.us-west-2.api.aws'] must be among the DnsEntries ['127.0.0.1', '127.0.0.1', '127.0.0.1', '127.0.0.1']

Cause 2 — ec2.run-instances-placement-zone-id-outside-subnet-zone-rejected:
  expected: 400 InvalidParameterValue, message "Value (us-west-2b) for parameter availabilityZone is invalid. Subnet '<subnet-id>' is in the availability zone us-west-2a"
  actual:   400 InvalidParameterValue, message "Value (usw2-az1) for parameter availabilityZoneId is invalid. Subnet 'subnet-00000000000000098' is in the availability zone usw2-az2"
  (same on DryRun and on the real launch)
Cause 2 — ec2.launch-template-zone-id-with-subnet-in-other-zone-rejected:
  expected: 400 InvalidParameterValue, message "Value (us-west-2a) for parameter availabilityZone is invalid. Subnet '<subnet-id>' is in the availability zone us-west-2b"
  actual:   400 InvalidParameterValue, message "Value (usw2-az2) for parameter availabilityZoneId is invalid. Subnet 'subnet-0000000000000009a' is in the availability zone usw2-az1"

Cause 3 — ec2.m8id-32xlarge-ena-queue-counts-over-the-published-maxima-rejected:
  expected: ('InvalidParameterValue', 'The ENA queue count for an interface on network card 0 exceeds the maximum allowed value of 128')
  actual:   ('DryRunOperation', 'Request would have succeeded, but DryRun flag is set.')

Cause 4 — ec2.ena-queue-count-above-the-m8i-flex-2xlarge-interface-maximum-rejected:
  expected: the refusal above the per-interface maximum (4) and a successful launch at the maximum that reads back EnaQueueCount=4 and terminates
  actual:   Error: the check timed out: its process outlived its 60s budget and was killed (no assertion reached)

Cause 5 — ec2.dpeer-bidirectional-traffic-needs-the-peer-route-on-both-sides:
  expected: peering active, one-sided route => both directions time out at the client, two-sided route => HTTP 200 with the peer's nonce in both directions
  actual:   Error: Check timed out after 60.0s (no assertion reached)

Cause 6 — ec2.spotint-cancelling-a-fulfilled-spot-request-leaves-the-guest-running-with-no-notice and ec2.spotint-spot-price-below-market-is-never-fulfilled-and-launches-no-instance:
  expected: Status.Code transitions fulfilled -> request-canceled-and-instance-running -> instance-terminated-by-user/cancelled with the instance staying running; a below-market price never fulfils and launches nothing
  actual:   Error: Check timed out after 60.0s (no assertion reached), both checks

## Steps to Reproduce
Replay the behavioral suite against the emulator and re-run exactly these checks:
1. ec2.asvpce-streaming-vpce-round-trips-interface-shape — create an interface VPC endpoint for a service that advertises private DNS names and read DnsEntries[].DnsName from CreateVpcEndpoint/DescribeVpcEndpoints.
2. ec2.run-instances-placement-zone-id-outside-subnet-zone-rejected — RunInstances with Placement.AvailabilityZoneId naming one zone and SubnetId in another; read the InvalidParameterValue message (DryRun and real).
3. ec2.launch-template-zone-id-with-subnet-in-other-zone-rejected — same conflict inherited from a launch template version's Placement.AvailabilityZoneId.
4. ec2.m8id-32xlarge-ena-queue-counts-over-the-published-maxima-rejected — RunInstances DryRun on m8id.32xlarge with EnaQueueCount twice the published MaximumEnaQueueCountPerInterface.
5. ec2.ena-queue-count-above-the-m8i-flex-2xlarge-interface-maximum-rejected — the same flow on m8i-flex.2xlarge including the launch at the maximum, its read-back and its termination.
6. ec2.dpeer-bidirectional-traffic-needs-the-peer-route-on-both-sides — two VPCs, accepted peering, routes added one side then both, guest-to-guest HTTP both ways.
7. ec2.spotint-cancelling-a-fulfilled-spot-request-leaves-the-guest-running-with-no-notice and ec2.spotint-spot-price-below-market-is-never-fulfilled-and-launches-no-instance — request a spot instance, cancel it while running, then terminate; and request one below the market price.
