Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__cloudwatch__ecr__ecs__elbv2__logs.cfn-nested-stack-microservice-platform-workflow cloudformation__cloudwatch__ecr__ecs__elbv2__logs.cfn-nested-stack-microservice-platform-alarm-echoes-declared-period
Issue-Key: cloudformation__cloudwatch__ecr__ecs__elbv2__logs.cfn-nested-stack-microservice-platform-workflow|_load_balancer_url#30|PublishedUrlRejected|return ctx.endpoint_url("http://" + outputs["LoadBalancerDns"]) + "/"
Issue-Key: cloudformation__cloudwatch__ecr__ecs__elbv2__logs.cfn-nested-stack-microservice-platform-alarm-echoes-declared-period|_load_balancer_url#30|PublishedUrlRejected|return ctx.endpoint_url("http://" + outputs["LoadBalancerDns"]) + "/"
Issue-Finder-Service: com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.cloudwatch#GraniteServiceVersion20100801 com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Commit: 659c1fa17284a330d4c6a696e07db9c4c14beca1

# cloudformation__cloudwatch__ecr__ecs__elbv2__logs: the nested-stack platform's ALB publishes DNSName as an unserved "<name>-<id>.<region>.elb.localhost:<port>" authority, so neither platform scenario can reach the HTTP data plane

