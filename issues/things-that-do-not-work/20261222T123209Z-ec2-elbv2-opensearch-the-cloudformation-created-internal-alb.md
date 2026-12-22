Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__elbv2__opensearch.e2e-opensearch-cognito-alb-timeout-diagnosis-lifecycle
Issue-Key: ec2__elbv2__opensearch.e2e-opensearch-cognito-alb-timeout-diagnosis-lifecycle|phase#8|AssertionError|raise AssertionError(f"[phase {i}/{len(self.phases)} {name}] {exc}") from exc
Issue-Finder-Service: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10 com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Commit: 384cb6aec3df038689fc1d0316033284f11a0583

# ec2__elbv2__opensearch: the CloudFormation-created internal ALB publishes DNSName as a bare 127.0.0.1:<port> authority with no `internal-` prefix, so the OpenSearch/Cognito/ALB lifecycle fails in its deploy phase

> _Note: this issue was identified against the code base at commit `384cb6aec3df038689fc1d0316033284f11a0583`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeLoadBalancers

## Description
One net-new root cause, grounded in the only failing behavioral check of the `ec2__elbv2__opensearch` suite that the report did not mark ALREADY FILED or OWNED. NOTE: open issue 20261206T232043Z-ec2-elbv2-an-internal-scheme-load-balancer-s.md reports the same scheme-prefix defect for the `ec2__elbv2` suite, and open issues 20261217T011029Z-ec2-elbv2-8-net-new-causes-geneve-target.md / 20261217T011029Z-elbv2-8-net-new-causes-dnsname-published-as.md / 20261222T034940Z-elbv2-2-net-new-causes-a-deregistered-target.md report DNSName published as a host:port authority. None of them carries this check's replay key, and this check reaches the defect through a CloudFormation-deployed `AWS::ElasticLoadBalancingV2::LoadBalancer` (the stack output `AlbDnsName` and the Cognito user-pool client callback URL derived from it), so it is filed here as its own work item.

Cause 1 of 1: an internal-scheme load balancer's published `DNSName` does not encode its `Scheme` (and is not a DNS name at all).

AWS: Smithy `LoadBalancer.DNSName` — "The public DNS name of the load balancer". Elastic Load Balancing derives that name from the load balancer's name, its generated id, the region and its SCHEME: an internet-facing Application Load Balancer is published as `<name>-<id>.<region>.elb.amazonaws.com`, and an INTERNAL one as the same name prefixed with the fixed literal `internal-`, i.e. `internal-<name>-<id>.<region>.elb.amazonaws.com`. The model makes the reservation explicit: `CreateLoadBalancer.Name` "must not begin with \"internal-\"", precisely because that prefix is reserved for an internal load balancer's DNS name; `Scheme` (LoadBalancerSchemeEnum: internal | internet-facing) decides whether the name resolves to the nodes' private or public addresses. In the published value the literal `internal-` is FIXED TEXT; the load-balancer name, the generated id and the region are the variable parts taken from the request and the created resource. A host:port authority is never a DNS name: `DNSName` carries no port.

Emulator: the stack declares an `internal`-scheme application load balancer; `DescribeLoadBalancers` reads it back with `Scheme='internal'`, `Type='application'` and the right `VpcId`/`SecurityGroups`, but `DNSName` is `'127.0.0.1:43907'` — a bare loopback host:port authority with no load-balancer name, no region, no DNS suffix, a port where AWS has none, and no `internal-` prefix, indistinguishable in shape from what an internet-facing load balancer gets. The check fails at phase 1/5 (deploy) with `AssertionError: [phase 1/5 deploy] an internal ALB's DNS name carries the internal- prefix, got '127.0.0.1:43907'`, which aborts the remaining four phases (setup, solve, cleanup, destroy) of the lifecycle before they can grade anything.

Why: `internal-` on the DNS name is the documented, client-visible signal of reachability scope, and the whole scenario is built on it: the Cognito user-pool client's callback URL is `https://<AlbDnsName>/_dashboards/app/home`, and the read-only diagnosis selects the fix-target ALB by its internal DNS name. A client that inspects `DNSName` to decide whether an endpoint is private — a Route 53 alias target, a CDN origin, a service-discovery record, a template that asserts the scheme round-trips, any code that strips or matches the prefix — mis-classifies every load balancer, and a URL built from a `host:port` value is malformed (the port is duplicated or the scheme's default port is lost). It also makes the reservation on `Name` meaningless.

Fix: the `DNSName` synthesis shared by the CreateLoadBalancer handler and the CloudFormation `AWS::ElasticLoadBalancingV2::LoadBalancer` resource handler must publish the scheme-aware DNS name rather than the socket authority the emulator happens to listen on: an internal load balancer's published name must begin with the literal `internal-` and an internet-facing one's must not, and the value must be a bare host name with no port. DescribeLoadBalancers, the stack's `DNSName` attribute output and anything derived from it (the Cognito callback URL) must all read back that same value.

Traces: ec2__elbv2__opensearch.e2e-opensearch-cognito-alb-timeout-diagnosis-lifecycle.

## Evidence
Expected: for the stack's `Scheme=internal` application load balancer, `DescribeLoadBalancers[0].DNSName` (and the stack's `AlbDnsName` output) is a DNS host name beginning with the fixed literal `internal-` — AWS form `internal-<name>-<id>.<region>.elb.amazonaws.com`, with name/id/region taken from the created load balancer — and carries no port.

Actual: `AssertionError: [phase 1/5 deploy] an internal ALB's DNS name carries the internal- prefix, got '127.0.0.1:43907'` — the DNSName is a bare loopback host:port authority with no `internal-` prefix. The particular address and port are per-run values and are not the requirement; the missing `internal-` prefix and the presence of a port in a DNS name are.

The surrounding deploy assertions pass: the stack produces all fourteen expected outputs, the domain is created and Processing=false with only a `vpc` endpoint, DomainEndpointOptions and CognitoOptions read as declared, and the ALB's Scheme/Type/VpcId/SecurityGroups are correct — the DNSName is the single diverging member, and it aborts the other four lifecycle phases.

## Steps to Reproduce
1. Deploy the `opensearch-cognito-alb` template: a VPC with private subnets, an OpenSearch VPC domain with Cognito authentication, a Cognito user pool/client/identity pool, and an `AWS::ElasticLoadBalancingV2::LoadBalancer` of Type `application` with Scheme `internal`.
2. Wait for CREATE_COMPLETE and read the stack output `AlbDnsName` and `AlbArn`.
3. Call `DescribeLoadBalancers(LoadBalancerArns=[AlbArn])` and read `LoadBalancers[0].DNSName`.
4. Observe it is a `127.0.0.1:<port>` authority: it does not begin with `internal-`, contains a port, and is not a DNS name.
