Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: elbv2.deregister-targets-draining-before-removal elbv2.internal-alb-and-nlb-publish-bare-regional-dns-names
Issue-Shape-Id: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Key: elbv2.deregister-targets-draining-before-removal|run#19|AssertionError|assert state == "draining", f"target left 'draining' before the delay window elapsed: {state!r}"
Issue-Key: elbv2.internal-alb-and-nlb-publish-bare-regional-dns-names|run#13|AssertionError|assert problem is None, f"{label} DNSName {host!r} is not the published host form: {problem}"
Issue-Finder-Service: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Trace-Services: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Commit: 881bbe7136c554917b305d4ccc17722eb405c5f1

# elbv2: 2 net-new causes — a deregistered target leaves 'draining' before deregistration_delay elapses, and internal ALB/NLB DNSName is published on a host the emulator does not serve

> _Note: this issue was identified against the code base at commit `881bbe7136c554917b305d4ccc17722eb405c5f1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeTargetHealth

## Description
Two distinct root causes in the elbv2 emulator, both grounded in failing behavioral checks. Each must be closed before this issue is submitted.

Cause 1 of 2: a deregistered target leaves the 'draining' state immediately instead of remaining draining for the target group's deregistration_delay.timeout_seconds window.
Failing check id: elbv2.deregister-targets-draining-before-removal
  AWS:      Smithy: TargetHealthStateEnum values are initial | healthy | unhealthy | unhealthy.draining | unused | draining | unavailable; TargetHealthReasonEnum includes Target.DeregistrationInProgress, documented on TargetHealth.Reason as the reason accompanying a target that is being deregistered. The target-group attribute deregistration_delay.timeout_seconds defaults to 300 (the emulator itself reports 300 on a fresh target group, and that assertion passes). AWS keeps a deregistered target visible in DescribeTargetHealth with State='draining' / Reason='Target.DeregistrationInProgress' for the whole delay window, and only then removes it (after which the target reads unused/Target.NotRegistered or is absent). The delay window is a property of the target group, not of one recording.
  Emulator: DescribeTargetHealth returns State='draining' with Reason='Target.DeregistrationInProgress' for the first read immediately after DeregisterTargets (those assertions pass), but within the next 15 s — far inside the group's own reported 300 s delay — the same target reads State='unused'. Replay output: "AssertionError: target left 'draining' before the delay window elapsed: 'unused'".
  Why:      A client that drains targets before removing them (a rolling deploy, an ASG/ECS replacement, any "wait until draining finishes" loop) polls DescribeTargetHealth for the draining→gone transition to know when in-flight connections have been given their grace period. Against the emulator that transition fires in seconds regardless of the configured delay, so deployment tooling tears the old target down immediately and the connection-draining contract (and any test of it) is silently void. Conversely, tooling that expects 'draining' to persist sees an unexpected 'unused' and may conclude the deregistration failed.
  Fix:      The target-health state machine behind DescribeTargetHealth / DeregisterTargets — the draining timer must be driven by the target group's deregistration_delay.timeout_seconds attribute (default 300) rather than expiring on the next poll. Belongs in the elbv2 target-group state and the DescribeTargetHealth handler that projects it.
  Traces:   elbv2.deregister-targets-draining-before-removal

Cause 2 of 2: an internal load balancer's published DNSName is a host the emulator does not serve.
Failing check id: elbv2.internal-alb-and-nlb-publish-bare-regional-dns-names
  AWS:      Smithy: LoadBalancer.DNSName is documented as "The public DNS name of the load balancer" — a bare host that resolves to the load balancer's nodes. An internal ALB publishes internal-<name>-<id>.<region>.elb.amazonaws.com and an internal NLB <name>-<hex>.elb.<region>.amazonaws.com; the name is reachable, and CanonicalHostedZoneId is one fixed id per load balancer type. The requirement for the emulator is the host form plus reachability: the published DNSName must be a host the emulator actually answers on.
  Emulator: CreateLoadBalancer publishes DNSName as internal-<name>-<id>.<region>.elb.localhost — a *.elb.localhost host that is not one of the emulator's own hosts and that nothing in the emulator serves. Replay output: "ALB DNSName 'internal-sim2real-dn-<id>-<n>.us-west-2.elb.localhost' is not the published host form: the emulator published https://internal-...us-west-2.elb.localhost: its host is not one of the emulator's own hosts; a customer of the emulator needs http(s)://<own host>:<port>/<resource path>". The name/label shape assertions pass; only the announced authority is wrong, so the check fails before it ever gets to the CanonicalHostedZoneId assertions.
  Why:      Every client reaches a load balancer through DNSName. Announcing a host the emulator is not reached on means no request can be sent to any internal ALB or NLB the emulator creates: DNS resolution fails or lands nowhere, and the entire internal-scheme data plane is unreachable from a client that behaves the way it would against AWS.
  Fix:      The CreateLoadBalancer / DescribeLoadBalancers serializer and the address the emulator announces for a load balancer resource — DNSName must be a host (and listener endpoint) the emulator actually serves, while keeping the internal-/<region> label form AWS publishes.
  Traces:   elbv2.internal-alb-and-nlb-publish-bare-regional-dns-names

Related already-open issues (neither owns these two checks; the replay report did not mark either check as filed or owned): 20261217T011029Z-elbv2-8-net-new-causes-dnsname-published-as.md and 20261206T204249Z-elbv2-3-net-new-causes-createloadbalancer-publishes-dnsname.md describe the internet-facing/host:port form of the DNSName defect; 20261220T103857Z-elbv2-a-target-is-declared-unhealthy-before-unhealthythresholdcount.md describes a different canned-health defect (the unhealthy verdict, not the draining timer).

## Evidence
Cause 1 — elbv2.deregister-targets-draining-before-removal:
  Expected: after DeregisterTargets on a target group whose own DescribeTargetGroupAttributes reports deregistration_delay.timeout_seconds=300, DescribeTargetHealth keeps returning TargetHealth.State='draining' with Reason='Target.DeregistrationInProgress' for the whole 300 s window.
  Actual:   the first read is 'draining'/'Target.DeregistrationInProgress' (passes), then within 15 s the same target reads State='unused'.
  Replay: AssertionError: target left 'draining' before the delay window elapsed: 'unused' (check_elbv2_deregister_targets_draining_before_removal.py line 72).

Cause 2 — elbv2.internal-alb-and-nlb-publish-bare-regional-dns-names:
  Expected: CreateLoadBalancer(Scheme='internal', Type='application'|'network') returns a DNSName that is a bare host the emulator serves, of the form internal-<name>-<id>.<region>.elb.<domain> (ALB) / <name>-<hex>.elb.<region>.<domain> (NLB).
  Actual:   DNSName = 'internal-<name>-<id>.us-west-2.elb.localhost' — a host that is not one of the emulator's own hosts and that it does not answer on.
  Replay: AssertionError: ALB DNSName '...us-west-2.elb.localhost' is not the published host form: ... its host is not one of the emulator's own hosts (check_elbv2_internal_alb_and_nlb_publish_bare_regional_dns_names.py line 111).

## Steps to Reproduce
Cause 1:
1. CreateLoadBalancer (application, internal) in two subnets; wait for State.Code='active'.
2. CreateTargetGroup in the same VPC; confirm DescribeTargetGroupAttributes reports deregistration_delay.timeout_seconds=300.
3. CreateListener forwarding to the group; RegisterTargets with an ip target in one of the subnets; poll DescribeTargetHealth until the state is no longer 'unused'.
4. DeregisterTargets that target, then poll DescribeTargetHealth every 3 s for 15 s.
5. Observe the state flip from 'draining' to 'unused' well inside the 300 s delay window. AWS keeps it 'draining' with Reason='Target.DeregistrationInProgress'.

Cause 2:
1. CreateLoadBalancer with Scheme='internal' and Type='application' (and again with Type='network') across two subnets.
2. Read LoadBalancers[0].DNSName from the response (and from a following DescribeLoadBalancers).
3. Observe a '*.elb.localhost' host the emulator does not serve; attempting to connect to the published name reaches nothing.

Replay to confirm: elbv2.deregister-targets-draining-before-removal and elbv2.internal-alb-and-nlb-publish-bare-regional-dns-names.