> _Note: this issue was identified against the code base at commit `659c1fa17284a330d4c6a696e07db9c4c14beca1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateLoadBalancer

## Description
REOPENS 20261206T172155Z-cloudwatch-ecs-elbv2-logs-createloadbalancer-publishes-dnsname-on.md (and the earlier fixed 20261112T140934Z-elbv2-7-net-new-causes-loadbalancer-dnsname-is.md): its fix left the published ELBv2 address un-usable — the call that hands a client the load balancer's address still answers with a host the emulator is not reached on, so the request a client then makes with it is refused before it leaves the harness. One net-new root cause under this suite heading, grounded in the two failing behavioral checks the report marks neither ALREADY FILED nor OWNED.

Cause 1 of 1: the Application Load Balancer created by the nested-stack microservice platform (and read back through the parent stack's Outputs/GetAtt on the network child's DNSName) is published as an authority of the form "<lb-name>-<generated-id>.<region>.elb.localhost:<port>" — a host name the emulator does not serve, with a port glued into a DNS-name field. Failing checks: cloudformation__cloudwatch__ecr__ecs__elbv2__logs.cfn-nested-stack-microservice-platform-workflow, cloudformation__cloudwatch__ecr__ecs__elbv2__logs.cfn-nested-stack-microservice-platform-alarm-echoes-declared-period.

AWS: Smithy (elasticloadbalancingv2): LoadBalancer.DNSName is documented as "The public DNS name of the load balancer." It is a DNS NAME only — a host with no port and no scheme — and on real AWS it resolves to addresses that answer the listener's traffic on the listener's own port (the client composes http://<DNSName>:<listener port>/<path>). The fixed part of the contract is that the value is a resolvable host that serves the load balancer's listeners; the name itself (<name>-<id>.<region>.elb.amazonaws.com on AWS) is a value minted from the request and the service's state, never a literal. An emulator stands in for AWS, so the only correct publication is an address a customer of the emulator can actually reach: the emulator's own host/port (e.g. http(s)://127.0.0.1:<emulator port>/<path>) or a per-resource listener on one of its own hosts.

Emulator: the value handed back for the stack's ALB is "sim2real-xsvc-alb-<id>-<id>.us-west-2.elb.localhost" with the emulator's port appended (recorded in one run as http://sim2real-xsvc-alb-43b900741817-8464233835.us-west-2.elb.localhost:40315 and http://sim2real-xsvc-alb-5206326091a5-5767883887.us-west-2.elb.localhost:46273 — the names, ids and ports are per-run values, the "<...>.<region>.elb.localhost:<port>" shape is the defect). The harness refuses it on the spot: simparity.published.PublishedUrlRejected: "endpoint_url was given http://... (published by the emulator or built by the check): its host is not one of the emulator's own hosts; a customer of the emulator needs http(s)://127.0.0.1:<port>/<resource path>, or http(s)://<own host>:<port>/<path> on a per-resource listener". Two separate defects are visible in the one value: (a) the host is a .elb.localhost name the emulator does not serve or resolve, and (b) a port is embedded in a field modeled as a DNS name, so a client that appends the listener port gets "host:port:port".

Why: every client that deploys this platform reads the ALB address out of the stack's Outputs and then sends HTTP to it. With an unserved host it gets a name-resolution/connection failure, so the whole data plane behind the nested stacks (Fargate service serving bytes through the ALB, the sibling child's alarm observed against traffic, the marker-swap workflow) is unreachable and untestable; with a port inside the DNS name, even a client that does resolve the host builds a malformed URL. The control plane reports success while nothing the stack provisioned can be exercised, which is the worst failure mode for an emulator: a green deploy with a dead address.

Fix: the ELBv2 load-balancer address publication — the DNSName the CreateLoadBalancer/DescribeLoadBalancers handlers mint and store, and the value CloudFormation's AWS::ElasticLoadBalancingV2::LoadBalancer GetAtt/Outputs projection resolves from it, must be a host the emulator serves (and must carry no port, with the listener port exposed through the listener, not glued into the name). File/line citations belong here, not a patch: the ELBv2 crate's load-balancer state/serializer and the CFN ELBv2 resource provider's attribute resolution.

Traces: cloudformation__cloudwatch__ecr__ecs__elbv2__logs.cfn-nested-stack-microservice-platform-workflow, cloudformation__cloudwatch__ecr__ecs__elbv2__logs.cfn-nested-stack-microservice-platform-alarm-echoes-declared-period. Related OPEN issues that do NOT carry these two checks' replay keys and therefore do not cover them: 20261212T022042Z-elbv2-loadbalancer-dnsname-published-as-elb-localhost-host.md, 20261212T013800Z-cloudwatch-ecs-elbv2-logs-reopens-createloadbalancer-still-publishes.md, 20261206T204249Z-elbv2-3-net-new-causes-createloadbalancer-publishes-dnsname.md, 20261124T024116Z-cloudformation-cloudwatch-ecr-ecs-elbv2-logs-a-repository.md (the sibling repositoryUri publication defect under this same heading).

## Evidence
Both failing checks end before any assertion with the same refusal of the published address:

  File "context.py", line 708, in endpoint_route
    return self._published_target(url, "endpoint_url"), {}
  File "context.py", line 724, in _published_target
    raise PublishedUrlRejected(...)
  simparity.published.PublishedUrlRejected: endpoint_url was given http://sim2real-xsvc-alb-43b900741817-8464233835.us-west-2.elb.localhost:40315 (published by the emulator or built by the check): its host is not one of the emulator's own hosts; a customer of the emulator needs http(s)://127.0.0.1:34433/<resource path>, or http(s)://<own host>:<port>/<path> on a per-resource listener

(the sibling check shows the same with http://sim2real-xsvc-alb-5206326091a5-5767883887.us-west-2.elb.localhost:46273 and 127.0.0.1:44451 — the names/ids/ports differ per run; the shape does not.)

Expected: the ALB's DNSName (as read from the stack Outputs / GetAtt on the nested network child's load-balancer DNS name) is a host the emulator serves, with no port embedded, such that http://<DNSName>:<listener port>/<path> reaches the listener and the Fargate service behind the target group answers.
Actual: a "<name>-<id>.<region>.elb.localhost:<port>" authority — a host the emulator neither resolves nor serves, with the emulator's port spliced into a DNS-name field — so no HTTP request is ever made and neither nested-stack platform scenario (data-plane workflow, sibling alarm period) reaches a verdict.

## Steps to Reproduce
1. Deploy the nested-stack microservice platform: CreateStack on a parent template whose children are a network child (VPC/subnets/security group/ALB/target group), a service child (ECR repository, ECS cluster, Fargate task definition and service wired to the target group) and an observability child (log group + CloudWatch alarm), with the children referenced only through the parent's GetAtt on their Outputs.
2. Wait for the parent to settle and read DescribeStacks Outputs for the ALB's DNS name (the parent re-exports the network child's DNSName output).
3. Inspect the value: it is "<lb-name>-<id>.<region>.elb.localhost:<port>" instead of a host the emulator serves, and it carries a port inside the DNS-name field.
4. Try to use it as a customer would — GET http://<DNSName>/ (or http://<DNSName>:80/) — and observe that the host is not one the emulator answers on, so the request cannot be delivered. Equivalently, CreateLoadBalancer directly via ELBv2 and read LoadBalancer.DNSName: the same unserved host:port authority is published.
