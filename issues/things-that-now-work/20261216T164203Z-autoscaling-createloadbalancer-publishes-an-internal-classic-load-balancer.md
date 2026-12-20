Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: autoscaling.describe-load-balancers-pages-attached-classic-load-balancers
Issue-Shape-Id: com.amazonaws.autoscaling#AutoScaling_2011_01_01
Issue-Key: autoscaling.describe-load-balancers-pages-attached-classic-load-balancers|_internal_clb#5|AssertionError|assert dns.lower().startswith(f"internal-{name}".lower()), f"CreateLoadBalancer returned DNS name {dns!r}"
Issue-Finder-Service: com.amazonaws.autoscaling#AutoScaling_2011_01_01
Issue-Trace-Services: com.amazonaws.autoscaling#AutoScaling_2011_01_01
Issue-Commit: 54d76be746d1d9d3ea09ef7d237f5ee6df80e75f

# autoscaling: CreateLoadBalancer publishes an internal Classic load balancer's DNSName as a bare "<host>:<port>" authority with no `internal-<name>` prefix, so the DescribeLoadBalancers pagination check reaches no verdict

> _Note: this issue was identified against the code base at commit `54d76be746d1d9d3ea09ef7d237f5ee6df80e75f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateLoadBalancer

## Description
1 net-new cause. The failing check below is marked neither ALREADY FILED nor OWNED in this replay report, so no existing issue gates it; the open issues that report the same family of faults from other recorded keys are named under Fix.

Cause 1 of 1: the DNS name a Classic (elasticloadbalancing) load balancer publishes is a reachable socket authority of the emulator's own rather than a DNS host name, and it carries none of the scheme information AWS encodes in that name, so a client cannot tell an internal load balancer from an internet-facing one. Failing check: autoscaling.describe-load-balancers-pages-attached-classic-load-balancers.

AWS: Smithy com.amazonaws.elasticloadbalancing#ElasticLoadBalancing_v7 — CreateLoadBalancer input CreateAccessPointInput {LoadBalancerName required, Listeners required, AvailabilityZones/Subnets/SecurityGroups/Scheme/Tags}, output CreateAccessPointOutput {DNSName}, documented as "The DNS name of the load balancer"; DescribeLoadBalancers reports the identical value on LoadBalancerDescription.DNSName. The Scheme member is documented: "By default, Elastic Load Balancing creates an Internet-facing load balancer with a DNS name that resolves to public IP addresses... Specify internal to create a load balancer with a DNS name that resolves to private IP addresses." The value is therefore always a dotted, port-less host name, and for Scheme=internal it is prefixed with the fixed text `internal-` followed by the load balancer's own name: `internal-<LoadBalancerName>-<id>.<region>.elb.amazonaws.com`. Fixed text in that template: the `internal-` prefix, the `.elb.amazonaws.com` suffix and the absence of any `:<port>`. Variable parts filled from the request and from state: the LoadBalancerName the request carried, the generated id and the Region — none of which is a requirement on its own.

Emulator: CreateLoadBalancer(Scheme="internal", Subnets=[<subnet>], Listeners=[TCP 80 -> TCP 80]) answers HTTP 200 but returns DNSName as a bare socket authority — the replay recorded '127.0.0.1:41127', i.e. the emulator's own loopback host plus a listener port (the host and the port digits are per-run values; the defect is that the member is a `<host>:<port>` authority at all, with no `internal-<LoadBalancerName>` prefix and no dotted elb.amazonaws.com-shaped name). The check asserts only the shape (`dns.lower().startswith(f"internal-{name}".lower())`) and fails with `AssertionError: CreateLoadBalancer returned DNS name '127.0.0.1:41127'`.

Why: a client that uses DNSName as AWS documents it gets a value that is not a host name — a DNS lookup, a Route 53 alias target, a CloudFormation output and any URL built by concatenating the name with a port all break on the embedded colon — and it cannot distinguish an internal load balancer from an internet-facing one, which clients do exactly by the `internal-` prefix. Here it also costs an unrelated capability: because the refusal happens while the check is merely building its two attached Classic load balancers, the whole of AutoScaling's DescribeLoadBalancers pagination contract (MaxRecords=1 handing back one entry plus a NextToken, the token returning the other entry, no repeats, and no NextToken on the last page) is never exercised at all.

Fix: the published-address construction in the Classic ELB CreateLoadBalancer handler and the identical projection in DescribeLoadBalancers / the stored load-balancer endpoint — DNSName must be a port-less host name that encodes the stored Scheme (`internal-` prefix for Scheme=internal), while the reachable host:port stays out of that member. Open issues that report the same family of faults from OTHER recorded keys and do NOT cover this check: 20261124T011423Z-elb-2-net-new-causes-a-registered-classic--r2.md (elb, grounded in six elb data-plane checks that failed as 60s cut-offs) and 20261210T211237Z-elasticloadbalancing-describeloadbalancers-dnsname-is-a-host-port-pair.md (a wire fixture on the ELBv2 DescribeLoadBalancers projection).

Traces: check autoscaling.describe-load-balancers-pages-attached-classic-load-balancers (helper `_internal_clb`, line 93/124 of the check).

## Evidence
Replay report, service heading ### autoscaling:
  #### [mismatch] autoscaling.describe-load-balancers-pages-attached-classic-load-balancers
  File "check_autoscaling_describe_load_balancers_pages_attached_classic_load_balancers.py", line 124, in run
    names = sorted([_internal_clb(ctx, elb, subnet), _internal_clb(ctx, elb, subnet)])
  File "...", line 93, in _internal_clb
    assert dns.lower().startswith(f"internal-{name}".lower()), f"CreateLoadBalancer returned DNS name {dns!r}"
  AssertionError: CreateLoadBalancer returned DNS name '127.0.0.1:41127'

Expected (AWS): CreateLoadBalancer with Scheme=internal returns DNSName shaped `internal-<LoadBalancerName>-<id>.<region>.elb.amazonaws.com` — the `internal-` prefix and the port-less dotted host are the requirement; the id, Region and the name taken from the request are per-run values.
Actual (emulator): HTTP 200 with DNSName = '127.0.0.1:41127' — a loopback host plus a listener port, carrying neither the `internal-` prefix nor any dotted DNS name.

Model evidence: CreateAccessPointOutput.DNSName — "The DNS name of the load balancer."; CreateAccessPointInput.Scheme — "Specify internal to create a load balancer with a DNS name that resolves to private IP addresses."

Consequence inside the same check: the two Classic load balancers are only the fixture for AutoScaling's DescribeLoadBalancers pagination assertions (unpaged read lists both with no NextToken; MaxRecords=1 yields one entry plus a NextToken; the token yields the other; the last page has no token). None of those assertions executes, so the pagination behaviour is unverified.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the behavioral suite (simparity-behavioral-aws-v1), check autoscaling.describe-load-balancers-pages-attached-classic-load-balancers.
2. Directly: ec2.CreateVpc(10.96.0.0/16) + ec2.CreateSubnet(10.96.16.0/24) in an available zone.
3. elb.CreateLoadBalancer(LoadBalancerName=<name>, Listeners=[{Protocol:TCP, LoadBalancerPort:80, InstanceProtocol:TCP, InstancePort:80}], Subnets=[<subnet>], Scheme='internal').
4. Read DNSName from that response (and from elb.DescribeLoadBalancers for the same name): observe a '<host>:<port>' authority instead of a port-less host name beginning with 'internal-<LoadBalancerName>'.
5. Expected after a fix: DNSName is a dotted, port-less host name whose fixed text is the 'internal-' prefix (for Scheme=internal) and the elb.amazonaws.com-style suffix, with the load balancer name from the request embedded; with that in place the check proceeds to attach both load balancers to an Auto Scaling group and to assert DescribeLoadBalancers pagination with MaxRecords=1.
