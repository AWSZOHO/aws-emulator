Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: autoscaling__ec2__elbv2.alb-listener-routes-traffic-to-registered-ec2-instance autoscaling__ec2__elbv2.asg-target-group-registration-serves-http-and-feeds-back-health
Issue-Key: autoscaling__ec2__elbv2.alb-listener-routes-traffic-to-registered-ec2-instance|_fetch_body_with_retry#13|PublishedUrlRejected|_url, _route = ctx.endpoint_route(url)
Issue-Key: autoscaling__ec2__elbv2.asg-target-group-registration-serves-http-and-feeds-back-health|_http_get#24|PublishedUrlRejected|_url, _route = ctx.endpoint_route(url)
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.autoscaling#AutoScaling_2011_01_01 com.amazonaws.ec2#AmazonEC2 com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Commit: 659c1fa17284a330d4c6a696e07db9c4c14beca1

# autoscaling__ec2__elbv2: REOPENS — the ALB's published DNSName is still an unserved "<name>-<id>.<region>.elb.localhost:<port>" authority, so no ASG/EC2-behind-ALB data-plane request can be sent

> _Note: this issue was identified against the code base at commit `659c1fa17284a330d4c6a696e07db9c4c14beca1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateLoadBalancer

## Description
REOPENS 20261212T013800Z-autoscaling-ec2-elbv2-reopens-the-alb-still-publishes.md: its fix left the call refused.

Cause 1 of 1: CreateLoadBalancer (and the DescribeLoadBalancers read that echoes it) still publishes LoadBalancer.DNSName as a host the emulator does not serve, with the listener port glued into the authority, so every request addressed to an ALB listener in front of ASG/EC2 instance targets is refused before it leaves the client. Failing checks: autoscaling__ec2__elbv2.alb-listener-routes-traffic-to-registered-ec2-instance, autoscaling__ec2__elbv2.asg-target-group-registration-serves-http-and-feeds-back-health.

AWS: Smithy com.amazonaws.elasticloadbalancingv2#LoadBalancer member DNSName — "The public DNS name of the load balancer." The value is a bare DNS host name carrying NO port (for an Application Load Balancer the shape is <lb-name>-<id>.<region>.elb.amazonaws.com) that resolves to the load balancer nodes' interface addresses. The listener created by CreateListener answers on that name at the listener's Port, so a client composing http://<DNSName>:<listener Port><path> reaches the listener, is forwarded to a registered healthy target, and receives that target's response body with HTTP 200. The emulator-equivalent requirement is that the announced authority be one the emulator is actually reached on: one of its own hosts, or a per-resource listener on one of its own hosts — and that the host name itself contain no port.
Emulator: the published DNSName is a `.elb.localhost` host the emulator does not serve, with the port embedded in the authority, so the harness refuses the endpoint before any request is made: `simparity.published.PublishedUrlRejected: endpoint_url was given http://<lb-name>-<id>.<region>.elb.localhost:<port>/ (published by the emulator or built by the check): its host is not one of the emulator's own hosts; a customer of the emulator needs http(s)://127.0.0.1:<emulator port>/<resource path>, or http(s)://<own host>:<port>/<path> on a per-resource listener`. The fixed text of that refusal is the sentence above; the generated load-balancer name label, the hex/numeric id, the region label, the listener port and the emulator's own port are per-run values taken from the request and the emulator's state, not part of the requirement. Because the request is never sent, neither the listener's forward to a registered EC2 instance target nor the traffic-driven DescribeTargetHealth transition is exercised at all, even though every control-plane call (CreateTargetGroup, CreateLoadBalancer, CreateListener, RegisterTargets, CreateAutoScalingGroup with TargetGroupARNs) answers 200.
Why: a client that reads DNSName and connects to it cannot reach the load balancer on this emulator — the announced address is not the address the emulator answers on. A client that parses DNSName as a DNS host name (to build a URL, a Host header, a Route 53 alias target, or to call getaddrinfo) also gets a value containing a colon and a port, which is not a host name. The entire ASG + EC2 + ALB data path — listener forwarding, target registration, and the ELB health verdict feeding back into the ASG with HealthCheckType=ELB — is unusable.
Fix: the DNSName synthesis in the elbv2 CreateLoadBalancer handler and the DescribeLoadBalancers serializer that echoes the stored value, together with the elbv2 data-plane listener binding that must actually serve that name: DNSName must be a port-less host the emulator is reached on, and the port a client connects to must come from the listener's Port, not from the published authority.
Traces: autoscaling__ec2__elbv2.alb-listener-routes-traffic-to-registered-ec2-instance, autoscaling__ec2__elbv2.asg-target-group-registration-serves-http-and-feeds-back-health.

