Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: elbv2.dualstack-alb-name-answers-aaaa-with-node-ipv6-and-a-with-node-ipv4
Issue-Shape-Id: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Key: elbv2.dualstack-alb-name-answers-aaaa-with-node-ipv6-and-a-with-node-ipv4|_resolve#16|Timeout|return parsed
Issue-Finder-Service: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Trace-Services: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Commit: b7acb9dd088de1e02ab1ca2d1ae9e2fa76d5ec81

# Dualstack ALB's published DNS name never converges to its node interfaces' A/AAAA records (check killed at its budget)

> _Note: this issue was identified against the code base at commit `b7acb9dd088de1e02ab1ca2d1ae9e2fa76d5ec81`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateLoadBalancer

## Description
Cause 1 of 1: a dualstack internet-facing Application Load Balancer never reaches the state where its published DNS name answers both an A set equal to its node interfaces' public IPv4 addresses and an AAAA set equal to their IPv6 addresses, so a client (and this check) polls forever.

AWS: Smithy: CreateLoadBalancer accepts IpAddressType (enum IpAddressType) with the value "dualstack" and returns LoadBalancers[].DNSName; DescribeLoadBalancers reports the load balancer State.Code "active". Beyond the model this is recorded behavior only: once a dualstack internet-facing ALB is active, each of its node network interfaces (the ENIs whose description is the fixed text "ELB " followed by the load balancer id taken from its ARN) carries one public IPv4 address and exactly one IPv6 address drawn from the IPv6 block of the subnet it sits in, and the name in DNSName answers a query of type A with exactly that set of IPv4 addresses and a query of type AAAA with exactly that set of IPv6 addresses, every answer carrying the queried name as its owner. The number of nodes, the addresses and the generated DNS name are values of the run, not part of the requirement; the equality between the answered record sets and the node interfaces' addresses is.

Emulator: the check's process was killed when it outlived the suite's 60 s budget (verdict mismatch, detail "Check timed out after 60.0s") while sitting in its convergence loop: it alternates a type-1 and a type-28 query for the published DNSName (resolved from inside the VPC through the resolver the function is configured with) against DescribeNetworkInterfaces filtered on the "ELB <lb-id>" description, retrying every 2 s for up to 300 s. That loop exits the instant the two answered sets equal the node interfaces' addresses, so being killed inside it means the condition was never true: either the dualstack load balancer's node interfaces are never given one IPv6 address each from the enabled subnets' IPv6 blocks, or the name published in DNSName does not answer AAAA (and/or A) with exactly those addresses. Hypothesis: for IpAddressType=dualstack the emulator publishes only an A record set, or allocates no IPv6 address on the node interfaces, so the AAAA comparison can never be satisfied.

Why: a client that resolves a dualstack ALB name gets no usable AAAA answer, so IPv6-only clients cannot reach the load balancer at all, and any client or tool that waits for the dualstack name to be fully published (IaC waiters, health gates, DNS-based failover) never completes.

Fix: the elbv2 CreateLoadBalancer handler and the load-balancer state it writes — the node-interface allocation for IpAddressType=dualstack (one IPv6 per enabled subnet, from that subnet's IPv6 block) and the A/AAAA record sets the emulator publishes for DNSName.

Traces: elbv2.dualstack-alb-name-answers-aaaa-with-node-ipv6-and-a-with-node-ipv4. Two open issues touch DNSName publication for elbv2 — 20261217T011029Z-elbv2-8-net-new-causes-dnsname-published-as.md and 20261206T204249Z-elbv2-3-net-new-causes-createloadbalancer-publishes-dnsname.md — but the suite does not mark this check as owned by either, so it is filed here and those issues are named for context, not as coverage.

## Evidence
Expected (AWS): with the load balancer active, A(DNSName) == {public IPv4 of each "ELB <lb-id>" node interface} and AAAA(DNSName) == {the one IPv6 of each such interface, inside the enabled subnets' IPv6 blocks}, every answer owned by DNSName; the check's 300 s convergence loop settles well before its budget.
Actual (emulator): the condition is never met; the check process outlived the 60 s run budget and was killed inside the convergence loop (suite verdict: [mismatch] ... "Check timed out after 60.0s"). No terminal A/AAAA agreement with the node interfaces was ever observed.

## Steps to Reproduce
1. Create a VPC with an Amazon-provided IPv6 block, an internet gateway and one dual-stack subnet in each of two availability zones.
2. CreateLoadBalancer with Type=application, Scheme=internet-facing, IpAddressType=dualstack over those two subnets; wait for the load_balancer_available waiter.
3. DescribeNetworkInterfaces filtered on description "ELB <the id after :loadbalancer/ in the ARN>" and note each interface's Association.PublicIp and Ipv6Addresses.
4. From inside the VPC, query the load balancer's DNSName for type A and for type AAAA.
5. Observe the AAAA (and/or A) answers never equal the node interfaces' addresses, so the poll never converges.
