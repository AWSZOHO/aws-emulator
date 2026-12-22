Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: elbv2__route53.private-zone-alias-to-load-balancer-lists-lower-cased-dualstack-name elbv2__route53.private-zone-alias-to-name-outside-load-balancer-zone-rejected
Issue-Key: elbv2__route53.private-zone-alias-to-load-balancer-lists-lower-cased-dualstack-name|run#11|AssertionError|assert re.fullmatch(r"internal-[A-Za-z0-9-]+-[0-9]+", labels[0]) and (
Issue-Key: elbv2__route53.private-zone-alias-to-name-outside-load-balancer-zone-rejected|run#11|AssertionError|assert re.fullmatch(r"internal-[A-Za-z0-9-]+-[0-9]+", labels[0]) and (
Issue-Finder-Service: com.amazonaws.route53#AWSDnsV20130401
Issue-Trace-Services: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10 com.amazonaws.route53#AWSDnsV20130401
Issue-Commit: 71f43dff02cb2adcfa2c86223f9124f3b0aab001

# elbv2__route53: an internal load balancer's DNSName is published as a bare "127.0.0.1:<port>" authority, so no Route 53 alias target can be formed from it

> _Note: this issue was identified against the code base at commit `71f43dff02cb2adcfa2c86223f9124f3b0aab001`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateLoadBalancer

## Description
Cause 1 of 1: CreateLoadBalancer publishes LoadBalancer.DNSName as a host:port authority instead of an ELBv2 DNS name, so an internal-scheme load balancer has no name a Route 53 alias target can point at. Failing checks: elbv2__route53.private-zone-alias-to-load-balancer-lists-lower-cased-dualstack-name, elbv2__route53.private-zone-alias-to-name-outside-load-balancer-zone-rejected.

AWS: Smithy (com.amazonaws.elasticloadbalancingv2#LoadBalancer$DNSName) documents DNSName as "The public DNS name of the load balancer", paired with CanonicalHostedZoneId, "The ID of the Amazon Route 53 hosted zone associated with the load balancer". AWS publishes a load balancer created with Scheme=internal under a dotted DNS name whose first label is `internal-<LoadBalancerName>-<digits>` and whose next two labels are the Region and `elb` (i.e. `internal-<name>-<id>.<region>.elb.amazonaws.com`); the published name carries the load balancer's own mixed-case name, which is what makes Route 53's lower-cased, trailing-dot alias-target listing observable. Recorded behavior: the checks require `labels[0]` to match `internal-[A-Za-z0-9-]+-[0-9]+` and `labels[1:3] == [region, "elb"]`, and then build the alias target `dualstack.<DNSName>` against the load balancer's CanonicalHostedZoneId. No port is ever part of DNSName — the listener port is a separate field.

Emulator: CreateLoadBalancer for an internal `application` load balancer returns DNSName as a bare loopback authority with an embedded port and no labels at all ('127.0.0.1:39103' in the first check, '127.0.0.1:37505' in the second). It carries no `internal-` prefix, no Region label, no `elb` label, and is not a DNS name. (The particular host and port are per-run values and are NOT the requirement; the requirement is the label structure and the `internal-` prefix.) Both checks stop at that assertion, so the Route 53 half of the scenario — that ListResourceRecordSets lists the alias target lower-cased with a trailing dot, and that an alias to a name outside the load balancer's zone is refused — is never reached.

Why: a client that reads DNSName and uses it as AWS documents it gets something unusable — it cannot resolve the name, cannot build `dualstack.<DNSName>` for an A alias, and cannot tell an internal load balancer from an internet-facing one by the `internal-` prefix. An alias record created from this value names a host that is not a DNS name, so Route 53 alias-target validation and listing can never behave as AWS does.

Fix: the elbv2 CreateLoadBalancer handler / load-balancer state that synthesizes DNSName — it must derive a scheme-aware, Region-qualified ELBv2 DNS name from the load balancer's name and id, and must not embed a port in it. Related open issues describe the same symptom under OTHER service headings and other check keys, and the suite did not mark these two checks as owned by any of them: 20261222T034940Z-elbv2-2-net-new-causes-a-deregistered-target.md, 20261206T232043Z-ec2-elbv2-an-internal-scheme-load-balancer-s.md, 20261217T011029Z-elbv2-8-net-new-causes-dnsname-published-as.md.

Traces: the two checks listed above, both failing on the identical DNSName-shape assertion.

## Evidence
Expected (AWS): CreateLoadBalancer(Scheme=internal, Type=application) -> DNSName of the form `internal-<LoadBalancerName>-<digits>.<region>.elb.amazonaws.com` (first label matches `internal-[A-Za-z0-9-]+-[0-9]+`, labels[1:3] == [<region>, "elb"]), mixed-case, no port.
Actual (emulator): DNSName == '127.0.0.1:39103' (check 1) / '127.0.0.1:37505' (check 2).
Replay output: AssertionError: an internal load balancer published DNSName '127.0.0.1:39103' at check_elbv2__route53_private_zone_alias_to_load_balancer_lists_lower_cased_dualstack_name.py line 125; AssertionError: an internal load balancer published DNSName '127.0.0.1:37505' at check_elbv2__route53_private_zone_alias_to_name_outside_load_balancer_zone_rejected.py line 134.

## Steps to Reproduce
1. ec2: create a VPC with at least two subnets in distinct AZs.
2. elbv2: CreateLoadBalancer(Name=<mixed-case name>, Subnets=[...], Scheme="internal", Type="application", IpAddressType="ipv4").
3. Read LoadBalancers[0].DNSName: it is '127.0.0.1:<port>' instead of `internal-<name>-<id>.<region>.elb.amazonaws.com`.
4. route53: CreateHostedZone (private, associated to that VPC) and ChangeResourceRecordSets CREATE an A alias with AliasTarget={HostedZoneId: CanonicalHostedZoneId, DNSName: "dualstack." + DNSName} — the target is not a DNS name, so the lower-cased trailing-dot listing in ListResourceRecordSets cannot be observed.
