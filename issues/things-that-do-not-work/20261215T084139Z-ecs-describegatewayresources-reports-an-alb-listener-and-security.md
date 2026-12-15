Issue-Source: trace-sweep-divergence
Issue-Trace: ecs-gateway-route-describe-for-connected-service
Issue-Step: task#13
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ecs-gateway-route-describe-for-connected-service
Issue-Shape-Id: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Key: ecs|DescribeGatewayResources|2xx->2xx|$.gatewayResources.resources.hostSharedAlb[*].listenerArn
Issue-Key: ecs|DescribeGatewayResources|2xx->2xx|$.gatewayResources.resources.hostSharedAlb[*].loadBalancerArn
Issue-Key: ecs|DescribeGatewayResources|2xx->2xx|$.gatewayResources.resources.hostSharedAlb[*].securityGroup
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: b230cfcb6bd1d368fcbb1191647ef6b89151dee5

# ecs DescribeGatewayResources reports an ALB, listener and security group that are not the gateway's own infrastructure

> _Note: this issue was identified against the code base at commit `b230cfcb6bd1d368fcbb1191647ef6b89151dee5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeGatewayResources

## Description
Cause 1 of 1 — the hostSharedAlb resource group DescribeGatewayResources reports for a gateway does not identify the load balancer, listener and security group that gateway actually manages (fixture ecs-gateway-route-describe-for-connected-service, step task#13).

AWS: Smithy: DescribeGatewayResources (input gateway required, output gatewayResources + nextToken; errors AccessDeniedException 403, ClientException/GatewayNotFoundException/InvalidParameterException/UnsupportedFeatureException 400, ServerException 500). gatewayResources is a GatewayResources structure {gatewayArn, resources}, where resources is the GatewayInfrastructureResources union keyed by gateway type; for a host-based shared-ALB gateway the hostSharedAlb member is a list of ElbGatewayResources, documented as "An Application Load Balancer and its associated resources that a gateway manages" with members loadBalancerArn ("The Amazon Resource Name (ARN) of the load balancer"), listenerArn ("The ARN of the listener on the load balancer"), securityGroup ("The ID of the security group attached to the load balancer") and gatewayRouteArns. These are identity fields: they must name the SAME load balancer, listener and security group the gateway created and that the rest of the account sees through Elastic Load Balancing and EC2 — the HostSharedAlbConfiguration docs state field names and values are kept consistent with the Elastic Load Balancing API. The recording asserts this step's triple equals the load-balancer ARN, listener ARN and security-group id the trace captured for this gateway earlier in the run ({{lb_arn}}, {{listener_arn}}, {{lb_sg}}); the recorded response is HTTP 200.
Emulator: HTTP 200, but all three identity fields diverge from the gateway's captured infrastructure. It answers a freshly minted triple of its own — a loadBalancerArn of the form arn:aws:elasticloadbalancing:<region>:<account>:loadbalancer/app/ecs-gw-<counter>/<hex>, the listenerArn derived from it, and a sequentially allocated sg-<id> — so the resource group describes a load balancer that is not the one associated with this gateway. The values are correctly SHAPED (valid ELBv2 ARNs and a valid security-group id); it is the identity binding that is wrong.
Why: this call is the only way a client discovers the infrastructure a shared-ALB gateway manages. A client uses the returned loadBalancerArn/listenerArn to attach a WAF web ACL, add listener rules, read access logs or describe target health, and the securityGroup to open ingress to the gateway's ALB. Pointed at a load balancer and security group that are not the gateway's, every one of those follow-ups either refuses (the ARN resolves to nothing the client provisioned) or mutates the wrong resource, and traffic through the gateway is unaffected by the change the client believes it made. Because the call answers 200 with plausible ARNs, nothing signals the mismatch. Hypothesis: the handler synthesises the ALB/listener/security-group triple on demand from a per-gateway counter rather than reading the identifiers persisted when the gateway's infrastructure was created and associated, so the identity is not stable with, or joinable to, what the rest of the emulator holds for that gateway.
Fix: the DescribeGatewayResources handler and the gateway state it reads — the ElbGatewayResources entries must be projected from the load balancer, listener and security group recorded against the gateway at creation/association time, not minted per response.
Traces: ecs-gateway-route-describe-for-connected-service#task#13.

Not covered by 20261211T125918Z-ecs-gateway-surface-3-net-new-causes-listgatewayclusterassociations.md (ListGatewayClusterAssociations ARN validation, UpdateGateway refusal codes) nor by the gateway listing/refusal issues 20261210T053416Z-ecs-status-filter-and-page-size-values-aws.md and 20261210T053416Z-ecs-list-and-parameter-refusals-answer-the-wrong.md; the replay reports no owner for this cluster.

## Evidence
Replay of trace_set simparity-wire-aws-v1 against the emulator built from this checkout. Cluster has empty stub_path and empty owned_by.

Fixture ecs-gateway-route-describe-for-connected-service, step task#13, operation DescribeGatewayResources, verdict mismatch, expected_status 200 / actual_status 200:
  $.gatewayResources.resources.hostSharedAlb[0].listenerArn: value_mismatch (expected '{{listener_arn}}', got 'arn:aws:elasticloadbalancing:us-west-2:000000000000:listener/app/ecs-gw-00000001/1728cd633035c02b/393d37ac8e80f5e7')
  $.gatewayResources.resources.hostSharedAlb[0].loadBalancerArn: value_mismatch (expected '{{lb_arn}}', got 'arn:aws:elasticloadbalancing:us-west-2:000000000000:loadbalancer/app/ecs-gw-00000001/1728cd633035c02b')
  $.gatewayResources.resources.hostSharedAlb[0].securityGroup: value_mismatch (expected '{{lb_sg}}', got 'sg-00000000000000096')

Expected: the three identity fields equal the gateway's own load-balancer ARN, listener ARN and security-group id as captured earlier in the same trace ({{lb_arn}}, {{listener_arn}}, {{lb_sg}}). Actual: an unrelated, self-minted ecs-gw-<counter> load balancer, its listener, and a sequentially allocated security group. The requirement is the correlation (these fields name the gateway's actual resources); the concrete ARNs, hex suffixes, counter values, account id and region in this recording are per-environment values, not literals to match.

## Steps to Reproduce
1. git clone the repo and build/boot the emulator from this checkout.
2. Replay the wire corpus (trace set simparity-wire-aws-v1) and look at fixture ecs-gateway-route-describe-for-connected-service.
3. Run the fixture up to step task#13: create a host-based shared-ALB gateway, associate a cluster, create a gateway route for a connected service, and note the load-balancer ARN, listener ARN and security-group id the gateway's infrastructure is created with (the trace's {{lb_arn}}, {{listener_arn}}, {{lb_sg}} captures).
4. Call ECS DescribeGatewayResources with gateway=<that gateway>.
5. Compare gatewayResources.resources.hostSharedAlb[0].loadBalancerArn / .listenerArn / .securityGroup with the values from step 3 — all three name a different, emulator-minted ALB (app/ecs-gw-<counter>) and security group instead of the gateway's own.