## Evidence
[mismatch] autoscaling__ec2__elbv2.alb-listener-routes-traffic-to-registered-ec2-instance
Expected (AWS): LoadBalancer.DNSName is a connectable, port-less DNS host name; GET http://<DNSName>/ on the listener's port returns the registered healthy instance target's marker body with HTTP 200.
Actual (emulator): simparity.published.PublishedUrlRejected: endpoint_url was given http://sim2real-albtraf-lb-23b81b4cb287-2123701746.us-west-2.elb.localhost:36549/ (published by the emulator or built by the check): its host is not one of the emulator's own hosts; a customer of the emulator needs http(s)://127.0.0.1:42361/<resource path>, or http(s)://<own host>:<port>/<path> on a per-resource listener

[mismatch] autoscaling__ec2__elbv2.asg-target-group-registration-serves-http-and-feeds-back-health
Expected (AWS): the ALB serves HTTP at its DNSName for the instance target the ASG registered, and DescribeTargetHealth / the ASG's ELB health verdict then reflect that served traffic (InService / healthy).
Actual (emulator): simparity.published.PublishedUrlRejected: endpoint_url was given http://sim2real-xsvc-lb-1a207587bd8c-3066068592.us-west-2.elb.localhost:42643/ (published by the emulator or built by the check): its host is not one of the emulator's own hosts; a customer of the emulator needs http(s)://127.0.0.1:35555/<resource path>, or http(s)://<own host>:<port>/<path> on a per-resource listener

The name labels, ids, region label and the two port numbers above are per-run values; the requirement is the shape — a port-less host name the emulator actually serves, with the listener answering on the listener's Port.

This cause is also open under other service headings (for example 20261206T204249Z-ec2-elbv2-the-alb-publishes-dnsname-as-an.md, 20261212T013800Z-cloudwatch-ec2-elbv2-reopens-createloadbalancer-still-publishes-dnsname.md, 20261212T022042Z-elbv2-loadbalancer-dnsname-published-as-elb-localhost-host.md); none of them carries the two autoscaling__ec2__elbv2 replay keys above, and the issue that did (20261212T013800Z-autoscaling-ec2-elbv2-reopens-the-alb-still-publishes.md) is marked fixed while both checks still fail.

## Steps to Reproduce
1. ec2: pick two subnets of the shared VPC in distinct AZs; create a security group admitting tcp/80 from the client CIDRs and a backend security group admitting tcp/80 from it.
2. Launch an instance (directly, or via a launch template used by an Auto Scaling group with MinSize=MaxSize=DesiredCapacity=1) whose user data serves a unique marker body on port 80.
3. elbv2.CreateTargetGroup(Protocol=HTTP, Port=80, TargetType=instance, VpcId=<vpc>); elbv2.CreateLoadBalancer(Type=application, Scheme=internet-facing, Subnets=<the two subnets>, SecurityGroups=[<sg>]).
4. elbv2.CreateListener(Protocol=HTTP, Port=80, DefaultActions=[forward -> <target group>]); elbv2.RegisterTargets with the instance id (or create the ASG with TargetGroupARNs=[<target group>] and HealthCheckType=ELB); poll DescribeTargetHealth until the target reports "healthy".
5. Read LoadBalancer.DNSName from the CreateLoadBalancer response and GET http://<DNSName>/ on the listener's port. Expected: HTTP 200 carrying the instance's marker body. Observed: the published value is <lb-name>-<id>.<region>.elb.localhost:<port> — a host:port authority on a host the emulator is not reached on — so the request is refused before it is sent and the data path is never exercised.
6. Re-read DescribeTargetHealth (and DescribeAutoScalingGroups for the ASG variant) after the request to confirm no traffic-driven health transition was observed either.
