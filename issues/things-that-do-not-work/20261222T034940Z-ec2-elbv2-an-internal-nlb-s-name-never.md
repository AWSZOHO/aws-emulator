Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__elbv2.nlb-name-omits-the-zone-without-a-healthy-target-until-one-is-registered
Issue-Key: ec2__elbv2.nlb-name-omits-the-zone-without-a-healthy-target-until-one-is-registered|_wait_for#50|Timeout|time.sleep(pause_s)
Issue-Finder-Service: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Commit: 881bbe7136c554917b305d4ccc17722eb405c5f1

# ec2__elbv2: an internal NLB's name never stops answering the node address of a zone with no healthy target — the zonal DNS-health scenario reaches no verdict inside its budget

> _Note: this issue was identified against the code base at commit `881bbe7136c554917b305d4ccc17722eb405c5f1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateLoadBalancer

## Description
Cause 1 of 1: the zonal composition of an NLB's published DNS name never becomes observable, so the check is killed at its 60 s budget with nothing graded.
Failing check id: ec2__elbv2.nlb-name-omits-the-zone-without-a-healthy-target-until-one-is-registered
  AWS:      Recorded behavior only (the Smithy model types LoadBalancer.DNSName merely as "The public DNS name of the load balancer" and does not state zonal DNS composition; AWS documents the rule at elasticloadbalancing/latest/network/target-group-health-checks.html). The recorded behavior: a network load balancer's DNSName resolves to one A record per *enabled zone whose node has at least one healthy target*. With a healthy instance target registered only in the first zone, resolving the DNSName answers exactly that zone's node address (RCODE 0, the second zone's node address absent); after a healthy target is registered in the second zone as well, the same name answers both node addresses. The per-zone health gating of the published name — not any particular address — is the requirement.
  Emulator: the scenario never reaches any of those assertions. The check builds the VPC, two zonal subnets, a security group, a TCP target group, an internal NLB, a TCP:80 listener, two instances and a DNS-relay Lambda, then polls for the balancer's per-subnet node interfaces, for State.Code='active', for the first-zone target to read 'healthy', and finally resolves the DNSName through the relay. The run is killed before a verdict: replay output is "Error: Check timed out after 60.0s". No resolution of the published name, and no zonal add/remove transition, is observed at all.
  Why:      A client of an NLB relies on the published name to steer it away from a zone with no healthy capacity — that is the whole failover contract of cross-zone-disabled NLBs. Against the emulator the behavior cannot be exercised, so a client that resolves DNSName and connects per-zone gets no usable answer and any test of zonal failover is void. Because the run dies at the budget, the defect also masks whichever of the prerequisite steps (balancer node ENIs per subnet, State.Code reaching 'active', instance target reaching 'healthy', the name resolving at all) is the one that never settles.
  Fix:      The NLB zonal data path: the per-zone node interfaces the emulator attaches for a load balancer, the target-health evaluation that decides a zone has healthy capacity, and the DNS answer the emulator serves for a load balancer's published DNSName — each must settle in bounded time so the name can be resolved and its A set gated on per-zone target health. Belongs in the elbv2 load-balancer/target-health state and the name-resolution path serving the published DNSName (the ec2 side only supplies the node ENIs and instances).
  Traces:   ec2__elbv2.nlb-name-omits-the-zone-without-a-healthy-target-until-one-is-registered

Related already-open issues (none owns this check; the replay report did not mark it as filed or owned): 20261217T011029Z-ec2-elbv2-8-net-new-causes-geneve-target.md (other ec2__elbv2 causes, incl. DNSName published as host:port), 20261207T053635Z-elbv2-the-zonal-name-az-dnsname-of-an.md (the per-AZ zonal name <az>.<DNSName>, a different name), and 20261205T182509Z-elbv2-an-nlb-s-announced-node-address-and.md (the NLB node address never exercised on the wire).

## Evidence
Expected: with one healthy instance target in the first enabled zone only, an A query for the internal NLB's DNSName answers RCODE 0 with exactly that zone's node private address, and does NOT include the second zone's node address; after registering a target in the second zone and waiting for it to read 'healthy', the same name answers both node addresses.
Actual: no DNS answer is ever graded — the check is killed at its 60 s budget before reaching the first resolution. Replay output: "Error: Check timed out after 60.0s" for ec2__elbv2.nlb-name-omits-the-zone-without-a-healthy-target-until-one-is-registered. The waits that precede the resolution (one balancer network interface per subnet, DescribeLoadBalancers State.Code='active', DescribeTargetHealth state 'healthy' for the first instance) do not complete within the run.

## Steps to Reproduce
1. CreateVpc 10.88.0.0/16 and two subnets in two distinct Availability Zones (10.88.40.0/24, 10.88.50.0/24); CreateSecurityGroup and authorize TCP 8080 from the VPC CIDR.
2. CreateTargetGroup Protocol=TCP Port=8080 TargetType=instance, HealthCheckProtocol=TCP, HealthCheckIntervalSeconds=10, Healthy/UnhealthyThresholdCount=2.
3. CreateLoadBalancer Type='network' Scheme='internal' across both subnets; CreateListener TCP:80 forwarding to the group.
4. RunInstances one instance per subnet serving on 8080; create a Lambda that relays a DNS query to its own resolver.
5. Wait for exactly one ELB network interface per subnet (DescribeNetworkInterfaces filtered on description 'ELB <lb-id>') and for DescribeLoadBalancers State.Code='active'.
6. RegisterTargets the first-zone instance; poll DescribeTargetHealth until 'healthy'.
7. Resolve the balancer DNSName (A query via the relay) and compare the answer set to {first zone node address}; then register the second-zone instance, wait for 'healthy', and resolve again expecting both node addresses.
8. Observe that the run never reaches step 7 — it is killed at the 60 s budget.

Replay to confirm: ec2__elbv2.nlb-name-omits-the-zone-without-a-healthy-target-until-one-is-registered.
