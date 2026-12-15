Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__elbv2.vpc-endpoint-service-configuration-accepts-only-network-load-balancers
Issue-Key: ec2__elbv2.vpc-endpoint-service-configuration-accepts-only-network-load-balancers|run#20|AssertionError|assert got_zones == sorted(net["azs"]), (
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Commit: ab451926bfd9e39d98cd660d6e3e6a2e4cfe83e5

# ec2__elbv2: a PrivateLink endpoint service configuration reports every Availability Zone of the Region instead of the zones its backing NLB spans

> _Note: this issue was identified against the code base at commit `ab451926bfd9e39d98cd660d6e3e6a2e4cfe83e5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateVpcEndpointServiceConfiguration

## Description
Cause 1 of 1: the Availability Zones of a VPC endpoint service configuration are not derived from the Network Load Balancer backing it.

AWS: Smithy (com.amazonaws.ec2) ServiceConfiguration$AvailabilityZones — "The Availability Zones in which the service is available." A PrivateLink endpoint service is available exactly in the zones its backing Network Load Balancer is attached to (the zones of the NLB's subnets), so a configuration created with NetworkLoadBalancerArns=[nlb] where that NLB was created on two subnets in two zones reports those two zone names and no others — not the zone inventory of the Region. The value is a function of the backing load balancer's subnets, never of DescribeAvailabilityZones.

Emulator: CreateVpcEndpointServiceConfiguration succeeds and DescribeVpcEndpointServiceConfigurations reports AvailabilityZones = every available zone of the Region. In the replay the backing NLB was created on two subnets in the first two available zones, and the configuration came back as ['us-west-2a', 'us-west-2b', 'us-west-2c', 'us-west-2d'] where only the two zones the NLB spans were expected (the concrete zone names are this run's values; the requirement is the set equality with the backing NLB's subnet zones, whatever they are). The rest of the check passed: the ALB ARN was refused with InvalidNetworkLoadBalancerArn.Malformed, the NLB-backed configuration was created, NetworkLoadBalancerArns and ServiceType=Interface read back correctly, and the ServiceId is minted as vpce-svc-*.

Why: a client that places interface endpoints from the service's advertised zones (the documented way to pick endpoint subnets) is told the service is available in zones where the NLB has no node, so it creates endpoint ENIs in zones that can never reach a target — and conversely cannot detect a genuinely single-zone service. Zone-aware placement and any assertion that an endpoint service is zonal are both wrong.

Fix: the CreateVpcEndpointServiceConfiguration handler (and the state it writes for the service configuration, which DescribeVpcEndpointServiceConfigurations reads back) must compute AvailabilityZones from the subnets of the load balancers named in NetworkLoadBalancerArns/GatewayLoadBalancerArns, not from the Region's zone list. ModifyVpcEndpointServiceConfiguration must recompute it when the backing load balancer set changes.

Traces: ec2__elbv2.vpc-endpoint-service-configuration-accepts-only-network-load-balancers (mismatch; AssertionError "the configuration's availability zones are [...4 zones...], expected [...2 zones...]"). No open issue carries this check; the nearest open ones (20261208T104503Z-ec2-region-and-endpoint-service-rows-advertise-hosts.md, 20261212T010916Z-ec2-published-reference-data-catalogs-serve-synthesized-prefix.md) concern the published endpoint-service catalog rows, not the zones of a caller-created service configuration.

## Evidence
Expected: DescribeVpcEndpointServiceConfigurations on the NLB-backed configuration reports AvailabilityZones equal to the set of zones of the NLB's subnets (two zones in this check).
Actual: AvailabilityZones = ['us-west-2a', 'us-west-2b', 'us-west-2c', 'us-west-2d'] — every available zone in the Region.
Assertion: "the configuration's availability zones are ['us-west-2a', 'us-west-2b', 'us-west-2c', 'us-west-2d'], expected ['us-west-2a', 'us-west-2b']" (check_ec2__elbv2_vpc_endpoint_service_configuration_accepts_only_network_load_balancers.py line 60).

## Steps to Reproduce
1. Create a VPC with two subnets in two different Availability Zones and no internet gateway.
2. elbv2 CreateLoadBalancer Type=network Scheme=internal on both subnets; wait for State.Code=active.
3. ec2 CreateVpcEndpointServiceConfiguration NetworkLoadBalancerArns=[<nlb arn>] AcceptanceRequired=true.
4. ec2 DescribeVpcEndpointServiceConfigurations ServiceIds=[<minted vpce-svc id>] and read ServiceConfigurations[0].AvailabilityZones.
5. Observe all Region zones instead of only the two zones the NLB's subnets are in.
