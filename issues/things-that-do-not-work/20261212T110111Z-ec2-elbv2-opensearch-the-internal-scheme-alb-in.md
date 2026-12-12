Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__elbv2__opensearch.e2e-opensearch-cognito-alb-timeout-diagnosis-lifecycle
Issue-Key: ec2__elbv2__opensearch.e2e-opensearch-cognito-alb-timeout-diagnosis-lifecycle|phase#8|AssertionError|raise AssertionError(f"[phase {i}/{len(self.phases)} {name}] {exc}") from exc
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10 com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Commit: a0cdeca4dfb007ba5891fc0295cf65c2928471bf

# ec2__elbv2__opensearch: the internal-scheme ALB in front of the OpenSearch domain publishes DNSName as a bare 127.0.0.1:<port> authority with no internal- prefix, so the Cognito/ALB timeout-diagnosis lifecycle fails in its deploy phase

> _Note: this issue was identified against the code base at commit `a0cdeca4dfb007ba5891fc0295cf65c2928471bf`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateLoadBalancer

## Description
Cause 1 of 1: an Application Load Balancer created with Scheme=internal publishes a DNSName that is a bare host:port authority on the loopback address instead of an internal- prefixed ELB DNS name.
AWS: CreateLoadBalancer/DescribeLoadBalancers answer LoadBalancer.DNSName as a resolvable DNS host name with no port. For Scheme=internal (Smithy: LoadBalancerSchemeEnum = internet-facing | internal; LoadBalancer.DNSName documented as "The public DNS name of the load balancer") the name is of the fixed form internal-<load-balancer-name>-<id>.<region>.elb.amazonaws.com — the literal prefix 'internal-' and the literal suffix '.elb.amazonaws.com' are fixed text, while the name, the id and the region come from the request and the account's state. An internet-facing load balancer gets the same name without the 'internal-' prefix, which is how a client tells the two schemes apart from the name alone.
Emulator: DNSName is '127.0.0.1:45403' — a loopback IP literal with a port appended, carrying neither the 'internal-' prefix, nor the load balancer's name, nor the region, nor the elb.amazonaws.com suffix (the port value varies per run; the shape is the defect). The check fails in phase 1/5 'deploy' with "an internal ALB's DNS name carries the internal- prefix, got '127.0.0.1:45403'", so the whole OpenSearch-behind-Cognito-behind-ALB lifecycle (setup, solve, cleanup, destroy) never runs.
Why: a client cannot distinguish an internal load balancer from an internet-facing one, cannot use the name as a DNS target (it is an address-with-port, not a host), and cannot build the derived names AWS defines on top of it (the zonal <az>.<DNSName> name, a Route 53 alias target, an OpenSearch Cognito callback URL). Anything that stores DNSName as a hostname and appends its own port produces a malformed authority.
Fix: the CreateLoadBalancer handler's DNSName construction and the DescribeLoadBalancers serializer in the elasticloadbalancingv2 service — the published value must be a port-less DNS host name built from the load balancer's name, its id and its region, prefixed 'internal-' when Scheme=internal, and the emulator must serve that host. The open issue 20261206T232043Z-ec2-elbv2-an-internal-scheme-load-balancer-s.md reports the same bare-127.0.0.1 authority under the ec2__elbv2 service heading, and 20261212T022042Z-elbv2-loadbalancer-dnsname-published-as-elb-localhost-host.md reports the host:port form generally; neither carries this check's replay key.
Traces: ec2__elbv2__opensearch.e2e-opensearch-cognito-alb-timeout-diagnosis-lifecycle.

## Evidence
AssertionError: [phase 1/5 deploy] an internal ALB's DNS name carries the internal- prefix, got '127.0.0.1:45403'.
Expected: DNSName = internal-<name>-<id>.<region>.elb.amazonaws.com (fixed text: the 'internal-' prefix and the '.elb.amazonaws.com' suffix; variable parts: the load balancer name from the request, the generated id, and the region), with no port component.
Actual: a bare IPv4 loopback literal with a port, '127.0.0.1:<port>'.

## Steps to Reproduce
1. Deploy the opensearch-cognito-alb stack (a VPC, an internal Application Load Balancer and an OpenSearch VPC domain) — or simply call CreateLoadBalancer with Type=application, Scheme=internal and two private subnets.
2. Read LoadBalancer.DNSName from the CreateLoadBalancer response or from DescribeLoadBalancers.
3. Observe the value is '127.0.0.1:<port>' instead of 'internal-<name>-<id>.<region>.elb.amazonaws.com': it has no 'internal-' prefix, no region, no elb.amazonaws.com suffix, and carries a port.
